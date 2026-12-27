//! Asks one address what it is. Every question is one a client of that service would ask first;
//! nothing is changed, no password is tried and an open port alone never counts as a find.

use std::net::IpAddr;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt, stream};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::handshake::client::Response;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use super::{Found, Kind, Needs};
use crate::zigbee_mqtt::is_plain_topic;

/// What the app can connect, and the web servers most devices have.
const FIRST: [u16; 7] = [80, 1883, 3000, 3493, 5580, 6053, 8080];
/// Asked only where something answered on the first ports.
const MORE: [u16; 6] = [554, 631, 1400, 8008, 8091, 8123];

const CONNECT: Duration = Duration::from_millis(900);
const TALK: Duration = Duration::from_secs(3);
const MAX_ANSWER: usize = 32 * 1024;

/// Spreads connections over time, so that a search is never felt in the network.
pub struct Pacer {
    gap: Duration,
    next: Mutex<Instant>,
}

impl Pacer {
    pub fn per_second(n: u32) -> Self {
        Self {
            gap: Duration::from_secs(1) / n.max(1),
            next: Mutex::new(Instant::now()),
        }
    }

    async fn turn(&self) {
        let at = {
            let mut next = self.next.lock().await;
            let at = (*next).max(Instant::now());
            *next = at + self.gap;
            at
        };
        tokio::time::sleep_until(at.into()).await;
    }
}

enum Door {
    Open(TcpStream),
    /// Nothing listens there, but the machine exists.
    Closed,
    Silent,
}

async fn knock(host: &str, port: u16, pacer: &Pacer) -> Door {
    pacer.turn().await;
    match timeout(CONNECT, TcpStream::connect((host, port))).await {
        Ok(Ok(tcp)) => Door::Open(tcp),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => Door::Closed,
        _ => Door::Silent,
    }
}

/// Everything that can be recognised at `host`.
pub async fn host(host: &str, pacer: &Pacer) -> Vec<Found> {
    let mut found = Vec::new();
    if ports(host, &FIRST, pacer, &mut found).await {
        ports(host, &MORE, pacer, &mut found).await;
    }
    found
}

/// Asks `list`; true when the machine is there at all.
async fn ports(host: &str, list: &[u16], pacer: &Pacer, found: &mut Vec<Found>) -> bool {
    let mut alive = false;
    let mut doors = stream::iter(list.iter().copied())
        .map(|port| async move {
            match knock(host, port, pacer).await {
                Door::Open(tcp) => (true, identify(tcp, host, port).await),
                Door::Closed => (true, None),
                Door::Silent => (false, None),
            }
        })
        .buffer_unordered(list.len());
    while let Some((there, hit)) = doors.next().await {
        alive |= there;
        found.extend(hit);
    }
    alive
}

/// Says hello in the protocol of the port.
pub async fn identify(tcp: TcpStream, host: &str, port: u16) -> Option<Found> {
    let talk = async {
        match port {
            554 => rtsp(tcp, host, port).await,
            631 => printer(tcp, host, port).await,
            1400 | 8008 | 80 | 8080 | 8091 | 8123 => web(tcp, host, port).await,
            1883 => mqtt(tcp, host, port).await,
            3493 => nut(tcp, host, port).await,
            6053 => esphome(tcp, host, port).await,
            3000 | 5580 => {
                drop(tcp);
                websocket(host, port).await
            }
            _ => None,
        }
    };
    timeout(TALK * 2, talk).await.ok()?
}

/// `host:port` as it goes into a URL.
pub fn authority(host: &str, port: u16) -> String {
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V6(v6)) => format!("[{v6}]:{port}"),
        _ => format!("{host}:{port}"),
    }
}

/// Text from a device, short and without control characters.
pub fn clean(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(60)
        .collect()
}

fn text<'a>(v: &'a Value, path: &str) -> Option<&'a str> {
    v.pointer(path)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

// --- MQTT -----------------------------------------------------------------------------------------

fn mqtt_text(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&u16::try_from(s.len()).unwrap_or_default().to_be_bytes());
    out.extend_from_slice(s.as_bytes());
}

