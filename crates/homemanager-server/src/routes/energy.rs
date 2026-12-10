use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Query, State};
use chrono::{DateTime, Datelike, Duration, Timelike, Utc};
use serde::Deserialize;

use homemanager_core::energy::{
    EnergyBucket, EnergyDashboard, EnergyDeviceBreakdown, EnergyFlow, EnergySample, EnergyTotals,
};
use homemanager_core::model::{Area, Entity};
use homemanager_core::rbac::PERM_ENERGY_READ;

use kronos_auth::Principal;
use kronos_http::ApiError;

use crate::state::AppState;

#[derive(Deserialize)]
pub struct EnergyQuery {
    #[serde(default = "default_energy_range")]
    pub range: String,
}

fn default_energy_range() -> String {
    "day".to_string()
}

pub async fn get_energy(
    user: Principal,
    State(state): State<AppState>,
    Query(q): Query<EnergyQuery>,
) -> Result<Json<EnergyDashboard>, ApiError> {
    user.require_permission(PERM_ENERGY_READ)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;

    let range = match q.range.as_str() {
        "week" | "month" => q.range.clone(),
        _ => "day".to_string(),
    };

    let entities = state.registry.list_entities().await;
    let areas = state.registry.list_areas().await;
    let flow = compute_live_flow(&entities);

    let now = Utc::now();
    let lookback = match range.as_str() {
        "week" => Duration::days(7),
        "month" => Duration::days(30),
        _ => Duration::hours(24),
    };
    let samples = state
        .store
        .list_energy_samples(now - lookback)
        .await
        .map_err(ApiError::internal)?;

    let buckets = build_buckets(&range, now, &flow, &samples);
    let totals = sum_totals(&buckets);
    let by_device = build_device_breakdown(&entities, &areas, &flow, totals.home_kwh);

    Ok(Json(EnergyDashboard {
        range,
        flow,
        totals,
        buckets,
        by_device,
        updated_at: now,
    }))
}

fn find_role_power(entities: &[Entity], role: &str, fallback_id: &str) -> Option<f64> {
    entities
        .iter()
        .find(|e| {
            e.attributes.get("energy_role").and_then(|v| v.as_str()) == Some(role)
                || e.id == fallback_id
        })
        .and_then(|e| e.numeric_value)
}

fn compute_live_flow(entities: &[Entity]) -> EnergyFlow {
    let home_w = find_role_power(entities, "home", "sensor.home_power")
        .unwrap_or(280.0)
        .max(0.0);
    let solar_w = find_role_power(entities, "solar", "sensor.solar_power")
        .unwrap_or(0.0)
        .max(0.0);
    let battery_soc_pct = find_role_power(entities, "battery_soc", "sensor.battery_soc");
    let battery_net = find_role_power(entities, "battery", "sensor.battery_power");
    let has_battery = battery_net.is_some() || battery_soc_pct.is_some();

    let (battery_discharge_w, battery_charge_w) = match battery_net {
        Some(v) if v >= 0.0 => (v, 0.0),
        Some(v) => (0.0, -v),
        None => (0.0, 0.0),
    };

    let (grid_import_w, grid_export_w) =
        match find_role_power(entities, "grid", "sensor.grid_power") {
            Some(v) if v >= 0.0 => (v, 0.0),
            Some(v) => (0.0, -v),
            None => {
                let net = home_w + battery_charge_w - solar_w - battery_discharge_w;
                if net >= 0.0 { (net, 0.0) } else { (0.0, -net) }
            }
        };

    EnergyFlow {
        solar_w: round1(solar_w),
        home_w: round1(home_w),
        grid_import_w: round1(grid_import_w),
        grid_export_w: round1(grid_export_w),
        battery_charge_w: round1(battery_charge_w),
        battery_discharge_w: round1(battery_discharge_w),
        battery_soc_pct: battery_soc_pct.map(round1),
        has_battery,
    }
}

