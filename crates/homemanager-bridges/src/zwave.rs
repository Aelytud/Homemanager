use std::collections::{HashMap, HashSet};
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
    BridgeInfo, Device, DeviceStatus, Domain, Entity, EntityCommand, HistoryPoint, PairingRequest,
    PairingResponse, Protocol,
};

use crate::zigbee_mqtt::slugify;
use crate::{BridgeContext, ProtocolBridge, Retry, shown_url};

pub struct ZwaveBridge {
    id: String,
    cfg: ZwaveBridgeConfig,
    info: RwLock<BridgeInfo>,
    tx_cmd: RwLock<Option<mpsc::UnboundedSender<String>>>,
    entity_nodes: RwLock<HashMap<String, (u64, u64, String)>>,
    entity_states: RwLock<HashMap<String, bool>>,
    known_devices: RwLock<HashSet<String>>,
    known_entities: RwLock<HashSet<String>>,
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
                endpoint: shown_url(&cfg.ws_url),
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
                    "Turned off".to_string()
                },
                failing_since: None,
                next_try: None,
                last_updated: now,
            }),
            cfg,
            tx_cmd: RwLock::new(None),
            entity_nodes: RwLock::new(HashMap::new()),
            entity_states: RwLock::new(HashMap::new()),
            known_devices: RwLock::new(HashSet::new()),
            known_entities: RwLock::new(HashSet::new()),
        })
    }

    async fn update_status(
        &self,
        ctx: &BridgeContext,
        status: DeviceStatus,
        detail: String,
        version: Option<String>,
    ) {
        let dev_count = self.known_devices.read().await.len();
        let ent_count = self.known_entities.read().await.len();
        let mut info = self.info.write().await;
        info.status = status;
        info.detail = detail;
        info.device_count = dev_count;
        info.entity_count = ent_count;
        if let Some(v) = version {
            info.version = v;
        }
        info.last_updated = Utc::now();
        if status == DeviceStatus::Online {
            info.failing_since = None;
            info.next_try = None;
        }
        ctx.registry.upsert_bridge(info.clone()).await;
    }

    async fn refresh_counts(&self, ctx: &BridgeContext) {
        let dev_count = self.known_devices.read().await.len();
        let ent_count = self.known_entities.read().await.len();
        let mut info = self.info.write().await;
        if info.device_count != dev_count || info.entity_count != ent_count {
            info.device_count = dev_count;
            info.entity_count = ent_count;
            info.last_updated = Utc::now();
            ctx.registry.upsert_bridge(info.clone()).await;
        }
    }

    async fn persist_entity(&self, ctx: &BridgeContext, entity: &Entity) {
        ctx.save_entity(entity.clone()).await;
        self.known_entities.write().await.insert(entity.id.clone());
    }

    async fn record_state_update(
        &self,
        ctx: &BridgeContext,
        entity_id: &str,
        state: String,
        numeric_value: Option<f64>,
        attrs_patch: Option<Value>,
    ) {
        if let Some(ent) = ctx
            .registry
            .update_entity_state(entity_id, state, numeric_value, attrs_patch, &self.id)
            .await
        {
            if let Err(err) = ctx.store.upsert_entity(&ent).await {
                warn!(bridge = %self.id, entity = %ent.id, error = %err, "failed to update z-wave entity");
            }
            if let Err(err) = ctx
                .store
                .record_history(&HistoryPoint {
                    recorded_at: ent.last_updated,
                    entity_id: ent.id,
                    state: ent.state,
                    numeric_value: ent.numeric_value,
                    attributes: ent.attributes,
                })
                .await
            {
                warn!(bridge = %self.id, entity = %entity_id, error = %err, "failed to record z-wave history");
            }
        }
    }

    async fn run_connection(self: &Arc<Self>, ctx: &BridgeContext) -> Result<()> {
        let (ws_stream, _) = tokio::select! {
            () = ctx.shutdown.cancelled() => return Ok(()),
            conn = tokio::time::timeout(
                Duration::from_secs(10),
                tokio_tungstenite::connect_async(&self.cfg.ws_url),
            ) => conn.map_err(|_| anyhow!("timeout: no answer"))??,
        };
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

        let mut loop_err = None;
        loop {
            let next = tokio::select! {
                () = ctx.shutdown.cancelled() => None,
                frame = read.next() => frame,
            };
            let Some(frame) = next else {
                break;
            };
            match frame {
                Ok(Message::Text(txt)) => {
                    if let Ok(val) = serde_json::from_str::<Value>(&txt) {
                        self.handle_message(ctx, &cmd_tx, &val).await;
                    }
                }
                Ok(Message::Close(_)) => break,
                Err(err) => {
                    loop_err = Some(err);
                    break;
                }
                _ => {}
            }
        }

        writer.abort();
        *self.tx_cmd.write().await = None;
        if let Some(err) = loop_err {
            return Err(err.into());
        }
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
                    self.refresh_counts(ctx).await;
                }
            }
            "event" => {
                if let Some(ev) = msg.get("event")
                    && ev.get("source").and_then(|v| v.as_str()) == Some("node")
                {
                    let node_id = ev.get("nodeId").and_then(Value::as_u64).unwrap_or(0);
                    let ev_name = ev.get("event").and_then(|v| v.as_str()).unwrap_or("");
                    if ev_name == "value updated"
                        && let Some(args) = ev.get("args")
                    {
                        self.apply_value_updated(ctx, node_id, args).await;
                    } else if ev_name == "ready"
                        && let Some(node) = ev.get("nodeState")
                    {
                        self.ingest_node(ctx, node).await;
                        self.refresh_counts(ctx).await;
                    }
                }
            }
            _ => {}
        }
    }

    async fn ingest_node(&self, ctx: &BridgeContext, node: &Value) {
        let Some(node_id) = node.get("nodeId").and_then(Value::as_u64) else {
            return;
        };
        if node_id <= 1 {
            return;
        }
        let name = node
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                node.pointer("/deviceConfig/description")
                    .and_then(|v| v.as_str())
            })
            .filter(|s| !s.is_empty())
            .unwrap_or("Z-Wave device")
            .to_string();
        let ready = node.get("ready").and_then(Value::as_bool).unwrap_or(true);
        let dev_id = format!("zwave_{node_id}");
        let existing_area = ctx
            .registry
            .get_device(&dev_id)
            .await
            .and_then(|d| d.area_id);
        let device = Device {
            id: dev_id.clone(),
            name: name.clone(),
            area_id: existing_area.clone(),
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
            status: if ready {
                DeviceStatus::Online
            } else {
                DeviceStatus::Pairing
            },
            lqi: None,
            battery_pct: None,
            last_seen: Utc::now(),
            metadata: json!({ "node_id": node_id }),
        };
        ctx.save_device(device.clone()).await;
        self.known_devices.write().await.insert(dev_id.clone());

        let now = Utc::now();
        let mut created_any = false;
        if let Some(values) = node.get("values").and_then(Value::as_array) {
            for v in values {
                let cc = v.get("commandClass").and_then(Value::as_u64).unwrap_or(0);
                let prop = v.get("property").and_then(Value::as_str).unwrap_or("");
                if cc == 37 && prop == "currentValue" {
                    let on = v.get("value").and_then(Value::as_bool).unwrap_or(false);
                    let entity = Entity {
                        id: format!("switch.zwave_{node_id}"),
                        device_id: dev_id.clone(),
                        area_id: existing_area.clone(),
                        bridge_id: self.id.clone(),
                        protocol: Protocol::Zwave,
                        name: name.clone(),
                        domain: Domain::Switch,
                        state: if on { "on" } else { "off" }.to_string(),
                        numeric_value: None,
                        unit: None,
                        attributes: json!({ "node_id": node_id, "cc": 37 }),
                        capabilities: vec!["on_off".to_string()],
                        last_changed: now,
                        last_updated: now,
                    };
                    self.entity_nodes
                        .write()
                        .await
                        .insert(entity.id.clone(), (node_id, 37, "targetValue".to_string()));
                    self.entity_states
                        .write()
                        .await
                        .insert(entity.id.clone(), on);
                    self.persist_entity(ctx, &entity).await;
                    created_any = true;
                } else if cc == 38 && prop == "currentValue" {
                    let level = v.get("value").and_then(Value::as_u64).unwrap_or(0);
                    let pct = ((level.min(99) as f64 / 99.0) * 100.0).round();
                    let entity = Entity {
                        id: format!("light.zwave_{node_id}"),
                        device_id: dev_id.clone(),
                        area_id: existing_area.clone(),
                        bridge_id: self.id.clone(),
                        protocol: Protocol::Zwave,
                        name: name.clone(),
                        domain: Domain::Light,
                        state: if level > 0 { "on" } else { "off" }.to_string(),
                        numeric_value: Some(pct),
                        unit: Some("%".to_string()),
                        attributes: json!({ "node_id": node_id, "cc": 38, "brightness": pct }),
                        capabilities: vec!["on_off".to_string(), "brightness".to_string()],
                        last_changed: now,
                        last_updated: now,
                    };
                    self.entity_nodes
                        .write()
                        .await
                        .insert(entity.id.clone(), (node_id, 38, "targetValue".to_string()));
                    self.entity_states
                        .write()
                        .await
                        .insert(entity.id.clone(), level > 0);
                    self.persist_entity(ctx, &entity).await;
                    created_any = true;
                } else if cc == 67
                    && prop == "setpoint"
                    && let Some(val) = v.get("value").and_then(Value::as_f64)
                {
                    let entity = Entity {
                        id: format!("climate.zwave_{node_id}"),
                        device_id: dev_id.clone(),
                        area_id: existing_area.clone(),
                        bridge_id: self.id.clone(),
                        protocol: Protocol::Zwave,
                        name: name.clone(),
                        domain: Domain::Climate,
                        state: "auto".to_string(),
                        numeric_value: Some(val),
                        unit: Some("°C".to_string()),
                        attributes: json!({ "node_id": node_id, "cc": 67, "target": val }),
                        capabilities: vec!["setpoint".to_string()],
                        last_changed: now,
                        last_updated: now,
                    };
                    self.entity_nodes
                        .write()
                        .await
                        .insert(entity.id.clone(), (node_id, 67, "setpoint".to_string()));
                    self.persist_entity(ctx, &entity).await;
                    created_any = true;
                } else if cc == 98 && prop == "currentMode" {
                    let mode = v.get("value").and_then(Value::as_u64).unwrap_or(255);
                    let state = if mode == 255 { "locked" } else { "unlocked" };
                    let entity = Entity {
                        id: format!("lock.zwave_{node_id}"),
                        device_id: dev_id.clone(),
                        area_id: existing_area.clone(),
                        bridge_id: self.id.clone(),
                        protocol: Protocol::Zwave,
                        name: name.clone(),
                        domain: Domain::Lock,
                        state: state.to_string(),
                        numeric_value: None,
                        unit: None,
                        attributes: json!({ "node_id": node_id, "cc": 98 }),
                        capabilities: vec!["lock".to_string()],
                        last_changed: now,
                        last_updated: now,
                    };
                    self.entity_nodes
                        .write()
                        .await
                        .insert(entity.id.clone(), (node_id, 98, "targetMode".to_string()));
                    self.persist_entity(ctx, &entity).await;
                    created_any = true;
                } else if matches!(cc, 49 | 50 | 128)
                    && let Some(val) = v.get("value").and_then(Value::as_f64)
                {
                    let prop_label = v
                        .get("propertyKeyName")
                        .or_else(|| v.get("propertyName"))
                        .and_then(Value::as_str)
                        .unwrap_or(if cc == 128 { "battery" } else { prop });
                    let unit = v
                        .pointer("/metadata/unit")
                        .and_then(Value::as_str)
                        .map(String::from)
                        .or_else(|| (cc == 128).then(|| "%".to_string()));
                    let slug = slugify(prop_label);
                    let entity = Entity {
                        id: format!("sensor.zwave_{node_id}_{slug}"),
                        device_id: dev_id.clone(),
                        area_id: existing_area.clone(),
                        bridge_id: self.id.clone(),
                        protocol: Protocol::Zwave,
                        name: format!("{name} {prop_label}"),
                        domain: Domain::Sensor,
                        state: format!("{val}"),
                        numeric_value: Some(val),
                        unit,
                        attributes: json!({ "node_id": node_id, "cc": cc, "property": prop_label }),
                        capabilities: vec![],
                        last_changed: now,
                        last_updated: now,
                    };
                    self.persist_entity(ctx, &entity).await;
                    created_any = true;
                } else if cc == 113 {
                    let prop_label = v
                        .get("propertyKeyName")
                        .or_else(|| v.get("propertyName"))
                        .and_then(Value::as_str)
                        .unwrap_or(prop);
                    let active = v
                        .get("value")
                        .and_then(|x| x.as_u64().map(|n| n > 0).or_else(|| x.as_bool()))
                        .unwrap_or(false);
                    let slug = slugify(prop_label);
                    let entity = Entity {
                        id: format!("binary_sensor.zwave_{node_id}_{slug}"),
                        device_id: dev_id.clone(),
                        area_id: existing_area.clone(),
                        bridge_id: self.id.clone(),
                        protocol: Protocol::Zwave,
                        name: format!("{name} {prop_label}"),
                        domain: Domain::BinarySensor,
                        state: if active { "on" } else { "off" }.to_string(),
                        numeric_value: Some(if active { 1.0 } else { 0.0 }),
                        unit: None,
                        attributes: json!({ "node_id": node_id, "cc": cc }),
                        capabilities: vec![],
                        last_changed: now,
                        last_updated: now,
                    };
                    self.persist_entity(ctx, &entity).await;
                    created_any = true;
                }
            }
        }

        if !created_any {
            let entity = Entity {
                id: format!("switch.zwave_{node_id}"),
                device_id: dev_id,
                area_id: existing_area,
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
                .insert(entity.id.clone(), (node_id, 37, "targetValue".to_string()));
            self.persist_entity(ctx, &entity).await;
        }
    }

    async fn apply_value_updated(&self, ctx: &BridgeContext, node_id: u64, args: &Value) {
        let cc = args
            .get("commandClass")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        match cc {
            37 => {
                if let Some(on) = args.get("newValue").and_then(Value::as_bool) {
                    let id = format!("switch.zwave_{node_id}");
                    self.entity_states.write().await.insert(id.clone(), on);
                    self.record_state_update(
                        ctx,
                        &id,
                        if on { "on" } else { "off" }.to_string(),
                        None,
                        None,
                    )
                    .await;
                }
            }
            38 => {
                if let Some(level) = args.get("newValue").and_then(Value::as_u64) {
                    let pct = ((level.min(99) as f64 / 99.0) * 100.0).round();
                    let id = format!("light.zwave_{node_id}");
                    self.entity_states
                        .write()
                        .await
                        .insert(id.clone(), level > 0);
                    self.record_state_update(
                        ctx,
                        &id,
                        if level > 0 { "on" } else { "off" }.to_string(),
                        Some(pct),
                        Some(json!({ "brightness": pct })),
                    )
                    .await;
                }
            }
            66 => {
                if let Some(op) = args.get("newValue").and_then(Value::as_u64) {
                    let action = match op {
                        1 => "Heating",
                        2 => "Cooling",
                        _ => "Idle",
                    };
                    let climate_id = format!("climate.zwave_{node_id}");
                    if let Some(existing) = ctx.registry.get_entity(&climate_id).await {
                        self.record_state_update(
                            ctx,
                            &climate_id,
                            existing.state,
                            None,
                            Some(json!({ "action": action })),
                        )
                        .await;
                    }
                }
            }
            67 => {
                if let Some(target) = args.get("newValue").and_then(Value::as_f64) {
                    let climate_id = format!("climate.zwave_{node_id}");
                    if let Some(existing) = ctx.registry.get_entity(&climate_id).await {
                        let num = if existing.attributes.get("current").is_some() {
                            None
                        } else {
                            Some(target)
                        };
                        self.record_state_update(
                            ctx,
                            &climate_id,
                            existing.state,
                            num,
                            Some(json!({ "target": target })),
                        )
                        .await;
                    }
                }
            }
            98 => {
                if let Some(mode) = args.get("newValue").and_then(Value::as_u64) {
                    let state = if mode == 255 { "locked" } else { "unlocked" };
                    let id = format!("lock.zwave_{node_id}");
                    self.record_state_update(ctx, &id, state.to_string(), None, None)
                        .await;
                }
            }
            49 | 50 | 128 => {
                if let Some(val) = args.get("newValue").and_then(Value::as_f64) {
                    let prop = args
                        .get("propertyKeyName")
                        .or_else(|| args.get("propertyName"))
                        .or_else(|| args.get("property"))
                        .and_then(Value::as_str)
                        .unwrap_or(if cc == 128 { "battery" } else { "value" });
                    let slug = slugify(prop);
                    let id = format!("sensor.zwave_{node_id}_{slug}");
                    self.record_state_update(ctx, &id, format!("{val}"), Some(val), None)
                        .await;
                    if cc == 49 && slug.contains("temp") {
                        let climate_id = format!("climate.zwave_{node_id}");
                        if let Some(existing) = ctx.registry.get_entity(&climate_id).await {
                            self.record_state_update(
                                ctx,
                                &climate_id,
                                existing.state,
                                Some(val),
                                Some(json!({ "current": val })),
                            )
                            .await;
                        }
                    }
                    if cc == 128
                        && let Some(mut dev) =
                            ctx.registry.get_device(&format!("zwave_{node_id}")).await
                    {
                        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                        {
                            dev.battery_pct = Some(i32::from(val.clamp(0.0, 100.0).round() as u8));
                        }
                        dev.last_seen = Utc::now();
                        ctx.save_device(dev.clone()).await;
                    }
                }
            }
            113 => {
                let prop = args
                    .get("propertyKeyName")
                    .or_else(|| args.get("propertyName"))
                    .or_else(|| args.get("property"))
                    .and_then(Value::as_str)
                    .unwrap_or("event");
                let active = args
                    .get("newValue")
                    .and_then(|x| x.as_u64().map(|n| n > 0).or_else(|| x.as_bool()))
                    .unwrap_or(false);
                let id = format!("binary_sensor.zwave_{node_id}_{}", slugify(prop));
                self.record_state_update(
                    ctx,
                    &id,
                    if active { "on" } else { "off" }.to_string(),
                    Some(if active { 1.0 } else { 0.0 }),
                    None,
                )
                .await;
            }
            _ => {}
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
        let mut retry = Retry::default();
        while !ctx.shutdown.is_cancelled() {
            let mut wait = Retry::FIRST;
            match self.run_connection(&ctx).await {
                Ok(()) => {
                    if ctx.shutdown.is_cancelled() {
                        break;
                    }
                    info!("zwave-js connection closed, reconnecting");
                }
                Err(err) => {
                    let what = format!("Z-Wave JS at {}", shown_url(&self.cfg.ws_url));
                    wait = retry.failed(&what, &err, self.info().await.status);
                    retry.mark(&mut *self.info.write().await);
                    self.update_status(
                        &ctx,
                        DeviceStatus::Degraded,
                        format!("Disconnected: {err}"),
                        None,
                    )
                    .await;
                }
            }
            tokio::select! {
                () = ctx.shutdown.cancelled() => break,
                () = tokio::time::sleep(wait) => {}
            }
        }
    }

    async fn execute(&self, cmd: &EntityCommand) -> Result<()> {
        let tx = self
            .tx_cmd
            .read()
            .await
            .clone()
            .ok_or_else(|| anyhow!("Z-Wave JS UI is not connected"))?;
        let (node_id, cc, prop) = self
            .entity_nodes
            .read()
            .await
            .get(&cmd.entity_id)
            .cloned()
            .ok_or_else(|| anyhow!("unknown Z-Wave entity {}", cmd.entity_id))?;

        let cur_on = self
            .entity_states
            .read()
            .await
            .get(&cmd.entity_id)
            .copied()
            .unwrap_or(false);

        let value = match (cc, cmd.action.as_str()) {
            (37, "turn_on") => {
                self.entity_states
                    .write()
                    .await
                    .insert(cmd.entity_id.clone(), true);
                json!(true)
            }
            (37, "turn_off") => {
                self.entity_states
                    .write()
                    .await
                    .insert(cmd.entity_id.clone(), false);
                json!(false)
            }
            (37, "toggle") => {
                let next = !cur_on;
                self.entity_states
                    .write()
                    .await
                    .insert(cmd.entity_id.clone(), next);
                json!(next)
            }
            (38, "turn_on" | "open") => {
                self.entity_states
                    .write()
                    .await
                    .insert(cmd.entity_id.clone(), true);
                json!(99)
            }
            (38, "turn_off" | "close") | (98, "unlock") => {
                if cc == 38 {
                    self.entity_states
                        .write()
                        .await
                        .insert(cmd.entity_id.clone(), false);
                }
                json!(0)
            }
            (38, "toggle") => {
                let next = !cur_on;
                self.entity_states
                    .write()
                    .await
                    .insert(cmd.entity_id.clone(), next);
                json!(if next { 99 } else { 0 })
            }
            (38, "set_brightness") => {
                let pct = cmd
                    .params
                    .get("brightness")
                    .and_then(Value::as_f64)
                    .unwrap_or(100.0)
                    .clamp(0.0, 100.0);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let level = (pct / 100.0 * 99.0).round() as u8;
                self.entity_states
                    .write()
                    .await
                    .insert(cmd.entity_id.clone(), level > 0);
                json!(level)
            }
            (38, "set_position") => {
                let pos = cmd
                    .params
                    .get("position")
                    .and_then(Value::as_f64)
                    .ok_or_else(|| anyhow!("missing 'position' param"))?
                    .clamp(0.0, 100.0);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let level = (pos / 100.0 * 99.0).round() as u8;
                self.entity_states
                    .write()
                    .await
                    .insert(cmd.entity_id.clone(), level > 0);
                json!(level)
            }
            (67, "set_temperature") => {
                let temp = cmd
                    .params
                    .get("temperature")
                    .and_then(Value::as_f64)
                    .ok_or_else(|| anyhow!("missing 'temperature' param"))?;
                json!(temp)
            }
            (98, "lock") => json!(255),
            _ => return Err(anyhow!("unsupported zwave action: {}", cmd.action)),
        };

        let value_id = if cc == 67 {
            json!({ "commandClass": cc, "property": prop, "propertyKey": 1 })
        } else {
            json!({ "commandClass": cc, "property": prop })
        };
        let rpc = json!({
            "messageId": Uuid::new_v4().to_string(),
            "command": "node.set_value",
            "nodeId": node_id,
            "valueId": value_id,
            "value": value
        });
        tx.send(rpc.to_string())?;
        Ok(())
    }

    async fn start_pairing(&self, _req: PairingRequest) -> Result<PairingResponse> {
        let tx = self.tx_cmd.read().await.clone().ok_or_else(|| {
            anyhow!(
                "Z-Wave JS UI is offline. Enable zwave in homemanager.yaml and start zwave-js-ui"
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