/// `None` when this is no broker, otherwise whether it lets everybody in.
async fn mqtt_hello(tcp: &mut TcpStream) -> Option<bool> {
    // CONNECT, MQTT 3.1.1, clean session, empty client id.
    tcp.write_all(&[0x10, 12, 0, 4, b'M', b'Q', b'T', b'T', 4, 2, 0, 10, 0, 0])
        .await
        .ok()?;
    let mut ack = [0u8; 4];
    timeout(TALK, tcp.read_exact(&mut ack)).await.ok()?.ok()?;
    match ack {
        [0x20, 2, _, 0] => Some(true),
        [0x20, 2, _, _] => Some(false),
        _ => None,
    }
}

/// Topics of the messages in `buf`, as far as they are complete.
fn published_topics(buf: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 2 <= buf.len() {
        let kind = buf[at] >> 4;
        let (mut len, mut shift, mut i) = (0usize, 0, at + 1);
        loop {
            let Some(&b) = buf.get(i) else { return out };
            len |= usize::from(b & 0x7f) << shift;
            i += 1;
            shift += 7;
            if b & 0x80 == 0 || shift > 21 {
                break;
            }
        }
        if kind == 3 && i + 2 <= buf.len() {
            let n = usize::from(u16::from_be_bytes([buf[i], buf[i + 1]]));
            if let Some(topic) = buf.get(i + 2..i + 2 + n) {
                out.push(String::from_utf8_lossy(topic).into_owned());
            }
        }
        at = i + len;
    }
    out
}

/// `Zigbee2MQTT` keeps `<topic>/bridge/state` on the broker: that tells its topic.
async fn zigbee_topic(tcp: &mut TcpStream) -> Option<String> {
    let mut body = vec![0, 1];
    mqtt_text(&mut body, "+/bridge/state");
    body.push(0);
    let mut packet = vec![0x82, u8::try_from(body.len()).ok()?];
    packet.extend(body);
    tcp.write_all(&packet).await.ok()?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    let until = Instant::now() + Duration::from_millis(900);
    while buf.len() < MAX_ANSWER {
        let left = until.saturating_duration_since(Instant::now());
        let Ok(Ok(n @ 1..)) = timeout(left, tcp.read(&mut chunk)).await else {
            break;
        };
        buf.extend_from_slice(&chunk[..n]);
        if let Some(base) = published_topics(&buf)
            .iter()
            .find_map(|t| t.strip_suffix("/bridge/state"))
            .filter(|t| is_plain_topic(t))
        {
            return Some(base.to_string());
        }
    }
    None
}

async fn mqtt(mut tcp: TcpStream, host: &str, port: u16) -> Option<Found> {
    let open = mqtt_hello(&mut tcp).await?;
    let topic = if open {
        zigbee_topic(&mut tcp).await
    } else {
        None
    };
    let _ = tcp.write_all(&[0xE0, 0]).await;
    let mut f = Found::new(Kind::MqttBroker, host, port);
    if topic.is_some() {
        f.kind = Kind::Zigbee2mqtt;
        f.name = f.kind.label().to_string();
        f.detail = "Zigbee devices, over its MQTT broker".to_string();
    }
    f.topic = topic;
    if !open {
        f.needs = Needs::Login;
    }
    Some(f)
}

/// Whether a broker answers there, and whether it wants a login.
pub async fn broker(host: &str, port: u16) -> Option<Needs> {
    let mut tcp = timeout(CONNECT, TcpStream::connect((host, port)))
        .await
        .ok()?
        .ok()?;
    let open = mqtt_hello(&mut tcp).await?;
    let _ = tcp.write_all(&[0xE0, 0]).await;
    Some(if open { Needs::Nothing } else { Needs::Login })
}

// --- NUT, ESPHome -----------------------------------------------------------------------------------

async fn nut(mut tcp: TcpStream, host: &str, port: u16) -> Option<Found> {
    tcp.write_all(b"LIST UPS\n").await.ok()?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 512];
    while buf.len() < 4096 {
        let n = timeout(TALK, tcp.read(&mut chunk)).await.ok()?.ok()?;
        buf.extend_from_slice(&chunk[..n]);
        let text = String::from_utf8_lossy(&buf);
        if n == 0 || text.contains("END LIST") || text.starts_with("ERR") {
            break;
        }
    }
    let _ = tcp.write_all(b"LOGOUT\n").await;
    let text = String::from_utf8_lossy(&buf);
    if !text.starts_with("BEGIN LIST UPS") && !text.starts_with("ERR ") {
        return None;
    }
    let mut f = Found::new(Kind::Nut, host, port);
    // UPS <name> "<description>"
    if let Some(described) = text
        .lines()
        .find(|l| l.starts_with("UPS "))
        .and_then(|l| l.split('"').nth(1))
        .map(clean)
        .filter(|d| !d.is_empty() && !d.to_ascii_lowercase().contains("unavailable"))
    {
        f.name = described;
    }
    Some(f)
}

