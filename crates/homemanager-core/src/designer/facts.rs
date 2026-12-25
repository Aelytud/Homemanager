//! What the entities of a home are good for: which ones people use, which only describe a device,
//! and which room each of them belongs to.

use std::cmp::Reverse;

use serde_json::Value;

use super::{Home, Options};
use crate::energy::{BatteryKind, EnergyFlow, live_flow};
use crate::model::{Area, Domain, Entity};

/// Readings about a device itself (signal, battery, mains voltage) do not belong on a dashboard.
pub fn is_diagnostic(e: &Entity) -> bool {
    e.attributes.get("entity_category").and_then(Value::as_str) == Some("diagnostic")
        || ["_linkquality", "_battery", "_voltage", "_current"]
            .iter()
            .any(|s| e.id.ends_with(s))
}

pub(super) fn class(e: &Entity) -> &str {
    e.attributes
        .get("device_class")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn has(e: &Entity, words: &[&str]) -> bool {
    let text = format!("{} {}", e.id, e.name).to_lowercase();
    words.iter().any(|w| text.contains(w))
}

pub(super) fn controllable(e: &Entity) -> bool {
    matches!(
        e.domain,
        Domain::Light | Domain::Switch | Domain::Fan | Domain::Cover | Domain::Lock
    )
}

const MEDIA: [&str; 14] = [
    "television",
    "fernseh",
    "_tv",
    " tv",
    "tv ",
    "speaker",
    "soundbar",
    "amplifier",
    "verstärker",
    "receiver",
    "playstation",
    "xbox",
    "hifi",
    "sonos",
];
/// Things that must not be switched off by a stray touch.
const APPLIANCE: [&str; 20] = [
    "fridge",
    "freezer",
    "refrigerator",
    "kühlschrank",
    "gefrier",
    "washing",
    "washer",
    "dryer",
    "dishwasher",
    "waschmaschine",
    "trockner",
    "spülmaschine",
    "oven",
    "wallbox",
    "charger",
    "server",
    "router",
    "rack",
    "inverter",
    "wechselrichter",
];
const OUTSIDE: [&str; 12] = [
    "outside", "outdoor", "außen", "aussen", "garden", "garten", "balcony", "balkon", "terrace",
    "terrasse", "weather", "wetter",
];
const TARGET: [&str; 4] = ["target", "setpoint", "soll", "calibration"];

fn is_media(e: &Entity) -> bool {
    has(e, &MEDIA)
}

fn is_appliance(e: &Entity) -> bool {
    has(e, &APPLIANCE)
}

pub(super) fn is_power(e: &Entity) -> bool {
    e.domain == Domain::Power
        || matches!(e.unit.as_deref(), Some("W" | "kW" | "Wh" | "kWh"))
        || e.attributes.get("energy_role").is_some()
}

fn is_opening(e: &Entity) -> bool {
    e.domain == Domain::BinarySensor
        && matches!(
            class(e),
            "door" | "window" | "garage_door" | "opening" | "contact"
        )
}

/// What the card "Needs attention" looks at.
pub(super) fn watched(e: &Entity) -> bool {
    e.domain == Domain::Lock
        || is_opening(e)
        || matches!(class(e), "smoke" | "gas" | "moisture" | "carbon_monoxide")
        || e.unit.as_deref() == Some("ppm")
}

/// Readings and switches a person would look for.
pub(super) fn worth_showing(e: &Entity) -> bool {
    !is_diagnostic(e)
        && (controllable(e)
            || e.domain == Domain::Climate
            || e.domain == Domain::BinarySensor
            || e.unit.is_some())
        && !(e.unit.is_some() && has(e, &TARGET))
}

/// Which reading of a device says the most, lowest first.
pub(super) fn reading_rank(e: &Entity) -> usize {
    const UNITS: [&str; 8] = ["°C", "ppm", "W", "kW", "%", "µg/m³", "lx", "kWh"];
    e.unit
        .as_deref()
        .and_then(|u| UNITS.iter().position(|x| *x == u))
        .unwrap_or(UNITS.len())
}

/// "Bathroom temperature" instead of "Bathroom climate Temperature".
pub(super) fn reading_title(e: &Entity, room: Option<&Area>) -> String {
    let what = match (e.unit.as_deref(), class(e)) {
        (Some("°C" | "°F"), _) => "temperature",
        (Some("ppm"), _) => "CO₂",
        (Some("%"), "humidity") => "humidity",
        (Some("W" | "kW"), _) => "power",
        _ => return e.name.clone(),
    };
    if let Some(r) = room {
        return format!("{} {what}", r.name);
    }
    // The label a bridge appends is the last word of the name.
    let lower = e.name.to_lowercase();
    let short = lower
        .strip_suffix(&what.to_lowercase())
        .and_then(|rest| e.name.get(..rest.len()))
        .map_or("", str::trim);
    if short.is_empty() {
        e.name.clone()
    } else {
        format!("{short} {what}")
    }
}

/// The flow of energy with the batteries called what their readings are called.
fn named_flow(entities: &[Entity]) -> EnergyFlow {
    let mut flow = live_flow(entities);
    for b in flow.batteries.iter_mut().filter(|b| b.name.is_empty()) {
        // "Rack UPS" from "Rack UPS load" and "Rack UPS charge".
        let mut names = entities
            .iter()
            .filter(|e| e.device_id == b.device_id)
            .map(|e| e.name.split(' ').collect::<Vec<_>>());
        let Some(mut common) = names.next() else {
            continue;
        };
        let mut single = true;
        for words in names {
            single = false;
            let same = common
                .iter()
                .zip(&words)
                .take_while(|(a, b)| a == b)
                .count();
            common.truncate(same);
        }
        if single && common.len() > 1 {
            common.pop();
        }
        b.name = if common.is_empty() {
            "Battery".to_string()
        } else {
            common.join(" ")
        };
    }
    flow
}

/// One room with what is in it.
pub(super) struct Room<'a> {
    pub area: &'a Area,
    pub lights: Vec<&'a Entity>,
    pub climates: Vec<&'a Entity>,
    pub covers: Vec<&'a Entity>,
    pub locks: Vec<&'a Entity>,
    /// Plugs and fans that are safe to switch, without media.
    pub switches: Vec<&'a Entity>,
    pub media: Vec<&'a Entity>,
    pub temperature: Option<&'a Entity>,
    pub humidity: Option<&'a Entity>,
}

