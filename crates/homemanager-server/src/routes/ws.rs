use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;

use homemanager_core::automation::CommandExecutor;
use homemanager_core::model::EntityCommand;
use homemanager_core::rbac::{PERM_DEVICES_CONTROL, PERM_HOME_READ};

use kronos_auth::Principal;
use kronos_http::ApiError;

use crate::state::AppState;

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum ClientWsFrame {
    Command {
        entity_id: String,
        action: String,
        #[serde(default)]
        params: serde_json::Value,
    },
}

struct WsClientGuard;

impl WsClientGuard {
    fn enter() -> Self {
        metrics::gauge!("homemanager_ws_active_clients").increment(1.0);
        Self
    }
}

impl Drop for WsClientGuard {
    fn drop(&mut self) {
        metrics::gauge!("homemanager_ws_active_clients").decrement(1.0);
    }
}

pub async fn ws_handler(
    user: Principal,
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> Result<Response, ApiError> {
    user.require_permission(PERM_HOME_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;
    let can_control = user.has_permission(PERM_DEVICES_CONTROL);
    Ok(ws
        .on_upgrade(move |socket| handle_socket(socket, state, can_control))
        .into_response())
}

async fn handle_socket(socket: WebSocket, state: AppState, can_control: bool) {
    let _guard = WsClientGuard::enter();
    let (mut sender, mut receiver) = socket.split();
    let mut rx = state.registry.bus().subscribe();

    let send_task = tokio::spawn(async move {
        while let Ok(event) = rx.recv().await {
            if let Ok(json_str) = serde_json::to_string(&event)
                && sender.send(Message::Text(json_str.into())).await.is_err()
            {
                break;
            }
        }
    });

    while let Some(Ok(frame)) = receiver.next().await {
        if let Message::Text(txt) = frame
            && let Ok(ClientWsFrame::Command {
                entity_id,
                action,
                params,
            }) = serde_json::from_str::<ClientWsFrame>(&txt)
            && can_control
        {
            let _ = state
                .bridges
                .execute_command(EntityCommand {
                    entity_id,
                    action,
                    params,
                })
                .await;
        }
    }

    send_task.abort();
}
