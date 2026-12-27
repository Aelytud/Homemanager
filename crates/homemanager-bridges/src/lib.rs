pub mod discovery;
pub mod esphome;
pub mod matter;
pub mod noise;
pub mod nut;
pub mod zigbee_mqtt;
pub mod zwave;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use tokio::sync::RwLock;
use tracing::{debug, warn};

use homemanager_core::CancellationToken;
use homemanager_core::automation::CommandExecutor;
use homemanager_core::config::{
    BridgesConfig, EsphomeBridgeConfig, MatterBridgeConfig, NutBridgeConfig, ZigbeeMqttConfig,
    ZwaveBridgeConfig,
};
use homemanager_core::energy::{EnergySample, live_flow};
use homemanager_core::model::{
    BridgeConfigRecord, BridgeInfo, Device, DeviceStatus, Entity, EntityCommand, PairingRequest,
    PairingResponse, Protocol,
};
use homemanager_core::naming;
use homemanager_core::registry::StateRegistry;
use homemanager_db::StateStore;

use self::discovery::{Discovery, Found, Kind, Known, Needs};
use self::esphome::EsphomeBridge;
use self::matter::MatterBridge;
use self::nut::NutBridge;
use self::zigbee_mqtt::ZigbeeMqttBridge;
use self::zwave::ZwaveBridge;

#[derive(Clone)]
pub struct BridgeContext {
    pub registry: Arc<StateRegistry>,
    pub store: Arc<dyn StateStore>,
    pub shutdown: CancellationToken,
}

impl BridgeContext {
    /// Saves a device as reported by a bridge. A name or room chosen by a person stays.
    pub async fn save_device(&self, device: Device) -> Device {
        let known = self.registry.get_device(&device.id).await;
        let is_new = known.is_none();
        let device = naming::adopt_device(known.as_ref(), device);
        self.registry.upsert_device(device.clone()).await;
        if let Err(err) = self.store.upsert_device(&device).await {
            warn!(bridge = %device.bridge_id, device = %device.id, error = %err, "failed to persist device");
        }
        if is_new {
            self.registry
                .append_log("info", &device.bridge_id, format!("Found {}", device.name))
                .await;
        }
        device
    }

    /// Saves an entity as reported by a bridge, under the name and in the room of its device.
    pub async fn save_entity(&self, entity: Entity) -> Entity {
        let known = self.registry.get_entity(&entity.id).await;
        let device = self.registry.get_device(&entity.device_id).await;
        let entity = naming::adopt_entity(known.as_ref(), device.as_ref(), entity);
        self.registry.upsert_entity(entity.clone()).await;
        if let Err(err) = self.store.upsert_entity(&entity).await {
            warn!(bridge = %entity.bridge_id, entity = %entity.id, error = %err, "failed to persist entity");
        }
        entity
    }
}

/// An address for lists and the log, without a login or token in it.
pub(crate) fn shown_url(url: &str) -> String {
    let url = url.split(['?', '#']).next().unwrap_or_default();
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let (host, path) = rest.find('/').map_or((rest, ""), |i| rest.split_at(i));
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    format!("{scheme}://{host}{path}")
}

/// Waits longer after every failed attempt and only logs what changed: a server that is not there
/// costs one line in the log, not one every five seconds.
#[derive(Debug, Default)]
pub(crate) struct Retry {
    failures: u32,
    last: String,
    since: Option<DateTime<Utc>>,
    next: Option<DateTime<Utc>>,
}

impl Retry {
    pub(crate) const FIRST: Duration = Duration::from_secs(5);
    const LONGEST: Duration = Duration::from_secs(300);

    /// Notes a failure and says how long to wait. `before` is the state up to now: after a
    /// connection that worked, counting starts again.
    pub(crate) fn failed(
        &mut self,
        what: &str,
        err: &anyhow::Error,
        before: DeviceStatus,
    ) -> Duration {
        if before == DeviceStatus::Online {
            *self = Self::default();
        }
        let wait = (Self::FIRST * 2u32.pow(self.failures.min(6))).min(Self::LONGEST);
        let reason = format!("{err:#}");
        if reason == self.last {
            debug!(attempt = self.failures + 1, "{what} is still not reachable");
        } else {
            warn!(error = %reason, "{what} is not reachable; trying again less and less often");
        }
        self.failures += 1;
        self.last = reason;
        self.since.get_or_insert_with(Utc::now);
        self.next = Some(Utc::now() + wait);
        wait
    }

