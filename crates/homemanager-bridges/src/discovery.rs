//! Finds what could be connected, without anybody typing an address: things that announce
//! themselves (mDNS, SSDP), well-known names, and a calm search of the networks the home is in.
//! Every hit has answered in its own protocol; an open port alone is not listed.

pub mod networks;
pub mod probes;

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::{StreamExt, stream};
use ipnet::Ipv4Net;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::{Notify, RwLock};
use tokio::time::timeout;
use tracing::{debug, info, warn};

use homemanager_core::CancellationToken;
use homemanager_core::config::DiscoveryConfig;
use homemanager_core::model::{BridgeConfigRecord, HomemanagerEvent, Protocol};
use homemanager_core::registry::StateRegistry;
use homemanager_db::StateStore;

use self::networks::{Chosen, Fence, Reason, Seed, Surroundings, Why, is_home_address};
use self::probes::{Pacer, clean, readable};

pub use self::networks::parse_network;

/// Id of the stored record with settings and results.
pub const RECORD: &str = "discovery";

/// Announcements and what they stand for.
const SERVICES: [(&str, Kind); 12] = [
    ("_esphomelib._tcp.local.", Kind::Esphome),
    ("_matterc._udp.local.", Kind::MatterDevice),
    ("_mqtt._tcp.local.", Kind::MqttBroker),
    ("_nut._tcp.local.", Kind::Nut),
    ("_zwave-js-server._tcp.local.", Kind::ZwaveJs),
    ("_shelly._tcp.local.", Kind::Shelly),
    ("_wled._tcp.local.", Kind::Wled),
    ("_hue._tcp.local.", Kind::Hue),
    ("_googlecast._tcp.local.", Kind::Cast),
    ("_ipp._tcp.local.", Kind::Printer),
    ("_home-assistant._tcp.local.", Kind::HomeAssistant),
    ("_hap._tcp.local.", Kind::Homekit),
];

/// Names such services usually have in a container network.
const NAMES: [&str; 9] = [
    "mosquitto",
    "mosquitto.zigbee.svc",
    "mqtt",
    "zigbee2mqtt",
    "nut",
    "matter-server",
    "matter-server.matter.svc",
    "zwave-js-ui",
    "zwave-js-ui.zwave.svc",
];

/// Connections per second and machines asked at the same time.
const PACE: u32 = 250;
const AT_ONCE: usize = 48;
/// Not seen in this many searches in a row: gone.
const GONE_AFTER: u8 = 3;
const FIRST_WAIT: Duration = Duration::from_mins(15);
const LONGEST_WAIT: Duration = Duration::from_hours(6);
const MAX_BROWSERS: usize = 8;
/// Announcements cost nothing to make up.
const MAX_FOUND: usize = 500;

/// What has to be typed in before it can be added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Needs {
    Nothing,
    /// User name and password.
    Login,
    /// The API encryption key of an `ESPHome` board.
    Key,
    /// The pairing code of a Matter device.
    Code,
}

