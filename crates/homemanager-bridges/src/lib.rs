pub mod esphome;
pub mod matter;
pub mod zigbee_mqtt;
pub mod zwave;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow};
use async_trait::async_trait;
use chrono::Utc;
use serde_json::json;
use tokio::sync::RwLock;
use tracing::warn;

use homemanager_core::CancellationToken;
use homemanager_core::automation::CommandExecutor;
use homemanager_core::config::{
    BridgesConfig, EsphomeBridgeConfig, MatterBridgeConfig, ZigbeeMqttConfig, ZwaveBridgeConfig,
};
use homemanager_core::energy::EnergySample;
use homemanager_core::model::{
    BridgeConfigRecord, BridgeInfo, Entity, EntityCommand, PairingRequest, PairingResponse,
    Protocol,
};
use homemanager_core::registry::StateRegistry;
use homemanager_db::StateStore;

use self::esphome::EsphomeBridge;
use self::matter::MatterBridge;
use self::zigbee_mqtt::ZigbeeMqttBridge;
use self::zwave::ZwaveBridge;

#[derive(Clone)]
pub struct BridgeContext {
    pub registry: Arc<StateRegistry>,
    pub store: Arc<dyn StateStore>,
    pub shutdown: CancellationToken,
}

#[async_trait]
pub trait ProtocolBridge: Send + Sync {
    fn id(&self) -> &str;
    fn protocol(&self) -> Protocol;
    async fn info(&self) -> BridgeInfo;
    async fn start(self: Arc<Self>, ctx: BridgeContext);
    async fn execute(&self, cmd: &EntityCommand) -> Result<()>;
    async fn start_pairing(&self, req: PairingRequest) -> Result<PairingResponse>;
}

pub struct BridgeManager {
    base_cfg: BridgesConfig,
    registry: Arc<StateRegistry>,
    store: Arc<dyn StateStore>,
    bridges: RwLock<HashMap<String, Arc<dyn ProtocolBridge>>>,
    tasks: RwLock<HashMap<String, CancellationToken>>,
    root_shutdown: RwLock<Option<CancellationToken>>,
}

impl BridgeManager {
    pub fn from_config(
        cfg: &BridgesConfig,
        registry: Arc<StateRegistry>,
        store: Arc<dyn StateStore>,
    ) -> Arc<Self> {
        let mut bridges: HashMap<String, Arc<dyn ProtocolBridge>> = HashMap::new();

        let matter: Arc<dyn ProtocolBridge> = MatterBridge::new(cfg.matter.clone());
        bridges.insert(matter.id().to_string(), matter);

        let zigbee: Arc<dyn ProtocolBridge> = ZigbeeMqttBridge::new(cfg.zigbee_mqtt.clone());
        bridges.insert(zigbee.id().to_string(), zigbee);

        let zwave: Arc<dyn ProtocolBridge> = ZwaveBridge::new(cfg.zwave.clone());
        bridges.insert(zwave.id().to_string(), zwave);

        let esphome: Arc<dyn ProtocolBridge> = EsphomeBridge::new(cfg.esphome.clone());
        bridges.insert(esphome.id().to_string(), esphome);

        Arc::new(Self {
            base_cfg: cfg.clone(),
            registry,
            store,
            bridges: RwLock::new(bridges),
            tasks: RwLock::new(HashMap::new()),
            root_shutdown: RwLock::new(None),
        })
    }

    pub async fn from_config_and_store(
        cfg: &BridgesConfig,
        registry: Arc<StateRegistry>,
        store: Arc<dyn StateStore>,
    ) -> Arc<Self> {
        let mgr = Self::from_config(cfg, registry, Arc::clone(&store));
        match store.list_bridge_configs().await {
            Ok(records) => {
                let mut map = mgr.bridges.write().await;
                for rec in records {
                    match build_bridge_from_record(&mgr.base_cfg, Some(&rec), &rec.id) {
                        Ok(bridge) => {
                            map.insert(rec.id, bridge);
                        }
                        Err(err) => {
                            warn!(bridge = %rec.id, error = %err, "ignoring invalid stored bridge config");
                        }
                    }
                }
            }
            Err(err) => {
                warn!(error = %err, "failed to load stored bridge configs; using static config");
            }
        }
        mgr
    }

    pub async fn start_all(&self, shutdown: CancellationToken) {
        *self.root_shutdown.write().await = Some(shutdown.clone());
        let bridges: Vec<(String, Arc<dyn ProtocolBridge>)> = self
            .bridges
            .read()
            .await
            .iter()
            .map(|(k, v)| (k.clone(), Arc::clone(v)))
            .collect();
        for (id, bridge) in bridges {
            self.spawn_bridge_task(&id, bridge, &shutdown).await;
        }
    }

