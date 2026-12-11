use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use chrono::{DateTime, Duration, FixedOffset, Utc};
use serde::Deserialize;

use homemanager_core::energy::{
    EnergyBucket, EnergyDashboard, EnergyDeviceBreakdown, EnergyFlow, EnergySample, EnergyTotals,
};
use homemanager_core::model::{Area, Domain, Entity};
use homemanager_core::rbac::{PERM_ENERGY_MANAGE, PERM_ENERGY_READ};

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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordEnergySampleBody {
    #[serde(default)]
    pub recorded_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub solar_w: f64,
    #[serde(default)]
    pub home_w: f64,
    #[serde(default)]
    pub grid_import_w: f64,
    #[serde(default)]
    pub grid_export_w: f64,
    #[serde(default)]
    pub battery_charge_w: f64,
    #[serde(default)]
    pub battery_discharge_w: f64,
    #[serde(default)]
    pub battery_soc_pct: Option<f64>,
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
    let offset = state
        .config
        .instance
        .utc_offset()
        .unwrap_or_else(|_| FixedOffset::east_opt(0).expect("UTC"));
    let local_now = now.with_timezone(&offset);
    let local_midnight = local_now
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|dt| dt.and_local_timezone(offset).earliest())
        .map_or(now - Duration::hours(24), |dt| dt.with_timezone(&Utc));

    let since = match range.as_str() {
        "week" => local_midnight - Duration::days(6),
        "month" => local_midnight - Duration::days(29),
        _ => local_midnight,
    };

    let buckets = state
        .store
        .query_energy_buckets(&range, since, now, offset.local_minus_utc())
        .await
        .map_err(ApiError::internal)?;
    let totals = sum_totals(&buckets);
    let by_device = build_device_breakdown(&state, &entities, &areas, since, now).await?;

    Ok(Json(EnergyDashboard {
        range,
        flow,
        totals,
        buckets,
        by_device,
        updated_at: now,
    }))
}

pub async fn record_energy_sample(
    user: Principal,
    State(state): State<AppState>,
    Json(body): Json<RecordEnergySampleBody>,
) -> Result<(StatusCode, Json<EnergySample>), ApiError> {
    user.require_permission(PERM_ENERGY_MANAGE)
        .map_err(|e| ApiError::forbidden(e.to_string()))?;

    for (field, val) in [
        ("solarW", body.solar_w),
        ("homeW", body.home_w),
        ("gridImportW", body.grid_import_w),
        ("gridExportW", body.grid_export_w),
        ("batteryChargeW", body.battery_charge_w),
        ("batteryDischargeW", body.battery_discharge_w),
    ] {
        if !val.is_finite() || val < 0.0 {
            return Err(ApiError::validation(
                "power sample values must be finite and non-negative",
            )
            .field(field, "invalid value"));
        }
    }
    if let Some(soc) = body.battery_soc_pct
        && (!soc.is_finite() || !(0.0..=100.0).contains(&soc))
    {
        return Err(
            ApiError::validation("batterySocPct must be between 0 and 100")
                .field("batterySocPct", "out of range"),
        );
    }

    let sample = EnergySample {
        recorded_at: body.recorded_at.unwrap_or_else(Utc::now),
        solar_w: body.solar_w,
        home_w: body.home_w,
        grid_import_w: body.grid_import_w,
        grid_export_w: body.grid_export_w,
        battery_charge_w: body.battery_charge_w,
        battery_discharge_w: body.battery_discharge_w,
        battery_soc_pct: body.battery_soc_pct,
    };
    state
        .store
        .record_energy_sample(&sample)
        .await
        .map_err(ApiError::internal)?;
    Ok((StatusCode::CREATED, Json(sample)))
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
    let home_direct = find_role_power(entities, "home", "sensor.home_power");
    let metered_fallback: f64 = entities
        .iter()
        .filter(|e| e.attributes.get("energy_role").is_none())
        .filter_map(entity_power_watts)
        .sum();
    let home_w = home_direct.unwrap_or(metered_fallback).max(0.0);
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

    let has_any_meter =
        home_direct.is_some() || solar_w > 0.0 || battery_net.is_some() || metered_fallback > 0.0;
    let (grid_import_w, grid_export_w) =
        match find_role_power(entities, "grid", "sensor.grid_power") {
            Some(v) if v >= 0.0 => (v, 0.0),
            Some(v) => (0.0, -v),
            None if has_any_meter => {
                let net = home_w + battery_charge_w - solar_w - battery_discharge_w;
                if net >= 0.0 { (net, 0.0) } else { (0.0, -net) }
            }
            None => (0.0, 0.0),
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
        0.0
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

fn entity_power_watts(e: &Entity) -> Option<f64> {
    let val = e.numeric_value?;
    if !val.is_finite() || val < 0.0 {
        return None;
    }
    match e.unit.as_deref() {
        Some("W") => Some(val),
        Some("kW") => Some(val * 1000.0),
        _ if e.domain == Domain::Power => Some(val),
        _ => None,
    }
}

fn is_site_meter(e: &Entity) -> bool {
    e.attributes.get("energy_role").is_some()
        || matches!(
            e.id.as_str(),
            "sensor.home_power"
                | "sensor.solar_power"
                | "sensor.battery_power"
                | "sensor.battery_soc"
                | "sensor.grid_power"
        )
}

async fn build_device_breakdown(
    state: &AppState,
    entities: &[Entity],
    areas: &[Area],
    since: DateTime<Utc>,
    until: DateTime<Utc>,
) -> Result<Vec<EnergyDeviceBreakdown>, ApiError> {
    let area_names: BTreeMap<&str, &str> = areas
        .iter()
        .map(|a| (a.id.as_str(), a.name.as_str()))
        .collect();

    let mut rows: Vec<(String, String, String, f64)> = Vec::new();
    for e in entities {
        if is_site_meter(e) {
            continue;
        }
        if let Some(watts) = entity_power_watts(e)
            && watts > 0.0
        {
            let area = e
                .area_id
                .as_deref()
                .and_then(|id| area_names.get(id).copied())
                .unwrap_or("Unassigned")
                .to_string();
            rows.push((e.id.clone(), e.name.clone(), area, watts));
        }
    }

    if rows.is_empty() {
        return Ok(Vec::new());
    }

    let entity_ids: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
    let kwh_map = state
        .store
        .query_entity_energy_kwh(&entity_ids, since, until)
        .await
        .map_err(ApiError::internal)?;

    rows.sort_by(|a, b| b.3.total_cmp(&a.3));
    let denom_w = rows.iter().map(|r| r.3).sum::<f64>().max(1.0);
    Ok(rows
        .into_iter()
        .take(8)
        .map(|(entity_id, name, area, power_w)| {
            let energy_kwh = round2(kwh_map.get(&entity_id).copied().unwrap_or(0.0));
            let share = power_w / denom_w;
            EnergyDeviceBreakdown {
                entity_id,
                name,
                area,
                power_w: round1(power_w),
                energy_kwh,
                share_pct: round1((share * 100.0).clamp(0.0, 100.0)),
            }
        })
        .collect())
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
