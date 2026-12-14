use std::collections::BTreeMap;

use chrono::{DateTime, Duration, FixedOffset, Timelike, Utc};
use tokio::sync::RwLock;
use uuid::Uuid;

use homemanager_core::energy::{DashboardLayout, EnergyBucket, EnergySample};
use homemanager_core::model::{
    ApiTokenRecord, Area, AreaBar, AutomationRun, BridgeConfigRecord, Device, Entity, HistoryPoint,
    HistoryRange, HourlyBar, PowerTelemetry,
};

use crate::{ENERGY_MAX_GAP_SECS, StateStore, integrate_power_kwh};

pub struct MemoryStore {
    history: RwLock<Vec<HistoryPoint>>,
    energy_samples: RwLock<Vec<EnergySample>>,
    dashboards: RwLock<BTreeMap<(String, String), DashboardLayout>>,
    areas: RwLock<BTreeMap<String, Area>>,
    devices: RwLock<BTreeMap<String, Device>>,
    entities: RwLock<BTreeMap<String, Entity>>,
    bridge_configs: RwLock<BTreeMap<String, BridgeConfigRecord>>,
    automation_runs: RwLock<Vec<AutomationRun>>,
    api_tokens: RwLock<Vec<(ApiTokenRecord, String)>>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self {
            history: RwLock::new(Vec::new()),
            energy_samples: RwLock::new(Vec::new()),
            dashboards: RwLock::new(BTreeMap::new()),
            areas: RwLock::new(BTreeMap::new()),
            devices: RwLock::new(BTreeMap::new()),
            entities: RwLock::new(BTreeMap::new()),
            bridge_configs: RwLock::new(BTreeMap::new()),
            automation_runs: RwLock::new(Vec::new()),
            api_tokens: RwLock::new(Vec::new()),
        }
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
        let now = Utc::now();
        let lookback = Duration::hours(range.hours());
        let cutoff = now - lookback;
        let prev_cutoff = cutoff - lookback;

        let home_entity_id = {
            let entities = self.entities.read().await;
            entities
                .values()
                .find(|e| e.attributes.get("energy_role").and_then(|v| v.as_str()) == Some("home"))
                .map_or_else(|| "sensor.home_power".to_string(), |e| e.id.clone())
        };

        let hist = self.history.read().await;
        let mut series_pts: Vec<(DateTime<Utc>, f64)> = hist
            .iter()
            .filter(|p| p.entity_id == home_entity_id && p.recorded_at >= cutoff)
            .filter_map(|p| p.numeric_value.map(|v| (p.recorded_at, v)))
            .collect();
        series_pts.sort_by_key(|(ts, _)| *ts);

        let mut prev_pts: Vec<(DateTime<Utc>, f64)> = hist
            .iter()
            .filter(|p| {
                p.entity_id == home_entity_id
                    && p.recorded_at >= prev_cutoff
                    && p.recorded_at < cutoff
            })
            .filter_map(|p| p.numeric_value.map(|v| (p.recorded_at, v)))
            .collect();
        prev_pts.sort_by_key(|(ts, _)| *ts);
        drop(hist);

        if series_pts.is_empty() {
            let samples = self.energy_samples.read().await;
            series_pts = samples
                .iter()
                .filter(|s| s.recorded_at >= cutoff)
                .map(|s| (s.recorded_at, s.home_w))
                .collect();
            series_pts.sort_by_key(|(ts, _)| *ts);
            prev_pts = samples
                .iter()
                .filter(|s| s.recorded_at >= prev_cutoff && s.recorded_at < cutoff)
                .map(|s| (s.recorded_at, s.home_w))
                .collect();
            prev_pts.sort_by_key(|(ts, _)| *ts);
        }

        let mut labels = Vec::with_capacity(series_pts.len());
        let mut current_w = Vec::with_capacity(series_pts.len());
        let mut yesterday_w = Vec::with_capacity(series_pts.len());

        let fmt = match range {
            HistoryRange::Day7 | HistoryRange::Day30 => "%m-%d %H:%M",
            HistoryRange::Hour1 | HistoryRange::Hour24 => "%H:%M",
        };
        for (ts, val) in &series_pts {
            labels.push(ts.format(fmt).to_string());
            current_w.push(val.round());
            let target_prev = *ts - lookback;
            let prev = prev_pts
                .iter()
                .min_by_key(|(pt, _)| (*pt - target_prev).num_seconds().abs())
                .filter(|(pt, _)| (*pt - target_prev).num_minutes().abs() <= 30)
                .map_or(0.0, |(_, w)| w.round());
            yesterday_w.push(prev);
        }

