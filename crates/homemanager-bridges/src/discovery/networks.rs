//! Which networks to look through. Nobody has to type them in: they follow from where this server
//! runs, from the devices it already talks to and from the browsers of signed-in people. Only
//! private addresses count, never the networks of the cluster or of containers.

use std::collections::BTreeSet;
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use anyhow::{Result, bail};
use futures_util::{StreamExt, stream};
use ipnet::{IpNet, Ipv4Net, Ipv6Net};
use serde::{Deserialize, Serialize};
use tokio::net::TcpStream;
use tokio::time::timeout;

/// Largest network one entry may name (a /22).
const MAX_BITS: u8 = 22;
/// All networks of one search together: sixteen times a /24.
pub const MAX_HOSTS: usize = 16 * 256;
/// How far a neighbour may be away: from 10.0.10.0/24 that is 10.0.2.0/24 to 10.0.18.0/24.
const NEAR: u8 = 8;
/// Interfaces that lead into containers, virtual machines or a VPN.
const VIRTUAL: [&str; 17] = [
    "lo",
    "cilium",
    "lxc",
    "cni",
    "flannel",
    "cali",
    "kube",
    "docker",
    "br-",
    "veth",
    "virbr",
    "podman",
    "vnet",
    "tun",
    "tap",
    "wg",
    "tailscale",
];
/// What home routers hand out. Only tried when nothing else is known.
const USUAL: [&str; 7] = [
    "192.168.1.0/24",
    "192.168.0.0/24",
    "192.168.178.0/24",
    "192.168.2.0/24",
    "192.168.50.0/24",
    "10.0.0.0/24",
    "10.0.1.0/24",
];

/// Why a network is searched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Why {
    /// Listed in the configuration file.
    Configured,
    /// Added in the web interface.
    Added,
    /// This server has an address in it.
    Own,
    /// The machine (Kubernetes node) this server runs on.
    Node,
    Router,
    /// A signed-in person used the web interface from there.
    Browser,
    /// Something that is already connected; `of` names it.
    Connected,
    /// Next to a known network, and its router answered.
    Neighbour,
    /// A usual home network whose router answered.
    Usual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reason {
    pub why: Why,
    /// The device or network behind it, if there is one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub of: String,
}

impl Reason {
    pub fn new(why: Why, of: impl Into<String>) -> Self {
        Self { why, of: of.into() }
    }
}

/// An address that is known to belong to the home.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seed {
    pub ip: IpAddr,
    pub reason: Reason,
}

/// A network that will be searched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chosen {
    pub network: Ipv4Net,
    pub reasons: Vec<Reason>,
}

/// Private IPv4 or a unique local IPv6 address. Link-local ones only mean something together with
/// an interface and public ones are none of our business.
pub fn is_home_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private(),
        IpAddr::V6(v6) => v6.is_unique_local(),
    }
}

fn around(ip: Ipv4Addr, bits: u8) -> Ipv4Net {
    Ipv4Net::new(ip, bits).map_or_else(|_| Ipv4Net::from(ip), |n| n.trunc())
}

/// A network typed in by a person: private (or this machine), at most a /22.
pub fn parse_network(raw: &str) -> Result<Ipv4Net> {
    let raw = raw.trim();
    let net = if raw.contains('/') {
        raw.parse::<Ipv4Net>().ok()
    } else {
        raw.parse::<Ipv4Addr>().ok().map(Ipv4Net::from)
    };
    let Some(net) = net else {
        bail!("'{raw}' is not a network such as 192.168.1.0/24");
    };
    let net = net.trunc();
    if !net.network().is_private() && !net.network().is_loopback() {
        bail!("{net} is not a private network");
    }
    if net.prefix_len() < MAX_BITS {
        bail!("{net} is too large; the limit is /{MAX_BITS}, 1024 addresses");
    }
    Ok(net)
}

/// A network or single address to stay away from. Any size.
pub fn parse_exclude(raw: &str) -> Result<IpNet> {
    let raw = raw.trim();
    raw.parse::<IpNet>()
        .or_else(|_| raw.parse::<IpAddr>().map(IpNet::from))
        .map_err(|_| anyhow::anyhow!("'{raw}' is not an address or a network"))
}

/// What this process can see of its surroundings without sending anything.
#[derive(Debug, Clone, Default)]
pub struct Surroundings {
    /// Name, address and prefix length.
    pub interfaces: Vec<(String, IpAddr, u8)>,
    pub gateways: Vec<Ipv4Addr>,
    /// `NODE_IP`, set by the Helm chart.
    pub node: Option<IpAddr>,
    /// `KUBERNETES_SERVICE_HOST`: an address in the service range.
    pub service: Option<IpAddr>,
    /// Name servers, when they are the ones of a cluster.
    pub cluster_dns: Vec<IpAddr>,
    pub container: bool,
}