fn build_buckets(
    range: &str,
    now: DateTime<Utc>,
    flow: &EnergyFlow,
    samples: &[EnergySample],
) -> Vec<EnergyBucket> {
    if range == "day" {
        let mut by_hour: BTreeMap<u32, Vec<&EnergySample>> = BTreeMap::new();
        for s in samples {
            by_hour.entry(s.recorded_at.hour()).or_default().push(s);
        }
        let current_hour = now.hour();
        return (0..24)
            .map(|h| {
                if let Some(group) = by_hour.get(&h)
                    && !group.is_empty()
                {
                    let n = group.len() as f64;
                    let solar_kwh =
                        round2(group.iter().map(|s| s.solar_w).sum::<f64>() / n / 1000.0);
                    let home_kwh = round2(group.iter().map(|s| s.home_w).sum::<f64>() / n / 1000.0);
                    let grid_import_kwh =
                        round2(group.iter().map(|s| s.grid_import_w).sum::<f64>() / n / 1000.0);
                    let grid_export_kwh =
                        round2(group.iter().map(|s| s.grid_export_w).sum::<f64>() / n / 1000.0);
                    let battery_charge_kwh =
                        round2(group.iter().map(|s| s.battery_charge_w).sum::<f64>() / n / 1000.0);
                    let battery_discharge_kwh = round2(
                        group.iter().map(|s| s.battery_discharge_w).sum::<f64>() / n / 1000.0,
                    );
                    return EnergyBucket {
                        label: if h.is_multiple_of(3) {
                            format!("{h:02}:00")
                        } else {
                            String::new()
                        },
                        tip: format!("{h:02}:00"),
                        solar_kwh,
                        grid_import_kwh,
                        grid_export_kwh,
                        battery_charge_kwh,
                        battery_discharge_kwh,
                        home_kwh,
                    };
                }
                synthetic_hour_bucket(h, h <= current_hour, flow)
            })
            .collect();
    }

    let days = if range == "week" { 7 } else { 30 };
    let mut by_date: BTreeMap<String, Vec<&EnergySample>> = BTreeMap::new();
    for s in samples {
        by_date
            .entry(s.recorded_at.format("%Y-%m-%d").to_string())
            .or_default()
            .push(s);
    }

    (0..days)
        .map(|offset| {
            let day = now - Duration::days(days - 1 - offset);
            let key = day.format("%Y-%m-%d").to_string();
            let tip = day.format("%b %d").to_string();
            let label = if days <= 7 {
                day.format("%a").to_string()
            } else if offset % 5 == 0 || offset == days - 1 {
                day.format("%m-%d").to_string()
            } else {
                String::new()
            };
            if let Some(group) = by_date.get(&key)
                && !group.is_empty()
            {
                let n = group.len() as f64;
                let solar_kwh =
                    round2(group.iter().map(|s| s.solar_w).sum::<f64>() / n / 1000.0 * 24.0);
                let home_kwh =
                    round2(group.iter().map(|s| s.home_w).sum::<f64>() / n / 1000.0 * 24.0);
                let grid_import_kwh =
                    round2(group.iter().map(|s| s.grid_import_w).sum::<f64>() / n / 1000.0 * 24.0);
                let grid_export_kwh =
                    round2(group.iter().map(|s| s.grid_export_w).sum::<f64>() / n / 1000.0 * 24.0);
                let battery_charge_kwh = round2(
                    group.iter().map(|s| s.battery_charge_w).sum::<f64>() / n / 1000.0 * 24.0,
                );
                let battery_discharge_kwh = round2(
                    group.iter().map(|s| s.battery_discharge_w).sum::<f64>() / n / 1000.0 * 24.0,
                );
                return EnergyBucket {
                    label,
                    tip,
                    solar_kwh,
                    grid_import_kwh,
                    grid_export_kwh,
                    battery_charge_kwh,
                    battery_discharge_kwh,
                    home_kwh,
                };
            }
            synthetic_day_bucket(day, label, tip)
        })
        .collect()
}

fn synthetic_hour_bucket(hour: u32, elapsed: bool, flow: &EnergyFlow) -> EnergyBucket {
    let tip = format!("{hour:02}:00");
    let label = if hour.is_multiple_of(3) {
        tip.clone()
    } else {
        String::new()
    };
    if !elapsed {
        return EnergyBucket {
            label,
            tip,
            ..EnergyBucket::default()
        };
    }
    let h = f64::from(hour);
    let solar_w = if (6..=20).contains(&hour) {
        3200.0 * ((h - 6.0) / 14.0 * std::f64::consts::PI).sin().max(0.0)
    } else {
        0.0
    };
    let home_scale = match hour {
        0..=5 => 0.24,
        6..=8 => 0.62,
        9..=16 => 0.45,
        17..=21 => 0.92,
        _ => 0.38,
    };
    let home_w = (flow.home_w.max(260.0) * home_scale).max(190.0);
    let surplus = solar_w - home_w;
    let (batt_ch, batt_dis, grid_imp, grid_exp) = if surplus > 0.0 {
        let charge = surplus.min(1800.0);
        (charge, 0.0, 0.0, (surplus - charge).max(0.0))
    } else if (17..=22).contains(&hour) {
        let dis = (-surplus).min(600.0);
        (0.0, dis, (-surplus - dis).max(0.0), 0.0)
    } else {
        (0.0, 0.0, -surplus, 0.0)
    };
    EnergyBucket {
        label,
        tip,
        solar_kwh: round2(solar_w / 1000.0),
        grid_import_kwh: round2(grid_imp / 1000.0),
        grid_export_kwh: round2(grid_exp / 1000.0),
        battery_charge_kwh: round2(batt_ch / 1000.0),
        battery_discharge_kwh: round2(batt_dis / 1000.0),
        home_kwh: round2(home_w / 1000.0),
    }
}