async fn esphome(mut tcp: TcpStream, host: &str, port: u16) -> Option<Found> {
    tcp.write_all(&crate::esphome::build_hello_request("homemanager"))
        .await
        .ok()?;
    let mut buf = vec![0u8; 1024];
    let n = timeout(TALK, tcp.read(&mut buf)).await.ok()?.ok()?;
    let mut f = Found::new(Kind::Esphome, host, port);
    let name = match buf[..n].first()? {
        // Answers in the encrypted dialect: it wants its key, but tells its name without.
        1 => {
            f.needs = Needs::Key;
            drop(tcp);
            encrypted_name(host, port).await
        }
        0 => crate::esphome::name_from_hello(&buf[..n]),
        _ => return None,
    };
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        f.key = Some(name.clone());
        f.name = readable(&name);
    }
    Some(f)
}

async fn encrypted_name(host: &str, port: u16) -> Option<String> {
    let mut tcp = timeout(CONNECT, TcpStream::connect((host, port)))
        .await
        .ok()?
        .ok()?;
    tcp.write_all(&[1, 0, 0]).await.ok()?;
    let mut buf = [0u8; 256];
    let n = timeout(CONNECT, tcp.read(&mut buf)).await.ok()?.ok()?;
    name_from_noise_hello(&buf[..n])
}

/// `01 len len 01 name 00 mac 00`
fn name_from_noise_hello(frame: &[u8]) -> Option<String> {
    let len = usize::from(u16::from_be_bytes([*frame.get(1)?, *frame.get(2)?]));
    let body = frame.get(3..3 + len)?;
    if frame[0] != 1 || *body.first()? != 1 {
        return None;
    }
    let name = body[1..].split(|b| *b == 0).next()?;
    Some(clean(&String::from_utf8_lossy(name))).filter(|n| !n.is_empty())
}

/// `living-room-lamp` as a person would write it.
pub fn readable(name: &str) -> String {
    let words = clean(&name.replace(['-', '_'], " "));
    let mut chars = words.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => words,
    }
}

// --- WebSocket services -----------------------------------------------------------------------------

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Strangers do not get to send as much as a real connection may.
async fn connect(url: &str) -> Result<(Socket, Response), tungstenite::Error> {
    const MOST: Option<usize> = Some(2 * 1024 * 1024);
    let limits = WebSocketConfig::default()
        .max_message_size(MOST)
        .max_frame_size(MOST);
    tokio_tungstenite::connect_async_with_config(url, Some(limits), false).await
}

async fn websocket(host: &str, port: u16) -> Option<Found> {
    let kind = if port == 5580 {
        Kind::MatterServer
    } else {
        Kind::ZwaveJs
    };
    let url = format!("ws://{}{}", authority(host, port), kind.path());
    let (mut ws, _) = timeout(TALK, connect(&url)).await.ok()?.ok()?;
    let msg = timeout(TALK, ws.next()).await.ok()??.ok()?;
    let hello: Value = serde_json::from_str(msg.to_text().ok()?).ok()?;
    let _ = ws.close(None).await;
    let mark = if kind == Kind::MatterServer {
        "sdk_version"
    } else {
        "driverVersion"
    };
    hello
        .get(mark)
        .is_some()
        .then(|| Found::new(kind, host, port))
}

/// The web interface of `Zigbee2MQTT` tells everybody which broker it uses.
async fn zigbee2mqtt(host: &str, port: u16) -> Found {
    let mut f = Found::new(Kind::Zigbee2mqtt, host, port);
    f.bridge = String::new();
    let talk = async {
        let url = format!("ws://{}/api", authority(host, port));
        let (mut ws, _) = connect(&url).await.ok()?;
        for _ in 0..20 {
            let Message::Text(t) = ws.next().await?.ok()? else {
                continue;
            };
            let msg: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
            if msg["topic"] == json!("bridge/info") {
                let _ = ws.send(Message::Close(None)).await;
                return Some(msg);
            }
        }
        None
    };
    if let Ok(Some(info)) = timeout(TALK, talk).await {
        f.topic = text(&info, "/payload/config/mqtt/base_topic")
            .filter(|t| is_plain_topic(t))
            .map(String::from);
        f.via = text(&info, "/payload/config/mqtt/server").map(String::from);
    }
    f
}

