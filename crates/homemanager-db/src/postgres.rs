use std::collections::BTreeMap;

use anyhow::Result;
use chrono::{DateTime, Duration, FixedOffset, Timelike, Utc};
use homemanager_core::energy::{DashboardLayout, DashboardWidget, EnergyBucket, EnergySample};
use homemanager_core::model::{
    ApiTokenRecord, Area, AreaBar, AutomationRun, BridgeConfigRecord, Device, DeviceStatus, Domain,
    Entity, HistoryPoint, HistoryRange, HourlyBar, PowerTelemetry, Protocol,
};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{ENERGY_MAX_GAP_SECS, StateStore, integrate_power_kwh};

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
            "SELECT recorded_at, entity_id, state, numeric_value, attributes FROM (
               SELECT recorded_at, entity_id, state, numeric_value, attributes
               FROM entity_history
               WHERE entity_id = $1 AND recorded_at >= $2
               ORDER BY recorded_at DESC
               LIMIT 2000
             ) sub
             ORDER BY recorded_at ASC",
        )
        .bind(entity_id)
        .bind(cutoff)
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter()
            .map(|r| {
                Ok(HistoryPoint {
                    recorded_at: r.try_get("recorded_at")?,
                    entity_id: r.try_get("entity_id")?,
                    state: r.try_get("state")?,
                    numeric_value: r.try_get("numeric_value")?,
                    attributes: r.try_get("attributes")?,
                })
            })
            .collect()
    }

    async fn query_power_series(&self, range: HistoryRange) -> Result<PowerTelemetry> {
        let now = Utc::now();
        let lookback = Duration::hours(range.hours());
        let cutoff = now - lookback;
        let prev_cutoff = cutoff - lookback;
        let bucket = match range {
            HistoryRange::Hour1 => "1 minute",
            HistoryRange::Hour24 => "15 minutes",
            HistoryRange::Day7 => "1 hour",
            HistoryRange::Day30 => "4 hours",
        };

        let home_entity_id: String = sqlx::query_scalar(
            "SELECT id FROM entities WHERE attributes->>'energy_role' = 'home' LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await?
        .unwrap_or_else(|| "sensor.home_power".to_string());

        let mut cur_pts: Vec<(DateTime<Utc>, f64)> = if self.has_timescale {
            let rows = sqlx::query(
                "SELECT time_bucket($1::interval, recorded_at) AS bucket,
                        AVG(numeric_value) AS avg_w
                 FROM entity_history
                 WHERE entity_id = $2
                   AND recorded_at >= $3 AND recorded_at <= $4
                   AND numeric_value IS NOT NULL
                 GROUP BY bucket
                 ORDER BY bucket ASC",
            )
            .bind(bucket)
            .bind(&home_entity_id)
            .bind(cutoff)
            .bind(now)
            .fetch_all(&self.pool)
            .await?;
            rows.into_iter()
                .filter_map(|r| {
                    let ts: DateTime<Utc> = r.try_get("bucket").ok()?;
                    let avg: Option<f64> = r.try_get("avg_w").ok()?;
                    avg.map(|v| (ts, v))
                })
                .collect()
        } else {
            let rows = sqlx::query(
                "SELECT date_trunc('minute', recorded_at) AS bucket,
                        AVG(numeric_value) AS avg_w
                 FROM entity_history
                 WHERE entity_id = $1
                   AND recorded_at >= $2 AND recorded_at <= $3
                   AND numeric_value IS NOT NULL
                 GROUP BY bucket
                 ORDER BY bucket ASC",
            )
            .bind(&home_entity_id)
            .bind(cutoff)
            .bind(now)
            .fetch_all(&self.pool)
            .await?;
            rows.into_iter()
                .filter_map(|r| {
                    let ts: DateTime<Utc> = r.try_get("bucket").ok()?;
                    let avg: Option<f64> = r.try_get("avg_w").ok()?;
                    avg.map(|v| (ts, v))
                })
                .collect()
        };

        let mut prev_pts: Vec<(DateTime<Utc>, f64)> = {
            let rows = sqlx::query(
                "SELECT date_trunc('minute', recorded_at) AS bucket,
                        AVG(numeric_value) AS avg_w
                 FROM entity_history
                 WHERE entity_id = $1
                   AND recorded_at >= $2 AND recorded_at < $3
                   AND numeric_value IS NOT NULL
                 GROUP BY bucket
                 ORDER BY bucket ASC",
            )
            .bind(&home_entity_id)
            .bind(prev_cutoff)
            .bind(cutoff)
            .fetch_all(&self.pool)
            .await?;
            rows.into_iter()
                .filter_map(|r| {
                    let ts: DateTime<Utc> = r.try_get("bucket").ok()?;
                    let avg: Option<f64> = r.try_get("avg_w").ok()?;
                    avg.map(|v| (ts, v))
                })
                .collect()
        };

        // Fall back to persisted energy_samples when entity_history has no sensor.home_power rows.
        if cur_pts.is_empty() {
            let cur_rows = sqlx::query(
                "SELECT recorded_at, home_w FROM energy_samples
                 WHERE recorded_at >= $1 AND recorded_at <= $2
                 ORDER BY recorded_at ASC",
            )
            .bind(cutoff)
            .bind(now)
            .fetch_all(&self.pool)
            .await?;
            cur_pts = cur_rows
                .into_iter()
                .filter_map(|r| {
                    let ts: DateTime<Utc> = r.try_get("recorded_at").ok()?;
                    let w: f64 = r.try_get("home_w").ok()?;
                    Some((ts, w))
                })
                .collect();

            if prev_pts.is_empty() {
                let prev_rows = sqlx::query(
                    "SELECT recorded_at, home_w FROM energy_samples
                     WHERE recorded_at >= $1 AND recorded_at < $2
                     ORDER BY recorded_at ASC",
                )
                .bind(prev_cutoff)
                .bind(cutoff)
                .fetch_all(&self.pool)
                .await?;
                prev_pts = prev_rows
                    .into_iter()
                    .filter_map(|r| {
                        let ts: DateTime<Utc> = r.try_get("recorded_at").ok()?;
                        let w: f64 = r.try_get("home_w").ok()?;
                        Some((ts, w))
                    })
                    .collect();
            }
        }

        let mut labels = Vec::with_capacity(cur_pts.len());
        let mut current_w = Vec::with_capacity(cur_pts.len());
        let mut yesterday_w = Vec::with_capacity(cur_pts.len());
        let fmt = match range {
            HistoryRange::Day7 | HistoryRange::Day30 => "%m-%d %H:%M",
            HistoryRange::Hour1 | HistoryRange::Hour24 => "%H:%M",
        };
        for &(ts, val) in &cur_pts {
            labels.push(ts.format(fmt).to_string());
            current_w.push(val.round());
            let target_prev = ts - lookback;
            let prev = prev_pts
                .iter()
                .min_by_key(|(pt, _)| (*pt - target_prev).num_seconds().abs())
                .filter(|(pt, _)| (*pt - target_prev).num_minutes().abs() <= 30)
                .map_or(0.0, |(_, w)| w.round());
            yesterday_w.push(prev);
        }

        let today = now.date_naive();
        let today_start = today
            .and_hms_opt(0, 0, 0)
            .map_or(now, |naive| naive.and_utc());
        let today_rows = sqlx::query(
            "SELECT recorded_at, numeric_value FROM entity_history
             WHERE entity_id = $1
               AND recorded_at >= $2 AND recorded_at <= $3
               AND numeric_value IS NOT NULL
             ORDER BY recorded_at ASC",
        )
        .bind(&home_entity_id)
        .bind(today_start)
        .bind(now)
        .fetch_all(&self.pool)
        .await?;
        let mut today_pts: Vec<(DateTime<Utc>, f64)> = today_rows
            .into_iter()
            .filter_map(|r| {
                Some((
                    r.try_get::<DateTime<Utc>, _>("recorded_at").ok()?,
                    r.try_get::<Option<f64>, _>("numeric_value").ok()??,
                ))
            })
            .collect();
        if today_pts.is_empty() {
            let es_rows = sqlx::query(
                "SELECT recorded_at, home_w FROM energy_samples
                 WHERE recorded_at >= $1 AND recorded_at <= $2
                 ORDER BY recorded_at ASC",
            )
            .bind(today_start)
            .bind(now)
            .fetch_all(&self.pool)
            .await?;
            today_pts = es_rows
                .into_iter()
                .filter_map(|r| Some((r.try_get("recorded_at").ok()?, r.try_get("home_w").ok()?)))
                .collect();
        }
        let mut by_hour: BTreeMap<u32, Vec<(DateTime<Utc>, f64)>> = BTreeMap::new();
        for (ts, w) in today_pts {
            by_hour.entry(ts.hour()).or_default().push((ts, w));
        }
        let hourly_kwh: Vec<HourlyBar> = (0..24)
            .map(|h| {
                let kwh = by_hour.get(&h).map_or(0.0, |pts| {
                    round2(integrate_power_kwh(pts, now, ENERGY_MAX_GAP_SECS))
                });
                HourlyBar {
                    label: if h % 6 == 0 {
                        format!("{h:02}")
                    } else {
                        String::new()
                    },
                    tip: format!("{h:02}:00"),
                    value: kwh,
                }
            })
            .collect();

        let live_home_w: Option<f64> = sqlx::query_scalar(
            "SELECT numeric_value FROM entity_history
             WHERE entity_id = $1 AND numeric_value IS NOT NULL
             ORDER BY recorded_at DESC LIMIT 1",
        )
        .bind(&home_entity_id)
        .fetch_optional(&self.pool)
        .await?
        .flatten();
        let current_power_w = current_w.last().copied().or(live_home_w).unwrap_or(0.0);
        let energy_today_kwh = round2(hourly_kwh.iter().map(|b| b.value).sum());

        let cur_kwh = integrate_power_kwh(&cur_pts, now, ENERGY_MAX_GAP_SECS);
        let prev_kwh = integrate_power_kwh(&prev_pts, cutoff, ENERGY_MAX_GAP_SECS);
        let energy_delta_pct = if prev_kwh > 0.01 {
            ((cur_kwh - prev_kwh) / prev_kwh * 1000.0).round() / 10.0
        } else {
            0.0
        };

        let area_rows = sqlx::query(
            "SELECT COALESCE(a.name, 'Unassigned') AS area_name,
                    SUM(CASE WHEN e.unit = 'kW' THEN e.numeric_value * 1000.0 ELSE e.numeric_value END) AS total_w
             FROM entities e
             LEFT JOIN areas a ON e.area_id = a.id
             WHERE e.unit IN ('W', 'kW')
               AND e.numeric_value IS NOT NULL
               AND e.numeric_value > 0
               AND (e.attributes->>'energy_role') IS NULL
             GROUP BY area_name
             ORDER BY total_w DESC",
        )
        .fetch_all(&self.pool)
        .await?;
        let by_area: Vec<AreaBar> = area_rows
            .into_iter()
            .filter_map(|r| {
                let label: String = r.try_get("area_name").ok()?;
                let w: f64 = r.try_get("total_w").ok()?;
                if w > 0.5 {
                    Some(AreaBar {
                        label,
                        value: w.round(),
                        display: format!("{:.0} W", w.round()),
                    })
                } else {
                    None
                }
            })
            .collect();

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

    async fn ping(&self) -> Result<()> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    async fn sync_areas(&self, areas: &[Area]) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        let ids: Vec<&str> = areas.iter().map(|a| a.id.as_str()).collect();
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
            .execute(&mut *tx)
            .await?;
        }
        if ids.is_empty() {
            sqlx::query("DELETE FROM areas").execute(&mut *tx).await?;
        } else {
            sqlx::query("DELETE FROM areas WHERE NOT (id = ANY($1))")
                .bind(&ids)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn upsert_device(&self, device: &Device) -> Result<()> {
        sqlx::query(
            "INSERT INTO devices (id, name, area_id, protocol, bridge_id, manufacturer, model, sw_version, ieee_or_node_id, status, lqi, battery_pct, last_seen, metadata)
             VALUES (
               $1, $2,
               CASE WHEN $3::text IS NOT NULL AND EXISTS (SELECT 1 FROM areas WHERE id = $3::text) THEN $3::text ELSE NULL END,
               $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14
             )
             ON CONFLICT (id) DO UPDATE SET
               name = EXCLUDED.name,
               area_id = EXCLUDED.area_id,
               protocol = EXCLUDED.protocol,
               bridge_id = EXCLUDED.bridge_id,
               manufacturer = EXCLUDED.manufacturer,
               model = EXCLUDED.model,
               sw_version = EXCLUDED.sw_version,
               ieee_or_node_id = EXCLUDED.ieee_or_node_id,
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
        .bind(&device.bridge_id)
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
            "INSERT INTO entities (id, device_id, area_id, bridge_id, protocol, name, domain, state, numeric_value, unit, attributes, capabilities, last_changed, last_updated)
             VALUES (
               $1, $2,
               CASE WHEN $3::text IS NOT NULL AND EXISTS (SELECT 1 FROM areas WHERE id = $3::text) THEN $3::text ELSE NULL END,
               $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14
             )
             ON CONFLICT (id) DO UPDATE SET
               device_id = EXCLUDED.device_id,
               area_id = EXCLUDED.area_id,
               bridge_id = EXCLUDED.bridge_id,
               protocol = EXCLUDED.protocol,
               name = EXCLUDED.name,
               domain = EXCLUDED.domain,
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
        .bind(&entity.bridge_id)
        .bind(entity.protocol.as_str())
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

    async fn list_devices(&self) -> Result<Vec<Device>> {
        let rows = sqlx::query(
            "SELECT id, name, area_id, protocol, bridge_id, manufacturer, model, sw_version,
                    ieee_or_node_id, status, lqi, battery_pct, last_seen, metadata
             FROM devices
             ORDER BY id ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| {
                let protocol_str: String = r.try_get("protocol")?;
                let status_str: String = r.try_get("status")?;
                Ok(Device {
                    id: r.try_get("id")?,
                    name: r.try_get("name")?,
                    area_id: r.try_get("area_id")?,
                    protocol: Protocol::from_str_lossy(&protocol_str),
                    bridge_id: r.try_get("bridge_id")?,
                    manufacturer: r.try_get("manufacturer")?,
                    model: r.try_get("model")?,
                    sw_version: r.try_get("sw_version")?,
                    ieee_or_node_id: r.try_get("ieee_or_node_id")?,
                    status: DeviceStatus::from_str_lossy(&status_str),
                    lqi: r.try_get("lqi")?,
                    battery_pct: r.try_get("battery_pct")?,
                    last_seen: r.try_get("last_seen")?,
                    metadata: r.try_get("metadata")?,
                })
            })
            .collect()
    }

    async fn list_entities(&self) -> Result<Vec<Entity>> {
        let rows = sqlx::query(
            "SELECT id, device_id, area_id, bridge_id, protocol, name, domain, state,
                    numeric_value, unit, attributes, capabilities, last_changed, last_updated
             FROM entities
             ORDER BY id ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| {
                let protocol_str: String = r.try_get("protocol")?;
                let domain_str: String = r.try_get("domain")?;
                let caps_val: serde_json::Value = r.try_get("capabilities")?;
                let capabilities: Vec<String> =
                    serde_json::from_value(caps_val).unwrap_or_default();
                Ok(Entity {
                    id: r.try_get("id")?,
                    device_id: r.try_get("device_id")?,
                    area_id: r.try_get("area_id")?,
                    bridge_id: r.try_get("bridge_id")?,
                    protocol: Protocol::from_str_lossy(&protocol_str),
                    name: r.try_get("name")?,
                    domain: Domain::from_str_lossy(&domain_str),
                    state: r.try_get("state")?,
                    numeric_value: r.try_get("numeric_value")?,
                    unit: r.try_get("unit")?,
                    attributes: r.try_get("attributes")?,
                    capabilities,
                    last_changed: r.try_get("last_changed")?,
                    last_updated: r.try_get("last_updated")?,
                })
            })
            .collect()
    }

    async fn delete_device(&self, id: &str) -> Result<bool> {
        let res = sqlx::query("DELETE FROM devices WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    async fn delete_entity(&self, id: &str) -> Result<bool> {
        let res = sqlx::query("DELETE FROM entities WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    async fn list_bridge_configs(&self) -> Result<Vec<BridgeConfigRecord>> {
        let rows = sqlx::query(
            "SELECT id, protocol, endpoint, enabled, config, updated_at
             FROM bridge_configs
             ORDER BY id ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| {
                let proto: String = r.try_get("protocol")?;
                Ok(BridgeConfigRecord {
                    id: r.try_get("id")?,
                    protocol: Protocol::from_str_lossy(&proto),
                    endpoint: r.try_get("endpoint")?,
                    enabled: r.try_get("enabled")?,
                    config: r.try_get("config")?,
                    updated_at: r.try_get("updated_at")?,
                })
            })
            .collect()
    }

    async fn upsert_bridge_config(&self, rec: &BridgeConfigRecord) -> Result<()> {
        sqlx::query(
            "INSERT INTO bridge_configs (id, protocol, endpoint, enabled, config, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (id) DO UPDATE SET
               protocol = EXCLUDED.protocol,
               endpoint = EXCLUDED.endpoint,
               enabled = EXCLUDED.enabled,
               config = EXCLUDED.config,
               updated_at = EXCLUDED.updated_at",
        )
        .bind(&rec.id)
        .bind(rec.protocol.as_str())
        .bind(&rec.endpoint)
        .bind(rec.enabled)
        .bind(&rec.config)
        .bind(rec.updated_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn delete_bridge_config(&self, id: &str) -> Result<bool> {
        let res = sqlx::query("DELETE FROM bridge_configs WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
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

        rows.into_iter()
            .map(|r| {
                Ok(AutomationRun {
                    id: r.try_get("id")?,
                    automation_id: r.try_get("automation_id")?,
                    automation_name: r.try_get("automation_name")?,
                    trigger_source: r.try_get("trigger_source")?,
                    status: r.try_get("status")?,
                    detail: r.try_get("detail")?,
                    executed_at: r.try_get("executed_at")?,
                })
            })
            .collect()
    }

    async fn list_api_tokens(&self, subject: &str) -> Result<Vec<ApiTokenRecord>> {
        let rows = sqlx::query(
            "SELECT id, subject, username, display_name, groups, name, token_prefix, scopes, expires_at, last_used_at, created_at
             FROM api_tokens WHERE subject = $1 ORDER BY created_at DESC",
        )
        .bind(subject)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(token_from_row).collect()
    }

    async fn create_api_token(&self, record: &ApiTokenRecord, token_hash: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO api_tokens
               (id, subject, username, display_name, groups, name, token_prefix, token_hash, scopes, expires_at, last_used_at, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
        )
        .bind(record.id)
        .bind(&record.subject)
        .bind(&record.username)
        .bind(&record.display_name)
        .bind(&record.groups)
        .bind(&record.name)
        .bind(&record.token_prefix)
        .bind(token_hash)
        .bind(&record.scopes)
        .bind(record.expires_at)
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
             WHERE token_hash = $1 AND (expires_at IS NULL OR expires_at > NOW())
             RETURNING id, subject, username, display_name, groups, name, token_prefix, scopes, expires_at, last_used_at, created_at",
        )
        .bind(token_hash)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(token_from_row).transpose()
    }

    async fn prune_old_history(&self, older_than: DateTime<Utc>) -> Result<u64> {
        let res = sqlx::query("DELETE FROM entity_history WHERE recorded_at < $1")
            .bind(older_than)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    async fn prune_old_energy_samples(&self, older_than: DateTime<Utc>) -> Result<u64> {
        let res = sqlx::query("DELETE FROM energy_samples WHERE recorded_at < $1")
            .bind(older_than)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    async fn prune_old_automation_runs(&self, older_than: DateTime<Utc>) -> Result<u64> {
        let res = sqlx::query("DELETE FROM automation_runs WHERE executed_at < $1")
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
        rows.into_iter()
            .map(|r| {
                Ok(EnergySample {
                    recorded_at: r.try_get("recorded_at")?,
                    solar_w: r.try_get("solar_w")?,
                    home_w: r.try_get("home_w")?,
                    grid_import_w: r.try_get("grid_import_w")?,
                    grid_export_w: r.try_get("grid_export_w")?,
                    battery_charge_w: r.try_get("battery_charge_w")?,
                    battery_discharge_w: r.try_get("battery_discharge_w")?,
                    battery_soc_pct: r.try_get("battery_soc_pct")?,
                })
            })
            .collect()
    }

    async fn query_energy_buckets(
        &self,
        range: &str,
        since: DateTime<Utc>,
        until: DateTime<Utc>,
        utc_offset_secs: i32,
    ) -> Result<Vec<EnergyBucket>> {
        let offset = FixedOffset::east_opt(utc_offset_secs)
            .unwrap_or_else(|| FixedOffset::east_opt(0).expect("UTC"));
        let rows = sqlx::query(
            "WITH seg AS (
               SELECT
                 recorded_at,
                 solar_w, home_w, grid_import_w, grid_export_w, battery_charge_w, battery_discharge_w,
                 LEAD(solar_w) OVER (ORDER BY recorded_at) AS next_solar_w,
                 LEAD(home_w) OVER (ORDER BY recorded_at) AS next_home_w,
                 LEAD(grid_import_w) OVER (ORDER BY recorded_at) AS next_gi_w,
                 LEAD(grid_export_w) OVER (ORDER BY recorded_at) AS next_ge_w,
                 LEAD(battery_charge_w) OVER (ORDER BY recorded_at) AS next_bc_w,
                 LEAD(battery_discharge_w) OVER (ORDER BY recorded_at) AS next_bd_w,
                 LEAST(
                   GREATEST(
                     EXTRACT(EPOCH FROM (
                       COALESCE(LEAD(recorded_at) OVER (ORDER BY recorded_at), LEAST($2, recorded_at + INTERVAL '60 seconds'))
                       - recorded_at
                     )),
                     0.0
                   ),
                   $3::double precision
                 ) AS dt_secs
               FROM energy_samples
               WHERE recorded_at >= $1 AND recorded_at <= $2
             )
             SELECT
               CASE WHEN $5 = 'day'
                 THEN EXTRACT(HOUR FROM (recorded_at + make_interval(secs => $4)) AT TIME ZONE 'UTC')::int::text
                 ELSE TO_CHAR((recorded_at + make_interval(secs => $4)) AT TIME ZONE 'UTC', 'YYYY-MM-DD')
               END AS bucket_key,
               SUM((GREATEST(solar_w, 0) + COALESCE(GREATEST(next_solar_w, 0), GREATEST(solar_w, 0))) * 0.5 * dt_secs / 3600000.0) AS solar_kwh,
               SUM((GREATEST(home_w, 0) + COALESCE(GREATEST(next_home_w, 0), GREATEST(home_w, 0))) * 0.5 * dt_secs / 3600000.0) AS home_kwh,
               SUM((GREATEST(grid_import_w, 0) + COALESCE(GREATEST(next_gi_w, 0), GREATEST(grid_import_w, 0))) * 0.5 * dt_secs / 3600000.0) AS grid_import_kwh,
               SUM((GREATEST(grid_export_w, 0) + COALESCE(GREATEST(next_ge_w, 0), GREATEST(grid_export_w, 0))) * 0.5 * dt_secs / 3600000.0) AS grid_export_kwh,
               SUM((GREATEST(battery_charge_w, 0) + COALESCE(GREATEST(next_bc_w, 0), GREATEST(battery_charge_w, 0))) * 0.5 * dt_secs / 3600000.0) AS battery_charge_kwh,
               SUM((GREATEST(battery_discharge_w, 0) + COALESCE(GREATEST(next_bd_w, 0), GREATEST(battery_discharge_w, 0))) * 0.5 * dt_secs / 3600000.0) AS battery_discharge_kwh
             FROM seg
             GROUP BY bucket_key",
        )
        .bind(since)
        .bind(until)
        .bind(ENERGY_MAX_GAP_SECS)
        .bind(utc_offset_secs)
        .bind(range)
        .fetch_all(&self.pool)
        .await?;

        let mut map: BTreeMap<String, EnergyBucket> = BTreeMap::new();
        for r in rows {
            let key: String = r.try_get("bucket_key")?;
            let bucket = EnergyBucket {
                label: String::new(),
                tip: String::new(),
                solar_kwh: round2(r.try_get::<Option<f64>, _>("solar_kwh")?.unwrap_or(0.0)),
                home_kwh: round2(r.try_get::<Option<f64>, _>("home_kwh")?.unwrap_or(0.0)),
                grid_import_kwh: round2(
                    r.try_get::<Option<f64>, _>("grid_import_kwh")?
                        .unwrap_or(0.0),
                ),
                grid_export_kwh: round2(
                    r.try_get::<Option<f64>, _>("grid_export_kwh")?
                        .unwrap_or(0.0),
                ),
                battery_charge_kwh: round2(
                    r.try_get::<Option<f64>, _>("battery_charge_kwh")?
                        .unwrap_or(0.0),
                ),
                battery_discharge_kwh: round2(
                    r.try_get::<Option<f64>, _>("battery_discharge_kwh")?
                        .unwrap_or(0.0),
                ),
            };
            map.insert(key, bucket);
        }

        if range == "day" {
            return Ok((0..24)
                .map(|h| {
                    let tip = format!("{h:02}:00");
                    let label = if h % 3 == 0 {
                        tip.clone()
                    } else {
                        String::new()
                    };
                    let mut b = map.remove(&h.to_string()).unwrap_or_default();
                    b.label = label;
                    b.tip = tip;
                    b
                })
                .collect());
        }

        let days: i64 = if range == "week" { 7 } else { 30 };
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
                let mut b = map.remove(&key).unwrap_or_default();
                b.label = label;
                b.tip = tip;
                b
            })
            .collect())
    }

    async fn query_entity_energy_kwh(
        &self,
        entity_ids: &[String],
        since: DateTime<Utc>,
        until: DateTime<Utc>,
    ) -> Result<BTreeMap<String, f64>> {
        if entity_ids.is_empty() {
            return Ok(BTreeMap::new());
        }
        let rows = sqlx::query(
            "WITH seg AS (
               SELECT
                 entity_id,
                 numeric_value AS w,
                 LEAD(numeric_value) OVER (PARTITION BY entity_id ORDER BY recorded_at) AS next_w,
                 LEAST(
                   GREATEST(
                     EXTRACT(EPOCH FROM (
                       COALESCE(LEAD(recorded_at) OVER (PARTITION BY entity_id ORDER BY recorded_at), LEAST($3, recorded_at + INTERVAL '60 seconds'))
                       - recorded_at
                     )),
                     0.0
                   ),
                   $4::double precision
                 ) AS dt_secs
               FROM entity_history
               WHERE entity_id = ANY($1)
                 AND recorded_at >= $2 AND recorded_at <= $3
                 AND numeric_value IS NOT NULL
             )
             SELECT entity_id,
                    SUM((GREATEST(w, 0) + COALESCE(GREATEST(next_w, 0), GREATEST(w, 0))) * 0.5 * dt_secs / 3600000.0) AS kwh
             FROM seg
             GROUP BY entity_id",
        )
        .bind(entity_ids)
        .bind(since)
        .bind(until)
        .bind(ENERGY_MAX_GAP_SECS)
        .fetch_all(&self.pool)
        .await?;

        let mut out = BTreeMap::new();
        for r in rows {
            let id: String = r.try_get("entity_id")?;
            let kwh = round2(r.try_get::<Option<f64>, _>("kwh")?.unwrap_or(0.0));
            out.insert(id, kwh);
        }
        Ok(out)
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

fn token_from_row(r: &sqlx::postgres::PgRow) -> Result<ApiTokenRecord> {
    Ok(ApiTokenRecord {
        id: r.try_get("id")?,
        subject: r.try_get("subject")?,
        username: r.try_get("username")?,
        display_name: r.try_get("display_name")?,
        groups: r.try_get("groups")?,
        name: r.try_get("name")?,
        token_prefix: r.try_get("token_prefix")?,
        scopes: r.try_get("scopes")?,
        expires_at: r.try_get("expires_at")?,
        last_used_at: r.try_get("last_used_at")?,
        created_at: r.try_get("created_at")?,
    })
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
