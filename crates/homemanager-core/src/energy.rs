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

/// Persisted widget layout for a dashboard (`home`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardLayout {
    pub dashboard_id: String,
    pub widgets: Vec<DashboardWidget>,
    pub updated_at: DateTime<Utc>,
}

/// Default widget grid configuration shown before a user customizes their Home page.
pub fn default_home_widgets() -> Vec<DashboardWidget> {
    vec![
        DashboardWidget {
            id: "w_energy_flow".to_string(),
            kind: "energy_flow".to_string(),
            title: "Solar & Energy Flow".to_string(),
            span: 6,
            config: json!({ "compact": true }),
        },
        DashboardWidget {
            id: "w_summary_kpis".to_string(),
            kind: "summary_metrics".to_string(),
            title: "Home Summary".to_string(),
            span: 6,
            config: json!({}),
        },
        DashboardWidget {
            id: "w_quick_scenes".to_string(),
            kind: "quick_scenes".to_string(),
            title: "Quick Scenes".to_string(),
            span: 4,
            config: json!({}),
        },
        DashboardWidget {
            id: "w_favorite_controls".to_string(),
            kind: "favorite_controls".to_string(),
            title: "Lights & Switches".to_string(),
            span: 8,
            config: json!({}),
        },
        DashboardWidget {
            id: "w_climate".to_string(),
            kind: "climate_dial".to_string(),
            title: "Office Climate".to_string(),
            span: 4,
            config: json!({ "entityId": "climate.office_thermostat" }),
        },
        DashboardWidget {
            id: "w_sensors".to_string(),
            kind: "active_sensors".to_string(),
            title: "Environment Sensors".to_string(),
            span: 4,
            config: json!({}),
        },
        DashboardWidget {
            id: "w_recent_activity".to_string(),
            kind: "recent_activity".to_string(),
            title: "Recent Activity".to_string(),
            span: 4,
            config: json!({}),
        },
    ]
}