impl Surroundings {
    pub fn read() -> Self {
        let env = |k: &str| std::env::var(k).ok().and_then(|v| v.trim().parse().ok());
        let resolv = std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
        Self {
            interfaces: if_addrs::get_if_addrs()
                .unwrap_or_default()
                .into_iter()
                .map(|i| {
                    let bits = match &i.addr {
                        if_addrs::IfAddr::V4(a) => a.prefixlen,
                        if_addrs::IfAddr::V6(a) => a.prefixlen,
                    };
                    (i.name.clone(), i.ip(), bits)
                })
                .collect(),
            gateways: gateways(&std::fs::read_to_string("/proc/net/route").unwrap_or_default()),
            node: env("NODE_IP"),
            service: env("KUBERNETES_SERVICE_HOST"),
            cluster_dns: cluster_dns(&resolv),
            container: ["/.dockerenv", "/run/.containerenv"]
                .iter()
                .any(|p| std::path::Path::new(p).exists()),
        }
    }

    fn is_virtual(name: &str) -> bool {
        name == "lo" || VIRTUAL[1..].iter().any(|v| name.starts_with(v))
    }

    /// In a pod with its own network, not in the one of the machine.
    fn in_pod(&self) -> bool {
        self.service.is_some()
            && !self
                .node
                .is_some_and(|n| self.interfaces.iter().any(|(_, ip, _)| *ip == n))
    }

    /// Networks of the cluster and of containers. Only addresses are known, not the ranges, so
    /// this takes the usual size around each.
    pub fn internal(&self) -> Vec<IpNet> {
        let wide = |ip: IpAddr| -> IpNet {
            match ip {
                IpAddr::V4(v4) => {
                    let net = around(v4, 16);
                    // Machine and pods in the same /16: stay as close to the pod as possible.
                    let shared =
                        matches!(self.node, Some(IpAddr::V4(n)) if n != v4 && net.contains(&n));
                    if shared { around(v4, 24) } else { net }.into()
                }
                IpAddr::V6(v6) => {
                    Ipv6Net::new(v6, 56).map_or_else(|_| IpNet::from(ip), |net| net.trunc().into())
                }
            }
        };
        let mut out: Vec<IpNet> = self
            .service
            .iter()
            .chain(&self.cluster_dns)
            .map(|ip| wide(*ip))
            .collect();
        let pod = self.in_pod();
        for (name, ip, bits) in &self.interfaces {
            if !is_home_address(*ip) {
                continue;
            }
            if name != "lo" && (pod || (self.service.is_some() && Self::is_virtual(name))) {
                out.push(wide(*ip));
            } else if Self::is_virtual(name) || (self.container && looks_like_docker(*ip, *bits)) {
                match IpNet::new(*ip, *bits) {
                    Ok(net) if *bits > 8 => out.push(net.trunc()),
                    _ => {}
                }
            }
        }
        out
    }

    /// Addresses that lie in the home network because this machine is in it.
    pub fn seeds(&self) -> Vec<Seed> {
        let mut out = Vec::new();
        if let Some(ip) = self.node {
            out.push(Seed {
                ip,
                reason: Reason::new(Why::Node, ip.to_string()),
            });
        }
        if self.in_pod() {
            return out;
        }
        for (name, ip, bits) in &self.interfaces {
            let docker = self.container && looks_like_docker(*ip, *bits);
            if !Self::is_virtual(name) && !docker {
                out.push(Seed {
                    ip: *ip,
                    reason: Reason::new(Why::Own, name.clone()),
                });
            }
        }
        if !self.container {
            out.extend(self.gateways.iter().map(|g| Seed {
                ip: IpAddr::V4(*g),
                reason: Reason::new(Why::Router, g.to_string()),
            }));
        }
        out
    }
}

/// Docker and Podman give their networks 172.16.0.0/12 or slices of /16 to /20.
fn looks_like_docker(ip: IpAddr, bits: u8) -> bool {
    matches!(ip, IpAddr::V4(v4) if (v4.octets()[0] == 172 && v4.is_private()) || bits <= 20)
}

