use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;
use tracing::{info, warn};

use crate::bus::EventBus;
use crate::model::{Area, AutomationDef, HomemanagerEvent, SceneDef};

pub const REDACTED_SECRET: &str = "***REDACTED***";

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomemanagerConfig {
    pub instance: InstanceConfig,
    pub server: ServerConfig,
    pub storage: StorageConfig,
    pub auth: AuthConfig,
    #[serde(default)]
    pub logging: LoggingConfig,
    pub bridges: BridgesConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InstanceConfig {
    pub name: String,
    #[serde(default = "default_subtitle")]
    pub subtitle: String,
}

fn default_subtitle() -> String {
    "home".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ServerConfig {
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub cors_origins: Vec<String>,
}

fn default_host() -> String {
    "0.0.0.0".to_string()
}

fn default_port() -> u16 {
    8123
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct LoggingConfig {
    #[serde(default = "default_log_level")]
    pub level: String,
    #[serde(default = "default_log_format")]
    pub format: String,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            level: default_log_level(),
            format: default_log_format(),
        }
    }
}

fn default_log_level() -> String {
    "info".to_string()
}

fn default_log_format() -> String {
    "pretty".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct StorageConfig {
    #[serde(default = "default_storage_mode")]
    pub mode: String,
}

fn default_storage_mode() -> String {
    "auto".to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AuthMode {
    #[default]
    Local,
    Oidc,
    TrustedProxy,
    Dev,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TrustedProxyConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_trusted_cidrs")]
    pub cidrs: Vec<String>,
    #[serde(default)]
    pub shared_secret: Option<String>,
    #[serde(default = "default_shared_secret_header")]
    pub shared_secret_header: String,
    #[serde(default = "default_username_header")]
    pub username_header: String,
    #[serde(default = "default_email_header")]
    pub email_header: String,
    #[serde(default = "default_name_header")]
    pub name_header: String,
    #[serde(default = "default_groups_header")]
    pub groups_header: String,
}

impl Default for TrustedProxyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            cidrs: default_trusted_cidrs(),
            shared_secret: None,
            shared_secret_header: default_shared_secret_header(),
            username_header: default_username_header(),
            email_header: default_email_header(),
            name_header: default_name_header(),
            groups_header: default_groups_header(),
        }
    }
}

