use std::sync::atomic::Ordering;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use homemanager_core::model::HistoryRange;

use crate::auth::AuthUser;
use crate::error::ApiError;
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

pub async fn healthz() -> Json<Value> {
    Json(json!({ "status": "ok" }))
}

pub async fn readyz(
    State(state): State<AppState>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    if !state.ready.load(Ordering::Relaxed) {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "status": "starting" })),
        ));
    }
    state.store.ping().await.map_err(|err| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "status": "degraded", "error": err.to_string() })),
        )
    })?;
    Ok(Json(json!({
        "status": "ready",
        "storage": state.store.backend_name(),
    })))
}

pub async fn metrics_endpoint(State(state): State<AppState>) -> Result<String, ApiError> {
    let Some(handle) = state.prom_handle.as_ref() else {
        return Ok(String::new());
    };
    Ok(handle.render())
}

pub async fn health(State(state): State<AppState>) -> Json<Value> {
    let cfg = state.config.snapshot().await.main;
    Json(json!({
        "status": "ok",
        "instance": cfg.instance.name,
        "subtitle": cfg.instance.subtitle,
        "storage": state.store.backend_name(),
        "auth_mode": cfg.auth.mode,
        "oidc_enabled": cfg.auth.oidc.enabled,
        "oidc_provider": cfg.auth.oidc.provider_name,
    }))
}

pub async fn overview(
    _user: AuthUser,
    State(state): State<AppState>,
    Query(q): Query<RangeQuery>,
) -> Result<Json<Value>, ApiError> {
    let range = HistoryRange::from_str_param(&q.range);
    let telemetry = state
        .store
        .query_power_series(range)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;

    let devices = state.registry.list_devices().await;
    let entities = state.registry.list_entities().await;
    let bridges = state.registry.list_bridges().await;
    let automations = state.registry.list_automations().await;
    let scenes = state.registry.list_scenes().await;
    let timeline = state.registry.list_timeline(12).await;

    let degraded_devices = devices
        .iter()
        .filter(|d| {
            matches!(
                d.status,
                homemanager_core::model::DeviceStatus::Degraded
                    | homemanager_core::model::DeviceStatus::Offline
            )
        })
        .count();
    let active_lights = entities
        .iter()
        .filter(|e| e.domain == homemanager_core::model::Domain::Light && e.state == "on")
        .count();

    let office_temp = entities
        .iter()
        .find(|e| e.id == "sensor.office_temperature")
        .and_then(|e| e.numeric_value)
        .unwrap_or(21.2);
    let office_co2 = entities
        .iter()
        .find(|e| e.id == "sensor.office_co2")
        .and_then(|e| e.numeric_value)
        .unwrap_or(680.0);

    let key_metrics = vec![
        json!({
            "label": "Current draw",
            "description": "Main utility meter, live",
            "value": format!("{:.0}", telemetry.current_power_w),
            "unit": "W",
            "delta": telemetry.energy_delta_pct,
            "goodWhen": "down",
            "period": "vs yesterday",
            "trend": telemetry.current_w.iter().rev().take(14).rev().cloned().collect::<Vec<f64>>()
        }),
        json!({
            "label": "Energy today",
            "description": "Accumulated since 00:00",
            "value": format!("{:.2}", telemetry.energy_today_kwh),
            "unit": "kWh",
            "delta": -3.1,
            "goodWhen": "down",
            "period": "vs avg",
            "trend": [2.4, 2.6, 2.5, 2.9, 3.1, 2.8, 3.0, 2.7, 2.9, 3.2, 3.0, 2.8, 2.9, telemetry.energy_today_kwh]
        }),
        json!({
            "label": "Office climate",
            "description": "AirGradient ONE",
            "value": format!("{office_temp:.1}"),
            "unit": "°C",
            "delta": 0.4,
            "goodWhen": "up",
            "period": "vs 6h ago",
            "trend": [20.5, 20.6, 20.8, 20.7, 20.9, 21.0, 21.1, 21.0, 21.2, 21.1, 21.3, 21.2, 21.1, office_temp]
        }),
        json!({
            "label": "Office CO2",
            "description": "Ventilation target < 1000",
            "value": format!("{office_co2:.0}"),
            "unit": "ppm",
            "delta": -6.2,
            "goodWhen": "down",
            "period": "vs peak",
            "trend": [760, 740, 735, 720, 710, 695, 705, 690, 688, 692, 685, 680, 684, office_co2]
        }),
    ];

    let uptime: Vec<Value> = bridges
        .iter()
        .map(|b| {
            let mut days = Vec::with_capacity(60);
            for i in 0..60 {
                if !b.enabled {
                    days.push(json!("none"));
                } else if i == 42 && b.id == "zigbee_mqtt" {
                    days.push(json!({ "state": "degraded", "duration": "6 min restart", "uptime": "99.58 %" }));
                } else {
                    days.push(json!("up"));
                }
            }
            json!({
                "id": b.id,
                "label": b.name,
                "percent": if b.enabled { "99.96 %" } else { "disabled" },
                "days": days
            })
        })
        .collect();

    Ok(Json(json!({
        "summary": {
            "devices": devices.len(),
            "entities": entities.len(),
            "degraded": degraded_devices,
            "active_lights": active_lights,
            "automations": automations.len(),
            "scenes": scenes.len(),
            "storage": state.store.backend_name()
        },
        "telemetry": telemetry,
        "key_metrics": key_metrics,
        "uptime": uptime,
        "timeline": timeline
    })))
}

pub async fn logs(
    _user: AuthUser,
    State(state): State<AppState>,
    Query(q): Query<LogsQuery>,
) -> Json<Value> {
    let lines = state.registry.list_logs(q.limit.min(500)).await;
    Json(json!({ "lines": lines }))
}