    async fn spawn_bridge_task(
        &self,
        id: &str,
        bridge: Arc<dyn ProtocolBridge>,
        root: &CancellationToken,
    ) {
        let child = root.child_token();
        if let Some(prev) = self
            .tasks
            .write()
            .await
            .insert(id.to_string(), child.clone())
        {
            prev.cancel();
        }
        let ctx = BridgeContext {
            registry: Arc::clone(&self.registry),
            store: Arc::clone(&self.store),
            shutdown: child,
        };
        tokio::spawn(async move {
            bridge.start(ctx).await;
        });
    }

    pub async fn default_config_records(&self) -> Vec<BridgeConfigRecord> {
        let now = Utc::now();
        let stored = self.store.list_bridge_configs().await.unwrap_or_default();
        let by_id: HashMap<String, BridgeConfigRecord> =
            stored.into_iter().map(|r| (r.id.clone(), r)).collect();

        ["matter", "zigbee_mqtt", "zwave", "esphome"]
            .into_iter()
            .map(|id| {
                if let Some(rec) = by_id.get(id) {
                    return rec.clone();
                }
                match id {
                    "matter" => BridgeConfigRecord {
                        id: "matter".to_string(),
                        protocol: Protocol::Matter,
                        endpoint: self.base_cfg.matter.ws_url.clone(),
                        enabled: self.base_cfg.matter.enabled,
                        config: serde_json::to_value(&self.base_cfg.matter)
                            .unwrap_or_else(|_| json!({})),
                        updated_at: now,
                    },
                    "zigbee_mqtt" => {
                        let mut z = self.base_cfg.zigbee_mqtt.clone();
                        z.password = None;
                        BridgeConfigRecord {
                            id: "zigbee_mqtt".to_string(),
                            protocol: Protocol::Zigbee,
                            endpoint: format!("mqtt://{}:{}", z.broker_host, z.broker_port),
                            enabled: z.enabled,
                            config: serde_json::to_value(&z).unwrap_or_else(|_| json!({})),
                            updated_at: now,
                        }
                    }
                    "zwave" => BridgeConfigRecord {
                        id: "zwave".to_string(),
                        protocol: Protocol::Zwave,
                        endpoint: self.base_cfg.zwave.ws_url.clone(),
                        enabled: self.base_cfg.zwave.enabled,
                        config: serde_json::to_value(&self.base_cfg.zwave)
                            .unwrap_or_else(|_| json!({})),
                        updated_at: now,
                    },
                    _ => BridgeConfigRecord {
                        id: "esphome".to_string(),
                        protocol: Protocol::Esphome,
                        endpoint: format!("{} node(s)", self.base_cfg.esphome.nodes.len()),
                        enabled: self.base_cfg.esphome.enabled,
                        config: serde_json::to_value(&self.base_cfg.esphome)
                            .unwrap_or_else(|_| json!({})),
                        updated_at: now,
                    },
                }
            })
            .collect()
    }

    pub async fn reload_bridge(&self, rec: BridgeConfigRecord) -> Result<BridgeInfo> {
        let bridge = build_bridge_from_record(&self.base_cfg, Some(&rec), &rec.id)?;
        let mut persisted = rec.clone();
        if let Some(obj) = persisted.config.as_object_mut() {
            obj.remove("password");
        }
        self.store.upsert_bridge_config(&persisted).await?;
        let id = rec.id.clone();
        self.bridges
            .write()
            .await
            .insert(id.clone(), Arc::clone(&bridge));

        let info = bridge.info().await;
        if let Some(root) = self.root_shutdown.read().await.clone() {
            self.spawn_bridge_task(&id, bridge, &root).await;
        } else {
            self.registry.upsert_bridge(info.clone()).await;
        }
        Ok(info)
    }

    pub async fn remove_bridge_override(&self, id: &str) -> Result<BridgeInfo> {
        let bridge = build_bridge_from_record(&self.base_cfg, None, id)?;
        self.store.delete_bridge_config(id).await?;
        self.bridges
            .write()
            .await
            .insert(id.to_string(), Arc::clone(&bridge));
        let info = bridge.info().await;
        if let Some(root) = self.root_shutdown.read().await.clone() {
            self.spawn_bridge_task(id, bridge, &root).await;
        } else {
            self.registry.upsert_bridge(info.clone()).await;
        }
        Ok(info)
    }

