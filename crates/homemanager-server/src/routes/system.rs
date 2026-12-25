use axum::Json;
use axum::extract::{Query, State};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{Value, json};

use homemanager_core::model::{DeviceStatus, HistoryRange};
use homemanager_core::rbac::{PERM_HOME_READ, PERM_LOGS_READ};

use kronos_auth::Principal;
use kronos_http::{ApiError, ClientIp};

use crate::state::AppState;

#[derive(Deserialize)]
pub struct RangeQuery {
    #[serde(default = "default_range")]
    pub range: String,
}

fn default_range() -> String {
    "24h".to_string()
}

#[derive(Deserialize)]
pub struct LogsQuery {
    #[serde(default = "default_log_limit")]
    pub limit: usize,
}

fn default_log_limit() -> usize {
    200
}

/// `GET /api/v1/instance`: how the instance presents itself.
pub async fn instance(
    _user: Principal,
    ClientIp(ip): ClientIp,
    State(state): State<AppState>,
) -> Json<Value> {
    // Every session asks for this first: whoever signs in at home shows which network that is.
    state.bridges.discovery().saw_browser(ip).await;
    Json(json!({
        "name": state.config.instance.name,
        "subtitle": state.config.instance.subtitle,
        "timezone": state.config.instance.timezone,
        "storage": state.store.backend_name(),
        "ai": state.config.ai.provider,
    }))
}

