//! `homemanager.yaml`: the platform sections shared by every Kronos app plus Homemanager's own.
//! See `docs/configuration.md`.

use std::path::PathBuf;

use kronos_auth::AuthConfig;
use kronos_config::Validator;
use kronos_db::DatabaseConfig;
use kronos_http::ServerConfig;
use kronos_telemetry::TelemetryConfig;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Root configuration (`homemanager.yaml`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub server: ServerConfig,
    pub auth: AuthConfig,
    #[serde(default = "crate::rbac::default_rbac_config")]
    pub rbac: kronos_rbac::RbacConfig,
    pub telemetry: TelemetryConfig,
    /// Optional: without `database.url` state and telemetry live in memory (lost on restart).
    pub database: DatabaseConfig,
    pub instance: InstanceConfig,
    pub home: HomeConfig,
    pub bridges: BridgesConfig,
    pub ai: AiConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server: ServerConfig::default(),
            auth: AuthConfig::default(),
            rbac: crate::rbac::default_rbac_config(),
            telemetry: TelemetryConfig::default(),
            database: DatabaseConfig::default(),
            instance: InstanceConfig::default(),
            home: HomeConfig::default(),
            bridges: BridgesConfig::default(),
            ai: AiConfig::default(),
        }
    }
}

/// How the instance presents itself in the UI.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct InstanceConfig {
    pub name: String,
    pub subtitle: String,
    /// Fixed UTC offset for local day/schedule calculations (e.g. `"UTC"`, `"Z"`, `"+01:00"`, `"-05:00"`).
    pub timezone: String,
    /// Days to retain `entity_history`, `energy_samples`, and `automation_runs` (minimum 1).
    pub history_retention_days: u32,
}

impl Default for InstanceConfig {
    fn default() -> Self {
        Self {
            name: "Homemanager".to_string(),
            subtitle: "home".to_string(),
            timezone: "UTC".to_string(),
            history_retention_days: 90,
        }
    }
}

impl InstanceConfig {
    /// Parses `timezone` (`"UTC"`, `"Z"`, or `±HH:MM`) into a [`chrono::FixedOffset`].
    pub fn utc_offset(&self) -> anyhow::Result<chrono::FixedOffset> {
        parse_utc_offset(&self.timezone)
    }
}

fn parse_utc_offset(raw: &str) -> anyhow::Result<chrono::FixedOffset> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("utc")
        || trimmed.eq_ignore_ascii_case("z")
    {
        return chrono::FixedOffset::east_opt(0)
            .ok_or_else(|| anyhow::anyhow!("invalid UTC offset"));
    }
    trimmed.parse::<chrono::FixedOffset>().map_err(|e| {
        anyhow::anyhow!("invalid instance.timezone '{raw}' (use UTC, Z, or ±HH:MM): {e}")
    })
}

/// The home definition: `areas.yaml`, `automations.yaml`, `scenes.yaml`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct HomeConfig {
    /// Directory with the three files. Hot-reloaded on change; must be writable when the
    /// files are edited in the UI.
    pub dir: PathBuf,
}

impl Default for HomeConfig {
    fn default() -> Self {
        Self {
            dir: PathBuf::from("/var/lib/homemanager/home"),
        }
    }
}

impl kronos_config::AppConfig for Config {
    const APP: &'static str = "homemanager";

