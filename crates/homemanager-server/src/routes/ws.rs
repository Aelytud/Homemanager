use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::IntoResponse;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;

use homemanager_core::automation::CommandExecutor;
use homemanager_core::model::EntityCommand;

use kronos_auth::Principal;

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
    _user: Principal,
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: AppState) {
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