    pub fn spawn_energy_sampler(self: &Arc<Self>, shutdown: CancellationToken) {
        let registry = Arc::clone(&self.registry);
        let store = Arc::clone(&self.store);
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(60));
            loop {
                tokio::select! {
                    () = shutdown.cancelled() => break,
                    _ = tick.tick() => {}
                }
                let entities = registry.list_entities().await;
                if let Some(sample) = compute_energy_sample(&entities)
                    && let Err(err) = store.record_energy_sample(&sample).await
                {
                    warn!(error = %err, "failed to record energy sample");
                }
            }
        });
    }

    pub async fn start_pairing(
        &self,
        bridge_id: &str,
        req: PairingRequest,
    ) -> Result<PairingResponse> {
        let bridge = self
            .bridges
            .read()
            .await
            .get(bridge_id)
            .cloned()
            .ok_or_else(|| anyhow!("unknown bridge: {bridge_id}"))?;
        bridge.start_pairing(req).await
    }
}

pub fn compute_energy_sample(entities: &[Entity]) -> Option<EnergySample> {
    let find_role = |role: &str, fallback_id: &str| -> Option<f64> {
        entities
            .iter()
            .find(|e| {
                e.attributes.get("energy_role").and_then(|v| v.as_str()) == Some(role)
                    || e.id == fallback_id
            })
            .and_then(|e| e.numeric_value)
    };

    let home_direct = find_role("home", "sensor.home_power");
    let solar_opt = find_role("solar", "sensor.solar_power");
    let batt_opt = find_role("battery", "sensor.battery_power");
    let batt_soc = find_role("battery_soc", "sensor.battery_soc");
    let grid_opt = find_role("grid", "sensor.grid_power");

    let metered_sum: f64 = entities
        .iter()
        .filter(|e| e.attributes.get("energy_role").is_none())
        .filter_map(|e| match (e.unit.as_deref(), e.numeric_value) {
            (Some("W"), Some(v)) if v > 0.0 => Some(v),
            (Some("kW"), Some(v)) if v > 0.0 => Some(v * 1000.0),
            _ => None,
        })
        .sum();

    if home_direct.is_none()
        && solar_opt.is_none()
        && batt_opt.is_none()
        && grid_opt.is_none()
        && metered_sum <= 0.0
    {
        return None;
    }

    let home_w = home_direct.unwrap_or(metered_sum).max(0.0);
    let solar_w = solar_opt.unwrap_or(0.0).max(0.0);
    let (battery_discharge_w, battery_charge_w) = match batt_opt {
        Some(v) if v >= 0.0 => (v, 0.0),
        Some(v) => (0.0, -v),
        None => (0.0, 0.0),
    };
    let (grid_import_w, grid_export_w) = match grid_opt {
        Some(v) if v >= 0.0 => (v, 0.0),
        Some(v) => (0.0, -v),
        None => {
            let net = home_w + battery_charge_w - solar_w - battery_discharge_w;
            if net >= 0.0 { (net, 0.0) } else { (0.0, -net) }
        }
    };

    Some(EnergySample {
        recorded_at: Utc::now(),
        solar_w,
        home_w,
        grid_import_w,
        grid_export_w,
        battery_charge_w,
        battery_discharge_w,
        battery_soc_pct: batt_soc,
    })
}

