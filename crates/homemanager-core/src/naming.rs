//! Names people can read, and keeping the ones they chose.
//!
//! Radios report `0xa4c138773a52c993` and `linkquality`. A new device gets a name from what it
//! does ("Climate sensor"), its readings get plain words ("Signal strength"). As soon as somebody
//! renames a device or puts it in a room, that choice wins over whatever the bridge reports next.

use serde_json::{Value, json};

use serde::Serialize;

use crate::model::{Area, Device, Entity};

/// Device metadata: the name was typed by a person.
pub const META_CUSTOM_NAME: &str = "custom_name";
/// Device metadata: the room (or "no room") was chosen by a person.
pub const META_CUSTOM_AREA: &str = "custom_area";
/// Device metadata: when it was seen for the first time.
pub const META_JOINED: &str = "joined_at";
/// Device metadata: found, but nobody has looked at it yet.
pub const META_NEW: &str = "is_new";
/// Device metadata: the name the bridge would use; readings carry it as a prefix.
pub const META_SOURCE_NAME: &str = "source_name";

const ATTR_CUSTOM_NAME: &str = "custom_name";
const ATTR_CUSTOM_AREA: &str = "custom_area";

fn flag(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn set(v: &mut Value, key: &str, to: Value) {
    if !v.is_object() {
        *v = json!({});
    }
    if let Some(map) = v.as_object_mut() {
        map.insert(key.to_string(), to);
    }
}

/// True for addresses and serial numbers, which nobody would pick as a name.
pub fn is_machine_name(name: &str) -> bool {
    let n = name.trim();
    let hex = n.strip_prefix("0x").unwrap_or(n);
    let digits: String = hex.chars().filter(|c| !matches!(c, ':' | '-')).collect();
    n.is_empty() || (digits.len() >= 8 && digits.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Plain words for the property names of `Zigbee2MQTT` and similar sources.
pub fn property_label(prop: &str) -> String {
    let known = match prop {
        "linkquality" => "Signal strength",
        "battery_soc" | "soc" => "Charge",
        "battery_low" => "Battery low",
        "local_temperature" => "Temperature",
        "device_temperature" => "Device temperature",
        "soil_moisture" => "Soil moisture",
        "co2" => "CO₂",
        "eco2" => "CO₂ equivalent",
        "voc" | "voc_index" | "voc_parts" => "Air quality",
        "pm25" => "Fine dust",
        "pm10" => "Dust",
        "illuminance" | "illuminance_lux" => "Brightness",
        "occupancy" => "Motion",
        "presence" => "Presence",
        "contact" => "Opening",
        "water_leak" => "Water leak",
        "tamper" => "Tampering",
        "child_lock" => "Child lock",
        "window_detection" | "window_open" => "Open window detection",
        "ac_frequency" => "Mains frequency",
        "power_factor" => "Power factor",
        "current_heating_setpoint" | "occupied_heating_setpoint" => "Target temperature",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_string();
    }
    let words = prop.replace(['_', '-'], " ");
    let mut chars = words.trim().chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => "Value".to_string(),
    }
}

/// What a device is, from the kinds and properties it exposes.
pub fn describe_device(exposes: &[&str]) -> &'static str {
    let has = |p: &str| exposes.contains(&p);
    let any = |list: &[&str]| list.iter().any(|p| has(p));
    if has("light") {
        "Light"
    } else if has("climate") {
        "Thermostat"
    } else if has("cover") {
        "Blind"
    } else if has("lock") {
        "Door lock"
    } else if has("fan") {
        "Fan"
    } else if has("smoke") {
        "Smoke detector"
    } else if any(&["gas", "carbon_monoxide"]) {
        "Gas detector"
    } else if has("water_leak") {
        "Leak sensor"
    } else if has("contact") {
        "Door sensor"
    } else if has("presence") {
        "Presence sensor"
    } else if has("occupancy") {
        "Motion sensor"
    } else if has("soil_moisture") {
        "Plant sensor"
    } else if any(&["co2", "eco2", "voc", "voc_index", "pm25"]) {
        "Air sensor"
    } else if has("switch") && any(&["power", "energy", "current"]) {
        "Smart plug"
    } else if has("switch") {
        "Switch"
    } else if has("action") {
        "Button"
    } else if has("temperature") && has("humidity") {
        "Climate sensor"
    } else if has("temperature") {
        "Temperature sensor"
    } else if has("humidity") {
        "Humidity sensor"
    } else if any(&["illuminance", "illuminance_lux"]) {
        "Light sensor"
    } else if any(&["power", "energy"]) {
        "Power meter"
    } else if has("vibration") {
        "Vibration sensor"
    } else {
        "Device"
    }
}

/// `base`, or `base 2`, `base 3` … when the name is taken.
pub fn unique_name<'a>(base: &str, taken: impl Iterator<Item = &'a str>) -> String {
    let taken: Vec<String> = taken.map(str::to_lowercase).collect();
    let free = |n: &str| !taken.contains(&n.to_lowercase());
    if free(base) {
        return base.to_string();
    }
    (2..=9999)
        .map(|i| format!("{base} {i}"))
        .find(|n| free(n))
        .unwrap_or_else(|| base.to_string())
}

