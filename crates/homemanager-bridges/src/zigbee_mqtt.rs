use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow};
use async_trait::async_trait;
use chrono::Utc;
use rumqttc::{AsyncClient, Event, Incoming, MqttOptions, QoS};
use serde_json::{Value, json};
use tokio::sync::RwLock;
use tracing::{info, warn};

use homemanager_core::config::ZigbeeMqttConfig;
use homemanager_core::model::{
    BridgeInfo, Device, DeviceStatus, Domain, Entity, EntityCommand, HistoryPoint, PairingRequest,
    PairingResponse, Protocol,
};

use crate::{BridgeContext, ProtocolBridge};

pub struct ZigbeeMqttBridge {
    id: String,
    cfg: ZigbeeMqttConfig,
    info: RwLock<BridgeInfo>,
    client: RwLock<Option<AsyncClient>>,
    entity_topics: RwLock<HashMap<String, String>>,
    ha_state_topics: RwLock<HashMap<String, Vec<String>>>,
    known_devices: RwLock<HashSet<String>>,
    known_entities: RwLock<HashSet<String>>,
    device_names: RwLock<HashMap<String, String>>,
}

impl ZigbeeMqttBridge {
    pub fn new(cfg: ZigbeeMqttConfig) -> Arc<Self> {
        let now = Utc::now();
        Arc::new(Self {
            id: "zigbee_mqtt".to_string(),
            info: RwLock::new(BridgeInfo {
                id: "zigbee_mqtt".to_string(),
                name: "Zigbee2MQTT".to_string(),
                protocol: Protocol::Zigbee,
                kind: "zigbee2mqtt + mosquitto".to_string(),
                endpoint: format!("mqtt://{}:{}", cfg.broker_host, cfg.broker_port),
                enabled: cfg.enabled,
                status: if cfg.enabled {
                    DeviceStatus::Pairing
                } else {
                    DeviceStatus::Offline
                },
                version: "official mqtt".to_string(),
                device_count: 0,
                entity_count: 0,
                detail: if cfg.enabled {
                    "Connecting to MQTT broker".to_string()
                } else {
                    "Turned off".to_string()
                },
                last_updated: now,
            }),
            cfg,
            client: RwLock::new(None),
            entity_topics: RwLock::new(HashMap::new()),
            ha_state_topics: RwLock::new(HashMap::new()),
            known_devices: RwLock::new(HashSet::new()),
            known_entities: RwLock::new(HashSet::new()),
            device_names: RwLock::new(HashMap::new()),
        })
    }