/// What was recognised.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    MqttBroker,
    Zigbee2mqtt,
    ZwaveJs,
    ZwaveUi,
    MatterServer,
    MatterDevice,
    Esphome,
    Nut,
    Shelly,
    Tasmota,
    Wled,
    Hue,
    HomeAssistant,
    Cast,
    Sonos,
    Homekit,
    Printer,
    Camera,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::MqttBroker => "MQTT broker",
            Self::Zigbee2mqtt => "Zigbee2MQTT",
            Self::ZwaveJs => "Z-Wave JS",
            Self::ZwaveUi => "Z-Wave JS UI",
            Self::MatterServer => "Matter server",
            Self::MatterDevice => "Matter device",
            Self::Esphome => "ESPHome board",
            Self::Nut => "UPS",
            Self::Shelly => "Shelly",
            Self::Tasmota => "Tasmota device",
            Self::Wled => "WLED light",
            Self::Hue => "Hue bridge",
            Self::HomeAssistant => "Home Assistant",
            Self::Cast => "Google Cast",
            Self::Sonos => "Sonos speaker",
            Self::Homekit => "HomeKit device",
            Self::Printer => "Printer",
            Self::Camera => "Camera",
        }
    }

    fn detail(self) -> &'static str {
        match self {
            Self::MqttBroker => "Connects Zigbee and other devices that use MQTT",
            Self::Zigbee2mqtt => "Connects Zigbee devices",
            Self::ZwaveJs | Self::ZwaveUi => "Connects Z-Wave devices",
            Self::MatterServer => "Connects Matter and Thread devices",
            Self::MatterDevice => "Ready to pair",
            Self::Esphome => "Board with ESPHome",
            Self::Nut => "Shares its state over NUT",
            Self::Shelly => "Switch or meter",
            Self::Tasmota => "Switch or sensor with Tasmota",
            Self::Wled => "LED strip",
            Self::Hue => "Philips Hue",
            Self::HomeAssistant => "Another smart home server",
            Self::Cast => "Speaker or screen",
            Self::Sonos => "Speaker",
            Self::Homekit => "Made for Apple Home",
            Self::Printer => "Network printer",
            Self::Camera => "Video over RTSP",
        }
    }

    /// The bridge that takes it; empty when the app cannot connect it.
    pub fn bridge(self) -> &'static str {
        match self {
            Self::MqttBroker | Self::Zigbee2mqtt => "zigbee_mqtt",
            Self::ZwaveJs => "zwave",
            Self::MatterServer | Self::MatterDevice => "matter",
            Self::Esphome => "esphome",
            Self::Nut => "nut",
            _ => "",
        }
    }

    /// What a person can do about something that cannot be added.
    pub fn hint(self) -> &'static str {
        match self {
            Self::ZwaveUi => {
                "Its WebSocket server is off or not reachable. Switch it on in its settings under Home Assistant, then search again."
            }
            Self::Hue => {
                "Not supported directly. With a Matter server you can add it with the Matter code from the Hue app."
            }
            Self::HomeAssistant => {
                "Not needed as a source. Its Zigbee2MQTT, Z-Wave JS or ESPHome can be connected here directly."
            }
            Self::Shelly
            | Self::Tasmota
            | Self::Wled
            | Self::Cast
            | Self::Sonos
            | Self::Homekit
            | Self::Printer
            | Self::Camera => "Not supported yet.",
            _ => "",
        }
    }

    /// Path of the WebSocket on the server.
    fn path(self) -> &'static str {
        if self == Self::MatterServer {
            "/ws"
        } else {
            ""
        }
    }

    /// When a machine answers as several things that cannot be added, the most telling one counts.
    fn rank(self) -> u8 {
        match self {
            Self::Homekit => 2,
            Self::Cast | Self::Camera => 1,
            _ => 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub id: String,
    pub kind: Kind,
    /// The bridge that takes it; empty when it cannot be connected.
    pub bridge: String,
    pub name: String,
    pub detail: String,
    /// What to do when it cannot be added.
    #[serde(default)]
    pub hint: String,
    pub host: String,
    pub port: u16,
    pub needs: Needs,
    /// Base topic of `Zigbee2MQTT`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    /// Said so itself instead of being found by a search.
    #[serde(default)]
    pub announced: bool,
    pub first_seen: DateTime<Utc>,
    pub seen_at: DateTime<Utc>,
    #[serde(default)]
    missed: u8,
    /// Serial number or host name: stays the same when the address changes.
    #[serde(skip)]
    key: Option<String>,
    /// The broker as `Zigbee2MQTT` names it.
    #[serde(skip)]
    via: Option<String>,
}

impl Found {
    fn new(kind: Kind, host: &str, port: u16) -> Self {
        let now = Utc::now();
        Self {
            id: String::new(),
            kind,
            bridge: kind.bridge().to_string(),
            name: kind.label().to_string(),
            detail: kind.detail().to_string(),
            hint: kind.hint().to_string(),
            host: host.to_string(),
            port,
            needs: Needs::Nothing,
            topic: None,
            announced: false,
            first_seen: now,
            seen_at: now,
            missed: 0,
            key: None,
            via: None,
        }
    }

    /// The id depends on what is known by now.
    fn named(mut self) -> Self {
        let kind = match self.kind {
            // One broker is one thing, whoever runs on it.
            Kind::Zigbee2mqtt if !self.bridge.is_empty() => Kind::MqttBroker,
            k => k,
        };
        let kind = json!(kind).as_str().unwrap_or_default().to_string();
        self.id = match &self.key {
            Some(k) => format!("{kind}-{}", crate::zigbee_mqtt::slugify(k)),
            None => format!("{kind}-{}-{}", self.host, self.port),
        };
        self
    }
}

/// Something the app already talks to: a host name or address and what it is called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub host: String,
    pub name: String,
}

/// What people set in the web interface. Kept in the database, on top of the configuration file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub off: bool,
    pub networks: Vec<String>,
    pub exclude: Vec<String>,
    /// Ids nobody wants to see, with their names.
    pub ignored: BTreeMap<String, String>,
}