/// Rooms people have, with the words that stand for them in device names (English and German).
const ROOMS: [(&str, &[&str]); 16] = [
    (
        "Living room",
        &["living room", "living", "lounge", "wohnzimmer"],
    ),
    ("Kitchen", &["kitchen", "küche", "kueche"]),
    ("Dining room", &["dining room", "dining", "esszimmer"]),
    ("Bedroom", &["bedroom", "schlafzimmer"]),
    ("Kids room", &["kids room", "nursery", "kinderzimmer"]),
    ("Guest room", &["guest room", "gästezimmer"]),
    ("Bathroom", &["bathroom", "bath", "badezimmer", "bad"]),
    ("Toilet", &["toilet", "wc"]),
    (
        "Office",
        &["office", "study", "büro", "buero", "arbeitszimmer"],
    ),
    (
        "Hallway",
        &["hallway", "hall", "corridor", "entrance", "flur", "eingang"],
    ),
    (
        "Laundry room",
        &["laundry room", "laundry", "utility room", "waschküche"],
    ),
    ("Attic", &["attic", "loft", "dachboden"]),
    ("Basement", &["basement", "cellar", "keller"]),
    ("Garage", &["garage"]),
    (
        "Terrace",
        &["terrace", "patio", "terrasse", "balcony", "balkon"],
    ),
    ("Garden", &["garden", "backyard", "garten"]),
];

/// The room a device name speaks of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RoomGuess {
    /// Id of the room; `None` when it does not exist yet.
    pub id: Option<String>,
    pub name: String,
}

/// `Hallway-lamp_2` as ` hallway lamp 2 `, so that whole words can be looked up.
fn words(text: &str) -> String {
    let spaced: String = text
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let joined: Vec<&str> = spaced.split_whitespace().collect();
    format!(" {} ", joined.join(" ").to_lowercase())
}

/// Finds the room in a name such as "Kitchen ceiling" or "`bad_heizung`". An existing room wins,
/// also under another word for it.
pub fn guess_room(name: &str, areas: &[Area]) -> Option<RoomGuess> {
    let name = words(name);
    let existing = |a: &Area| RoomGuess {
        id: Some(a.id.clone()),
        name: a.name.clone(),
    };
    if let Some(a) = areas
        .iter()
        .filter(|a| !a.name.trim().is_empty() && name.contains(&words(&a.name)))
        .max_by_key(|a| a.name.len())
    {
        return Some(existing(a));
    }
    // The first room word counts: "Kitchen light garden side" hangs in the kitchen.
    let (label, terms) = ROOMS
        .iter()
        .filter_map(|(label, terms)| {
            let at = terms.iter().filter_map(|t| name.find(&words(t))).min()?;
            Some((at, (label, terms)))
        })
        .min_by_key(|(at, _)| *at)?
        .1;
    let same = areas.iter().find(|a| {
        let area = words(&a.name);
        terms.iter().any(|t| area.contains(&words(t)))
    });
    Some(same.map_or_else(
        || RoomGuess {
            id: None,
            name: (*label).to_string(),
        },
        existing,
    ))
}

/// Folds what a bridge reports into what is known: name and room chosen by people stay.
#[must_use]
pub fn adopt_device(existing: Option<&Device>, mut new: Device) -> Device {
    let source = new.name.clone();
    let Some(old) = existing else {
        set(&mut new.metadata, META_SOURCE_NAME, json!(source));
        set(&mut new.metadata, META_NEW, json!(true));
        set(&mut new.metadata, META_JOINED, json!(chrono::Utc::now()));
        return new;
    };
    let mut meta = old.metadata.as_object().cloned().unwrap_or_default();
    if let Some(fresh) = new.metadata.as_object() {
        meta.extend(fresh.clone());
    }
    new.metadata = Value::Object(meta);
    if flag(&old.metadata, META_CUSTOM_NAME) {
        new.name.clone_from(&old.name);
    }
    if flag(&old.metadata, META_CUSTOM_AREA) || new.area_id.is_none() {
        new.area_id.clone_from(&old.area_id);
    }
    // A bridge that hands back the device as it is known does not rename its source.
    if source != old.name || old.metadata.get(META_SOURCE_NAME).is_none() {
        set(&mut new.metadata, META_SOURCE_NAME, json!(source));
    }
    new.lqi = new.lqi.or(old.lqi);
    new.battery_pct = new.battery_pct.or(old.battery_pct);
    new
}