    async fn update_status(&self, ctx: &BridgeContext, status: DeviceStatus, detail: String) {
        let dev_count = self.known_devices.read().await.len();
        let ent_count = self.known_entities.read().await.len();
        let mut info = self.info.write().await;
        info.status = status;
        info.detail = detail;
        info.device_count = dev_count;
        info.entity_count = ent_count;
        info.last_updated = Utc::now();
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

    async fn persist_device(&self, ctx: &BridgeContext, device: &Device) {
        ctx.registry.upsert_device(device.clone()).await;
        if let Err(err) = ctx.store.upsert_device(device).await {
            warn!(bridge = %self.id, device = %device.id, error = %err, "failed to persist zigbee device");
        }
        self.known_devices.write().await.insert(device.id.clone());
    }

    async fn persist_entity(&self, ctx: &BridgeContext, entity: &Entity) {
        ctx.registry.upsert_entity(entity.clone()).await;
        if let Err(err) = ctx.store.upsert_entity(entity).await {
            warn!(bridge = %self.id, entity = %entity.id, error = %err, "failed to persist zigbee entity");
        }
        self.known_entities.write().await.insert(entity.id.clone());
    }

    async fn record_state_update(
        &self,
        ctx: &BridgeContext,
        entity_id: &str,
        state: String,
        numeric_value: Option<f64>,
        attrs: Option<Value>,
    ) {
        if let Some(updated) = ctx
            .registry
            .update_entity_state(entity_id, state, numeric_value, attrs, &self.id)
            .await
        {
            if let Err(err) = ctx.store.upsert_entity(&updated).await {
                warn!(bridge = %self.id, entity = %updated.id, error = %err, "failed to update entity in store");
            }
            if let Err(err) = ctx
                .store
                .record_history(&HistoryPoint {
                    recorded_at: updated.last_updated,
                    entity_id: updated.id,
                    state: updated.state,
                    numeric_value: updated.numeric_value,
                    attributes: updated.attributes,
                })
                .await
            {
                warn!(bridge = %self.id, entity = %entity_id, error = %err, "failed to record entity history");
            }
        }
    }

    async fn subscribe_topics(&self, client: &AsyncClient) -> Result<()> {
        let base = &self.cfg.base_topic;
        client
            .subscribe(format!("{base}/bridge/state"), QoS::AtLeastOnce)
            .await?;
        client
            .subscribe(format!("{base}/bridge/devices"), QoS::AtLeastOnce)
            .await?;
        client
            .subscribe(format!("{base}/+"), QoS::AtMostOnce)
            .await?;
        let ha = &self.cfg.ha_discovery_prefix;
        client
            .subscribe(format!("{ha}/+/+/config"), QoS::AtLeastOnce)
            .await?;
        client
            .subscribe(format!("{ha}/+/+/+/config"), QoS::AtLeastOnce)
            .await?;
        let extra_topics: Vec<String> = self.ha_state_topics.read().await.keys().cloned().collect();
        for topic in extra_topics {
            let _ = client.subscribe(topic, QoS::AtMostOnce).await;
        }
        Ok(())
    }

    async fn run_mqtt(self: &Arc<Self>, ctx: &BridgeContext) -> Result<()> {
        let mut opts = MqttOptions::new(
            "homemanager-core",
            &self.cfg.broker_host,
            self.cfg.broker_port,
        );
        opts.set_keep_alive(Duration::from_secs(30));
        if self.cfg.username.is_some() || self.cfg.password.is_some() {
            opts.set_credentials(
                self.cfg.username.as_deref().unwrap_or(""),
                self.cfg.password.as_deref().unwrap_or(""),
            );
        }

        let (client, mut eventloop) = AsyncClient::new(opts, 128);
        *self.client.write().await = Some(client.clone());

        loop {
            let next = tokio::select! {
                () = ctx.shutdown.cancelled() => {
                    *self.client.write().await = None;
                    return Ok(());
                }
                ev = eventloop.poll() => ev,
            };
            match next {
                Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                    if let Err(err) = self.subscribe_topics(&client).await {
                        *self.client.write().await = None;
                        return Err(err);
                    }
                    self.update_status(
                        ctx,
                        DeviceStatus::Online,
                        "Connected & subscribed to Zigbee2MQTT + HA Discovery".into(),
                    )
                    .await;
                }
                Ok(Event::Incoming(Incoming::Publish(p))) => {
                    let payload = String::from_utf8_lossy(&p.payload);
                    self.handle_publish(ctx, &p.topic, &payload, &client).await;
                }
                Ok(_) => {}
                Err(err) => {
                    *self.client.write().await = None;
                    return Err(err.into());
                }
            }
        }
    }

