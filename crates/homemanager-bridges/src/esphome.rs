use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use async_trait::async_trait;
use chrono::Utc;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{RwLock, mpsc};
use tracing::{info, warn};

use homemanager_core::config::{EsphomeBridgeConfig, EsphomeNodeConfig};
use homemanager_core::model::{
    BridgeInfo, Device, DeviceStatus, Domain, Entity, EntityCommand, HistoryPoint, PairingRequest,
    PairingResponse, Protocol,
};

use crate::noise::{self, Session};
use crate::zigbee_mqtt::slugify;
use crate::{BridgeContext, ProtocolBridge, Retry};

// Minimal ESPHome Native API plaintext wire framing helpers (zero protoc dependency)
pub fn encode_varint(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
}

pub fn decode_varint(buf: &[u8], idx: &mut usize) -> Result<u64> {
    let mut result = 0u64;
    let mut shift = 0u32;
    loop {
        if *idx >= buf.len() {
            bail!("unexpected EOF reading varint");
        }
        let b = buf[*idx];
        *idx += 1;
        result |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Ok(result);
        }
        shift += 7;
        if shift >= 64 {
            bail!("varint overflow");
        }
    }
}

pub fn encode_frame(msg_type: u64, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 8);
    out.push(0x00); // plaintext preamble
    encode_varint(payload.len() as u64, &mut out);
    encode_varint(msg_type, &mut out);
    out.extend_from_slice(payload);
    out
}

pub fn encode_proto_string(field_num: u64, s: &str, out: &mut Vec<u8>) {
    if s.is_empty() {
        return;
    }
    encode_varint((field_num << 3) | 2, out);
    encode_varint(s.len() as u64, out);
    out.extend_from_slice(s.as_bytes());
}

pub fn encode_proto_uint32(field_num: u64, v: u32, out: &mut Vec<u8>) {
    if v == 0 {
        return;
    }
    encode_varint(field_num << 3, out);
    encode_varint(u64::from(v), out);
}

fn encode_proto_fixed32(field_num: u64, v: u32, out: &mut Vec<u8>) {
    encode_varint((field_num << 3) | 5, out);
    out.extend_from_slice(&v.to_le_bytes());
}

pub fn encode_proto_float(field_num: u64, v: f32, out: &mut Vec<u8>) {
    encode_proto_fixed32(field_num, v.to_bits(), out);
}

fn encode_proto_bool(field_num: u64, v: bool, out: &mut Vec<u8>) {
    if v {
        encode_varint(field_num << 3, out);
        out.push(1);
    }
}

pub fn build_hello_request(client_info: &str) -> Vec<u8> {
    let mut payload = Vec::new();
    encode_proto_string(1, client_info, &mut payload);
    encode_proto_uint32(2, 1, &mut payload);
    encode_proto_uint32(3, 10, &mut payload);
    encode_frame(1, &payload)
}

pub fn build_connect_request(password: &str) -> Vec<u8> {
    let mut payload = Vec::new();
    encode_proto_string(1, password, &mut payload);
    encode_frame(3, &payload)
}

