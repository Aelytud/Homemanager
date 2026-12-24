use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::{DateTime, Utc};
use serde_json::Value;
use tokio::sync::RwLock;

use crate::bus::EventBus;
use crate::home::HomeBundle;
use crate::model::{
    Area, AutomationDef, AutomationRun, BridgeInfo, Device, DeviceStatus, Entity, HomemanagerEvent,
    LogEntry, Protocol, SceneDef, TimelineItem, TopologyGraph,
};

const MAX_LOGS: usize = 2000;
const MAX_TIMELINE: usize = 50;
const MAX_BRIDGE_TRANSITIONS: usize = 100;

pub type BridgeTransition = (DateTime<Utc>, DeviceStatus, String);

pub struct StateRegistry {
    bus: EventBus,
    started_at: DateTime<Utc>,
    log_seq: AtomicU64,
    areas: RwLock<BTreeMap<String, Area>>,
    devices: RwLock<BTreeMap<String, Device>>,
    entities: RwLock<BTreeMap<String, Entity>>,
    bridges: RwLock<BTreeMap<String, BridgeInfo>>,
    bridge_transitions: RwLock<BTreeMap<String, VecDeque<BridgeTransition>>>,
    bridge_topologies: RwLock<BTreeMap<String, TopologyGraph>>,
    automations: RwLock<Vec<AutomationDef>>,
    scenes: RwLock<Vec<SceneDef>>,
    automation_runs: RwLock<VecDeque<AutomationRun>>,
    logs: RwLock<VecDeque<LogEntry>>,
    timeline: RwLock<VecDeque<TimelineItem>>,
}

impl StateRegistry {
    pub fn new(bus: EventBus, bundle: HomeBundle) -> Arc<Self> {
        let mut areas = BTreeMap::new();
        for area in bundle.areas {
            areas.insert(area.id.clone(), area);
        }

        Arc::new(Self {
            bus,
            started_at: Utc::now(),
            log_seq: AtomicU64::new(1),
            areas: RwLock::new(areas),
            devices: RwLock::new(BTreeMap::new()),
            entities: RwLock::new(BTreeMap::new()),
            bridges: RwLock::new(BTreeMap::new()),
            bridge_transitions: RwLock::new(BTreeMap::new()),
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

    pub async fn apply_home(&self, bundle: HomeBundle) {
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

    pub async fn remove_device(&self, id: &str) -> bool {
        let existed = self.devices.write().await.remove(id).is_some();
        self.entities.write().await.retain(|_, e| e.device_id != id);
        existed
    }

    pub async fn list_devices(&self) -> Vec<Device> {
        self.devices.read().await.values().cloned().collect()
    }

    pub async fn get_device(&self, id: &str) -> Option<Device> {
        self.devices.read().await.get(id).cloned()
    }

    pub async fn hydrate_from_store(&self, devices: Vec<Device>, entities: Vec<Entity>) {
        let mut dev_map = self.devices.write().await;
        for mut dev in devices {
            if !dev.bridge_id.is_empty() || dev.protocol != Protocol::Virtual {
                dev.status = DeviceStatus::Offline;
            }
            dev_map.entry(dev.id.clone()).or_insert(dev);
        }
        drop(dev_map);

        let mut ent_map = self.entities.write().await;
        for ent in entities {
            ent_map.entry(ent.id.clone()).or_insert(ent);
        }
    }

    pub async fn upsert_entity(&self, entity: Entity) {
        let (changed, prev_state) = {
            let mut map = self.entities.write().await;
            let known = map.get(&entity.id);
            let changed = known.is_none_or(|e| {
                e.state != entity.state
                    || e.numeric_value != entity.numeric_value
                    || e.name != entity.name
                    || e.area_id != entity.area_id
            });
            let prev = known.map(|e| (e.state.clone(), e.numeric_value));
            map.insert(entity.id.clone(), entity.clone());
            (changed, prev.map(|(s, _)| s))
        };
        if changed {
            self.bus.publish(HomemanagerEvent::StateChanged {
                entity,
                previous_state: prev_state,
            });
        }
    }

    pub async fn remove_entity(&self, id: &str) -> bool {
        self.entities.write().await.remove(id).is_some()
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
        let has_attr_patch = attributes_patch.is_some();
        let (updated, prev_state, state_or_value_changed) = {
            let mut entities = self.entities.write().await;
            let entry = entities.get_mut(entity_id)?;
            let prev = entry.state.clone();
            let prev_num = entry.numeric_value;
            if prev != state {
                entry.last_changed = now;
            }
            entry.state.clone_from(&state);
            if let Some(num) = numeric_value {
                entry.numeric_value = Some(num);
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
            let changed = prev != entry.state || prev_num != entry.numeric_value;
            (entry.clone(), prev, changed)
        };

        // The first reading after a start is no change; signal and battery are for the curious.
        if prev_state != updated.state && prev_state != "unknown" {
            let diagnostic = crate::designer::is_diagnostic(&updated);
            let unit = updated.unit.as_deref().map_or_default(|u| format!(" {u}"));
            self.append_log(
                if diagnostic { "debug" } else { "info" },
                source,
                format!("{}: {prev_state} to {}{unit}", updated.name, updated.state),
            )
            .await;
            self.push_timeline(TimelineItem {
                time: now.format("%H:%M").to_string(),
                title: format!("{} is {}", updated.name, updated.state),
                actor: Some(source.to_string()),
                detail: Some(updated.id.clone()),
                meta: Some(updated.protocol.as_str().to_string()),
                tone: Some("info".to_string()),
                live: false,
            })
            .await;
        }

        if state_or_value_changed || has_attr_patch {
            self.bus.publish(HomemanagerEvent::StateChanged {
                entity: updated.clone(),
                previous_state: Some(prev_state),
            });
        }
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
        let changed;
        {
            let mut map = self.bridge_transitions.write().await;
            let entry = map.entry(bridge.id.clone()).or_default();
            let same_status = entry.back().is_some_and(|(_, st, _)| *st == bridge.status);
            changed = !same_status;
            if !same_status {
                if entry.len() >= MAX_BRIDGE_TRANSITIONS {
                    entry.pop_front();
                }
                entry.push_back((bridge.last_updated, bridge.status, bridge.detail.clone()));
            }
        }
        if changed && bridge.enabled {
            let (level, what) = match bridge.status {
                DeviceStatus::Online => ("info", "is connected"),
                DeviceStatus::Pairing => ("info", "is connecting"),
                DeviceStatus::Degraded => ("warn", "is unstable"),
                DeviceStatus::Offline => ("warn", "is not connected"),
            };
            self.append_log(level, &bridge.id, format!("{} {what}", bridge.name))
                .await;
        }
        self.bus.publish(HomemanagerEvent::BridgeStatus { bridge });
    }

    pub async fn bridge_uptime_stats(
        &self,
        bridge_id: &str,
    ) -> (DateTime<Utc>, Vec<BridgeTransition>) {
        let list = self
            .bridge_transitions
            .read()
            .await
            .get(bridge_id)
            .map_or_default(|q| q.iter().cloned().collect());
        (self.started_at, list)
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
