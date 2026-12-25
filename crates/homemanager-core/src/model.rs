use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    Matter,
    Zigbee,
    Zwave,
    Esphome,
    Mqtt,
    Nut,
    Virtual,
}

impl Protocol {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Matter => "matter",
            Self::Zigbee => "zigbee",
            Self::Zwave => "zwave",
            Self::Esphome => "esphome",
            Self::Mqtt => "mqtt",
            Self::Nut => "nut",
            Self::Virtual => "virtual",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "matter" => Self::Matter,
            "zigbee" => Self::Zigbee,
            "zwave" => Self::Zwave,
            "esphome" => Self::Esphome,
            "mqtt" => Self::Mqtt,
            "nut" => Self::Nut,
            _ => Self::Virtual,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Domain {
    Light,
    Switch,
    Sensor,
    BinarySensor,
    Climate,
    Cover,
    Lock,
    Fan,
    Power,
    Scene,
}

impl Domain {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Switch => "switch",
            Self::Sensor => "sensor",
            Self::BinarySensor => "binary_sensor",
            Self::Climate => "climate",
            Self::Cover => "cover",
            Self::Lock => "lock",
            Self::Fan => "fan",
            Self::Power => "power",
            Self::Scene => "scene",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "light" => Self::Light,
            "switch" => Self::Switch,
            "binary_sensor" => Self::BinarySensor,
            "climate" => Self::Climate,
            "cover" => Self::Cover,
            "lock" => Self::Lock,
            "fan" => Self::Fan,
            "power" => Self::Power,
            "scene" => Self::Scene,
            _ => Self::Sensor,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceStatus {
    Online,
    Degraded,
    Offline,
    Pairing,
}

impl DeviceStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::Degraded => "degraded",
            Self::Offline => "offline",
            Self::Pairing => "pairing",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "online" => Self::Online,
            "degraded" => Self::Degraded,
            "pairing" => Self::Pairing,
            _ => Self::Offline,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Area {
    pub id: String,
    pub name: String,
    pub floor: String,
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub area_id: Option<String>,
    pub protocol: Protocol,
    pub bridge_id: String,
    pub manufacturer: String,
    pub model: String,
    pub sw_version: String,
    pub ieee_or_node_id: String,
    pub status: DeviceStatus,
    pub lqi: Option<i32>,
    pub battery_pct: Option<i32>,
    pub last_seen: DateTime<Utc>,
    #[serde(default)]
    pub metadata: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entity {
    pub id: String,
    pub device_id: String,
    pub area_id: Option<String>,
    pub bridge_id: String,
    pub protocol: Protocol,
    pub name: String,
    pub domain: Domain,
    pub state: String,
    pub numeric_value: Option<f64>,
    pub unit: Option<String>,
    #[serde(default)]
    pub attributes: Value,
    #[serde(default)]
    pub capabilities: Vec<String>,
    pub last_changed: DateTime<Utc>,
    pub last_updated: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityCommand {
    pub entity_id: String,
    pub action: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPoint {
    pub recorded_at: DateTime<Utc>,
    pub entity_id: String,
    pub state: String,
    pub numeric_value: Option<f64>,
    #[serde(default)]
    pub attributes: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryRange {
    #[serde(rename = "1h")]
    Hour1,
    #[serde(rename = "24h")]
    Hour24,
    #[serde(rename = "7d")]
    Day7,
    #[serde(rename = "30d")]
    Day30,
}

impl HistoryRange {
    pub fn from_str_param(s: &str) -> Self {
        match s {
            "1h" => Self::Hour1,
            "7d" => Self::Day7,
            "30d" => Self::Day30,
            _ => Self::Hour24,
        }
    }

    pub fn hours(&self) -> i64 {
        match self {
            Self::Hour1 => 1,
            Self::Hour24 => 24,
            Self::Day7 => 24 * 7,
            Self::Day30 => 24 * 30,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeConfigRecord {
    pub id: String,
    pub protocol: Protocol,
    pub endpoint: String,
    pub enabled: bool,
    #[serde(default)]
    pub config: Value,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeInfo {
    pub id: String,
    pub name: String,
    pub protocol: Protocol,
    pub kind: String,
    pub endpoint: String,
    pub enabled: bool,
    pub status: DeviceStatus,
    pub version: String,
    pub device_count: usize,
    pub entity_count: usize,
    pub detail: String,
    /// Since when it cannot be reached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failing_since: Option<DateTime<Utc>>,
    /// When it is tried again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_try: Option<DateTime<Utc>>,
    pub last_updated: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingRequest {
    pub code: Option<String>,
    pub duration_sec: Option<u64>,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingResponse {
    pub bridge_id: String,
    pub started: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopologyZone {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopologyMeter {
    pub label: String,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopologyNodeStatus {
    pub tone: Option<String>,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopologyNode {
    pub id: String,
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub kind: String,
    pub kind_label: String,
    pub addr: String,
    pub facts: String,
    pub status: Option<TopologyNodeStatus>,
    pub meters: Vec<TopologyMeter>,
    pub protocol: Protocol,
    pub area_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopologyLink {
    pub from: String,
    pub to: String,
    pub points: Vec<[f64; 2]>,
    pub speed: String,
    pub state: String,
    pub label: Option<String>,
    pub ports: [String; 2],
    pub rate: String,
    pub flow: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopologyGraph {
    pub zones: Vec<TopologyZone>,
    pub nodes: Vec<TopologyNode>,
    pub links: Vec<TopologyLink>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TriggerDef {
    State {
        entity_id: String,
        #[serde(default)]
        from: Option<String>,
        to: String,
    },
    NumericState {
        entity_id: String,
        #[serde(default)]
        above: Option<f64>,
        #[serde(default)]
        below: Option<f64>,
    },
    Time {
        at: String,
    },
    Event {
        event_type: String,
        #[serde(rename = "match", default)]
        match_fields: Value,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ConditionDef {
    State {
        entity_id: String,
        is: String,
    },
    NumericState {
        entity_id: String,
        #[serde(default)]
        above: Option<f64>,
        #[serde(default)]
        below: Option<f64>,
    },
    TimeRange {
        after: String,
        before: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ActionDef {
    CallService {
        entity_id: String,
        action: String,
        #[serde(default)]
        params: Value,
    },
    ActivateScene {
        scene_id: String,
    },
    Delay {
        seconds: u64,
    },
    Log {
        level: String,
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AutomationDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub triggers: Vec<TriggerDef>,
    #[serde(default)]
    pub conditions: Vec<ConditionDef>,
    #[serde(default)]
    pub actions: Vec<ActionDef>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRun {
    pub id: Uuid,
    pub automation_id: String,
    pub automation_name: String,
    pub trigger_source: String,
    pub status: String,
    pub detail: String,
    pub executed_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SceneEntityTarget {
    pub entity_id: String,
    pub action: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SceneDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub entities: Vec<SceneEntityTarget>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub id: u64,
    pub time: String,
    pub timestamp: DateTime<Utc>,
    pub level: String,
    pub source: String,
    pub msg: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineItem {
    pub time: String,
    pub title: String,
    pub actor: Option<String>,
    pub detail: Option<String>,
    pub meta: Option<String>,
    pub tone: Option<String>,
    pub live: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PowerTelemetry {
    pub labels: Vec<String>,
    pub current_w: Vec<f64>,
    pub yesterday_w: Vec<f64>,
    pub hourly_kwh: Vec<HourlyBar>,
    pub by_area: Vec<AreaBar>,
    pub current_power_w: f64,
    pub energy_today_kwh: f64,
    pub energy_delta_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HourlyBar {
    pub label: String,
    pub tip: String,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AreaBar {
    pub label: String,
    pub value: f64,
    pub display: String,
}

/// A personal API token (the plaintext is only shown once, on creation).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiTokenRecord {
    pub id: Uuid,
    /// Principal subject of the owner.
    pub subject: String,
    pub username: String,
    pub display_name: Option<String>,
    /// Groups of the owner when the token was created (they grant the token's roles).
    pub groups: Vec<String>,
    pub name: String,
    pub token_prefix: String,
    #[serde(default)]
    pub scopes: Option<Vec<String>>,
    #[serde(default)]
    pub expires_at: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum HomemanagerEvent {
    StateChanged {
        entity: Entity,
        previous_state: Option<String>,
    },
    DeviceUpdated {
        device: Device,
    },
    BridgeStatus {
        bridge: BridgeInfo,
    },
    AutomationTriggered {
        run: AutomationRun,
    },
    SceneActivated {
        scene_id: String,
        scene_name: String,
    },
    LogEvent {
        entry: LogEntry,
    },
    ConfigReloaded {
        file: String,
    },
    /// The search started or ended, or something was found or went away.
    DiscoveryChanged,
}