/// A network of the last search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Searched {
    pub network: Ipv4Net,
    pub reasons: Vec<Reason>,
    /// Things recognised in it.
    pub found: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Memory {
    settings: Settings,
    found: Vec<Found>,
    searched: Vec<Searched>,
    last_scan: Option<DateTime<Utc>>,
}

pub struct Discovery {
    cfg: DiscoveryConfig,
    registry: Arc<StateRegistry>,
    store: Arc<dyn StateStore>,
    surroundings: Surroundings,
    settings: RwLock<Settings>,
    found: RwLock<BTreeMap<String, Found>>,
    searched: RwLock<Vec<Searched>>,
    browsers: RwLock<VecDeque<IpAddr>>,
    scanning: AtomicBool,
    done: AtomicUsize,
    total: AtomicUsize,
    last_scan: RwLock<Option<DateTime<Utc>>>,
    next_scan: RwLock<Option<DateTime<Utc>>>,
    wake: Notify,
}

impl Discovery {
    pub fn new(
        cfg: DiscoveryConfig,
        registry: Arc<StateRegistry>,
        store: Arc<dyn StateStore>,
    ) -> Self {
        let surroundings = if cfg.automatic {
            Surroundings::read()
        } else {
            Surroundings::default()
        };
        Self {
            cfg,
            registry,
            store,
            surroundings,
            settings: RwLock::default(),
            found: RwLock::default(),
            searched: RwLock::default(),
            browsers: RwLock::default(),
            scanning: AtomicBool::new(false),
            done: AtomicUsize::new(0),
            total: AtomicUsize::new(0),
            last_scan: RwLock::default(),
            next_scan: RwLock::default(),
            wake: Notify::new(),
        }
    }

    pub fn config(&self) -> &DiscoveryConfig {
        &self.cfg
    }

    pub async fn enabled(&self) -> bool {
        self.cfg.enabled && !self.settings.read().await.off
    }

    pub fn scanning(&self) -> bool {
        self.scanning.load(Ordering::Relaxed)
    }

    /// Addresses asked so far and in all.
    pub fn progress(&self) -> (usize, usize) {
        (
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        )
    }

    pub async fn last_scan(&self) -> Option<DateTime<Utc>> {
        *self.last_scan.read().await
    }

    pub async fn next_scan(&self) -> Option<DateTime<Utc>> {
        *self.next_scan.read().await
    }

    pub async fn searched(&self) -> Vec<Searched> {
        self.searched.read().await.clone()
    }

    pub async fn settings(&self) -> Settings {
        self.settings.read().await.clone()
    }

    pub async fn get(&self, id: &str) -> Option<Found> {
        self.found.read().await.get(id).cloned()
    }

    /// Everything that is there. A machine that answers as several things the app cannot connect
    /// is listed once.
    pub async fn list(&self) -> Vec<Found> {
        let found = self.found.read().await;
        found
            .values()
            .filter(|f| {
                !f.bridge.is_empty()
                    || !found.values().any(|o| {
                        o.id != f.id
                            && o.host == f.host
                            && ((o.bridge.is_empty()
                                && (o.kind.rank(), &o.id) < (f.kind.rank(), &f.id))
                                || (f.kind == Kind::ZwaveUi && o.kind == Kind::ZwaveJs))
                    })
            })
            .cloned()
            .collect()
    }

    // --- Settings -------------------------------------------------------------------------------

    /// Reads what was stored by [`Self::save`].
    pub async fn load(&self, record: &BridgeConfigRecord) {
        match serde_json::from_value::<Memory>(record.config.clone()) {
            Ok(m) => {
                *self.settings.write().await = m.settings;
                *self.found.write().await = m
                    .found
                    .into_iter()
                    .map(|f| {
                        // Whoever is still there says so again.
                        let f = Found {
                            announced: false,
                            ..f
                        };
                        (f.id.clone(), f)
                    })
                    .collect();
                *self.searched.write().await = m.searched;
                *self.last_scan.write().await = m.last_scan;
            }
            Err(err) => warn!(error = %err, "stored discovery results are not readable"),
        }
    }

    async fn save(&self) {
        let memory = Memory {
            settings: self.settings().await,
            found: self.found.read().await.values().cloned().collect(),
            searched: self.searched().await,
            last_scan: self.last_scan().await,
        };
        let record = BridgeConfigRecord {
            id: RECORD.to_string(),
            protocol: Protocol::Virtual,
            endpoint: String::new(),
            enabled: !memory.settings.off,
            config: serde_json::to_value(memory).unwrap_or_default(),
            updated_at: Utc::now(),
        };
        if let Err(err) = self.store.upsert_bridge_config(&record).await {
            warn!(error = %err, "could not store the discovery results");
        }
    }

