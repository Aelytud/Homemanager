use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow};
use async_trait::async_trait;
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::{RwLock, mpsc};
use tokio_tungstenite::tungstenite::Message;
use tracing::{info, warn};
use uuid::Uuid;

use homemanager_core::config::ZwaveBridgeConfig;
use homemanager_core::model::{
    BridgeInfo, Device, DeviceStatus, Domain, Entity, EntityCommand, PairingRequest,
    PairingResponse, Protocol,
};

use crate::{BridgeContext, ProtocolBridge};

pub struct ZwaveBridge {
    id: String,
    cfg: ZwaveBridgeConfig,
    info: RwLock<BridgeInfo>,
    tx_cmd: RwLock<Option<mpsc::UnboundedSender<String>>>,
    entity_nodes: RwLock<HashMap<String, (u64, u64)>>,
}

impl ZwaveBridge {
    pub fn new(cfg: ZwaveBridgeConfig) -> Arc<Self> {
        let now = Utc::now();
        Arc::new(Self {
            id: "zwave".to_string(),
            info: RwLock::new(BridgeInfo {
                id: "zwave".to_string(),
                name: "Z-Wave JS UI".to_string(),
                protocol: Protocol::Zwave,
                kind: "zwave-js-ui".to_string(),
                endpoint: cfg.ws_url.clone(),
                enabled: cfg.enabled,
                status: if cfg.enabled {
                    DeviceStatus::Pairing
                } else {
                    DeviceStatus::Offline
                },
                version: "official ws-api".to_string(),
                device_count: 0,
                entity_count: 0,
                detail: if cfg.enabled {
                    "Connecting to Z-Wave JS server".to_string()
                } else {
                    "Disabled in config/homemanager.yaml".to_string()
                },
                last_updated: now,
            }),
            cfg,
            tx_cmd: RwLock::new(None),
            entity_nodes: RwLock::new(HashMap::new()),
        })
    }

    async fn update_status(
        &self,
        ctx: &BridgeContext,
        status: DeviceStatus,
        detail: String,
        version: Option<String>,
    ) {
        let mut info = self.info.write().await;
        info.status = status;
        info.detail = detail;
        if let Some(v) = version {
            info.version = v;
        }
        info.last_updated = Utc::now();
        ctx.registry.upsert_bridge(info.clone()).await;
    }

    async fn run_connection(self: &Arc<Self>, ctx: &BridgeContext) -> Result<()> {
        let (ws_stream, _) = tokio_tungstenite::connect_async(&self.cfg.ws_url).await?;
        let (mut write, mut read) = ws_stream.split();
        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<String>();
        *self.tx_cmd.write().await = Some(cmd_tx.clone());

        let writer = tokio::spawn(async move {
            while let Some(msg) = cmd_rx.recv().await {
                if write.send(Message::Text(msg.into())).await.is_err() {
                    break;
                }
            }
        });

        while let Some(frame) = read.next().await {
            match frame {
                Ok(Message::Text(txt)) => {
                    if let Ok(val) = serde_json::from_str::<Value>(&txt) {
                        self.handle_message(ctx, &cmd_tx, &val).await;
                    }
                }
                Ok(Message::Close(_)) => break,
                Err(err) => {
                    writer.abort();
                    return Err(err.into());
                }
                _ => {}
            }
        }

        writer.abort();
        *self.tx_cmd.write().await = None;
        Ok(())
    }

    async fn handle_message(
        &self,
        ctx: &BridgeContext,
        cmd_tx: &mpsc::UnboundedSender<String>,
        msg: &Value,
    ) {
        let msg_type = msg.get("type").and_then(|v| v.as_str()).unwrap_or("");
        match msg_type {
            "version" => {
                let ver = msg
                    .get("driverVersion")
                    .and_then(|v| v.as_str())
                    .unwrap_or("zwave-js")
                    .to_string();
                let _ = cmd_tx.send(
                    json!({
                        "messageId": Uuid::new_v4().to_string(),
                        "command": "initialize",
                        "schemaVersion": 36
                    })
                    .to_string(),
                );
                let _ = cmd_tx.send(
                    json!({
                        "messageId": Uuid::new_v4().to_string(),
                        "command": "start_listening"
                    })
                    .to_string(),
                );
                self.update_status(
                    ctx,
                    DeviceStatus::Online,
                    "Connected to Z-Wave JS Server".into(),
                    Some(format!("driver {ver}")),
                )
                .await;
            }
            "result" => {
                if let Some(nodes) = msg
                    .pointer("/result/state/nodes")
                    .and_then(|v| v.as_array())
                {
                    for node in nodes {
                        self.ingest_node(ctx, node).await;
                    }
                }
            }
            "event" => {
                if let Some(ev) = msg.get("event")
                    && ev.get("source").and_then(|v| v.as_str()) == Some("node")
                {
                    let node_id = ev.get("nodeId").and_then(|v| v.as_u64()).unwrap_or(0);
                    if ev.get("event").and_then(|v| v.as_str()) == Some("value updated")
                        && let Some(args) = ev.get("args")
                    {
                        self.apply_value_updated(ctx, node_id, args).await;
                    }
                }
            }
            _ => {}
        }
    }

