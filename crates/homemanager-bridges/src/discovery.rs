//! Finds what could be connected: boards and services that announce themselves over mDNS, well
//! known names, and a scan of the home network when somebody asks for it. Every hit has answered
//! in its own protocol; an open port alone is not listed.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Result, bail};
use chrono::{DateTime, Utc};
use futures_util::{StreamExt, stream};
use serde::Serialize;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::RwLock;
use tokio::time::timeout;
use tracing::{debug, warn};

use homemanager_core::CancellationToken;
use homemanager_core::config::DiscoveryConfig;

/// Port and the bridge that would use what listens there.
const PORTS: [(u16, &str); 5] = [
    (1883, "zigbee_mqtt"),
    (3493, "nut"),
    (5580, "matter"),
    (3000, "zwave"),
    (6053, "esphome"),
];

const SERVICES: [(&str, &str); 4] = [
    ("_esphomelib._tcp.local.", "esphome"),
    ("_matterc._udp.local.", "matter"),
    ("_mqtt._tcp.local.", "zigbee_mqtt"),
    ("_nut._tcp.local.", "nut"),
];

/// Names such services usually have in a container network.
const NAMES: [&str; 8] = [
    "mosquitto",
    "mosquitto.zigbee.svc",
    "mqtt",
    "nut",
    "matter-server",
    "matter-server.matter.svc",
    "zwave-js-ui",
    "zwave-js-ui.zwave.svc",
];

/// Largest range one search goes through (a /22).
const MAX_HOSTS: u32 = 1024;

/// What has to be typed in before it can be added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub id: String,
    /// The bridge that takes it.
    pub bridge: String,
    pub name: String,
    pub detail: String,
    pub host: String,
    pub port: u16,
    pub needs: Needs,
    pub seen_at: DateTime<Utc>,
}

impl Found {
    fn new(
        bridge: &str,
        host: &str,
        port: u16,
        name: String,
        detail: String,
        needs: Needs,
    ) -> Self {
        Self {
            id: format!("{bridge}-{host}-{port}"),
            bridge: bridge.to_string(),
            name,
            detail,
            host: host.to_string(),
            port,
            needs,
            seen_at: Utc::now(),
        }
    }
}

pub struct Discovery {
    cfg: DiscoveryConfig,
    found: RwLock<BTreeMap<String, Found>>,
    scanning: AtomicBool,
    last_scan: RwLock<Option<DateTime<Utc>>>,
}

impl Discovery {
    pub fn new(cfg: DiscoveryConfig) -> Self {
        Self {
            cfg,
            found: RwLock::new(BTreeMap::new()),
            scanning: AtomicBool::new(false),
            last_scan: RwLock::new(None),
        }
    }

    pub fn enabled(&self) -> bool {
        self.cfg.enabled
    }

    pub fn scanning(&self) -> bool {
        self.scanning.load(Ordering::Relaxed)
    }

    pub async fn last_scan(&self) -> Option<DateTime<Utc>> {
        *self.last_scan.read().await
    }

    pub async fn list(&self) -> Vec<Found> {
        self.found.read().await.values().cloned().collect()
    }

    pub async fn get(&self, id: &str) -> Option<Found> {
        self.found.read().await.get(id).cloned()
    }

    async fn add(&self, found: Found) {
        self.found.write().await.insert(found.id.clone(), found);
    }