// --- Web servers ------------------------------------------------------------------------------------

struct Page {
    head: String,
    body: Vec<u8>,
}

impl Page {
    fn json(&self) -> Option<Value> {
        let from = self.body.iter().position(|b| *b == b'{')?;
        let to = self.body.iter().rposition(|b| *b == b'}')?;
        serde_json::from_slice(self.body.get(from..=to)?).ok()
    }
}

async fn ask(tcp: &mut TcpStream, host: &str, port: u16, path: &str) -> Option<Page> {
    let request = format!(
        "GET {path} HTTP/1.0\r\nHost: {}\r\nUser-Agent: Homemanager\r\nConnection: close\r\n\r\n",
        authority(host, port)
    );
    tcp.write_all(request.as_bytes()).await.ok()?;
    let mut raw = Vec::new();
    let _ = timeout(TALK, async {
        let mut chunk = [0u8; 4096];
        while raw.len() < MAX_ANSWER {
            match tcp.read(&mut chunk).await {
                Ok(n @ 1..) => raw.extend_from_slice(&chunk[..n]),
                _ => break,
            }
        }
    })
    .await;
    if !raw.starts_with(b"HTTP/") {
        return None;
    }
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let body = raw.split_off(split + 4);
    Some(Page {
        head: String::from_utf8_lossy(&raw).to_ascii_lowercase(),
        body,
    })
}

async fn get(host: &str, port: u16, path: &str) -> Option<Page> {
    let mut tcp = timeout(CONNECT, TcpStream::connect((host, port)))
        .await
        .ok()?
        .ok()?;
    ask(&mut tcp, host, port, path).await
}

fn title(body: &str) -> &str {
    body.split_once("<title>")
        .and_then(|(_, rest)| rest.split_once("</title>"))
        .map_or("", |(t, _)| t)
}

/// One look at the start page says which question is worth asking next.
async fn web(mut tcp: TcpStream, host: &str, port: u16) -> Option<Found> {
    let device = |kind: Kind, name: Option<&str>, key: Option<&str>| {
        let mut f = Found::new(kind, host, port);
        if let Some(n) = name.map(clean).filter(|n| !n.is_empty()) {
            f.name = n;
        }
        f.key = key.map(clean).filter(|k| !k.is_empty());
        f
    };
    if port == 8008 {
        let page = ask(
            &mut tcp,
            host,
            port,
            "/setup/eureka_info?params=name,device_info",
        )
        .await?;
        let info = page.json()?;
        return Some(device(
            Kind::Cast,
            Some(text(&info, "/name")?),
            text(&info, "/device_info/mac_address"),
        ));
    }
    if port == 1400 {
        let info = ask(&mut tcp, host, port, "/info").await?.json()?;
        let mut f = device(
            Kind::Sonos,
            text(&info, "/device/name"),
            Some(text(&info, "/device/id")?),
        );
        if let Some(model) = text(&info, "/device/modelDisplayName") {
            f.detail = format!("Speaker, {}", clean(model));
        }
        return Some(f);
    }
    let page = ask(&mut tcp, host, port, "/").await?;
    let body = String::from_utf8_lossy(&page.body).to_lowercase();
    let title = title(&body);
    if title.contains("zigbee2mqtt") {
        return Some(zigbee2mqtt(host, port).await);
    }
    if title.contains("z-wave js ui") || title.contains("zwavejs2mqtt") {
        return Some(device(Kind::ZwaveUi, None, None));
    }
    if title.contains("home assistant") {
        return Some(device(Kind::HomeAssistant, None, None));
    }
    if port != 80 {
        return None;
    }
    if page.head.contains("shelly") || title.contains("shelly") {
        let info = get(host, port, "/shelly").await?.json()?;
        let mac = text(&info, "/mac");
        let model = text(&info, "/app").or_else(|| text(&info, "/type"));
        if mac.is_none() || model.is_none() {
            return None;
        }
        let mut f = device(Kind::Shelly, text(&info, "/name"), mac);
        if let Some(m) = model {
            f.detail = format!("Shelly {}", clean(m));
        }
        return Some(f);
    }
    if title.contains("tasmota") || body.contains("tasmota") {
        // Without a password it tells its name, with one it says so; both are Tasmota.
        let info = get(host, port, "/cm?cmnd=Status")
            .await
            .and_then(|p| p.json());
        let name = info.as_ref().and_then(|i| {
            text(i, "/Status/DeviceName").or_else(|| text(i, "/Status/FriendlyName/0"))
        });
        let key = info.as_ref().and_then(|i| text(i, "/Status/Topic"));
        return Some(device(Kind::Tasmota, name, key));
    }
    if title.contains("hue") {
        let info = get(host, port, "/api/config").await?.json()?;
        return Some(device(
            Kind::Hue,
            text(&info, "/name"),
            Some(text(&info, "/bridgeid")?),
        ));
    }
    if title.contains("wled") || page.head.contains("content-encoding: gzip") {
        let info = get(host, port, "/json/info").await?.json()?;
        if text(&info, "/brand") == Some("WLED") {
            return Some(device(
                Kind::Wled,
                text(&info, "/name"),
                text(&info, "/mac"),
            ));
        }
    }
    None
}

