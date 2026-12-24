//! What is in the network and could be connected.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use homemanager_bridges::AddDiscovered;
use homemanager_core::rbac::{PERM_BRIDGES_MANAGE, PERM_BRIDGES_READ};
use kronos_auth::Principal;
use kronos_http::ApiError;
use serde::Deserialize;
use serde_json::{Value, json};
use tracing::warn;

use crate::state::AppState;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ScanBody {
    /// Private networks such as `192.168.1.0/24`; empty takes the suggested ones.
    pub networks: Vec<String>,
}

fn allow(user: &Principal, permission: &str) -> Result<(), ApiError> {
    user.require_permission(permission)
        .map_err(|e| ApiError::forbidden(e.to_string()))
}

pub async fn list(user: Principal, State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    allow(&user, PERM_BRIDGES_READ)?;
    let d = state.bridges.discovery();
    Ok(Json(json!({
        "items": state.bridges.discovered().await,
        "scanning": d.scanning(),
        "lastScan": d.last_scan().await,
        "networks": state.bridges.discovery_networks().await,
    })))
}

/// Starts a search and returns at once; `GET` says when it is done.
pub async fn scan(
    user: Principal,
    State(state): State<AppState>,
    Json(body): Json<ScanBody>,
) -> Result<Json<Value>, ApiError> {
    allow(&user, PERM_BRIDGES_MANAGE)?;
    let networks = if body.networks.is_empty() {
        state.bridges.discovery_networks().await
    } else {
        body.networks
    };
    homemanager_bridges::discovery::check_networks(&networks)
        .map_err(|e| ApiError::validation(e.to_string()).field("networks", "invalid"))?;
    let discovery = Arc::clone(state.bridges.discovery());
    tokio::spawn(async move {
        discovery.look_around().await;
        if let Err(err) = discovery.scan(&networks).await {
            warn!(error = %err, "network search failed");
        }
    });
    Ok(Json(json!({ "scanning": true })))
}

pub async fn add(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<AddDiscovered>,
) -> Result<Json<Value>, ApiError> {
    allow(&user, PERM_BRIDGES_MANAGE)?;
    let info = state
        .bridges
        .add_discovered(&id, body)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(Json(json!({ "bridge": info })))
}