/// Default gateways from `/proc/net/route`.
fn gateways(table: &str) -> Vec<Ipv4Addr> {
    let mut out: Vec<Ipv4Addr> = table
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let hex = |i: usize| f.get(i).and_then(|v| u32::from_str_radix(v, 16).ok());
            let virtual_if = f.first().is_some_and(|n| Surroundings::is_virtual(n));
            (hex(1)? == 0 && hex(7)? == 0 && !virtual_if)
                .then(|| hex(2).map(|g| Ipv4Addr::from(g.to_le_bytes())))?
        })
        .filter(Ipv4Addr::is_private)
        .collect();
    out.dedup();
    out
}

/// The name servers of a cluster; any other name server is an ordinary part of the home.
fn cluster_dns(resolv: &str) -> Vec<IpAddr> {
    let in_cluster = resolv.lines().any(|l| {
        l.starts_with("search")
            && l.split_whitespace()
                .any(|d| d == "svc" || d.starts_with("svc."))
    });
    if !in_cluster {
        return Vec::new();
    }
    resolv
        .lines()
        .filter_map(|l| l.strip_prefix("nameserver")?.trim().parse().ok())
        .filter(|ip| is_home_address(*ip))
        .collect()
}

/// Says which addresses may be asked at all.
#[derive(Debug, Clone, Default)]
pub struct Fence {
    /// Cluster and containers. A network named by a person is searched all the same.
    pub internal: Vec<IpNet>,
    /// What a person wants left alone.
    pub excluded: Vec<IpNet>,
}

impl Fence {
    pub fn excludes(&self, ip: IpAddr) -> bool {
        self.excluded.iter().any(|n| n.contains(&ip))
    }

    /// For addresses nobody named: private, outside the cluster and not excluded.
    pub fn allows(&self, ip: IpAddr) -> bool {
        is_home_address(ip) && !self.excludes(ip) && !self.internal.iter().any(|n| n.contains(&ip))
    }

    fn allows_net(&self, net: Ipv4Net) -> bool {
        self.allows(net.network().into())
            && !self
                .internal
                .iter()
                .chain(&self.excluded)
                .any(|n| matches!(n, IpNet::V4(n) if n.contains(&net) || net == *n))
    }
}

/// Puts the list together. `named` are networks people wrote down; `reach` says whether something
/// answers at an address and is only asked about routers of networks nobody has confirmed.
pub async fn choose<F, Fut>(
    named: &[(Ipv4Net, Why)],
    seeds: &[Seed],
    automatic: bool,
    fence: &Fence,
    reach: F,
) -> Vec<Chosen>
where
    F: Fn(Ipv4Addr) -> Fut,
    Fut: Future<Output = bool>,
{
    let mut out: Vec<Chosen> = Vec::new();
    let mut add = |network: Ipv4Net, reason: Reason| {
        if let Some(c) = out.iter_mut().find(|c| c.network.contains(&network)) {
            if !c.reasons.contains(&reason) {
                c.reasons.push(reason);
            }
        } else {
            out.push(Chosen {
                network,
                reasons: vec![reason],
            });
        }
    };
    for (net, why) in named {
        if !fence.excluded.iter().any(|n| n.contains(&IpNet::V4(*net))) {
            add(*net, Reason::new(*why, ""));
        }
    }
    if !automatic {
        return limit(out);
    }
    let mut known: BTreeSet<Ipv4Net> = BTreeSet::new();
    for seed in seeds {
        if let IpAddr::V4(v4) = seed.ip
            && fence.allows(seed.ip)
        {
            let net = around(v4, 24);
            if fence.allows_net(net) {
                known.insert(net);
                add(net, seed.reason.clone());
            }
        }
    }

    let near: Vec<(Ipv4Net, Reason)> = if known.is_empty() && named.is_empty() {
        USUAL
            .iter()
            .filter_map(|n| Some((n.parse().ok()?, Reason::new(Why::Usual, ""))))
            .collect()
    } else {
        let mut near = Vec::new();
        for step in 1..=NEAR {
            for net in &known {
                let [a, b, c, _] = net.network().octets();
                for c in [c.checked_sub(step), c.checked_add(step)]
                    .into_iter()
                    .flatten()
                {
                    let next = around(Ipv4Addr::new(a, b, c, 0), 24);
                    if !near.iter().any(|(n, _)| *n == next) {
                        near.push((next, Reason::new(Why::Neighbour, net.to_string())));
                    }
                }
            }
        }
        near
    };
    let near: Vec<_> = near
        .into_iter()
        .filter(|(n, _)| {
            n.network().is_private()
                && fence.allows_net(*n)
                && !out.iter().any(|c| c.network.contains(n))
        })
        .collect();
    let reach = &reach;
    let confirmed: Vec<(Ipv4Net, Reason)> = stream::iter(near)
        .map(|(net, reason)| async move {
            let [a, b, c, _] = net.network().octets();
            let (first, last) = tokio::join!(
                reach(Ipv4Addr::new(a, b, c, 1)),
                reach(Ipv4Addr::new(a, b, c, 254))
            );
            (first || last).then_some((net, reason))
        })
        .buffered(8)
        .filter_map(std::future::ready)
        .collect()
        .await;
    out.extend(confirmed.into_iter().map(|(network, reason)| Chosen {
        network,
        reasons: vec![reason],
    }));
    limit(out)
}

