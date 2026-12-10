use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow};
use async_trait::async_trait;
use chrono::Utc;
use serde_json::json;
use tokio::sync::RwLock;

use homemanager_core::model::{
    BridgeInfo, Device, DeviceStatus, Domain, Entity, EntityCommand, HistoryPoint, PairingRequest,
    PairingResponse, Protocol, TopologyGraph, TopologyLink, TopologyMeter, TopologyNode,
    TopologyNodeStatus, TopologyZone,
};

use crate::{BridgeContext, ProtocolBridge};

pub struct SimulatorBridge {
    id: String,
    enabled: bool,
    info: RwLock<BridgeInfo>,
    ctx: RwLock<Option<BridgeContext>>,
}

impl SimulatorBridge {
    pub fn new(enabled: bool) -> Arc<Self> {
        let now = Utc::now();
        Arc::new(Self {
            id: "simulator".to_string(),
            enabled,
            info: RwLock::new(BridgeInfo {
                id: "simulator".to_string(),
                name: "Virtual Home Lab".to_string(),
                protocol: Protocol::Virtual,
                kind: "homemanager-simulator".to_string(),
                endpoint: "in-process".to_string(),
                enabled,
                status: if enabled {
                    DeviceStatus::Online
                } else {
                    DeviceStatus::Offline
                },
                version: "0.1.0".to_string(),
                device_count: 0,
                entity_count: 0,
                detail: if enabled {
                    "Simulating Matter, Zigbee, Z-Wave & ESPHome devices".to_string()
                } else {
                    "Disabled".to_string()
                },
                last_updated: now,
            }),
            ctx: RwLock::new(None),
        })
    }

