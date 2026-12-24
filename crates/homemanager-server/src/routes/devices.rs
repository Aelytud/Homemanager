use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use homemanager_core::automation::CommandExecutor;
use homemanager_core::model::{Area, EntityCommand, HistoryRange};
use homemanager_core::naming;
use homemanager_core::rbac::{
    PERM_DEVICES_CONTROL, PERM_DEVICES_MANAGE, PERM_DEVICES_READ, PERM_ENERGY_MANAGE,
};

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
#[serde(rename_all = "camelCase")]
pub struct BatchCommandItem {
    pub entity_id: String,
    pub action: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchCommandBody {
    pub commands: Vec<BatchCommandItem>,
}

#[derive(Deserialize)]
pub struct HistoryQuery {
    #[serde(default = "default_range")]
    pub range: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDeviceBody {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub area_id: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateEntityBody {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub area_id: Option<Value>,
    #[serde(default)]
    pub energy_role: Option<Value>,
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

pub async fn get_area(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_DEVICES_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let area = state
        .registry
        .list_areas()
        .await
        .into_iter()
        .find(|a| a.id == id)
        .ok_or_else(|| ApiError::not_found(format!("area '{id}' not found")))?;
    Ok(Json(json!({ "area": area })))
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
    let area_for_closure = area.clone();
    let (bundle, inserted) = state
        .home
        .mutate_areas(move |areas| {
            if areas.iter().any(|a| a.id == area_for_closure.id) {
                anyhow::bail!("CONFLICT:area '{}' already exists", area_for_closure.id);
            }
            areas.push(area_for_closure.clone());
            Ok(area_for_closure)
        })
        .await
        .map_err(map_home_mutation_err)?;

    sync_bundle_after_mutation(&state, bundle).await?;
    Ok((StatusCode::CREATED, Json(json!({ "area": inserted }))))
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
    let id_clone = id;
    let area_clone = area;
    let (bundle, saved) = state
        .home
        .mutate_areas(move |areas| {
            let Some(existing) = areas.iter_mut().find(|a| a.id == id_clone) else {
                anyhow::bail!("NOT_FOUND:area not found");
            };
            *existing = area_clone.clone();
            Ok(area_clone)
        })
        .await
        .map_err(map_home_mutation_err)?;

    sync_bundle_after_mutation(&state, bundle).await?;
    Ok(Json(json!({ "area": saved })))
}

pub async fn delete_area(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    user.require_permission(PERM_DEVICES_MANAGE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let (bundle, ()) = state
        .home
        .mutate_areas(move |areas| {
            let before = areas.len();
            areas.retain(|a| a.id != id);
            if areas.len() == before {
                anyhow::bail!("NOT_FOUND:area not found");
            }
            Ok(())
        })
        .await
        .map_err(map_home_mutation_err)?;

    sync_bundle_after_mutation(&state, bundle).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn sync_bundle_after_mutation(
    state: &AppState,
    bundle: homemanager_core::home::HomeBundle,
) -> Result<(), ApiError> {
    state
        .store
        .sync_areas(&bundle.areas)
        .await
        .map_err(|e| ApiError::internal(e.context("failed to sync areas")))?;
    state.registry.apply_home(bundle).await;
    Ok(())
}

#[allow(clippy::needless_pass_by_value)]
fn map_home_mutation_err(err: anyhow::Error) -> ApiError {
    let msg = err.to_string();
    if let Some(rest) = msg.strip_prefix("CONFLICT:") {
        ApiError::conflict(rest.to_string())
    } else if let Some(rest) = msg.strip_prefix("NOT_FOUND:") {
        ApiError::not_found(rest.to_string())
    } else {
        ApiError::bad_request(msg)
    }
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

pub async fn get_device(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_DEVICES_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let device = state
        .registry
        .get_device(&id)
        .await
        .ok_or_else(|| ApiError::not_found(format!("device '{id}' not found")))?;
    let entities: Vec<_> = state
        .registry
        .list_entities()
        .await
        .into_iter()
        .filter(|e| e.device_id == id)
        .collect();
    Ok(Json(json!({ "device": device, "entities": entities })))
}

async fn resolve_area_patch(state: &AppState, val: &Value) -> Result<Option<String>, ApiError> {
    match val {
        Value::Null => Ok(None),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            let areas = state.registry.list_areas().await;
            if !areas.iter().any(|a| a.id == trimmed) {
                return Err(ApiError::validation(format!("unknown area '{trimmed}'"))
                    .field("areaId", "not found"));
            }
            Ok(Some(trimmed.to_string()))
        }
        _ => {
            Err(ApiError::validation("areaId must be a string or null").field("areaId", "invalid"))
        }
    }
}

pub async fn update_device(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<UpdateDeviceBody>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_DEVICES_MANAGE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let mut device = state
        .registry
        .get_device(&id)
        .await
        .ok_or_else(|| ApiError::not_found(format!("device '{id}' not found")))?;

    let before = device.clone();
    if let Some(ref name) = body.name {
        if name.trim().is_empty() {
            return Err(
                ApiError::validation("device name must not be empty").field("name", "empty")
            );
        }
        device.name = name.trim().to_string();
    }
    if let Some(ref area_val) = body.area_id {
        device.area_id = resolve_area_patch(&state, area_val).await?;
    }

    // Only what was changed counts as a choice; the rest may still follow the bridge.
    let renamed = before.name != device.name;
    let moved = before.area_id != device.area_id;
    naming::mark_device(&mut device, renamed, moved);

    state
        .store
        .upsert_device(&device)
        .await
        .map_err(ApiError::internal)?;
    state.registry.upsert_device(device.clone()).await;
    // Its readings and switches carry the name and the room of the device.
    for mut entity in state.registry.list_entities().await {
        if entity.device_id == device.id && naming::follow_device(&mut entity, &before, &device) {
            state
                .store
                .upsert_entity(&entity)
                .await
                .map_err(ApiError::internal)?;
            state.registry.upsert_entity(entity).await;
        }
    }
    Ok(Json(json!({ "device": device })))
}

pub async fn delete_device(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    user.require_permission(PERM_DEVICES_MANAGE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let deleted_store = state
        .store
        .delete_device(&id)
        .await
        .map_err(ApiError::internal)?;
    let deleted_reg = state.registry.remove_device(&id).await;
    if !deleted_store && !deleted_reg {
        return Err(ApiError::not_found(format!("device '{id}' not found")));
    }
    Ok(StatusCode::NO_CONTENT)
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

pub async fn get_entity(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_DEVICES_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let entity = state
        .registry
        .get_entity(&id)
        .await
        .ok_or_else(|| ApiError::not_found(format!("entity '{id}' not found")))?;
    Ok(Json(json!({ "entity": entity })))
}

pub async fn update_entity(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<UpdateEntityBody>,
) -> Result<Json<Value>, ApiError> {
    if body.energy_role.is_some() {
        user.require_permission(PERM_ENERGY_MANAGE)
            .map_err(|e| ApiError::forbidden(e.to_string()))?;
    }
    if body.name.is_some() || body.area_id.is_some() {
        user.require_permission(PERM_DEVICES_MANAGE)
            .map_err(|e| ApiError::forbidden(e.to_string()))?;
    }
    if body.name.is_none() && body.area_id.is_none() && body.energy_role.is_none() {
        user.require_permission(PERM_DEVICES_MANAGE)
            .map_err(|e| ApiError::forbidden(e.to_string()))?;
    }

    let mut entity = state
        .registry
        .get_entity(&id)
        .await
        .ok_or_else(|| ApiError::not_found(format!("entity '{id}' not found")))?;

    if let Some(ref name) = body.name {
        if name.trim().is_empty() {
            return Err(
                ApiError::validation("entity name must not be empty").field("name", "empty")
            );
        }
        let name = name.trim();
        let renamed = entity.name != name;
        naming::mark_entity(&mut entity, renamed, false);
        entity.name = name.to_string();
    }
    if let Some(ref area_val) = body.area_id {
        let area = resolve_area_patch(&state, area_val).await?;
        let moved = entity.area_id != area;
        naming::mark_entity(&mut entity, false, moved);
        entity.area_id = area;
    }
    if let Some(ref role_val) = body.energy_role {
        if !entity.attributes.is_object() {
            entity.attributes = json!({});
        }
        if let Some(obj) = entity.attributes.as_object_mut() {
            match role_val {
                Value::Null => {
                    obj.remove("energy_role");
                }
                Value::String(s) if s.trim().is_empty() => {
                    obj.remove("energy_role");
                }
                Value::String(s)
                    if matches!(
                        s.as_str(),
                        "home" | "solar" | "grid" | "battery" | "battery_soc"
                    ) =>
                {
                    obj.insert("energy_role".to_string(), json!(s));
                }
                _ => {
                    return Err(ApiError::validation(
                        "energyRole must be one of home, solar, grid, battery, battery_soc, or null",
                    )
                    .field("energyRole", "invalid"));
                }
            }
        }
    }

    state
        .store
        .upsert_entity(&entity)
        .await
        .map_err(ApiError::internal)?;
    state.registry.upsert_entity(entity.clone()).await;
    Ok(Json(json!({ "entity": entity })))
}

pub async fn delete_entity(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    user.require_permission(PERM_DEVICES_MANAGE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let deleted_store = state
        .store
        .delete_entity(&id)
        .await
        .map_err(ApiError::internal)?;
    let deleted_reg = state.registry.remove_entity(&id).await;
    if !deleted_store && !deleted_reg {
        return Err(ApiError::not_found(format!("entity '{id}' not found")));
    }
    Ok(StatusCode::NO_CONTENT)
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

pub async fn batch_command_entities(
    user: Principal,
    State(state): State<AppState>,
    Json(body): Json<BatchCommandBody>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_DEVICES_CONTROL)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    if body.commands.is_empty() || body.commands.len() > 100 {
        return Err(
            ApiError::validation("commands must contain between 1 and 100 entries")
                .field("commands", "invalid count"),
        );
    }

    let mut results = Vec::with_capacity(body.commands.len());
    for item in body.commands {
        let entity_id = item.entity_id;
        let cmd = EntityCommand {
            entity_id: entity_id.clone(),
            action: item.action,
            params: item.params,
        };
        match state.bridges.execute_command(cmd).await {
            Ok(entity) => results.push(json!({
                "entityId": entity_id,
                "ok": true,
                "entity": entity
            })),
            Err(err) => results.push(json!({
                "entityId": entity_id,
                "ok": false,
                "error": err.to_string()
            })),
        }
    }
    Ok(Json(json!({ "results": results })))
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
