//! UPS bridge: reads every UPS of a NUT server (Network UPS Tools, TCP 3493, no login needed for
//! reading). Each UPS becomes a device with charge, load, runtime and state; the energy view shows
//! it as a backup battery.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use async_trait::async_trait;
use chrono::Utc;
use homemanager_core::config::NutBridgeConfig;
use homemanager_core::energy::{ATTR_UPS_ROLE, UPS_CHARGE, UPS_LOAD, UPS_RUNTIME, UPS_STATE};
use homemanager_core::model::{
    BridgeInfo, Device, DeviceStatus, Domain, Entity, EntityCommand, HistoryPoint, PairingRequest,
    PairingResponse, Protocol,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::RwLock;
use tracing::warn;

use crate::{BridgeContext, ProtocolBridge, Retry};

const TIMEOUT: Duration = Duration::from_secs(5);

pub struct NutBridge {
    id: String,
    cfg: NutBridgeConfig,
    info: RwLock<BridgeInfo>,
}

impl NutBridge {
    pub fn new(cfg: NutBridgeConfig) -> Arc<Self> {
        Arc::new(Self {
            id: "nut".to_string(),
            info: RwLock::new(BridgeInfo {
                id: "nut".to_string(),
                name: "UPS (NUT)".to_string(),
                protocol: Protocol::Nut,
                kind: "network-ups-tools".to_string(),
                endpoint: cfg.endpoint(),
                enabled: cfg.enabled,
                status: if cfg.enabled {
                    DeviceStatus::Pairing
                } else {
                    DeviceStatus::Offline
                },
                version: "nut 1.3".to_string(),
                device_count: 0,
                entity_count: 0,
                detail: if cfg.enabled {
                    "Connecting to the NUT server".to_string()
                } else {
                    "Turned off".to_string()
                },
                failing_since: None,
                next_try: None,
                last_updated: Utc::now(),
            }),
            cfg,
        })
    }

    async fn update_status(
        &self,
        ctx: &BridgeContext,
        status: DeviceStatus,
        detail: String,
        counts: Option<(usize, usize)>,
    ) {
        let mut info = self.info.write().await;
        info.status = status;
        info.detail = detail;
        if let Some((devices, entities)) = counts {
            info.device_count = devices;
            info.entity_count = entities;
        }
        info.last_updated = Utc::now();
        if status == DeviceStatus::Online {
            info.failing_since = None;
            info.next_try = None;
        }
        ctx.registry.upsert_bridge(info.clone()).await;
    }

    async fn poll(&self, ctx: &BridgeContext) -> Result<(usize, usize)> {
        let read = tokio::time::timeout(TIMEOUT, read_all(&self.cfg.host, self.cfg.port));
        let list = read.await.map_err(|_| anyhow!("no answer in time"))??;
        if list.is_empty() {
            bail!("the server knows no UPS");
        }
        let mut entities = 0;
        for (name, vars) in &list {
            entities += self.store_ups(ctx, name, vars).await;
        }
        Ok((list.len(), entities))
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped to 0..100
    async fn store_ups(
        &self,
        ctx: &BridgeContext,
        ups: &str,
        vars: &HashMap<String, String>,
    ) -> usize {
        let now = Utc::now();
        let device_id = format!("nut_{}", slug(ups));
        let known = ctx.registry.get_device(&device_id).await;
        let text = |key: &str| vars.get(key).cloned().unwrap_or_default();
        let device = Device {
            id: device_id.clone(),
            name: known
                .as_ref()
                .map_or_else(|| ups_name(ups), |d| d.name.clone()),
            area_id: known.and_then(|d| d.area_id),
            protocol: Protocol::Nut,
            bridge_id: self.id.clone(),
            manufacturer: text("ups.mfr"),
            model: text("ups.model"),
            sw_version: text("ups.firmware"),
            ieee_or_node_id: ups.to_string(),
            status: DeviceStatus::Online,
            lqi: None,
            battery_pct: number(vars, "battery.charge")
                .map(|v| i32::from(v.clamp(0.0, 100.0).round() as u8)),
            last_seen: now,
            metadata: json!({ "nominalW": number(vars, "ups.realpower.nominal") }),
        };
        ctx.save_device(device.clone()).await;

        let readings = readings(vars);
        for r in &readings {
            let id = format!("sensor.{device_id}_{}", r.role);
            let known = ctx.registry.get_entity(&id).await;
            let mut attributes = known
                .as_ref()
                .and_then(|e| e.attributes.as_object().cloned())
                .unwrap_or_default();
            attributes.insert(ATTR_UPS_ROLE.to_string(), json!(r.role));
            let changed = known
                .as_ref()
                .is_none_or(|e| e.state != r.state || e.numeric_value != r.value);
            let entity = Entity {
                id,
                device_id: device_id.clone(),
                area_id: known
                    .as_ref()
                    .map_or_else(|| device.area_id.clone(), |e| e.area_id.clone()),
                bridge_id: self.id.clone(),
                protocol: Protocol::Nut,
                name: known
                    .as_ref()
                    .map_or_else(|| format!("{} {}", device.name, r.name), |e| e.name.clone()),
                domain: r.domain,
                state: r.state.clone(),
                numeric_value: r.value,
                unit: r.unit.map(str::to_string),
                attributes: Value::Object(attributes),
                capabilities: vec![],
                last_changed: known
                    .as_ref()
                    .filter(|_| !changed)
                    .map_or(now, |e| e.last_changed),
                last_updated: now,
            };
            ctx.save_entity(entity.clone()).await;
            // The load goes in at every poll: energy is integrated over these points.
            if changed || r.role == UPS_LOAD {
                let point = HistoryPoint {
                    recorded_at: now,
                    entity_id: entity.id.clone(),
                    state: entity.state.clone(),
                    numeric_value: entity.numeric_value,
                    attributes: json!({}),
                };
                if let Err(err) = ctx.store.record_history(&point).await {
                    warn!(entity = %entity.id, error = %err, "failed to record UPS history");
                }
            }
        }
        readings.len()
    }
}

/// `rack` becomes "Rack UPS"; a name that already says so is only written like a name.
fn ups_name(id: &str) -> String {
    let words = id.replace(['_', '-'], " ");
    let words = words.trim();
    if words.eq_ignore_ascii_case("ups") {
        return "UPS".to_string();
    }
    let mut chars = words.chars();
    let name: String = chars
        .next()
        .map_or_default(|c| c.to_uppercase().chain(chars).collect());
    if words.to_lowercase().contains("ups") {
        name
    } else {
        format!("{name} UPS").trim().to_string()
    }
}

struct Reading {
    role: &'static str,
    name: &'static str,
    domain: Domain,
    state: String,
    value: Option<f64>,
    unit: Option<&'static str>,
}

fn readings(vars: &HashMap<String, String>) -> Vec<Reading> {
    let mut out = Vec::new();
    let mut add = |role, name, domain, value: Option<f64>, unit| {
        if let Some(v) = value {
            let v = (v * 10.0).round() / 10.0;
            out.push(Reading {
                role,
                name,
                domain,
                state: v.to_string(),
                value: Some(v),
                unit: Some(unit),
            });
        }
    };
    add(
        UPS_CHARGE,
        "charge",
        Domain::Sensor,
        number(vars, "battery.charge"),
        "%",
    );
    // Without a wattmeter the load in percent of the rated power is the next best value.
    let watts = number(vars, "ups.realpower").or_else(|| {
        Some(number(vars, "ups.load")? / 100.0 * number(vars, "ups.realpower.nominal")?)
    });
    add(UPS_LOAD, "load", Domain::Power, watts, "W");
    add(
        UPS_RUNTIME,
        "runtime",
        Domain::Sensor,
        number(vars, "battery.runtime").map(|s| s / 60.0),
        "min",
    );
    if let Some(status) = vars.get("ups.status") {
        out.push(Reading {
            role: UPS_STATE,
            name: "state",
            domain: Domain::Sensor,
            state: ups_state(status).to_string(),
            value: None,
            unit: None,
        });
    }
    out
}

/// One word for the status flags of NUT (`OL CHRG`, `OB DISCHRG LB`, ...).
fn ups_state(flags: &str) -> &'static str {
    let has = |f: &str| flags.split_whitespace().any(|x| x == f);
    if has("LB") {
        "low"
    } else if has("OB") || has("DISCHRG") {
        "discharging"
    } else if has("CHRG") {
        "charging"
    } else if has("OL") {
        "standby"
    } else {
        "unknown"
    }
}

fn number(vars: &HashMap<String, String>, key: &str) -> Option<f64> {
    vars.get(key)?
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

fn slug(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect()
}

const MAX_LINE: u64 = 4096;
const MAX_LINES: usize = 1000;
const MAX_UPS: usize = 32;

/// All UPSes of the server with their variables.
async fn read_all(host: &str, port: u16) -> Result<Vec<(String, HashMap<String, String>)>> {
    let stream = TcpStream::connect((host, port))
        .await
        .with_context(|| format!("no NUT server at {host}:{port}"))?;
    let mut io = BufReader::new(stream);
    let mut out = Vec::new();
    for line in list(&mut io, "LIST UPS").await? {
        if let Some(name) = line
            .strip_prefix("UPS ")
            .and_then(|l| l.split_whitespace().next())
        {
            out.push((name.to_string(), HashMap::new()));
        }
    }
    if out.len() > MAX_UPS {
        bail!("the NUT server names more than {MAX_UPS} UPS");
    }
    for (name, vars) in &mut out {
        for line in list(&mut io, &format!("LIST VAR {name}")).await? {
            if let Some((key, value)) = parse_var(&line, name) {
                vars.insert(key, value);
            }
        }
    }
    let _ = io.get_mut().write_all(b"LOGOUT\n").await;
    Ok(out)
}

/// `VAR <ups> <key> "<value>"`
fn parse_var(line: &str, ups: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("VAR ")?.strip_prefix(ups)?.trim_start();
    let (key, value) = rest.split_once(' ')?;
    Some((key.to_string(), value.trim().trim_matches('"').to_string()))
}

async fn list(io: &mut BufReader<TcpStream>, command: &str) -> Result<Vec<String>> {
    io.get_mut()
        .write_all(format!("{command}\n").as_bytes())
        .await?;
    let mut out = Vec::new();
    loop {
        let mut line = String::new();
        if (&mut *io).take(MAX_LINE).read_line(&mut line).await? == 0 {
            bail!("the NUT server closed the connection");
        }
        if !line.ends_with('\n') || out.len() >= MAX_LINES {
            bail!("the answer of the NUT server is too long");
        }
        let line = line.trim_end();
        if let Some(err) = line.strip_prefix("ERR ") {
            bail!("the NUT server refused {command}: {err}");
        }
        if line.starts_with("END ") {
            return Ok(out);
        }
        if !line.starts_with("BEGIN ") {
            out.push(line.to_string());
        }
    }
}

#[async_trait]
impl ProtocolBridge for NutBridge {
    fn id(&self) -> &str {
        &self.id
    }

    fn protocol(&self) -> Protocol {
        Protocol::Nut
    }

    async fn info(&self) -> BridgeInfo {
        self.info.read().await.clone()
    }

    async fn start(self: Arc<Self>, ctx: BridgeContext) {
        ctx.registry.upsert_bridge(self.info().await).await;
        if !self.cfg.enabled {
            return;
        }
        let mut retry = Retry::default();
        while !ctx.shutdown.is_cancelled() {
            let mut wait = Duration::from_secs(self.cfg.poll_secs.max(5));
            match self.poll(&ctx).await {
                Ok(counts) => {
                    let detail = format!("Reading {} UPS", counts.0);
                    self.update_status(&ctx, DeviceStatus::Online, detail, Some(counts))
                        .await;
                }
                Err(err) => {
                    let what = format!("NUT server at {}", self.cfg.endpoint());
                    wait = retry
                        .failed(&what, &err, self.info().await.status)
                        .max(wait);
                    retry.mark(&mut *self.info.write().await);
                    self.update_status(&ctx, DeviceStatus::Degraded, format!("{err:#}"), None)
                        .await;
                }
            }
            tokio::select! {
                () = ctx.shutdown.cancelled() => break,
                () = tokio::time::sleep(wait) => {}
            }
        }
    }

    async fn execute(&self, cmd: &EntityCommand) -> Result<()> {
        Err(anyhow!("{} can only be read", cmd.entity_id))
    }

    async fn start_pairing(&self, _req: PairingRequest) -> Result<PairingResponse> {
        Err(anyhow!("every UPS of the NUT server appears by itself"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(list: &[(&str, &str)]) -> HashMap<String, String> {
        list.iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect()
    }

    #[test]
    fn reads_the_variables_of_a_unifi_ups() {
        let r = readings(&vars(&[
            ("battery.charge", "100"),
            ("battery.runtime", "2101"),
            ("ups.realpower", "180.0"),
            ("ups.status", "OL"),
        ]));
        let get = |role| r.iter().find(|x| x.role == role).unwrap();
        assert_eq!(get(UPS_CHARGE).value, Some(100.0));
        assert_eq!(get(UPS_LOAD).value, Some(180.0));
        assert_eq!(get(UPS_RUNTIME).value, Some(35.0));
        assert_eq!(get(UPS_STATE).state, "standby");
    }

    #[test]
    fn names_a_ups_for_people() {
        assert_eq!(ups_name("rack"), "Rack UPS");
        assert_eq!(ups_name("ups"), "UPS");
        assert_eq!(ups_name("ups_cellar"), "Ups cellar");
    }

    #[test]
    fn derives_watts_from_percent() {
        let r = readings(&vars(&[
            ("ups.load", "18"),
            ("ups.realpower.nominal", "1000"),
        ]));
        assert_eq!(r[0].value, Some(180.0));
    }

    #[test]
    fn parses_flags_and_lines() {
        assert_eq!(ups_state("OB DISCHRG LB"), "low");
        assert_eq!(ups_state("OB DISCHRG"), "discharging");
        assert_eq!(ups_state("OL CHRG"), "charging");
        assert_eq!(
            parse_var("VAR ups-01 ups.model \"2U 1500VA\"", "ups-01"),
            Some(("ups.model".to_string(), "2U 1500VA".to_string()))
        );
    }

    #[tokio::test]
    async fn talks_to_a_nut_server() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (sock, _) = listener.accept().await.unwrap();
            let mut io = BufReader::new(sock);
            for answer in [
                "BEGIN LIST UPS\nUPS rack \"Rack\"\nEND LIST UPS\n",
                "BEGIN LIST VAR rack\nVAR rack battery.charge \"97\"\nEND LIST VAR rack\n",
            ] {
                let mut line = String::new();
                io.read_line(&mut line).await.unwrap();
                io.get_mut().write_all(answer.as_bytes()).await.unwrap();
            }
        });
        let all = read_all("127.0.0.1", port).await.unwrap();
        assert_eq!(all[0].0, "rack");
        assert_eq!(all[0].1["battery.charge"], "97");
    }
}
