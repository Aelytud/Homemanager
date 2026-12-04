use axum::Json;
use axum::extract::{Path, Query, State};
use serde::Deserialize;
use serde_json::{Value, json};

use homemanager_core::automation::CommandExecutor;
use homemanager_core::model::{EntityCommand, HistoryRange};

use crate::auth::AuthUser;
use crate::error::ApiError;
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

pub async fn list_areas(_user: AuthUser, State(state): State<AppState>) -> Json<Value> {
    let areas = state.registry.list_areas().await;
    Json(json!({ "areas": areas }))
}

pub async fn list_devices(_user: AuthUser, State(state): State<AppState>) -> Json<Value> {
    let devices = state.registry.list_devices().await;
    Json(json!({ "devices": devices }))
}

pub async fn list_entities(_user: AuthUser, State(state): State<AppState>) -> Json<Value> {
    let entities = state.registry.list_entities().await;
    Json(json!({ "entities": entities }))
}

pub async fn command_entity(
    _user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<CommandBody>,
) -> Result<Json<Value>, ApiError> {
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
    _user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<HistoryQuery>,
) -> Result<Json<Value>, ApiError> {
    let range = HistoryRange::from_str_param(&q.range);
    let points = state
        .store
        .query_history(&id, range)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(json!({ "entity_id": id, "points": points })))
}