    /// Checks and keeps what a person set, then searches again with it.
    pub async fn configure(
        &self,
        off: bool,
        networks: Vec<String>,
        exclude: Vec<String>,
    ) -> Result<()> {
        let mut nets = Vec::new();
        for n in networks.iter().filter(|n| !n.trim().is_empty()) {
            nets.push(parse_network(n)?.to_string());
        }
        let mut out = Vec::new();
        for n in exclude.iter().filter(|n| !n.trim().is_empty()) {
            out.push(networks::parse_exclude(n)?.to_string());
        }
        {
            let mut s = self.settings.write().await;
            s.off = off;
            s.networks = nets;
            s.exclude = out;
        }
        let fence = self.fence().await;
        self.found
            .write()
            .await
            .retain(|_, f| !f.host.parse::<IpAddr>().is_ok_and(|ip| fence.excludes(ip)));
        self.changed().await;
        self.wake.notify_one();
        Ok(())
    }

    /// Hides something for good, or shows it again.
    pub async fn ignore(&self, id: &str, ignore: bool) {
        {
            let mut s = self.settings.write().await;
            if ignore {
                let name = self.get(id).await.map_or_default(|f| f.name);
                s.ignored.insert(id.to_string(), name);
            } else {
                s.ignored.remove(id);
            }
        }
        self.changed().await;
    }

    async fn changed(&self) {
        self.save().await;
        self.registry
            .bus()
            .publish(HomemanagerEvent::DiscoveryChanged);
    }

    async fn fence(&self) -> Fence {
        let settings = self.settings.read().await;
        Fence {
            internal: self.surroundings.internal(),
            excluded: self
                .cfg
                .exclude
                .iter()
                .chain(&settings.exclude)
                .filter_map(|n| networks::parse_exclude(n).ok())
                .collect(),
        }
    }

    // --- What turns up --------------------------------------------------------------------------

    /// Adds a find; true when it was not there before.
    async fn add(&self, found: Found) -> bool {
        let mut found = found.named();
        let mut list = self.found.write().await;
        // The same service under an id from before its name was known.
        list.retain(|id, f| {
            *id == found.id
                || f.kind != found.kind
                || (&f.host, f.port) != (&found.host, found.port)
        });
        let old = list.get(&found.id);
        if old.is_none() && list.len() >= MAX_FOUND {
            return false;
        }
        if let Some(old) = old {
            found.first_seen = old.first_seen;
            // A broker with a login does not say again that Zigbee2MQTT runs on it.
            if old.kind == Kind::Zigbee2mqtt && found.kind == Kind::MqttBroker {
                found.kind = old.kind;
                found.name.clone_from(&old.name);
                found.detail.clone_from(&old.detail);
                found.topic.clone_from(&old.topic);
            }
        }
        let is_new = old.is_none();
        let (id, name, at) = (found.id.clone(), found.name.clone(), found.host.clone());
        list.insert(id.clone(), found);
        drop(list);
        if is_new && !self.settings.read().await.ignored.contains_key(&id) {
            info!(what = %name, host = %at, "found in the network");
            self.registry
                .append_log("info", RECORD, format!("Found {name} at {at}"))
                .await;
        }
        is_new
    }

    /// Remembers where a signed-in person sits. `ip` must come from a trusted source, not from a
    /// header anybody can write.
    pub async fn saw_browser(&self, ip: IpAddr) {
        if !self.cfg.automatic || !is_home_address(ip) || !self.fence().await.allows(ip) {
            return;
        }
        {
            let mut list = self.browsers.write().await;
            if list.contains(&ip) {
                return;
            }
            list.push_front(ip);
            list.truncate(MAX_BROWSERS);
        }
        let covered = match ip {
            IpAddr::V4(v4) => self
                .searched
                .read()
                .await
                .iter()
                .any(|s| s.network.contains(&v4)),
            IpAddr::V6(_) => true,
        };
        if !covered {
            self.wake.notify_one();
        }
    }

