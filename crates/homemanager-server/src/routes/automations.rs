use std::collections::HashSet;

use axum::Json;
use axum::extract::{Path, State};
use serde::Deserialize;
use serde_json::{Value, json};

use homemanager_core::model::HomemanagerEvent;

use kronos_auth::{Admin, Principal};
use kronos_http::ApiError;

use crate::state::AppState;

#[derive(Deserialize)]
pub struct ToggleBody {
    pub enabled: bool,
}

#[derive(Deserialize)]
pub struct UpdateHomeFileBody {
    pub yaml: String,
}

pub async fn list_automations(_user: Principal, State(state): State<AppState>) -> Json<Value> {
    let automations = state.registry.list_automations().await;
    Json(json!({ "automations": automations }))
}

pub async fn toggle_automation(
    _user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<ToggleBody>,
) -> Result<Json<Value>, ApiError> {
    let updated = state
        .registry
        .set_automation_enabled(&id, body.enabled)
        .await
        .ok_or_else(|| ApiError::not_found("automation not found"))?;

    let all = state.registry.list_automations().await;
    state
        .home
        .write_automations(&all)
        .await
        .map_err(|e| ApiError::internal(e.context("failed to persist automations.yaml")))?;
    state
        .registry
        .append_log(
            "info",
            "automations",
            format!(
                "{} {}",
                updated.name,
                if updated.enabled {
                    "enabled"
                } else {
                    "disabled"
                }
            ),
        )
        .await;

    Ok(Json(json!({ "automation": updated })))
}

pub async fn trigger_automation(
    _user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let run = state
        .automation
        .trigger_by_id(&id, "manual")
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(Json(json!({ "run": run })))
}

pub async fn list_runs(
    _user: Principal,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let mut runs = state
        .store
        .list_automation_runs(50)
        .await
        .map_err(ApiError::internal)?;
    let mut seen: HashSet<_> = runs.iter().map(|r| r.id).collect();
    for run in state.registry.list_automation_runs(50).await {
        if seen.insert(run.id) {
            runs.push(run);
        }
    }
    runs.sort_by_key(|a| std::cmp::Reverse(a.executed_at));
    runs.truncate(50);
    Ok(Json(json!({ "runs": runs })))
}

pub async fn list_scenes(_user: Principal, State(state): State<AppState>) -> Json<Value> {
    let scenes = state.registry.list_scenes().await;
    Json(json!({ "scenes": scenes }))
}

pub async fn activate_scene(
    _user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    state
        .automation
        .activate_scene(&id)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(Json(json!({ "activated": id })))
}

/// `GET /api/v1/home/{file}`: raw YAML of `areas`, `automations` or `scenes`.
pub async fn get_home_file(
    _user: Principal,
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let yaml = state
        .home
        .read_raw_yaml(&name)
        .await
        .map_err(|e| ApiError::not_found(e.to_string()))?;
    Ok(Json(json!({ "name": name, "yaml": yaml })))
}

/// `PUT /api/v1/home/{file}` (admin): validates, writes atomically and reloads.
pub async fn put_home_file(
    _admin: Admin,
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(body): Json<UpdateHomeFileBody>,
) -> Result<Json<Value>, ApiError> {
    let bundle = state
        .home
        .write_raw_yaml(&name, &body.yaml)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;

    state
        .store
        .sync_areas(&bundle.areas)
        .await
        .map_err(|e| ApiError::internal(e.context("failed to sync areas")))?;
    state.registry.apply_home(bundle).await;
    state
        .registry
        .bus()
        .publish(HomemanagerEvent::ConfigReloaded { file: name.clone() });
    state
        .registry
        .append_log("info", "config", format!("Saved and reloaded {name}.yaml"))
        .await;

    Ok(Json(json!({ "saved": true, "name": name })))
}
