use chrono::Utc;

use super::*;

fn area(id: &str, name: &str) -> Area {
    Area {
        id: id.into(),
        name: name.into(),
        floor: "ground".into(),
        icon: None,
    }
}

fn entity(id: &str, name: &str, area: Option<&str>, more: &Value) -> Entity {
    let domain = id.split('.').next().unwrap();
    let mut e = json!({
        "id": id, "deviceId": name, "areaId": area, "bridgeId": "b", "protocol": "zigbee",
        "name": name, "domain": domain, "state": "on", "numericValue": null, "unit": null,
        "attributes": {}, "lastChanged": Utc::now(), "lastUpdated": Utc::now()
    });
    for (k, v) in more.as_object().unwrap() {
        e[k] = v.clone();
    }
    serde_json::from_value(e).unwrap()
}

fn reading(id: &str, name: &str, area: Option<&str>, unit: &str, class: &str) -> Entity {
    entity(
        id,
        name,
        area,
        &json!({ "unit": unit, "numericValue": 21.0, "attributes": { "device_class": class } }),
    )
}

/// `rooms` rooms with lights, a thermostat, a window and sensors each.
fn house(rooms: usize) -> (Vec<Area>, Vec<Entity>) {
    let names = [
        "Living room",
        "Kitchen",
        "Bedroom",
        "Bathroom",
        "Office",
        "Hallway",
        "Garage",
        "Garden",
        "Kids room",
        "Guest room",
        "Basement",
        "Dining room",
    ];
    let mut areas = Vec::new();
    let mut out = Vec::new();
    for name in &names[..rooms] {
        let id = name.to_lowercase().replace(' ', "_");
        let at = Some(id.as_str());
        out.push(entity(
            &format!("light.{id}_ceiling"),
            &format!("{name} ceiling"),
            at,
            &json!({}),
        ));
        out.push(entity(
            &format!("light.{id}_lamp"),
            &format!("{name} lamp"),
            at,
            &json!({}),
        ));
        out.push(entity(
            &format!("climate.{id}"),
            &format!("{name} radiator"),
            at,
            &json!({}),
        ));
        out.push(entity(
            &format!("cover.{id}"),
            &format!("{name} blinds"),
            at,
            &json!({}),
        ));
        out.push(reading(
            &format!("sensor.{id}_temperature"),
            &format!("{name} climate Temperature"),
            at,
            "°C",
            "temperature",
        ));
        out.push(reading(
            &format!("sensor.{id}_target"),
            &format!("{name} radiator Target temperature"),
            at,
            "°C",
            "temperature",
        ));
        out.push(reading(
            &format!("sensor.{id}_humidity"),
            &format!("{name} climate Humidity"),
            at,
            "%",
            "humidity",
        ));
        out.push(reading(
            &format!("sensor.{id}_linkquality"),
            &format!("{name} climate Signal"),
            at,
            "lqi",
            "",
        ));
        out.push(entity(
            &format!("binary_sensor.{id}_window"),
            &format!("{name} window"),
            at,
            &json!({ "attributes": { "device_class": "door" } }),
        ));
        areas.push(area(&id, name));
    }
    (areas, out)
}

fn small() -> Vec<Entity> {
    let mut out = vec![
        reading(
            "sensor.climate_temperature",
            "Climate sensor Temperature",
            None,
            "°C",
            "temperature",
        ),
        reading(
            "sensor.climate_humidity",
            "Climate sensor Humidity",
            None,
            "%",
            "humidity",
        ),
        reading(
            "sensor.climate_battery",
            "Climate sensor Battery",
            None,
            "%",
            "battery",
        ),
    ];
    for (role, unit) in [
        ("charge", "%"),
        ("load", "W"),
        ("runtime", "min"),
        ("state", ""),
    ] {
        let mut e = entity(
            &format!("sensor.nut_rack_{role}"),
            &format!("Rack UPS {role}"),
            None,
            &json!({ "unit": unit, "numericValue": 90.0, "attributes": { "ups_role": role } }),
        );
        e.device_id = "nut_rack".into();
        out.push(e);
    }
    out
}

fn home<'a>(areas: &'a [Area], entities: &'a [Entity]) -> Home<'a> {
    Home {
        areas,
        entities,
        scenes: &[],
        automations: &[],
    }
}

fn as_cards(widgets: &[DashboardWidget]) -> Vec<Card> {
    widgets
        .iter()
        .map(|w| {
            let n = |k: &str| u8::try_from(w.config[k].as_u64().unwrap()).unwrap();
            Card::new(&w.kind, &w.title, &[], n("w"), n("h"))
        })
        .collect()
}