/// What a new meter measures, when its name says so: "Solar roof", "Grid meter", "House battery".
/// Only asked once; the person can change it at the device, and a cleared role stays cleared.
fn guess_energy_role(e: &Entity) -> Option<&'static str> {
    let property = e.attributes.get("property").and_then(Value::as_str)?;
    let name = words(&e.name);
    let any = |list: &[&str]| list.iter().any(|w| name.contains(&format!(" {w} ")));
    let storage = any(&[
        "house battery",
        "home battery",
        "solar battery",
        "powerwall",
        "hausspeicher",
        "batteriespeicher",
        "stromspeicher",
    ]);
    match (property, e.unit.as_deref()) {
        // One total per device; the single phases of a meter would count twice.
        ("power", Some("W" | "kW")) if storage => Some("battery"),
        ("battery_soc" | "soc" | "battery", Some("%")) if storage => Some("battery_soc"),
        ("power", Some("W" | "kW"))
            if any(&[
                "solar",
                "pv",
                "photovoltaic",
                "photovoltaik",
                "balkonkraftwerk",
            ]) =>
        {
            Some("solar")
        }
        ("power", Some("W" | "kW"))
            if any(&[
                "grid",
                "grid meter",
                "smart meter",
                "electricity meter",
                "stromzähler",
                "hauptzähler",
            ]) =>
        {
            Some("grid")
        }
        _ => None,
    }
}

/// The same for one reading or switch of `device`.
#[must_use]
pub fn adopt_entity(existing: Option<&Entity>, device: Option<&Device>, mut new: Entity) -> Entity {
    if let Some(dev) = device {
        let source = dev.metadata.get(META_SOURCE_NAME).and_then(Value::as_str);
        if let Some(rest) = source.and_then(|s| new.name.strip_prefix(s)) {
            new.name = format!("{}{rest}", dev.name);
        }
    }
    let custom_area = existing.is_some_and(|e| flag(&e.attributes, ATTR_CUSTOM_AREA));
    if let Some(old) = existing {
        if flag(&old.attributes, ATTR_CUSTOM_NAME) {
            new.name.clone_from(&old.name);
        }
        if custom_area || new.area_id.is_none() {
            new.area_id.clone_from(&old.area_id);
        }
        for key in ["energy_role", ATTR_CUSTOM_NAME, ATTR_CUSTOM_AREA] {
            if let Some(v) = old.attributes.get(key) {
                set(&mut new.attributes, key, v.clone());
            }
        }
    }
    if existing.is_none()
        && new.attributes.get("energy_role").is_none()
        && let Some(role) = guess_energy_role(&new)
    {
        set(&mut new.attributes, "energy_role", json!(role));
    }
    if new.area_id.is_none() && !custom_area {
        new.area_id = device.and_then(|d| d.area_id.clone());
    }
    new
}

/// Marks an entity as named or placed by a person.
pub fn mark_entity(entity: &mut Entity, named: bool, placed: bool) {
    if named {
        set(&mut entity.attributes, ATTR_CUSTOM_NAME, json!(true));
    }
    if placed {
        set(&mut entity.attributes, ATTR_CUSTOM_AREA, json!(true));
    }
}

/// Marks a device as seen, and as named or placed by a person.
pub fn mark_device(device: &mut Device, named: bool, placed: bool) {
    set(&mut device.metadata, META_NEW, json!(false));
    if named {
        set(&mut device.metadata, META_CUSTOM_NAME, json!(true));
    }
    if placed {
        set(&mut device.metadata, META_CUSTOM_AREA, json!(true));
    }
}