        let today = now.date_naive();
        let mut by_hour: BTreeMap<u32, Vec<(DateTime<Utc>, f64)>> = BTreeMap::new();
        for &(ts, val) in &series_pts {
            if ts.date_naive() == today {
                by_hour.entry(ts.hour()).or_default().push((ts, val));
            }
        }
        let mut hourly_kwh = Vec::with_capacity(24);
        for h in 0..24 {
            let kwh = by_hour.get(&h).map_or(0.0, |pts| {
                let k = integrate_power_kwh(pts, now, ENERGY_MAX_GAP_SECS);
                (k * 100.0).round() / 100.0
            });
            hourly_kwh.push(HourlyBar {
                label: if h % 6 == 0 {
                    format!("{h:02}")
                } else {
                    String::new()
                },
                tip: format!("{h:02}:00"),
                value: kwh,
            });
        }

        let live_power_fallback = {
            let entities = self.entities.read().await;
            entities
                .get(&home_entity_id)
                .and_then(|e| e.numeric_value)
                .unwrap_or(0.0)
        };
        let current_power_w = current_w.last().copied().unwrap_or(live_power_fallback);
        let energy_today_kwh =
            (hourly_kwh.iter().map(|b| b.value).sum::<f64>() * 100.0).round() / 100.0;

        let cur_kwh = integrate_power_kwh(&series_pts, now, ENERGY_MAX_GAP_SECS);
        let prev_kwh = integrate_power_kwh(&prev_pts, cutoff, ENERGY_MAX_GAP_SECS);
        let energy_delta_pct = if prev_kwh > 0.01 {
            ((cur_kwh - prev_kwh) / prev_kwh * 1000.0).round() / 10.0
        } else {
            0.0
        };

        let areas = self.areas.read().await;
        let entities = self.entities.read().await;
        let mut area_totals: BTreeMap<String, f64> = BTreeMap::new();
        for e in entities.values() {
            if e.attributes.get("energy_role").is_some() {
                continue;
            }
            let watts = match (e.unit.as_deref(), e.numeric_value) {
                (Some("W"), Some(v)) if v > 0.0 => v,
                (Some("kW"), Some(v)) if v > 0.0 => v * 1000.0,
                _ => 0.0,
            };
            if watts > 0.5 {
                let label = e
                    .area_id
                    .as_deref()
                    .and_then(|id| areas.get(id).map(|a| a.name.clone()))
                    .unwrap_or_else(|| "Unassigned".to_string());
                *area_totals.entry(label).or_insert(0.0) += watts;
            }
        }
        let mut by_area: Vec<AreaBar> = area_totals
            .into_iter()
            .map(|(label, w)| AreaBar {
                label,
                value: w.round(),
                display: format!("{:.0} W", w.round()),
            })
            .collect();
        by_area.sort_by(|a, b| b.value.total_cmp(&a.value));

