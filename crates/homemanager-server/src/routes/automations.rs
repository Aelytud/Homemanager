use std::collections::HashSet;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use homemanager_core::model::{AutomationDef, HomemanagerEvent, SceneDef};
use homemanager_core::rbac::{
    PERM_AUTOMATIONS_READ, PERM_AUTOMATIONS_TRIGGER, PERM_AUTOMATIONS_WRITE, PERM_DEVICES_MANAGE,
    PERM_DEVICES_READ,
};

use kronos_auth::Principal;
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

pub async fn list_automations(
    user: Principal,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_AUTOMATIONS_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let automations = state.registry.list_automations().await;
    Ok(Json(json!({ "automations": automations })))
}

pub async fn get_automation(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_AUTOMATIONS_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let automation = state
        .registry
        .list_automations()
        .await
        .into_iter()
        .find(|a| a.id == id)
        .ok_or_else(|| ApiError::not_found(format!("automation '{id}' not found")))?;
    Ok(Json(json!({ "automation": automation })))
}

#[allow(clippy::needless_pass_by_value)]
fn map_mutation_err(err: anyhow::Error) -> ApiError {
    let msg = err.to_string();
    if let Some(rest) = msg.strip_prefix("CONFLICT:") {
        ApiError::conflict(rest.to_string())
    } else if let Some(rest) = msg.strip_prefix("NOT_FOUND:") {
        ApiError::not_found(rest.to_string())
    } else {
        ApiError::bad_request(msg)
    }
}

