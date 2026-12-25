//! Dashboards: every user has `home` and may add more tabs. Each tab is a titled grid of cards.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use homemanager_core::designer::{
    Home, Options, Proposal, Style, Wish, arrange, default_widgets, missing, propose,
};
use homemanager_core::energy::{DashboardLayout, DashboardWidget, HOME_DASHBOARD_ID};
use homemanager_core::model::{Area, AutomationDef, Entity, SceneDef};
use homemanager_core::naming::{META_JOINED, META_NEW};
use homemanager_core::rbac::{PERM_HOME_DASHBOARD_EDIT, PERM_HOME_READ};

use kronos_auth::Principal;
use kronos_http::ApiError;

use crate::state::AppState;

const MAX_DASHBOARDS: usize = 12;
const MAX_WIDGETS: usize = 96;
/// Devices that joined longer ago were left out on purpose.
const NEW_DAYS: i64 = 30;
const MAX_TITLE: usize = 40;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateDashboardBody {
    pub title: String,
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDashboardBody {
    pub widgets: Vec<DashboardWidget>,
    #[serde(default)]
    pub title: Option<String>,
    /// Absent keeps the icon; an empty string clears it.
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub position: Option<i32>,
}

/// Everything the layout needs, read once per request.
struct Inventory {
    areas: Vec<Area>,
    entities: Vec<Entity>,
    scenes: Vec<SceneDef>,
    automations: Vec<AutomationDef>,
}

impl Inventory {
    async fn load(state: &AppState) -> Self {
        Self {
            areas: state.registry.list_areas().await,
            entities: state.registry.list_entities().await,
            scenes: state.registry.list_scenes().await,
            automations: state.registry.list_automations().await,
        }
    }

    fn home(&self) -> Home<'_> {
        Home {
            areas: &self.areas,
            entities: &self.entities,
            scenes: &self.scenes,
            automations: &self.automations,
        }
    }
}

/// `home` as long as nobody has arranged it: laid out from what is there right now.
async fn automatic_home(state: &AppState) -> DashboardLayout {
    let inventory = Inventory::load(state).await;
    DashboardLayout {
        dashboard_id: HOME_DASHBOARD_ID.to_string(),
        title: "Home".to_string(),
        icon: None,
        position: 0,
        widgets: default_widgets(&inventory.home()),
        updated_at: Utc::now(),
        automatic: true,
    }
}

fn read(user: &Principal) -> Result<(), ApiError> {
    user.require_permission(PERM_HOME_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))
}

fn edit(user: &Principal) -> Result<(), ApiError> {
    user.require_permission(PERM_HOME_DASHBOARD_EDIT)
        .map_err(|e| ApiError::forbidden(e.to_string()))
}

fn clean_title(title: &str) -> Result<String, ApiError> {
    let t = title.trim();
    if t.is_empty() || t.chars().count() > MAX_TITLE {
        return Err(ApiError::validation(format!(
            "a dashboard needs a name of 1 to {MAX_TITLE} characters"
        ))
        .field("title", "invalid length"));
    }
    Ok(t.to_string())
}

fn clean_widgets(widgets: &mut [DashboardWidget]) -> Result<(), ApiError> {
    if widgets.len() > MAX_WIDGETS {
        return Err(
            ApiError::validation(format!("a dashboard holds at most {MAX_WIDGETS} cards"))
                .field("widgets", "too many"),
        );
    }
    for w in widgets.iter_mut() {
        if w.id.trim().is_empty() || w.kind.trim().is_empty() {
            return Err(ApiError::validation("every card requires an id and kind")
                .field("widgets", "missing id or kind"));
        }
        w.span = w.span.clamp(2, 12);
    }
    Ok(())
}