    /// Listens for announcements until `shutdown`.
    pub async fn listen(&self, shutdown: CancellationToken) {
        let daemon = match mdns_sd::ServiceDaemon::new() {
            Ok(d) => d,
            Err(err) => {
                warn!(error = %err, "no mDNS here; only the network search finds devices");
                return;
            }
        };
        let mut streams = stream::SelectAll::new();
        for (service, bridge) in SERVICES {
            match daemon.browse(service) {
                Ok(rx) => streams.push(rx.into_stream().map(move |ev| (bridge, ev))),
                Err(err) => debug!(service, error = %err, "cannot browse"),
            }
        }
        loop {
            let next = tokio::select! {
                () = shutdown.cancelled() => break,
                ev = streams.next() => ev,
            };
            match next {
                Some((bridge, mdns_sd::ServiceEvent::ServiceResolved(info))) => {
                    if let Some(found) = from_announcement(bridge, &info) {
                        self.add(found).await;
                    }
                }
                Some((_, mdns_sd::ServiceEvent::ServiceRemoved(_, fullname))) => {
                    let name = mdns_sd::instance_name_unescaped(&fullname);
                    self.found
                        .write()
                        .await
                        .retain(|_, f| f.bridge != "matter" || f.host != name);
                }
                Some(_) => {}
                None => break,
            }
        }
        let _ = daemon.shutdown();
    }

    /// Asks the usual names and the configured hosts and networks.
    pub async fn look_around(&self) {
        let hosts: Vec<String> = NAMES
            .iter()
            .map(ToString::to_string)
            .chain(self.cfg.hosts.iter().cloned())
            .collect();
        self.probe_all(hosts).await;
        for net in &self.cfg.networks {
            match parse_network(net) {
                Ok(range) => self.probe_all(addresses(range)).await,
                Err(err) => warn!(network = %net, error = %err, "discovery network skipped"),
            }
        }
    }

    /// Networks worth searching: configured, of this machine, and around `known` hosts.
    pub async fn networks(&self, known: &[String]) -> Vec<String> {
        let mut nets: BTreeSet<String> = self.cfg.networks.iter().cloned().collect();
        let mut near = |ip: IpAddr| {
            if let IpAddr::V4(v4) = ip
                && v4.is_private()
            {
                let [a, b, c, _] = v4.octets();
                nets.insert(format!("{a}.{b}.{c}.0/24"));
            }
        };
        // Connecting a datagram socket sends nothing; it only picks the outgoing address.
        if let Ok(sock) = tokio::net::UdpSocket::bind("0.0.0.0:0").await
            && sock.connect("192.0.2.1:9").await.is_ok()
            && let Ok(addr) = sock.local_addr()
        {
            near(addr.ip());
        }
        for host in known {
            if let Ok(Ok(addrs)) = timeout(
                Duration::from_secs(2),
                tokio::net::lookup_host((host.as_str(), 0)),
            )
            .await
            {
                addrs.for_each(|a| near(a.ip()));
            }
        }
        nets.into_iter().collect()
    }

    /// Goes through `networks`. False when a search is already running.
    pub async fn scan(&self, networks: &[String]) -> Result<bool> {
        check_networks(networks)?;
        let mut hosts = Vec::new();
        for net in networks {
            hosts.extend(addresses(parse_network(net)?));
        }
        if self.scanning.swap(true, Ordering::AcqRel) {
            return Ok(false);
        }
        self.probe_all(hosts).await;
        *self.last_scan.write().await = Some(Utc::now());
        self.scanning.store(false, Ordering::Release);
        Ok(true)
    }

    async fn probe_all(&self, hosts: Vec<String>) {
        let mut probes = Vec::with_capacity(hosts.len() * PORTS.len());
        for host in hosts {
            for (port, bridge) in PORTS {
                probes.push(probe(bridge, host.clone(), port));
            }
        }
        let mut hits = stream::iter(probes).buffer_unordered(200);
        while let Some(hit) = hits.next().await {
            if let Some(found) = hit {
                self.add(found).await;
            }
        }
    }
}