    async fn handle_publish(
        &self,
        ctx: &BridgeContext,
        topic: &str,
        payload: &str,
        client: &AsyncClient,
    ) {
        let base = &self.cfg.base_topic;
        if topic == format!("{base}/bridge/state") {
            let state = serde_json::from_str::<Value>(payload)
                .ok()
                .and_then(|v| v.get("state").and_then(|s| s.as_str()).map(String::from))
                .unwrap_or_else(|| payload.to_string());
            let status = if state == "online" {
                DeviceStatus::Online
            } else {
                DeviceStatus::Degraded
            };
            self.update_status(ctx, status, format!("Zigbee2MQTT bridge: {state}"))
                .await;
            return;
        }

        if topic == format!("{base}/bridge/devices") {
            if let Ok(devices) = serde_json::from_str::<Vec<Value>>(payload) {
                for dev in devices {
                    self.ingest_z2m_device(ctx, &dev).await;
                }
                self.refresh_counts(ctx).await;
            }
            return;
        }

        if topic.starts_with(&format!("{}/", self.cfg.ha_discovery_prefix))
            && topic.ends_with("/config")
        {
            if let Ok(cfg) = serde_json::from_str::<Value>(payload) {
                self.ingest_ha_discovery(ctx, topic, &cfg, client).await;
                self.refresh_counts(ctx).await;
            }
            return;
        }

        let ha_targets = self.ha_state_topics.read().await.get(topic).cloned();
        if let Some(ids) = ha_targets {
            self.apply_ha_state(ctx, &ids, payload).await;
        }

        if let Some(friendly) = topic.strip_prefix(&format!("{base}/"))
            && !friendly.contains('/')
            && let Ok(state_obj) = serde_json::from_str::<Value>(payload)
        {
            self.apply_z2m_state(ctx, friendly, &state_obj).await;
        }
    }

    async fn ingest_z2m_device(&self, ctx: &BridgeContext, dev: &Value) {
        let Some(ieee) = dev.get("ieee_address").and_then(|v| v.as_str()) else {
            return;
        };
        let friendly = dev
            .get("friendly_name")
            .and_then(|v| v.as_str())
            .unwrap_or(ieee);
        if dev.get("type").and_then(|v| v.as_str()) == Some("Coordinator") {
            return;
        }

        let model = dev
            .pointer("/definition/model")
            .and_then(|v| v.as_str())
            .unwrap_or("Zigbee Device")
            .to_string();
        let vendor = dev
            .pointer("/definition/vendor")
            .and_then(|v| v.as_str())
            .unwrap_or("Zigbee2MQTT")
            .to_string();
        let sw = dev
            .get("software_build_id")
            .and_then(|v| v.as_str())
            .unwrap_or("1.0")
            .to_string();

        let dev_id = format!("z2m_{}", ieee.trim_start_matches("0x"));
        let existing_area = ctx
            .registry
            .get_device(&dev_id)
            .await
            .and_then(|d| d.area_id);
        let device = Device {
            id: dev_id.clone(),
            name: friendly.to_string(),
            area_id: existing_area.clone(),
            protocol: Protocol::Zigbee,
            bridge_id: self.id.clone(),
            manufacturer: vendor,
            model,
            sw_version: sw,
            ieee_or_node_id: ieee.to_string(),
            status: DeviceStatus::Online,
            lqi: None,
            battery_pct: None,
            last_seen: Utc::now(),
            metadata: json!({ "friendly_name": friendly }),
        };
        self.persist_device(ctx, &device).await;
        self.device_names
            .write()
            .await
            .insert(friendly.to_string(), dev_id.clone());

        let cmd_topic = format!("{}/{}/set", self.cfg.base_topic, friendly);
        for mut entity in parse_z2m_exposes(dev, &dev_id, &self.cfg.base_topic) {
            if let Some(existing) = ctx.registry.get_entity(&entity.id).await {
                if entity.area_id.is_none() {
                    entity.area_id = existing.area_id;
                }
                if let Some(role) = existing.attributes.get("energy_role").cloned()
                    && let Some(obj) = entity.attributes.as_object_mut()
                {
                    obj.insert("energy_role".to_string(), role);
                }
            } else if entity.area_id.is_none() {
                entity.area_id.clone_from(&existing_area);
            }
            if !entity.capabilities.is_empty() {
                self.entity_topics
                    .write()
                    .await
                    .insert(entity.id.clone(), cmd_topic.clone());
            }
            self.persist_entity(ctx, &entity).await;
        }
    }