/// The first networks are the ones we are sure of; what no longer fits is left out.
fn limit(list: Vec<Chosen>) -> Vec<Chosen> {
    let mut total = 0;
    list.into_iter()
        .filter(|c| {
            let size = 1usize << (32 - c.network.prefix_len());
            let fits = total + size <= MAX_HOSTS;
            if fits {
                total += size;
            }
            fits
        })
        .collect()
}

/// Whether a router lives at `ip`: one of the usual ports accepts or refuses a connection.
pub async fn router_answers(ip: Ipv4Addr) -> bool {
    let mut tries = stream::iter([80u16, 443, 53, 22])
        .map(|port| async move {
            match timeout(Duration::from_millis(700), TcpStream::connect((ip, port))).await {
                Ok(Ok(_)) => true,
                Ok(Err(e)) => e.kind() == std::io::ErrorKind::ConnectionRefused,
                Err(_) => false,
            }
        })
        .buffer_unordered(4);
    while let Some(hit) = tries.next().await {
        if hit {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed(ip: &str, why: Why) -> Seed {
        Seed {
            ip: ip.parse().unwrap(),
            reason: Reason::new(why, ""),
        }
    }

    fn nets(list: &[Chosen]) -> Vec<String> {
        list.iter().map(|c| c.network.to_string()).collect()
    }

    /// A pod as in production: Cilium, one address in the pod range, a routed home network.
    fn pod() -> Surroundings {
        Surroundings {
            interfaces: vec![
                ("lo".into(), "127.0.0.1".parse().unwrap(), 8),
                ("eth0".into(), "10.11.3.7".parse().unwrap(), 32),
                ("eth0".into(), "fd10:11::3:7".parse().unwrap(), 128),
            ],
            gateways: vec!["10.11.3.1".parse().unwrap()],
            node: Some("10.10.14.20".parse().unwrap()),
            service: Some("10.11.240.1".parse().unwrap()),
            cluster_dns: vec!["10.11.240.10".parse().unwrap()],
            container: false,
        }
    }

    #[tokio::test]
    async fn a_pod_finds_the_home_network_and_stays_out_of_the_cluster() {
        let s = pod();
        let fence = Fence {
            internal: s.internal(),
            excluded: vec!["10.10.12.0/24".parse().unwrap()],
        };
        for ip in ["10.11.3.9", "10.11.240.10", "10.11.127.1", "fd10:11::9"] {
            assert!(!fence.allows(ip.parse().unwrap()), "{ip}");
        }
        let mut seeds = s.seeds();
        assert_eq!(seeds.len(), 1, "only the node, not the pod: {seeds:?}");
        // The proxy (a pod), a public browser and a public IPv6 one do not count.
        for ip in ["10.11.0.4", "203.0.113.9", "2001:db8::1"] {
            seeds.push(seed(ip, Why::Browser));
        }
        let list = choose(&[], &seeds, true, &fence, |ip| async move {
            // 10.10.12 answers too but is excluded; nothing outside may even be asked.
            assert_eq!(ip.octets()[..2], [10, 10]);
            matches!(ip.octets()[2], 11 | 12)
        })
        .await;
        assert_eq!(nets(&list), ["10.10.14.0/24", "10.10.11.0/24"]);
        assert_eq!(list[0].reasons[0].why, Why::Node);
        assert_eq!(
            list[1].reasons,
            [Reason::new(Why::Neighbour, "10.10.14.0/24")]
        );
    }

    #[tokio::test]
    async fn a_known_device_is_enough_and_needs_no_probe() {
        let fence = Fence {
            internal: pod().internal(),
            ..Fence::default()
        };
        let seeds = [seed("10.10.11.4", Why::Connected)];
        let list = choose(&[], &seeds, true, &fence, |_| async { false }).await;
        assert_eq!(nets(&list), ["10.10.11.0/24"]);
        // The old setting keeps working and is merged with what was found by itself.
        let named = [(parse_network("10.10.11.0/24").unwrap(), Why::Configured)];
        let list = choose(&named, &seeds, true, &fence, |_| async { false }).await;
        assert_eq!(nets(&list), ["10.10.11.0/24"]);
        assert_eq!(list[0].reasons.len(), 2);
    }

    #[tokio::test]
    async fn without_automatic_only_named_networks_count() {
        let named = [(parse_network("127.0.5.0/28").unwrap(), Why::Configured)];
        let seeds = [seed("192.168.1.5", Why::Own)];
        let list = choose(&named, &seeds, false, &Fence::default(), |_| async { true }).await;
        assert_eq!(nets(&list), ["127.0.5.0/28"]);
    }

    #[tokio::test]
    async fn the_whole_search_stays_bounded_and_usual_networks_are_a_last_resort() {
        let seeds: Vec<Seed> = (0..5)
            .map(|i| seed(&format!("10.{i}.100.5"), Why::Connected))
            .collect();
        let list = choose(&[], &seeds, true, &Fence::default(), |_| async { true }).await;
        assert_eq!(list.len(), 16);
        assert!(list[..5].iter().all(|c| c.reasons[0].why == Why::Connected));
        let list = choose(&[], &[], true, &Fence::default(), |ip| async move {
            ip == Ipv4Addr::new(192, 168, 178, 1)
        })
        .await;
        assert_eq!(nets(&list), ["192.168.178.0/24"]);
    }

    #[test]
    fn docker_and_vpn_interfaces_are_not_the_home() {
        let s = Surroundings {
            interfaces: vec![
                ("enp3s0".into(), "192.168.1.20".parse().unwrap(), 24),
                ("docker0".into(), "172.17.0.1".parse().unwrap(), 16),
                ("wg0".into(), "10.8.0.2".parse().unwrap(), 24),
            ],
            gateways: vec!["192.168.1.1".parse().unwrap()],
            ..Surroundings::default()
        };
        assert!(
            s.seeds()
                .iter()
                .all(|x| x.ip.to_string().starts_with("192.168.1."))
        );
        let fence = Fence {
            internal: s.internal(),
            ..Fence::default()
        };
        assert!(!fence.allows("172.17.0.9".parse().unwrap()));
        assert!(!fence.allows("10.8.0.9".parse().unwrap()));
        assert!(fence.allows("192.168.1.9".parse().unwrap()));
        let inside = Surroundings {
            interfaces: vec![("eth0".into(), "172.18.0.3".parse().unwrap(), 16)],
            gateways: vec!["172.18.0.1".parse().unwrap()],
            container: true,
            ..Surroundings::default()
        };
        assert_eq!(inside.seeds().len(), 0);
    }

    #[test]
    fn pods_and_machine_in_one_range_do_not_hide_the_home() {
        let s = Surroundings {
            interfaces: vec![("eth0".into(), "10.0.0.7".parse().unwrap(), 32)],
            node: Some("10.0.5.2".parse().unwrap()),
            service: Some("10.96.0.1".parse().unwrap()),
            ..Surroundings::default()
        };
        let fence = Fence {
            internal: s.internal(),
            ..Fence::default()
        };
        assert!(fence.allows("10.0.5.9".parse().unwrap()));
        assert!(!fence.allows("10.0.0.9".parse().unwrap()));
        assert!(!fence.allows("10.96.7.1".parse().unwrap()));
    }

    #[test]
    fn only_small_private_networks_can_be_typed_in() {
        assert_eq!(
            parse_network("192.168.1.77/24").unwrap().to_string(),
            "192.168.1.0/24"
        );
        assert_eq!(parse_network("10.0.0.5").unwrap().prefix_len(), 32);
        for bad in ["8.8.8.0/24", "10.0.0.0/8", "nonsense", ""] {
            assert!(parse_network(bad).is_err(), "{bad}");
        }
        assert!(parse_exclude("10.0.0.0/8").is_ok());
        assert!(parse_exclude("fd00::1").is_ok());
    }

    #[test]
    fn reads_the_routing_table_and_the_name_servers() {
        let table = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT\n\
                     eth0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\n\
                     eth0\t0001A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n";
        assert_eq!(gateways(table), [Ipv4Addr::new(192, 168, 1, 1)]);
        assert_eq!(cluster_dns("search lan\nnameserver 192.168.1.1\n").len(), 0);
        assert_eq!(
            cluster_dns(
                "search home.svc.cluster.local svc.cluster.local\nnameserver 10.11.240.10\n"
            )
            .len(),
            1
        );
    }
}
