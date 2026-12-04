use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Timelike, Utc};
use serde_json::json;
use tokio::sync::RwLock;
use uuid::Uuid;

use homemanager_core::model::{
    ApiTokenRecord, Area, AreaBar, AutomationRun, Device, Entity, HistoryPoint, HistoryRange,
    HourlyBar, PowerTelemetry, UserRecord,
};

use crate::StateStore;

pub struct MemoryStore {
    history: RwLock<Vec<HistoryPoint>>,
    areas: RwLock<BTreeMap<String, Area>>,
    devices: RwLock<BTreeMap<String, Device>>,
    entities: RwLock<BTreeMap<String, Entity>>,
    automation_runs: RwLock<Vec<AutomationRun>>,
    users: RwLock<BTreeMap<String, UserRecord>>,
    api_tokens: RwLock<Vec<(ApiTokenRecord, String)>>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self {
            history: RwLock::new(Self::build_demo_history()),
            areas: RwLock::new(BTreeMap::new()),
            devices: RwLock::new(BTreeMap::new()),
            entities: RwLock::new(BTreeMap::new()),
            automation_runs: RwLock::new(Vec::new()),
            users: RwLock::new(BTreeMap::new()),
            api_tokens: RwLock::new(Vec::new()),
        }
    }

    fn build_demo_history() -> Vec<HistoryPoint> {
        let now = Utc::now();
        let mut pts = Vec::with_capacity(96 * 3);
        for i in 0..96 {
            let t = now - Duration::minutes((95 - i) * 15);
            let phase = (i as f64) / 15.0;
            let wave = (phase - 1.0).sin();
            let noise = (((i as f64) * 12.9898).sin() * 43758.5453).fract();
            let total_w = (320.0
                + 185.0 * wave
                + 65.0 * (noise - 0.5)
                + if i > 76 { (i - 76) as f64 * 14.0 } else { 0.0 })
            .max(110.0);

            pts.push(HistoryPoint {
                recorded_at: t,
                entity_id: "sensor.home_power".to_string(),
                state: format!("{:.0}", total_w),
                numeric_value: Some((total_w * 10.0).round() / 10.0),
                attributes: json!({"unit": "W"}),
            });

            let office_temp = 20.6 + 0.9 * (phase * 0.7).sin() + 0.15 * (noise - 0.5);
            pts.push(HistoryPoint {
                recorded_at: t,
                entity_id: "sensor.office_temperature".to_string(),
                state: format!("{office_temp:.1}"),
                numeric_value: Some((office_temp * 10.0).round() / 10.0),
                attributes: json!({"unit": "°C"}),
            });

            let office_co2 = 610.0 + 210.0 * (phase * 0.5).sin().abs() + 40.0 * (noise - 0.5);
            pts.push(HistoryPoint {
                recorded_at: t,
                entity_id: "sensor.office_co2".to_string(),
                state: format!("{office_co2:.0}"),
                numeric_value: Some(office_co2.round()),
                attributes: json!({"unit": "ppm"}),
            });
        }
        pts
    }
}

impl Default for MemoryStore {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl StateStore for MemoryStore {
    fn backend_name(&self) -> &'static str {
        "memory"
    }

    async fn record_history(&self, point: &HistoryPoint) -> anyhow::Result<()> {
        let mut hist = self.history.write().await;
        hist.push(point.clone());
        if hist.len() > 25_000 {
            let drain = hist.len() - 20_000;
            hist.drain(0..drain);
        }
        Ok(())
    }

    async fn query_history(
        &self,
        entity_id: &str,
        range: HistoryRange,
    ) -> anyhow::Result<Vec<HistoryPoint>> {
        let cutoff = Utc::now() - Duration::hours(range.hours());
        let hist = self.history.read().await;
        Ok(hist
            .iter()
            .filter(|p| p.entity_id == entity_id && p.recorded_at >= cutoff)
            .cloned()
            .collect())
    }