fn build_bridge_from_record(
    base: &BridgesConfig,
    rec: Option<&BridgeConfigRecord>,
    id: &str,
) -> Result<Arc<dyn ProtocolBridge>> {
    match id {
        "matter" => {
            let mut cfg = rec
                .and_then(|r| serde_json::from_value::<MatterBridgeConfig>(r.config.clone()).ok())
                .unwrap_or_else(|| base.matter.clone());
            if let Some(r) = rec {
                cfg.enabled = r.enabled;
                if !r.endpoint.trim().is_empty() {
                    cfg.ws_url.clone_from(&r.endpoint);
                }
            }
            if cfg.enabled && !cfg.ws_url.starts_with("ws://") && !cfg.ws_url.starts_with("wss://")
            {
                return Err(anyhow!("matter.ws_url must be a ws:// or wss:// URL"));
            }
            Ok(MatterBridge::new(cfg))
        }
        "zigbee_mqtt" => {
            let mut cfg = rec
                .and_then(|r| serde_json::from_value::<ZigbeeMqttConfig>(r.config.clone()).ok())
                .unwrap_or_else(|| base.zigbee_mqtt.clone());
            if let Some(r) = rec {
                cfg.enabled = r.enabled;
                if !r.endpoint.trim().is_empty() && r.config.get("broker_host").is_none() {
                    let stripped = r.endpoint.trim().trim_start_matches("mqtt://");
                    if let Some((host, port_s)) = stripped.rsplit_once(':')
                        && let Ok(port) = port_s.parse::<u16>()
                    {
                        cfg.broker_host = host.to_string();
                        cfg.broker_port = port;
                    } else {
                        cfg.broker_host = stripped.to_string();
                    }
                }
            }
            if cfg.enabled && cfg.broker_host.trim().is_empty() {
                return Err(anyhow!("zigbee_mqtt.broker_host is required"));
            }
            Ok(ZigbeeMqttBridge::new(cfg))
        }
        "zwave" => {
            let mut cfg = rec
                .and_then(|r| serde_json::from_value::<ZwaveBridgeConfig>(r.config.clone()).ok())
                .unwrap_or_else(|| base.zwave.clone());
            if let Some(r) = rec {
                cfg.enabled = r.enabled;
                if !r.endpoint.trim().is_empty() {
                    cfg.ws_url.clone_from(&r.endpoint);
                }
            }
            if cfg.enabled && !cfg.ws_url.starts_with("ws://") && !cfg.ws_url.starts_with("wss://")
            {
                return Err(anyhow!("zwave.ws_url must be a ws:// or wss:// URL"));
            }
            Ok(ZwaveBridge::new(cfg))
        }
        "esphome" => {
            let mut cfg = rec
                .and_then(|r| serde_json::from_value::<EsphomeBridgeConfig>(r.config.clone()).ok())
                .unwrap_or_else(|| base.esphome.clone());
            if let Some(r) = rec {
                cfg.enabled = r.enabled;
            }
            Ok(EsphomeBridge::new(cfg))
        }
        other => Err(anyhow!("unknown bridge id '{other}'")),
    }
}

