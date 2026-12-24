//! Lays out a dashboard from what the home has. The rules here need no model and always give a
//! usable result; an AI can propose cards instead, which go through the same checks and packing.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::energy::{DashboardWidget, live_flow};
use crate::model::{Area, AutomationDef, Domain, Entity, SceneDef};

/// What the dashboard is mostly for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Focus {
    #[default]
    Everyday,
    Climate,
    Energy,
    /// A tablet on the wall: large tiles, a clock, few details.
    Display,
}

/// Everything a dashboard can show.
pub struct Home<'a> {
    pub areas: &'a [Area],
    pub entities: &'a [Entity],
    pub scenes: &'a [SceneDef],
    pub automations: &'a [AutomationDef],
}

/// A wanted card before it is placed. `target` is an area or entity id.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub kind: String,
    pub title: String,
    pub target: Option<String>,
    pub w: u8,
    pub h: u8,
}

/// Kinds with their smallest and largest size, and what they point at.
const KINDS: [(&str, Target, u8, u8, u8, u8); 11] = [
    ("rooms", Target::None, 6, 12, 3, 8),
    ("clock", Target::None, 3, 6, 3, 4),
    ("alerts", Target::None, 4, 12, 3, 4),
    ("area", Target::Area, 3, 6, 3, 5),
    ("entity", Target::Entity, 2, 6, 2, 3),
    ("climate", Target::Entity, 3, 4, 5, 5),
    ("sensor_graph", Target::Entity, 3, 12, 3, 5),
    ("energy_flow", Target::None, 4, 8, 5, 6),
    ("scenes", Target::None, 4, 12, 2, 4),
    ("automations", Target::None, 4, 8, 3, 6),
    ("activity", Target::None, 4, 8, 3, 6),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    None,
    Area,
    Entity,
}

pub fn kind_names() -> impl Iterator<Item = &'static str> {
    KINDS.iter().map(|k| k.0)
}

/// Readings about a device itself (signal, battery, mains voltage) do not belong on a dashboard.
pub fn is_diagnostic(e: &Entity) -> bool {
    e.attributes.get("entity_category").and_then(Value::as_str) == Some("diagnostic")
        || e.id.ends_with("_linkquality")
        || e.id.ends_with("_battery")
}

