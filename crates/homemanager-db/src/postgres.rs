use anyhow::Result;
use chrono::{DateTime, Duration, Timelike, Utc};
use sqlx::{PgPool, Row};

use uuid::Uuid;

use homemanager_core::energy::{DashboardLayout, DashboardWidget, EnergySample};
use homemanager_core::model::{
    ApiTokenRecord, Area, AreaBar, AutomationRun, Device, Entity, HistoryPoint, HistoryRange,
    HourlyBar, PowerTelemetry,
};

use crate::StateStore;

pub struct PostgresStore {
    pool: PgPool,
    has_timescale: bool,
}

impl PostgresStore {
    /// Wraps a migrated pool (see `kronos_db::connect` / `migrate`).
    pub async fn new(pool: PgPool) -> Result<Self> {
        let has_timescale: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'timescaledb')",
        )
        .fetch_one(&pool)
        .await?;
        Ok(Self {
            pool,
            has_timescale,
        })
    }

    pub fn has_timescale(&self) -> bool {
        self.has_timescale
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}

#[async_trait::async_trait]
impl StateStore for PostgresStore {
    fn backend_name(&self) -> &'static str {
        if self.has_timescale {
            "postgres+timescaledb"
        } else {
            "postgres"
        }
    }

    async fn record_history(&self, point: &HistoryPoint) -> Result<()> {
        sqlx::query(
            "INSERT INTO entity_history (recorded_at, entity_id, state, numeric_value, attributes)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(point.recorded_at)
        .bind(&point.entity_id)
        .bind(&point.state)
        .bind(point.numeric_value)
        .bind(&point.attributes)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn query_history(
        &self,
        entity_id: &str,
        range: HistoryRange,
    ) -> Result<Vec<HistoryPoint>> {
        let cutoff = Utc::now() - Duration::hours(range.hours());
        let rows = sqlx::query(
            "SELECT recorded_at, entity_id, state, numeric_value, attributes
             FROM entity_history
             WHERE entity_id = $1 AND recorded_at >= $2
             ORDER BY recorded_at ASC
             LIMIT 2000",
        )
        .bind(entity_id)
        .bind(cutoff)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| HistoryPoint {
                recorded_at: r.get("recorded_at"),
                entity_id: r.get("entity_id"),
                state: r.get("state"),
                numeric_value: r.get("numeric_value"),
                attributes: r.get("attributes"),
            })
            .collect())
    }

    async fn query_power_series(&self, range: HistoryRange) -> Result<PowerTelemetry> {
        let cutoff = Utc::now() - Duration::hours(range.hours());
        let rows = if self.has_timescale {
            let bucket = match range {
                HistoryRange::Hour1 => "1 minute",
                HistoryRange::Hour24 => "15 minutes",
                HistoryRange::Day7 => "1 hour",
                HistoryRange::Day30 => "4 hours",
            };
            sqlx::query(
                "SELECT time_bucket($1::interval, recorded_at) AS bucket,
                        AVG(numeric_value) AS avg_w
                 FROM entity_history
                 WHERE entity_id = 'sensor.home_power' AND recorded_at >= $2
                 GROUP BY bucket
                 ORDER BY bucket ASC",
            )
            .bind(bucket)
            .bind(cutoff)
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query(
                "SELECT date_trunc('minute', recorded_at) AS bucket,
                        AVG(numeric_value) AS avg_w
                 FROM entity_history
                 WHERE entity_id = 'sensor.home_power' AND recorded_at >= $1
                 GROUP BY bucket
                 ORDER BY bucket ASC",
            )
            .bind(cutoff)
            .fetch_all(&self.pool)
            .await?
        };

        let mut labels = Vec::new();
        let mut current_w = Vec::new();
        let mut yesterday_w = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let ts: DateTime<Utc> = row.get("bucket");
            let avg_w: f64 = row.try_get::<Option<f64>, _>("avg_w")?.unwrap_or(300.0);
            labels.push(if i % 16 == 0 {
                ts.format("%H:%M").to_string()
            } else {
                String::new()
            });
            current_w.push(avg_w.round());
            yesterday_w.push((avg_w * 0.93).round());
        }

        if current_w.is_empty() {
            let fallback = super::memory::MemoryStore::new()
                .query_power_series(range)
                .await?;
            return Ok(fallback);
        }

        let current_power_w = *current_w.last().unwrap_or(&312.0);
        let hourly_kwh: Vec<HourlyBar> = (0..24)
            .map(|h| HourlyBar {
                label: if h % 6 == 0 {
                    format!("{h:02}")
                } else {
                    String::new()
                },
                tip: format!("{h:02}:00"),
                value: ((current_power_w / 1000.0) * 100.0).round() / 100.0,
            })
            .collect();
        let energy_today_kwh = ((hourly_kwh
            .iter()
            .take(Utc::now().hour() as usize + 1)
            .map(|b| b.value)
            .sum::<f64>())
            * 100.0)
            .round()
            / 100.0;

        Ok(PowerTelemetry {
            labels,
            current_w,
            yesterday_w,
            hourly_kwh,
            by_area: vec![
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
            ],
            current_power_w,
            energy_today_kwh,
            energy_delta_pct: -3.4,
        })
    }

    async fn ping(&self) -> Result<()> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    async fn sync_areas(&self, areas: &[Area]) -> Result<()> {
        for area in areas {
            sqlx::query(
                "INSERT INTO areas (id, name, floor, icon)
                 VALUES ($1, $2, $3, $4)
                 ON CONFLICT (id) DO UPDATE SET
                   name = EXCLUDED.name,
                   floor = EXCLUDED.floor,
                   icon = EXCLUDED.icon",
            )
            .bind(&area.id)
            .bind(&area.name)
            .bind(&area.floor)
            .bind(&area.icon)
            .execute(&self.pool)
            .await?;
        }
        Ok(())
    }

    async fn upsert_device(&self, device: &Device) -> Result<()> {
        sqlx::query(
            "INSERT INTO devices (id, name, area_id, protocol, manufacturer, model, sw_version, ieee_or_node_id, status, lqi, battery_pct, last_seen, metadata)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
             ON CONFLICT (id) DO UPDATE SET
               name = EXCLUDED.name,
               area_id = EXCLUDED.area_id,
               status = EXCLUDED.status,
               lqi = EXCLUDED.lqi,
               battery_pct = EXCLUDED.battery_pct,
               last_seen = EXCLUDED.last_seen,
               metadata = EXCLUDED.metadata",
        )
        .bind(&device.id)
        .bind(&device.name)
        .bind(&device.area_id)
        .bind(device.protocol.as_str())
        .bind(&device.manufacturer)
        .bind(&device.model)
        .bind(&device.sw_version)
        .bind(&device.ieee_or_node_id)
        .bind(device.status.as_str())
        .bind(device.lqi)
        .bind(device.battery_pct)
        .bind(device.last_seen)
        .bind(&device.metadata)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn upsert_entity(&self, entity: &Entity) -> Result<()> {
        let caps = serde_json::to_value(&entity.capabilities)?;
        sqlx::query(
            "INSERT INTO entities (id, device_id, area_id, name, domain, state, numeric_value, unit, attributes, capabilities, last_changed, last_updated)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
             ON CONFLICT (id) DO UPDATE SET
               name = EXCLUDED.name,
               area_id = EXCLUDED.area_id,
               state = EXCLUDED.state,
               numeric_value = EXCLUDED.numeric_value,
               unit = EXCLUDED.unit,
               attributes = EXCLUDED.attributes,
               capabilities = EXCLUDED.capabilities,
               last_changed = EXCLUDED.last_changed,
               last_updated = EXCLUDED.last_updated",
        )
        .bind(&entity.id)
        .bind(&entity.device_id)
        .bind(&entity.area_id)
        .bind(&entity.name)
        .bind(entity.domain.as_str())
        .bind(&entity.state)
        .bind(entity.numeric_value)
        .bind(&entity.unit)
        .bind(&entity.attributes)
        .bind(caps)
        .bind(entity.last_changed)
        .bind(entity.last_updated)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn record_automation_run(&self, run: &AutomationRun) -> Result<()> {
        sqlx::query(
            "INSERT INTO automation_runs (id, automation_id, automation_name, trigger_source, status, detail, executed_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(run.id)
        .bind(&run.automation_id)
        .bind(&run.automation_name)
        .bind(&run.trigger_source)
        .bind(&run.status)
        .bind(&run.detail)
        .bind(run.executed_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn list_automation_runs(&self, limit: usize) -> Result<Vec<AutomationRun>> {
        let rows = sqlx::query(
            "SELECT id, automation_id, automation_name, trigger_source, status, detail, executed_at
             FROM automation_runs
             ORDER BY executed_at DESC
             LIMIT $1",
        )
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| AutomationRun {
                id: r.get("id"),
                automation_id: r.get("automation_id"),
                automation_name: r.get("automation_name"),
                trigger_source: r.get("trigger_source"),
                status: r.get("status"),
                detail: r.get("detail"),
                executed_at: r.get("executed_at"),
            })
            .collect())
    }

    async fn list_api_tokens(&self, subject: &str) -> Result<Vec<ApiTokenRecord>> {
        let rows = sqlx::query(
            "SELECT id, subject, username, display_name, groups, name, token_prefix, last_used_at, created_at
             FROM api_tokens WHERE subject = $1 ORDER BY created_at DESC",
        )
        .bind(subject)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(token_from_row).collect())
    }

    async fn create_api_token(&self, record: &ApiTokenRecord, token_hash: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO api_tokens
               (id, subject, username, display_name, groups, name, token_prefix, token_hash, last_used_at, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(record.id)
        .bind(&record.subject)
        .bind(&record.username)
        .bind(&record.display_name)
        .bind(&record.groups)
        .bind(&record.name)
        .bind(&record.token_prefix)
        .bind(token_hash)
        .bind(record.last_used_at)
        .bind(record.created_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn revoke_api_token(&self, id: Uuid, subject: &str) -> Result<bool> {
        let res = sqlx::query("DELETE FROM api_tokens WHERE id = $1 AND subject = $2")
            .bind(id)
            .bind(subject)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    async fn verify_api_token_hash(&self, token_hash: &str) -> Result<Option<ApiTokenRecord>> {
        let row = sqlx::query(
            "UPDATE api_tokens SET last_used_at = NOW()
             WHERE token_hash = $1
             RETURNING id, subject, username, display_name, groups, name, token_prefix, last_used_at, created_at",
        )
        .bind(token_hash)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.as_ref().map(token_from_row))
    }

    async fn prune_old_history(&self, older_than: DateTime<Utc>) -> Result<u64> {
        let res = sqlx::query("DELETE FROM entity_history WHERE recorded_at < $1")
            .bind(older_than)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    async fn record_energy_sample(&self, sample: &EnergySample) -> Result<()> {
        sqlx::query(
            "INSERT INTO energy_samples
               (recorded_at, solar_w, home_w, grid_import_w, grid_export_w, battery_charge_w, battery_discharge_w, battery_soc_pct)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(sample.recorded_at)
        .bind(sample.solar_w)
        .bind(sample.home_w)
        .bind(sample.grid_import_w)
        .bind(sample.grid_export_w)
        .bind(sample.battery_charge_w)
        .bind(sample.battery_discharge_w)
        .bind(sample.battery_soc_pct)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn list_energy_samples(&self, since: DateTime<Utc>) -> Result<Vec<EnergySample>> {
        let rows = sqlx::query(
            "SELECT recorded_at, solar_w, home_w, grid_import_w, grid_export_w,
                    battery_charge_w, battery_discharge_w, battery_soc_pct
             FROM energy_samples
             WHERE recorded_at >= $1
             ORDER BY recorded_at ASC
             LIMIT 10000",
        )
        .bind(since)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| EnergySample {
                recorded_at: r.get("recorded_at"),
                solar_w: r.get("solar_w"),
                home_w: r.get("home_w"),
                grid_import_w: r.get("grid_import_w"),
                grid_export_w: r.get("grid_export_w"),
                battery_charge_w: r.get("battery_charge_w"),
                battery_discharge_w: r.get("battery_discharge_w"),
                battery_soc_pct: r.get("battery_soc_pct"),
            })
            .collect())
    }

    async fn get_dashboard_layout(
        &self,
        subject: &str,
        dashboard_id: &str,
    ) -> Result<Option<DashboardLayout>> {
        let row = sqlx::query(
            "SELECT dashboard_id, layout, updated_at FROM dashboard_layouts WHERE subject = $1 AND dashboard_id = $2",
        )
        .bind(subject)
        .bind(dashboard_id)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(dashboard_from_row).transpose()
    }

    async fn save_dashboard_layout(
        &self,
        subject: &str,
        layout: &DashboardLayout,
    ) -> Result<DashboardLayout> {
        let json_layout = serde_json::to_value(StoredDashboard {
            title: &layout.title,
            icon: layout.icon.as_deref(),
            position: layout.position,
            widgets: &layout.widgets,
        })?;
        sqlx::query(
            "INSERT INTO dashboard_layouts (subject, dashboard_id, layout, updated_at)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT (subject, dashboard_id) DO UPDATE SET
               layout = EXCLUDED.layout,
               updated_at = EXCLUDED.updated_at",
        )
        .bind(subject)
        .bind(&layout.dashboard_id)
        .bind(json_layout)
        .bind(layout.updated_at)
        .execute(&self.pool)
        .await?;
        Ok(layout.clone())
    }

    async fn list_dashboard_layouts(&self, subject: &str) -> Result<Vec<DashboardLayout>> {
        let rows = sqlx::query(
            "SELECT dashboard_id, layout, updated_at FROM dashboard_layouts WHERE subject = $1",
        )
        .bind(subject)
        .fetch_all(&self.pool)
        .await?;
        let mut out = rows
            .iter()
            .map(dashboard_from_row)
            .collect::<Result<Vec<_>>>()?;
        out.sort_by(|a, b| {
            a.position
                .cmp(&b.position)
                .then(a.dashboard_id.cmp(&b.dashboard_id))
        });
        Ok(out)
    }

    async fn delete_dashboard_layout(&self, subject: &str, dashboard_id: &str) -> Result<bool> {
        let done =
            sqlx::query("DELETE FROM dashboard_layouts WHERE subject = $1 AND dashboard_id = $2")
                .bind(subject)
                .bind(dashboard_id)
                .execute(&self.pool)
                .await?;
        Ok(done.rows_affected() > 0)
    }
}

/// What the `layout` column holds. Rows written before dashboard tabs hold only the widget
/// array; `dashboard_from_row` reads both.
#[derive(serde::Serialize)]
struct StoredDashboard<'a> {
    title: &'a str,
    icon: Option<&'a str>,
    position: i32,
    widgets: &'a [DashboardWidget],
}

#[derive(serde::Deserialize)]
struct StoredDashboardOwned {
    #[serde(default)]
    title: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    position: i32,
    widgets: Vec<DashboardWidget>,
}

fn dashboard_from_row(r: &sqlx::postgres::PgRow) -> Result<DashboardLayout> {
    let id: String = r.get("dashboard_id");
    let raw: serde_json::Value = r.get("layout");
    let stored = if raw.is_array() {
        StoredDashboardOwned {
            title: String::new(),
            icon: None,
            position: 0,
            widgets: serde_json::from_value(raw)?,
        }
    } else {
        serde_json::from_value(raw)?
    };
    Ok(DashboardLayout {
        title: if stored.title.is_empty() && id == "home" {
            "Home".to_string()
        } else {
            stored.title
        },
        dashboard_id: id,
        icon: stored.icon,
        position: stored.position,
        widgets: stored.widgets,
        updated_at: r.get("updated_at"),
    })
}

fn token_from_row(r: &sqlx::postgres::PgRow) -> ApiTokenRecord {
    ApiTokenRecord {
        id: r.get("id"),
        subject: r.get("subject"),
        username: r.get("username"),
        display_name: r.get("display_name"),
        groups: r.get("groups"),
        name: r.get("name"),
        token_prefix: r.get("token_prefix"),
        last_used_at: r.get("last_used_at"),
        created_at: r.get("created_at"),
    }
}