pub async fn overview(
    user: Principal,
    State(state): State<AppState>,
    Query(q): Query<RangeQuery>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_HOME_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let range = HistoryRange::from_str_param(&q.range);
    let telemetry = state
        .store
        .query_power_series(range)
        .await
        .map_err(ApiError::internal)?;

    let devices = state.registry.list_devices().await;
    let entities = state.registry.list_entities().await;
    let bridges = state.registry.list_bridges().await;
    let automations = state.registry.list_automations().await;
    let scenes = state.registry.list_scenes().await;
    let timeline = state.registry.list_timeline(12).await;

    let degraded_devices = devices
        .iter()
        .filter(|d| matches!(d.status, DeviceStatus::Degraded | DeviceStatus::Offline))
        .count();
    let active_lights = entities
        .iter()
        .filter(|e| e.domain == homemanager_core::model::Domain::Light && e.state == "on")
        .count();

    let temp_entity = entities.iter().find(|e| {
        matches!(e.unit.as_deref(), Some("°C" | "°F" | "C"))
            && (e.id.contains("temp")
                || e.attributes.get("device_class").and_then(|v| v.as_str()) == Some("temperature"))
    });
    let co2_entity = entities.iter().find(|e| {
        e.unit.as_deref() == Some("ppm")
            || e.id.contains("co2")
            || e.attributes.get("device_class").and_then(|v| v.as_str()) == Some("carbon_dioxide")
    });

    let mut temp_trend: Vec<f64> = Vec::new();
    let mut temp_delta = 0.0_f64;
    if let Some(ent) = temp_entity
        && let Ok(pts) = state.store.query_history(&ent.id, range).await
    {
        let vals: Vec<f64> = pts.into_iter().filter_map(|p| p.numeric_value).collect();
        if let (Some(&first), Some(&last)) = (vals.first(), vals.last()) {
            temp_delta = ((last - first) * 10.0).round() / 10.0;
        }
        temp_trend = vals.into_iter().rev().take(14).rev().collect();
    }
    let temp_val = temp_entity.and_then(|e| e.numeric_value);

    let mut co2_trend: Vec<f64> = Vec::new();
    let mut co2_delta = 0.0_f64;
    if let Some(ent) = co2_entity
        && let Ok(pts) = state.store.query_history(&ent.id, range).await
    {
        let vals: Vec<f64> = pts.into_iter().filter_map(|p| p.numeric_value).collect();
        if let (Some(&first), Some(&last)) = (vals.first(), vals.last()) {
            co2_delta = (last - first).round();
        }
        co2_trend = vals.into_iter().rev().take(14).rev().collect();
    }
    let co2_val = co2_entity.and_then(|e| e.numeric_value);

    let energy_trend: Vec<f64> = telemetry.hourly_kwh.iter().map(|b| b.value).collect();
    let power_trend: Vec<f64> = telemetry
        .current_w
        .iter()
        .rev()
        .take(14)
        .rev()
        .copied()
        .collect();

    let key_metrics = vec![
        json!({
            "label": "Current draw",
            "description": "Main utility meter, live",
            "value": format!("{:.0}", telemetry.current_power_w),
            "unit": "W",
            "delta": telemetry.energy_delta_pct,
            "goodWhen": "down",
            "period": "vs prior",
            "trend": power_trend
        }),
        json!({
            "label": "Energy today",
            "description": "Accumulated since 00:00",
            "value": format!("{:.2}", telemetry.energy_today_kwh),
            "unit": "kWh",
            "delta": telemetry.energy_delta_pct,
            "goodWhen": "down",
            "period": "vs prior",
            "trend": energy_trend
        }),
        json!({
            "label": temp_entity.map_or("Temperature", |e| e.name.as_str()),
            "description": temp_entity.map_or("No temperature sensor configured", |e| e.id.as_str()),
            "value": temp_val.map(|v| format!("{v:.1}")),
            "unit": temp_entity.and_then(|e| e.unit.as_deref()).unwrap_or("°C"),
            "delta": temp_delta,
            "goodWhen": "neutral",
            "period": "in range",
            "trend": temp_trend
        }),
        json!({
            "label": co2_entity.map_or("Air quality CO2", |e| e.name.as_str()),
            "description": co2_entity.map_or("No CO2 sensor configured", |e| e.id.as_str()),
            "value": co2_val.map(|v| format!("{v:.0}")),
            "unit": "ppm",
            "delta": co2_delta,
            "goodWhen": "down",
            "period": "in range",
            "trend": co2_trend
        }),
    ];

    let now = Utc::now();
    let mut uptime = Vec::with_capacity(bridges.len());
    for b in &bridges {
        let (started_at, transitions) = state.registry.bridge_uptime_stats(&b.id).await;
        if !b.enabled {
            uptime.push(json!({
                "id": b.id,
                "label": b.name,
                "status": b.status.as_str(),
                "percent": "disabled",
                "events": [],
                "days": []
            }));
            continue;
        }
        let total_ms = (now - started_at).num_milliseconds().max(1) as f64;
        let mut online_ms = 0.0_f64;
        for (idx, (ts, status, _)) in transitions.iter().enumerate() {
            let end = transitions
                .get(idx + 1)
                .map_or(now, |(next_ts, _, _)| *next_ts);
            if *status == DeviceStatus::Online {
                online_ms += (end - *ts).num_milliseconds().max(0) as f64;
            }
        }
        let pct = (online_ms / total_ms * 100.0).clamp(0.0, 100.0);
        let events: Vec<Value> = transitions
            .iter()
            .rev()
            .take(10)
            .map(|(ts, st, detail)| {
                json!({
                    "at": ts,
                    "state": st.as_str(),
                    "detail": detail,
                })
            })
            .collect();
        uptime.push(json!({
            "id": b.id,
            "label": b.name,
            "status": b.status.as_str(),
            "percent": format!("{pct:.2} %"),
            "events": events,
            "days": [match b.status {
                DeviceStatus::Online => json!("up"),
                DeviceStatus::Degraded | DeviceStatus::Pairing => json!({ "state": b.status.as_str(), "detail": b.detail }),
                DeviceStatus::Offline => json!("down"),
            }]
        }));
    }

    Ok(Json(json!({
        "summary": {
            "devices": devices.len(),
            "entities": entities.len(),
            "degraded": degraded_devices,
            "activeLights": active_lights,
            "automations": automations.len(),
            "scenes": scenes.len(),
            "storage": state.store.backend_name()
        },
        "telemetry": telemetry,
        "keyMetrics": key_metrics,
        "uptime": uptime,
        "timeline": timeline
    })))
}

pub async fn logs(
    user: Principal,
    State(state): State<AppState>,
    Query(q): Query<LogsQuery>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_LOGS_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let lines = state.registry.list_logs(q.limit.min(2000)).await;
    Ok(Json(json!({ "lines": lines })))
}