fn from_announcement(bridge: &str, info: &mdns_sd::ResolvedService) -> Option<Found> {
    let instance = mdns_sd::instance_name_unescaped(info.get_fullname());
    let prop = |k: &str| info.get_property_val_str(k).filter(|v| !v.is_empty());
    let addr = info.get_addresses_v4().into_iter().min();
    if bridge == "matter" {
        // Ready to pair. The host is only a random id, the code comes from the device.
        return Some(Found::new(
            bridge,
            &instance,
            info.get_port(),
            prop("DN").unwrap_or("Matter device").to_string(),
            "Ready to pair".to_string(),
            Needs::Code,
        ));
    }
    let host = addr?.to_string();
    let (name, detail, needs) = match bridge {
        "esphome" => (
            prop("friendly_name").unwrap_or(&instance).to_string(),
            prop("board").map_or_else(
                || "ESPHome board".to_string(),
                |b| format!("ESPHome board, {b}"),
            ),
            if prop("api_encryption").is_some() {
                Needs::Key
            } else {
                Needs::Nothing
            },
        ),
        "nut" => (
            "UPS".to_string(),
            "Shares its state over NUT".to_string(),
            Needs::Nothing,
        ),
        _ => ("MQTT broker".to_string(), instance, Needs::Login),
    };
    Some(Found::new(
        bridge,
        &host,
        info.get_port(),
        name,
        detail,
        needs,
    ))
}

fn parse_network(raw: &str) -> Result<(Ipv4Addr, u32)> {
    let (ip, bits) = raw.trim().split_once('/').unwrap_or((raw.trim(), "32"));
    let (Ok(ip), Ok(bits)) = (ip.parse::<Ipv4Addr>(), bits.parse::<u32>()) else {
        bail!("'{raw}' is not a network such as 192.168.1.0/24");
    };
    if !ip.is_private() {
        bail!("only private networks can be searched");
    }
    if !(22..=32).contains(&bits) {
        bail!("a network can have at most {MAX_HOSTS} addresses (/22)");
    }
    let size = 1u32 << (32 - bits);
    Ok((Ipv4Addr::from_bits(ip.to_bits() & !(size - 1)), size))
}

/// Says what is wrong with a wish to search `networks`, before the search starts.
pub fn check_networks(networks: &[String]) -> Result<()> {
    if networks.is_empty() {
        bail!("say which network to search, e.g. 192.168.1.0/24");
    }
    let mut total = 0;
    for net in networks {
        total += parse_network(net)?.1;
    }
    if total > MAX_HOSTS * 2 {
        bail!("that is too much for one search; pick a smaller network");
    }
    Ok(())
}

fn addresses((start, size): (Ipv4Addr, u32)) -> Vec<String> {
    let range = if size > 2 { 1..size - 1 } else { 0..size };
    range
        .map(|i| Ipv4Addr::from_bits(start.to_bits() + i).to_string())
        .collect()
}

/// Connects and says hello in the protocol of the port.
async fn probe(bridge: &'static str, host: String, port: u16) -> Option<Found> {
    let tcp = timeout(
        Duration::from_millis(900),
        TcpStream::connect((host.as_str(), port)),
    )
    .await
    .ok()?
    .ok()?;
    let talk = async {
        match bridge {
            "zigbee_mqtt" => probe_mqtt(tcp).await.map(|needs| {
                let detail = if needs == Needs::Login {
                    "Broker for Zigbee and other devices, asks for a login"
                } else {
                    "Broker for Zigbee and other devices"
                };
                ("MQTT broker".to_string(), detail.to_string(), needs)
            }),
            "nut" => probe_nut(tcp).await.map(|name| {
                (
                    name,
                    "Shares its state over NUT".to_string(),
                    Needs::Nothing,
                )
            }),
            "esphome" => probe_esphome(tcp).await,
            _ => {
                let path = if bridge == "matter" { "/ws" } else { "" };
                drop(tcp);
                probe_ws(bridge, &format!("ws://{host}:{port}{path}")).await
            }
        }
    };
    let (name, detail, needs) = timeout(Duration::from_secs(3), talk).await.ok()??;
    Some(Found::new(bridge, &host, port, name, detail, needs))
}