    async fn ingest_ha_discovery(
        &self,
        ctx: &BridgeContext,
        topic: &str,
        cfg: &Value,
        client: &AsyncClient,
    ) {
        if let Some((device, entity, cmd_topic)) = parse_ha_discovery(topic, cfg) {
            self.persist_device(ctx, &device).await;
            if let Some(ct) = cmd_topic {
                self.entity_topics
                    .write()
                    .await
                    .insert(entity.id.clone(), ct);
            }
            if let Some(st) = cfg.get("state_topic").and_then(|v| v.as_str()) {
                let mut map = self.ha_state_topics.write().await;
                let entry = map.entry(st.to_string()).or_default();
                if !entry.contains(&entity.id) {
                    entry.push(entity.id.clone());
                }
                drop(map);
                let _ = client.subscribe(st, QoS::AtMostOnce).await;
            }
            self.persist_entity(ctx, &entity).await;
        }
    }

    async fn apply_ha_state(&self, ctx: &BridgeContext, entity_ids: &[String], payload: &str) {
        let parsed_json = serde_json::from_str::<Value>(payload).ok();
        let trimmed = payload.trim();
        let num = trimmed.parse::<f64>().ok();
        let norm_state = match trimmed {
            "ON" | "on" | "TRUE" | "true" => "on".to_string(),
            "OFF" | "off" | "FALSE" | "false" => "off".to_string(),
            other => parsed_json
                .as_ref()
                .and_then(|v| v.get("state").and_then(|s| s.as_str()))
                .map_or_else(|| other.to_string(), str::to_ascii_lowercase),
        };
        for id in entity_ids {
            let val = num.or_else(|| {
                parsed_json
                    .as_ref()
                    .and_then(|v| v.get("value").and_then(Value::as_f64))
            });
            self.record_state_update(ctx, id, norm_state.clone(), val, parsed_json.clone())
                .await;
        }
    }

    async fn apply_z2m_state(&self, ctx: &BridgeContext, friendly: &str, state_obj: &Value) {
        let slug = slugify(friendly);
        let lqi = state_obj
            .get("linkquality")
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok());
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let battery_pct = state_obj
            .get("battery")
            .and_then(Value::as_f64)
            .map(|v| i32::from(v.clamp(0.0, 100.0).round() as u8));

        if (lqi.is_some() || battery_pct.is_some())
            && let Some(dev_id) = self.device_names.read().await.get(friendly).cloned()
            && let Some(mut dev) = ctx.registry.get_device(&dev_id).await
        {
            if let Some(l) = lqi {
                dev.lqi = Some(l);
            }
            if let Some(b) = battery_pct {
                dev.battery_pct = Some(b);
            }
            dev.last_seen = Utc::now();
            self.persist_device(ctx, &dev).await;
        }

        let attrs = normalize_z2m_state_attrs(state_obj);
        let brightness_pct = attrs.get("brightness").and_then(Value::as_f64);
        let pos_pct = attrs.get("position").and_then(Value::as_f64);

        if let Some(state_str) = state_obj.get("state").and_then(|v| v.as_str()) {
            let norm = state_str.to_lowercase();
            self.record_state_update(
                ctx,
                &format!("light.{slug}"),
                norm.clone(),
                brightness_pct,
                Some(attrs.clone()),
            )
            .await;
            for prefix in ["switch", "lock"] {
                self.record_state_update(
                    ctx,
                    &format!("{prefix}.{slug}"),
                    norm.clone(),
                    None,
                    Some(attrs.clone()),
                )
                .await;
            }
            let cover_state = match norm.as_str() {
                "close" | "closed" => "closed".to_string(),
                "open" => "open".to_string(),
                _ if pos_pct.is_some_and(|p| p > 0.0) => "open".to_string(),
                _ => norm.clone(),
            };
            self.record_state_update(
                ctx,
                &format!("cover.{slug}"),
                cover_state,
                pos_pct,
                Some(attrs.clone()),
            )
            .await;
        } else if let Some(pos) = pos_pct {
            let cover_state = if pos > 0.0 { "open" } else { "closed" }.to_string();
            self.record_state_update(
                ctx,
                &format!("cover.{slug}"),
                cover_state,
                Some(pos),
                Some(attrs.clone()),
            )
            .await;
        }

