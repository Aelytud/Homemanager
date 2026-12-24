use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::model::{Domain, Entity};

/// Live power flows across solar generation, home load, battery storage, and grid tie.
#[allow(clippy::struct_excessive_bools)] // plain facts for the UI, not a state machine
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnergyFlow {
    pub solar_w: f64,
    pub home_w: f64,
    pub grid_import_w: f64,
    pub grid_export_w: f64,
    pub battery_charge_w: f64,
    pub battery_discharge_w: f64,
    /// Charge of the storage batteries; the average when there are several.
    pub battery_soc_pct: Option<f64>,
    pub has_battery: bool,
    /// Something measures power at all.
    pub metered: bool,
    pub has_solar: bool,
    pub has_grid_meter: bool,
    /// Every solar meter on its own, largest output first.
    pub arrays: Vec<EnergyArray>,
    /// Every battery on its own: storage (solar, house) and backup (UPS).
    pub batteries: Vec<EnergyBattery>,
}

/// One solar array or inverter.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnergyArray {
    pub entity_id: String,
    pub name: String,
    pub watts: f64,
}

/// What a battery is for: storage takes part in the power flow of the home, a backup only steps in
/// when the grid fails and feeds what hangs on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BatteryKind {
    Storage,
    Backup,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnergyBattery {
    pub device_id: String,
    pub name: String,
    pub kind: BatteryKind,
    /// `charging`, `discharging`, `standby`, `low` or `unknown`.
    pub state: String,
    pub soc_pct: Option<f64>,
    pub charge_w: f64,
    pub discharge_w: f64,
    /// Power drawn by what hangs on a backup battery.
    pub load_w: Option<f64>,
    /// How long a backup battery lasts at the present load.
    pub runtime_min: Option<f64>,
    /// Entity worth a chart: the charge of a storage, the load of a backup.
    pub trend_entity_id: Option<String>,
}

/// Attribute that marks the readings of a UPS, with one of the `UPS_*` values.
pub const ATTR_UPS_ROLE: &str = "ups_role";
pub const UPS_CHARGE: &str = "charge";
pub const UPS_LOAD: &str = "load";
pub const UPS_RUNTIME: &str = "runtime";
pub const UPS_STATE: &str = "state";

fn attr<'a>(e: &'a Entity, key: &str) -> Option<&'a str> {
    e.attributes.get(key).and_then(Value::as_str)
}

fn has_role(e: &Entity, role: &str, fallback_id: &str) -> bool {
    match attr(e, "energy_role") {
        Some(r) => r == role,
        None => e.id == fallback_id,
    }
}

/// Signed reading in watts.
fn watts(e: &Entity) -> Option<f64> {
    let v = e.numeric_value.filter(|v| v.is_finite())?;
    Some(if e.unit.as_deref() == Some("kW") {
        v * 1000.0
    } else {
        v
    })
}

fn split_sign(v: f64) -> (f64, f64) {
    (v.max(0.0), (-v).max(0.0))
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0 + 0.0 // never -0
}

/// Power flow right now, from the meters and their assigned roles.
pub fn live_flow(entities: &[Entity]) -> EnergyFlow {
    let role = |role: &str, fallback_id: &str| {
        let mut found = entities
            .iter()
            .filter(|e| has_role(e, role, fallback_id))
            .filter_map(watts)
            .peekable();
        found.peek().is_some().then(|| found.sum::<f64>())
    };
    let home = role("home", "sensor.home_power");
    let solar = role("solar", "sensor.solar_power");
    let grid = role("grid", "sensor.grid_power");

    let batteries = batteries(entities);
    let storage = || batteries.iter().filter(|b| b.kind == BatteryKind::Storage);
    let battery_charge_w: f64 = storage().map(|b| b.charge_w).sum();
    let battery_discharge_w: f64 = storage().map(|b| b.discharge_w).sum();
    let socs: Vec<f64> = storage().filter_map(|b| b.soc_pct).collect();
    let has_battery = storage().next().is_some();

    // Without a meter for the whole home the measured devices stand in for it.
    let plugs: f64 = entities
        .iter()
        .filter(|e| attr(e, "energy_role").is_none())
        .filter(|e| matches!(e.unit.as_deref(), Some("W" | "kW")) || e.domain == Domain::Power)
        .filter_map(watts)
        .filter(|v| *v > 0.0)
        .sum();
    let home_w = home.unwrap_or(plugs).max(0.0);
    let solar_w = solar.unwrap_or(0.0).max(0.0);
    let metered = home.is_some()
        || solar.is_some()
        || grid.is_some()
        || battery_charge_w + battery_discharge_w > 0.0
        || plugs > 0.0;
    let mut arrays: Vec<EnergyArray> = entities
        .iter()
        .filter(|e| has_role(e, "solar", "sensor.solar_power"))
        .filter_map(|e| {
            Some(EnergyArray {
                entity_id: e.id.clone(),
                name: e.name.clone(),
                watts: round1(watts(e)?.max(0.0)),
            })
        })
        .collect();
    arrays.sort_by(|a, b| b.watts.total_cmp(&a.watts));
    let (grid_import_w, grid_export_w) =
        split_sign(grid.unwrap_or(home_w + battery_charge_w - solar_w - battery_discharge_w));

    EnergyFlow {
        solar_w: round1(solar_w),
        home_w: round1(home_w),
        grid_import_w: round1(grid_import_w),
        grid_export_w: round1(grid_export_w),
        battery_charge_w: round1(battery_charge_w),
        battery_discharge_w: round1(battery_discharge_w),
        battery_soc_pct: (!socs.is_empty())
            .then(|| round1(socs.iter().sum::<f64>() / socs.len() as f64)),
        has_battery,
        metered,
        has_solar: solar.is_some(),
        has_grid_meter: grid.is_some(),
        arrays,
        batteries,
    }
}