pub async fn create_automation(
    user: Principal,
    State(state): State<AppState>,
    Json(mut auto): Json<AutomationDef>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    user.require_permission(PERM_AUTOMATIONS_WRITE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    if auto.id.trim().is_empty() {
        auto.id = slug_id(&auto.name);
    }
    if auto.id.trim().is_empty() || auto.name.trim().is_empty() {
        return Err(ApiError::validation("automation name is required").field("name", "required"));
    }
    let cloned = auto.clone();
    let (bundle, saved) = state
        .home
        .mutate_automations(move |all| {
            if all.iter().any(|a| a.id == cloned.id) {
                anyhow::bail!("CONFLICT:automation '{}' already exists", cloned.id);
            }
            all.push(cloned.clone());
            Ok(cloned)
        })
        .await
        .map_err(map_mutation_err)?;
    state.registry.apply_home(bundle).await;
    Ok((StatusCode::CREATED, Json(json!({ "automation": saved }))))
}

pub async fn update_automation(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(mut auto): Json<AutomationDef>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_AUTOMATIONS_WRITE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    auto.id = id.clone();
    if auto.name.trim().is_empty() {
        return Err(ApiError::validation("automation name is required").field("name", "required"));
    }
    let cloned = auto.clone();
    let (bundle, saved) = state
        .home
        .mutate_automations(move |all| {
            let Some(existing) = all.iter_mut().find(|a| a.id == id) else {
                anyhow::bail!("NOT_FOUND:automation not found");
            };
            *existing = cloned.clone();
            Ok(cloned)
        })
        .await
        .map_err(map_mutation_err)?;
    state.registry.apply_home(bundle).await;
    Ok(Json(json!({ "automation": saved })))
}

pub async fn delete_automation(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    user.require_permission(PERM_AUTOMATIONS_WRITE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let (bundle, ()) = state
        .home
        .mutate_automations(move |all| {
            let before = all.len();
            all.retain(|a| a.id != id);
            if all.len() == before {
                anyhow::bail!("NOT_FOUND:automation not found");
            }
            Ok(())
        })
        .await
        .map_err(map_mutation_err)?;
    state.registry.apply_home(bundle).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn toggle_automation(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<ToggleBody>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_AUTOMATIONS_TRIGGER)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let desired = body.enabled;
    let (bundle, updated) = state
        .home
        .mutate_automations(move |all| {
            let Some(item) = all.iter_mut().find(|a| a.id == id) else {
                anyhow::bail!("NOT_FOUND:automation not found");
            };
            item.enabled = desired;
            Ok(item.clone())
        })
        .await
        .map_err(map_mutation_err)?;
    state.registry.apply_home(bundle).await;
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
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_AUTOMATIONS_TRIGGER)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let run = state
        .automation
        .trigger_by_id(&id, "manual")
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(Json(json!({ "run": run })))
}

pub async fn list_runs(
    user: Principal,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_AUTOMATIONS_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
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

pub async fn list_scenes(
    user: Principal,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_AUTOMATIONS_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let scenes = state.registry.list_scenes().await;
    Ok(Json(json!({ "scenes": scenes })))
}

pub async fn get_scene(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_AUTOMATIONS_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let scene = state
        .registry
        .list_scenes()
        .await
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| ApiError::not_found(format!("scene '{id}' not found")))?;
    Ok(Json(json!({ "scene": scene })))
}

pub async fn create_scene(
    user: Principal,
    State(state): State<AppState>,
    Json(mut scene): Json<SceneDef>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    user.require_permission(PERM_AUTOMATIONS_WRITE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    if scene.id.trim().is_empty() {
        scene.id = slug_id(&scene.name);
    }
    if scene.id.trim().is_empty() || scene.name.trim().is_empty() {
        return Err(ApiError::validation("scene name is required").field("name", "required"));
    }
    let cloned = scene.clone();
    let (bundle, saved) = state
        .home
        .mutate_scenes(move |scenes| {
            if scenes.iter().any(|s| s.id == cloned.id) {
                anyhow::bail!("CONFLICT:scene '{}' already exists", cloned.id);
            }
            scenes.push(cloned.clone());
            Ok(cloned)
        })
        .await
        .map_err(map_mutation_err)?;
    state.registry.apply_home(bundle).await;
    Ok((StatusCode::CREATED, Json(json!({ "scene": saved }))))
}

pub async fn update_scene(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(mut scene): Json<SceneDef>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_AUTOMATIONS_WRITE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    scene.id = id.clone();
    if scene.name.trim().is_empty() {
        return Err(ApiError::validation("scene name is required").field("name", "required"));
    }
    let cloned = scene.clone();
    let (bundle, saved) = state
        .home
        .mutate_scenes(move |scenes| {
            let Some(existing) = scenes.iter_mut().find(|s| s.id == id) else {
                anyhow::bail!("NOT_FOUND:scene not found");
            };
            *existing = cloned.clone();
            Ok(cloned)
        })
        .await
        .map_err(map_mutation_err)?;
    state.registry.apply_home(bundle).await;
    Ok(Json(json!({ "scene": saved })))
}

pub async fn delete_scene(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    user.require_permission(PERM_AUTOMATIONS_WRITE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let (bundle, ()) = state
        .home
        .mutate_scenes(move |scenes| {
            let before = scenes.len();
            scenes.retain(|s| s.id != id);
            if scenes.len() == before {
                anyhow::bail!("NOT_FOUND:scene not found");
            }
            Ok(())
        })
        .await
        .map_err(map_mutation_err)?;
    state.registry.apply_home(bundle).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn activate_scene(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_AUTOMATIONS_TRIGGER)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    state
        .automation
        .activate_scene(&id)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(Json(json!({ "activated": id })))
}

/// `GET /api/v1/home/{file}`: raw YAML of `areas`, `automations` or `scenes`.
pub async fn get_home_file(
    user: Principal,
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let required_perm = match name.as_str() {
        "areas" | "areas.yaml" => PERM_DEVICES_READ,
        "automations" | "automations.yaml" | "scenes" | "scenes.yaml" => PERM_AUTOMATIONS_READ,
        _ => return Err(ApiError::not_found(format!("unknown config file: {name}"))),
    };
    user.require_permission(required_perm)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let yaml = state
        .home
        .read_raw_yaml(&name)
        .await
        .map_err(|e| ApiError::not_found(e.to_string()))?;
    Ok(Json(json!({ "name": name, "yaml": yaml })))
}

/// `PUT /api/v1/home/{file}`: validates, writes atomically and reloads.
pub async fn put_home_file(
    user: Principal,
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(body): Json<UpdateHomeFileBody>,
) -> Result<Json<Value>, ApiError> {
    let required_perm = match name.as_str() {
        "areas" | "areas.yaml" => PERM_DEVICES_MANAGE,
        "automations" | "automations.yaml" | "scenes" | "scenes.yaml" => PERM_AUTOMATIONS_WRITE,
        _ => return Err(ApiError::not_found(format!("unknown config file: {name}"))),
    };
    user.require_permission(required_perm)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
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

fn slug_id(raw: &str) -> String {
    raw.trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>()
        .trim_matches('_')
        .to_string()
}
