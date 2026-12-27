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

use homemanager_core::naming::{
    META_SOURCE_NAME, describe_device, is_machine_name, property_label, unique_name,
};

use crate::{BridgeContext, ProtocolBridge, Retry};

/// Largest MQTT message taken or sent.
const MAX_PACKET: usize = 32 * 1024 * 1024;
/// Everything but the device list is small, and what a device sends is stored with each reading.
const MAX_STATE: usize = 256 * 1024;

/// A topic a device or a stranger named: no wildcard, nothing internal to the broker.
pub(crate) fn is_plain_topic(topic: &str) -> bool {
    (1..=250).contains(&topic.len())
        && !topic.starts_with(['$', '/'])
        && !topic.contains(|c: char| c == '+' || c == '#' || c.is_control())
}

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
    /// Topic name of a device to the stem of its entity ids, which never changes.
    slugs: RwLock<HashMap<String, String>>,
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
                failing_since: None,
                next_try: None,
                last_updated: now,
            }),
            cfg,
            client: RwLock::new(None),
            entity_topics: RwLock::new(HashMap::new()),
            ha_state_topics: RwLock::new(HashMap::new()),
            known_devices: RwLock::new(HashSet::new()),
            known_entities: RwLock::new(HashSet::new()),
            device_names: RwLock::new(HashMap::new()),
            slugs: RwLock::new(HashMap::new()),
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

    async fn persist_device(&self, ctx: &BridgeContext, device: &Device) -> Device {
        self.known_devices.write().await.insert(device.id.clone());
        ctx.save_device(device.clone()).await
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
            .subscribe(format!("{base}/bridge/event"), QoS::AtLeastOnce)
            .await?;
        client
            .subscribe(format!("{base}/+/availability"), QoS::AtLeastOnce)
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
        // A broker throws out the first of two clients with the same id, so every start has its own.
        let client_id = format!(
            "homemanager-{}",
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        );
        let mut opts = MqttOptions::new(client_id, &self.cfg.broker_host, self.cfg.broker_port);
        opts.set_keep_alive(Duration::from_secs(30));
        // The device list of Zigbee2MQTT comes in one message, several kilobytes per device. The
        // default limit of 10 KB ended the connection as soon as a few devices were paired.
        opts.set_max_packet_size(MAX_PACKET, MAX_PACKET);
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
                        "Connected to the MQTT broker".into(),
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
        if payload.len() > MAX_STATE && topic != format!("{base}/bridge/devices") {
            warn!(topic, bytes = payload.len(), "MQTT message is too large");
            return;
        }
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
            self.update_status(ctx, status, format!("Zigbee2MQTT is {state}"))
                .await;
            return;
        }

        if topic == format!("{base}/bridge/devices") {
            if let Ok(devices) = serde_json::from_str::<Vec<Value>>(payload) {
                for dev in &devices {
                    self.ingest_z2m_device(ctx, dev).await;
                }
                self.mark_absent(ctx, &devices).await;
                self.refresh_counts(ctx).await;
            }
            return;
        }

        if topic == format!("{base}/bridge/event") {
            if let Ok(event) = serde_json::from_str::<Value>(payload) {
                self.handle_event(ctx, &event).await;
                self.refresh_counts(ctx).await;
            }
            return;
        }

        if let Some(friendly) = topic
            .strip_prefix(&format!("{base}/"))
            .and_then(|t| t.strip_suffix("/availability"))
        {
            self.apply_availability(ctx, friendly, payload).await;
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

        let text = |ptr: &str| {
            dev.pointer(ptr)
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
        };
        let model = text("/definition/model").or_else(|| text("/model_id"));
        let vendor = text("/definition/vendor").or_else(|| text("/manufacturer"));
        let described = dev.pointer("/definition/exposes").is_some();

        let dev_id = z2m_device_id(ieee);
        let known = ctx.registry.get_device(&dev_id).await;
        let named_there = !is_machine_name(friendly);
        let default_name = if named_there {
            friendly.to_string()
        } else {
            self.default_name(ctx, dev, &dev_id, known.as_ref(), described)
                .await
        };
        // Ids of entities are used in automations, dashboards and the history: once given they
        // stay, whatever the device is called later.
        let slug = known
            .as_ref()
            .and_then(|d| {
                d.metadata
                    .get("slug")
                    .or_else(|| d.metadata.get("friendly_name"))
            })
            .and_then(Value::as_str)
            .filter(|_| {
                known
                    .as_ref()
                    .is_some_and(|d| d.metadata.get("joining").is_none_or(|j| j != true))
            })
            .map_or_else(
                || {
                    if named_there {
                        slugify(friendly)
                    } else {
                        let tail = &ieee[ieee.len().saturating_sub(4)..];
                        slugify(&format!("{default_name}_{tail}"))
                    }
                },
                slugify,
            );

        let device = Device {
            id: dev_id.clone(),
            name: default_name.clone(),
            area_id: None,
            protocol: Protocol::Zigbee,
            bridge_id: self.id.clone(),
            manufacturer: vendor.unwrap_or("Unknown").to_string(),
            model: model.unwrap_or("Unknown").to_string(),
            sw_version: text("/software_build_id").unwrap_or_default().to_string(),
            ieee_or_node_id: ieee.to_string(),
            status: match &known {
                _ if !described => DeviceStatus::Pairing,
                // Known since this start: the availability topic says more than the list.
                Some(d) if self.known_devices.read().await.contains(&dev_id) => match d.status {
                    DeviceStatus::Pairing => DeviceStatus::Online,
                    s => s,
                },
                _ => DeviceStatus::Online,
            },
            lqi: None,
            battery_pct: None,
            last_seen: known.as_ref().map_or_else(Utc::now, |d| d.last_seen),
            metadata: json!({
                "friendly_name": friendly,
                "joining": !described,
                "slug": slug,
                "description": text("/definition/description"),
                "power_source": text("/power_source"),
            }),
        };
        self.persist_device(ctx, &device).await;
        self.device_names
            .write()
            .await
            .insert(friendly.to_string(), dev_id.clone());
        self.slugs
            .write()
            .await
            .insert(friendly.to_string(), slug.clone());

        let cmd_topic = format!("{}/{}/set", self.cfg.base_topic, friendly);
        for mut entity in parse_z2m_exposes_as(dev, &dev_id, &slug, &default_name) {
            // The list describes the device; what it last reported stays.
            if let Some(existing) = ctx.registry.get_entity(&entity.id).await {
                entity.state = existing.state;
                entity.numeric_value = existing.numeric_value;
                entity.last_changed = existing.last_changed;
                entity.last_updated = existing.last_updated;
                if let (Some(old), Some(new)) = (
                    existing.attributes.as_object(),
                    entity.attributes.as_object_mut(),
                ) {
                    for (k, v) in old {
                        new.entry(k.clone()).or_insert_with(|| v.clone());
                    }
                }
            }
            if !entity.capabilities.is_empty() {
                self.entity_topics
                    .write()
                    .await
                    .insert(entity.id.clone(), cmd_topic.clone());
            }
            self.persist_entity(ctx, &entity).await;
        }
        // Before 0.9.14 the state of a switch was listed a second time as a sensor. Automations
        // may use it, so it stays, but only among the details of the device.
        if let Some(mut twin) = ctx
            .registry
            .get_entity(&format!("binary_sensor.{slug}_state"))
            .await
            && !described_as_sensor(dev)
        {
            twin.attributes["entity_category"] = json!("diagnostic");
            self.persist_entity(ctx, &twin).await;
        }
    }

    /// "Climate sensor" for a device that only has an address, numbered when there are several.
    async fn default_name(
        &self,
        ctx: &BridgeContext,
        dev: &Value,
        dev_id: &str,
        known: Option<&Device>,
        described: bool,
    ) -> String {
        if !described {
            return "New Zigbee device".to_string();
        }
        // The name it got the first time, unless that was an address or the placeholder.
        if let Some(name) = known
            .filter(|d| d.metadata.get("joining").is_some_and(|j| j == false))
            .and_then(|d| d.metadata.get(META_SOURCE_NAME))
            .and_then(Value::as_str)
            .filter(|n| !is_machine_name(n))
        {
            return name.to_string();
        }
        let mut props = Vec::new();
        if let Some(list) = dev.pointer("/definition/exposes").and_then(Value::as_array) {
            expose_names(list, &mut props);
        }
        let others: Vec<String> = ctx
            .registry
            .list_devices()
            .await
            .into_iter()
            .filter(|d| d.id != dev_id)
            .map(|d| d.name)
            .collect();
        unique_name(describe_device(&props), others.iter().map(String::as_str))
    }

    /// Devices that `Zigbee2MQTT` no longer lists have left the network.
    async fn mark_absent(&self, ctx: &BridgeContext, listed: &[Value]) {
        let listed: HashSet<String> = listed
            .iter()
            .filter_map(|d| d.get("ieee_address").and_then(Value::as_str))
            .map(z2m_device_id)
            .collect();
        for mut dev in ctx.registry.list_devices().await {
            if dev.protocol == Protocol::Zigbee
                && dev.bridge_id == self.id
                && !listed.contains(&dev.id)
                && dev.status != DeviceStatus::Offline
            {
                dev.status = DeviceStatus::Offline;
                self.known_devices.write().await.remove(&dev.id);
                ctx.save_device(dev).await;
            }
        }
    }

    /// Joining and leaving, as it happens: a device shows up before all its details are read.
    async fn handle_event(&self, ctx: &BridgeContext, event: &Value) {
        let data = event.get("data").cloned().unwrap_or_default();
        let Some(ieee) = data.get("ieee_address").and_then(Value::as_str) else {
            return;
        };
        let known = ctx.registry.get_device(&z2m_device_id(ieee)).await;
        match event.get("type").and_then(Value::as_str) {
            Some("device_joined") if known.is_none() => self.ingest_z2m_device(ctx, &data).await,
            Some("device_interview") => {
                let status = data.get("status").and_then(Value::as_str);
                if status == Some("successful") {
                    // The complete entry follows in the device list.
                    ctx.registry
                        .append_log("info", &self.id, format!("Read the details of {ieee}"))
                        .await;
                } else if status == Some("failed") {
                    ctx.registry
                        .append_log(
                            "warn",
                            &self.id,
                            format!("Could not read the details of {ieee}. Pair it again, closer to the antenna."),
                        )
                        .await;
                }
            }
            Some("device_leave") => {
                if let Some(mut dev) = known {
                    dev.status = DeviceStatus::Offline;
                    let dev = ctx.save_device(dev).await;
                    ctx.registry
                        .append_log("warn", &self.id, format!("{} left the network", dev.name))
                        .await;
                }
            }
            _ => {}
        }
    }

    /// `online` / `offline`, plain or as `{"state": …}`.
    async fn apply_availability(&self, ctx: &BridgeContext, friendly: &str, payload: &str) {
        let Some(dev_id) = self.device_names.read().await.get(friendly).cloned() else {
            return;
        };
        let state = serde_json::from_str::<Value>(payload)
            .ok()
            .and_then(|v| v.get("state").and_then(Value::as_str).map(String::from))
            .unwrap_or_else(|| payload.trim().to_string());
        let status = match state.as_str() {
            "online" => DeviceStatus::Online,
            "offline" => DeviceStatus::Offline,
            _ => return,
        };
        if let Some(mut dev) = ctx.registry.get_device(&dev_id).await
            && dev.status != status
        {
            dev.status = status;
            ctx.save_device(dev).await;
        }
    }

    async fn ingest_ha_discovery(
        &self,
        ctx: &BridgeContext,
        topic: &str,
        cfg: &Value,
        client: &AsyncClient,
    ) {
        // Zigbee2MQTT announces its own devices here too; they are already known from its list.
        let own = cfg
            .pointer("/device/identifiers/0")
            .and_then(Value::as_str)
            .is_some_and(|id| id.starts_with("zigbee2mqtt_"));
        if own {
            return;
        }
        // Nobody may have commands sent to the devices or the settings of Zigbee2MQTT this way.
        let own_topics = format!("{}/", self.cfg.base_topic);
        let named = |key: &str| cfg.get(key).and_then(Value::as_str);
        let refused = named("command_topic")
            .is_some_and(|t| !is_plain_topic(t) || t.starts_with(&own_topics))
            || named("state_topic").is_some_and(|t| !is_plain_topic(t));
        if refused {
            warn!(topic, "left out: it names a topic that is not its own");
            return;
        }
        if let Some((device, entity, cmd_topic)) = parse_ha_discovery(topic, cfg) {
            // An id without a prefix could be the one of a lock of another connection.
            if let Some(known) = ctx.registry.get_entity(&entity.id).await
                && known.protocol != Protocol::Mqtt
                && ctx.registry.get_device(&known.device_id).await.is_some()
            {
                warn!(topic, entity = %entity.id, "left out: it belongs to another device");
                return;
            }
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
        let slug = self
            .slugs
            .read()
            .await
            .get(friendly)
            .cloned()
            .unwrap_or_else(|| slugify(friendly));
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
            if dev.status == DeviceStatus::Offline {
                dev.status = DeviceStatus::Online;
            }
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
        // Every other reading; ones the device does not expose have no entity and are skipped.
        let Some(values) = state_obj.as_object() else {
            return;
        };
        for (prop, value) in values {
            if let Some(v) = value.as_f64() {
                let id = format!("sensor.{slug}_{prop}");
                self.record_state_update(ctx, &id, format!("{v}"), Some(v), None)
                    .await;
            } else if let Some(on) = binary_state(prop, value) {
                let id = format!("binary_sensor.{slug}_{prop}");
                self.record_state_update(
                    ctx,
                    &id,
                    if on { "on" } else { "off" }.to_string(),
                    Some(if on { 1.0 } else { 0.0 }),
                    None,
                )
                .await;
            }
        }
    }
}