fn class(e: &Entity) -> &str {
    e.attributes
        .get("device_class")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn controllable(e: &Entity) -> bool {
    matches!(
        e.domain,
        Domain::Light | Domain::Switch | Domain::Fan | Domain::Cover | Domain::Lock
    )
}

fn card(kind: &str, title: impl Into<String>, target: Option<&str>, w: u8, h: u8) -> Card {
    Card {
        kind: kind.to_string(),
        title: title.into(),
        target: target.map(String::from),
        w,
        h,
    }
}

/// The cards the rules pick for `focus`, most important first.
pub fn design(home: &Home<'_>, focus: Focus) -> Vec<Card> {
    let shown: Vec<&Entity> = home.entities.iter().filter(|e| !is_diagnostic(e)).collect();
    let display = focus == Focus::Display;
    let mut out = Vec::new();

    let watches = home.entities.iter().any(|e| {
        e.domain == Domain::Lock
            || class(e) == "door"
            || e.unit.as_deref() == Some("ppm")
            || e.id.ends_with("_battery")
    });
    if display {
        out.push(card("clock", "Clock", None, 5, 3));
    }
    if watches {
        out.push(card("alerts", "Needs attention", None, 6, 3));
    }
    if !home.scenes.is_empty() {
        let rows = if home.scenes.len() > 8 { 3 } else { 2 };
        out.push(card(
            "scenes",
            "Scenes",
            None,
            if watches { 6 } else { 12 },
            rows,
        ));
    }

    let used: Vec<&Area> = home
        .areas
        .iter()
        .filter(|a| shown.iter().any(|e| e.area_id.as_deref() == Some(&a.id)))
        .collect();
    match used.len() {
        0 => {}
        1..=3 => {
            for a in &used {
                out.push(card("area", &a.name, Some(&a.id), 4, 4));
            }
        }
        n => out.push(card("rooms", "Rooms", None, 12, if n > 6 { 5 } else { 3 })),
    }

    let climates = shown.iter().filter(|e| e.domain == Domain::Climate);
    let metered = live_flow(home.entities).metered;
    let energy = card("energy_flow", "Energy now", None, 6, 5);
    if metered && focus == Focus::Energy {
        out.insert(0, energy.clone());
    }
    for e in climates.take(if focus == Focus::Climate { 6 } else { 2 }) {
        out.push(card("climate", &e.name, Some(&e.id), 3, 5));
    }
    if metered && focus != Focus::Energy && focus != Focus::Climate {
        out.push(energy);
    }

    // What no room tile covers gets its own switch.
    let mut loose: Vec<&&Entity> = shown
        .iter()
        .filter(|e| controllable(e))
        .filter(|e| !used.iter().any(|a| e.area_id.as_deref() == Some(&a.id)))
        .collect();
    loose.sort_by_key(|e| match e.domain {
        Domain::Light => 0,
        Domain::Cover => 1,
        Domain::Lock => 2,
        _ => 3,
    });
    for e in loose.into_iter().take(8) {
        out.push(card("entity", &e.name, Some(&e.id), 3, 2));
    }

    let rank = |e: &Entity| -> Option<u8> {
        let order: &[&str] = match focus {
            Focus::Energy => &["W", "kW", "kWh", "°C"],
            Focus::Climate => &["°C", "%", "ppm", "µg/m³"],
            _ => &["°C", "ppm", "%", "W"],
        };
        let unit = e.unit.as_deref()?;
        order
            .iter()
            .position(|u| *u == unit)
            .and_then(|p| u8::try_from(p).ok())
    };
    let mut graphs: Vec<(u8, &&Entity)> = shown
        .iter()
        .filter(|e| matches!(e.domain, Domain::Sensor | Domain::Power))
        .filter(|e| class(e) != "battery")
        .filter_map(|e| rank(e).map(|r| (r, e)))
        .collect();
    graphs.sort_by_key(|(r, _)| *r);
    let count = match focus {
        Focus::Climate | Focus::Energy => 6,
        Focus::Everyday => 3,
        Focus::Display => 2,
    };
    for (_, e) in graphs.into_iter().take(count) {
        out.push(card("sensor_graph", &e.name, Some(&e.id), 4, 3));
    }

    if !home.automations.is_empty() && focus == Focus::Everyday {
        out.push(card("automations", "Automations", None, 6, 4));
        out.push(card("activity", "Recent activity", None, 6, 4));
    }
    out
}

/// Drops cards that point at nothing or appear twice, limits sizes, and fills every row of the
/// 12-column grid so that no gaps stay.
pub fn arrange(cards: Vec<Card>, home: &Home<'_>) -> Vec<DashboardWidget> {
    let mut seen = HashSet::new();
    let mut valid: Vec<(Card, u8)> = Vec::new();
    for mut c in cards {
        let Some((kind, target, w0, w1, h0, h1)) = KINDS.iter().find(|k| k.0 == c.kind).copied()
        else {
            continue;
        };
        let id = c.target.as_deref();
        let fits = match target {
            Target::None => {
                c.target = None;
                true
            }
            Target::Area => home.areas.iter().any(|a| Some(a.id.as_str()) == id),
            Target::Entity => home.entities.iter().any(|e| {
                Some(e.id.as_str()) == id
                    && match kind {
                        "climate" => e.domain == Domain::Climate,
                        "sensor_graph" => matches!(e.domain, Domain::Sensor | Domain::Power),
                        _ => true,
                    }
            }),
        };
        if !fits || !seen.insert((c.kind.clone(), c.target.clone())) || valid.len() >= 24 {
            continue;
        }
        c.w = c.w.clamp(w0, w1);
        c.h = c.h.clamp(h0, h1);
        valid.push((c, w1));
    }

    let mut rows: Vec<Vec<(Card, u8)>> = Vec::new();
    for (c, max) in valid {
        let fits = rows
            .last()
            .is_some_and(|r| r.iter().map(|(x, _)| x.w).sum::<u8>() + c.w <= 12);
        if fits && let Some(row) = rows.last_mut() {
            row.push((c, max));
        } else {
            rows.push(vec![(c, max)]);
        }
    }
    let mut out = Vec::new();
    for mut row in rows {
        let height = row.iter().map(|(c, _)| c.h).max().unwrap_or(3);
        let mut free = 12 - row.iter().map(|(c, _)| c.w).sum::<u8>();
        while free > 0 {
            // The narrowest card grows first; nothing grows past what still looks right.
            let Some((c, _)) = row
                .iter_mut()
                .filter(|(c, max)| c.w < *max)
                .min_by_key(|(c, _)| c.w)
            else {
                break;
            };
            c.w += 1;
            free -= 1;
        }
        for (mut c, _) in row {
            if let Some(k) = KINDS.iter().find(|k| k.0 == c.kind) {
                c.h = height.clamp(k.4, k.5);
            }
            let mut config = json!({ "w": c.w, "h": c.h });
            match (c.kind.as_str(), &c.target) {
                ("area", Some(id)) => config["areaId"] = json!(id),
                (_, Some(id)) => config["entityId"] = json!(id),
                _ => {}
            }
            let title: String = c.title.trim().chars().take(60).collect();
            out.push(DashboardWidget {
                id: format!("w-{}-{}", c.kind, out.len() + 1),
                kind: c.kind,
                title,
                span: c.w,
                config,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn entity(id: &str, domain: &str, unit: Option<&str>, area: Option<&str>) -> Entity {
        serde_json::from_value(json!({
            "id": id, "deviceId": id, "areaId": area, "bridgeId": "b", "protocol": "zigbee",
            "name": id, "domain": domain, "state": "1", "numericValue": 1.0, "unit": unit,
            "attributes": {}, "lastChanged": Utc::now(), "lastUpdated": Utc::now()
        }))
        .unwrap()
    }

    #[test]
    fn fills_rows_and_skips_signal_strength() {
        let areas = [Area {
            id: "bath".into(),
            name: "Bathroom".into(),
            floor: "ground".into(),
            icon: None,
        }];
        let entities = [
            entity("sensor.a_temperature", "sensor", Some("°C"), Some("bath")),
            entity("sensor.a_linkquality", "sensor", Some("lqi"), Some("bath")),
            entity("light.desk", "light", None, None),
        ];
        let home = Home {
            areas: &areas,
            entities: &entities,
            scenes: &[],
            automations: &[],
        };
        for focus in [
            Focus::Everyday,
            Focus::Climate,
            Focus::Energy,
            Focus::Display,
        ] {
            let widgets = arrange(design(&home, focus), &home);
            assert!(!widgets.is_empty());
            assert!(!json!(widgets).to_string().contains("linkquality"));
            assert!(widgets.iter().any(|w| w.config["entityId"] == "light.desk"));
        }
    }

    #[test]
    fn made_up_cards_are_dropped_and_sizes_limited() {
        let entities = [entity("sensor.t", "sensor", Some("°C"), None)];
        let home = Home {
            areas: &[],
            entities: &entities,
            scenes: &[],
            automations: &[],
        };
        let widgets = arrange(
            vec![
                card("sensor_graph", "Outside", Some("sensor.t"), 1, 99),
                card("sensor_graph", "Again", Some("sensor.t"), 4, 3),
                card("sensor_graph", "Ghost", Some("sensor.none"), 4, 3),
                card("custom", "Script", None, 4, 3),
            ],
            &home,
        );
        assert_eq!(widgets.len(), 1);
        assert_eq!((widgets[0].span, &widgets[0].config["h"]), (12, &json!(5)));
    }
}