/// Groups the battery readings by device: one device, one battery.
fn batteries(entities: &[Entity]) -> Vec<EnergyBattery> {
    let mut map: BTreeMap<(u8, &str), EnergyBattery> = BTreeMap::new();
    for e in entities {
        let power = has_role(e, "battery", "sensor.battery_power");
        let soc = has_role(e, "battery_soc", "sensor.battery_soc");
        let ups = attr(e, ATTR_UPS_ROLE);
        let (kind, state) = if power || soc {
            (BatteryKind::Storage, "standby")
        } else if ups.is_some() {
            (BatteryKind::Backup, "unknown")
        } else {
            continue;
        };
        let b = map
            .entry((kind as u8, e.device_id.as_str()))
            .or_insert_with(|| EnergyBattery {
                device_id: e.device_id.clone(),
                name: String::new(),
                kind,
                state: state.to_string(),
                soc_pct: None,
                charge_w: 0.0,
                discharge_w: 0.0,
                load_w: None,
                runtime_min: None,
                trend_entity_id: None,
            });
        if soc || ups == Some(UPS_CHARGE) {
            b.soc_pct = e.numeric_value.map(|v| round1(v.clamp(0.0, 100.0)));
            if soc {
                b.trend_entity_id = Some(e.id.clone());
            }
        } else if power {
            let (discharge, charge) = split_sign(watts(e).unwrap_or(0.0));
            b.discharge_w += round1(discharge);
            b.charge_w += round1(charge);
        } else if ups == Some(UPS_LOAD) {
            b.load_w = watts(e).map(round1);
            b.trend_entity_id = Some(e.id.clone());
        } else if ups == Some(UPS_RUNTIME) {
            b.runtime_min = e.numeric_value.map(round1);
        } else if ups == Some(UPS_STATE) {
            b.state.clone_from(&e.state);
        }
    }
    map.into_values()
        .map(|mut b| {
            match b.kind {
                // A few watts are the battery's own electronics, not a direction.
                BatteryKind::Storage if b.charge_w > 5.0 => b.state = "charging".to_string(),
                BatteryKind::Storage if b.discharge_w > 5.0 => b.state = "discharging".to_string(),
                BatteryKind::Backup if matches!(b.state.as_str(), "discharging" | "low") => {
                    b.discharge_w = b.load_w.unwrap_or(0.0);
                }
                _ => {}
            }
            b
        })
        .collect()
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
        ("w_climate", "climate", "Climate", 3, 5, json!({})),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(id: &str, device: &str, value: f64, unit: &str, attributes: &Value) -> Entity {
        serde_json::from_value(json!({
            "id": id, "deviceId": device, "areaId": null, "bridgeId": "b", "protocol": "mqtt",
            "name": id, "domain": "sensor", "state": value.to_string(), "numericValue": value,
            "unit": unit, "attributes": attributes,
            "lastChanged": Utc::now(), "lastUpdated": Utc::now(),
        }))
        .unwrap()
    }

    #[test]
    fn storage_flows_and_a_ups_only_stands_by() {
        let mut state = entity("s.st", "ups", 0.0, "", &json!({ "ups_role": "state" }));
        state.state = "standby".to_string();
        let flow = live_flow(&[
            entity("s.home", "m", 0.9, "kW", &json!({ "energy_role": "home" })),
            entity(
                "s.pv",
                "pv",
                2000.0,
                "W",
                &json!({ "energy_role": "solar" }),
            ),
            entity(
                "s.b1",
                "akku",
                -600.0,
                "W",
                &json!({ "energy_role": "battery" }),
            ),
            entity(
                "s.s1",
                "akku",
                40.0,
                "%",
                &json!({ "energy_role": "battery_soc" }),
            ),
            entity(
                "s.b2",
                "akku2",
                -200.0,
                "W",
                &json!({ "energy_role": "battery" }),
            ),
            entity(
                "s.s2",
                "akku2",
                80.0,
                "%",
                &json!({ "energy_role": "battery_soc" }),
            ),
            entity("s.uc", "ups", 100.0, "%", &json!({ "ups_role": "charge" })),
            entity("s.ul", "ups", 180.0, "W", &json!({ "ups_role": "load" })),
            state,
        ]);
        assert!((flow.home_w - 900.0).abs() < 0.1);
        assert!((flow.battery_charge_w - 800.0).abs() < 0.1);
        assert!((flow.grid_export_w - 300.0).abs() < 0.1);
        assert_eq!(flow.battery_soc_pct, Some(60.0));
        assert_eq!(flow.batteries.len(), 3);
        let ups = &flow.batteries[2];
        assert_eq!(ups.kind, BatteryKind::Backup);
        assert_eq!((ups.load_w, ups.discharge_w), (Some(180.0), 0.0));
    }

    #[test]
    fn a_ups_load_counts_as_measured_use() {
        let flow = live_flow(&[entity(
            "s.ul",
            "ups",
            180.0,
            "W",
            &json!({ "ups_role": "load" }),
        )]);
        assert!(flow.metered && !flow.has_battery && !flow.has_solar);
        assert!((flow.grid_import_w - 180.0).abs() < 0.1);
        assert!(!live_flow(&[]).metered);
    }
}