impl<'a> Room<'a> {
    /// Everything that can be used here, most wanted first.
    pub fn controls(&self) -> Vec<&'a Entity> {
        [
            &self.lights,
            &self.climates,
            &self.covers,
            &self.locks,
            &self.media,
            &self.switches,
        ]
        .into_iter()
        .flatten()
        .copied()
        .collect()
    }
}

/// The home sorted by use.
pub(super) struct Facts<'a> {
    /// Rooms with something in them, the most used first.
    pub rooms: Vec<Room<'a>>,
    /// Controls that are in no room.
    pub loose: Vec<&'a Entity>,
    /// One temperature per room, then those without a room; not the ones outside.
    pub temperatures: Vec<&'a Entity>,
    pub outside: Option<&'a Entity>,
    pub humidities: Vec<&'a Entity>,
    pub co2: Vec<&'a Entity>,
    pub climates: Vec<&'a Entity>,
    pub covers: Vec<&'a Entity>,
    pub media: Vec<&'a Entity>,
    pub openings: Vec<&'a Entity>,
    pub cameras: Vec<&'a Entity>,
    /// Consumers with a power meter, without solar, grid and batteries.
    pub meters: Vec<&'a Entity>,
    /// Readings nothing else covers, such as light level or rain.
    pub others: Vec<&'a Entity>,
    pub flow: EnergyFlow,
    pub scenes: usize,
    pub automations: usize,
    /// Something here can need attention.
    pub watched: bool,
    pub pins: Vec<&'a Entity>,
}

/// Rooms people are in most, in case two have the same number of devices.
fn room_weight(name: &str) -> usize {
    let n = name.to_lowercase();
    let any = |w: &[&str]| w.iter().any(|x| n.contains(x));
    if any(&["living", "wohn"]) {
        9
    } else if any(&["kitchen", "küche"]) {
        7
    } else if any(&["bed", "schlaf"]) {
        6
    } else if any(&["office", "büro", "study"]) {
        5
    } else if any(&[
        "bath", "bad", "dining", "ess", "hall", "flur", "kid", "kind",
    ]) {
        4
    } else if any(&["basement", "keller", "garage", "attic", "storage"]) {
        0
    } else {
        2
    }
}