fn synthetic_day_bucket(day: DateTime<Utc>, label: String, tip: String) -> EnergyBucket {
    let seed = f64::from(day.ordinal()) * 0.61;
    let weather = 0.72 + 0.28 * seed.sin().abs();
    let solar_kwh = round2(18.4 * weather);
    let home_kwh = round2(9.2 + 2.1 * (seed * 1.3).cos().abs());
    let surplus = solar_kwh - home_kwh;
    let battery_charge_kwh = round2((surplus * 0.48).clamp(1.2, 6.8));
    let battery_discharge_kwh = round2((battery_charge_kwh * 0.88).min(home_kwh * 0.52));
    let grid_export_kwh = round2((solar_kwh - home_kwh * 0.45 - battery_charge_kwh).max(0.0));
    let grid_import_kwh = round2(
        (home_kwh - (solar_kwh - grid_export_kwh - battery_charge_kwh) - battery_discharge_kwh)
            .max(0.4),
    );
    EnergyBucket {
        label,
        tip,
        solar_kwh,
        grid_import_kwh,
        grid_export_kwh,
        battery_charge_kwh,
        battery_discharge_kwh,
        home_kwh,
    }
}

fn sum_totals(buckets: &[EnergyBucket]) -> EnergyTotals {
    let solar_kwh = round2(buckets.iter().map(|b| b.solar_kwh).sum());
    let home_kwh = round2(buckets.iter().map(|b| b.home_kwh).sum());
    let grid_import_kwh = round2(buckets.iter().map(|b| b.grid_import_kwh).sum());
    let grid_export_kwh = round2(buckets.iter().map(|b| b.grid_export_kwh).sum());
    let battery_charged_kwh = round2(buckets.iter().map(|b| b.battery_charge_kwh).sum());
    let battery_discharged_kwh = round2(buckets.iter().map(|b| b.battery_discharge_kwh).sum());

    let self_consumed_solar = (solar_kwh - grid_export_kwh).max(0.0);
    let self_consumption_pct = if solar_kwh > 0.01 {
        round1((self_consumed_solar / solar_kwh * 100.0).clamp(0.0, 100.0))
    } else {
        0.0
    };
    let self_sufficiency_pct = if home_kwh > 0.01 {
        round1(((home_kwh - grid_import_kwh).max(0.0) / home_kwh * 100.0).clamp(0.0, 100.0))
    } else {
        100.0
    };

    EnergyTotals {
        solar_kwh,
        home_kwh,
        grid_import_kwh,
        grid_export_kwh,
        battery_charged_kwh,
        battery_discharged_kwh,
        self_consumption_pct,
        self_sufficiency_pct,
    }
}

fn build_device_breakdown(
    entities: &[Entity],
    areas: &[Area],
    flow: &EnergyFlow,
    total_home_kwh: f64,
) -> Vec<EnergyDeviceBreakdown> {
    let area_names: BTreeMap<&str, &str> = areas
        .iter()
        .map(|a| (a.id.as_str(), a.name.as_str()))
        .collect();

    let mut rows: Vec<(String, String, String, f64)> = Vec::new();
    for e in entities {
        if matches!(
            e.id.as_str(),
            "sensor.home_power"
                | "sensor.solar_power"
                | "sensor.battery_power"
                | "sensor.battery_soc"
                | "sensor.grid_power"
        ) {
            continue;
        }
        let watts = match e.id.as_str() {
            "sensor.rack_power" => e.numeric_value.unwrap_or(184.0),
            "light.living_ceiling" if e.state == "on" => {
                42.0 * (e.numeric_value.unwrap_or(100.0) / 100.0)
            }
            "light.living_floor_lamp" if e.state == "on" => {
                18.0 * (e.numeric_value.unwrap_or(100.0) / 100.0)
            }
            "light.kitchen_counter" if e.state == "on" => {
                28.0 * (e.numeric_value.unwrap_or(100.0) / 100.0)
            }
            "light.office_desk" if e.state == "on" => {
                34.0 * (e.numeric_value.unwrap_or(100.0) / 100.0)
            }
            "fan.office_purifier" if e.state == "on" => {
                26.0 * (e.numeric_value.unwrap_or(50.0) / 100.0)
            }
            "switch.kitchen_espresso" if e.state == "on" => 1180.0,
            _ if e.unit.as_deref() == Some("W") => e.numeric_value.unwrap_or(0.0).max(0.0),
            _ => 0.0,
        };
        if watts > 0.5 {
            let area = e
                .area_id
                .as_deref()
                .and_then(|id| area_names.get(id).copied())
                .unwrap_or("Unassigned")
                .to_string();
            rows.push((e.id.clone(), e.name.clone(), area, watts));
        }
    }

    rows.sort_by(|a, b| b.3.total_cmp(&a.3));
    let denom_w = flow
        .home_w
        .max(rows.iter().map(|r| r.3).sum::<f64>())
        .max(1.0);
    rows.into_iter()
        .take(8)
        .map(|(entity_id, name, area, power_w)| {
            let share = power_w / denom_w;
            EnergyDeviceBreakdown {
                entity_id,
                name,
                area,
                power_w: round1(power_w),
                energy_kwh: round2(total_home_kwh * share),
                share_pct: round1((share * 100.0).clamp(0.0, 100.0)),
            }
        })
        .collect()
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