    pub(crate) fn mark(&self, info: &mut BridgeInfo) {
        info.failing_since = self.since;
        info.next_try = self.next;
    }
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

/// What a person typed in for something that was found.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AddDiscovered {
    pub name: Option<String>,
    pub area_id: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub key: Option<String>,
}

/// Secrets in a bridge config, on the top level and per `ESPHome` node.
const SECRETS: [&str; 2] = ["password", "encryption_key"];

fn is_blank(v: Option<&Value>) -> bool {
    v.is_none_or(|v| v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty()))
}

/// Forms never get to see a secret, so they send it back empty: that means "as before", as long
/// as it still goes to the same host and port.
fn keep_secrets(new: &mut Value, old: &Value) {
    let host = |v: &Value| v.get("broker_host").or_else(|| v.get("host")).cloned();
    let port = |v: &Value| v.get("broker_port").or_else(|| v.get("port")).cloned();
    let same_port = port(new).is_none_or(|p| port(old).is_none_or(|o| o == p));
    if !is_blank(host(new).as_ref()) && host(new) == host(old) && same_port && new.is_object() {
        for key in SECRETS {
            if is_blank(new.get(key)) && !is_blank(old.get(key)) {
                new[key] = old[key].clone();
            }
        }
    }
    if let (Some(nodes), Some(before)) = (
        new.get_mut("nodes").and_then(Value::as_array_mut),
        old.get("nodes").and_then(Value::as_array),
    ) {
        for node in nodes {
            if let Some(b) = before.iter().find(|b| b["id"] == node["id"]) {
                keep_secrets(node, b);
            }
        }
    }
}

/// Takes the secrets out and says which are set (`has_password`, `has_encryption_key`).
fn hide_secrets(config: &mut Value) {
    if let Some(map) = config.as_object_mut() {
        for key in SECRETS {
            if let Some(v) = map.remove(key) {
                map.insert(format!("has_{key}"), json!(!is_blank(Some(&v))));
            }
        }
    }
    if let Some(nodes) = config.get_mut("nodes").and_then(Value::as_array_mut) {
        nodes.iter_mut().for_each(hide_secrets);
    }
}

pub struct BridgeManager {
    base_cfg: BridgesConfig,
    registry: Arc<StateRegistry>,
    store: Arc<dyn StateStore>,
    bridges: RwLock<HashMap<String, Arc<dyn ProtocolBridge>>>,
    tasks: RwLock<HashMap<String, CancellationToken>>,
    root_shutdown: RwLock<Option<CancellationToken>>,
    discovery: Arc<Discovery>,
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

        let nut: Arc<dyn ProtocolBridge> = NutBridge::new(cfg.nut.clone());
        bridges.insert(nut.id().to_string(), nut);