    async fn query_power_series(&self, range: HistoryRange) -> anyhow::Result<PowerTelemetry> {
        let hist = self.history.read().await;
        let cutoff = Utc::now() - Duration::hours(range.hours());
        let mut series_pts: Vec<&HistoryPoint> = hist
            .iter()
            .filter(|p| p.entity_id == "sensor.home_power" && p.recorded_at >= cutoff)
            .collect();
        series_pts.sort_by_key(|p| p.recorded_at);

        let mut labels = Vec::new();
        let mut current_w = Vec::new();
        let mut yesterday_w = Vec::new();

        for (i, p) in series_pts.iter().enumerate() {
            let lbl = if i % 16 == 0 {
                p.recorded_at.format("%H:%M").to_string()
            } else {
                String::new()
            };
            labels.push(lbl);
            let val = p.numeric_value.unwrap_or(280.0);
            current_w.push(val.round());
            let prev = (val * 0.91 + 25.0 * ((i as f64) / 8.0).sin()).max(95.0);
            yesterday_w.push(prev.round());
        }

        if current_w.is_empty() {
            for i in 0..24 {
                labels.push(if i % 6 == 0 {
                    format!("{i:02}:00")
                } else {
                    String::new()
                });
                current_w.push(310.0);
                yesterday_w.push(295.0);
            }
        }

        let mut hourly_kwh = Vec::with_capacity(24);
        for h in 0..24 {
            let base = 0.28 + 0.24 * (((h as f64) - 8.0) / 4.2).sin().abs();
            hourly_kwh.push(HourlyBar {
                label: if h % 6 == 0 {
                    format!("{h:02}")
                } else {
                    String::new()
                },
                tip: format!("{h:02}:00"),
                value: (base * 100.0).round() / 100.0,
            });
        }

        let current_power_w = *current_w.last().unwrap_or(&312.0);
        let energy_today_kwh: f64 = hourly_kwh
            .iter()
            .take(Utc::now().hour() as usize + 1)
            .map(|b| b.value)
            .sum();
        let energy_today_kwh = ((energy_today_kwh * 100.0).round() / 100.0).max(0.8);

        let by_area = vec![
            AreaBar {
                label: "Utility rack".into(),
                value: (current_power_w * 0.52).round(),
                display: format!("{:.0} W", current_power_w * 0.52),
            },
            AreaBar {
                label: "Office".into(),
                value: (current_power_w * 0.21).round(),
                display: format!("{:.0} W", current_power_w * 0.21),
            },
            AreaBar {
                label: "Living room".into(),
                value: (current_power_w * 0.14).round(),
                display: format!("{:.0} W", current_power_w * 0.14),
            },
            AreaBar {
                label: "Kitchen".into(),
                value: (current_power_w * 0.09).round(),
                display: format!("{:.0} W", current_power_w * 0.09),
            },
            AreaBar {
                label: "Bedroom".into(),
                value: (current_power_w * 0.04).round(),
                display: format!("{:.0} W", current_power_w * 0.04),
            },
        ];

        Ok(PowerTelemetry {
            labels,
            current_w,
            yesterday_w,
            hourly_kwh,
            by_area,
            current_power_w,
            energy_today_kwh,
            energy_delta_pct: -4.2,
        })
    }

    async fn ping(&self) -> anyhow::Result<()> {
        Ok(())
    }

    async fn sync_areas(&self, areas: &[Area]) -> anyhow::Result<()> {
        let mut map = self.areas.write().await;
        map.clear();
        for area in areas {
            map.insert(area.id.clone(), area.clone());
        }
        Ok(())
    }

    async fn upsert_device(&self, device: &Device) -> anyhow::Result<()> {
        self.devices
            .write()
            .await
            .insert(device.id.clone(), device.clone());
        Ok(())
    }

    async fn upsert_entity(&self, entity: &Entity) -> anyhow::Result<()> {
        self.entities
            .write()
            .await
            .insert(entity.id.clone(), entity.clone());
        Ok(())
    }

    async fn record_automation_run(&self, run: &AutomationRun) -> anyhow::Result<()> {
        let mut runs = self.automation_runs.write().await;
        runs.insert(0, run.clone());
        if runs.len() > 200 {
            runs.truncate(200);
        }
        Ok(())
    }

    async fn list_automation_runs(&self, limit: usize) -> anyhow::Result<Vec<AutomationRun>> {
        let runs = self.automation_runs.read().await;
        Ok(runs.iter().take(limit).cloned().collect())
    }

    async fn count_users(&self) -> anyhow::Result<i64> {
        Ok(self.users.read().await.len() as i64)
    }

    async fn get_user_by_username(&self, username: &str) -> anyhow::Result<Option<UserRecord>> {
        Ok(self.users.read().await.get(username).cloned())
    }

    async fn get_user_by_oidc_subject(&self, sub: &str) -> anyhow::Result<Option<UserRecord>> {
        Ok(self
            .users
            .read()
            .await
            .values()
            .find(|u| u.oidc_subject.as_deref() == Some(sub))
            .cloned())
    }

    async fn upsert_user(&self, user: &UserRecord) -> anyhow::Result<()> {
        self.users
            .write()
            .await
            .insert(user.username.clone(), user.clone());
        Ok(())
    }

    async fn list_api_tokens(&self, user_id: Uuid) -> anyhow::Result<Vec<ApiTokenRecord>> {
        Ok(self
            .api_tokens
            .read()
            .await
            .iter()
            .filter(|(rec, _)| rec.user_id == user_id)
            .map(|(rec, _)| rec.clone())
            .collect())
    }

    async fn create_api_token(
        &self,
        record: &ApiTokenRecord,
        token_hash: &str,
    ) -> anyhow::Result<()> {
        self.api_tokens
            .write()
            .await
            .push((record.clone(), token_hash.to_string()));
        Ok(())
    }

    async fn revoke_api_token(&self, id: Uuid, user_id: Uuid) -> anyhow::Result<bool> {
        let mut tokens = self.api_tokens.write().await;
        let before = tokens.len();
        tokens.retain(|(rec, _)| !(rec.id == id && rec.user_id == user_id));
        Ok(tokens.len() != before)
    }

    async fn verify_api_token_hash(&self, token_hash: &str) -> anyhow::Result<Option<UserRecord>> {
        let user_id = {
            let mut tokens = self.api_tokens.write().await;
            let found = tokens.iter_mut().find(|(_, hash)| hash == token_hash);
            match found {
                Some((rec, _)) => {
                    rec.last_used_at = Some(Utc::now());
                    Some(rec.user_id)
                }
                None => None,
            }
        };
        let Some(uid) = user_id else {
            return Ok(None);
        };
        let users = self.users.read().await;
        Ok(users.values().find(|u| u.id == uid).cloned())
    }

    async fn prune_old_history(&self, _older_than: DateTime<Utc>) -> anyhow::Result<u64> {
        Ok(0)
    }
}