#[allow(clippy::cast_possible_truncation)]
pub fn build_esphome_command_frame(
    key: u32,
    domain: Domain,
    cmd: &EntityCommand,
    current_on: bool,
) -> Result<(Vec<u8>, Option<bool>)> {
    let mut payload = Vec::new();
    encode_proto_fixed32(1, key, &mut payload);
    match domain {
        Domain::Light => {
            if cmd.action == "set_brightness" {
                let pct = cmd
                    .params
                    .get("brightness")
                    .and_then(Value::as_f64)
                    .unwrap_or(100.0)
                    .clamp(0.0, 100.0);
                let on = pct > 0.0;
                encode_proto_bool(2, true, &mut payload); // has_state
                encode_proto_bool(3, on, &mut payload); // state
                if on {
                    encode_proto_bool(4, true, &mut payload); // has_brightness
                    encode_proto_float(5, (pct / 100.0) as f32, &mut payload); // brightness
                }
                return Ok((encode_frame(32, &payload), Some(on)));
            }
            let desired_on = match cmd.action.as_str() {
                "turn_on" => true,
                "turn_off" => false,
                "toggle" => !current_on,
                other => return Err(anyhow!("unsupported ESPHome light action: {other}")),
            };
            encode_proto_bool(2, true, &mut payload);
            encode_proto_bool(3, desired_on, &mut payload);
            Ok((encode_frame(32, &payload), Some(desired_on)))
        }
        Domain::Switch => {
            let desired_on = match cmd.action.as_str() {
                "turn_on" => true,
                "turn_off" => false,
                "toggle" => !current_on,
                other => return Err(anyhow!("unsupported ESPHome switch action: {other}")),
            };
            encode_proto_bool(2, desired_on, &mut payload);
            Ok((encode_frame(33, &payload), Some(desired_on)))
        }
        Domain::Cover => {
            match cmd.action.as_str() {
                "open" => {
                    encode_proto_bool(4, true, &mut payload); // has_position
                    encode_proto_float(5, 1.0, &mut payload);
                }
                "close" => {
                    encode_proto_bool(4, true, &mut payload);
                    encode_proto_float(5, 0.0, &mut payload);
                }
                "stop" => {
                    encode_proto_bool(8, true, &mut payload); // stop
                }
                "set_position" => {
                    let pos = cmd
                        .params
                        .get("position")
                        .and_then(Value::as_f64)
                        .ok_or_else(|| anyhow!("missing 'position' param"))?
                        .clamp(0.0, 100.0);
                    encode_proto_bool(4, true, &mut payload);
                    encode_proto_float(5, (pos / 100.0) as f32, &mut payload);
                }
                other => return Err(anyhow!("unsupported ESPHome cover action: {other}")),
            }
            Ok((encode_frame(30, &payload), None))
        }
        Domain::Climate => {
            if cmd.action != "set_temperature" {
                return Err(anyhow!(
                    "unsupported ESPHome climate action: {}",
                    cmd.action
                ));
            }
            let temp = cmd
                .params
                .get("temperature")
                .and_then(Value::as_f64)
                .ok_or_else(|| anyhow!("missing 'temperature' param"))?;
            encode_proto_bool(4, true, &mut payload); // has_target_temperature
            encode_proto_float(5, temp as f32, &mut payload);
            Ok((encode_frame(48, &payload), None))
        }
        _ => Err(anyhow!("entity {} is read-only", cmd.entity_id)),
    }
}

enum ProtoVal<'a> {
    Varint(u64),
    Fixed32(u32),
    Fixed64,
    Bytes(&'a [u8]),
}

fn decode_proto_fields(payload: &[u8]) -> Result<Vec<(u64, ProtoVal<'_>)>> {
    let mut out = Vec::new();
    let mut idx = 0;
    while idx < payload.len() {
        let tag = decode_varint(payload, &mut idx)?;
        let field_num = tag >> 3;
        let wire = tag & 0x07;
        match wire {
            0 => {
                let v = decode_varint(payload, &mut idx)?;
                out.push((field_num, ProtoVal::Varint(v)));
            }
            1 => {
                if idx + 8 > payload.len() {
                    bail!("unexpected EOF reading fixed64");
                }
                idx += 8;
                out.push((field_num, ProtoVal::Fixed64));
            }
            2 => {
                let len = usize::try_from(decode_varint(payload, &mut idx)?)
                    .map_err(|_| anyhow!("length overflow"))?;
                if len > payload.len() - idx {
                    bail!("unexpected EOF reading bytes field");
                }
                out.push((field_num, ProtoVal::Bytes(&payload[idx..idx + len])));
                idx += len;
            }
            5 => {
                if idx + 4 > payload.len() {
                    bail!("unexpected EOF reading fixed32");
                }
                let bytes: [u8; 4] = payload[idx..idx + 4]
                    .try_into()
                    .map_err(|_| anyhow!("slice len"))?;
                idx += 4;
                out.push((field_num, ProtoVal::Fixed32(u32::from_le_bytes(bytes))));
            }
            other => bail!("unsupported protobuf wire type {other}"),
        }
    }
    Ok(out)
}

/// Same as an encrypted frame can hold.
const MAX_FRAME: usize = 65_535;
/// Preamble and two numbers of up to ten bytes.
const MAX_HEADER: usize = 21;
/// More than any board has.
const MAX_ENTITIES: usize = 500;