impl<'a> Facts<'a> {
    #[allow(clippy::too_many_lines)] // one pass that sorts everything, easier to follow in one piece
    pub fn new(home: &Home<'a>, options: &Options) -> Self {
        let skip = |e: &Entity| {
            e.area_id
                .as_ref()
                .is_some_and(|a| options.skip_rooms.contains(a))
        };
        let shown: Vec<&'a Entity> = home
            .entities
            .iter()
            .filter(|e| worth_showing(e) && !skip(e))
            .collect();
        let outdoor_area = |e: &Entity| {
            home.areas
                .iter()
                .find(|a| Some(&a.id) == e.area_id.as_ref())
                .is_some_and(|a| {
                    let n = a.name.to_lowercase();
                    OUTSIDE.iter().any(|w| n.contains(w))
                })
        };
        let is_outside = |e: &Entity| has(e, &OUTSIDE) || outdoor_area(e);
        let is_temp = |e: &Entity| {
            matches!(e.domain, Domain::Sensor)
                && matches!(e.unit.as_deref(), Some("°C" | "°F"))
                && e.numeric_value.is_some()
        };
        let climate_devices: Vec<&str> = shown
            .iter()
            .filter(|e| e.domain == Domain::Climate)
            .map(|e| e.device_id.as_str())
            .collect();
        // A sensor of its own measures better than the radiator under the window.
        let own = |e: &Entity| !climate_devices.contains(&e.device_id.as_str());
        let is_humidity = |e: &Entity| {
            e.unit.as_deref() == Some("%")
                && (class(e) == "humidity" || has(e, &["humid", "feucht"]))
                && e.numeric_value.is_some()
        };

        let mut rooms: Vec<(usize, Room<'a>)> = home
            .areas
            .iter()
            .filter_map(|area| {
                let here: Vec<&'a Entity> = shown
                    .iter()
                    .copied()
                    .filter(|e| e.area_id.as_deref() == Some(area.id.as_str()))
                    .collect();
                if here.is_empty() {
                    return None;
                }
                let of = |f: &dyn Fn(&Entity) -> bool| -> Vec<&'a Entity> {
                    here.iter().copied().filter(|e| f(e)).collect()
                };
                let plug = |e: &Entity| matches!(e.domain, Domain::Switch | Domain::Fan);
                let room = Room {
                    area,
                    lights: of(&|e| e.domain == Domain::Light),
                    climates: of(&|e| e.domain == Domain::Climate),
                    covers: of(&|e| e.domain == Domain::Cover),
                    locks: of(&|e| e.domain == Domain::Lock),
                    media: of(&|e| plug(e) && is_media(e)),
                    switches: of(&|e| plug(e) && !is_media(e) && !is_appliance(e)),
                    temperature: here
                        .iter()
                        .copied()
                        .filter(|e| is_temp(e))
                        .min_by_key(|e| !own(e)),
                    humidity: here.iter().copied().find(|e| is_humidity(e)),
                };
                let first = options
                    .first_rooms
                    .iter()
                    .position(|id| *id == area.id)
                    .map_or(0, |p| 1000 - p);
                let score = first + room.controls().len().min(8) * 2 + room_weight(&area.name) * 2;
                Some((score, room))
            })
            .collect();
        rooms.sort_by_key(|(score, _)| Reverse(*score));
        let rooms: Vec<Room<'a>> = rooms.into_iter().map(|(_, r)| r).collect();

        let in_room = |e: &Entity| rooms.iter().any(|r| Some(&r.area.id) == e.area_id.as_ref());
        // Rooms first and in their order, then whatever has no room.
        let by_room = |f: &dyn Fn(&Entity) -> bool| -> Vec<&'a Entity> {
            let mut out: Vec<&'a Entity> = Vec::new();
            for r in &rooms {
                out.extend(
                    shown
                        .iter()
                        .copied()
                        .filter(|e| e.area_id.as_deref() == Some(r.area.id.as_str()) && f(e)),
                );
            }
            out.extend(shown.iter().copied().filter(|e| !in_room(e) && f(e)));
            out
        };