#[test]
fn every_proposal_fills_the_grid_whatever_is_chosen() {
    for rooms in [0, 1, 2, 3, 5, 9, 12] {
        let (areas, mut entities) = house(rooms);
        entities.extend(small());
        let home = home(&areas, &entities);
        for size in [Size::Compact, Size::Normal, Size::Large] {
            for hide in [
                vec![],
                vec![Group::Alerts],
                vec![Group::Rooms, Group::Charts],
                vec![Group::Heating, Group::Blinds],
            ] {
                let options = Options {
                    size,
                    hide,
                    ..Options::default()
                };
                for p in propose(&home, &options) {
                    let cards = as_cards(&p.widgets);
                    assert!(is_gap_free(&cards), "{} rooms, {}: {cards:#?}", rooms, p.id);
                    assert!(cards.len() <= MAX_CARDS);
                    // Leaving out any single card closes the gap it leaves.
                    for w in &p.widgets {
                        let target = ["entityId", "areaId", "deviceId"]
                            .iter()
                            .find_map(|k| w.config[k].as_str());
                        let key = target.map_or(w.kind.clone(), |t| format!("{}:{t}", w.kind));
                        let less = Options {
                            without: vec![key],
                            ..options.clone()
                        };
                        for q in propose(&home, &less) {
                            assert!(is_gap_free(&as_cards(&q.widgets)));
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn proposals_differ_and_show_nothing_pointless() {
    let (areas, entities) = house(6);
    let mut areas = areas;
    areas.push(area("empty", "Attic"));
    let all = propose(&home(&areas, &entities), &Options::default());
    let ids: Vec<&str> = all.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["overview", "rooms", "minimal", "wall", "climate"]);
    for p in &all {
        let text = json!(p.widgets).to_string();
        for bad in ["linkquality", "_target", "\"empty\""] {
            assert!(!text.contains(bad), "{} shows {bad}", p.id);
        }
        let mut seen = HashSet::new();
        for w in &p.widgets {
            let mut c = w.config.clone();
            c["w"] = json!(0);
            assert!(
                seen.insert(format!("{}{}{c}", w.kind, w.title)),
                "{} twice in {}",
                w.title,
                p.id
            );
        }
    }
    let wall: Vec<Card> = as_cards(&all[3].widgets);
    let cells: u32 = wall.iter().map(|c| u32::from(c.w) * u32::from(c.h)).sum();
    assert!(cells <= 12 * 8, "a wall tablet does not scroll");
}

#[test]
fn a_ups_and_a_sensor_make_a_page() {
    let entities = small();
    let p = &propose(&home(&[], &entities), &Options::default())[0];
    let kinds: Vec<&str> = p.widgets.iter().map(|w| w.kind.as_str()).collect();
    assert_eq!(
        kinds,
        ["sensor_graph", "sensor_graph", "battery", "sensor_graph"]
    );
    assert_eq!(p.widgets[0].title, "Climate sensor temperature");
    assert!(!json!(p.widgets).to_string().contains("climate_battery"));
}

#[test]
fn wishes_become_options() {
    let (areas, entities) = house(6);
    let home = home(&areas, &entities);
    let w = Wish::read("Office first, big cards. No automations and scenes", &home);
    assert_eq!(w.options.first_rooms, ["office"]);
    assert_eq!(w.options.size, Size::Large);
    assert_eq!(w.options.hide, [Group::Automations, Group::Scenes]);
    assert_eq!(w.unclear.len(), 0);

    let w = Wish::read("nur Küche und Wohnzimmer, ohne Rollos", &home);
    assert_eq!(
        w.options.skip_rooms,
        ["bedroom", "bathroom", "office", "hallway"]
    );
    assert_eq!(w.options.hide, [Group::Blinds]);

    let w = Wish::read("bedroom lamp on top, for the wall, purple", &home);
    assert_eq!(w.options.pins, ["light.bedroom_lamp"]);
    assert_eq!(w.style, Some(Style::Wall));
    assert_eq!(w.unclear, ["purple"]);

    let mut options = Options {
        hide: vec![Group::Clock],
        ..Options::default()
    };
    options.merge(&Wish::read("with a clock", &home).options);
    assert_eq!(options.hide.len(), 0);
    let overview = &propose(&home, &options)[0];
    assert!(overview.widgets.iter().any(|w| w.kind == "clock"));
}

#[test]
fn a_wanted_room_and_group_go_up() {
    let (areas, entities) = house(6);
    let home = home(&areas, &entities);
    let options = Options {
        first_rooms: vec!["hallway".into()],
        first: vec![Group::Charts],
        ..Options::default()
    };
    let all = propose(&home, &options);
    assert_eq!(all[1].widgets[0].title, "Hallway");
    let rooms = all[0].widgets.iter().find(|w| w.kind == "rooms").unwrap();
    assert_eq!(rooms.config["areaIds"][0], "hallway");
}

#[test]
fn made_up_cards_are_dropped_and_sizes_limited() {
    let entities = small();
    let widgets = arrange(
        vec![
            Card::new(
                "sensor_graph",
                "Outside",
                &["sensor.climate_temperature"],
                1,
                99,
            ),
            Card::new(
                "sensor_graph",
                "Outside",
                &["sensor.climate_temperature"],
                4,
                3,
            ),
            Card::new("sensor_graph", "Ghost", &["sensor.none"], 4, 3),
            Card::new("custom", "Script", &[], 4, 3),
        ],
        &home(&[], &entities),
    );
    assert_eq!(widgets.len(), 1);
    assert_eq!((widgets[0].span, &widgets[0].config["h"]), (12, &json!(6)));
}

#[test]
fn new_devices_are_noticed_until_a_card_shows_them() {
    let (areas, mut entities) = house(5);
    entities.push(entity("switch.fan_plug", "Fan plug", None, &json!({})));
    let device: Device = serde_json::from_value(json!({
        "id": "Fan plug", "name": "Fan plug", "areaId": null, "protocol": "zigbee", "bridgeId": "b",
        "manufacturer": "", "model": "", "swVersion": "", "ieeeOrNodeId": "", "status": "online",
        "lqi": null, "batteryPct": null, "lastSeen": Utc::now(), "metadata": {}
    }))
    .unwrap();
    let devices = [device];
    let home = home(&areas, &entities);
    let mut widgets = arrange(vec![Card::new("rooms", "Rooms", &[], 12, 4)], &home);
    let (left, cards) = missing(&home, &devices, &widgets);
    assert_eq!((left.len(), cards.len()), (1, 1));
    assert_eq!(cards[0].config["entityId"], "switch.fan_plug");
    widgets.extend(cards);
    assert_eq!(missing(&home, &devices, &widgets).0.len(), 0);
}