    fn validate(&self, v: &mut Validator) {
        v.section("server", |v| self.server.validate(v));
        v.section("auth", |v| {
            self.auth.validate(v, self.server.public_url.is_some());
        });
        v.section("database", |v| self.database.validate(v, false));
        v.section("instance", |v| {
            v.check(
                self.instance.utc_offset().is_ok(),
                "timezone",
                "must be UTC, Z, or ±HH:MM",
            );
            v.check(
                self.instance.history_retention_days >= 1,
                "history_retention_days",
                "must be >= 1",
            );
        });
        v.section("home", |v| {
            v.check(!self.home.dir.as_os_str().is_empty(), "dir", "required");
        });
        v.section("ai", |v| {
            if self.ai.provider == AiProvider::Ollama {
                v.check(!self.ai.model.is_empty(), "model", "required for ollama");
                v.check(
                    self.ai.base_url.starts_with("http"),
                    "base_url",
                    "must be an http:// or https:// URL",
                );
            }
        });
        v.section("bridges", |v| {
            for (field, list) in [
                ("discovery.networks", &self.bridges.discovery.networks),
                ("discovery.exclude", &self.bridges.discovery.exclude),
            ] {
                v.check(
                    list.iter().all(|n| is_network(n)),
                    field,
                    "must be addresses or networks such as 192.168.1.0/24",
                );
            }
            let z = &self.bridges.zigbee_mqtt;
            v.check(
                !z.enabled || !z.broker_host.trim().is_empty(),
                "zigbee_mqtt.broker_host",
                "required when enabled",
            );
            for (field, enabled, url) in [
                (
                    "matter.ws_url",
                    self.bridges.matter.enabled,
                    &self.bridges.matter.ws_url,
                ),
                (
                    "zwave.ws_url",
                    self.bridges.zwave.enabled,
                    &self.bridges.zwave.ws_url,
                ),
            ] {
                v.check(
                    !enabled || url.starts_with("ws://") || url.starts_with("wss://"),
                    field,
                    "must be a ws:// or wss:// URL",
                );
            }
            let mut ids = std::collections::BTreeSet::new();
            for node in &self.bridges.esphome.nodes {
                v.check(
                    ids.insert(node.id.as_str()),
                    "esphome.nodes",
                    format!("duplicate node id '{}'", node.id),
                );
            }
        });
    }
}

/// Who proposes dashboards besides the built-in rules.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AiProvider {
    #[default]
    None,
    /// Claude over the Anthropic API; names of rooms and devices are sent there.
    Anthropic,
    /// A model on an own machine behind Ollama; nothing leaves the network.
    Ollama,
}

/// Optional AI that lays out dashboards on request.
#[derive(Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct AiConfig {
    pub provider: AiProvider,
    /// Empty = `claude-opus-5-6` for `anthropic`; required for `ollama`.
    pub model: String,
    /// Address of Ollama.
    pub base_url: String,
    /// For `anthropic`. Provide via `HOMEMANAGER_AI__API_KEY`.
    pub api_key: Option<String>,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            provider: AiProvider::None,
            model: String::new(),
            base_url: "http://127.0.0.1:11434".to_string(),
            api_key: None,
        }
    }
}

impl std::fmt::Debug for AiConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AiConfig")
            .field("provider", &self.provider)
            .field("model", &self.model)
            .field("base_url", &self.base_url)
            .finish_non_exhaustive()
    }
}

/// Protocol bridges.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct BridgesConfig {
    #[serde(default)]
    pub matter: MatterBridgeConfig,
    #[serde(default)]
    pub zigbee_mqtt: ZigbeeMqttConfig,
    #[serde(default)]
    pub zwave: ZwaveBridgeConfig,
    #[serde(default)]
    pub esphome: EsphomeBridgeConfig,
    #[serde(default)]
    pub nut: NutBridgeConfig,
    #[serde(default)]
    pub discovery: DiscoveryConfig,
}

/// Finding boards, brokers and servers by itself. The networks of the home follow from this
/// machine, the devices that are already connected and the browsers of signed-in people (behind a
/// proxy that needs `server.trusted_proxies`); only private addresses are ever asked.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct DiscoveryConfig {
    pub enabled: bool,
    /// Find the networks without being told. Off: only `networks` and `hosts` are searched and
    /// announcements (mDNS, SSDP) are ignored.
    pub automatic: bool,
    /// Private networks to search in addition, e.g. `192.168.1.0/24` (/22 at most). Normally not
    /// needed.
    pub networks: Vec<String>,
    /// Networks or addresses to stay away from, of any size.
    pub exclude: Vec<String>,
    /// Host names asked in addition to the usual ones (`mosquitto`, `matter-server`, …).
    pub hosts: Vec<String>,
}