/// The user's dashboards in tab order; `home` is always there, saved or not.
async fn all(state: &AppState, subject: &str) -> Result<Vec<DashboardLayout>, ApiError> {
    let mut list = state
        .store
        .list_dashboard_layouts(subject)
        .await
        .map_err(ApiError::internal)?;
    if !list.iter().any(|d| d.dashboard_id == HOME_DASHBOARD_ID) {
        list.insert(0, automatic_home(state).await);
    }
    Ok(list)
}

async fn one(state: &AppState, subject: &str, id: &str) -> Result<DashboardLayout, ApiError> {
    match state
        .store
        .get_dashboard_layout(subject, id)
        .await
        .map_err(ApiError::internal)?
    {
        Some(d) => Ok(d),
        None if id == HOME_DASHBOARD_ID => Ok(automatic_home(state).await),
        None => Err(ApiError::not_found("dashboard not found")),
    }
}

pub async fn list_dashboards(
    user: Principal,
    State(state): State<AppState>,
) -> Result<Json<Vec<DashboardLayout>>, ApiError> {
    read(&user)?;
    Ok(Json(all(&state, &user.subject).await?))
}

pub async fn create_dashboard(
    user: Principal,
    State(state): State<AppState>,
    Json(body): Json<CreateDashboardBody>,
) -> Result<(StatusCode, Json<DashboardLayout>), ApiError> {
    edit(&user)?;
    let title = clean_title(&body.title)?;
    let existing = all(&state, &user.subject).await?;
    if existing.len() >= MAX_DASHBOARDS {
        return Err(ApiError::conflict(format!(
            "you can have at most {MAX_DASHBOARDS} dashboards"
        )));
    }
    let layout = DashboardLayout {
        dashboard_id: format!("d-{}", &Uuid::new_v4().simple().to_string()[..10]),
        title,
        icon: body.icon.filter(|i| !i.trim().is_empty()),
        position: existing.iter().map(|d| d.position).max().unwrap_or(0) + 1,
        widgets: Vec::new(),
        updated_at: Utc::now(),
        automatic: false,
    };
    let saved = state
        .store
        .save_dashboard_layout(&user.subject, &layout)
        .await
        .map_err(ApiError::internal)?;
    Ok((StatusCode::CREATED, Json(saved)))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct DesignBody {
    pub options: Options,
    /// Plain words on top of the options, e.g. "the office first, no automations".
    pub wish: String,
    /// Ask the configured AI for one more proposal.
    pub ai: bool,
    /// What the AI proposal is mostly for.
    pub style: Style,
}

/// Proposes several layouts for a dashboard. Nothing is saved; the person looks at them first.
pub async fn design_dashboard(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<DesignBody>,
) -> Result<Json<Value>, ApiError> {
    edit(&user)?;
    one(&state, &user.subject, &id).await?;
    let text = body.wish.trim();
    if text.chars().count() > 500 {
        return Err(
            ApiError::validation("a wish has at most 500 characters").field("wish", "too long")
        );
    }
    let inventory = Inventory::load(&state).await;
    let home = inventory.home();
    let wish = Wish::read(text, &home);
    let mut options = body.options;
    options.merge(&wish.options);
    let mut proposals = propose(&home, &options);
    let mut note = String::new();
    if body.ai {
        let (cards, said) = crate::ai::propose(&state.config.ai, &home, body.style, text)
            .await
            .map_err(|e| {
                tracing::warn!(error = %e, "AI layout failed");
                ApiError::bad_request(e.to_string())
            })?;
        let cards = cards
            .into_iter()
            .filter(|c| !options.without.contains(&c.key()))
            .collect();
        let widgets = arrange(cards, &home);
        if widgets.is_empty() {
            return Err(ApiError::bad_request(
                "the AI proposed nothing that this home can show",
            ));
        }
        note.clone_from(&said);
        proposals.insert(
            0,
            Proposal {
                id: "ai".to_string(),
                title: "From the AI".to_string(),
                description: said,
                widgets,
                groups: Vec::new(),
            },
        );
    }
    Ok(Json(json!({
        "proposals": proposals,
        "wish": wish,
        "note": note,
    })))
}

/// Devices that joined lately and that the dashboard does not show, with cards for them.
pub async fn missing_devices(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    read(&user)?;
    let layout = one(&state, &user.subject, &id).await?;
    // An automatic page takes new devices in by itself.
    if layout.automatic {
        return Ok(Json(json!({ "devices": [], "widgets": [] })));
    }
    // What was there when the page was arranged last was left out on purpose.
    let since = (Utc::now() - chrono::Duration::days(NEW_DAYS)).max(layout.updated_at);
    let devices: Vec<_> = state
        .registry
        .list_devices()
        .await
        .into_iter()
        .filter(|d| {
            let joined = d
                .metadata
                .get(META_JOINED)
                .and_then(Value::as_str)
                .and_then(|t| t.parse::<chrono::DateTime<Utc>>().ok());
            // While it still waits for a name and a room, the Devices page asks for those first.
            joined.is_some_and(|t| t > since) && d.metadata.get(META_NEW) != Some(&json!(true))
        })
        .collect();
    let inventory = Inventory::load(&state).await;
    let (left, widgets) = missing(&inventory.home(), &devices, &layout.widgets);
    let left: Vec<Value> = left
        .iter()
        .map(|d| json!({ "id": d.id, "name": d.name }))
        .collect();
    Ok(Json(json!({ "devices": left, "widgets": widgets })))
}

pub async fn get_dashboard(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<DashboardLayout>, ApiError> {
    read(&user)?;
    Ok(Json(one(&state, &user.subject, &id).await?))
}

pub async fn save_dashboard(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(mut body): Json<SaveDashboardBody>,
) -> Result<Json<DashboardLayout>, ApiError> {
    edit(&user)?;
    let current = one(&state, &user.subject, &id).await?;
    clean_widgets(&mut body.widgets)?;
    let layout = DashboardLayout {
        dashboard_id: current.dashboard_id,
        title: match body.title {
            Some(t) => clean_title(&t)?,
            None => current.title,
        },
        icon: match body.icon {
            Some(i) => Some(i).filter(|i| !i.trim().is_empty()),
            None => current.icon,
        },
        position: body.position.unwrap_or(current.position),
        widgets: body.widgets,
        updated_at: Utc::now(),
        automatic: false,
    };
    let saved = state
        .store
        .save_dashboard_layout(&user.subject, &layout)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(saved))
}

/// Lets `home` arrange itself again; empties any other dashboard.
pub async fn reset_dashboard(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<DashboardLayout>, ApiError> {
    edit(&user)?;
    let current = one(&state, &user.subject, &id).await?;
    if id == HOME_DASHBOARD_ID {
        state
            .store
            .delete_dashboard_layout(&user.subject, &id)
            .await
            .map_err(ApiError::internal)?;
        return Ok(Json(automatic_home(&state).await));
    }
    let layout = DashboardLayout {
        widgets: Vec::new(),
        updated_at: Utc::now(),
        ..current
    };
    let saved = state
        .store
        .save_dashboard_layout(&user.subject, &layout)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(saved))
}

/// Deletes a tab. Home always exists: deleting it resets it to the default cards
/// (200 with the fresh layout), which older clients use as "reset home".
pub async fn delete_dashboard(
    user: Principal,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<axum::response::Response, ApiError> {
    use axum::response::IntoResponse;
    edit(&user)?;
    if id == HOME_DASHBOARD_ID {
        return reset_dashboard(user, State(state), Path(id))
            .await
            .map(IntoResponse::into_response);
    }
    if state
        .store
        .delete_dashboard_layout(&user.subject, &id)
        .await
        .map_err(ApiError::internal)?
    {
        Ok(StatusCode::NO_CONTENT.into_response())
    } else {
        Err(ApiError::not_found("dashboard not found"))
    }
}
