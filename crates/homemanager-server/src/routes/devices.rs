use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use homemanager_core::automation::CommandExecutor;
use homemanager_core::model::{Area, EntityCommand, HistoryRange};
use homemanager_core::rbac::{PERM_DEVICES_CONTROL, PERM_DEVICES_MANAGE, PERM_DEVICES_READ};

use kronos_auth::Principal;
use kronos_http::ApiError;

use crate::state::AppState;

#[derive(Deserialize)]
pub struct CommandBody {
    pub action: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Deserialize)]
pub struct HistoryQuery {
    #[serde(default = "default_range")]
    pub range: String,
}

fn default_range() -> String {
    "24h".to_string()
}

pub async fn list_areas(
    user: Principal,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_DEVICES_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let areas = state.registry.list_areas().await;
    Ok(Json(json!({ "areas": areas })))
}

pub async fn create_area(
    user: Principal,
    State(state): State<AppState>,
    Json(mut area): Json<Area>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    user.require_permission(PERM_DEVICES_MANAGE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    if area.id.trim().is_empty() {
        area.id = slug_id(&area.name);
    }
    if area.id.trim().is_empty() || area.name.trim().is_empty() {
        return Err(ApiError::validation("area name is required").field("name", "required"));
    }
    let mut areas = state.registry.list_areas().await;
    if areas.iter().any(|a| a.id == area.id) {
        return Err(ApiError::conflict(format!(
            "area '{}' already exists",
            area.id
        )));
    }
    areas.push(area.clone());
    sync_areas_bundle(&state, &areas).await?;
    Ok((StatusCode::CREATED, Json(json!({ "area": area }))))
}

pub async fn update_area(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(mut area): Json<Area>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_DEVICES_MANAGE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    area.id = id.clone();
    if area.name.trim().is_empty() {
        return Err(ApiError::validation("area name is required").field("name", "required"));
    }
    let mut areas = state.registry.list_areas().await;
    let Some(existing) = areas.iter_mut().find(|a| a.id == id) else {
        return Err(ApiError::not_found("area not found"));
    };
    *existing = area.clone();
    sync_areas_bundle(&state, &areas).await?;
    Ok(Json(json!({ "area": area })))
}

pub async fn delete_area(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    user.require_permission(PERM_DEVICES_MANAGE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let mut areas = state.registry.list_areas().await;
    let before = areas.len();
    areas.retain(|a| a.id != id);
    if areas.len() == before {
        return Err(ApiError::not_found("area not found"));
    }
    sync_areas_bundle(&state, &areas).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn sync_areas_bundle(state: &AppState, areas: &[Area]) -> Result<(), ApiError> {
    let bundle = state
        .home
        .write_areas(areas)
        .await
        .map_err(|e| ApiError::internal(e.context("failed to persist areas.yaml")))?;
    state
        .store
        .sync_areas(&bundle.areas)
        .await
        .map_err(|e| ApiError::internal(e.context("failed to sync areas")))?;
    state.registry.apply_home(bundle).await;
    Ok(())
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

pub async fn list_devices(
    user: Principal,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_DEVICES_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let devices = state.registry.list_devices().await;
    Ok(Json(json!({ "devices": devices })))
}

pub async fn list_entities(
    user: Principal,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_DEVICES_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let entities = state.registry.list_entities().await;
    Ok(Json(json!({ "entities": entities })))
}

pub async fn command_entity(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<CommandBody>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_DEVICES_CONTROL)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let cmd = EntityCommand {
        entity_id: id,
        action: body.action,
        params: body.params,
    };
    let entity = state
        .bridges
        .execute_command(cmd)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;

    Ok(Json(json!({ "entity": entity })))
}

pub async fn entity_history(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<HistoryQuery>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_DEVICES_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let range = HistoryRange::from_str_param(&q.range);
    let points = state
        .store
        .query_history(&id, range)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(json!({ "entityId": id, "points": points })))
}
