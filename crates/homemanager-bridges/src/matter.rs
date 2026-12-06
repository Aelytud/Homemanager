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

use homemanager_core::config::MatterBridgeConfig;
use homemanager_core::model::{
    BridgeInfo, Device, DeviceStatus, Domain, Entity, EntityCommand, HistoryPoint, PairingRequest,
    PairingResponse, Protocol,
};

use crate::{BridgeContext, ProtocolBridge};

pub struct MatterBridge {
    id: String,
    cfg: MatterBridgeConfig,
    info: RwLock<BridgeInfo>,
    tx_cmd: RwLock<Option<mpsc::UnboundedSender<String>>>,
    entity_targets: RwLock<HashMap<String, (u64, u16)>>,
}

impl MatterBridge {
    pub fn new(cfg: MatterBridgeConfig) -> Arc<Self> {
        let now = Utc::now();
        Arc::new(Self {
            id: "matter".to_string(),
            info: RwLock::new(BridgeInfo {
                id: "matter".to_string(),
                name: "Matter Server".to_string(),
                protocol: Protocol::Matter,
                kind: "python-matter-server".to_string(),
                endpoint: cfg.ws_url.clone(),
                enabled: cfg.enabled,
                status: if cfg.enabled {
                    DeviceStatus::Pairing
                } else {
                    DeviceStatus::Offline
                },
                version: "official ws-rpc".to_string(),
                device_count: 0,
                entity_count: 0,
                detail: if cfg.enabled {
                    "Connecting to python-matter-server".to_string()
                } else {
                    "Disabled in config/homemanager.yaml".to_string()
                },
                last_updated: now,
            }),
            cfg,
            tx_cmd: RwLock::new(None),
            entity_targets: RwLock::new(HashMap::new()),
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

        let start_msg = json!({
            "message_id": Uuid::new_v4().to_string(),
            "command": "start_listening"
        });
        let _ = cmd_tx.send(start_msg.to_string());

        self.update_status(
            ctx,
            DeviceStatus::Online,
            "Connected via WebSocket RPC".into(),
            None,
        )
        .await;

        while let Some(frame) = read.next().await {
            match frame {
                Ok(Message::Text(txt)) => {
                    if let Ok(val) = serde_json::from_str::<Value>(&txt) {
                        self.handle_message(ctx, &val).await;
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

    async fn handle_message(&self, ctx: &BridgeContext, msg: &Value) {
        // Initial ServerInfoMessage from python-matter-server
        if msg.get("fabric_id").is_some() && msg.get("sdk_version").is_some() {
            let sdk = msg
                .get("sdk_version")
                .and_then(|v| v.as_str())
                .unwrap_or("matter");
            self.update_status(
                ctx,
                DeviceStatus::Online,
                format!(
                    "Fabric {}",
                    msg.get("compressed_fabric_id")
                        .and_then(Value::as_u64)
                        .unwrap_or(0)
                ),
                Some(format!("Matter SDK {sdk}")),
            )
            .await;
            return;
        }

        // Result of start_listening: array of MatterNode objects
        if let Some(nodes) = msg.get("result").and_then(|v| v.as_array()) {
            for node in nodes {
                self.ingest_node(ctx, node).await;
            }
            return;
        }

        // Event messages: attribute_updated, node_added, node_updated
        if let Some(event) = msg.get("event").and_then(|v| v.as_str()) {
            match event {
                "node_added" | "node_updated" => {
                    if let Some(data) = msg.get("data") {
                        self.ingest_node(ctx, data).await;
                    }
                }
                "attribute_updated" => {
                    if let Some(arr) = msg.get("data").and_then(|v| v.as_array())
                        && arr.len() >= 3
                        && let (Some(node_id), Some(path), Some(val)) =
                            (arr[0].as_u64(), arr[1].as_str(), arr.get(2))
                    {
                        self.apply_attribute_update(ctx, node_id, path, val).await;
                    }
                }
                _ => {}
            }
        }
    }

    async fn ingest_node(&self, ctx: &BridgeContext, node: &Value) {
        let Some(node_id) = node.get("node_id").and_then(Value::as_u64) else {
            return;
        };
        let attrs = node.get("attributes").and_then(|v| v.as_object());
        let available = node
            .get("available")
            .and_then(Value::as_bool)
            .unwrap_or(true);

        let vendor = attrs
            .and_then(|a| a.get("0/40/1"))
            .and_then(|v| v.as_str())
            .unwrap_or("Matter")
            .to_string();
        let product = attrs
            .and_then(|a| a.get("0/40/3"))
            .and_then(|v| v.as_str())
            .unwrap_or("Matter Device")
            .to_string();
        let label = attrs
            .and_then(|a| a.get("0/40/5"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&product)
            .to_string();
        let sw_version = attrs
            .and_then(|a| a.get("0/40/10"))
            .and_then(|v| v.as_str())
            .unwrap_or("1.0")
            .to_string();

        let dev_id = format!("matter_{node_id}");
        let device = Device {
            id: dev_id.clone(),
            name: label.clone(),
            area_id: None,
            protocol: Protocol::Matter,
            bridge_id: self.id.clone(),
            manufacturer: vendor,
            model: product,
            sw_version,
            ieee_or_node_id: format!("node-{node_id}"),
            status: if available {
                DeviceStatus::Online
            } else {
                DeviceStatus::Offline
            },
            lqi: None,
            battery_pct: None,
            last_seen: Utc::now(),
            metadata: json!({ "node_id": node_id }),
        };
        ctx.registry.upsert_device(device.clone()).await;
        let _ = ctx.store.upsert_device(&device).await;

        if let Some(attr_map) = attrs {
            let entities = parse_matter_entities(node_id, &dev_id, &label, attr_map);
            let mut targets = self.entity_targets.write().await;
            for (entity, ep) in entities {
                targets.insert(entity.id.clone(), (node_id, ep));
                ctx.registry.upsert_entity(entity.clone()).await;
                let _ = ctx.store.upsert_entity(&entity).await;
            }
        }
    }

    async fn apply_attribute_update(
        &self,
        ctx: &BridgeContext,
        node_id: u64,
        path: &str,
        value: &Value,
    ) {
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() != 3 {
            return;
        }
        let Ok(ep) = parts[0].parse::<u16>() else {
            return;
        };
        let Ok(cluster) = parts[1].parse::<u32>() else {
            return;
        };
        let Ok(attr_id) = parts[2].parse::<u32>() else {
            return;
        };

        let now = Utc::now();
        match (cluster, attr_id) {
            (6, 0) => {
                let on = value.as_bool().unwrap_or(false);
                let entity_id = format!("matter.node_{node_id}_ep{ep}");
                if let Some(ent) = ctx
                    .registry
                    .update_entity_state(
                        &entity_id,
                        if on { "on" } else { "off" }.to_string(),
                        None,
                        None,
                        &self.id,
                    )
                    .await
                {
                    let _ = ctx
                        .store
                        .record_history(&HistoryPoint {
                            recorded_at: now,
                            entity_id: ent.id,
                            state: ent.state,
                            numeric_value: None,
                            attributes: ent.attributes,
                        })
                        .await;
                }
            }
            (8, 0) => {
                if let Some(level) = value.as_u64() {
                    let pct = ((level as f64 / 254.0) * 100.0).round();
                    let entity_id = format!("matter.node_{node_id}_ep{ep}");
                    let _ = ctx
                        .registry
                        .update_entity_state(
                            &entity_id,
                            if pct > 0.0 { "on" } else { "off" }.to_string(),
                            Some(pct),
                            Some(json!({ "brightness": pct })),
                            &self.id,
                        )
                        .await;
                }
            }
            (1026, 0) => {
                if let Some(raw) = value.as_f64() {
                    let temp = (raw / 100.0 * 10.0).round() / 10.0;
                    let entity_id = format!("sensor.matter_{node_id}_ep{ep}_temp");
                    let _ = ctx
                        .registry
                        .update_entity_state(
                            &entity_id,
                            format!("{temp:.1}"),
                            Some(temp),
                            None,
                            &self.id,
                        )
                        .await;
                }
            }
            _ => {}
        }
    }
}

pub fn parse_matter_entities(
    node_id: u64,
    device_id: &str,
    label: &str,
    attrs: &serde_json::Map<String, Value>,
) -> Vec<(Entity, u16)> {
    let mut out = Vec::new();
    let now = Utc::now();

    for (key, val) in attrs {
        let parts: Vec<&str> = key.split('/').collect();
        if parts.len() != 3 {
            continue;
        }
        let Ok(ep) = parts[0].parse::<u16>() else {
            continue;
        };
        let Ok(cluster) = parts[1].parse::<u32>() else {
            continue;
        };
        let Ok(attr_id) = parts[2].parse::<u32>() else {
            continue;
        };

        if cluster == 6 && attr_id == 0 {
            let has_level = attrs.contains_key(&format!("{ep}/8/0"));
            let has_color = attrs.contains_key(&format!("{ep}/768/7"));
            let domain = if has_level || has_color {
                Domain::Light
            } else {
                Domain::Switch
            };
            let mut caps = vec!["on_off".to_string()];
            if has_level {
                caps.push("brightness".to_string());
            }
            if has_color {
                caps.push("color_temp".to_string());
            }
            let brightness = attrs
                .get(&format!("{ep}/8/0"))
                .and_then(Value::as_u64)
                .map_or(100.0, |l| ((l as f64 / 254.0) * 100.0).round());
            let on = val.as_bool().unwrap_or(false);
            out.push((
                Entity {
                    id: format!("matter.node_{node_id}_ep{ep}"),
                    device_id: device_id.to_string(),
                    area_id: None,
                    bridge_id: "matter".to_string(),
                    protocol: Protocol::Matter,
                    name: label.to_string(),
                    domain,
                    state: if on { "on" } else { "off" }.to_string(),
                    numeric_value: if has_level { Some(brightness) } else { None },
                    unit: if has_level { Some("%".into()) } else { None },
                    attributes: json!({ "brightness": brightness, "endpoint": ep }),
                    capabilities: caps,
                    last_changed: now,
                    last_updated: now,
                },
                ep,
            ));
        } else if cluster == 1026 && attr_id == 0 {
            if let Some(raw) = val.as_f64() {
                let c = (raw / 100.0 * 10.0).round() / 10.0;
                out.push((
                    Entity {
                        id: format!("sensor.matter_{node_id}_ep{ep}_temp"),
                        device_id: device_id.to_string(),
                        area_id: None,
                        bridge_id: "matter".to_string(),
                        protocol: Protocol::Matter,
                        name: format!("{label} Temperature"),
                        domain: Domain::Sensor,
                        state: format!("{c:.1}"),
                        numeric_value: Some(c),
                        unit: Some("°C".into()),
                        attributes: json!({ "endpoint": ep }),
                        capabilities: vec![],
                        last_changed: now,
                        last_updated: now,
                    },
                    ep,
                ));
            }
        } else if cluster == 257 && attr_id == 0 {
            let state_num = val.as_u64().unwrap_or(1);
            let state = if state_num == 1 { "locked" } else { "unlocked" };
            out.push((
                Entity {
                    id: format!("lock.matter_{node_id}_ep{ep}"),
                    device_id: device_id.to_string(),
                    area_id: None,
                    bridge_id: "matter".to_string(),
                    protocol: Protocol::Matter,
                    name: label.to_string(),
                    domain: Domain::Lock,
                    state: state.to_string(),
                    numeric_value: None,
                    unit: None,
                    attributes: json!({ "endpoint": ep }),
                    capabilities: vec!["lock".to_string()],
                    last_changed: now,
                    last_updated: now,
                },
                ep,
            ));
        }
    }

    out
}

#[async_trait]
impl ProtocolBridge for MatterBridge {
    fn id(&self) -> &str {
        &self.id
    }

    fn protocol(&self) -> Protocol {
        Protocol::Matter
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
                Ok(()) => info!("matter-server connection closed, reconnecting"),
                Err(err) => {
                    warn!(error = %err, endpoint = %self.cfg.ws_url, "matter-server unavailable");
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
            .ok_or_else(|| anyhow!("matter-server is not connected"))?;
        let (node_id, endpoint_id) = self
            .entity_targets
            .read()
            .await
            .get(&cmd.entity_id)
            .copied()
            .ok_or_else(|| anyhow!("unknown matter entity {}", cmd.entity_id))?;

        let (cluster_id, command_name, payload) = match cmd.action.as_str() {
            "turn_on" => (6, "On", json!({})),
            "turn_off" => (6, "Off", json!({})),
            "toggle" => (6, "Toggle", json!({})),
            "set_brightness" => {
                let pct = cmd
                    .params
                    .get("brightness")
                    .and_then(Value::as_f64)
                    .unwrap_or(100.0);
                // Clamped to 0..=254 before the cast, so it can neither truncate nor lose a sign.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let level = ((pct.clamp(0.0, 100.0) / 100.0) * 254.0).round() as u8;
                (
                    8,
                    "MoveToLevelWithOnOff",
                    json!({ "level": level, "transitionTime": 2 }),
                )
            }
            "lock" => (257, "LockDoor", json!({})),
            "unlock" => (257, "UnlockDoor", json!({})),
            other => return Err(anyhow!("unsupported matter command: {other}")),
        };

        let rpc = json!({
            "message_id": Uuid::new_v4().to_string(),
            "command": "device_command",
            "args": {
                "node_id": node_id,
                "endpoint_id": endpoint_id,
                "cluster_id": cluster_id,
                "command_name": command_name,
                "payload": payload
            }
        });
        tx.send(rpc.to_string())?;
        Ok(())
    }

    async fn start_pairing(&self, req: PairingRequest) -> Result<PairingResponse> {
        let tx = self
            .tx_cmd
            .read()
            .await
            .clone()
            .ok_or_else(|| anyhow!("matter-server is offline — enable matter in homemanager.yaml and start python-matter-server"))?;
        let code = req.code.filter(|c| !c.trim().is_empty()).ok_or_else(|| {
            anyhow!("Matter pairing code (QR or 11-digit manual code) is required")
        })?;

        let rpc = json!({
            "message_id": Uuid::new_v4().to_string(),
            "command": "commission_with_code",
            "args": { "code": code }
        });
        tx.send(rpc.to_string())?;

        Ok(PairingResponse {
            bridge_id: self.id.clone(),
            started: true,
            message: "Matter commissioning started via python-matter-server".to_string(),
        })
    }
}