fn default_trusted_cidrs() -> Vec<String> {
    vec![
        "10.0.0.0/8".into(),
        "172.16.0.0/12".into(),
        "192.168.0.0/16".into(),
        "127.0.0.1/32".into(),
        "::1/128".into(),
    ]
}
fn default_shared_secret_header() -> String {
    "x-homemanager-proxy-secret".to_string()
}
fn default_username_header() -> String {
    "x-authentik-username".to_string()
}
fn default_email_header() -> String {
    "x-authentik-email".to_string()
}
fn default_name_header() -> String {
    "x-authentik-name".to_string()
}
fn default_groups_header() -> String {
    "x-authentik-groups".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AuthConfig {
    #[serde(default)]
    pub mode: AuthMode,
    #[serde(default = "default_admin_user")]
    pub bootstrap_admin_username: String,
    #[serde(default = "default_admin_pass")]
    pub bootstrap_admin_password: String,
    #[serde(default = "default_admin_email")]
    pub bootstrap_admin_email: String,
    #[serde(default = "default_jwt_secret")]
    pub jwt_secret: String,
    #[serde(default = "default_ttl")]
    pub session_ttl_hours: i64,
    #[serde(default)]
    pub cookie_secure: bool,
    #[serde(default = "default_admin_groups")]
    pub admin_groups: Vec<String>,
    #[serde(default)]
    pub trusted_proxy: TrustedProxyConfig,
    #[serde(default)]
    pub oidc: OidcConfig,
}

fn default_admin_groups() -> Vec<String> {
    vec!["homemanager-admins".into(), "admins".into()]
}

fn default_admin_user() -> String {
    "admin".to_string()
}
fn default_admin_pass() -> String {
    "homemanager".to_string()
}
fn default_admin_email() -> String {
    "admin@homemanager.local".to_string()
}
fn default_jwt_secret() -> String {
    "homemanager-dev-secret-change-in-production".to_string()
}
fn default_ttl() -> i64 {
    168
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct OidcConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub provider_name: String,
    #[serde(default)]
    pub issuer_url: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    #[serde(default)]
    pub redirect_uri: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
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
    pub simulator: SimulatorConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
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

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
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
    pub username: Option<String>,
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

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct EsphomeBridgeConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub nodes: Vec<EsphomeNodeConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct EsphomeNodeConfig {
    pub id: String,
    pub name: String,
    pub area_id: Option<String>,
    pub host: String,
    #[serde(default = "default_esphome_port")]
    pub port: u16,
    #[serde(default)]
    pub password: String,
}

fn default_esphome_port() -> u16 {
    6053
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SimulatorConfig {
    #[serde(default = "default_sim_enabled")]
    pub enabled: bool,
}

impl Default for SimulatorConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

fn default_sim_enabled() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct AreasFile {
    #[serde(default)]
    pub areas: Vec<Area>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct AutomationsFile {
    #[serde(default)]
    pub automations: Vec<AutomationDef>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ScenesFile {
    #[serde(default)]
    pub scenes: Vec<SceneDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct HomemanagerBundleSchema {
    pub homemanager: HomemanagerConfig,
    pub areas: AreasFile,
    pub automations: AutomationsFile,
    pub scenes: ScenesFile,
}

impl HomemanagerConfig {
    pub fn redacted(&self) -> Self {
        let mut copy = self.clone();
        if !copy.auth.bootstrap_admin_password.is_empty() {
            copy.auth.bootstrap_admin_password = REDACTED_SECRET.to_string();
        }
        if !copy.auth.jwt_secret.is_empty() {
            copy.auth.jwt_secret = REDACTED_SECRET.to_string();
        }
        if !copy.auth.oidc.client_secret.is_empty() {
            copy.auth.oidc.client_secret = REDACTED_SECRET.to_string();
        }
        if copy
            .auth
            .trusted_proxy
            .shared_secret
            .as_deref()
            .is_some_and(|s| !s.is_empty())
        {
            copy.auth.trusted_proxy.shared_secret = Some(REDACTED_SECRET.to_string());
        }
        if copy
            .bridges
            .zigbee_mqtt
            .password
            .as_deref()
            .is_some_and(|s| !s.is_empty())
        {
            copy.bridges.zigbee_mqtt.password = Some(REDACTED_SECRET.to_string());
        }
        for node in &mut copy.bridges.esphome.nodes {
            if !node.password.is_empty() {
                node.password = REDACTED_SECRET.to_string();
            }
        }
        copy
    }

    pub fn merge_redacted(&self, incoming: &mut Self) {
        if incoming.auth.bootstrap_admin_password == REDACTED_SECRET {
            incoming.auth.bootstrap_admin_password = self.auth.bootstrap_admin_password.clone();
        }
        if incoming.auth.jwt_secret == REDACTED_SECRET {
            incoming.auth.jwt_secret = self.auth.jwt_secret.clone();
        }
        if incoming.auth.oidc.client_secret == REDACTED_SECRET {
            incoming.auth.oidc.client_secret = self.auth.oidc.client_secret.clone();
        }
        if incoming.auth.trusted_proxy.shared_secret.as_deref() == Some(REDACTED_SECRET) {
            incoming.auth.trusted_proxy.shared_secret =
                self.auth.trusted_proxy.shared_secret.clone();
        }
        if incoming.bridges.zigbee_mqtt.password.as_deref() == Some(REDACTED_SECRET) {
            incoming.bridges.zigbee_mqtt.password = self.bridges.zigbee_mqtt.password.clone();
        }
        for node in &mut incoming.bridges.esphome.nodes {
            if node.password == REDACTED_SECRET
                && let Some(prev) = self.bridges.esphome.nodes.iter().find(|n| n.id == node.id)
            {
                node.password = prev.password.clone();
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct LoadedConfigBundle {
    pub main: HomemanagerConfig,
    pub areas: Vec<Area>,
    pub automations: Vec<AutomationDef>,
    pub scenes: Vec<SceneDef>,
}

pub struct ConfigStore {
    dir: PathBuf,
    bundle: RwLock<LoadedConfigBundle>,
}

impl ConfigStore {
    pub fn load_from_dir(dir: impl AsRef<Path>) -> Result<Arc<Self>> {
        let dir = dir.as_ref().to_path_buf();
        let bundle = Self::read_bundle(&dir)?;
        Ok(Arc::new(Self {
            dir,
            bundle: RwLock::new(bundle),
        }))
    }

    pub fn read_bundle(dir: &Path) -> Result<LoadedConfigBundle> {
        let main_raw = std::fs::read_to_string(dir.join("homemanager.yaml"))
            .with_context(|| format!("reading {}", dir.join("homemanager.yaml").display()))?;
        let main: HomemanagerConfig =
            serde_yaml_ng::from_str(&main_raw).context("parsing homemanager.yaml")?;

        let areas_raw = std::fs::read_to_string(dir.join("areas.yaml"))
            .with_context(|| format!("reading {}", dir.join("areas.yaml").display()))?;
        let areas_file: AreasFile =
            serde_yaml_ng::from_str(&areas_raw).context("parsing areas.yaml")?;

        let auto_raw = std::fs::read_to_string(dir.join("automations.yaml"))
            .with_context(|| format!("reading {}", dir.join("automations.yaml").display()))?;
        let auto_file: AutomationsFile =
            serde_yaml_ng::from_str(&auto_raw).context("parsing automations.yaml")?;

        let scenes_raw = std::fs::read_to_string(dir.join("scenes.yaml"))
            .with_context(|| format!("reading {}", dir.join("scenes.yaml").display()))?;
        let scenes_file: ScenesFile =
            serde_yaml_ng::from_str(&scenes_raw).context("parsing scenes.yaml")?;

        Ok(LoadedConfigBundle {
            main,
            areas: areas_file.areas,
            automations: auto_file.automations,
            scenes: scenes_file.scenes,
        })
    }

    pub async fn snapshot(&self) -> LoadedConfigBundle {
        self.bundle.read().await.clone()
    }

    pub fn config_dir(&self) -> &Path {
        &self.dir
    }

    pub fn resolve_file(&self, name: &str) -> Result<PathBuf> {
        let filename = match name {
            "homemanager" | "homemanager.yaml" => "homemanager.yaml",
            "areas" | "areas.yaml" => "areas.yaml",
            "automations" | "automations.yaml" => "automations.yaml",
            "scenes" | "scenes.yaml" => "scenes.yaml",
            _ => bail!("unknown config file: {name}"),
        };
        Ok(self.dir.join(filename))
    }

    pub async fn read_raw_yaml(&self, name: &str) -> Result<String> {
        let path = self.resolve_file(name)?;
        let content = tokio::fs::read_to_string(&path).await?;
        Ok(content)
    }

    pub fn validate_yaml(name: &str, raw: &str) -> Result<()> {
        match name {
            "homemanager" | "homemanager.yaml" => {
                let _: HomemanagerConfig =
                    serde_yaml_ng::from_str(raw).context("invalid homemanager.yaml")?;
            }
            "areas" | "areas.yaml" => {
                let _: AreasFile = serde_yaml_ng::from_str(raw).context("invalid areas.yaml")?;
            }
            "automations" | "automations.yaml" => {
                let _: AutomationsFile =
                    serde_yaml_ng::from_str(raw).context("invalid automations.yaml")?;
            }
            "scenes" | "scenes.yaml" => {
                let _: ScenesFile = serde_yaml_ng::from_str(raw).context("invalid scenes.yaml")?;
            }
            _ => bail!("unknown config file: {name}"),
        }
        Ok(())
    }

    pub async fn read_redacted_yaml(&self, name: &str) -> Result<String> {
        let raw = self.read_raw_yaml(name).await?;
        match name {
            "homemanager" | "homemanager.yaml" => {
                let cfg: HomemanagerConfig =
                    serde_yaml_ng::from_str(&raw).context("invalid homemanager.yaml")?;
                Ok(serde_yaml_ng::to_string(&cfg.redacted())?)
            }
            _ => Ok(raw),
        }
    }

    pub async fn write_raw_yaml(&self, name: &str, raw: &str) -> Result<LoadedConfigBundle> {
        Self::validate_yaml(name, raw)?;
        let content_to_write = match name {
            "homemanager" | "homemanager.yaml" => {
                let current = self.snapshot().await.main;
                let mut incoming: HomemanagerConfig =
                    serde_yaml_ng::from_str(raw).context("invalid homemanager.yaml")?;
                current.merge_redacted(&mut incoming);
                serde_yaml_ng::to_string(&incoming)?
            }
            _ => raw.to_string(),
        };
        let path = self.resolve_file(name)?;
        let tmp_path = path.with_extension("yaml.tmp");
        tokio::fs::write(&tmp_path, content_to_write).await?;
        tokio::fs::rename(&tmp_path, &path).await?;
        self.reload().await
    }

    pub async fn write_automations(
        &self,
        automations: &[AutomationDef],
    ) -> Result<LoadedConfigBundle> {
        let doc = AutomationsFile {
            automations: automations.to_vec(),
        };
        let raw = serde_yaml_ng::to_string(&doc)?;
        self.write_raw_yaml("automations", &raw).await
    }

    pub async fn reload(&self) -> Result<LoadedConfigBundle> {
        let next = Self::read_bundle(&self.dir)?;
        *self.bundle.write().await = next.clone();
        Ok(next)
    }

    pub fn spawn_watcher(
        self: &Arc<Self>,
        bus: EventBus,
        on_reload: Arc<dyn Fn(LoadedConfigBundle) + Send + Sync>,
    ) -> Result<()> {
        let dir = self.dir.clone();
        let store = Arc::clone(self);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();

        let mut watcher: RecommendedWatcher =
            notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                if let Ok(event) = res
                    && matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_))
                {
                    for p in event.paths {
                        if let Some(ext) = p.extension().and_then(|s| s.to_str())
                            && ext == "yaml"
                            && let Some(name) = p.file_name().and_then(|s| s.to_str())
                        {
                            let _ = tx.send(name.to_string());
                        }
                    }
                }
            })?;

        watcher.watch(&dir, RecursiveMode::NonRecursive)?;

        tokio::spawn(async move {
            let _keep_watcher = watcher;
            while let Some(file) = rx.recv().await {
                tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                while rx.try_recv().is_ok() {}
                match store.reload().await {
                    Ok(bundle) => {
                        info!(file = %file, "hot-reloaded YAML config");
                        on_reload(bundle);
                        bus.publish(HomemanagerEvent::ConfigReloaded { file });
                    }
                    Err(err) => {
                        warn!(file = %file, error = %err, "failed to reload YAML config");
                    }
                }
            }
        });

        Ok(())
    }
}