fn decode_next_frame(buf: &mut Vec<u8>) -> Result<Option<(u64, Vec<u8>)>> {
    if buf.is_empty() {
        return Ok(None);
    }
    if buf[0] == 0x01 {
        bail!("the board wants its encryption key (password)");
    }
    if buf[0] != 0x00 {
        bail!("unexpected ESPHome preamble byte 0x{:02x}", buf[0]);
    }
    let mut idx = 1;
    let header =
        decode_varint(buf, &mut idx).and_then(|len| Ok((len, decode_varint(buf, &mut idx)?)));
    let (len, msg_type) = match header {
        Ok(header) => header,
        // The rest of the header may still be on its way.
        Err(_) if buf.len() < MAX_HEADER => return Ok(None),
        Err(err) => return Err(err),
    };
    let len = usize::try_from(len)
        .ok()
        .filter(|len| *len <= MAX_FRAME)
        .ok_or_else(|| anyhow!("frame too large"))?;
    if buf.len() < idx + len {
        return Ok(None);
    }
    let payload = buf[idx..idx + len].to_vec();
    buf.drain(..idx + len);
    Ok(Some((msg_type, payload)))
}

/// Name in the first answer of a board (`HelloResponse`).
pub fn name_from_hello(raw: &[u8]) -> Option<String> {
    let (_, payload) = decode_next_frame(&mut raw.to_vec()).ok()??;
    decode_proto_fields(&payload)
        .ok()?
        .iter()
        .find_map(|(n, v)| match (n, v) {
            (4, ProtoVal::Bytes(b)) if !b.is_empty() => {
                Some(String::from_utf8_lossy(b).into_owned())
            }
            _ => None,
        })
}

#[derive(Clone)]
struct EsphomeTarget {
    node_id: String,
    key: u32,
    domain: Domain,
}

pub struct EsphomeBridge {
    id: String,
    cfg: EsphomeBridgeConfig,
    info: RwLock<BridgeInfo>,
    node_tx: RwLock<HashMap<String, mpsc::UnboundedSender<Vec<u8>>>>,
    entity_keys: RwLock<HashMap<(String, u32), String>>,
    entity_targets: RwLock<HashMap<String, EsphomeTarget>>,
    entity_states: RwLock<HashMap<String, bool>>,
    known_devices: RwLock<HashSet<String>>,
    known_entities: RwLock<HashSet<String>>,
}

impl EsphomeBridge {
    pub fn new(cfg: EsphomeBridgeConfig) -> Arc<Self> {
        let now = Utc::now();
        Arc::new(Self {
            id: "esphome".to_string(),
            info: RwLock::new(BridgeInfo {
                id: "esphome".to_string(),
                name: "ESPHome Native API".to_string(),
                protocol: Protocol::Esphome,
                kind: "esphome-native-tcp".to_string(),
                endpoint: format!("{} configured node(s)", cfg.nodes.len()),
                enabled: cfg.enabled,
                status: if cfg.enabled {
                    DeviceStatus::Pairing
                } else {
                    DeviceStatus::Offline
                },
                version: "native proto 1.10".to_string(),
                device_count: 0,
                entity_count: 0,
                detail: if cfg.enabled {
                    "Connecting to ESPHome nodes on port 6053".to_string()
                } else {
                    "Turned off".to_string()
                },
                failing_since: None,
                next_try: None,
                last_updated: now,
            }),
            cfg,
            node_tx: RwLock::new(HashMap::new()),
            entity_keys: RwLock::new(HashMap::new()),
            entity_targets: RwLock::new(HashMap::new()),
            entity_states: RwLock::new(HashMap::new()),
            known_devices: RwLock::new(HashSet::new()),
            known_entities: RwLock::new(HashSet::new()),
        })
    }

    async fn update_status(&self, ctx: &BridgeContext, status: DeviceStatus, detail: String) {
        let dev_count = self.known_devices.read().await.len();
        let ent_count = self.known_entities.read().await.len();
        let mut info = self.info.write().await;
        info.status = status;
        info.detail = detail;
        info.device_count = dev_count;
        info.entity_count = ent_count;
        info.last_updated = Utc::now();
        if status == DeviceStatus::Online {
            info.failing_since = None;
            info.next_try = None;
        }
        ctx.registry.upsert_bridge(info.clone()).await;
    }

    async fn refresh_counts(&self, ctx: &BridgeContext) {
        let dev_count = self.known_devices.read().await.len();
        let ent_count = self.known_entities.read().await.len();
        let mut info = self.info.write().await;
        if info.device_count != dev_count || info.entity_count != ent_count {
            info.device_count = dev_count;
            info.entity_count = ent_count;
            info.last_updated = Utc::now();
            ctx.registry.upsert_bridge(info.clone()).await;
        }
    }