    async fn seed(&self, ctx: &BridgeContext) {
        let now = Utc::now();

        let devices = vec![
            Device {
                id: "dev_living_ceiling".into(),
                name: "Living ceiling".into(),
                area_id: Some("living_room".into()),
                protocol: Protocol::Matter,
                bridge_id: self.id.clone(),
                manufacturer: "Nanoleaf".into(),
                model: "Essentials Matter A60".into(),
                sw_version: "3.6.197".into(),
                ieee_or_node_id: "matter-node-11".into(),
                status: DeviceStatus::Online,
                lqi: Some(244),
                battery_pct: None,
                last_seen: now,
                metadata: json!({ "fabric": "homemanager-thread" }),
            },
            Device {
                id: "dev_living_floor".into(),
                name: "Floor lamp".into(),
                area_id: Some("living_room".into()),
                protocol: Protocol::Zigbee,
                bridge_id: self.id.clone(),
                manufacturer: "Philips Hue".into(),
                model: "LWA017".into(),
                sw_version: "1.104.2".into(),
                ieee_or_node_id: "0x0017880109b4a211".into(),
                status: DeviceStatus::Online,
                lqi: Some(228),
                battery_pct: None,
                last_seen: now,
                metadata: json!({}),
            },
            Device {
                id: "dev_living_motion".into(),
                name: "Living multisensor".into(),
                area_id: Some("living_room".into()),
                protocol: Protocol::Zigbee,
                bridge_id: self.id.clone(),
                manufacturer: "Aqara".into(),
                model: "RTCGQ14LM P1".into(),
                sw_version: "2023.11".into(),
                ieee_or_node_id: "0x54ef44100049c812".into(),
                status: DeviceStatus::Online,
                lqi: Some(196),
                battery_pct: Some(84),
                last_seen: now,
                metadata: json!({}),
            },
            Device {
                id: "dev_living_blinds".into(),
                name: "Living blinds".into(),
                area_id: Some("living_room".into()),
                protocol: Protocol::Matter,
                bridge_id: self.id.clone(),
                manufacturer: "Eve".into(),
                model: "MotionBlinds Thread".into(),
                sw_version: "3.2.1".into(),
                ieee_or_node_id: "matter-node-14".into(),
                status: DeviceStatus::Online,
                lqi: Some(212),
                battery_pct: Some(71),
                last_seen: now,
                metadata: json!({}),
            },
            Device {
                id: "dev_front_door".into(),
                name: "Front door lock".into(),
                area_id: Some("living_room".into()),
                protocol: Protocol::Matter,
                bridge_id: self.id.clone(),
                manufacturer: "Nuki".into(),
                model: "Smart Lock 4 Pro".into(),
                sw_version: "4.2.8".into(),
                ieee_or_node_id: "matter-node-08".into(),
                status: DeviceStatus::Online,
                lqi: Some(201),
                battery_pct: Some(68),
                last_seen: now,
                metadata: json!({}),
            },
            Device {
                id: "dev_kitchen_counter".into(),
                name: "Kitchen counter".into(),
                area_id: Some("kitchen".into()),
                protocol: Protocol::Zigbee,
                bridge_id: self.id.clone(),
                manufacturer: "IKEA".into(),
                model: "TRADFRI LED Driver".into(),
                sw_version: "2.3.095".into(),
                ieee_or_node_id: "0x84fd27fffe3219a0".into(),
                status: DeviceStatus::Online,
                lqi: Some(232),
                battery_pct: None,
                last_seen: now,
                metadata: json!({}),
            },
            Device {
                id: "dev_kitchen_espresso".into(),
                name: "Espresso plug".into(),
                area_id: Some("kitchen".into()),
                protocol: Protocol::Zwave,
                bridge_id: self.id.clone(),
                manufacturer: "Shelly".into(),
                model: "Wave Plug S".into(),
                sw_version: "10.22".into(),
                ieee_or_node_id: "zwave-node-04".into(),
                status: DeviceStatus::Online,
                lqi: Some(220),
                battery_pct: None,
                last_seen: now,
                metadata: json!({}),
            },
            Device {
                id: "dev_office_desk".into(),
                name: "Office desk strip".into(),
                area_id: Some("office".into()),
                protocol: Protocol::Esphome,
                bridge_id: self.id.clone(),
                manufacturer: "ESPHome".into(),
                model: "ESP32-C3 CCT".into(),
                sw_version: "2026.10.1".into(),
                ieee_or_node_id: "10.10.20.44:6053".into(),
                status: DeviceStatus::Online,
                lqi: Some(255),
                battery_pct: None,
                last_seen: now,
                metadata: json!({}),
            },
            Device {
                id: "dev_office_climate".into(),
                name: "Office thermostat".into(),
                area_id: Some("office".into()),
                protocol: Protocol::Zwave,
                bridge_id: self.id.clone(),
                manufacturer: "Danfoss".into(),
                model: "Ally Z-Wave".into(),
                sw_version: "1.18".into(),
                ieee_or_node_id: "zwave-node-07".into(),
                status: DeviceStatus::Online,
                lqi: Some(184),
                battery_pct: Some(59),
                last_seen: now,
                metadata: json!({}),
            },
            Device {
                id: "dev_office_air".into(),
                name: "Office air quality".into(),
                area_id: Some("office".into()),
                protocol: Protocol::Esphome,
                bridge_id: self.id.clone(),
                manufacturer: "AirGradient".into(),
                model: "ONE v9 ESPHome".into(),
                sw_version: "2026.11.0".into(),
                ieee_or_node_id: "10.10.20.48:6053".into(),
                status: DeviceStatus::Online,
                lqi: Some(255),
                battery_pct: None,
                last_seen: now,
                metadata: json!({}),
            },
            Device {
                id: "dev_office_purifier".into(),
                name: "Office air purifier".into(),
                area_id: Some("office".into()),
                protocol: Protocol::Matter,
                bridge_id: self.id.clone(),
                manufacturer: "SwitchBot".into(),
                model: "Air Purifier Matter".into(),
                sw_version: "2.1.4".into(),
                ieee_or_node_id: "matter-node-19".into(),
                status: DeviceStatus::Online,
                lqi: Some(238),
                battery_pct: None,
                last_seen: now,
                metadata: json!({}),
            },
            Device {
                id: "dev_bedroom_lamp".into(),
                name: "Bedside lamp".into(),
                area_id: Some("bedroom".into()),
                protocol: Protocol::Zigbee,
                bridge_id: self.id.clone(),
                manufacturer: "Philips Hue".into(),
                model: "LTW012".into(),
                sw_version: "1.104.2".into(),
                ieee_or_node_id: "0x0017880108a11209".into(),
                status: DeviceStatus::Degraded,
                lqi: Some(92),
                battery_pct: None,
                last_seen: now,
                metadata: json!({ "note": "Weak mesh hop through corridor" }),
            },
            Device {
                id: "dev_rack_meter".into(),
                name: "Rack UPS meter".into(),
                area_id: Some("utility_rack".into()),
                protocol: Protocol::Esphome,
                bridge_id: self.id.clone(),
                manufacturer: "Shelly / ESPHome".into(),
                model: "Pro 3EM ESPHome".into(),
                sw_version: "2026.11.2".into(),
                ieee_or_node_id: "10.10.20.51:6053".into(),
                status: DeviceStatus::Online,
                lqi: Some(255),
                battery_pct: None,
                last_seen: now,
                metadata: json!({}),
            },
        ];

        for dev in &devices {
            ctx.registry.upsert_device(dev.clone()).await;
            let _ = ctx.store.upsert_device(dev).await;
        }

        let entities = vec![
            Entity {
                id: "light.living_ceiling".into(),
                device_id: "dev_living_ceiling".into(),
                area_id: Some("living_room".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Matter,
                name: "Living ceiling".into(),
                domain: Domain::Light,
                state: "on".into(),
                numeric_value: Some(68.0),
                unit: Some("%".into()),
                attributes: json!({ "brightness": 68, "color_temp": 2900 }),
                capabilities: vec!["on_off".into(), "brightness".into(), "color_temp".into()],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "light.living_floor_lamp".into(),
                device_id: "dev_living_floor".into(),
                area_id: Some("living_room".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Zigbee,
                name: "Living floor lamp".into(),
                domain: Domain::Light,
                state: "off".into(),
                numeric_value: Some(0.0),
                unit: Some("%".into()),
                attributes: json!({ "brightness": 0, "color_temp": 2500 }),
                capabilities: vec!["on_off".into(), "brightness".into(), "color_temp".into()],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "binary_sensor.living_motion".into(),
                device_id: "dev_living_motion".into(),
                area_id: Some("living_room".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Zigbee,
                name: "Living motion".into(),
                domain: Domain::BinarySensor,
                state: "off".into(),
                numeric_value: Some(0.0),
                unit: None,
                attributes: json!({ "device_class": "motion" }),
                capabilities: vec![],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "sensor.living_illuminance".into(),
                device_id: "dev_living_motion".into(),
                area_id: Some("living_room".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Zigbee,
                name: "Living illuminance".into(),
                domain: Domain::Sensor,
                state: "38".into(),
                numeric_value: Some(38.0),
                unit: Some("lx".into()),
                attributes: json!({}),
                capabilities: vec![],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "cover.living_blinds".into(),
                device_id: "dev_living_blinds".into(),
                area_id: Some("living_room".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Matter,
                name: "Living blinds".into(),
                domain: Domain::Cover,
                state: "open".into(),
                numeric_value: Some(75.0),
                unit: Some("%".into()),
                attributes: json!({ "position": 75 }),
                capabilities: vec!["position".into()],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "lock.front_door".into(),
                device_id: "dev_front_door".into(),
                area_id: Some("living_room".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Matter,
                name: "Front door".into(),
                domain: Domain::Lock,
                state: "locked".into(),
                numeric_value: None,
                unit: None,
                attributes: json!({}),
                capabilities: vec!["lock".into()],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "light.kitchen_counter".into(),
                device_id: "dev_kitchen_counter".into(),
                area_id: Some("kitchen".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Zigbee,
                name: "Kitchen counter".into(),
                domain: Domain::Light,
                state: "on".into(),
                numeric_value: Some(80.0),
                unit: Some("%".into()),
                attributes: json!({ "brightness": 80, "color_temp": 3400 }),
                capabilities: vec!["on_off".into(), "brightness".into()],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "switch.kitchen_espresso".into(),
                device_id: "dev_kitchen_espresso".into(),
                area_id: Some("kitchen".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Zwave,
                name: "Espresso machine".into(),
                domain: Domain::Switch,
                state: "off".into(),
                numeric_value: Some(0.0),
                unit: Some("W".into()),
                attributes: json!({ "power_w": 0.0 }),
                capabilities: vec!["on_off".into()],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "light.office_desk".into(),
                device_id: "dev_office_desk".into(),
                area_id: Some("office".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Esphome,
                name: "Office desk".into(),
                domain: Domain::Light,
                state: "on".into(),
                numeric_value: Some(85.0),
                unit: Some("%".into()),
                attributes: json!({ "brightness": 85, "color_temp": 4200 }),
                capabilities: vec!["on_off".into(), "brightness".into(), "color_temp".into()],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "climate.office_thermostat".into(),
                device_id: "dev_office_climate".into(),
                area_id: Some("office".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Zwave,
                name: "Office thermostat".into(),
                domain: Domain::Climate,
                state: "heat".into(),
                numeric_value: Some(21.0),
                unit: Some("°C".into()),
                attributes: json!({ "target_temp": 21.0, "current_temp": 20.8 }),
                capabilities: vec!["temperature".into()],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "sensor.office_temperature".into(),
                device_id: "dev_office_air".into(),
                area_id: Some("office".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Esphome,
                name: "Office temperature".into(),
                domain: Domain::Sensor,
                state: "21.2".into(),
                numeric_value: Some(21.2),
                unit: Some("°C".into()),
                attributes: json!({}),
                capabilities: vec![],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "sensor.office_co2".into(),
                device_id: "dev_office_air".into(),
                area_id: Some("office".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Esphome,
                name: "Office CO2".into(),
                domain: Domain::Sensor,
                state: "682".into(),
                numeric_value: Some(682.0),
                unit: Some("ppm".into()),
                attributes: json!({}),
                capabilities: vec![],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "fan.office_purifier".into(),
                device_id: "dev_office_purifier".into(),
                area_id: Some("office".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Matter,
                name: "Office air purifier".into(),
                domain: Domain::Fan,
                state: "on".into(),
                numeric_value: Some(35.0),
                unit: Some("%".into()),
                attributes: json!({ "speed": 35 }),
                capabilities: vec!["on_off".into(), "speed".into()],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "light.bedroom_bedside".into(),
                device_id: "dev_bedroom_lamp".into(),
                area_id: Some("bedroom".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Zigbee,
                name: "Bedside lamp".into(),
                domain: Domain::Light,
                state: "off".into(),
                numeric_value: Some(0.0),
                unit: Some("%".into()),
                attributes: json!({ "brightness": 0, "color_temp": 2400 }),
                capabilities: vec!["on_off".into(), "brightness".into()],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "sensor.rack_power".into(),
                device_id: "dev_rack_meter".into(),
                area_id: Some("utility_rack".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Esphome,
                name: "Rack UPS power".into(),
                domain: Domain::Power,
                state: "184".into(),
                numeric_value: Some(184.0),
                unit: Some("W".into()),
                attributes: json!({ "voltage": 231.4, "pf": 0.98 }),
                capabilities: vec![],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "sensor.home_power".into(),
                device_id: "dev_rack_meter".into(),
                area_id: Some("utility_rack".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Esphome,
                name: "Total home power".into(),
                domain: Domain::Power,
                state: "342".into(),
                numeric_value: Some(342.0),
                unit: Some("W".into()),
                attributes: json!({}),
                capabilities: vec![],
                last_changed: now,
                last_updated: now,
            },
        ];

        for ent in &entities {
            ctx.registry.upsert_entity(ent.clone()).await;
            let _ = ctx.store.upsert_entity(ent).await;
        }

        let topo = TopologyGraph {
            zones: vec![
                TopologyZone {
                    x: 16.0,
                    y: 120.0,
                    w: 380.0,
                    h: 124.0,
                    label: "Core · Homemanager".into(),
                },
                TopologyZone {
                    x: 428.0,
                    y: 12.0,
                    w: 580.0,
                    h: 184.0,
                    label: "Matter / Thread fabric".into(),
                },
                TopologyZone {
                    x: 428.0,
                    y: 212.0,
                    w: 580.0,
                    h: 196.0,
                    label: "Zigbee2MQTT mesh".into(),
                },
            ],
            nodes: vec![
                TopologyNode {
                    id: "homemanager-core".into(),
                    name: "homemanager-core".into(),
                    x: 28.0,
                    y: 156.0,
                    kind: "server".into(),
                    kind_label: "Controller".into(),
                    addr: "10.10.20.10:8123".into(),
                    facts: "Rust 1.100 · TimescaleDB".into(),
                    status: Some(TopologyNodeStatus {
                        tone: Some("success".into()),
                        label: "Healthy".into(),
                    }),
                    meters: vec![
                        TopologyMeter {
                            label: "CPU".into(),
                            value: 4.0,
                        },
                        TopologyMeter {
                            label: "RAM".into(),
                            value: 18.0,
                        },
                    ],
                    protocol: Protocol::Virtual,
                    area_id: Some("utility_rack".into()),
                },
                TopologyNode {
                    id: "otbr-01".into(),
                    name: "otbr-01".into(),
                    x: 224.0,
                    y: 156.0,
                    kind: "switch".into(),
                    kind_label: "Border Router".into(),
                    addr: "fd7e:12::1".into(),
                    facts: "Thread 1.3 · ch 15".into(),
                    status: None,
                    meters: vec![TopologyMeter {
                        label: "LQI".into(),
                        value: 96.0,
                    }],
                    protocol: Protocol::Matter,
                    area_id: Some("utility_rack".into()),
                },
                TopologyNode {
                    id: "dev_living_ceiling".into(),
                    name: "Living ceiling".into(),
                    x: 448.0,
                    y: 44.0,
                    kind: "cluster".into(),
                    kind_label: "Matter Router".into(),
                    addr: "node-11 · Thread".into(),
                    facts: "Nanoleaf A60 · LQI 244".into(),
                    status: None,
                    meters: vec![TopologyMeter {
                        label: "LQI".into(),
                        value: 96.0,
                    }],
                    protocol: Protocol::Matter,
                    area_id: Some("living_room".into()),
                },
                TopologyNode {
                    id: "dev_living_blinds".into(),
                    name: "Living blinds".into(),
                    x: 660.0,
                    y: 44.0,
                    kind: "box".into(),
                    kind_label: "Thread End".into(),
                    addr: "node-14 · Thread".into(),
                    facts: "Eve MotionBlinds · 71 %".into(),
                    status: None,
                    meters: vec![TopologyMeter {
                        label: "Bat".into(),
                        value: 71.0,
                    }],
                    protocol: Protocol::Matter,
                    area_id: Some("living_room".into()),
                },
                TopologyNode {
                    id: "dev_front_door".into(),
                    name: "Front door".into(),
                    x: 660.0,
                    y: 120.0,
                    kind: "shield".into(),
                    kind_label: "Matter Lock".into(),
                    addr: "node-08 · Thread".into(),
                    facts: "Nuki 4 Pro · Locked".into(),
                    status: Some(TopologyNodeStatus {
                        tone: Some("success".into()),
                        label: "Locked".into(),
                    }),
                    meters: vec![TopologyMeter {
                        label: "Bat".into(),
                        value: 68.0,
                    }],
                    protocol: Protocol::Matter,
                    area_id: Some("living_room".into()),
                },
                TopologyNode {
                    id: "z2m-coord".into(),
                    name: "z2m-coord".into(),
                    x: 448.0,
                    y: 256.0,
                    kind: "network".into(),
                    kind_label: "Coordinator".into(),
                    addr: "SLZB-06 · ch 25".into(),
                    facts: "Zigbee2MQTT 2.1 · PoE".into(),
                    status: None,
                    meters: vec![TopologyMeter {
                        label: "Load".into(),
                        value: 14.0,
                    }],
                    protocol: Protocol::Zigbee,
                    area_id: Some("utility_rack".into()),
                },
                TopologyNode {
                    id: "dev_living_floor".into(),
                    name: "Floor lamp".into(),
                    x: 660.0,
                    y: 240.0,
                    kind: "box".into(),
                    kind_label: "Zigbee Router".into(),
                    addr: "0x001788...a211".into(),
                    facts: "Hue LWA017 · LQI 228".into(),
                    status: None,
                    meters: vec![TopologyMeter {
                        label: "LQI".into(),
                        value: 89.0,
                    }],
                    protocol: Protocol::Zigbee,
                    area_id: Some("living_room".into()),
                },
                TopologyNode {
                    id: "dev_bedroom_lamp".into(),
                    name: "Bedside lamp".into(),
                    x: 840.0,
                    y: 320.0,
                    kind: "box".into(),
                    kind_label: "Zigbee Router".into(),
                    addr: "0x001788...1209".into(),
                    facts: "Hue LTW012 · LQI 92".into(),
                    status: Some(TopologyNodeStatus {
                        tone: Some("warning".into()),
                        label: "Degraded".into(),
                    }),
                    meters: vec![TopologyMeter {
                        label: "LQI".into(),
                        value: 36.0,
                    }],
                    protocol: Protocol::Zigbee,
                    area_id: Some("bedroom".into()),
                },
            ],
            links: vec![
                TopologyLink {
                    from: "homemanager-core".into(),
                    to: "otbr-01".into(),
                    points: vec![[180.0, 182.0], [224.0, 182.0]],
                    speed: "10g".into(),
                    state: "active".into(),
                    label: Some("Matter WS".into()),
                    ports: ["eth0".into(), "ws".into()],
                    rate: "5580/ws · <1 ms".into(),
                    flow: Some(1.6),
                },
                TopologyLink {
                    from: "otbr-01".into(),
                    to: "dev_living_ceiling".into(),
                    points: vec![[376.0, 174.0], [412.0, 174.0], [412.0, 70.0], [448.0, 70.0]],
                    speed: "1g".into(),
                    state: "active".into(),
                    label: Some("Thread".into()),
                    ports: ["pan0".into(), "ep1".into()],
                    rate: "LQI 244 · -52 dBm".into(),
                    flow: Some(2.0),
                },
                TopologyLink {
                    from: "dev_living_ceiling".into(),
                    to: "dev_living_blinds".into(),
                    points: vec![[600.0, 70.0], [660.0, 70.0]],
                    speed: "virtual".into(),
                    state: "active".into(),
                    label: None,
                    ports: ["mesh".into(), "end".into()],
                    rate: "LQI 212".into(),
                    flow: None,
                },
                TopologyLink {
                    from: "dev_living_ceiling".into(),
                    to: "dev_front_door".into(),
                    points: vec![[600.0, 82.0], [630.0, 82.0], [630.0, 146.0], [660.0, 146.0]],
                    speed: "virtual".into(),
                    state: "active".into(),
                    label: None,
                    ports: ["mesh".into(), "end".into()],
                    rate: "LQI 201".into(),
                    flow: None,
                },
                TopologyLink {
                    from: "homemanager-core".into(),
                    to: "z2m-coord".into(),
                    points: vec![
                        [180.0, 194.0],
                        [412.0, 194.0],
                        [412.0, 282.0],
                        [448.0, 282.0],
                    ],
                    speed: "10g".into(),
                    state: "active".into(),
                    label: Some("MQTT".into()),
                    ports: ["tcp".into(), "1883".into()],
                    rate: "mosquitto · 24 msg/m".into(),
                    flow: Some(1.4),
                },
                TopologyLink {
                    from: "z2m-coord".into(),
                    to: "dev_living_floor".into(),
                    points: vec![[600.0, 266.0], [660.0, 266.0]],
                    speed: "1g".into(),
                    state: "active".into(),
                    label: Some("228".into()),
                    ports: ["ch25".into(), "rtr".into()],
                    rate: "LQI 228".into(),
                    flow: Some(1.8),
                },
                TopologyLink {
                    from: "dev_living_floor".into(),
                    to: "dev_bedroom_lamp".into(),
                    points: vec![
                        [812.0, 266.0],
                        [826.0, 266.0],
                        [826.0, 346.0],
                        [840.0, 346.0],
                    ],
                    speed: "virtual".into(),
                    state: "degraded".into(),
                    label: Some("LQI 92".into()),
                    ports: ["rtr".into(), "rtr".into()],
                    rate: "weak hop · -81 dBm".into(),
                    flow: None,
                },
            ],
        };
        ctx.registry.set_bridge_topology(&self.id, topo).await;

        let (energy_devs, energy_ents) = self.seed_energy_hardware(ctx).await;

        let mut info = self.info.write().await;
        info.device_count = devices.len() + energy_devs;
        info.entity_count = entities.len() + energy_ents;
        info.last_updated = Utc::now();
        ctx.registry.upsert_bridge(info.clone()).await;

        ctx.registry
            .append_log(
                "info",
                "homemanager-core",
                "Bootstrapped 16 virtual devices across Matter, Zigbee, Z-Wave, ESPHome & Energy",
            )
            .await;
        ctx.registry
            .append_log(
                "warn",
                "zigbee_mqtt",
                "dev_bedroom_lamp link quality degraded (LQI 92)",
            )
            .await;
    }

    async fn seed_energy_hardware(&self, ctx: &BridgeContext) -> (usize, usize) {
        let now = Utc::now();
        let devices = vec![
            Device {
                id: "dev_pv_inverter".into(),
                name: "Rooftop PV Inverter".into(),
                area_id: Some("utility_rack".into()),
                protocol: Protocol::Esphome,
                bridge_id: self.id.clone(),
                manufacturer: "Fronius".into(),
                model: "GEN24 8.0 Plus".into(),
                sw_version: "1.30.4".into(),
                ieee_or_node_id: "10.10.20.60:502".into(),
                status: DeviceStatus::Online,
                lqi: None,
                battery_pct: None,
                last_seen: now,
                metadata: json!({ "strings": 2, "peak_kw": 8.0 }),
            },
            Device {
                id: "dev_home_battery".into(),
                name: "Home LFP Battery".into(),
                area_id: Some("utility_rack".into()),
                protocol: Protocol::Virtual,
                bridge_id: self.id.clone(),
                manufacturer: "BYD".into(),
                model: "Battery-Box HVS 10.2".into(),
                sw_version: "3.24".into(),
                ieee_or_node_id: "bms-hvs-01".into(),
                status: DeviceStatus::Online,
                lqi: None,
                battery_pct: Some(72),
                last_seen: now,
                metadata: json!({ "capacity_kwh": 10.2 }),
            },
            Device {
                id: "dev_grid_meter".into(),
                name: "Bidirectional Grid Meter".into(),
                area_id: Some("utility_rack".into()),
                protocol: Protocol::Mqtt,
                bridge_id: self.id.clone(),
                manufacturer: "Shelly".into(),
                model: "Pro 3EM".into(),
                sw_version: "1.4.4".into(),
                ieee_or_node_id: "shellypro3em-9c12".into(),
                status: DeviceStatus::Online,
                lqi: None,
                battery_pct: None,
                last_seen: now,
                metadata: json!({ "phases": 3 }),
            },
        ];

        let entities = vec![
            Entity {
                id: "sensor.solar_power".into(),
                device_id: "dev_pv_inverter".into(),
                area_id: Some("utility_rack".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Esphome,
                name: "Solar generation".into(),
                domain: Domain::Power,
                state: "0".into(),
                numeric_value: Some(0.0),
                unit: Some("W".into()),
                attributes: json!({ "device_class": "power", "energy_role": "solar" }),
                capabilities: vec![],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "sensor.battery_power".into(),
                device_id: "dev_home_battery".into(),
                area_id: Some("utility_rack".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Virtual,
                name: "Battery power".into(),
                domain: Domain::Power,
                state: "0".into(),
                numeric_value: Some(0.0),
                unit: Some("W".into()),
                attributes: json!({ "device_class": "power", "energy_role": "battery" }),
                capabilities: vec![],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "sensor.battery_soc".into(),
                device_id: "dev_home_battery".into(),
                area_id: Some("utility_rack".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Virtual,
                name: "Battery state of charge".into(),
                domain: Domain::Sensor,
                state: "72".into(),
                numeric_value: Some(72.0),
                unit: Some("%".into()),
                attributes: json!({ "device_class": "battery", "energy_role": "battery_soc" }),
                capabilities: vec![],
                last_changed: now,
                last_updated: now,
            },
            Entity {
                id: "sensor.grid_power".into(),
                device_id: "dev_grid_meter".into(),
                area_id: Some("utility_rack".into()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Mqtt,
                name: "Grid net power".into(),
                domain: Domain::Power,
                state: "0".into(),
                numeric_value: Some(0.0),
                unit: Some("W".into()),
                attributes: json!({ "device_class": "power", "energy_role": "grid" }),
                capabilities: vec![],
                last_changed: now,
                last_updated: now,
            },
        ];

        let dev_len = devices.len();
        let ent_len = entities.len();
        for d in devices {
            ctx.registry.upsert_device(d.clone()).await;
            let _ = ctx.store.upsert_device(&d).await;
        }
        for e in entities {
            ctx.registry.upsert_entity(e.clone()).await;
            let _ = ctx.store.upsert_entity(&e).await;
        }
        (dev_len, ent_len)
    }

    async fn recalculate_home_power(&self, ctx: &BridgeContext, tick: u64) {
        use chrono::Timelike;
        use homemanager_core::energy::EnergySample;

        let entities = ctx.registry.list_entities().await;
        let mut total = 184.0;
        let mut current_soc = 72.0;
        for e in entities {
            match e.id.as_str() {
                "light.living_ceiling" if e.state == "on" => {
                    total += 42.0 * (e.numeric_value.unwrap_or(100.0) / 100.0);
                }
                "light.living_floor_lamp" if e.state == "on" => {
                    total += 18.0 * (e.numeric_value.unwrap_or(100.0) / 100.0);
                }
                "light.kitchen_counter" if e.state == "on" => {
                    total += 28.0 * (e.numeric_value.unwrap_or(100.0) / 100.0);
                }
                "light.office_desk" if e.state == "on" => {
                    total += 34.0 * (e.numeric_value.unwrap_or(100.0) / 100.0);
                }
                "fan.office_purifier" if e.state == "on" => {
                    total += 26.0 * (e.numeric_value.unwrap_or(50.0) / 100.0);
                }
                "switch.kitchen_espresso" if e.state == "on" => {
                    total += 1180.0;
                }
                "sensor.battery_soc" => {
                    if let Some(soc) = e.numeric_value {
                        current_soc = soc.clamp(15.0, 98.0);
                    }
                }
                _ => {}
            }
        }
        let home_w = total.round();
        let now = Utc::now();
        let hour_f = f64::from(now.hour()) + f64::from(now.minute()) / 60.0;
        let wave = ((tick as f64) * 0.35).sin();
        let solar_curve = if (6.0..=20.0).contains(&hour_f) {
            ((hour_f - 6.0) / 14.0 * std::f64::consts::PI)
                .sin()
                .max(0.0)
        } else {
            0.0
        };
        let solar_w = (3400.0 * solar_curve * (1.0 + 0.05 * wave)).round();

        let surplus = solar_w - home_w;
        let (battery_charge_w, battery_discharge_w, grid_import_w, grid_export_w) =
            if surplus > 40.0 && current_soc < 96.0 {
                let charge = surplus.min(2200.0).round();
                let export = (surplus - charge).max(0.0).round();
                (charge, 0.0, 0.0, export)
            } else if surplus >= 0.0 {
                (0.0, 0.0, 0.0, surplus.round())
            } else if current_soc > 18.0 {
                let deficit = (-surplus).round();
                let discharge = deficit.min(2400.0);
                let import = (deficit - discharge).max(0.0);
                (0.0, discharge, import, 0.0)
            } else {
                (0.0, 0.0, (-surplus).round(), 0.0)
            };

        let next_soc =
            (current_soc + (battery_charge_w - battery_discharge_w) / 36000.0).clamp(15.0, 98.0);
        let battery_net_w = (battery_discharge_w - battery_charge_w).round();
        let grid_net_w = (grid_import_w - grid_export_w).round();

        for (id, state_str, val) in [
            ("sensor.home_power", format!("{home_w:.0}"), home_w),
            ("sensor.solar_power", format!("{solar_w:.0}"), solar_w),
            (
                "sensor.battery_power",
                format!("{battery_net_w:.0}"),
                battery_net_w,
            ),
            (
                "sensor.battery_soc",
                format!("{next_soc:.1}"),
                (next_soc * 10.0).round() / 10.0,
            ),
            ("sensor.grid_power", format!("{grid_net_w:.0}"), grid_net_w),
        ] {
            let _ = ctx
                .registry
                .update_entity_state(id, state_str, Some(val), None, &self.id)
                .await;
        }

        let _ = ctx
            .store
            .record_energy_sample(&EnergySample {
                recorded_at: now,
                solar_w,
                home_w,
                grid_import_w,
                grid_export_w,
                battery_charge_w,
                battery_discharge_w,
                battery_soc_pct: Some((next_soc * 10.0).round() / 10.0),
            })
            .await;
    }
}

#[async_trait]
impl ProtocolBridge for SimulatorBridge {
    fn id(&self) -> &str {
        &self.id
    }

    fn protocol(&self) -> Protocol {
        Protocol::Virtual
    }

    async fn info(&self) -> BridgeInfo {
        self.info.read().await.clone()
    }

    async fn start(self: Arc<Self>, ctx: BridgeContext) {
        ctx.registry.upsert_bridge(self.info().await).await;
        if !self.enabled {
            return;
        }
        *self.ctx.write().await = Some(ctx.clone());
        self.seed(&ctx).await;
        self.recalculate_home_power(&ctx, 0).await;

        let mut tick = 0u64;
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            tick += 1;
            let wave = ((tick as f64) * 0.35).sin();
            let temp = (21.2 + wave * 0.3).round();
            let co2 = (682.0 + wave * 24.0).round();
            let _ = ctx
                .registry
                .update_entity_state(
                    "sensor.office_co2",
                    format!("{co2:.0}"),
                    Some(co2),
                    None,
                    &self.id,
                )
                .await;
            let _ = ctx
                .registry
                .update_entity_state(
                    "sensor.office_temperature",
                    format!("{temp:.1}"),
                    Some(temp),
                    None,
                    &self.id,
                )
                .await;
            self.recalculate_home_power(&ctx, tick).await;

            if let Some(hp) = ctx.registry.get_entity("sensor.home_power").await {
                let _ = ctx
                    .store
                    .record_history(&HistoryPoint {
                        recorded_at: Utc::now(),
                        entity_id: hp.id,
                        state: hp.state,
                        numeric_value: hp.numeric_value,
                        attributes: hp.attributes,
                    })
                    .await;
            }
        }
    }

    async fn execute(&self, cmd: &EntityCommand) -> Result<()> {
        let ctx = self
            .ctx
            .read()
            .await
            .clone()
            .ok_or_else(|| anyhow!("simulator not started"))?;
        let current = ctx
            .registry
            .get_entity(&cmd.entity_id)
            .await
            .ok_or_else(|| anyhow!("entity not found: {}", cmd.entity_id))?;

        let (next_state, next_num, patch) = match cmd.action.as_str() {
            "turn_on" => {
                let b = cmd
                    .params
                    .get("brightness")
                    .and_then(serde_json::Value::as_f64)
                    .or_else(|| cmd.params.get("speed").and_then(serde_json::Value::as_f64))
                    .or_else(|| current.numeric_value.filter(|v| *v > 0.0))
                    .unwrap_or(75.0);
                (
                    "on".to_string(),
                    Some(b),
                    Some(json!({ "brightness": b, "speed": b })),
                )
            }
            "turn_off" => (
                "off".to_string(),
                Some(0.0),
                Some(json!({ "brightness": 0, "speed": 0 })),
            ),
            "toggle" => {
                if current.state == "on" {
                    (
                        "off".to_string(),
                        Some(0.0),
                        Some(json!({ "brightness": 0 })),
                    )
                } else {
                    (
                        "on".to_string(),
                        Some(75.0),
                        Some(json!({ "brightness": 75 })),
                    )
                }
            }
            "set_brightness" => {
                let b = cmd
                    .params
                    .get("brightness")
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(50.0)
                    .clamp(0.0, 100.0);
                (
                    if b > 0.0 { "on" } else { "off" }.to_string(),
                    Some(b),
                    Some(json!({ "brightness": b })),
                )
            }
            "set_color_temp" => {
                let ct = cmd
                    .params
                    .get("color_temp")
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(3000.0);
                (
                    current.state.clone(),
                    current.numeric_value,
                    Some(json!({ "color_temp": ct })),
                )
            }
            "set_temperature" => {
                let t = cmd
                    .params
                    .get("temperature")
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(21.0);
                (
                    "heat".to_string(),
                    Some(t),
                    Some(json!({ "target_temp": t })),
                )
            }
            "set_position" => {
                let pos = cmd
                    .params
                    .get("position")
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(50.0)
                    .clamp(0.0, 100.0);
                (
                    if pos > 0.0 { "open" } else { "closed" }.to_string(),
                    Some(pos),
                    Some(json!({ "position": pos })),
                )
            }
            "lock" => ("locked".to_string(), None, None),
            "unlock" => ("unlocked".to_string(), None, None),
            other => return Err(anyhow!("unsupported simulator action: {other}")),
        };

        let updated = ctx
            .registry
            .update_entity_state(&cmd.entity_id, next_state, next_num, patch, &self.id)
            .await
            .ok_or_else(|| anyhow!("failed to update {}", cmd.entity_id))?;

        let _ = ctx.store.upsert_entity(&updated).await;
        self.recalculate_home_power(&ctx, 0).await;
        Ok(())
    }

    async fn start_pairing(&self, _req: PairingRequest) -> Result<PairingResponse> {
        Ok(PairingResponse {
            bridge_id: self.id.clone(),
            started: true,
            message: "Virtual simulator bridge is always ready".to_string(),
        })
    }
}
