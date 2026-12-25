use std::time::Duration;

use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::mpsc;

use homemanager_core::automation::CommandExecutor;
use homemanager_core::model::{EntityCommand, HomemanagerEvent};
use homemanager_core::rbac::{
    PERM_AUTOMATIONS_READ, PERM_BRIDGES_READ, PERM_DEVICES_CONTROL, PERM_DEVICES_READ,
    PERM_HOME_READ, PERM_LOGS_READ,
};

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

#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy)]
struct WsPerms {
    control: bool,
    devices: bool,
    bridges: bool,
    automations: bool,
    logs: bool,
}

impl WsPerms {
    fn allows_event(self, event: &HomemanagerEvent) -> bool {
        match event {
            HomemanagerEvent::StateChanged { .. } | HomemanagerEvent::DeviceUpdated { .. } => {
                self.devices
            }
            HomemanagerEvent::BridgeStatus { .. } | HomemanagerEvent::DiscoveryChanged => {
                self.bridges
            }
            HomemanagerEvent::AutomationTriggered { .. }
            | HomemanagerEvent::SceneActivated { .. } => self.automations,
            HomemanagerEvent::ConfigReloaded { file } => match file.as_str() {
                "areas" | "areas.yaml" => self.devices,
                _ => self.automations,
            },
            HomemanagerEvent::LogEvent { .. } => self.logs,
        }
    }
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
    let perms = WsPerms {
        control: user.has_permission(PERM_DEVICES_CONTROL),
        devices: user.has_permission(PERM_DEVICES_READ),
        bridges: user.has_permission(PERM_BRIDGES_READ),
        automations: user.has_permission(PERM_AUTOMATIONS_READ),
        logs: user.has_permission(PERM_LOGS_READ),
    };
    Ok(ws
        .on_upgrade(move |socket| handle_socket(socket, state, perms))
        .into_response())
}

async fn handle_socket(socket: WebSocket, state: AppState, perms: WsPerms) {
    let _guard = WsClientGuard::enter();
    let (mut sender, mut receiver) = socket.split();
    let (out_tx, mut out_rx) = mpsc::channel::<Message>(128);
    let mut rx = state.registry.bus().subscribe();

    let writer_task = tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            if sender.send(msg).await.is_err() {
                break;
            }
        }
    });

    let bus_tx = out_tx.clone();
    let event_task = tokio::spawn(async move {
        let mut ping = tokio::time::interval(Duration::from_secs(25));
        loop {
            tokio::select! {
                _ = ping.tick() => {
                    if bus_tx.send(Message::Ping(Vec::new().into())).await.is_err() {
                        break;
                    }
                }
                res = rx.recv() => {
                    match res {
                        Ok(event) => {
                            if perms.allows_event(&event)
                                && let Ok(json_str) = serde_json::to_string(&event)
                                && bus_tx.send(Message::Text(json_str.into())).await.is_err()
                            {
                                break;
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                            let notice = json!({ "type": "lagged", "skipped": n }).to_string();
                            if bus_tx.send(Message::Text(notice.into())).await.is_err() {
                                break;
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
        }
    });

    while let Some(Ok(frame)) = receiver.next().await {
        match frame {
            Message::Text(txt) => {
                if let Ok(ClientWsFrame::Command {
                    entity_id,
                    action,
                    params,
                }) = serde_json::from_str::<ClientWsFrame>(&txt)
                {
                    if !perms.control {
                        let msg = json!({
                            "type": "command_result",
                            "ok": false,
                            "entityId": entity_id,
                            "error": "missing permission devices.control"
                        })
                        .to_string();
                        let _ = out_tx.send(Message::Text(msg.into())).await;
                        continue;
                    }
                    let res = state
                        .bridges
                        .execute_command(EntityCommand {
                            entity_id: entity_id.clone(),
                            action,
                            params,
                        })
                        .await;
                    let ack = match res {
                        Ok(entity) => json!({
                            "type": "command_result",
                            "ok": true,
                            "entityId": entity.id,
                            "state": entity.state
                        }),
                        Err(err) => json!({
                            "type": "command_result",
                            "ok": false,
                            "entityId": entity_id,
                            "error": err.to_string()
                        }),
                    };
                    if out_tx
                        .send(Message::Text(ack.to_string().into()))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            }
            Message::Ping(bytes) => {
                let _ = out_tx.send(Message::Pong(bytes)).await;
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    event_task.abort();
    writer_task.abort();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_reloaded_routes_areas_to_devices_and_others_to_automations() {
        let dev_only = WsPerms {
            control: false,
            devices: true,
            bridges: false,
            automations: false,
            logs: false,
        };
        let auto_only = WsPerms {
            control: false,
            devices: false,
            bridges: false,
            automations: true,
            logs: false,
        };

        let areas_ev = HomemanagerEvent::ConfigReloaded {
            file: "areas".to_string(),
        };
        let areas_yaml_ev = HomemanagerEvent::ConfigReloaded {
            file: "areas.yaml".to_string(),
        };
        let auto_ev = HomemanagerEvent::ConfigReloaded {
            file: "automations".to_string(),
        };

        assert!(dev_only.allows_event(&areas_ev));
        assert!(dev_only.allows_event(&areas_yaml_ev));
        assert!(!dev_only.allows_event(&auto_ev));

        assert!(!auto_only.allows_event(&areas_ev));
        assert!(auto_only.allows_event(&auto_ev));
    }
}