    async fn handle_frame(
        &self,
        ctx: &BridgeContext,
        node: &EsphomeNodeConfig,
        tx: &mpsc::UnboundedSender<Vec<u8>>,
        msg_type: u64,
        payload: &[u8],
    ) {
        if msg_type == 7 {
            let _ = tx.send(encode_frame(8, &[])); // PongResponse
            return;
        }

        let Ok(fields) = decode_proto_fields(payload) else {
            return;
        };

        let find_str = |num: u64| -> Option<String> {
            fields.iter().find_map(|(n, v)| match (*n == num, v) {
                (true, ProtoVal::Bytes(b)) => Some(String::from_utf8_lossy(b).into_owned()),
                _ => None,
            })
        };
        let find_u32 = |num: u64| -> Option<u32> {
            fields.iter().find_map(|(n, v)| match (*n == num, v) {
                (true, ProtoVal::Fixed32(x)) => Some(*x),
                (true, ProtoVal::Varint(x)) => u32::try_from(*x).ok(),
                _ => None,
            })
        };
        let find_varint = |num: u64| -> Option<u64> {
            fields.iter().find_map(|(n, v)| match (*n == num, v) {
                (true, ProtoVal::Varint(x)) => Some(*x),
                _ => None,
            })
        };
        let find_bool = |num: u64| -> bool {
            fields
                .iter()
                .any(|(n, v)| matches!((*n == num, v), (true, ProtoVal::Varint(x)) if *x != 0))
        };
        let find_f32 = |num: u64| -> Option<f64> {
            fields.iter().find_map(|(n, v)| match (*n == num, v) {
                (true, ProtoVal::Fixed32(bits)) => {
                    let f = f32::from_bits(*bits);
                    f.is_finite().then_some(f64::from(f))
                }
                _ => None,
            })
        };

        match msg_type {
            // DeviceInfoResponse
            10 => {
                let addr = format!("{}:{}", node.host, node.port);
                let mut device = self.device(node, addr);
                if let Some(v) = find_str(6).filter(|s| !s.is_empty()) {
                    device.model = v;
                }
                if let Some(v) = find_str(12).filter(|s| !s.is_empty()) {
                    device.manufacturer = v;
                }
                if let Some(v) = find_str(4) {
                    device.sw_version = v;
                }
                ctx.save_device(device).await;
            }
            12 | 13 | 15 | 16 | 17 | 46 => {
                let domain = match msg_type {
                    12 => Domain::BinarySensor,
                    13 => Domain::Cover,
                    15 => Domain::Light,
                    16 => Domain::Sensor,
                    46 => Domain::Climate,
                    _ => Domain::Switch,
                };
                let Some(key) = find_u32(2) else {
                    return;
                };
                let short = |s: String| s.chars().take(200).collect::<String>();
                let obj_id = find_str(1).map_or_else(|| format!("{key}"), short);
                let name = find_str(3)
                    .map(short)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| obj_id.clone());
                let has_light_brightness = msg_type == 15
                    && (find_bool(5)
                        || fields.iter().any(|(n, v)| {
                            *n == 12 && matches!(v, ProtoVal::Varint(x) if (*x & 2) != 0 || *x > 1)
                        }));
                let unit = match msg_type {
                    16 => find_str(6).map(short).filter(|s| !s.is_empty()),
                    13 => Some("%".to_string()),
                    15 if has_light_brightness => Some("%".to_string()),
                    46 => Some("°C".to_string()),
                    _ => None,
                };
                let entity_id = format!(
                    "{}.{}_{}",
                    domain.as_str(),
                    slugify(&node.id),
                    slugify(&obj_id)
                );
                if !self.may_add(ctx, node, key, &entity_id).await {
                    warn!(node = %node.id, entity = %entity_id, "left out: it belongs to another device, or the board has too many");
                    return;
                }
                let now = Utc::now();
                let caps = match domain {
                    Domain::Switch => vec!["on_off".to_string()],
                    Domain::Light => {
                        let mut c = vec!["on_off".to_string()];
                        if has_light_brightness {
                            c.push("brightness".to_string());
                        }
                        c
                    }
                    Domain::Cover => vec!["open_close".to_string(), "position".to_string()],
                    Domain::Climate => vec!["setpoint".to_string()],
                    _ => vec![],
                };
                let state = match domain {
                    Domain::Sensor => "0",
                    Domain::Cover => "closed",
                    Domain::Climate => "auto",
                    _ => "off",
                };
                let entity = Entity {
                    id: entity_id.clone(),
                    device_id: node.id.clone(),
                    area_id: node.area_id.clone(),
                    bridge_id: self.id.clone(),
                    protocol: Protocol::Esphome,
                    name: format!("{} {name}", node.name),
                    domain,
                    state: state.to_string(),
                    numeric_value: None,
                    unit,
                    attributes: json!({ "key": key, "object_id": obj_id }),
                    capabilities: caps,
                    last_changed: now,
                    last_updated: now,
                };
                self.entity_keys
                    .write()
                    .await
                    .insert((node.id.clone(), key), entity_id.clone());
                self.entity_targets.write().await.insert(
                    entity_id.clone(),
                    EsphomeTarget {
                        node_id: node.id.clone(),
                        key,
                        domain,
                    },
                );
                ctx.save_entity(entity.clone()).await;
                self.known_entities.write().await.insert(entity.id);
                self.refresh_counts(ctx).await;
            }
            21 | 24 | 26 => {
                let Some(key) = find_u32(1) else {
                    return;
                };
                let Some(entity_id) = self
                    .entity_keys
                    .read()
                    .await
                    .get(&(node.id.clone(), key))
                    .cloned()
                else {
                    return;
                };
                let on = find_bool(2);
                self.entity_states
                    .write()
                    .await
                    .insert(entity_id.clone(), on);
                let (num, patch) = if msg_type == 24 {
                    if let Some(b) = find_f32(3) {
                        let pct = (b * 100.0).clamp(0.0, 100.0).round();
                        (Some(pct), Some(json!({ "brightness": pct })))
                    } else {
                        (None, None)
                    }
                } else {
                    (
                        matches!(msg_type, 21).then_some(if on { 1.0 } else { 0.0 }),
                        None,
                    )
                };
                if let Some(updated) = ctx
                    .registry
                    .update_entity_state(
                        &entity_id,
                        if on { "on" } else { "off" }.to_string(),
                        num,
                        patch,
                        &self.id,
                    )
                    .await
                {
                    if let Err(err) = ctx.store.upsert_entity(&updated).await {
                        warn!(bridge = %self.id, entity = %updated.id, error = %err, "failed to update esphome entity");
                    }
                    if let Err(err) = ctx
                        .store
                        .record_history(&HistoryPoint {
                            recorded_at: updated.last_updated,
                            entity_id: updated.id,
                            state: updated.state,
                            numeric_value: updated.numeric_value,
                            attributes: updated.attributes,
                        })
                        .await
                    {
                        warn!(bridge = %self.id, entity = %entity_id, error = %err, "failed to record esphome history");
                    }
                }
            }
            22 => {
                let Some(key) = find_u32(1) else {
                    return;
                };
                let Some(entity_id) = self
                    .entity_keys
                    .read()
                    .await
                    .get(&(node.id.clone(), key))
                    .cloned()
                else {
                    return;
                };
                let pct = find_f32(3).map_or(0.0, |p| (p * 100.0).clamp(0.0, 100.0).round());
                let state = if pct > 0.0 { "open" } else { "closed" };
                if let Some(updated) = ctx
                    .registry
                    .update_entity_state(
                        &entity_id,
                        state.to_string(),
                        Some(pct),
                        Some(json!({ "position": pct })),
                        &self.id,
                    )
                    .await
                {
                    if let Err(err) = ctx.store.upsert_entity(&updated).await {
                        warn!(bridge = %self.id, entity = %updated.id, error = %err, "failed to update esphome cover");
                    }
                    if let Err(err) = ctx
                        .store
                        .record_history(&HistoryPoint {
                            recorded_at: updated.last_updated,
                            entity_id: updated.id,
                            state: updated.state,
                            numeric_value: updated.numeric_value,
                            attributes: updated.attributes,
                        })
                        .await
                    {
                        warn!(bridge = %self.id, entity = %entity_id, error = %err, "failed to record esphome cover history");
                    }
                }
            }
            47 => {
                let Some(key) = find_u32(1) else {
                    return;
                };
                let Some(entity_id) = self
                    .entity_keys
                    .read()
                    .await
                    .get(&(node.id.clone(), key))
                    .cloned()
                else {
                    return;
                };
                let mode = match find_varint(2).unwrap_or(1) {
                    0 => "off",
                    2 => "cool",
                    3 => "heat",
                    _ => "auto",
                };
                let current = find_f32(3).map(|t| (t * 10.0).round() / 10.0);
                let target = find_f32(4).map(|t| (t * 10.0).round() / 10.0);
                let action = match find_varint(7).unwrap_or(4) {
                    0 => "Off",
                    2 => "Cooling",
                    3 => "Heating",
                    _ => "Idle",
                };
                let mut patch = serde_json::Map::new();
                patch.insert("action".to_string(), json!(action));
                if let Some(c) = current {
                    patch.insert("current".to_string(), json!(c));
                }
                if let Some(t) = target {
                    patch.insert("target".to_string(), json!(t));
                }
                if let Some(updated) = ctx
                    .registry
                    .update_entity_state(
                        &entity_id,
                        mode.to_string(),
                        current.or(target),
                        Some(Value::Object(patch)),
                        &self.id,
                    )
                    .await
                {
                    if let Err(err) = ctx.store.upsert_entity(&updated).await {
                        warn!(bridge = %self.id, entity = %updated.id, error = %err, "failed to update esphome climate");
                    }
                    if let Err(err) = ctx
                        .store
                        .record_history(&HistoryPoint {
                            recorded_at: updated.last_updated,
                            entity_id: updated.id,
                            state: updated.state,
                            numeric_value: updated.numeric_value,
                            attributes: updated.attributes,
                        })
                        .await
                    {
                        warn!(bridge = %self.id, entity = %entity_id, error = %err, "failed to record esphome climate history");
                    }
                }
            }
            25 => {
                let Some(key) = find_u32(1) else {
                    return;
                };
                let Some(val) = find_f32(2) else {
                    return;
                };
                let Some(entity_id) = self
                    .entity_keys
                    .read()
                    .await
                    .get(&(node.id.clone(), key))
                    .cloned()
                else {
                    return;
                };
                let rounded = (val * 100.0).round() / 100.0;
                if let Some(updated) = ctx
                    .registry
                    .update_entity_state(
                        &entity_id,
                        format!("{rounded}"),
                        Some(rounded),
                        None,
                        &self.id,
                    )
                    .await
                {
                    if let Err(err) = ctx.store.upsert_entity(&updated).await {
                        warn!(bridge = %self.id, entity = %updated.id, error = %err, "failed to update esphome sensor");
                    }
                    if let Err(err) = ctx
                        .store
                        .record_history(&HistoryPoint {
                            recorded_at: updated.last_updated,
                            entity_id: updated.id,
                            state: updated.state,
                            numeric_value: updated.numeric_value,
                            attributes: updated.attributes,
                        })
                        .await
                    {
                        warn!(bridge = %self.id, entity = %entity_id, error = %err, "failed to record esphome sensor history");
                    }
                }
            }
            _ => {}
        }
    }

    /// A board only gets ids nobody else has: `garage` with `door_open` is spelled like
    /// `garage_door` with `open`.
    async fn may_add(
        &self,
        ctx: &BridgeContext,
        node: &EsphomeNodeConfig,
        key: u32,
        entity_id: &str,
    ) -> bool {
        {
            let keys = self.entity_keys.read().await;
            if !keys.contains_key(&(node.id.clone(), key))
                && keys.keys().filter(|(id, _)| *id == node.id).count() >= MAX_ENTITIES
            {
                return false;
            }
        }
        let Some(known) = ctx.registry.get_entity(entity_id).await else {
            return true;
        };
        // What a removed board or device left behind may be taken over.
        known.device_id == node.id
            || if known.bridge_id == self.id {
                !self.cfg.nodes.iter().any(|n| n.id == known.device_id)
            } else {
                ctx.registry.get_device(&known.device_id).await.is_none()
            }
    }

    async fn connect_node(&self, ctx: &BridgeContext, node: &EsphomeNodeConfig) -> Result<()> {
        let addr = format!("{}:{}", node.host, node.port);
        let stream = tokio::select! {
            () = ctx.shutdown.cancelled() => return Ok(()),
            res = tokio::time::timeout(Duration::from_secs(10), TcpStream::connect(&addr)) => {
                res.map_err(|_| anyhow!("timeout: the board does not answer"))??
            }
        };
        let (mut reader, mut writer) = stream.into_split();
        let mut acc = Vec::with_capacity(4096);
        let mut session = if node.encryption_key.trim().is_empty() {
            None
        } else {
            let key = noise::decode_key(&node.encryption_key)?;
            Some(
                tokio::time::timeout(
                    Duration::from_secs(10),
                    Session::connect(&key, &mut reader, &mut writer, &mut acc),
                )
                .await
                .map_err(|_| anyhow!("timeout: the board does not answer"))??,
            )
        };
        let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let _ = tx.send(build_hello_request("homemanager"));
        if session.is_none() {
            let _ = tx.send(build_connect_request(&node.password));
        }
        let _ = tx.send(encode_frame(9, &[])); // DeviceInfoRequest
        let _ = tx.send(encode_frame(11, &[])); // ListEntitiesRequest
        let _ = tx.send(encode_frame(20, &[])); // SubscribeStatesRequest

        let mut buf = [0u8; 2048];
        let mut res = Ok(());
        // Connected only counts once the board has answered: an open port is not a board.
        let mut answered = false;
        loop {
            tokio::select! {
                () = ctx.shutdown.cancelled() => break,
                Some(mut frame) = rx.recv() => {
                    if let Some(s) = session.as_mut() {
                        let Some((kind, payload)) = decode_next_frame(&mut frame)? else {
                            continue;
                        };
                        frame = s.seal(kind, &payload)?;
                    }
                    if let Err(err) = writer.write_all(&frame).await {
                        res = Err(err.into());
                        break;
                    }
                }
                read_res = reader.read(&mut buf) => {
                    match read_res {
                        Ok(0) => break,
                        Ok(n) => {
                            acc.extend_from_slice(&buf[..n]);
                            loop {
                                let next = match session.as_mut() {
                                    Some(s) => s.open(&mut acc),
                                    None => decode_next_frame(&mut acc),
                                };
                                match next {
                                    Ok(Some((msg_type, payload))) => {
                                        if !answered {
                                            answered = true;
                                            self.node_up(ctx, node, &addr, &tx).await;
                                        }
                                        self.handle_frame(ctx, node, &tx, msg_type, &payload).await;
                                    }
                                    Ok(None) => break,
                                    Err(err) => {
                                        res = Err(err);
                                        break;
                                    }
                                }
                            }
                            if res.is_err() {
                                break;
                            }
                        }
                        Err(err) => {
                            res = Err(err.into());
                            break;
                        }
                    }
                }
                () = tokio::time::sleep(Duration::from_secs(20)) => {
                    let _ = tx.send(encode_frame(7, &[])); // PingRequest
                }
            }
        }
        self.node_tx.write().await.remove(&node.id);
        if answered {
            self.known_devices.write().await.remove(&node.id);
            if let Some(mut dev) = ctx.registry.get_device(&node.id).await {
                dev.status = DeviceStatus::Offline;
                ctx.save_device(dev).await;
            }
        } else if res.is_ok() && !ctx.shutdown.is_cancelled() {
            bail!("the board closed the connection, probably a wrong password");
        }
        res
    }

    fn device(&self, node: &EsphomeNodeConfig, addr: String) -> Device {
        Device {
            id: node.id.clone(),
            name: node.name.clone(),
            area_id: node.area_id.clone(),
            protocol: Protocol::Esphome,
            bridge_id: self.id.clone(),
            manufacturer: "ESPHome".to_string(),
            model: "ESP32 / ESP8266".to_string(),
            sw_version: String::new(),
            ieee_or_node_id: addr,
            status: DeviceStatus::Online,
            lqi: None,
            battery_pct: None,
            last_seen: Utc::now(),
            metadata: json!({ "host": node.host, "port": node.port }),
        }
    }

    /// The board answered: it is listed and takes commands from now on.
    async fn node_up(
        &self,
        ctx: &BridgeContext,
        node: &EsphomeNodeConfig,
        addr: &str,
        tx: &mpsc::UnboundedSender<Vec<u8>>,
    ) {
        self.node_tx
            .write()
            .await
            .insert(node.id.clone(), tx.clone());
        ctx.save_device(self.device(node, addr.to_string())).await;
        self.known_devices.write().await.insert(node.id.clone());
        let up = self.known_devices.read().await.len();
        self.update_status(
            ctx,
            DeviceStatus::Online,
            format!("Connected to {up} of {} boards", self.cfg.nodes.len()),
        )
        .await;
    }
}