#[async_trait]
impl CommandExecutor for BridgeManager {
    async fn execute_command(&self, cmd: EntityCommand) -> Result<Entity> {
        let entity = self
            .registry
            .get_entity(&cmd.entity_id)
            .await
            .ok_or_else(|| anyhow!("entity not found: {}", cmd.entity_id))?;

        let bridge = self
            .bridges
            .read()
            .await
            .get(&entity.bridge_id)
            .cloned()
            .ok_or_else(|| anyhow!("bridge not registered: {}", entity.bridge_id))?;

        let start = std::time::Instant::now();
        let res = bridge.execute(&cmd).await;
        let outcome = if res.is_ok() { "ok" } else { "error" };
        metrics::counter!(
            "homemanager_bridge_commands_total",
            "protocol" => entity.protocol.as_str(),
            "action" => cmd.action.clone(),
            "outcome" => outcome
        )
        .increment(1);
        metrics::histogram!(
            "homemanager_bridge_command_duration_seconds",
            "protocol" => entity.protocol.as_str()
        )
        .record(start.elapsed().as_secs_f64());
        res?;

        self.registry
            .get_entity(&cmd.entity_id)
            .await
            .ok_or_else(|| anyhow!("entity disappeared after command"))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::esphome::{
        build_connect_request, build_esphome_command_frame, build_hello_request, decode_varint,
    };
    use crate::matter::parse_matter_entities;
    use crate::zigbee_mqtt::{
        build_z2m_command_payload, normalize_z2m_brightness, normalize_z2m_state_attrs,
        parse_ha_discovery, parse_z2m_exposes,
    };
    use homemanager_core::model::{Domain, EntityCommand};

    #[test]
    fn parses_matter_cluster_attributes() {
        let attrs = serde_json::from_value::<serde_json::Map<String, serde_json::Value>>(json!({
            "1/6/0": true,
            "1/8/0": 127,
            "1/768/7": 333
        }))
        .unwrap();
        let res = parse_matter_entities(12, "matter_12", "Hallway Bulb", &attrs);
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].0.state, "on");
        assert!(res[0].0.capabilities.contains(&"brightness".to_string()));
    }

    #[test]
    fn parses_matter_thermostat_and_cover_clusters() {
        let attrs = serde_json::from_value::<serde_json::Map<String, serde_json::Value>>(json!({
            "1/513/0": 2150,
            "1/513/18": 2250,
            "1/513/28": 4,
            "1/513/41": 1,
            "2/258/14": 2500
        }))
        .unwrap();
        let res = parse_matter_entities(7, "matter_7", "Living", &attrs);
        assert_eq!(res.len(), 2);
        let climate = res
            .iter()
            .find(|(e, _)| e.domain == Domain::Climate)
            .unwrap();
        assert_eq!(climate.0.state, "heat");
        assert_eq!(climate.0.numeric_value, Some(21.5));
        assert_eq!(climate.0.attributes["target"], json!(22.5));
        assert_eq!(climate.0.attributes["current"], json!(21.5));
        assert_eq!(climate.0.attributes["action"], json!("Heating"));

        let cover = res.iter().find(|(e, _)| e.domain == Domain::Cover).unwrap();
        assert_eq!(cover.0.state, "open");
        assert_eq!(cover.0.numeric_value, Some(75.0));
        assert_eq!(cover.0.attributes["position"], json!(75.0));
    }

    #[test]
    fn parses_zigbee2mqtt_exposes_and_ha_discovery() {
        let dev = json!({
            "ieee_address": "0x00158d0001a2b3c4",
            "friendly_name": "Study Lamp",
            "definition": {
                "model": "LED1934G3",
                "vendor": "IKEA",
                "exposes": [
                    { "type": "light" },
                    { "type": "numeric", "property": "power", "unit": "W" }
                ]
            }
        });
        let entities = parse_z2m_exposes(&dev, "z2m_00158d0001a2b3c4", "zigbee2mqtt");
        assert_eq!(entities.len(), 2);
        assert_eq!(entities[0].id, "light.study_lamp");

        let disc = json!({
            "name": "Garage Relay",
            "command_topic": "zigbee2mqtt/garage_relay/set",
            "state_topic": "zigbee2mqtt/garage_relay",
            "device": { "identifiers": ["garage_1"], "name": "Garage" }
        });
        let parsed = parse_ha_discovery("homeassistant/switch/garage_relay/config", &disc);
        assert!(parsed.is_some());
        assert_eq!(parsed.unwrap().1.id, "switch.garage_relay");
    }

    #[test]
    fn normalizes_z2m_state_and_commands() {
        assert!((normalize_z2m_brightness(127.0) - 50.0).abs() < f64::EPSILON);
        let attrs = normalize_z2m_state_attrs(&json!({
            "brightness": 254,
            "current_heating_setpoint": 21.5,
            "local_temperature": 20.0,
            "running_state": "heat"
        }));
        assert_eq!(attrs["brightness"], json!(100.0));
        assert_eq!(attrs["target"], json!(21.5));
        assert_eq!(attrs["current"], json!(20.0));
        assert_eq!(attrs["action"], json!("Heating"));

        let temp_cmd = EntityCommand {
            entity_id: "climate.living".to_string(),
            action: "set_temperature".to_string(),
            params: json!({ "temperature": 22.0 }),
        };
        assert_eq!(
            build_z2m_command_payload(&temp_cmd).unwrap(),
            json!({ "current_heating_setpoint": 22.0 })
        );

        let pos_cmd = EntityCommand {
            entity_id: "cover.blinds".to_string(),
            action: "set_position".to_string(),
            params: json!({ "position": 60 }),
        };
        assert_eq!(
            build_z2m_command_payload(&pos_cmd).unwrap(),
            json!({ "position": 60.0 })
        );
    }

    #[test]
    fn encodes_esphome_frames_with_valid_varint() {
        let hello = build_hello_request("homemanager");
        assert_eq!(hello[0], 0x00);
        let mut idx = 1;
        let len = decode_varint(&hello, &mut idx).unwrap();
        let msg_type = decode_varint(&hello, &mut idx).unwrap();
        assert_eq!(msg_type, 1);
        assert_eq!(hello.len() - idx, usize::try_from(len).unwrap());

        let conn = build_connect_request("secret");
        assert_eq!(conn[0], 0x00);

        let dim_cmd = EntityCommand {
            entity_id: "light.esp_desk".to_string(),
            action: "set_brightness".to_string(),
            params: json!({ "brightness": 50 }),
        };
        let (frame, next_on) =
            build_esphome_command_frame(42, Domain::Light, &dim_cmd, false).unwrap();
        assert_eq!(next_on, Some(true));
        let mut f_idx = 1;
        let f_len = decode_varint(&frame, &mut f_idx).unwrap();
        let f_type = decode_varint(&frame, &mut f_idx).unwrap();
        assert_eq!(f_type, 32);
        assert_eq!(frame.len() - f_idx, usize::try_from(f_len).unwrap());

        let temp_cmd = EntityCommand {
            entity_id: "climate.esp_room".to_string(),
            action: "set_temperature".to_string(),
            params: json!({ "temperature": 21.5 }),
        };
        let (c_frame, _) =
            build_esphome_command_frame(99, Domain::Climate, &temp_cmd, false).unwrap();
        let mut c_idx = 1;
        let _ = decode_varint(&c_frame, &mut c_idx).unwrap();
        assert_eq!(decode_varint(&c_frame, &mut c_idx).unwrap(), 48);
    }
}