    /// Listens for announcements until `shutdown`.
    pub async fn listen(&self, shutdown: CancellationToken) {
        let daemon = match mdns_sd::ServiceDaemon::new() {
            Ok(d) => d,
            Err(err) => {
                info!(error = %err, "no mDNS here; only the network search finds devices");
                return;
            }
        };
        let mut streams = stream::SelectAll::new();
        for (service, kind) in SERVICES {
            match daemon.browse(service) {
                Ok(rx) => streams.push(rx.into_stream().map(move |ev| (kind, ev))),
                Err(err) => debug!(service, error = %err, "cannot browse"),
            }
        }
        let mut names: HashMap<String, String> = HashMap::new();
        loop {
            let next = tokio::select! {
                () = shutdown.cancelled() => break,
                ev = streams.next() => ev,
            };
            match next {
                Some((kind, mdns_sd::ServiceEvent::ServiceResolved(info))) => {
                    if self.enabled().await
                        && let Some(found) = from_announcement(kind, &info)
                    {
                        let fence = self.fence().await;
                        let left_alone = info
                            .get_addresses()
                            .iter()
                            .any(|a| fence.excludes(a.to_ip_addr()));
                        let ip = found.host.parse::<IpAddr>();
                        if ip.is_ok_and(|ip| !fence.allows(ip)) || left_alone {
                            continue;
                        }
                        let found = found.named();
                        if names.len() < 2 * MAX_FOUND {
                            names.insert(info.get_fullname().to_string(), found.id.clone());
                        }
                        if self.add(found).await {
                            self.changed().await;
                        }
                    }
                }
                Some((_, mdns_sd::ServiceEvent::ServiceRemoved(_, fullname))) => {
                    if let Some(id) = names.remove(&fullname)
                        && self.found.write().await.remove(&id).is_some()
                    {
                        self.changed().await;
                    }
                }
                Some(_) => {}
                None => break,
            }
        }
        let _ = daemon.shutdown();
    }

    // --- Searching ------------------------------------------------------------------------------

