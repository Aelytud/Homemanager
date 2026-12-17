pub mod memory;
pub mod postgres;
pub mod rbac;
mod tokens;

pub use rbac::PostgresRbacStore;
pub use tokens::StoreTokenVerifier;

use std::collections::BTreeMap;

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use homemanager_core::energy::{DashboardLayout, EnergyBucket, EnergySample};
use homemanager_core::model::{
    ApiTokenRecord, Area, AutomationRun, BridgeConfigRecord, Device, Entity, HistoryPoint,
    HistoryRange, PowerTelemetry,
};

pub const ENERGY_MAX_GAP_SECS: f64 = 900.0;
pub const ENERGY_TRAILING_SAMPLE_SECS: f64 = 60.0;

/// Align time-ordered series without scanning every prior reading for each point. Keep the earliest sample on
/// whole-second ties, including duplicate readings from the same sensor.
fn previous_watts(
    current: &[(DateTime<Utc>, f64)],
    previous: &[(DateTime<Utc>, f64)],
    lookback: Duration,
) -> Vec<f64> {
    let mut split = 0;
    let mut values = Vec::with_capacity(current.len());
    for &(timestamp, _) in current {
        let target = timestamp - lookback;
        while split < previous.len() && previous[split].0 < target {
            split += 1;
        }
        // The closest timestamp is immediately before or after the split.
        let distance = |i: usize| (previous[i].0 - target).num_seconds().abs();
        let Some(best) = (split.saturating_sub(1)..previous.len().min(split + 1))
            .map(distance)
            .min()
        else {
            values.push(0.0);
            continue;
        };
        values.push(if best / 60 <= 30 {
            // Subsecond samples can tie again as the target moves forward.
            let first =
                previous[..split].partition_point(|(ts, _)| (target - *ts).num_seconds() > best);
            previous[first].1.round()
        } else {
            0.0
        });
    }
    values
}

/// Trapezoidal time-weighted energy integration in kWh, bounding gaps between readings to
/// `max_gap_secs` so sparse telemetry never inflates into full-day averages.
pub fn integrate_power_kwh(
    points: &[(DateTime<Utc>, f64)],
    until: DateTime<Utc>,
    max_gap_secs: f64,
) -> f64 {
    if points.is_empty() {
        return 0.0;
    }
    let mut kwh = 0.0;
    for i in 0..points.len() {
        let (t0, w0) = points[i];
        let w0 = w0.max(0.0);
        if let Some(&(t1, w1)) = points.get(i + 1) {
            let dt = ((t1 - t0).num_milliseconds() as f64 / 1000.0).clamp(0.0, max_gap_secs);
            kwh += f64::midpoint(w0, w1.max(0.0)) * (dt / 3_600_000.0);
        } else {
            let dt = ((until - t0).num_milliseconds() as f64 / 1000.0)
                .clamp(0.0, ENERGY_TRAILING_SAMPLE_SECS);
            kwh += w0 * (dt / 3_600_000.0);
        }
    }
    kwh
}

#[async_trait::async_trait]
pub trait StateStore: Send + Sync {
    fn backend_name(&self) -> &'static str;

    async fn ping(&self) -> Result<()>;
    async fn sync_areas(&self, areas: &[Area]) -> Result<()>;

    async fn record_history(&self, point: &HistoryPoint) -> Result<()>;
    async fn query_history(
        &self,
        entity_id: &str,
        range: HistoryRange,
    ) -> Result<Vec<HistoryPoint>>;
    async fn query_power_series(&self, range: HistoryRange) -> Result<PowerTelemetry>;

    async fn upsert_device(&self, device: &Device) -> Result<()>;
    async fn upsert_entity(&self, entity: &Entity) -> Result<()>;
    async fn list_devices(&self) -> Result<Vec<Device>>;
    async fn list_entities(&self) -> Result<Vec<Entity>>;
    async fn delete_device(&self, id: &str) -> Result<bool>;
    async fn delete_entity(&self, id: &str) -> Result<bool>;

    async fn list_bridge_configs(&self) -> Result<Vec<BridgeConfigRecord>>;
    async fn upsert_bridge_config(&self, rec: &BridgeConfigRecord) -> Result<()>;
    async fn delete_bridge_config(&self, id: &str) -> Result<bool>;

    async fn record_automation_run(&self, run: &AutomationRun) -> Result<()>;
    async fn list_automation_runs(&self, limit: usize) -> Result<Vec<AutomationRun>>;

    /// Tokens of the principal `subject`, newest first.
    async fn list_api_tokens(&self, subject: &str) -> Result<Vec<ApiTokenRecord>>;
    async fn create_api_token(&self, record: &ApiTokenRecord, token_hash: &str) -> Result<()>;
    /// Deletes token `id` if it belongs to `subject`.
    async fn revoke_api_token(&self, id: Uuid, subject: &str) -> Result<bool>;
    /// Looks a token up by hash and records its use.
    async fn verify_api_token_hash(&self, token_hash: &str) -> Result<Option<ApiTokenRecord>>;