        let climate_id = format!("climate.{slug}");
        let climate_target = attrs.get("target").and_then(Value::as_f64);
        let climate_current = attrs.get("current").and_then(Value::as_f64);
        let climate_mode = state_obj
            .get("system_mode")
            .or_else(|| state_obj.get("state"))
            .and_then(Value::as_str)
            .map(str::to_lowercase);
        if climate_mode.is_some()
            || climate_target.is_some()
            || climate_current.is_some()
            || attrs.get("action").is_some()
        {
            let st = match climate_mode {
                Some(s) => s,
                None => ctx
                    .registry
                    .get_entity(&climate_id)
                    .await
                    .map_or_else(|| "auto".to_string(), |e| e.state),
            };
            self.record_state_update(
                ctx,
                &climate_id,
                st,
                climate_current.or(climate_target),
                Some(attrs.clone()),
            )
            .await;
        }
        if let Some(lock_state) = state_obj.get("lock_state").and_then(|v| v.as_str()) {
            self.record_state_update(
                ctx,
                &format!("lock.{slug}"),
                lock_state.to_lowercase(),
                None,
                Some(attrs),
            )
            .await;
        }
        for (prop, unit) in [
            ("temperature", "°C"),
            ("local_temperature", "°C"),
            ("humidity", "%"),
            ("power", "W"),
            ("energy", "kWh"),
            ("voltage", "V"),
            ("current", "A"),
            ("co2", "ppm"),
            ("illuminance", "lx"),
            ("battery", "%"),
            ("linkquality", "lqi"),
        ] {
            if let Some(v) = state_obj.get(prop).and_then(Value::as_f64) {
                let id = format!("sensor.{slug}_{prop}");
                self.record_state_update(
                    ctx,
                    &id,
                    format!("{v}"),
                    Some(v),
                    Some(json!({ "unit": unit })),
                )
                .await;
            }
        }
        for prop in ["occupancy", "contact", "water_leak", "smoke", "tamper"] {
            if let Some(b) = state_obj.get(prop).and_then(Value::as_bool) {
                let id = format!("binary_sensor.{slug}_{prop}");
                self.record_state_update(
                    ctx,
                    &id,
                    if b { "on" } else { "off" }.to_string(),
                    Some(if b { 1.0 } else { 0.0 }),
                    None,
                )
                .await;
            }
        }
    }
}

pub fn normalize_z2m_brightness(raw: f64) -> f64 {
    (raw / 254.0 * 100.0).round().clamp(0.0, 100.0)
}

pub fn normalize_z2m_state_attrs(state_obj: &Value) -> Value {
    let mut out = state_obj.clone();
    if let Some(obj) = out.as_object_mut() {
        if let Some(b) = state_obj.get("brightness").and_then(Value::as_f64) {
            obj.insert("brightness".to_string(), json!(normalize_z2m_brightness(b)));
        }
        if let Some(pos) = state_obj.get("position").and_then(Value::as_f64) {
            obj.insert("position".to_string(), json!(pos.clamp(0.0, 100.0).round()));
        }
        if let Some(target) = state_obj
            .get("current_heating_setpoint")
            .or_else(|| state_obj.get("occupied_heating_setpoint"))
            .and_then(Value::as_f64)
        {
            obj.insert("target".to_string(), json!(target));
        }
        if let Some(current) = state_obj.get("local_temperature").and_then(Value::as_f64) {
            obj.insert("current".to_string(), json!(current));
        }
        if let Some(rs) = state_obj.get("running_state").and_then(Value::as_str) {
            let action = match rs.to_ascii_lowercase().as_str() {
                "heat" | "heating" => "Heating",
                "cool" | "cooling" => "Cooling",
                "idle" => "Idle",
                _ => rs,
            };
            obj.insert("action".to_string(), json!(action));
        }
    }
    out
}

