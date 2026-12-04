use std::collections::HashSet;

use axum::Json;
use axum::extract::{Path, State};
use serde::Deserialize;
use serde_json::{Value, json};

use homemanager_core::model::HomemanagerEvent;

use crate::auth::AuthUser;
use crate::error::ApiError;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct ToggleBody {
    pub enabled: bool,
}

#[derive(Deserialize)]
pub struct UpdateConfigBody {
    pub yaml: String,
}

pub async fn list_automations(_user: AuthUser, State(state): State<AppState>) -> Json<Value> {
    let automations = state.registry.list_automations().await;
    Json(json!({ "automations": automations }))
}

pub async fn toggle_automation(
    _user: AuthUser,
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
        .config
        .write_automations(&all)
        .await
        .map_err(|e| ApiError::internal(format!("failed to persist automations.yaml: {e}")))?;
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
    _user: AuthUser,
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
    _user: AuthUser,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let mut runs = state
        .store
        .list_automation_runs(50)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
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

pub async fn list_scenes(_user: AuthUser, State(state): State<AppState>) -> Json<Value> {
    let scenes = state.registry.list_scenes().await;
    Json(json!({ "scenes": scenes }))
}

pub async fn activate_scene(
    _user: AuthUser,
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

pub async fn get_config_yaml(
    _user: AuthUser,
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let yaml = state
        .config
        .read_redacted_yaml(&name)
        .await
        .map_err(|e| ApiError::not_found(e.to_string()))?;
    Ok(Json(json!({ "name": name, "yaml": yaml })))
}

pub async fn put_config_yaml(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(body): Json<UpdateConfigBody>,
) -> Result<Json<Value>, ApiError> {
    auth.require_admin()?;
    let bundle = state
        .config
        .write_raw_yaml(&name, &body.yaml)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;

    state
        .store
        .sync_areas(&bundle.areas)
        .await
        .map_err(|e| ApiError::internal(format!("failed to sync areas: {e}")))?;
    state.registry.apply_config_bundle(bundle).await;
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