    async fn prune_old_history(&self, older_than: DateTime<Utc>) -> Result<u64>;
    async fn prune_old_energy_samples(&self, older_than: DateTime<Utc>) -> Result<u64>;
    async fn prune_old_automation_runs(&self, older_than: DateTime<Utc>) -> Result<u64>;

    async fn record_energy_sample(&self, sample: &EnergySample) -> Result<()>;
    async fn list_energy_samples(&self, since: DateTime<Utc>) -> Result<Vec<EnergySample>>;
    async fn query_energy_buckets(
        &self,
        range: &str,
        since: DateTime<Utc>,
        until: DateTime<Utc>,
        utc_offset_secs: i32,
    ) -> Result<Vec<EnergyBucket>>;
    async fn query_entity_energy_kwh(
        &self,
        entity_ids: &[String],
        since: DateTime<Utc>,
        until: DateTime<Utc>,
    ) -> Result<BTreeMap<String, f64>>;

    async fn get_dashboard_layout(
        &self,
        subject: &str,
        dashboard_id: &str,
    ) -> Result<Option<DashboardLayout>>;
    async fn save_dashboard_layout(
        &self,
        subject: &str,
        layout: &DashboardLayout,
    ) -> Result<DashboardLayout>;
    /// Every saved dashboard of `subject`, in tab order.
    async fn list_dashboard_layouts(&self, subject: &str) -> Result<Vec<DashboardLayout>>;
    /// Removes one dashboard; false when it did not exist.
    async fn delete_dashboard_layout(&self, subject: &str, dashboard_id: &str) -> Result<bool>;
}

pub async fn prune_retention(store: &dyn StateStore, retention_days: u32) -> Result<()> {
    let cutoff = Utc::now() - Duration::days(i64::from(retention_days.max(1)));
    store.prune_old_history(cutoff).await?;
    store.prune_old_energy_samples(cutoff).await?;
    store.prune_old_automation_runs(cutoff).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use serde_json::json;
    use uuid::Uuid;

    use homemanager_core::model::{ApiTokenRecord, HistoryPoint, HistoryRange};

    use crate::StateStore;
    use crate::memory::MemoryStore;

    #[test]
    fn previous_power_matches_reference_for_gaps_and_ties() {
        use chrono::Duration;
        let base = Utc::now();
        let period = Duration::days(30);
        let previous = [0, 0, 120, 990, 60_000, 120_000, 9_000_000]
            .into_iter()
            .enumerate()
            .map(|(i, ms)| (base + Duration::milliseconds(ms), i as f64 + 1.7))
            .collect::<Vec<_>>();
        let current = [
            -2_000_000, -1_859_000, -1, 0, 1000, 1999, 30_000, 60_000, 90_000, 120_000, 1_980_000,
            9_001_000, 12_000_000,
        ]
        .map(|ms| (base + period + Duration::milliseconds(ms), 0.0));
        for samples in [&previous[..], &previous[..0], &previous[..1]] {
            let expected = current.map(|(ts, _)| {
                let target = ts - period;
                samples
                    .iter()
                    .min_by_key(|(pt, _)| (*pt - target).num_seconds().abs())
                    .filter(|(pt, _)| (*pt - target).num_minutes().abs() <= 30)
                    .map_or(0.0, |(_, w)| w.round())
            });
            assert_eq!(super::previous_watts(&current, samples, period), expected);
        }
    }

    #[tokio::test]
    async fn memory_store_queries_power_and_tokens() {
        let store = MemoryStore::new();
        let telemetry = store
            .query_power_series(HistoryRange::Hour24)
            .await
            .unwrap();
        assert_eq!(telemetry.current_w, [] as [f64; 0]);
        assert_eq!(telemetry.hourly_kwh.len(), 24);
        assert_eq!(telemetry.current_power_w, 0.0);

        store
            .record_history(&HistoryPoint {
                recorded_at: Utc::now(),
                entity_id: "sensor.custom".into(),
                state: "42".into(),
                numeric_value: Some(42.0),
                attributes: json!({}),
            })
            .await
            .unwrap();
        let pts = store
            .query_history("sensor.custom", HistoryRange::Hour1)
            .await
            .unwrap();
        assert_eq!(pts.len(), 1);

        let tok_id = Uuid::new_v4();
        store
            .create_api_token(
                &ApiTokenRecord {
                    id: tok_id,
                    subject: "local:elia".into(),
                    username: "elia".into(),
                    display_name: None,
                    groups: vec!["admins".into()],
                    name: "cli".into(),
                    token_prefix: "kt_1234".into(),
                    scopes: None,
                    expires_at: None,
                    last_used_at: None,
                    created_at: Utc::now(),
                },
                "deadbeef",
            )
            .await
            .unwrap();

        let found = store.verify_api_token_hash("deadbeef").await.unwrap();
        assert_eq!(found.unwrap().username, "elia");
        assert!(!store.revoke_api_token(tok_id, "local:other").await.unwrap());
        assert!(store.revoke_api_token(tok_id, "local:elia").await.unwrap());
        assert!(
            store
                .verify_api_token_hash("deadbeef")
                .await
                .unwrap()
                .is_none()
        );
    }
}
