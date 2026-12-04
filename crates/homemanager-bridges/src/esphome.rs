use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use async_trait::async_trait;
use chrono::Utc;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::RwLock;
use tracing::{info, warn};

use homemanager_core::config::{EsphomeBridgeConfig, EsphomeNodeConfig};
use homemanager_core::model::{
    BridgeInfo, Device, DeviceStatus, Entity, EntityCommand, PairingRequest, PairingResponse,
    Protocol,
};

use crate::{BridgeContext, ProtocolBridge};

// Minimal ESPHome Native API plaintext wire framing helpers (zero protoc dependency)
pub fn encode_varint(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            break;
        } else {
            out.push(byte | 0x80);
        }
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
        result |= ((b & 0x7f) as u64) << shift;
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
    encode_varint(v as u64, out);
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

pub struct EsphomeBridge {
    id: String,
    cfg: EsphomeBridgeConfig,
    info: RwLock<BridgeInfo>,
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
                    "Disabled in config/homemanager.yaml".to_string()
                },
                last_updated: now,
            }),
            cfg,
        })
    }

    async fn connect_node(&self, ctx: &BridgeContext, node: &EsphomeNodeConfig) -> Result<()> {
        let addr = format!("{}:{}", node.host, node.port);
        let mut stream = TcpStream::connect(&addr).await?;
        stream
            .write_all(&build_hello_request("homemanager"))
            .await?;
        stream
            .write_all(&build_connect_request(&node.password))
            .await?;
        stream.write_all(&encode_frame(11, &[])).await?; // ListEntitiesRequest
        stream.write_all(&encode_frame(20, &[])).await?; // SubscribeStatesRequest

        let device = Device {
            id: node.id.clone(),
            name: node.name.clone(),
            area_id: node.area_id.clone(),
            protocol: Protocol::Esphome,
            bridge_id: self.id.clone(),
            manufacturer: "ESPHome".to_string(),
            model: "ESP32 / ESP8266".to_string(),
            sw_version: "native-api".to_string(),
            ieee_or_node_id: addr.clone(),
            status: DeviceStatus::Online,
            lqi: None,
            battery_pct: None,
            last_seen: Utc::now(),
            metadata: json!({ "host": node.host, "port": node.port }),
        };
        ctx.registry.upsert_device(device).await;

        let mut buf = [0u8; 2048];
        loop {
            tokio::select! {
                res = stream.read(&mut buf) => {
                    let n = res?;
                    if n == 0 {
                        break;
                    }
                }
                _ = tokio::time::sleep(Duration::from_secs(20)) => {
                    stream.write_all(&encode_frame(7, &[])).await?; // PingRequest
                }
            }
        }
        Ok(())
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
                loop {
                    match bridge.connect_node(&node_ctx, &node).await {
                        Ok(()) => info!(node = %node.id, "esphome connection closed"),
                        Err(err) => {
                            warn!(node = %node.id, error = %err, "esphome node unreachable")
                        }
                    }
                    tokio::time::sleep(Duration::from_secs(8)).await;
                }
            });
        }
    }

    async fn execute(&self, _cmd: &EntityCommand) -> Result<()> {
        Err(anyhow!("ESPHome node is offline"))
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
                "Add node {host}:6053 under bridges.esphome.nodes in config/homemanager.yaml"
            ),
        })
    }
}

#[allow(dead_code)]
fn _unused_entity_marker(_e: Option<Entity>) {}