pub fn build_z2m_command_payload(cmd: &EntityCommand) -> Result<Value> {
    match cmd.action.as_str() {
        "turn_on" => Ok(json!({ "state": "ON" })),
        "turn_off" => Ok(json!({ "state": "OFF" })),
        "toggle" => Ok(json!({ "state": "TOGGLE" })),
        "lock" => Ok(json!({ "state": "LOCK" })),
        "unlock" => Ok(json!({ "state": "UNLOCK" })),
        "open" => Ok(json!({ "state": "OPEN" })),
        "close" => Ok(json!({ "state": "CLOSE" })),
        "stop" => Ok(json!({ "state": "STOP" })),
        "set_brightness" => {
            let pct = cmd
                .params
                .get("brightness")
                .and_then(Value::as_f64)
                .unwrap_or(100.0)
                .clamp(0.0, 100.0);
            if pct <= 0.0 {
                Ok(json!({ "state": "OFF" }))
            } else {
                Ok(json!({ "state": "ON", "brightness": ((pct / 100.0) * 254.0).round() }))
            }
        }
        "set_temperature" => {
            let temp = cmd
                .params
                .get("temperature")
                .and_then(Value::as_f64)
                .ok_or_else(|| anyhow!("missing 'temperature' param"))?;
            Ok(json!({ "current_heating_setpoint": temp }))
        }
        "set_position" => {
            let pos = cmd
                .params
                .get("position")
                .and_then(Value::as_f64)
                .ok_or_else(|| anyhow!("missing 'position' param"))?
                .clamp(0.0, 100.0);
            Ok(json!({ "position": pos.round() }))
        }
        _ => Ok(json!(cmd.params)),
    }
}

pub fn slugify(input: &str) -> String {
    input
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

pub fn parse_z2m_exposes(dev: &Value, dev_id: &str, _base_topic: &str) -> Vec<Entity> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let now = Utc::now();
    let friendly = dev
        .get("friendly_name")
        .and_then(|v| v.as_str())
        .unwrap_or(dev_id);
    let slug = slugify(friendly);
    let Some(exposes) = dev
        .pointer("/definition/exposes")
        .and_then(|v| v.as_array())
    else {
        return out;
    };

    for exp in exposes {
        collect_z2m_expose(exp, &slug, friendly, dev_id, now, &mut seen, &mut out);
    }
    out
}