        let mut temperatures: Vec<&'a Entity> = rooms
            .iter()
            .filter_map(|r| r.temperature)
            .filter(|e| !is_outside(e))
            .collect();
        temperatures.extend(
            shown
                .iter()
                .copied()
                .filter(|e| is_temp(e) && !in_room(e) && !is_outside(e) && own(e)),
        );
        let mut humidities: Vec<&'a Entity> = rooms
            .iter()
            .filter_map(|r| r.humidity)
            .filter(|e| !is_outside(e))
            .collect();
        humidities.extend(
            shown
                .iter()
                .copied()
                .filter(|e| is_humidity(e) && !in_room(e) && !is_outside(e)),
        );
        let mut loose: Vec<&'a Entity> = shown
            .iter()
            .copied()
            .filter(|e| !in_room(e) && (controllable(e) || e.domain == Domain::Climate))
            .filter(|e| !is_appliance(e))
            .collect();
        loose.sort_by_key(|e| match e.domain {
            Domain::Light => 0,
            Domain::Climate => 1,
            Domain::Cover => 2,
            Domain::Lock => 3,
            _ => 4,
        });
        let mut meters: Vec<&'a Entity> = shown
            .iter()
            .copied()
            .filter(|e| matches!(e.unit.as_deref(), Some("W" | "kW")) && e.numeric_value.is_some())
            .filter(|e| {
                e.attributes.get("energy_role").is_none() && e.attributes.get("ups_role").is_none()
            })
            .collect();
        meters.sort_by(|a, b| {
            b.numeric_value
                .unwrap_or(0.0)
                .total_cmp(&a.numeric_value.unwrap_or(0.0))
        });
        let others = shown
            .iter()
            .copied()
            .filter(|e| {
                e.domain == Domain::Sensor
                    && e.numeric_value.is_some()
                    && !is_temp(e)
                    && !is_humidity(e)
                    && !is_power(e)
                    && e.unit.as_deref() != Some("ppm")
                    && e.attributes.get("ups_role").is_none()
            })
            .collect();

        Self {
            loose,
            temperatures,
            outside: shown.iter().copied().find(|e| is_temp(e) && is_outside(e)),
            humidities,
            co2: by_room(&|e| e.unit.as_deref() == Some("ppm")),
            climates: by_room(&|e| e.domain == Domain::Climate),
            covers: by_room(&|e| e.domain == Domain::Cover),
            media: by_room(&|e| matches!(e.domain, Domain::Switch | Domain::Fan) && is_media(e)),
            openings: by_room(&is_opening),
            cameras: by_room(&|e| {
                e.domain == Domain::BinarySensor && has(e, &["camera", "kamera", "doorbell"])
            }),
            meters,
            others,
            flow: named_flow(home.entities),
            scenes: home.scenes.len(),
            automations: home.automations.len(),
            watched: shown.iter().any(|e| watched(e)),
            pins: options
                .pins
                .iter()
                .filter_map(|id| home.entities.iter().find(|e| e.id == *id))
                .collect(),
            rooms,
        }
    }

    pub fn room_of(&self, e: &Entity) -> Option<&'a Area> {
        self.rooms
            .iter()
            .map(|r| r.area)
            .find(|a| Some(&a.id) == e.area_id.as_ref())
    }

    /// Rooms where something can be switched.
    pub fn usable_rooms(&self) -> Vec<&Room<'a>> {
        self.rooms
            .iter()
            .filter(|r| !r.controls().is_empty())
            .collect()
    }

    /// The power flow says something: there is a source to watch, or several consumers.
    pub fn has_flow(&self) -> bool {
        self.flow.has_solar
            || self.flow.has_grid_meter
            || self.flow.has_battery
            || self.meters.len() >= 3
    }

    pub fn backups(&self) -> Vec<(&str, &str)> {
        self.flow
            .batteries
            .iter()
            .filter(|b| matches!(b.kind, BatteryKind::Backup))
            .map(|b| (b.device_id.as_str(), b.name.as_str()))
            .collect()
    }

    pub fn storages(&self) -> Vec<(&str, &str)> {
        self.flow
            .batteries
            .iter()
            .filter(|b| matches!(b.kind, BatteryKind::Storage))
            .map(|b| (b.device_id.as_str(), b.name.as_str()))
            .collect()
    }
}
