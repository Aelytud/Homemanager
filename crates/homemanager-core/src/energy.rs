use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Live power flows across solar generation, home load, battery storage, and grid tie.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnergyFlow {
    pub solar_w: f64,
    pub home_w: f64,
    pub grid_import_w: f64,
    pub grid_export_w: f64,
    pub battery_charge_w: f64,
    pub battery_discharge_w: f64,
    pub battery_soc_pct: Option<f64>,
    pub has_battery: bool,
}

/// Aggregated energy totals and self-consumption ratios for the selected period.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnergyTotals {
    pub solar_kwh: f64,
    pub home_kwh: f64,
    pub grid_import_kwh: f64,
    pub grid_export_kwh: f64,
    pub battery_charged_kwh: f64,
    pub battery_discharged_kwh: f64,
    pub self_consumption_pct: f64,
    pub self_sufficiency_pct: f64,
}

/// Time-bucketed generation and consumption series used for stacked energy charts.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnergyBucket {
    pub label: String,
    pub tip: String,
    pub solar_kwh: f64,
    pub grid_import_kwh: f64,
    pub grid_export_kwh: f64,
    pub battery_charge_kwh: f64,
    pub battery_discharge_kwh: f64,
    pub home_kwh: f64,
}

/// Per-device consumption breakdown ordered from largest to smallest draw.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnergyDeviceBreakdown {
    pub entity_id: String,
    pub name: String,
    pub area: String,
    pub power_w: f64,
    pub energy_kwh: f64,
    pub share_pct: f64,
}

/// Full Home Assistant-style Solar & Energy dashboard payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnergyDashboard {
    pub range: String,
    pub flow: EnergyFlow,
    pub totals: EnergyTotals,
    pub buckets: Vec<EnergyBucket>,
    pub by_device: Vec<EnergyDeviceBreakdown>,
    pub updated_at: DateTime<Utc>,
}

/// A persisted point-in-time sample of solar, home, battery, and grid power.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnergySample {
    pub recorded_at: DateTime<Utc>,
    pub solar_w: f64,
    pub home_w: f64,
    pub grid_import_w: f64,
    pub grid_export_w: f64,
    pub battery_charge_w: f64,
    pub battery_discharge_w: f64,
    pub battery_soc_pct: Option<f64>,
}

/// One configurable widget placed on the user's customizable Home dashboard.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardWidget {
    pub id: String,
    pub kind: String,
    pub title: String,
    #[serde(default = "default_span")]
    pub span: u8,
    #[serde(default)]
    pub config: Value,
}

fn default_span() -> u8 {
    6
}

/// One dashboard tab of a user: its cards plus the name and place of the tab. Every user has
/// `home`; further tabs are created by the user.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardLayout {
    pub dashboard_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub icon: Option<String>,
    /// Order of the tab, lowest first.
    #[serde(default)]
    pub position: i32,
    pub widgets: Vec<DashboardWidget>,
    pub updated_at: DateTime<Utc>,
}

/// Id of the dashboard every user has and cannot delete.
pub const HOME_DASHBOARD_ID: &str = "home";

/// The default `home` dashboard, shown until the user saves their own.
pub fn default_home_dashboard() -> DashboardLayout {
    DashboardLayout {
        dashboard_id: HOME_DASHBOARD_ID.to_string(),
        title: "Home".to_string(),
        icon: None,
        position: 0,
        widgets: default_home_widgets(),
        updated_at: Utc::now(),
    }
}

/// Default widget grid configuration shown before a user customizes their Home page.
pub fn default_home_widgets() -> Vec<DashboardWidget> {
    // (id, kind, title, width, height, extra config). Width and height are grid units of the
    // 12-column Home grid; the web app stores them in `config.w` / `config.h`.
    let cards: [(&str, &str, &str, u8, u8, Value); 6] = [
        (
            "w_energy_flow",
            "energy_flow",
            "Energy now",
            5,
            5,
            json!({}),
        ),
        (
            "w_controls",
            "controls",
            "Lights & switches",
            4,
            5,
            json!({}),
        ),
        (
            "w_climate",
            "climate",
            "Climate",
            3,
            5,
            json!({ "entityId": "climate.office_thermostat" }),
        ),
        ("w_scenes", "scenes", "Scenes", 6, 2, json!({})),
        ("w_sensors", "sensors", "Sensors", 6, 4, json!({})),
        ("w_activity", "activity", "Recent activity", 6, 4, json!({})),
    ];
    cards
        .into_iter()
        .map(|(id, kind, title, w, h, mut config)| {
            if let Some(map) = config.as_object_mut() {
                map.insert("w".into(), json!(w));
                map.insert("h".into(), json!(h));
            }
            DashboardWidget {
                id: id.to_string(),
                kind: kind.to_string(),
                title: title.to_string(),
                span: w,
                config,
            }
        })
        .collect()
}