fn collect_z2m_expose(
    exp: &Value,
    slug: &str,
    friendly: &str,
    dev_id: &str,
    now: chrono::DateTime<Utc>,
    seen: &mut HashSet<String>,
    out: &mut Vec<Entity>,
) {
    let kind = exp.get("type").and_then(|v| v.as_str()).unwrap_or("");
    match kind {
        "light" | "switch" | "cover" | "lock" | "climate" => {
            let (domain, default_state, caps, unit) = match kind {
                "light" => {
                    let mut c = vec!["on_off".to_string()];
                    if let Some(features) = exp.get("features").and_then(|v| v.as_array()) {
                        for f in features {
                            match f.get("property").and_then(|p| p.as_str()) {
                                Some("brightness") => c.push("brightness".to_string()),
                                Some("color_temp") => c.push("color_temp".to_string()),
                                _ => {}
                            }
                        }
                    }
                    let u = c
                        .iter()
                        .any(|cap| cap == "brightness")
                        .then(|| "%".to_string());
                    (Domain::Light, "off", c, u)
                }
                "switch" => (Domain::Switch, "off", vec!["on_off".to_string()], None),
                "cover" => (
                    Domain::Cover,
                    "closed",
                    vec!["open_close".to_string(), "position".to_string()],
                    Some("%".to_string()),
                ),
                "lock" => (Domain::Lock, "locked", vec!["lock".to_string()], None),
                _ => (
                    Domain::Climate,
                    "auto",
                    vec!["setpoint".to_string()],
                    Some("°C".to_string()),
                ),
            };
            let id = format!("{kind}.{slug}");
            if seen.insert(id.clone()) {
                out.push(Entity {
                    id,
                    device_id: dev_id.to_string(),
                    area_id: None,
                    bridge_id: "zigbee_mqtt".to_string(),
                    protocol: Protocol::Zigbee,
                    name: friendly.to_string(),
                    domain,
                    state: default_state.to_string(),
                    numeric_value: None,
                    unit,
                    attributes: json!({ "friendly_name": friendly }),
                    capabilities: caps,
                    last_changed: now,
                    last_updated: now,
                });
            }
        }
        "numeric" => {
            let prop = exp
                .get("property")
                .and_then(|v| v.as_str())
                .unwrap_or("value");
            let unit = exp.get("unit").and_then(|v| v.as_str()).map(String::from);
            let id = format!("sensor.{slug}_{prop}");
            if seen.insert(id.clone()) {
                out.push(Entity {
                    id,
                    device_id: dev_id.to_string(),
                    area_id: None,
                    bridge_id: "zigbee_mqtt".to_string(),
                    protocol: Protocol::Zigbee,
                    name: format!("{friendly} {prop}"),
                    domain: Domain::Sensor,
                    state: "0".to_string(),
                    numeric_value: None,
                    unit,
                    attributes: json!({ "property": prop }),
                    capabilities: vec![],
                    last_changed: now,
                    last_updated: now,
                });
            }
        }
        "binary" => {
            let prop = exp
                .get("property")
                .and_then(|v| v.as_str())
                .unwrap_or("binary");
            let id = format!("binary_sensor.{slug}_{prop}");
            if seen.insert(id.clone()) {
                out.push(Entity {
                    id,
                    device_id: dev_id.to_string(),
                    area_id: None,
                    bridge_id: "zigbee_mqtt".to_string(),
                    protocol: Protocol::Zigbee,
                    name: format!("{friendly} {prop}"),
                    domain: Domain::BinarySensor,
                    state: "off".to_string(),
                    numeric_value: Some(0.0),
                    unit: None,
                    attributes: json!({ "property": prop }),
                    capabilities: vec![],
                    last_changed: now,
                    last_updated: now,
                });
            }
        }
        _ => {}
    }

    if kind != "light"
        && let Some(features) = exp.get("features").and_then(|v| v.as_array())
    {
        for sub in features {
            collect_z2m_expose(sub, slug, friendly, dev_id, now, seen, out);
        }
    }
}

pub fn parse_ha_discovery(topic: &str, cfg: &Value) -> Option<(Device, Entity, Option<String>)> {
    let parts: Vec<&str> = topic.split('/').collect();
    if parts.len() < 4 {
        return None;
    }
    let comp = parts[1];
    let obj_id = parts[parts.len() - 2];
    let domain = match comp {
        "light" => Domain::Light,
        "switch" => Domain::Switch,
        "sensor" => Domain::Sensor,
        "binary_sensor" => Domain::BinarySensor,
        "climate" => Domain::Climate,
        "cover" => Domain::Cover,
        "lock" => Domain::Lock,
        _ => return None,
    };
    let now = Utc::now();
    let name = cfg
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(obj_id)
        .to_string();
    let dev_id = cfg
        .pointer("/device/identifiers/0")
        .and_then(|v| v.as_str())
        .map_or_else(
            || format!("mqtt_{obj_id}"),
            |s| format!("mqtt_{}", slugify(s)),
        );
    let device = Device {
        id: dev_id.clone(),
        name: cfg
            .pointer("/device/name")
            .and_then(|v| v.as_str())
            .unwrap_or(&name)
            .to_string(),
        area_id: None,
        protocol: Protocol::Mqtt,
        bridge_id: "zigbee_mqtt".to_string(),
        manufacturer: cfg
            .pointer("/device/manufacturer")
            .and_then(|v| v.as_str())
            .unwrap_or("MQTT")
            .to_string(),
        model: cfg
            .pointer("/device/model")
            .and_then(|v| v.as_str())
            .unwrap_or("HA Discovery")
            .to_string(),
        sw_version: "1.0".to_string(),
        ieee_or_node_id: obj_id.to_string(),
        status: DeviceStatus::Online,
        lqi: None,
        battery_pct: None,
        last_seen: now,
        metadata: json!({}),
    };

    let entity = Entity {
        id: format!("{comp}.{}", slugify(obj_id)),
        device_id: dev_id,
        area_id: None,
        bridge_id: "zigbee_mqtt".to_string(),
        protocol: Protocol::Mqtt,
        name,
        domain,
        state: "unknown".to_string(),
        numeric_value: None,
        unit: cfg
            .get("unit_of_measurement")
            .and_then(|v| v.as_str())
            .map(String::from),
        attributes: json!({
            "state_topic": cfg.get("state_topic"),
            "device_class": cfg.get("device_class"),
            "state_class": cfg.get("state_class"),
            "entity_category": cfg.get("entity_category"),
        }),
        capabilities: if cfg.get("command_topic").is_some() {
            vec!["on_off".to_string()]
        } else {
            vec![]
        },
        last_changed: now,
        last_updated: now,
    };
    let cmd_topic = cfg
        .get("command_topic")
        .and_then(|v| v.as_str())
        .map(String::from);
    Some((device, entity, cmd_topic))
}

