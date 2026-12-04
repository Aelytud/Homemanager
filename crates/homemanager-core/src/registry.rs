use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::Utc;
use serde_json::Value;
use tokio::sync::RwLock;

use crate::bus::EventBus;
use crate::config::LoadedConfigBundle;
use crate::model::{
    Area, AutomationDef, AutomationRun, BridgeInfo, Device, Entity, HomemanagerEvent, LogEntry,
    SceneDef, TimelineItem, TopologyGraph,
};

const MAX_LOGS: usize = 500;
const MAX_TIMELINE: usize = 50;

pub struct StateRegistry {
    bus: EventBus,
    log_seq: AtomicU64,
    areas: RwLock<BTreeMap<String, Area>>,
    devices: RwLock<BTreeMap<String, Device>>,
    entities: RwLock<BTreeMap<String, Entity>>,
    bridges: RwLock<BTreeMap<String, BridgeInfo>>,
    bridge_topologies: RwLock<BTreeMap<String, TopologyGraph>>,
    automations: RwLock<Vec<AutomationDef>>,
    scenes: RwLock<Vec<SceneDef>>,
    automation_runs: RwLock<VecDeque<AutomationRun>>,
    logs: RwLock<VecDeque<LogEntry>>,
    timeline: RwLock<VecDeque<TimelineItem>>,
}

impl StateRegistry {
    pub fn new(bus: EventBus, bundle: LoadedConfigBundle) -> Arc<Self> {
        let mut areas = BTreeMap::new();
        for area in bundle.areas {
            areas.insert(area.id.clone(), area);
        }

        Arc::new(Self {
            bus,
            log_seq: AtomicU64::new(1),
            areas: RwLock::new(areas),
            devices: RwLock::new(BTreeMap::new()),
            entities: RwLock::new(BTreeMap::new()),
            bridges: RwLock::new(BTreeMap::new()),
            bridge_topologies: RwLock::new(BTreeMap::new()),
            automations: RwLock::new(bundle.automations),
            scenes: RwLock::new(bundle.scenes),
            automation_runs: RwLock::new(VecDeque::with_capacity(100)),
            logs: RwLock::new(VecDeque::with_capacity(MAX_LOGS)),
            timeline: RwLock::new(VecDeque::with_capacity(MAX_TIMELINE)),
        })
    }

    pub fn bus(&self) -> &EventBus {
        &self.bus
    }

    pub async fn apply_config_bundle(&self, bundle: LoadedConfigBundle) {
        {
            let mut areas = self.areas.write().await;
            areas.clear();
            for area in bundle.areas {
                areas.insert(area.id.clone(), area);
            }
        }
        *self.automations.write().await = bundle.automations;
        *self.scenes.write().await = bundle.scenes;
    }

    pub async fn list_areas(&self) -> Vec<Area> {
        self.areas.read().await.values().cloned().collect()
    }

    pub async fn upsert_device(&self, device: Device) {
        self.devices
            .write()
            .await
            .insert(device.id.clone(), device.clone());
        self.bus.publish(HomemanagerEvent::DeviceUpdated { device });
    }

    pub async fn list_devices(&self) -> Vec<Device> {
        self.devices.read().await.values().cloned().collect()
    }

    pub async fn get_device(&self, id: &str) -> Option<Device> {
        self.devices.read().await.get(id).cloned()
    }

    pub async fn upsert_entity(&self, entity: Entity) {
        let prev = self
            .entities
            .read()
            .await
            .get(&entity.id)
            .map(|e| e.state.clone());
        self.entities
            .write()
            .await
            .insert(entity.id.clone(), entity.clone());
        if prev.as_deref() != Some(entity.state.as_str()) {
            self.bus.publish(HomemanagerEvent::StateChanged {
                entity,
                previous_state: prev,
            });
        }
    }

    pub async fn update_entity_state(
        &self,
        entity_id: &str,
        state: String,
        numeric_value: Option<f64>,
        attributes_patch: Option<Value>,
        source: &str,
    ) -> Option<Entity> {
        let now = Utc::now();
        let (updated, prev_state) = {
            let mut entities = self.entities.write().await;
            let entry = entities.get_mut(entity_id)?;
            let prev = entry.state.clone();
            if prev != state {
                entry.last_changed = now;
            }
            entry.state = state.clone();
            if numeric_value.is_some() {
                entry.numeric_value = numeric_value;
            }
            if let Some(Value::Object(patch)) = attributes_patch {
                if let Value::Object(ref mut existing) = entry.attributes {
                    for (k, v) in patch {
                        existing.insert(k, v);
                    }
                } else {
                    entry.attributes = Value::Object(patch);
                }
            }
            entry.last_updated = now;
            (entry.clone(), prev)
        };

        if prev_state != updated.state {
            self.append_log(
                "info",
                source,
                format!("{} changed {} -> {}", updated.id, prev_state, updated.state),
            )
            .await;
            self.push_timeline(TimelineItem {
                time: now.format("%H:%M").to_string(),
                title: format!("{} -> {}", updated.name, updated.state),
                actor: Some(source.to_string()),
                detail: Some(updated.id.clone()),
                meta: Some(updated.protocol.as_str().to_string()),
                tone: Some("info".to_string()),
                live: false,
            })
            .await;
        }

        self.bus.publish(HomemanagerEvent::StateChanged {
            entity: updated.clone(),
            previous_state: Some(prev_state),
        });
        Some(updated)
    }

