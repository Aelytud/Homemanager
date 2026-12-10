use axum::Json;
use axum::extract::State;
use chrono::Utc;
use serde::Deserialize;

use homemanager_core::energy::{DashboardLayout, DashboardWidget, default_home_widgets};
use homemanager_core::rbac::{PERM_HOME_DASHBOARD_EDIT, PERM_HOME_READ};

use kronos_auth::Principal;
use kronos_http::ApiError;

use crate::state::AppState;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDashboardBody {
    pub widgets: Vec<DashboardWidget>,
}

pub async fn get_home_dashboard(
    user: Principal,
    State(state): State<AppState>,
) -> Result<Json<DashboardLayout>, ApiError> {
    user.require_permission(PERM_HOME_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;

    let saved = state
        .store
        .get_dashboard_layout(&user.subject, "home")
        .await
        .map_err(ApiError::internal)?;

    Ok(Json(saved.unwrap_or_else(|| DashboardLayout {
        dashboard_id: "home".to_string(),
        widgets: default_home_widgets(),
        updated_at: Utc::now(),
    })))
}

pub async fn save_home_dashboard(
    user: Principal,
    State(state): State<AppState>,
    Json(mut body): Json<SaveDashboardBody>,
) -> Result<Json<DashboardLayout>, ApiError> {
    user.require_permission(PERM_HOME_DASHBOARD_EDIT)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;

    if body.widgets.is_empty() || body.widgets.len() > 24 {
        return Err(
            ApiError::validation("dashboard must have between 1 and 24 widgets")
                .field("widgets", "invalid count"),
        );
    }
    for w in &mut body.widgets {
        if w.id.trim().is_empty() || w.kind.trim().is_empty() {
            return Err(ApiError::validation("every widget requires an id and kind")
                .field("widgets", "missing id or kind"));
        }
        w.span = w.span.clamp(2, 12);
    }

    let layout = DashboardLayout {
        dashboard_id: "home".to_string(),
        widgets: body.widgets,
        updated_at: Utc::now(),
    };
    let saved = state
        .store
        .save_dashboard_layout(&user.subject, &layout)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(saved))
}

pub async fn reset_home_dashboard(
    user: Principal,
    State(state): State<AppState>,
) -> Result<Json<DashboardLayout>, ApiError> {
    user.require_permission(PERM_HOME_DASHBOARD_EDIT)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;

    let layout = DashboardLayout {
        dashboard_id: "home".to_string(),
        widgets: default_home_widgets(),
        updated_at: Utc::now(),
    };
    let saved = state
        .store
        .save_dashboard_layout(&user.subject, &layout)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(saved))
}