#[async_trait]
impl ProtocolBridge for EsphomeBridge {
    fn id(&self) -> &str {
        &self.id
    }

    fn protocol(&self) -> Protocol {
        Protocol::Esphome
    }

    async fn info(&self) -> BridgeInfo {
        self.info.read().await.clone()
    }

    async fn start(self: Arc<Self>, ctx: BridgeContext) {
        ctx.registry.upsert_bridge(self.info().await).await;
        if !self.cfg.enabled {
            return;
        }
        for node in self.cfg.nodes.clone() {
            let bridge = Arc::clone(&self);
            let node_ctx = ctx.clone();
            tokio::spawn(async move {
                let mut retry = Retry::default();
                while !node_ctx.shutdown.is_cancelled() {
                    let mut wait = Retry::FIRST;
                    let began = std::time::Instant::now();
                    match bridge.connect_node(&node_ctx, &node).await {
                        Ok(()) => {
                            if node_ctx.shutdown.is_cancelled() {
                                break;
                            }
                            info!(node = %node.id, "esphome connection closed");
                        }
                        Err(err) => {
                            // Connecting gives up after ten seconds, so this one was up.
                            let before = if began.elapsed() > Duration::from_secs(30) {
                                DeviceStatus::Online
                            } else {
                                DeviceStatus::Degraded
                            };
                            let what = format!("ESPHome board {}", node.name);
                            wait = retry.failed(&what, &err, before);
                            retry.mark(&mut *bridge.info.write().await);
                            bridge
                                .update_status(
                                    &node_ctx,
                                    DeviceStatus::Degraded,
                                    format!("{}: {err}", node.name),
                                )
                                .await;
                        }
                    }
                    tokio::select! {
                        () = node_ctx.shutdown.cancelled() => break,
                        () = tokio::time::sleep(wait) => {}
                    }
                }
            });
        }
    }