async fn rtsp(mut tcp: TcpStream, host: &str, port: u16) -> Option<Found> {
    let request = format!(
        "OPTIONS rtsp://{}/ RTSP/1.0\r\nCSeq: 1\r\nUser-Agent: Homemanager\r\n\r\n",
        authority(host, port)
    );
    tcp.write_all(request.as_bytes()).await.ok()?;
    let mut buf = [0u8; 256];
    let n = timeout(TALK, tcp.read(&mut buf)).await.ok()?.ok()?;
    buf[..n]
        .starts_with(b"RTSP/")
        .then(|| Found::new(Kind::Camera, host, port))
}

/// Asks a printer for its model (IPP Get-Printer-Attributes).
async fn printer(mut tcp: TcpStream, host: &str, port: u16) -> Option<Found> {
    fn attr(out: &mut Vec<u8>, tag: u8, name: &str, value: &str) {
        out.push(tag);
        mqtt_text(out, name); // the same length-prefixed text
        mqtt_text(out, value);
    }
    let at = authority(host, port);
    let mut ipp = vec![1, 1, 0, 0x0b, 0, 0, 0, 1, 1];
    attr(&mut ipp, 0x47, "attributes-charset", "utf-8");
    attr(&mut ipp, 0x48, "attributes-natural-language", "en");
    attr(
        &mut ipp,
        0x45,
        "printer-uri",
        &format!("ipp://{at}/ipp/print"),
    );
    attr(
        &mut ipp,
        0x44,
        "requested-attributes",
        "printer-make-and-model",
    );
    ipp.push(3);
    let head = format!(
        "POST /ipp/print HTTP/1.1\r\nHost: {at}\r\nContent-Type: application/ipp\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        ipp.len()
    );
    tcp.write_all(head.as_bytes()).await.ok()?;
    tcp.write_all(&ipp).await.ok()?;
    let mut raw = Vec::new();
    let mut chunk = [0u8; 2048];
    while raw.len() < MAX_ANSWER {
        match timeout(CONNECT, tcp.read(&mut chunk)).await {
            Ok(Ok(n @ 1..)) => raw.extend_from_slice(&chunk[..n]),
            _ => break,
        }
    }
    let name = b"printer-make-and-model";
    let at = raw.windows(name.len()).position(|w| w == name)? + name.len();
    let len = usize::from(u16::from_be_bytes([*raw.get(at)?, *raw.get(at + 1)?]));
    let model = clean(&String::from_utf8_lossy(raw.get(at + 2..at + 2 + len)?));
    let mut f = Found::new(Kind::Printer, host, port);
    if !model.is_empty() {
        f.name = model;
    }
    Some(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    /// A service that sends `answers[i]` to its i-th visitor, after hearing something.
    async fn service(answers: Vec<Vec<u8>>) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            for answer in answers {
                let (mut s, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf).await;
                let _ = s.write_all(&answer).await;
            }
        });
        port
    }

    async fn call(port: u16) -> TcpStream {
        TcpStream::connect(("127.0.0.1", port)).await.unwrap()
    }

    fn page(body: &str) -> Vec<u8> {
        format!("HTTP/1.1 200 OK\r\nServer: x\r\n\r\n{body}").into_bytes()
    }

    #[tokio::test]
    async fn a_broker_that_wants_a_login_is_found() {
        let port = service(vec![vec![0x20, 2, 0, 5]]).await;
        let f = mqtt(call(port).await, "127.0.0.1", port).await.unwrap();
        assert_eq!((f.kind, f.needs), (Kind::MqttBroker, Needs::Login));
        assert_eq!(f.bridge, "zigbee_mqtt");
    }

    #[tokio::test]
    async fn an_open_broker_tells_the_topic_of_zigbee2mqtt() {
        let mut answer = vec![0x20, 2, 0, 0, 0x90, 3, 0, 1, 0];
        let topic = "upstairs/bridge/state";
        answer.extend([0x31, u8::try_from(topic.len() + 4).unwrap()]);
        mqtt_text(&mut answer, topic);
        answer.extend(b"on");
        let port = service(vec![answer]).await;
        let f = mqtt(call(port).await, "127.0.0.1", port).await.unwrap();
        assert_eq!(f.kind, Kind::Zigbee2mqtt);
        assert_eq!(f.topic.as_deref(), Some("upstairs"));
        assert_eq!(f.needs, Needs::Nothing);
    }

    #[tokio::test]
    async fn an_open_port_alone_is_not_a_find() {
        let port = service(vec![b"HTTP/1.1 400 Bad Request\r\n\r\n".to_vec()]).await;
        assert!(nut(call(port).await, "127.0.0.1", port).await.is_none());
        let port = service(vec![page("<title>Router</title>")]).await;
        assert!(identify_as_web(port).await.is_none());
    }

    /// The web probes look at port 80, which a test cannot open.
    async fn identify_as_web(port: u16) -> Option<Found> {
        web(call(port).await, "127.0.0.1", port).await
    }

    #[tokio::test]
    async fn web_interfaces_are_told_apart() {
        for (body, kind) in [
            ("<title>Z-Wave JS UI</title>", Kind::ZwaveUi),
            ("<title>Home Assistant</title>", Kind::HomeAssistant),
        ] {
            let port = service(vec![page(body)]).await;
            let f = identify_as_web(port).await.unwrap();
            assert_eq!(f.kind, kind);
            assert!(f.bridge.is_empty() && !f.kind.hint().is_empty());
        }
    }

    #[tokio::test]
    async fn a_ups_and_a_printer_give_their_names() {
        let port = service(vec![
            b"BEGIN LIST UPS\nUPS rack \"UniFi UPS 2U\"\nEND LIST UPS\n".to_vec(),
        ])
        .await;
        let f = nut(call(port).await, "127.0.0.1", port).await.unwrap();
        assert_eq!(f.name, "UniFi UPS 2U");
        let mut answer = b"HTTP/1.1 200 OK\r\n\r\n\x01\x01\0\0".to_vec();
        answer.push(0x41);
        mqtt_text(&mut answer, "printer-make-and-model");
        mqtt_text(&mut answer, "Brother HL-L2350DW");
        let port = service(vec![answer]).await;
        let f = printer(call(port).await, "127.0.0.1", port).await.unwrap();
        assert_eq!(f.name, "Brother HL-L2350DW");
    }

    #[tokio::test]
    async fn an_encrypted_board_tells_its_name() {
        let hello = b"\x01\x00\x12\x01hallway-lamp\x00abc\x00".to_vec();
        let port = service(vec![vec![1, 0, 1, 1], hello]).await;
        let f = esphome(call(port).await, "127.0.0.1", port).await.unwrap();
        assert_eq!(f.name, "Hallway lamp");
        assert_eq!(f.key.as_deref(), Some("hallway-lamp"));
        assert_eq!(f.needs, Needs::Key);
    }

    #[test]
    fn names_from_devices_are_harmless() {
        assert_eq!(clean(" a\n\u{7}b  c "), "a b c");
        assert_eq!(clean(&"x".repeat(500)).len(), 60);
        assert_eq!(authority("fd00::1", 80), "[fd00::1]:80");
    }
}
