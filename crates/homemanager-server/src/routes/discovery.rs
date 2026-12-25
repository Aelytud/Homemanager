//! What is in the network and could be connected.

use axum::Json;
use axum::extract::{Path, State};
use homemanager_bridges::AddDiscovered;
use homemanager_bridges::discovery::{Found, parse_network};
use homemanager_core::naming::{META_NEW, guess_room};
use homemanager_core::rbac::{PERM_BRIDGES_MANAGE, PERM_BRIDGES_READ};
use kronos_auth::Principal;
use kronos_http::{ApiError, ClientIp};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::state::AppState;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ScanBody {
    /// Private networks such as `192.168.1.0/24` on top of the ones found automatically.
    pub networks: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsBody {
    pub enabled: bool,
    #[serde(default)]
    pub networks: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
}

fn allow(user: &Principal, permission: &str) -> Result<(), ApiError> {
    user.require_permission(permission)
        .map_err(|e| ApiError::forbidden(e.to_string()))
}

async fn answer(state: &AppState) -> Value {
    let d = state.bridges.discovery();
    let settings = d.settings().await;
    let areas = state.registry.list_areas().await;
    let show = |f: Found| {
        let room = guess_room(&f.name, &areas);
        let mut v = json!(f);
        v["room"] = json!(room);
        v
    };
    let (ignored, items): (Vec<Found>, Vec<Found>) = state
        .bridges
        .discovered()
        .await
        .into_iter()
        .partition(|f| settings.ignored.contains_key(&f.id));
    // Rooms for devices that just joined and have none yet.
    let mut rooms = Map::new();
    for dev in state.registry.list_devices().await {
        if dev.area_id.is_none()
            && dev.metadata.get(META_NEW) == Some(&json!(true))
            && let Some(room) = guess_room(&dev.name, &areas)
        {
            rooms.insert(dev.id, json!(room));
        }
    }
    let (done, total) = d.progress();
    let cfg = d.config();
    json!({
        "items": items.into_iter().map(show).collect::<Vec<_>>(),
        "ignored": ignored.into_iter().map(show).collect::<Vec<_>>(),
        "rooms": rooms,
        "enabled": d.enabled().await,
        "scanning": d.scanning(),
        "progress": { "done": done, "total": total },
        "lastScan": d.last_scan().await,
        "nextScan": d.next_scan().await,
        "searched": d.searched().await,
        "settings": { "networks": settings.networks, "exclude": settings.exclude },
        // Set in the configuration file, so it cannot be changed here.
        "fixed": {
            "off": !cfg.enabled,
            "automatic": cfg.automatic,
            "networks": cfg.networks,
            "exclude": cfg.exclude
        },
    })
}

pub async fn list(
    user: Principal,
    ClientIp(ip): ClientIp,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    allow(&user, PERM_BRIDGES_READ)?;
    state.bridges.discovery().saw_browser(ip).await;
    Ok(Json(answer(&state).await))
}

/// Starts a search and returns at once; `GET` says when it is done.
pub async fn scan(
    user: Principal,
    State(state): State<AppState>,
    Json(body): Json<ScanBody>,
) -> Result<Json<Value>, ApiError> {
    allow(&user, PERM_BRIDGES_MANAGE)?;
    if !state.bridges.discovery().enabled().await {
        return Err(ApiError::conflict("the network search is turned off"));
    }
    let mut extra = Vec::new();
    for n in body.networks.iter().filter(|n| !n.trim().is_empty()) {
        extra.push(
            parse_network(n)
                .map_err(|e| ApiError::validation(e.to_string()).field("networks", "invalid"))?,
        );
    }
    if extra.len() > 8 {
        return Err(
            ApiError::validation("at most 8 networks at once").field("networks", "too many")
        );
    }
    state.bridges.search(extra);
    Ok(Json(json!({ "scanning": true })))
}

pub async fn settings(
    user: Principal,
    State(state): State<AppState>,
    Json(body): Json<SettingsBody>,
) -> Result<Json<Value>, ApiError> {
    allow(&user, PERM_BRIDGES_MANAGE)?;
    state
        .bridges
        .discovery()
        .configure(!body.enabled, body.networks, body.exclude)
        .await
        .map_err(|e| ApiError::validation(e.to_string()))?;
    Ok(Json(answer(&state).await))
}

pub async fn ignore(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    allow(&user, PERM_BRIDGES_MANAGE)?;
    state.bridges.discovery().ignore(&id, true).await;
    Ok(Json(answer(&state).await))
}

pub async fn unignore(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    allow(&user, PERM_BRIDGES_MANAGE)?;
    state.bridges.discovery().ignore(&id, false).await;
    Ok(Json(answer(&state).await))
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