    pub async fn list_entities(&self) -> Vec<Entity> {
        self.entities.read().await.values().cloned().collect()
    }

    pub async fn get_entity(&self, id: &str) -> Option<Entity> {
        self.entities.read().await.get(id).cloned()
    }

    pub async fn upsert_bridge(&self, bridge: BridgeInfo) {
        self.bridges
            .write()
            .await
            .insert(bridge.id.clone(), bridge.clone());
        self.bus.publish(HomemanagerEvent::BridgeStatus { bridge });
    }

    pub async fn list_bridges(&self) -> Vec<BridgeInfo> {
        self.bridges.read().await.values().cloned().collect()
    }

    pub async fn set_bridge_topology(&self, bridge_id: &str, graph: TopologyGraph) {
        self.bridge_topologies
            .write()
            .await
            .insert(bridge_id.to_string(), graph);
    }

    pub async fn merged_topology(&self) -> TopologyGraph {
        let map = self.bridge_topologies.read().await;
        let mut out = TopologyGraph::default();
        for graph in map.values() {
            out.zones.extend(graph.zones.clone());
            out.nodes.extend(graph.nodes.clone());
            out.links.extend(graph.links.clone());
        }
        out
    }

    pub async fn list_automations(&self) -> Vec<AutomationDef> {
        self.automations.read().await.clone()
    }

    pub async fn set_automation_enabled(&self, id: &str, enabled: bool) -> Option<AutomationDef> {
        let mut list = self.automations.write().await;
        let item = list.iter_mut().find(|a| a.id == id)?;
        item.enabled = enabled;
        Some(item.clone())
    }

    pub async fn list_scenes(&self) -> Vec<SceneDef> {
        self.scenes.read().await.clone()
    }

    pub async fn get_scene(&self, id: &str) -> Option<SceneDef> {
        self.scenes
            .read()
            .await
            .iter()
            .find(|s| s.id == id)
            .cloned()
    }

    pub async fn record_automation_run(&self, run: AutomationRun) {
        {
            let mut runs = self.automation_runs.write().await;
            if runs.len() >= 100 {
                runs.pop_back();
            }
            runs.push_front(run.clone());
        }
        self.push_timeline(TimelineItem {
            time: run.executed_at.format("%H:%M").to_string(),
            title: run.automation_name.clone(),
            actor: Some(run.trigger_source.clone()),
            detail: Some(run.detail.clone()),
            meta: Some("automation".to_string()),
            tone: Some(
                if run.status == "ok" {
                    "success"
                } else {
                    "warning"
                }
                .to_string(),
            ),
            live: false,
        })
        .await;
        self.bus
            .publish(HomemanagerEvent::AutomationTriggered { run });
    }

    pub async fn list_automation_runs(&self, limit: usize) -> Vec<AutomationRun> {
        self.automation_runs
            .read()
            .await
            .iter()
            .take(limit)
            .cloned()
            .collect()
    }

    pub async fn append_log(&self, level: &str, source: &str, msg: impl Into<String>) -> LogEntry {
        let now = Utc::now();
        let entry = LogEntry {
            id: self.log_seq.fetch_add(1, Ordering::Relaxed),
            time: now.format("%H:%M:%S%.3f").to_string(),
            timestamp: now,
            level: level.to_string(),
            source: source.to_string(),
            msg: msg.into(),
        };
        {
            let mut logs = self.logs.write().await;
            if logs.len() >= MAX_LOGS {
                logs.pop_front();
            }
            logs.push_back(entry.clone());
        }
        self.bus.publish(HomemanagerEvent::LogEvent {
            entry: entry.clone(),
        });
        entry
    }

    pub async fn list_logs(&self, limit: usize) -> Vec<LogEntry> {
        let logs = self.logs.read().await;
        let skip = logs.len().saturating_sub(limit);
        logs.iter().skip(skip).cloned().collect()
    }

    pub async fn push_timeline(&self, item: TimelineItem) {
        let mut tl = self.timeline.write().await;
        if tl.len() >= MAX_TIMELINE {
            tl.pop_back();
        }
        tl.push_front(item);
    }

    pub async fn list_timeline(&self, limit: usize) -> Vec<TimelineItem> {
        self.timeline
            .read()
            .await
            .iter()
            .take(limit)
            .cloned()
            .collect()
    }
}
