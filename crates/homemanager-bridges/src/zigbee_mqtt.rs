use std::collections::HashMap;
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
    BridgeInfo, Device, DeviceStatus, Domain, Entity, EntityCommand, PairingRequest,
    PairingResponse, Protocol,
};

use crate::{BridgeContext, ProtocolBridge};

pub struct ZigbeeMqttBridge {
    id: String,
    cfg: ZigbeeMqttConfig,
    info: RwLock<BridgeInfo>,
    client: RwLock<Option<AsyncClient>>,
    entity_topics: RwLock<HashMap<String, String>>,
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
                    "Disabled in config/homemanager.yaml".to_string()
                },
                last_updated: now,
            }),
            cfg,
            client: RwLock::new(None),
            entity_topics: RwLock::new(HashMap::new()),
            device_names: RwLock::new(HashMap::new()),
        })
    }

    async fn update_status(&self, ctx: &BridgeContext, status: DeviceStatus, detail: String) {
        let mut info = self.info.write().await;
        info.status = status;
        info.detail = detail;
        info.last_updated = Utc::now();
        ctx.registry.upsert_bridge(info.clone()).await;
    }

    async fn run_mqtt(self: &Arc<Self>, ctx: &BridgeContext) -> Result<()> {
        let mut opts = MqttOptions::new(
            "homemanager-core",
            &self.cfg.broker_host,
            self.cfg.broker_port,
        );
        opts.set_keep_alive(Duration::from_secs(30));
        if let (Some(u), Some(p)) = (&self.cfg.username, &self.cfg.password) {
            opts.set_credentials(u, p);
        }

        let (client, mut eventloop) = AsyncClient::new(opts, 128);
        *self.client.write().await = Some(client.clone());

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

        self.update_status(
            ctx,
            DeviceStatus::Online,
            "Subscribed to Zigbee2MQTT & HA Discovery".into(),
        )
        .await;

        loop {
            match eventloop.poll().await {
                Ok(Event::Incoming(Incoming::Publish(p))) => {
                    let payload = String::from_utf8_lossy(&p.payload);
                    self.handle_publish(ctx, &p.topic, &payload).await;
                }
                Ok(_) => {}
                Err(err) => {
                    *self.client.write().await = None;
                    return Err(err.into());
                }
            }
        }
    }

    async fn handle_publish(&self, ctx: &BridgeContext, topic: &str, payload: &str) {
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
            }
            return;
        }

        if topic.starts_with(&format!("{}/", self.cfg.ha_discovery_prefix))
            && topic.ends_with("/config")
        {
            if let Ok(cfg) = serde_json::from_str::<Value>(payload) {
                self.ingest_ha_discovery(ctx, topic, &cfg).await;
            }
            return;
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
        let device = Device {
            id: dev_id.clone(),
            name: friendly.to_string(),
            area_id: None,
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
        ctx.registry.upsert_device(device.clone()).await;
        let _ = ctx.store.upsert_device(&device).await;
        self.device_names
            .write()
            .await
            .insert(friendly.to_string(), dev_id.clone());

        for entity in parse_z2m_exposes(dev, &dev_id, &self.cfg.base_topic) {
            let cmd_topic = format!("{}/{}/set", self.cfg.base_topic, friendly);
            self.entity_topics
                .write()
                .await
                .insert(entity.id.clone(), cmd_topic);
            ctx.registry.upsert_entity(entity.clone()).await;
            let _ = ctx.store.upsert_entity(&entity).await;
        }
    }

    async fn ingest_ha_discovery(&self, ctx: &BridgeContext, topic: &str, cfg: &Value) {
        if let Some((device, entity, cmd_topic)) = parse_ha_discovery(topic, cfg) {
            ctx.registry.upsert_device(device.clone()).await;
            let _ = ctx.store.upsert_device(&device).await;
            if let Some(ct) = cmd_topic {
                self.entity_topics
                    .write()
                    .await
                    .insert(entity.id.clone(), ct);
            }
            ctx.registry.upsert_entity(entity.clone()).await;
            let _ = ctx.store.upsert_entity(&entity).await;
        }
    }

    async fn apply_z2m_state(&self, ctx: &BridgeContext, friendly: &str, state_obj: &Value) {
        let slug = slugify(friendly);
        if let Some(state_str) = state_obj.get("state").and_then(|v| v.as_str()) {
            let norm = state_str.to_lowercase();
            for prefix in ["light", "switch"] {
                let id = format!("{prefix}.{slug}");
                let _ = ctx
                    .registry
                    .update_entity_state(&id, norm.clone(), None, Some(state_obj.clone()), &self.id)
                    .await;
            }
        }
        for (prop, unit) in [
            ("temperature", "°C"),
            ("humidity", "%"),
            ("power", "W"),
            ("co2", "ppm"),
            ("illuminance", "lx"),
            ("battery", "%"),
        ] {
            if let Some(v) = state_obj.get(prop).and_then(Value::as_f64) {
                let id = format!("sensor.{slug}_{prop}");
                let _ = ctx
                    .registry
                    .update_entity_state(
                        &id,
                        format!("{v}"),
                        Some(v),
                        Some(json!({ "unit": unit })),
                        &self.id,
                    )
                    .await;
            }
        }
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
        let kind = exp.get("type").and_then(|v| v.as_str()).unwrap_or("");
        match kind {
            "light" | "switch" => {
                let domain = if kind == "light" {
                    Domain::Light
                } else {
                    Domain::Switch
                };
                out.push(Entity {
                    id: format!("{kind}.{slug}"),
                    device_id: dev_id.to_string(),
                    area_id: None,
                    bridge_id: "zigbee_mqtt".to_string(),
                    protocol: Protocol::Zigbee,
                    name: friendly.to_string(),
                    domain,
                    state: "off".to_string(),
                    numeric_value: None,
                    unit: None,
                    attributes: json!({ "friendly_name": friendly }),
                    capabilities: vec!["on_off".to_string()],
                    last_changed: now,
                    last_updated: now,
                });
            }
            "numeric" => {
                let prop = exp
                    .get("property")
                    .and_then(|v| v.as_str())
                    .unwrap_or("value");
                let unit = exp.get("unit").and_then(|v| v.as_str()).map(String::from);
                out.push(Entity {
                    id: format!("sensor.{slug}_{prop}"),
                    device_id: dev_id.to_string(),
                    area_id: None,
                    bridge_id: "zigbee_mqtt".to_string(),
                    protocol: Protocol::Zigbee,
                    name: format!("{friendly} {prop}"),
                    domain: Domain::Sensor,
                    state: "0".to_string(),
                    numeric_value: Some(0.0),
                    unit,
                    attributes: json!({ "property": prop }),
                    capabilities: vec![],
                    last_changed: now,
                    last_updated: now,
                });
            }
            "binary" => {
                let prop = exp
                    .get("property")
                    .and_then(|v| v.as_str())
                    .unwrap_or("binary");
                out.push(Entity {
                    id: format!("binary_sensor.{slug}_{prop}"),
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
            _ => {}
        }
    }
    out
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
        loop {
            match self.run_mqtt(&ctx).await {
                Ok(()) => info!("MQTT loop ended, reconnecting"),
                Err(err) => {
                    warn!(error = %err, "MQTT broker unavailable");
                    self.update_status(
                        &ctx,
                        DeviceStatus::Degraded,
                        format!("Disconnected: {err}"),
                    )
                    .await;
                }
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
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

        let payload = match cmd.action.as_str() {
            "turn_on" => json!({ "state": "ON" }),
            "turn_off" => json!({ "state": "OFF" }),
            "toggle" => json!({ "state": "TOGGLE" }),
            "set_brightness" => {
                let pct = cmd
                    .params
                    .get("brightness")
                    .and_then(Value::as_f64)
                    .unwrap_or(100.0);
                json!({ "state": "ON", "brightness": ((pct / 100.0) * 254.0).round() })
            }
            _ => json!(cmd.params),
        };
        client
            .publish(topic, QoS::AtLeastOnce, false, payload.to_string())
            .await?;
        Ok(())
    }

    async fn start_pairing(&self, req: PairingRequest) -> Result<PairingResponse> {
        let client = self
            .client
            .read()
            .await
            .clone()
            .ok_or_else(|| anyhow!("Zigbee2MQTT is offline — enable zigbee_mqtt in homemanager.yaml and start Mosquitto + Zigbee2MQTT"))?;
        let duration = req.duration_sec.unwrap_or(120);
        let topic = format!("{}/bridge/request/permit_join", self.cfg.base_topic);
        let body = json!({ "value": true, "time": duration });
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