        Ok(PowerTelemetry {
            labels,
            current_w,
            yesterday_w,
            hourly_kwh,
            by_area,
            current_power_w,
            energy_today_kwh,
            energy_delta_pct,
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

    async fn list_devices(&self) -> anyhow::Result<Vec<Device>> {
        Ok(self.devices.read().await.values().cloned().collect())
    }

    async fn list_entities(&self) -> anyhow::Result<Vec<Entity>> {
        Ok(self.entities.read().await.values().cloned().collect())
    }

    async fn delete_device(&self, id: &str) -> anyhow::Result<bool> {
        let existed = self.devices.write().await.remove(id).is_some();
        self.entities.write().await.retain(|_, e| e.device_id != id);
        Ok(existed)
    }

    async fn delete_entity(&self, id: &str) -> anyhow::Result<bool> {
        Ok(self.entities.write().await.remove(id).is_some())
    }

    async fn list_bridge_configs(&self) -> anyhow::Result<Vec<BridgeConfigRecord>> {
        Ok(self.bridge_configs.read().await.values().cloned().collect())
    }

    async fn upsert_bridge_config(&self, rec: &BridgeConfigRecord) -> anyhow::Result<()> {
        self.bridge_configs
            .write()
            .await
            .insert(rec.id.clone(), rec.clone());
        Ok(())
    }

    async fn delete_bridge_config(&self, id: &str) -> anyhow::Result<bool> {
        Ok(self.bridge_configs.write().await.remove(id).is_some())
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

    async fn list_api_tokens(&self, subject: &str) -> anyhow::Result<Vec<ApiTokenRecord>> {
        let mut out: Vec<ApiTokenRecord> = self
            .api_tokens
            .read()
            .await
            .iter()
            .filter(|(rec, _)| rec.subject == subject)
            .map(|(rec, _)| rec.clone())
            .collect();
        out.sort_by_key(|t| std::cmp::Reverse(t.created_at));
        Ok(out)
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

    async fn revoke_api_token(&self, id: Uuid, subject: &str) -> anyhow::Result<bool> {
        let mut tokens = self.api_tokens.write().await;
        let before = tokens.len();
        tokens.retain(|(rec, _)| !(rec.id == id && rec.subject == subject));
        Ok(tokens.len() != before)
    }

    async fn verify_api_token_hash(
        &self,
        token_hash: &str,
    ) -> anyhow::Result<Option<ApiTokenRecord>> {
        let now = Utc::now();
        let mut tokens = self.api_tokens.write().await;
        Ok(tokens
            .iter_mut()
            .find(|(rec, hash)| hash == token_hash && rec.expires_at.is_none_or(|exp| exp > now))
            .map(|(rec, _)| {
                rec.last_used_at = Some(now);
                rec.clone()
            }))
    }

    async fn prune_old_history(&self, older_than: DateTime<Utc>) -> anyhow::Result<u64> {
        let mut hist = self.history.write().await;
        let before = hist.len();
        hist.retain(|p| p.recorded_at >= older_than);
        Ok((before - hist.len()) as u64)
    }

    async fn prune_old_energy_samples(&self, older_than: DateTime<Utc>) -> anyhow::Result<u64> {
        let mut samples = self.energy_samples.write().await;
        let before = samples.len();
        samples.retain(|s| s.recorded_at >= older_than);
        Ok((before - samples.len()) as u64)
    }

    async fn prune_old_automation_runs(&self, older_than: DateTime<Utc>) -> anyhow::Result<u64> {
        let mut runs = self.automation_runs.write().await;
        let before = runs.len();
        runs.retain(|r| r.executed_at >= older_than);
        Ok((before - runs.len()) as u64)
    }

    async fn record_energy_sample(&self, sample: &EnergySample) -> anyhow::Result<()> {
        let mut samples = self.energy_samples.write().await;
        samples.push(sample.clone());
        if samples.len() > 25_000 {
            let drain = samples.len() - 20_000;
            samples.drain(0..drain);
        }
        Ok(())
    }

    async fn list_energy_samples(&self, since: DateTime<Utc>) -> anyhow::Result<Vec<EnergySample>> {
        let samples = self.energy_samples.read().await;
        Ok(samples
            .iter()
            .filter(|s| s.recorded_at >= since)
            .cloned()
            .collect())
    }

    async fn query_energy_buckets(
        &self,
        range: &str,
        since: DateTime<Utc>,
        until: DateTime<Utc>,
        utc_offset_secs: i32,
    ) -> anyhow::Result<Vec<EnergyBucket>> {
        let offset = FixedOffset::east_opt(utc_offset_secs)
            .unwrap_or_else(|| FixedOffset::east_opt(0).expect("UTC"));
        let samples = self.energy_samples.read().await;
        let mut relevant: Vec<&EnergySample> = samples
            .iter()
            .filter(|s| s.recorded_at >= since && s.recorded_at <= until)
            .collect();
        relevant.sort_by_key(|s| s.recorded_at);

        let integrate_group = |group: &[&EnergySample]| -> EnergyBucket {
            let solar: Vec<_> = group.iter().map(|s| (s.recorded_at, s.solar_w)).collect();
            let home: Vec<_> = group.iter().map(|s| (s.recorded_at, s.home_w)).collect();
            let gi: Vec<_> = group
                .iter()
                .map(|s| (s.recorded_at, s.grid_import_w))
                .collect();
            let ge: Vec<_> = group
                .iter()
                .map(|s| (s.recorded_at, s.grid_export_w))
                .collect();
            let bc: Vec<_> = group
                .iter()
                .map(|s| (s.recorded_at, s.battery_charge_w))
                .collect();
            let bd: Vec<_> = group
                .iter()
                .map(|s| (s.recorded_at, s.battery_discharge_w))
                .collect();
            EnergyBucket {
                label: String::new(),
                tip: String::new(),
                solar_kwh: round2(integrate_power_kwh(&solar, until, ENERGY_MAX_GAP_SECS)),
                home_kwh: round2(integrate_power_kwh(&home, until, ENERGY_MAX_GAP_SECS)),
                grid_import_kwh: round2(integrate_power_kwh(&gi, until, ENERGY_MAX_GAP_SECS)),
                grid_export_kwh: round2(integrate_power_kwh(&ge, until, ENERGY_MAX_GAP_SECS)),
                battery_charge_kwh: round2(integrate_power_kwh(&bc, until, ENERGY_MAX_GAP_SECS)),
                battery_discharge_kwh: round2(integrate_power_kwh(&bd, until, ENERGY_MAX_GAP_SECS)),
            }
        };

        if range == "day" {
            let mut by_hour: BTreeMap<u32, Vec<&EnergySample>> = BTreeMap::new();
            for s in relevant {
                let local = s.recorded_at.with_timezone(&offset);
                by_hour.entry(local.hour()).or_default().push(s);
            }
            return Ok((0..24)
                .map(|h| {
                    let tip = format!("{h:02}:00");
                    let label = if h % 3 == 0 {
                        tip.clone()
                    } else {
                        String::new()
                    };
                    let mut bucket = by_hour
                        .get(&h)
                        .filter(|g| !g.is_empty())
                        .map_or_else(EnergyBucket::default, |g| integrate_group(g));
                    bucket.label = label;
                    bucket.tip = tip;
                    bucket
                })
                .collect());
        }

        let days: i64 = if range == "week" { 7 } else { 30 };
        let mut by_date: BTreeMap<String, Vec<&EnergySample>> = BTreeMap::new();
        for s in relevant {
            let key = s
                .recorded_at
                .with_timezone(&offset)
                .format("%Y-%m-%d")
                .to_string();
            by_date.entry(key).or_default().push(s);
        }
        let local_until = until.with_timezone(&offset);
        Ok((0..days)
            .map(|i| {
                let day = local_until - Duration::days(days - 1 - i);
                let key = day.format("%Y-%m-%d").to_string();
                let tip = day.format("%b %d").to_string();
                let label = if days <= 7 {
                    day.format("%a").to_string()
                } else if i % 5 == 0 || i == days - 1 {
                    day.format("%m-%d").to_string()
                } else {
                    String::new()
                };
                let mut bucket = by_date
                    .get(&key)
                    .filter(|g| !g.is_empty())
                    .map_or_else(EnergyBucket::default, |g| integrate_group(g));
                bucket.label = label;
                bucket.tip = tip;
                bucket
            })
            .collect())
    }

    async fn query_entity_energy_kwh(
        &self,
        entity_ids: &[String],
        since: DateTime<Utc>,
        until: DateTime<Utc>,
    ) -> anyhow::Result<BTreeMap<String, f64>> {
        let mut per_entity: BTreeMap<String, Vec<(DateTime<Utc>, f64)>> = BTreeMap::new();
        if entity_ids.is_empty() {
            return Ok(BTreeMap::new());
        }
        let hist = self.history.read().await;
        for p in hist.iter() {
            if p.recorded_at >= since
                && p.recorded_at <= until
                && entity_ids.iter().any(|id| id == &p.entity_id)
                && let Some(val) = p.numeric_value
            {
                per_entity
                    .entry(p.entity_id.clone())
                    .or_default()
                    .push((p.recorded_at, val));
            }
        }
        drop(hist);
        let mut out = BTreeMap::new();
        for (id, mut pts) in per_entity {
            pts.sort_by_key(|(ts, _)| *ts);
            out.insert(
                id,
                round2(integrate_power_kwh(&pts, until, ENERGY_MAX_GAP_SECS)),
            );
        }
        Ok(out)
    }

    async fn get_dashboard_layout(
        &self,
        subject: &str,
        dashboard_id: &str,
    ) -> anyhow::Result<Option<DashboardLayout>> {
        Ok(self
            .dashboards
            .read()
            .await
            .get(&(subject.to_string(), dashboard_id.to_string()))
            .cloned())
    }

    async fn save_dashboard_layout(
        &self,
        subject: &str,
        layout: &DashboardLayout,
    ) -> anyhow::Result<DashboardLayout> {
        self.dashboards.write().await.insert(
            (subject.to_string(), layout.dashboard_id.clone()),
            layout.clone(),
        );
        Ok(layout.clone())
    }

    async fn list_dashboard_layouts(&self, subject: &str) -> anyhow::Result<Vec<DashboardLayout>> {
        let mut out: Vec<DashboardLayout> = self
            .dashboards
            .read()
            .await
            .iter()
            .filter(|((s, _), _)| s == subject)
            .map(|(_, l)| l.clone())
            .collect();
        out.sort_by(|a, b| {
            a.position
                .cmp(&b.position)
                .then(a.dashboard_id.cmp(&b.dashboard_id))
        });
        Ok(out)
    }

    async fn delete_dashboard_layout(
        &self,
        subject: &str,
        dashboard_id: &str,
    ) -> anyhow::Result<bool> {
        Ok(self
            .dashboards
            .write()
            .await
            .remove(&(subject.to_string(), dashboard_id.to_string()))
            .is_some())
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
