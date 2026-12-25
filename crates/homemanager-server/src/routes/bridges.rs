use axum::Json;
use axum::extract::{Path, State};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{Value, json};

use homemanager_core::model::{BridgeConfigRecord, PairingRequest, Protocol};
use homemanager_core::rbac::{PERM_BRIDGES_MANAGE, PERM_BRIDGES_READ};

use kronos_auth::Principal;
use kronos_http::ApiError;

use crate::state::AppState;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBridgeConfigBody {
    pub enabled: bool,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub config: Value,
}

pub async fn list_bridges(
    user: Principal,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_BRIDGES_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let bridges = state.registry.list_bridges().await;
    Ok(Json(json!({ "bridges": bridges })))
}

pub async fn list_bridge_configs(
    user: Principal,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_BRIDGES_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let configs = state.bridges.default_config_records().await;
    Ok(Json(json!({ "configs": configs })))
}

pub async fn update_bridge_config(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<UpdateBridgeConfigBody>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_BRIDGES_MANAGE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;

    let protocol = match id.as_str() {
        "matter" => Protocol::Matter,
        "zigbee_mqtt" => Protocol::Zigbee,
        "zwave" => Protocol::Zwave,
        "esphome" => Protocol::Esphome,
        "nut" => Protocol::Nut,
        _ => return Err(ApiError::not_found(format!("unknown bridge '{id}'"))),
    };

    let rec = BridgeConfigRecord {
        id: id.clone(),
        protocol,
        endpoint: body.endpoint,
        enabled: body.enabled,
        config: if body.config.is_null() {
            json!({})
        } else {
            body.config
        },
        updated_at: Utc::now(),
    };

    let info = state
        .bridges
        .reload_bridge(rec)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    state
        .registry
        .append_log(
            "info",
            &id,
            format!("Bridge configuration updated (enabled={})", info.enabled),
        )
        .await;
    Ok(Json(json!({ "bridge": info })))
}

pub async fn delete_bridge_config(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_BRIDGES_MANAGE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    if !matches!(
        id.as_str(),
        "matter" | "zigbee_mqtt" | "zwave" | "esphome" | "nut"
    ) {
        return Err(ApiError::not_found(format!("unknown bridge '{id}'")));
    }
    let info = state
        .bridges
        .remove_bridge_override(&id)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(Json(json!({ "bridge": info })))
}

/// Tries the connection again right now.
pub async fn retry_bridge(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_BRIDGES_MANAGE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let info = state
        .bridges
        .retry_bridge(&id)
        .await
        .map_err(|e| ApiError::not_found(e.to_string()))?;
    Ok(Json(json!({ "bridge": info })))
}

pub async fn pair_bridge(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PairingRequest>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_BRIDGES_MANAGE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let resp = state
        .bridges
        .start_pairing(&id, req)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    state
        .registry
        .append_log("info", &id, resp.message.clone())
        .await;
    Ok(Json(json!({ "pairing": resp })))
}

pub async fn get_topology(
    user: Principal,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    user.require_permission(PERM_BRIDGES_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let topology = state.registry.merged_topology().await;
    Ok(Json(json!({ "topology": topology })))
}