impl Default for DiscoveryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            automatic: true,
            networks: Vec::new(),
            exclude: Vec::new(),
            hosts: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MatterBridgeConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_matter_ws")]
    pub ws_url: String,
}

impl Default for MatterBridgeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            ws_url: default_matter_ws(),
        }
    }
}

fn default_matter_ws() -> String {
    "ws://127.0.0.1:5580/ws".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ZigbeeMqttConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_mqtt_host")]
    pub broker_host: String,
    #[serde(default = "default_mqtt_port")]
    pub broker_port: u16,
    #[serde(default = "default_z2m_topic")]
    pub base_topic: String,
    #[serde(default = "default_ha_prefix")]
    pub ha_discovery_prefix: String,
    #[serde(default)]
    pub username: Option<String>,
    /// Provide via `HOMEMANAGER_BRIDGES__ZIGBEE_MQTT__PASSWORD`.
    #[serde(default)]
    pub password: Option<String>,
}

impl Default for ZigbeeMqttConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            broker_host: default_mqtt_host(),
            broker_port: default_mqtt_port(),
            base_topic: default_z2m_topic(),
            ha_discovery_prefix: default_ha_prefix(),
            username: None,
            password: None,
        }
    }
}

fn default_mqtt_host() -> String {
    "127.0.0.1".to_string()
}
fn default_mqtt_port() -> u16 {
    1883
}
fn default_z2m_topic() -> String {
    "zigbee2mqtt".to_string()
}
fn default_ha_prefix() -> String {
    "homeassistant".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ZwaveBridgeConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_zwave_ws")]
    pub ws_url: String,
}

impl Default for ZwaveBridgeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            ws_url: default_zwave_ws(),
        }
    }
}

fn default_zwave_ws() -> String {
    "ws://127.0.0.1:3000".to_string()
}

/// UPSes read from a NUT server (Network UPS Tools), such as a `UniFi` UPS or a NAS.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct NutBridgeConfig {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    /// Seconds between two readings (at least 5).
    pub poll_secs: u64,
}

impl NutBridgeConfig {
    pub fn endpoint(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

impl Default for NutBridgeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            host: "127.0.0.1".to_string(),
            port: 3493,
            poll_secs: 15,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EsphomeBridgeConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub nodes: Vec<EsphomeNodeConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EsphomeNodeConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub area_id: Option<String>,
    pub host: String,
    #[serde(default = "default_esphome_port")]
    pub port: u16,
    /// Native API password (legacy `ESPHome` auth); empty = none.
    #[serde(default)]
    pub password: String,
    /// `api: encryption: key:` of the board; empty = the board does not encrypt.
    #[serde(default)]
    pub encryption_key: String,
}

fn default_esphome_port() -> u16 {
    6053
}

/// An address, or a network in CIDR notation.
fn is_network(text: &str) -> bool {
    let (addr, bits) = match text.trim().split_once('/') {
        Some((a, b)) => (a, b.parse::<u8>().ok()),
        None => (text.trim(), Some(0)),
    };
    match (addr.parse::<std::net::IpAddr>(), bits) {
        (Ok(ip), Some(b)) => b <= if ip.is_ipv4() { 32 } else { 128 },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::is_network;

    #[test]
    fn networks_are_checked_before_the_start() {
        for ok in ["10.10.11.0/24", " 192.168.1.4 ", "fd10:11::/56"] {
            assert!(is_network(ok), "{ok}");
        }
        for bad in ["", "home", "10.0.0.0/33", "10.0.0.0/", "10.0.0/24"] {
            assert!(!is_network(bad), "{bad}");
        }
    }
}