    async fn execute(&self, cmd: &EntityCommand) -> Result<()> {
        let target = self
            .entity_targets
            .read()
            .await
            .get(&cmd.entity_id)
            .cloned()
            .ok_or_else(|| anyhow!("unknown ESPHome entity {}", cmd.entity_id))?;
        let tx = self
            .node_tx
            .read()
            .await
            .get(&target.node_id)
            .cloned()
            .ok_or_else(|| anyhow!("ESPHome node '{}' is offline", target.node_id))?;

        let current_on = self
            .entity_states
            .read()
            .await
            .get(&cmd.entity_id)
            .copied()
            .unwrap_or(false);
        let (frame, next_on) =
            build_esphome_command_frame(target.key, target.domain, cmd, current_on)?;
        if let Some(on) = next_on {
            self.entity_states
                .write()
                .await
                .insert(cmd.entity_id.clone(), on);
        }
        tx.send(frame)?;
        Ok(())
    }

    async fn start_pairing(&self, req: PairingRequest) -> Result<PairingResponse> {
        let host = req
            .code
            .filter(|c| !c.trim().is_empty())
            .ok_or_else(|| anyhow!("Provide ESPHome node IP/hostname (e.g. 10.10.20.51)"))?;
        Ok(PairingResponse {
            bridge_id: self.id.clone(),
            started: true,
            message: format!(
                "Configure node {host}:6053 via PUT /api/v1/bridges/esphome/config or homemanager.yaml"
            ),
        })
    }
}

#[cfg(test)]
mod frame_tests {
    use super::*;

    #[test]
    fn made_up_lengths_are_refused() {
        let huge = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01];
        let mut frame = vec![0x00];
        frame.extend(huge);
        frame.push(2);
        assert!(name_from_hello(&frame).is_none());
        assert!(decode_next_frame(&mut frame).is_err());

        // A field that claims to be longer than its message.
        let mut field = vec![0x0a];
        field.extend(huge);
        assert!(decode_proto_fields(&field).is_err());

        // A number that never ends is an error, a header still on its way is not.
        assert!(matches!(
            decode_next_frame(&mut vec![0x00, 0xff, 0xff]),
            Ok(None)
        ));
        let mut endless = vec![0xff; 64];
        endless[0] = 0x00;
        assert!(decode_next_frame(&mut endless).is_err());
    }
}