/// Carries a new device name and room over to one of its entities. True when it changed.
pub fn follow_device(entity: &mut Entity, before: &Device, after: &Device) -> bool {
    let mut changed = false;
    if before.name != after.name
        && !flag(&entity.attributes, ATTR_CUSTOM_NAME)
        && let Some(rest) = entity.name.strip_prefix(before.name.as_str())
    {
        entity.name = format!("{}{rest}", after.name);
        changed = true;
    }
    if entity.area_id != after.area_id && !flag(&entity.attributes, ATTR_CUSTOM_AREA) {
        entity.area_id.clone_from(&after.area_id);
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn device(name: &str) -> Device {
        serde_json::from_value(json!({
            "id": "d", "name": name, "areaId": null, "protocol": "zigbee", "bridgeId": "b",
            "manufacturer": "", "model": "", "swVersion": "", "ieeeOrNodeId": "", "status": "online",
            "lqi": null, "batteryPct": null, "lastSeen": Utc::now(), "metadata": {}
        }))
        .unwrap()
    }

    fn entity(name: &str) -> Entity {
        serde_json::from_value(json!({
            "id": "sensor.d_t", "deviceId": "d", "areaId": null, "bridgeId": "b",
            "protocol": "zigbee", "name": name, "domain": "sensor", "state": "1",
            "numericValue": 1.0, "unit": null, "attributes": {},
            "lastChanged": Utc::now(), "lastUpdated": Utc::now()
        }))
        .unwrap()
    }

    #[test]
    fn a_new_meter_knows_what_it_measures() {
        let meter = |name: &str, property: &str, unit: &str| {
            let mut e = entity(name);
            e.unit = Some(unit.to_string());
            e.attributes = json!({ "property": property });
            e
        };
        let role = |e: &Entity| e.attributes.get("energy_role").cloned();
        for (name, property, unit, expected) in [
            ("Solar roof Power", "power", "W", Some("solar")),
            ("Grid meter Power", "power", "W", Some("grid")),
            ("House battery Power", "power", "W", Some("battery")),
            (
                "House battery Charge",
                "battery_soc",
                "%",
                Some("battery_soc"),
            ),
            ("Solar roof Energy", "energy", "kWh", None),
            ("Grid meter Power phase a", "power_phase_a", "W", None),
            ("Gridley lamp Power", "power", "W", None),
            ("Kitchen fridge Power", "power", "W", None),
        ] {
            let e = adopt_entity(None, None, meter(name, property, unit));
            assert_eq!(role(&e), expected.map(|r| json!(r)), "{name}");
        }
        // Somebody chose "none": it is not guessed again.
        let cleared = meter("Solar roof Power", "power", "W");
        let again = adopt_entity(Some(&cleared), None, cleared.clone());
        assert_eq!(role(&again), None);
    }

    #[test]
    fn a_name_tells_the_room() {
        let area = |id: &str, name: &str| Area {
            id: id.into(),
            name: name.into(),
            floor: "ground".into(),
            icon: None,
        };
        let areas = [
            area("bath", "Bathroom"),
            area("a", "Anna"),
            area("mb", "Master bedroom"),
        ];
        let id = |n: &str| guess_room(n, &areas).and_then(|g| g.id);
        assert_eq!(id("bathroom_mirror").as_deref(), Some("bath"));
        assert_eq!(id("Bad Heizung").as_deref(), Some("bath"));
        assert_eq!(id("Anna desk lamp").as_deref(), Some("a"));
        assert_eq!(id("Bedroom blind").as_deref(), Some("mb"));
        // Part of another word is no room.
        assert_eq!(guess_room("Badge reader", &areas), None);
        assert_eq!(guess_room("Smart plug 3", &areas), None);
        let new = guess_room("Kitchen counter", &areas).unwrap();
        assert_eq!((new.id, new.name.as_str()), (None, "Kitchen"));
    }

    #[test]
    fn addresses_are_not_names() {
        assert!(is_machine_name("0xa4c138773a52c993"));
        assert!(is_machine_name("a4:c1:38:77:3a:52"));
        assert!(!is_machine_name("Study Lamp"));
        assert!(!is_machine_name("facade"));
    }

    #[test]
    fn names_say_what_it_is() {
        assert_eq!(
            describe_device(&["battery", "humidity", "temperature"]),
            "Climate sensor"
        );
        assert_eq!(describe_device(&["switch", "power"]), "Smart plug");
        assert_eq!(property_label("linkquality"), "Signal strength");
        assert_eq!(property_label("max_temperature"), "Max temperature");
        assert_eq!(
            unique_name("Light", ["light", "Light 2"].into_iter()),
            "Light 3"
        );
    }

    #[test]
    fn a_chosen_name_and_room_survive_the_next_report() {
        let first = adopt_device(None, device("Climate sensor"));
        assert_eq!(first.metadata[META_NEW], json!(true));
        let reading = adopt_entity(None, Some(&first), entity("Climate sensor Temperature"));

        let mut renamed = first.clone();
        renamed.name = "Bathroom".into();
        renamed.area_id = Some("bath".into());
        mark_device(&mut renamed, true, true);
        let mut moved = reading.clone();
        assert!(follow_device(&mut moved, &first, &renamed));
        assert_eq!(moved.name, "Bathroom Temperature");
        assert_eq!(moved.area_id.as_deref(), Some("bath"));

        let again = adopt_device(Some(&renamed), device("Climate sensor"));
        assert_eq!(again.name, "Bathroom");
        assert_eq!(again.area_id.as_deref(), Some("bath"));
        assert_eq!(again.metadata[META_NEW], json!(false));
        // Handing back the known device (battery, signal) must not lose the source name.
        let touched = adopt_device(Some(&again), again.clone());
        let next = adopt_entity(
            Some(&moved),
            Some(&touched),
            entity("Climate sensor Temperature"),
        );
        assert_eq!(next.name, "Bathroom Temperature");
        assert_eq!(next.area_id.as_deref(), Some("bath"));
    }
}
