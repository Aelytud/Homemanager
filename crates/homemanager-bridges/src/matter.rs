use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow};
use async_trait::async_trait;
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::{RwLock, mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;
use tracing::{info, warn};
use uuid::Uuid;

use homemanager_core::config::MatterBridgeConfig;
use homemanager_core::model::{
    BridgeInfo, Device, DeviceStatus, Domain, Entity, EntityCommand, HistoryPoint, PairingRequest,
    PairingResponse, Protocol,
};

use crate::{BridgeContext, ProtocolBridge, Retry, shown_url};

pub struct MatterBridge {
    id: String,
    cfg: MatterBridgeConfig,
    info: RwLock<BridgeInfo>,
    tx_cmd: RwLock<Option<mpsc::UnboundedSender<String>>>,
    pending_rpc: RwLock<HashMap<String, oneshot::Sender<Result<Value>>>>,
    entity_targets: RwLock<HashMap<String, (u64, u16)>>,
    known_devices: RwLock<HashSet<String>>,
    known_entities: RwLock<HashSet<String>>,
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
                endpoint: shown_url(&cfg.ws_url),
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
                    "Turned off".to_string()
                },
                failing_since: None,
                next_try: None,
                last_updated: now,
            }),
            cfg,
            tx_cmd: RwLock::new(None),
            pending_rpc: RwLock::new(HashMap::new()),
            entity_targets: RwLock::new(HashMap::new()),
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

    async fn clear_connection_state(&self) {
        *self.tx_cmd.write().await = None;
        let pending = std::mem::take(&mut *self.pending_rpc.write().await);
        for (_, tx) in pending {
            let _ = tx.send(Err(anyhow!("matter-server connection closed")));
        }
    }

    async fn send_rpc(&self, command: &str, args: Option<Value>) -> Result<Value> {
        let tx = self
            .tx_cmd
            .read()
            .await
            .clone()
            .ok_or_else(|| anyhow!("matter-server is not connected"))?;
        let msg_id = Uuid::new_v4().to_string();
        let (resp_tx, resp_rx) = oneshot::channel();
        self.pending_rpc
            .write()
            .await
            .insert(msg_id.clone(), resp_tx);
        let mut rpc = json!({
            "message_id": msg_id,
            "command": command,
        });
        if let Some(a) = args
            && let Some(obj) = rpc.as_object_mut()
        {
            obj.insert("args".to_string(), a);
        }
        if let Err(err) = tx.send(rpc.to_string()) {
            self.pending_rpc.write().await.remove(&msg_id);
            return Err(err.into());
        }
        match tokio::time::timeout(Duration::from_secs(15), resp_rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(anyhow!("matter RPC channel dropped")),
            Err(_) => {
                self.pending_rpc.write().await.remove(&msg_id);
                Err(anyhow!("matter RPC '{command}' timed out after 15s"))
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
                        self.handle_message(ctx, &val).await;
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
        self.clear_connection_state().await;
        if let Some(err) = loop_err {
            return Err(err.into());
        }
        Ok(())
    }

    async fn handle_message(&self, ctx: &BridgeContext, msg: &Value) {
        if let Some(msg_id) = msg.get("message_id").and_then(Value::as_str)
            && let Some(waiter) = self.pending_rpc.write().await.remove(msg_id)
        {
            if let Some(err_code) = msg.get("error_code") {
                let details = msg
                    .get("details")
                    .and_then(Value::as_str)
                    .unwrap_or("Matter RPC error");
                let _ = waiter.send(Err(anyhow!("matter error {err_code}: {details}")));
            } else {
                let _ = waiter.send(Ok(msg.get("result").cloned().unwrap_or(Value::Null)));
            }
        }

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

        if let Some(nodes) = msg.get("result").and_then(|v| v.as_array()) {
            for node in nodes {
                self.ingest_node(ctx, node).await;
            }
            self.refresh_counts(ctx).await;
            return;
        }

        if let Some(event) = msg.get("event").and_then(|v| v.as_str()) {
            match event {
                "node_added" | "node_updated" => {
                    if let Some(data) = msg.get("data") {
                        self.ingest_node(ctx, data).await;
                        self.refresh_counts(ctx).await;
                    }
                }
                "node_removed" => {
                    if let Some(node_id) = msg.get("data").and_then(Value::as_u64) {
                        self.remove_node(ctx, node_id).await;
                        self.refresh_counts(ctx).await;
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

    async fn remove_node(&self, ctx: &BridgeContext, node_id: u64) {
        let dev_id = format!("matter_{node_id}");
        self.entity_targets
            .write()
            .await
            .retain(|_, (nid, _)| *nid != node_id);
        let removed_entities = ctx.registry.list_entities().await;
        {
            let mut known_ent = self.known_entities.write().await;
            for ent in removed_entities {
                if ent.device_id == dev_id {
                    known_ent.remove(&ent.id);
                }
            }
        }
        self.known_devices.write().await.remove(&dev_id);
        ctx.registry.remove_device(&dev_id).await;
        if let Err(err) = ctx.store.delete_device(&dev_id).await {
            warn!(bridge = %self.id, device = %dev_id, error = %err, "failed to delete matter device from store");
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
        let existing_area = ctx
            .registry
            .get_device(&dev_id)
            .await
            .and_then(|d| d.area_id);
        let device = Device {
            id: dev_id.clone(),
            name: label.clone(),
            area_id: existing_area.clone(),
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
        ctx.save_device(device.clone()).await;
        self.known_devices.write().await.insert(dev_id.clone());

        if let Some(attr_map) = attrs {
            let entities = parse_matter_entities(node_id, &dev_id, &label, attr_map);
            {
                let mut targets = self.entity_targets.write().await;
                let mut known_ent = self.known_entities.write().await;
                for (entity, ep) in &entities {
                    targets.insert(entity.id.clone(), (node_id, *ep));
                    known_ent.insert(entity.id.clone());
                }
            }
            for (mut entity, _) in entities {
                if entity.area_id.is_none() {
                    entity.area_id.clone_from(&existing_area);
                }
                ctx.save_entity(entity.clone()).await;
            }
        }
    }

    async fn record_attr_change(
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
                warn!(bridge = %self.id, entity = %ent.id, error = %err, "failed to update matter entity");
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
                warn!(bridge = %self.id, entity = %entity_id, error = %err, "failed to record matter history");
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

        match (cluster, attr_id) {
            (6, 0) => {
                let on = value.as_bool().unwrap_or(false);
                let entity_id = format!("matter.node_{node_id}_ep{ep}");
                self.record_attr_change(
                    ctx,
                    &entity_id,
                    if on { "on" } else { "off" }.to_string(),
                    None,
                    None,
                )
                .await;
            }
            (8, 0) => {
                if let Some(level) = value.as_u64() {
                    let pct = ((level as f64 / 254.0) * 100.0).round();
                    let entity_id = format!("matter.node_{node_id}_ep{ep}");
                    let existing_state = ctx
                        .registry
                        .get_entity(&entity_id)
                        .await
                        .map_or_else(|| "off".to_string(), |e| e.state);
                    self.record_attr_change(
                        ctx,
                        &entity_id,
                        existing_state,
                        Some(pct),
                        Some(json!({ "brightness": pct })),
                    )
                    .await;
                }
            }
            (768, 7) => {
                if let Some(mireds) = value.as_u64() {
                    let entity_id = format!("matter.node_{node_id}_ep{ep}");
                    let existing_state = ctx
                        .registry
                        .get_entity(&entity_id)
                        .await
                        .map_or_else(|| "off".to_string(), |e| e.state);
                    self.record_attr_change(
                        ctx,
                        &entity_id,
                        existing_state,
                        None,
                        Some(json!({ "color_temp_mireds": mireds })),
                    )
                    .await;
                }
            }
            (257, 0) => {
                let state = if value.as_u64().unwrap_or(1) == 1 {
                    "locked"
                } else {
                    "unlocked"
                };
                self.record_attr_change(
                    ctx,
                    &format!("lock.matter_{node_id}_ep{ep}"),
                    state.to_string(),
                    None,
                    None,
                )
                .await;
            }
            (1026, 0) => {
                if let Some(raw) = value.as_f64() {
                    let temp = (raw / 100.0 * 10.0).round() / 10.0;
                    self.record_attr_change(
                        ctx,
                        &format!("sensor.matter_{node_id}_ep{ep}_temp"),
                        format!("{temp:.1}"),
                        Some(temp),
                        None,
                    )
                    .await;
                }
            }
            (1029, 0) => {
                if let Some(raw) = value.as_f64() {
                    let pct = (raw / 100.0 * 10.0).round() / 10.0;
                    self.record_attr_change(
                        ctx,
                        &format!("sensor.matter_{node_id}_ep{ep}_humidity"),
                        format!("{pct:.1}"),
                        Some(pct),
                        None,
                    )
                    .await;
                }
            }
            (1030, 0) => {
                let occ = value.as_u64().is_some_and(|v| v & 1 != 0);
                self.record_attr_change(
                    ctx,
                    &format!("binary_sensor.matter_{node_id}_ep{ep}_occupancy"),
                    if occ { "on" } else { "off" }.to_string(),
                    Some(if occ { 1.0 } else { 0.0 }),
                    None,
                )
                .await;
            }
            (513, 0) => {
                if let Some(raw) = value.as_f64() {
                    let temp = (raw / 100.0 * 10.0).round() / 10.0;
                    let entity_id = format!("climate.matter_{node_id}_ep{ep}");
                    let existing_state = ctx
                        .registry
                        .get_entity(&entity_id)
                        .await
                        .map_or_else(|| "auto".to_string(), |e| e.state);
                    self.record_attr_change(
                        ctx,
                        &entity_id,
                        existing_state,
                        Some(temp),
                        Some(json!({ "current": temp })),
                    )
                    .await;
                }
            }
            (513, 18) => {
                if let Some(raw) = value.as_f64() {
                    let target = (raw / 100.0 * 10.0).round() / 10.0;
                    let entity_id = format!("climate.matter_{node_id}_ep{ep}");
                    let existing_state = ctx
                        .registry
                        .get_entity(&entity_id)
                        .await
                        .map_or_else(|| "auto".to_string(), |e| e.state);
                    self.record_attr_change(
                        ctx,
                        &entity_id,
                        existing_state,
                        None,
                        Some(json!({ "target": target })),
                    )
                    .await;
                }
            }
            (513, 28) => {
                let state = match value.as_u64().unwrap_or(1) {
                    0 => "off",
                    3 => "cool",
                    4 => "heat",
                    _ => "auto",
                };
                self.record_attr_change(
                    ctx,
                    &format!("climate.matter_{node_id}_ep{ep}"),
                    state.to_string(),
                    None,
                    None,
                )
                .await;
            }
            (513, 41) => {
                let rs = value.as_u64().unwrap_or(0);
                let action = if rs & 1 != 0 {
                    "Heating"
                } else if rs & 2 != 0 {
                    "Cooling"
                } else {
                    "Idle"
                };
                let entity_id = format!("climate.matter_{node_id}_ep{ep}");
                let existing_state = ctx
                    .registry
                    .get_entity(&entity_id)
                    .await
                    .map_or_else(|| "auto".to_string(), |e| e.state);
                self.record_attr_change(
                    ctx,
                    &entity_id,
                    existing_state,
                    None,
                    Some(json!({ "action": action })),
                )
                .await;
            }
            (258, 14) => {
                if let Some(raw) = value.as_f64() {
                    let pos = (100.0 - raw / 100.0).clamp(0.0, 100.0).round();
                    let state = if pos > 0.0 { "open" } else { "closed" };
                    self.record_attr_change(
                        ctx,
                        &format!("cover.matter_{node_id}_ep{ep}"),
                        state.to_string(),
                        Some(pos),
                        Some(json!({ "position": pos })),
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
    let mut climate_eps = HashSet::new();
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
        } else if cluster == 1029 && attr_id == 0 {
            if let Some(raw) = val.as_f64() {
                let pct = (raw / 100.0 * 10.0).round() / 10.0;
                out.push((
                    Entity {
                        id: format!("sensor.matter_{node_id}_ep{ep}_humidity"),
                        device_id: device_id.to_string(),
                        area_id: None,
                        bridge_id: "matter".to_string(),
                        protocol: Protocol::Matter,
                        name: format!("{label} Humidity"),
                        domain: Domain::Sensor,
                        state: format!("{pct:.1}"),
                        numeric_value: Some(pct),
                        unit: Some("%".into()),
                        attributes: json!({ "endpoint": ep }),
                        capabilities: vec![],
                        last_changed: now,
                        last_updated: now,
                    },
                    ep,
                ));
            }
        } else if cluster == 1030 && attr_id == 0 {
            let occ = val.as_u64().is_some_and(|v| v & 1 != 0);
            out.push((
                Entity {
                    id: format!("binary_sensor.matter_{node_id}_ep{ep}_occupancy"),
                    device_id: device_id.to_string(),
                    area_id: None,
                    bridge_id: "matter".to_string(),
                    protocol: Protocol::Matter,
                    name: format!("{label} Occupancy"),
                    domain: Domain::BinarySensor,
                    state: if occ { "on" } else { "off" }.to_string(),
                    numeric_value: Some(if occ { 1.0 } else { 0.0 }),
                    unit: None,
                    attributes: json!({ "endpoint": ep }),
                    capabilities: vec![],
                    last_changed: now,
                    last_updated: now,
                },
                ep,
            ));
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
        } else if cluster == 258 && attr_id == 14 {
            if let Some(raw) = val.as_f64() {
                let pos = (100.0 - raw / 100.0).clamp(0.0, 100.0).round();
                let state = if pos > 0.0 { "open" } else { "closed" };
                out.push((
                    Entity {
                        id: format!("cover.matter_{node_id}_ep{ep}"),
                        device_id: device_id.to_string(),
                        area_id: None,
                        bridge_id: "matter".to_string(),
                        protocol: Protocol::Matter,
                        name: label.to_string(),
                        domain: Domain::Cover,
                        state: state.to_string(),
                        numeric_value: Some(pos),
                        unit: Some("%".into()),
                        attributes: json!({ "endpoint": ep, "position": pos }),
                        capabilities: vec!["open_close".to_string(), "position".to_string()],
                        last_changed: now,
                        last_updated: now,
                    },
                    ep,
                ));
            }
        } else if cluster == 513 && climate_eps.insert(ep) {
            let current = attrs
                .get(&format!("{ep}/513/0"))
                .and_then(Value::as_f64)
                .map(|raw| (raw / 100.0 * 10.0).round() / 10.0);
            let target = attrs
                .get(&format!("{ep}/513/18"))
                .and_then(Value::as_f64)
                .map(|raw| (raw / 100.0 * 10.0).round() / 10.0);
            let state = match attrs
                .get(&format!("{ep}/513/28"))
                .and_then(Value::as_u64)
                .unwrap_or(1)
            {
                0 => "off",
                3 => "cool",
                4 => "heat",
                _ => "auto",
            };
            let rs = attrs
                .get(&format!("{ep}/513/41"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let action = if rs & 1 != 0 {
                "Heating"
            } else if rs & 2 != 0 {
                "Cooling"
            } else {
                "Idle"
            };
            let mut attr_map = serde_json::Map::new();
            attr_map.insert("endpoint".to_string(), json!(ep));
            attr_map.insert("action".to_string(), json!(action));
            if let Some(t) = target {
                attr_map.insert("target".to_string(), json!(t));
            }
            if let Some(c) = current {
                attr_map.insert("current".to_string(), json!(c));
            }
            out.push((
                Entity {
                    id: format!("climate.matter_{node_id}_ep{ep}"),
                    device_id: device_id.to_string(),
                    area_id: None,
                    bridge_id: "matter".to_string(),
                    protocol: Protocol::Matter,
                    name: label.to_string(),
                    domain: Domain::Climate,
                    state: state.to_string(),
                    numeric_value: current.or(target),
                    unit: Some("°C".into()),
                    attributes: Value::Object(attr_map),
                    capabilities: vec!["setpoint".to_string()],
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
        let mut retry = Retry::default();
        while !ctx.shutdown.is_cancelled() {
            let mut wait = Retry::FIRST;
            match self.run_connection(&ctx).await {
                Ok(()) => {
                    if ctx.shutdown.is_cancelled() {
                        break;
                    }
                    info!("matter-server connection closed, reconnecting");
                }
                Err(err) => {
                    let what = format!("Matter server at {}", shown_url(&self.cfg.ws_url));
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
        let (node_id, endpoint_id) = self
            .entity_targets
            .read()
            .await
            .get(&cmd.entity_id)
            .copied()
            .ok_or_else(|| anyhow!("unknown matter entity {}", cmd.entity_id))?;

        if cmd.action == "set_temperature" {
            let temp = cmd
                .params
                .get("temperature")
                .and_then(Value::as_f64)
                .ok_or_else(|| anyhow!("missing 'temperature' param"))?;
            #[allow(clippy::cast_possible_truncation)]
            let centi = (temp * 100.0).round() as i64;
            let _ = self
                .send_rpc(
                    "write_attribute",
                    Some(json!({
                        "node_id": node_id,
                        "attribute_path": format!("{endpoint_id}/513/18"),
                        "value": centi
                    })),
                )
                .await?;
            return Ok(());
        }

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
            "set_color_temp" => {
                let mireds = cmd
                    .params
                    .get("colorTempMireds")
                    .or_else(|| cmd.params.get("mireds"))
                    .and_then(Value::as_u64)
                    .unwrap_or(300);
                (
                    768,
                    "MoveToColorTemperature",
                    json!({ "colorTemperatureMireds": mireds, "transitionTime": 2 }),
                )
            }
            "lock" => (257, "LockDoor", json!({})),
            "unlock" => (257, "UnlockDoor", json!({})),
            "open" => (258, "UpOrOpen", json!({})),
            "close" => (258, "DownOrClose", json!({})),
            "stop" => (258, "StopMotion", json!({})),
            "set_position" => {
                let pos = cmd
                    .params
                    .get("position")
                    .and_then(Value::as_f64)
                    .ok_or_else(|| anyhow!("missing 'position' param"))?
                    .clamp(0.0, 100.0);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let lift = ((100.0 - pos) * 100.0).round() as u16;
                (
                    258,
                    "GoToLiftPercentage",
                    json!({ "liftPercent100thsValue": lift }),
                )
            }
            other => return Err(anyhow!("unsupported matter command: {other}")),
        };

        let _ = self
            .send_rpc(
                "device_command",
                Some(json!({
                    "node_id": node_id,
                    "endpoint_id": endpoint_id,
                    "cluster_id": cluster_id,
                    "command_name": command_name,
                    "payload": payload
                })),
            )
            .await?;
        Ok(())
    }

    async fn start_pairing(&self, req: PairingRequest) -> Result<PairingResponse> {
        let code = req.code.filter(|c| !c.trim().is_empty()).ok_or_else(|| {
            anyhow!("Matter pairing code (QR or 11-digit manual code) is required")
        })?;

        let _ = self
            .send_rpc("commission_with_code", Some(json!({ "code": code })))
            .await?;

        Ok(PairingResponse {
            bridge_id: self.id.clone(),
            started: true,
            message: "Matter commissioning started via python-matter-server".to_string(),
        })
    }
}