fn z2m_device_id(ieee: &str) -> String {
    format!("z2m_{}", ieee.trim_start_matches("0x"))
}

/// Kinds and properties a device exposes, including the parts of a light or thermostat.
fn expose_names<'a>(exposes: &'a [Value], out: &mut Vec<&'a str>) {
    for exp in exposes {
        for key in ["type", "property"] {
            if let Some(v) = exp.get(key).and_then(Value::as_str) {
                out.push(v);
            }
        }
        if let Some(features) = exp.get("features").and_then(Value::as_array) {
            expose_names(features, out);
        }
    }
}

/// On means "something is up". A door contact reports the opposite: true while it is shut.
fn binary_state(prop: &str, value: &Value) -> Option<bool> {
    let raw = match value {
        Value::Bool(b) => *b,
        Value::String(s) if s.eq_ignore_ascii_case("on") || s.eq_ignore_ascii_case("lock") => true,
        Value::String(s) if s.eq_ignore_ascii_case("off") || s.eq_ignore_ascii_case("unlock") => {
            false
        }
        _ => return None,
    };
    Some(if prop == "contact" { !raw } else { raw })
}

fn device_class(prop: &str) -> Option<&'static str> {
    Some(match prop {
        "contact" => "door",
        "occupancy" => "motion",
        "presence" => "presence",
        "water_leak" => "moisture",
        "smoke" => "smoke",
        "tamper" => "tamper",
        "battery_low" | "battery" => "battery",
        "temperature" | "local_temperature" | "device_temperature" => "temperature",
        "humidity" => "humidity",
        "power" => "power",
        "energy" => "energy",
        "voltage" => "voltage",
        "current" => "current",
        "co2" => "carbon_dioxide",
        "illuminance" => "illuminance",
        "linkquality" => "signal_strength",
        _ => return None,
    })
}

