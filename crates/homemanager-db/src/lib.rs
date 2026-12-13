pub mod memory;
pub mod postgres;
pub mod rbac;
mod tokens;

pub use rbac::PostgresRbacStore;
pub use tokens::StoreTokenVerifier;

use anyhow::Result;
use chrono::{DateTime, Utc};
use uuid::Uuid;

use homemanager_core::energy::{DashboardLayout, EnergySample};
use homemanager_core::model::{
    ApiTokenRecord, Area, AutomationRun, Device, Entity, HistoryPoint, HistoryRange, PowerTelemetry,
};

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

    async fn record_energy_sample(&self, sample: &EnergySample) -> Result<()>;
    async fn list_energy_samples(&self, since: DateTime<Utc>) -> Result<Vec<EnergySample>>;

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

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use serde_json::json;
    use uuid::Uuid;

    use homemanager_core::model::{ApiTokenRecord, HistoryPoint, HistoryRange};

    use crate::StateStore;
    use crate::memory::MemoryStore;

    #[tokio::test]
    async fn memory_store_queries_power_and_tokens() {
        let store = MemoryStore::new();
        let telemetry = store
            .query_power_series(HistoryRange::Hour24)
            .await
            .unwrap();
        assert_ne!(telemetry.current_w, [] as [f64; 0]);
        assert_eq!(telemetry.hourly_kwh.len(), 24);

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