#[async_trait]
impl ProtocolBridge for ZigbeeMqttBridge {
    fn id(&self) -> &str {
        &self.id
    }

    fn protocol(&self) -> Protocol {
        Protocol::Zigbee
    }

    async fn info(&self) -> BridgeInfo {
        self.info.read().await.clone()
    }

    async fn start(self: Arc<Self>, ctx: BridgeContext) {
        ctx.registry.upsert_bridge(self.info().await).await;
        if !self.cfg.enabled {
            return;
        }
        while !ctx.shutdown.is_cancelled() {
            match self.run_mqtt(&ctx).await {
                Ok(()) => {
                    if ctx.shutdown.is_cancelled() {
                        break;
                    }
                    info!("MQTT loop ended, reconnecting");
                }
                Err(err) => {
                    warn!(error = %err, "MQTT broker unavailable");
                    self.update_status(
                        &ctx,
                        DeviceStatus::Degraded,
                        format!(
                            "No MQTT broker at {}:{} ({err})",
                            self.cfg.broker_host, self.cfg.broker_port
                        ),
                    )
                    .await;
                }
            }
            tokio::select! {
                () = ctx.shutdown.cancelled() => break,
                () = tokio::time::sleep(Duration::from_secs(5)) => {}
            }
        }
    }

    async fn execute(&self, cmd: &EntityCommand) -> Result<()> {
        let client = self
            .client
            .read()
            .await
            .clone()
            .ok_or_else(|| anyhow!("Zigbee2MQTT MQTT client is not connected"))?;
        let topic = self
            .entity_topics
            .read()
            .await
            .get(&cmd.entity_id)
            .cloned()
            .ok_or_else(|| anyhow!("no MQTT command topic for {}", cmd.entity_id))?;

        let payload = build_z2m_command_payload(cmd)?;
        client
            .publish(topic, QoS::AtLeastOnce, false, payload.to_string())
            .await?;
        Ok(())
    }

    async fn start_pairing(&self, req: PairingRequest) -> Result<PairingResponse> {
        let client = self.client.read().await.clone().ok_or_else(|| {
            anyhow!("Zigbee2MQTT is offline. Enable zigbee_mqtt and start Mosquitto + Zigbee2MQTT")
        })?;
        let duration = req.duration_sec.unwrap_or(120);
        let topic = format!("{}/bridge/request/permit_join", self.cfg.base_topic);
        let body = json!({ "time": duration });
        client
            .publish(topic, QoS::AtLeastOnce, false, body.to_string())
            .await?;
        Ok(PairingResponse {
            bridge_id: self.id.clone(),
            started: true,
            message: format!("Zigbee2MQTT permit_join opened for {duration} s"),
        })
    }
}