/// About the device itself, not about the home.
fn is_diagnostic(prop: &str) -> bool {
    matches!(
        prop,
        "linkquality"
            | "battery"
            | "battery_low"
            | "voltage"
            | "tamper"
            | "device_temperature"
            | "power_outage_count"
            | "update_available"
    )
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
        "set_color_temp" => {
            let mireds = ["colorTempMireds", "mireds", "color_temp"]
                .iter()
                .find_map(|k| cmd.params.get(*k).and_then(Value::as_u64))
                .ok_or_else(|| anyhow!("missing 'mireds' param"))?;
            Ok(json!({ "color_temp": mireds }))
        }
        other => Err(anyhow!("unsupported action: {other}")),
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
    let friendly = dev
        .get("friendly_name")
        .and_then(|v| v.as_str())
        .unwrap_or(dev_id);
    parse_z2m_exposes_as(dev, dev_id, &slugify(friendly), friendly)
}

fn parse_z2m_exposes_as(dev: &Value, dev_id: &str, slug: &str, name: &str) -> Vec<Entity> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let now = Utc::now();
    let exposes = dev
        .pointer("/definition/exposes")
        .and_then(|v| v.as_array());
    for exp in exposes.into_iter().flatten() {
        collect_z2m_expose(exp, slug, name, dev_id, now, &mut seen, &mut out);
    }
    out
}