async fn probe_mqtt(mut tcp: TcpStream) -> Option<Needs> {
    // CONNECT, MQTT 3.1.1, clean session, empty client id.
    tcp.write_all(&[0x10, 12, 0, 4, b'M', b'Q', b'T', b'T', 4, 2, 0, 10, 0, 0])
        .await
        .ok()?;
    let mut ack = [0u8; 4];
    tcp.read_exact(&mut ack).await.ok()?;
    let _ = tcp.write_all(&[0xE0, 0]).await;
    match ack {
        [0x20, 2, _, 0] => Some(Needs::Nothing),
        [0x20, 2, _, _] => Some(Needs::Login),
        _ => None,
    }
}

async fn probe_nut(mut tcp: TcpStream) -> Option<String> {
    tcp.write_all(b"LIST UPS\n").await.ok()?;
    let mut buf = vec![0u8; 1024];
    let mut len = 0;
    while len < buf.len() {
        let n = tcp.read(&mut buf[len..]).await.ok()?;
        len += n;
        let text = String::from_utf8_lossy(&buf[..len]);
        if n == 0 || text.contains("END LIST") || text.starts_with("ERR") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&buf[..len]).into_owned();
    if !text.starts_with("BEGIN LIST UPS") && !text.starts_with("ERR") {
        return None;
    }
    // UPS <name> "<description>"
    let described = text
        .lines()
        .find(|l| l.starts_with("UPS "))
        .and_then(|l| l.split('"').nth(1))
        .filter(|d| !d.is_empty() && !d.to_ascii_lowercase().contains("unavailable"));
    Some(described.unwrap_or("UPS").to_string())
}

async fn probe_esphome(mut tcp: TcpStream) -> Option<(String, String, Needs)> {
    let board = "ESPHome board".to_string();
    tcp.write_all(&crate::esphome::build_hello_request("homemanager"))
        .await
        .ok()?;
    let mut buf = vec![0u8; 1024];
    let n = tcp.read(&mut buf).await.ok()?;
    match buf[..n].first()? {
        // Answers in the encrypted dialect: it wants its key.
        1 => Some((board.clone(), board, Needs::Key)),
        0 => {
            let name = crate::esphome::name_from_hello(&buf[..n]);
            Some((name.unwrap_or_else(|| board.clone()), board, Needs::Nothing))
        }
        _ => None,
    }
}

async fn probe_ws(bridge: &str, url: &str) -> Option<(String, String, Needs)> {
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.ok()?;
    let msg = ws.next().await?.ok()?;
    let hello: Value = serde_json::from_str(msg.to_text().ok()?).ok()?;
    let _ = ws.close(None).await;
    match bridge {
        "matter" if hello.get("sdk_version").is_some() => Some((
            "Matter server".to_string(),
            "Connects Matter and Thread devices".to_string(),
            Needs::Nothing,
        )),
        "zwave" if hello.get("driverVersion").is_some() => Some((
            "Z-Wave JS".to_string(),
            "Connects Z-Wave devices".to_string(),
            Needs::Nothing,
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn only_small_private_networks() {
        let (start, size) = parse_network("192.168.1.77/24").unwrap();
        assert_eq!((start.to_string().as_str(), size), ("192.168.1.0", 256));
        assert_eq!(addresses((start, size)).len(), 254);
        assert!(parse_network("8.8.8.0/24").is_err());
        assert!(parse_network("10.0.0.0/8").is_err());
        assert!(parse_network("nonsense").is_err());
    }

    #[tokio::test]
    async fn a_broker_that_wants_a_login_is_found() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 14];
            s.read_exact(&mut buf).await.unwrap();
            s.write_all(&[0x20, 2, 0, 5]).await.unwrap();
        });
        let found = probe("zigbee_mqtt", "127.0.0.1".to_string(), port)
            .await
            .unwrap();
        assert_eq!(found.needs, Needs::Login);
    }

    #[tokio::test]
    async fn an_open_port_alone_is_not_a_find() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let _ = s.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
        });
        assert!(probe("nut", "127.0.0.1".to_string(), port).await.is_none());
    }
}