    /// Searches after the start and then again and again, less often while nothing changes.
    /// `known` names what is connected at that moment.
    pub async fn run<F, Fut>(&self, known: F, shutdown: CancellationToken)
    where
        F: Fn() -> Fut + Send + Sync,
        Fut: Future<Output = Vec<Known>> + Send,
    {
        // The connections come first; what they reach is not news.
        tokio::select! {
            () = shutdown.cancelled() => return,
            () = tokio::time::sleep(Duration::from_secs(8)) => {}
        }
        let mut wait = FIRST_WAIT;
        loop {
            if self.enabled().await {
                let before = self.searched().await.len();
                let new = self.search(&known().await, &[]).await.unwrap_or(0);
                let same = new == 0 && before == self.searched().await.len();
                wait = if same {
                    (wait * 2).min(LONGEST_WAIT)
                } else {
                    FIRST_WAIT
                };
                *self.next_scan.write().await = Some(Utc::now() + wait);
            } else {
                *self.next_scan.write().await = None;
            }
            tokio::select! {
                () = shutdown.cancelled() => break,
                () = tokio::time::sleep(wait) => {}
                () = self.wake.notified() => {
                    wait = FIRST_WAIT;
                    // Several changes in a row lead to one search.
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        }
    }

    /// One search, with `extra` networks on top. `None` when one is already running, otherwise
    /// how many new things it found.
    pub async fn search(&self, known: &[Known], extra: &[Ipv4Net]) -> Option<usize> {
        if self.scanning.swap(true, Ordering::AcqRel) {
            return None;
        }
        self.done.store(0, Ordering::Relaxed);
        self.total.store(0, Ordering::Relaxed);
        self.registry
            .bus()
            .publish(HomemanagerEvent::DiscoveryChanged);
        let new = self.search_now(known, extra).await;
        *self.last_scan.write().await = Some(Utc::now());
        self.scanning.store(false, Ordering::Release);
        self.changed().await;
        Some(new)
    }

    async fn search_now(&self, known: &[Known], extra: &[Ipv4Net]) -> usize {
        let started = Utc::now();
        let fence = self.fence().await;
        let mut seeds = self.surroundings.seeds();
        let mut single: Vec<IpAddr> = Vec::new();
        if self.cfg.automatic {
            for k in known {
                for ip in resolve(&k.host).await {
                    if fence.allows(ip) {
                        single.push(ip);
                        seeds.push(Seed {
                            ip,
                            reason: Reason::new(Why::Connected, k.name.clone()),
                        });
                    }
                }
            }
            seeds.extend(self.browsers.read().await.iter().map(|ip| Seed {
                ip: *ip,
                reason: Reason::new(Why::Browser, ""),
            }));
            single.extend(ssdp().await.into_iter().filter(|ip| fence.allows(*ip)));
        }
        let settings = self.settings().await;
        let read = |list: &[String], why: Why| -> Vec<(Ipv4Net, Why)> {
            list.iter()
                .filter_map(|n| match parse_network(n) {
                    Ok(net) => Some((net, why)),
                    Err(err) => {
                        warn!(network = %n, error = %err, "discovery network skipped");
                        None
                    }
                })
                .collect()
        };
        let mut named = read(&self.cfg.networks, Why::Configured);
        named.extend(read(&settings.networks, Why::Added));
        named.extend(extra.iter().map(|n| (*n, Why::Added)));
        let chosen = networks::choose(&named, &seeds, self.cfg.automatic, &fence, |ip| {
            let allowed = fence.allows(ip.into());
            async move { allowed && networks::router_answers(ip).await }
        })
        .await;

        let mut hosts: Vec<String> = self.cfg.hosts.clone();
        if self.cfg.automatic {
            hosts.extend(NAMES.iter().map(ToString::to_string));
            hosts.push("127.0.0.1".to_string());
        }
        let mut names = Vec::new();
        for h in hosts {
            // Asking a name that does not exist costs one lookup, not seven connections.
            if resolve(&h)
                .await
                .iter()
                .any(|ip| (is_home_address(*ip) || ip.is_loopback()) && !fence.excludes(*ip))
            {
                names.push(h);
            }
        }
        for c in &chosen {
            // Only a network a person wrote down may be one of the containers.
            let by_person = named.iter().any(|(net, _)| *net == c.network);
            names.extend(
                c.network
                    .hosts()
                    .map(IpAddr::V4)
                    .filter(|ip| {
                        if by_person {
                            !fence.excludes(*ip)
                        } else {
                            fence.allows(*ip)
                        }
                    })
                    .map(|ip| ip.to_string()),
            );
        }
        names.extend(single.iter().map(ToString::to_string));
        let mut seen = std::collections::HashSet::new();
        names.retain(|n| seen.insert(n.clone()));

        let new = self.ask_all(names, &fence).await;
        self.forget(started).await;
        self.remember(chosen).await;
        new
    }

    async fn ask_all(&self, hosts: Vec<String>, fence: &Fence) -> usize {
        self.total.store(hosts.len(), Ordering::Relaxed);
        let pacer = Pacer::per_second(PACE);
        let pacer = &pacer;
        let mut answers = stream::iter(hosts)
            .map(|h| async move { probes::host(&h, pacer).await })
            .buffer_unordered(AT_ONCE);
        let mut new = 0;
        while let Some(hits) = answers.next().await {
            self.done.fetch_add(1, Ordering::Relaxed);
            for mut hit in hits {
                if hit.kind == Kind::Zigbee2mqtt && hit.bridge.is_empty() {
                    find_broker(&mut hit, fence).await;
                }
                if self.add(hit).await {
                    new += 1;
                    self.registry
                        .bus()
                        .publish(HomemanagerEvent::DiscoveryChanged);
                }
            }
        }
        new
    }

    /// What did not answer three times in a row is no longer there.
    async fn forget(&self, started: DateTime<Utc>) {
        self.found.write().await.retain(|_, f| {
            if f.announced || f.seen_at >= started {
                return true;
            }
            f.missed += 1;
            f.missed < GONE_AFTER
        });
    }

    async fn remember(&self, chosen: Vec<Chosen>) {
        let found = self.found.read().await;
        let list = chosen
            .into_iter()
            .map(|c| Searched {
                found: found
                    .values()
                    .filter(|f| {
                        f.host
                            .parse::<std::net::Ipv4Addr>()
                            .is_ok_and(|ip| c.network.contains(&ip))
                    })
                    .count(),
                network: c.network,
                reasons: c.reasons,
            })
            .collect();
        drop(found);
        *self.searched.write().await = list;
    }
}

async fn resolve(host: &str) -> Vec<IpAddr> {
    if let Ok(ip) = host.parse() {
        return vec![ip];
    }
    match timeout(Duration::from_secs(2), tokio::net::lookup_host((host, 0))).await {
        Ok(Ok(list)) => list.map(|a| a.ip()).collect(),
        _ => Vec::new(),
    }
}

/// Finds the broker behind a `Zigbee2MQTT` web interface: as it names it, or next to it.
async fn find_broker(f: &mut Found, fence: &Fence) {
    let via = f.via.clone().unwrap_or_default();
    let secure = via.starts_with("mqtts://");
    let rest = via.split_once("://").map_or("", |(_, r)| r);
    let rest = rest.trim_end_matches('/');
    let (name, port) = match rest.rsplit_once(':') {
        Some((n, p)) => (n, p.parse().unwrap_or(1883)),
        None => (rest, 1883),
    };
    let beside = f.host.clone();
    let on_itself = |ip: IpAddr| ip.is_loopback();
    let mut candidates: Vec<(String, u16)> = Vec::new();
    if !secure && !name.is_empty() {
        for ip in resolve(name).await {
            if on_itself(ip) {
                candidates.push((beside.clone(), port));
            } else if fence.allows(ip) {
                candidates.push((ip.to_string(), port));
            }
        }
    }
    if !secure {
        candidates.push((beside, port));
    }
    for (host, port) in candidates {
        if let Some(needs) = probes::broker(&host, port).await {
            f.bridge = Kind::Zigbee2mqtt.bridge().to_string();
            f.host = host;
            f.port = port;
            f.needs = needs;
            return;
        }
    }
    f.hint = if secure {
        "Its MQTT broker only takes encrypted connections, which Homemanager does not support yet."
    } else {
        "Its MQTT broker does not answer. Open the port of the broker, usually 1883, for this server."
    }
    .to_string();
}

/// Asks devices that speak SSDP to answer; returns who did. Stays in the own network segment.
async fn ssdp() -> Vec<IpAddr> {
    let Ok(sock) = tokio::net::UdpSocket::bind("0.0.0.0:0").await else {
        return Vec::new();
    };
    let ask = b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\n\
                MX: 2\r\nST: ssdp:all\r\n\r\n";
    if sock.send_to(ask, "239.255.255.250:1900").await.is_err() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut buf = [0u8; 1024];
    let _ = timeout(Duration::from_secs(3), async {
        while out.len() < 128 {
            if let Ok((_, from)) = sock.recv_from(&mut buf).await
                && !out.contains(&from.ip())
            {
                out.push(from.ip());
            }
        }
    })
    .await;
    out
}

fn from_announcement(kind: Kind, info: &mdns_sd::ResolvedService) -> Option<Found> {
    let instance = mdns_sd::instance_name_unescaped(info.get_fullname());
    let prop = |k: &str| info.get_property_val_str(k).filter(|v| !v.is_empty());
    let home = |ip: &IpAddr| is_home_address(*ip);
    let v4 = info.get_addresses_v4().into_iter().map(IpAddr::V4);
    let addr = v4.filter(home).min().or_else(|| {
        info.get_addresses()
            .iter()
            .map(mdns_sd::ScopedIp::to_ip_addr)
            .filter(home)
            .min()
    });
    let mut f = Found::new(kind, "", info.get_port());
    f.announced = true;
    if kind == Kind::MatterDevice {
        // The host is only a random id, the code comes from the device.
        f.host = clean(&instance);
        f.needs = Needs::Code;
        if let Some(name) = prop("DN") {
            f.name = clean(name);
        }
        return Some(f);
    }
    f.host = addr?.to_string();
    let named = match kind {
        Kind::Esphome => {
            f.key = Some(instance.clone());
            if let Some(board) = prop("board") {
                f.detail = format!("Board with ESPHome, {}", clean(board));
            }
            if prop("api_encryption").is_some() {
                f.needs = Needs::Key;
            }
            Some(prop("friendly_name").map_or_else(|| readable(&instance), clean))
        }
        // A broker says nothing about logins; the search asks it.
        Kind::MqttBroker => {
            f.needs = Needs::Login;
            None
        }
        Kind::Cast => {
            if let Some(model) = prop("md") {
                f.detail = clean(model);
            }
            prop("fn").map(clean)
        }
        Kind::Printer => prop("ty").map(clean),
        Kind::Shelly | Kind::Wled | Kind::Hue | Kind::Homekit => Some(clean(&instance)),
        Kind::Nut | Kind::ZwaveJs | Kind::HomeAssistant => None,
        _ => Some(readable(&instance)),
    };
    if let Some(name) = named.filter(|n| !n.is_empty()) {
        f.name = name;
    }
    Some(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use homemanager_core::bus::EventBus;
    use homemanager_core::home::HomeBundle;
    use homemanager_db::memory::MemoryStore;

    /// Only looks at the loopback range it is given; nothing leaves the machine.
    fn discovery(networks: &[&str], store: &Arc<MemoryStore>) -> Discovery {
        let registry = StateRegistry::new(
            EventBus::new(64),
            HomeBundle {
                areas: Vec::new(),
                automations: Vec::new(),
                scenes: Vec::new(),
            },
        );
        let cfg = DiscoveryConfig {
            automatic: false,
            networks: networks.iter().map(ToString::to_string).collect(),
            ..DiscoveryConfig::default()
        };
        Discovery::new(cfg, registry, Arc::clone(store) as Arc<dyn StateStore>)
    }

    fn found(kind: Kind, host: &str) -> Found {
        Found::new(kind, host, 1883)
    }

    #[tokio::test]
    async fn results_and_ignored_ones_survive_a_restart() {
        let store = Arc::new(MemoryStore::new());
        let d = discovery(&[], &store);
        assert!(d.add(found(Kind::MqttBroker, "192.168.1.4")).await);
        assert!(!d.add(found(Kind::MqttBroker, "192.168.1.4")).await);
        let id = d.list().await[0].id.clone();
        d.ignore(&id, true).await;
        let again = discovery(&[], &store);
        let records = store.list_bridge_configs().await.unwrap();
        again
            .load(records.iter().find(|r| r.id == RECORD).unwrap())
            .await;
        assert_eq!(again.list().await.len(), 1);
        assert!(again.settings().await.ignored.contains_key(&id));
        again.ignore(&id, false).await;
        assert!(again.settings().await.ignored.is_empty());
    }

    #[tokio::test]
    async fn one_service_is_listed_once() {
        let store = Arc::new(MemoryStore::new());
        let d = discovery(&[], &store);
        // Zigbee2MQTT told us its broker; the broker itself only asks for a login.
        let mut z = found(Kind::Zigbee2mqtt, "192.168.1.4");
        z.topic = Some("upstairs".into());
        d.add(z).await;
        d.add(found(Kind::MqttBroker, "192.168.1.4")).await;
        let list = d.list().await;
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].kind, Kind::Zigbee2mqtt);
        assert_eq!(list[0].topic.as_deref(), Some("upstairs"));
        // A Shelly also announces itself for HomeKit.
        d.add(Found::new(Kind::Shelly, "192.168.1.9", 80)).await;
        d.add(Found::new(Kind::Homekit, "192.168.1.9", 4000)).await;
        assert_eq!(d.list().await.len(), 2);
    }

    #[tokio::test]
    async fn what_is_gone_leaves_after_three_searches() {
        let store = Arc::new(MemoryStore::new());
        let d = discovery(&[], &store);
        d.add(found(Kind::Nut, "192.168.1.4")).await;
        for left in [1, 1, 0] {
            d.forget(Utc::now() + chrono::Duration::seconds(1)).await;
            assert_eq!(d.list().await.len(), left);
        }
    }

    #[tokio::test]
    async fn a_search_of_an_empty_range_ends_and_says_where_it_looked() {
        let store = Arc::new(MemoryStore::new());
        let d = discovery(&["127.77.0.0/30"], &store);
        assert_eq!(d.search(&[], &[]).await, Some(0));
        let searched = d.searched().await;
        assert_eq!(searched.len(), 1);
        assert_eq!(searched[0].reasons[0].why, Why::Configured);
        assert_eq!(d.progress(), (2, 2));
        assert!(!d.scanning() && d.last_scan().await.is_some());
    }

    #[tokio::test]
    async fn settings_are_checked_and_an_excluded_find_goes_away() {
        let store = Arc::new(MemoryStore::new());
        let d = discovery(&[], &store);
        d.add(found(Kind::Nut, "192.168.1.4")).await;
        assert!(
            d.configure(false, vec!["8.8.8.0/24".into()], vec![])
                .await
                .is_err()
        );
        d.configure(
            false,
            vec!["192.168.7.0/24".into()],
            vec!["192.168.1.0/24".into()],
        )
        .await
        .unwrap();
        assert_eq!(d.list().await.len(), 0);
        d.configure(true, vec![], vec![]).await.unwrap();
        assert!(!d.enabled().await);
    }

    #[tokio::test]
    async fn a_public_browser_is_not_remembered() {
        let store = Arc::new(MemoryStore::new());
        let mut d = discovery(&[], &store);
        d.cfg.automatic = true;
        d.saw_browser("2001:db8::7".parse().unwrap()).await;
        d.saw_browser("203.0.113.7".parse().unwrap()).await;
        assert!(d.browsers.read().await.is_empty());
        d.saw_browser("10.10.11.30".parse().unwrap()).await;
        assert_eq!(d.browsers.read().await.len(), 1);
    }
}