/// True when the device itself reports a plain `state` sensor, not only a switch that has one.
fn described_as_sensor(dev: &Value) -> bool {
    dev.pointer("/definition/exposes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|e| {
            e.get("type").and_then(Value::as_str) == Some("binary")
                && e.get("property").and_then(Value::as_str) == Some("state")
        })
}

fn reading_attributes(prop: &str) -> Value {
    let mut attrs = json!({ "property": prop, "label": property_label(prop) });
    if let Some(class) = device_class(prop) {
        attrs["device_class"] = json!(class);
    }
    if is_diagnostic(prop) {
        attrs["entity_category"] = json!("diagnostic");
    }
    attrs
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
                    name: format!("{friendly} {}", property_label(prop)),
                    domain: Domain::Sensor,
                    state: "unknown".to_string(),
                    numeric_value: None,
                    unit,
                    attributes: reading_attributes(prop),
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
                    name: format!("{friendly} {}", property_label(prop)),
                    domain: Domain::BinarySensor,
                    state: "unknown".to_string(),
                    numeric_value: None,
                    unit: None,
                    attributes: reading_attributes(prop),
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
            // The state of a switch, lock or blind is what its own entity already shows.
            if !kind.is_empty() && sub.get("property").and_then(Value::as_str) == Some("state") {
                continue;
            }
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
        metadata: cfg
            .pointer("/device/configuration_url")
            .map_or_else(|| json!({}), |url| json!({ "configuration_url": url })),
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
        let mut retry = Retry::default();
        while !ctx.shutdown.is_cancelled() {
            let mut wait = Retry::FIRST;
            match self.run_mqtt(&ctx).await {
                Ok(()) => {
                    if ctx.shutdown.is_cancelled() {
                        break;
                    }
                    info!("MQTT loop ended, reconnecting");
                }
                Err(err) => {
                    let what = format!(
                        "MQTT broker at {}:{}",
                        self.cfg.broker_host, self.cfg.broker_port
                    );
                    wait = retry.failed(&what, &err, self.info().await.status);
                    retry.mark(&mut *self.info.write().await);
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
                () = tokio::time::sleep(wait) => {}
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

#[cfg(test)]
mod tests {
    use super::*;
    use homemanager_core::CancellationToken;
    use homemanager_core::bus::EventBus;
    use homemanager_core::home::HomeBundle;
    use homemanager_core::registry::StateRegistry;
    use homemanager_db::memory::MemoryStore;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    const IEEE: &str = "0xa4c138773a52c993";

    fn publish(topic: &str, payload: &str) -> Vec<u8> {
        let mut len = 2 + topic.len() + payload.len();
        let mut out = vec![0x30];
        loop {
            let byte = u8::try_from(len % 128).unwrap();
            len /= 128;
            out.push(if len > 0 { byte | 0x80 } else { byte });
            if len == 0 {
                break;
            }
        }
        out.extend_from_slice(&u16::try_from(topic.len()).unwrap().to_be_bytes());
        out.extend_from_slice(topic.as_bytes());
        out.extend_from_slice(payload.as_bytes());
        out
    }

    fn device_list() -> String {
        json!([{
            "ieee_address": IEEE, "friendly_name": IEEE, "type": "EndDevice",
            "definition": {
                "vendor": "Tuya", "model": "ZTH01",
                // Longer than the 10 KB the MQTT client takes by default.
                "description": "x".repeat(40_000),
                "exposes": [
                    { "type": "numeric", "property": "temperature", "unit": "°C" },
                    { "type": "numeric", "property": "humidity", "unit": "%" },
                    { "type": "numeric", "property": "linkquality", "unit": "lqi" },
                    { "type": "binary", "property": "contact" }
                ]
            }
        }])
        .to_string()
    }

    #[tokio::test]
    async fn a_large_device_list_arrives_and_names_are_readable() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf).await.unwrap();
            s.write_all(&[0x20, 2, 0, 0]).await.unwrap();
            for msg in [
                publish("zigbee2mqtt/bridge/devices", &device_list()),
                publish(
                    &format!("zigbee2mqtt/{IEEE}"),
                    r#"{"temperature":21.5,"contact":true,"battery":80,"linkquality":120}"#,
                ),
                // The list comes again on every change and must not reset the readings.
                publish("zigbee2mqtt/bridge/devices", &device_list()),
            ] {
                s.write_all(&msg).await.unwrap();
            }
            while s.read(&mut buf).await.is_ok_and(|n| n > 0) {}
        });

        let registry = StateRegistry::new(
            EventBus::new(64),
            HomeBundle {
                areas: vec![],
                automations: vec![],
                scenes: vec![],
            },
        );
        let ctx = BridgeContext {
            registry: Arc::clone(&registry),
            store: Arc::new(MemoryStore::new()),
            shutdown: CancellationToken::new(),
        };
        let bridge = ZigbeeMqttBridge::new(ZigbeeMqttConfig {
            enabled: true,
            broker_host: "127.0.0.1".into(),
            broker_port: port,
            ..ZigbeeMqttConfig::default()
        });
        tokio::spawn(Arc::clone(&bridge).start(ctx.clone()));

        let id = "sensor.door_sensor_c993_temperature";
        for _ in 0..100 {
            if registry
                .get_entity(id)
                .await
                .is_some_and(|e| e.numeric_value.is_some())
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        let device = registry.list_devices().await.remove(0);
        // Contact counts as a door sensor before temperature does.
        assert_eq!(device.name, "Door sensor");
        assert_eq!(device.battery_pct, Some(80));
        let entities = registry.list_entities().await;
        let get = |id: &str| entities.iter().find(|e| e.id == id).cloned().unwrap();
        let temp = get("sensor.door_sensor_c993_temperature");
        assert_eq!(temp.name, "Door sensor Temperature");
        assert_eq!(temp.numeric_value, Some(21.5));
        assert_eq!(get("binary_sensor.door_sensor_c993_contact").state, "off");
        assert_eq!(bridge.info().await.status, DeviceStatus::Online);
        ctx.shutdown.cancel();
    }
}
