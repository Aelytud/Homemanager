pub mod esphome;
pub mod matter;
pub mod simulator;
pub mod zigbee_mqtt;
pub mod zwave;

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Result, anyhow};
use async_trait::async_trait;

use homemanager_core::automation::CommandExecutor;
use homemanager_core::config::BridgesConfig;
use homemanager_core::model::{
    BridgeInfo, Entity, EntityCommand, PairingRequest, PairingResponse, Protocol,
};
use homemanager_core::registry::StateRegistry;
use homemanager_db::StateStore;

use self::esphome::EsphomeBridge;
use self::matter::MatterBridge;
use self::simulator::SimulatorBridge;
use self::zigbee_mqtt::ZigbeeMqttBridge;
use self::zwave::ZwaveBridge;

#[derive(Clone)]
pub struct BridgeContext {
    pub registry: Arc<StateRegistry>,
    pub store: Arc<dyn StateStore>,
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
    registry: Arc<StateRegistry>,
    store: Arc<dyn StateStore>,
    bridges: HashMap<String, Arc<dyn ProtocolBridge>>,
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

        let sim: Arc<dyn ProtocolBridge> = SimulatorBridge::new(cfg.simulator.enabled);
        bridges.insert(sim.id().to_string(), sim);

        Arc::new(Self {
            registry,
            store,
            bridges,
        })
    }

    pub fn start_all(&self) {
        let ctx = BridgeContext {
            registry: Arc::clone(&self.registry),
            store: Arc::clone(&self.store),
        };
        for bridge in self.bridges.values() {
            let b = Arc::clone(bridge);
            let b_ctx = ctx.clone();
            tokio::spawn(async move {
                b.start(b_ctx).await;
            });
        }
    }

    pub async fn start_pairing(
        &self,
        bridge_id: &str,
        req: PairingRequest,
    ) -> Result<PairingResponse> {
        let bridge = self
            .bridges
            .get(bridge_id)
            .ok_or_else(|| anyhow!("unknown bridge: {bridge_id}"))?;
        bridge.start_pairing(req).await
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
            .get(&entity.bridge_id)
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

    use crate::esphome::{build_connect_request, build_hello_request, decode_varint};
    use crate::matter::parse_matter_entities;
    use crate::zigbee_mqtt::{parse_ha_discovery, parse_z2m_exposes};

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
    }
}