        let discovery = Arc::new(Discovery::new(
            cfg.discovery.clone(),
            Arc::clone(&registry),
            Arc::clone(&store),
        ));
        Arc::new(Self {
            base_cfg: cfg.clone(),
            registry,
            store,
            bridges: RwLock::new(bridges),
            tasks: RwLock::new(HashMap::new()),
            root_shutdown: RwLock::new(None),
            discovery,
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
                let base = serde_json::to_value(&mgr.base_cfg.zigbee_mqtt).unwrap_or_default();
                for mut rec in records {
                    if rec.id == discovery::RECORD {
                        mgr.discovery.load(&rec).await;
                        continue;
                    }
                    // Stored before passwords were kept: the one from the environment still counts.
                    if rec.id == "zigbee_mqtt" {
                        keep_secrets(&mut rec.config, &base);
                    }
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

    pub async fn start_all(self: &Arc<Self>, shutdown: CancellationToken) {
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
        if !self.base_cfg.discovery.enabled {
            return;
        }
        if self.base_cfg.discovery.automatic {
            let listener = Arc::clone(&self.discovery);
            let stop = shutdown.clone();
            tokio::spawn(async move { listener.listen(stop).await });
        }
        let mgr = Arc::clone(self);
        tokio::spawn(async move {
            let known = || mgr.known_hosts();
            mgr.discovery.run(known, shutdown).await;
        });
    }

    pub fn discovery(&self) -> &Arc<Discovery> {
        &self.discovery
    }

    /// Starts a search now, with `extra` networks on top. Returns at once.
    pub fn search(self: &Arc<Self>, extra: Vec<ipnet::Ipv4Net>) {
        let mgr = Arc::clone(self);
        tokio::spawn(async move {
            let known = mgr.known_hosts().await;
            mgr.discovery.search(&known, &extra).await;
        });
    }

    /// What was found and is not connected yet.
    pub async fn discovered(&self) -> Vec<Found> {
        let records = self.records().await;
        let config = |id: &str| records.iter().find(|r| r.id == id && r.enabled);
        let mut working = HashMap::new();
        for b in self.registry.list_bridges().await {
            working.insert(b.id.clone(), b.status == DeviceStatus::Online);
        }
        self.discovery
            .list()
            .await
            .into_iter()
            .filter(|f| match f.bridge.as_str() {
                "" => true,
                "esphome" => !config("esphome")
                    .and_then(|r| r.config.get("nodes"))
                    .and_then(Value::as_array)
                    .is_some_and(|nodes| {
                        nodes.iter().any(|n| {
                            let text = |k: &str| n.get(k).and_then(Value::as_str).unwrap_or("");
                            let host = text("host").trim_end_matches(".local");
                            host == f.host
                                || zigbee_mqtt::slugify(host) == zigbee_mqtt::slugify(&f.name)
                                || text("id") == zigbee_mqtt::slugify(&f.name)
                        })
                    }),
                // A device to pair needs the server; the server itself is wanted only once.
                "matter" if f.needs == Needs::Code => true,
                // One that is set up but does not work does not hide one that is there.
                other => match config(other) {
                    None => true,
                    Some(r) => {
                        !working.get(other).copied().unwrap_or(false)
                            && !points_at(&r.endpoint, &f.host, f.port)
                    }
                },
            })
            .collect()
    }

    /// Hosts the app is connected to, and addresses their devices report. The home is around them.
    async fn known_hosts(&self) -> Vec<Known> {
        let mut out: Vec<Known> = Vec::new();
        let mut add = |host: &str, name: &str| {
            let host = host.trim().trim_matches(['[', ']']);
            if !host.is_empty() && !out.iter().any(|k| k.host == host) {
                out.push(Known {
                    host: host.to_string(),
                    name: name.to_string(),
                });
            }
        };
        for r in self.records().await.iter().filter(|r| r.enabled) {
            let text = |k: &str| r.config.get(k).and_then(Value::as_str);
            for key in ["host", "broker_host"] {
                if let Some(h) = text(key) {
                    add(h, h);
                }
            }
            if let Some(h) = text("ws_url").and_then(url_host) {
                add(h, h);
            }
            for n in r.config["nodes"].as_array().into_iter().flatten() {
                let host = n["host"].as_str().unwrap_or_default();
                add(host, n["name"].as_str().unwrap_or(host));
            }
        }
        for d in self.registry.list_devices().await {
            let Some(meta) = d.metadata.as_object() else {
                continue;
            };
            for v in meta.values().filter_map(Value::as_str) {
                let host = url_host(v).unwrap_or(v);
                if host.parse::<std::net::IpAddr>().is_ok() {
                    add(host, &d.name);
                }
            }
        }
        out.truncate(64);
        out
    }

    /// Connects something that was found.
    pub async fn add_discovered(&self, id: &str, with: AddDiscovered) -> Result<BridgeInfo> {
        let found = self
            .discovery
            .get(id)
            .await
            .ok_or_else(|| anyhow!("this is no longer in the network; search again"))?;
        let mut rec = self
            .records()
            .await
            .into_iter()
            .find(|r| r.id == found.bridge)
            .ok_or_else(|| anyhow!("unknown bridge '{}'", found.bridge))?;
        rec.enabled = true;
        rec.updated_at = Utc::now();
        if !rec.config.is_object() {
            rec.config = json!({});
        }
        let (host, port) = (found.host.as_str(), found.port);
        let at = discovery::probes::authority(host, port);
        rec.config["enabled"] = json!(true);
        match found.bridge.as_str() {
            "" => {
                return Err(anyhow!("{} cannot be connected yet", found.kind.label()));
            }
            "zigbee_mqtt" => {
                rec.endpoint = format!("mqtt://{at}");
                rec.config["broker_host"] = json!(host);
                rec.config["broker_port"] = json!(port);
                if let Some(topic) = found.topic.filter(|_| found.kind == Kind::Zigbee2mqtt) {
                    rec.config["base_topic"] = json!(topic);
                }
                rec.config["username"] = json!(with.username.filter(|u| !u.is_empty()));
                rec.config["password"] = json!(with.password.filter(|p| !p.is_empty()));
            }
            "nut" => {
                rec.endpoint.clone_from(&at);
                rec.config["host"] = json!(host);
                rec.config["port"] = json!(port);
            }
            "matter" if found.needs == Needs::Code => {
                return Err(anyhow!("a Matter device is paired with its code"));
            }
            "matter" => {
                rec.endpoint = format!("ws://{at}/ws");
                rec.config["ws_url"] = json!(rec.endpoint);
            }
            "zwave" => {
                rec.endpoint = format!("ws://{at}");
                rec.config["ws_url"] = json!(rec.endpoint);
            }
            _ => {
                let name = with
                    .name
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| found.name.clone());
                let node = json!({
                    "id": zigbee_mqtt::slugify(&found.name),
                    "name": name.trim(),
                    "area_id": with.area_id.filter(|a| !a.is_empty()),
                    "host": host,
                    "port": port,
                    "password": with.password.unwrap_or_default(),
                    "encryption_key": with.key.unwrap_or_default().trim(),
                });
                let mut nodes = rec.config["nodes"].as_array().cloned().unwrap_or_default();
                nodes.retain(|n| n["id"] != node["id"]);
                nodes.push(node);
                rec.endpoint = format!("{} node(s)", nodes.len());
                rec.config["nodes"] = json!(nodes);
            }
        }
        self.reload_bridge(rec).await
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

    /// The connections as the web interface sees them, without secrets.
    pub async fn default_config_records(&self) -> Vec<BridgeConfigRecord> {
        let mut records = self.records().await;
        for r in &mut records {
            hide_secrets(&mut r.config);
        }
        records
    }

    /// The connections as they are used: stored ones first, then the configuration file.
    async fn records(&self) -> Vec<BridgeConfigRecord> {
        let now = Utc::now();
        let stored = self.store.list_bridge_configs().await.unwrap_or_default();
        let by_id: HashMap<String, BridgeConfigRecord> =
            stored.into_iter().map(|r| (r.id.clone(), r)).collect();

        ["matter", "zigbee_mqtt", "zwave", "esphome", "nut"]
            .into_iter()
            .map(|id| {
                if let Some(rec) = by_id.get(id) {
                    let mut rec = rec.clone();
                    if id == "zigbee_mqtt" {
                        let base = serde_json::to_value(&self.base_cfg.zigbee_mqtt);
                        keep_secrets(&mut rec.config, &base.unwrap_or_default());
                    }
                    return rec;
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
                        let z = &self.base_cfg.zigbee_mqtt;
                        BridgeConfigRecord {
                            id: "zigbee_mqtt".to_string(),
                            protocol: Protocol::Zigbee,
                            endpoint: format!("mqtt://{}:{}", z.broker_host, z.broker_port),
                            enabled: z.enabled,
                            config: serde_json::to_value(z).unwrap_or_else(|_| json!({})),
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
                    "nut" => BridgeConfigRecord {
                        id: "nut".to_string(),
                        protocol: Protocol::Nut,
                        endpoint: self.base_cfg.nut.endpoint(),
                        enabled: self.base_cfg.nut.enabled,
                        config: serde_json::to_value(&self.base_cfg.nut)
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

    pub async fn reload_bridge(&self, mut rec: BridgeConfigRecord) -> Result<BridgeInfo> {
        if let Some(old) = self.records().await.into_iter().find(|r| r.id == rec.id) {
            keep_secrets(&mut rec.config, &old.config);
        }
        let bridge = build_bridge_from_record(&self.base_cfg, Some(&rec), &rec.id)?;
        // Stored with its password: without it the connection would be gone after a restart.
        self.store.upsert_bridge_config(&rec).await?;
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

    /// Tries a connection again right now instead of waiting for its turn.
    pub async fn retry_bridge(&self, id: &str) -> Result<BridgeInfo> {
        let rec = self.records().await.into_iter().find(|r| r.id == id);
        let bridge = build_bridge_from_record(&self.base_cfg, rec.as_ref(), id)?;
        self.bridges
            .write()
            .await
            .insert(id.to_string(), Arc::clone(&bridge));
        let info = bridge.info().await;
        if let Some(root) = self.root_shutdown.read().await.clone() {
            self.spawn_bridge_task(id, bridge, &root).await;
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
    let flow = live_flow(entities);
    flow.metered.then(|| EnergySample {
        recorded_at: Utc::now(),
        solar_w: flow.solar_w,
        home_w: flow.home_w,
        grid_import_w: flow.grid_import_w,
        grid_export_w: flow.grid_export_w,
        battery_charge_w: flow.battery_charge_w,
        battery_discharge_w: flow.battery_discharge_w,
        battery_soc_pct: flow.battery_soc_pct,
    })
}

/// The host in `scheme://host:port/path`.
fn url_host(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    let rest = rest.split(['/', '?']).next()?;
    let rest = rest.rsplit_once('@').map_or(rest, |(_, r)| r);
    if let Some(v6) = rest.strip_prefix('[') {
        return v6.split(']').next();
    }
    Some(rest.rsplit_once(':').map_or(rest, |(h, _)| h)).filter(|h| !h.is_empty())
}

fn points_at(endpoint: &str, host: &str, port: u16) -> bool {
    let at = discovery::probes::authority(host, port);
    let rest = endpoint.split_once("://").map_or(endpoint, |(_, r)| r);
    rest.split('/').next() == Some(at.as_str())
}

/// Commands that are counted under their own name.
const ACTIONS: [&str; 12] = [
    "turn_on",
    "turn_off",
    "toggle",
    "open",
    "close",
    "stop",
    "lock",
    "unlock",
    "set_brightness",
    "set_color_temp",
    "set_position",
    "set_temperature",
];

/// Every board keeps a connection of its own.
const MAX_NODES: usize = 200;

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
            let own =
                rec.and_then(|r| serde_json::from_value::<ZigbeeMqttConfig>(r.config.clone()).ok());
            let is_own = own.is_some();
            let mut cfg = own.unwrap_or_else(|| base.zigbee_mqtt.clone());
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
            // The password of the configuration file is for the broker named there.
            let named = &base.zigbee_mqtt;
            if !is_own
                && (&cfg.broker_host, cfg.broker_port) != (&named.broker_host, named.broker_port)
            {
                cfg.password = None;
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
            if cfg.nodes.len() > MAX_NODES {
                return Err(anyhow!("no more than {MAX_NODES} ESPHome boards"));
            }
            Ok(EsphomeBridge::new(cfg))
        }
        "nut" => {
            let mut cfg = rec
                .and_then(|r| serde_json::from_value::<NutBridgeConfig>(r.config.clone()).ok())
                .unwrap_or_else(|| base.nut.clone());
            if let Some(r) = rec {
                cfg.enabled = r.enabled;
            }
            if cfg.enabled && cfg.host.trim().is_empty() {
                return Err(anyhow!("nut.host is required"));
            }
            Ok(NutBridge::new(cfg))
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
        // Every new label is kept for good, so made-up names share one.
        let action = ACTIONS
            .into_iter()
            .find(|a| *a == cmd.action)
            .unwrap_or("other");
        metrics::counter!(
            "homemanager_bridge_commands_total",
            "protocol" => entity.protocol.as_str(),
            "action" => action,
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

#[cfg(test)]
mod secret_tests {
    use super::*;

    #[test]
    fn an_empty_password_means_as_before_and_never_leaves() {
        let old = json!({ "broker_host": "a", "password": "p",
            "nodes": [{ "id": "n", "host": "h", "encryption_key": "k" }] });
        let mut same = json!({ "broker_host": "a", "password": null,
            "nodes": [{ "id": "n", "host": "h", "encryption_key": "" }] });
        keep_secrets(&mut same, &old);
        assert_eq!(same["password"], "p");
        assert_eq!(same["nodes"][0]["encryption_key"], "k");
        // Another host must not receive the password of the first one.
        let mut moved = json!({ "broker_host": "b", "password": null });
        keep_secrets(&mut moved, &old);
        assert!(moved["password"].is_null());
        // Neither must another port of it, nor a host that is not named.
        let with_port = json!({ "broker_host": "a", "broker_port": 1883, "password": "p" });
        for config in [
            json!({ "broker_host": "a", "broker_port": 1884, "password": "" }),
            json!({ "password": " " }),
        ] {
            let mut moved = config.clone();
            keep_secrets(&mut moved, &with_port);
            assert_eq!(moved, config);
        }
        hide_secrets(&mut same);
        assert_eq!(same["has_password"], json!(true));
        assert!(!same.to_string().contains("\"k\""));
    }
}

#[cfg(test)]
mod connection_tests {
    use super::*;

    #[test]
    fn a_missing_server_is_tried_less_and_less_often() {
        let mut r = Retry::default();
        let err = anyhow!("refused");
        let waits: Vec<u64> = (0..8)
            .map(|_| r.failed("x", &err, DeviceStatus::Degraded).as_secs())
            .collect();
        assert_eq!(waits, [5, 10, 20, 40, 80, 160, 300, 300]);
        let since = r.since;
        assert!(since.is_some());
        // It worked in between: start over.
        assert_eq!(r.failed("x", &err, DeviceStatus::Online).as_secs(), 5);
        assert_ne!(r.since, since);
    }

    #[test]
    fn hosts_come_out_of_addresses() {
        assert_eq!(url_host("ws://10.0.0.5:5580/ws"), Some("10.0.0.5"));
        assert_eq!(url_host("http://[fd00::5]:80/"), Some("fd00::5"));
        assert_eq!(url_host("http://a@host/x"), Some("host"));
        assert_eq!(url_host("not an address"), None);
        assert!(points_at("ws://127.0.0.1:5580/ws", "127.0.0.1", 5580));
        assert!(!points_at("ws://127.0.0.1:5580/ws", "10.0.0.5", 5580));
    }
}

#[cfg(test)]
mod stranger_tests {
    use super::*;
    use crate::zigbee_mqtt::{build_z2m_command_payload, is_plain_topic};

    #[test]
    fn addresses_are_shown_without_logins() {
        assert_eq!(
            shown_url("ws://me:pw@host:3000/ws?token=x"),
            "ws://host:3000/ws"
        );
        assert_eq!(shown_url("ws://host:3000"), "ws://host:3000");
    }

    #[test]
    fn strangers_cannot_name_wide_topics() {
        assert!(is_plain_topic("zigbee2mqtt/lamp"));
        for topic in ["", "#", "a/+/b", "$SYS/broker", "a\nb"] {
            assert!(!is_plain_topic(topic), "{topic}");
        }
    }

    #[test]
    fn unknown_commands_never_reach_a_device() {
        let cmd = EntityCommand {
            entity_id: "lock.door".to_string(),
            action: "raw".to_string(),
            params: json!({ "pin_code": 1 }),
        };
        assert!(build_z2m_command_payload(&cmd).is_err());
    }
}