    async fn ingest_node(&self, ctx: &BridgeContext, node: &Value) {
        let Some(node_id) = node.get("nodeId").and_then(|v| v.as_u64()) else {
            return;
        };
        if node_id <= 1 {
            return;
        }
        let name = node
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("Z-Wave Node")
            .to_string();
        let dev_id = format!("zwave_{node_id}");
        let device = Device {
            id: dev_id.clone(),
            name: name.clone(),
            area_id: None,
            protocol: Protocol::Zwave,
            bridge_id: self.id.clone(),
            manufacturer: node
                .pointer("/deviceConfig/manufacturer")
                .and_then(|v| v.as_str())
                .unwrap_or("Z-Wave")
                .to_string(),
            model: node
                .pointer("/deviceConfig/label")
                .and_then(|v| v.as_str())
                .unwrap_or("Node")
                .to_string(),
            sw_version: node
                .get("firmwareVersion")
                .and_then(|v| v.as_str())
                .unwrap_or("1.0")
                .to_string(),
            ieee_or_node_id: format!("node-{node_id}"),
            status: DeviceStatus::Online,
            lqi: None,
            battery_pct: None,
            last_seen: Utc::now(),
            metadata: json!({ "node_id": node_id }),
        };
        ctx.registry.upsert_device(device.clone()).await;
        let _ = ctx.store.upsert_device(&device).await;

        let now = Utc::now();
        let entity = Entity {
            id: format!("switch.zwave_{node_id}"),
            device_id: dev_id,
            area_id: None,
            bridge_id: self.id.clone(),
            protocol: Protocol::Zwave,
            name,
            domain: Domain::Switch,
            state: "off".to_string(),
            numeric_value: None,
            unit: None,
            attributes: json!({ "node_id": node_id }),
            capabilities: vec!["on_off".to_string()],
            last_changed: now,
            last_updated: now,
        };
        self.entity_nodes
            .write()
            .await
            .insert(entity.id.clone(), (node_id, 37));
        ctx.registry.upsert_entity(entity.clone()).await;
        let _ = ctx.store.upsert_entity(&entity).await;
    }

    async fn apply_value_updated(&self, ctx: &BridgeContext, node_id: u64, args: &Value) {
        let cc = args
            .get("commandClass")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if cc == 37
            && let Some(on) = args.get("newValue").and_then(|v| v.as_bool())
        {
            let id = format!("switch.zwave_{node_id}");
            let _ = ctx
                .registry
                .update_entity_state(
                    &id,
                    if on { "on" } else { "off" }.to_string(),
                    None,
                    None,
                    &self.id,
                )
                .await;
        }
    }
}

#[async_trait]
impl ProtocolBridge for ZwaveBridge {
    fn id(&self) -> &str {
        &self.id
    }

    fn protocol(&self) -> Protocol {
        Protocol::Zwave
    }

    async fn info(&self) -> BridgeInfo {
        self.info.read().await.clone()
    }

    async fn start(self: Arc<Self>, ctx: BridgeContext) {
        ctx.registry.upsert_bridge(self.info().await).await;
        if !self.cfg.enabled {
            return;
        }
        loop {
            match self.run_connection(&ctx).await {
                Ok(()) => info!("zwave-js connection closed, reconnecting"),
                Err(err) => {
                    warn!(error = %err, "zwave-js-ui unavailable");
                    self.update_status(
                        &ctx,
                        DeviceStatus::Degraded,
                        format!("Disconnected: {err}"),
                        None,
                    )
                    .await;
                }
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    }

    async fn execute(&self, cmd: &EntityCommand) -> Result<()> {
        let tx = self
            .tx_cmd
            .read()
            .await
            .clone()
            .ok_or_else(|| anyhow!("Z-Wave JS UI is not connected"))?;
        let (node_id, cc) = self
            .entity_nodes
            .read()
            .await
            .get(&cmd.entity_id)
            .copied()
            .ok_or_else(|| anyhow!("unknown Z-Wave entity {}", cmd.entity_id))?;

        let value = match cmd.action.as_str() {
            "turn_on" => json!(true),
            "turn_off" => json!(false),
            _ => return Err(anyhow!("unsupported zwave action: {}", cmd.action)),
        };

        let rpc = json!({
            "messageId": Uuid::new_v4().to_string(),
            "command": "node.set_value",
            "nodeId": node_id,
            "valueId": { "commandClass": cc, "property": "targetValue" },
            "value": value
        });
        tx.send(rpc.to_string())?;
        Ok(())
    }

    async fn start_pairing(&self, _req: PairingRequest) -> Result<PairingResponse> {
        let tx = self.tx_cmd.read().await.clone().ok_or_else(|| {
            anyhow!(
                "Z-Wave JS UI is offline — enable zwave in homemanager.yaml and start zwave-js-ui"
            )
        })?;
        let rpc = json!({
            "messageId": Uuid::new_v4().to_string(),
            "command": "controller.begin_inclusion",
            "options": { "strategy": 0 }
        });
        tx.send(rpc.to_string())?;
        Ok(PairingResponse {
            bridge_id: self.id.clone(),
            started: true,
            message: "Z-Wave controller inclusion mode started".to_string(),
        })
    }
}
