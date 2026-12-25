//! Lays out a dashboard from what the home has. The rules here need no model and always give a
//! usable result: they look at rooms, devices and readings, build several different proposals and
//! fill the 12-column grid without gaps. An AI can propose cards instead; those go through the
//! same checks and the same layout.

use std::cmp::Reverse;
use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::energy::{BatteryKind, DashboardWidget, EnergyFlow, live_flow};
use crate::model::{Area, AutomationDef, Device, Domain, Entity, SceneDef};

mod facts;
mod styles;
mod wish;

pub use facts::is_diagnostic;
use facts::{Facts, reading_title};
pub use wish::Wish;

/// Columns of the grid.
const COLUMNS: u8 = 12;
/// More than this nobody scrolls through.
const MAX_CARDS: usize = 72;

/// Everything a dashboard can show.
pub struct Home<'a> {
    pub areas: &'a [Area],
    pub entities: &'a [Entity],
    pub scenes: &'a [SceneDef],
    pub automations: &'a [AutomationDef],
}

/// The kinds of proposals.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Style {
    #[default]
    Overview,
    Rooms,
    Climate,
    Energy,
    /// A tablet on the wall: large tiles that fit on one screen.
    Wall,
    Minimal,
}

impl Style {
    pub const ALL: [Self; 6] = [
        Self::Overview,
        Self::Rooms,
        Self::Minimal,
        Self::Wall,
        Self::Energy,
        Self::Climate,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Rooms => "By room",
            Self::Climate => "Climate",
            Self::Energy => "Energy",
            Self::Wall => "Wall tablet",
            Self::Minimal => "Minimal",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Overview => "The whole home on one page, most used things first",
            Self::Rooms => "One section per room with its switches",
            Self::Climate => "Heating, temperature, humidity and air",
            Self::Energy => "Where power comes from and what uses it",
            Self::Wall => "Large tiles that fit on one screen",
            Self::Minimal => "Only what you need every day",
        }
    }
}

/// How large the cards are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Size {
    Compact,
    #[default]
    Normal,
    Large,
}

/// Parts of a dashboard that can be switched on and off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Group {
    Alerts,
    Scenes,
    Rooms,
    Devices,
    Heating,
    Blinds,
    Openings,
    Media,
    Cameras,
    Energy,
    Batteries,
    Charts,
    Automations,
    Clock,
}

impl Group {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Alerts => "Needs attention",
            Self::Scenes => "Scenes",
            Self::Rooms => "Rooms",
            Self::Devices => "Lights and switches",
            Self::Heating => "Heating",
            Self::Blinds => "Blinds",
            Self::Openings => "Doors and windows",
            Self::Media => "Media",
            Self::Cameras => "Cameras",
            Self::Energy => "Energy",
            Self::Batteries => "Batteries and UPS",
            Self::Charts => "Charts",
            Self::Automations => "Automations",
            Self::Clock => "Clock",
        }
    }
}

/// What the person changed about a proposal.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    pub size: Size,
    /// Groups that are normally left out of this proposal.
    pub show: Vec<Group>,
    pub hide: Vec<Group>,
    /// Groups that go to the top.
    pub first: Vec<Group>,
    /// Rooms (ids) that go to the top.
    pub first_rooms: Vec<String>,
    /// Rooms (ids) that are left out.
    pub skip_rooms: Vec<String>,
    /// Devices (entity ids) with a card of their own at the top.
    pub pins: Vec<String>,
    /// Cards that are not wanted, by [`Card::key`].
    pub without: Vec<String>,
}

/// A wanted card before it is placed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub kind: String,
    pub title: String,
    /// What it shows: ids of a room, a device or of several readings.
    pub targets: Vec<String>,
    /// Shorter name inside a section of a room.
    pub label: Option<String>,
    pub w: u8,
    pub h: u8,
}

impl Card {
    pub fn new(kind: &str, title: impl Into<String>, targets: &[&str], w: u8, h: u8) -> Self {
        Self {
            kind: kind.to_string(),
            title: title.into(),
            targets: targets.iter().map(ToString::to_string).collect(),
            label: None,
            w,
            h,
        }
    }

    /// Names a card the same way every time, so that it can be left out.
    pub fn key(&self) -> String {
        if self.targets.is_empty() || self.kind == "rooms" {
            self.kind.clone()
        } else {
            format!("{}:{}", self.kind, self.targets.join(","))
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    None,
    /// One room.
    Area,
    /// Any number of rooms, in this order.
    Areas,
    /// One device or reading.
    Entity,
    /// Several of them.
    Entities,
    /// A battery or UPS by its device.
    Battery,
}

struct Kind {
    name: &'static str,
    target: Target,
    /// Width and height between which the card looks right.
    w: (u8, u8),
    h: (u8, u8),
    group: Group,
}

const fn kind(name: &'static str, target: Target, w: (u8, u8), h: (u8, u8), group: Group) -> Kind {
    Kind {
        name,
        target,
        w,
        h,
        group,
    }
}

const KINDS: [Kind; 19] = [
    kind("heading", Target::Area, (12, 12), (1, 1), Group::Rooms),
    kind("rooms", Target::Areas, (6, 12), (2, 10), Group::Rooms),
    kind("area", Target::Area, (2, 4), (2, 4), Group::Rooms),
    kind("entity", Target::Entity, (2, 6), (2, 3), Group::Devices),
    kind("devices", Target::Entities, (3, 8), (3, 8), Group::Devices),
    kind("readings", Target::Entities, (3, 8), (3, 8), Group::Charts),
    kind("climate", Target::Entity, (3, 6), (3, 5), Group::Heating),
    kind(
        "climate_list",
        Target::Entities,
        (4, 8),
        (3, 8),
        Group::Heating,
    ),
    kind(
        "sensor_graph",
        Target::Entities,
        (3, 12),
        (3, 6),
        Group::Charts,
    ),
    kind("energy_flow", Target::None, (5, 12), (5, 7), Group::Energy),
    kind(
        "energy_history",
        Target::None,
        (6, 12),
        (4, 6),
        Group::Energy,
    ),
    kind("consumers", Target::None, (3, 8), (3, 7), Group::Energy),
    kind("battery", Target::Battery, (3, 6), (3, 4), Group::Batteries),
    kind("alerts", Target::None, (3, 12), (2, 7), Group::Alerts),
    kind("scenes", Target::None, (4, 12), (1, 4), Group::Scenes),
    kind("clock", Target::None, (3, 6), (2, 4), Group::Clock),
    kind(
        "automations",
        Target::None,
        (4, 8),
        (3, 6),
        Group::Automations,
    ),
    kind("activity", Target::None, (4, 8), (3, 6), Group::Automations),
    kind("summary", Target::None, (3, 6), (2, 3), Group::Alerts),
];

fn kind_of(name: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.name == name)
}

/// Kinds an AI may use.
pub fn kind_names() -> impl Iterator<Item = &'static str> {
    KINDS
        .iter()
        .map(|k| k.name)
        .filter(|k| !matches!(*k, "summary" | "heading" | "battery"))
}

/// Cards that fill the whole width together.
#[derive(Debug, Clone)]
enum Band {
    /// Side by side with the same height.
    Row(Vec<Card>),
    /// One large card on the left, others stacked on the right.
    Split(Card, Vec<Card>),
}

impl Band {
    fn one(c: Card) -> Self {
        Self::Row(vec![c])
    }

    fn cards(&self) -> Vec<&Card> {
        match self {
            Self::Row(r) => r.iter().collect(),
            Self::Split(m, side) => std::iter::once(m).chain(side).collect(),
        }
    }

    /// The same band with only the cards `keep` likes.
    fn filter(self, keep: &impl Fn(&Card) -> bool) -> Self {
        match self {
            Self::Row(r) => Self::Row(r.into_iter().filter(|c| keep(c)).collect()),
            Self::Split(m, side) => {
                let side: Vec<Card> = side.into_iter().filter(|c| keep(c)).collect();
                match (keep(&m), side.is_empty()) {
                    (true, false) => Self::Split(m, side),
                    (true, true) => Self::Row(vec![m]),
                    (false, _) => Self::Row(side),
                }
            }
        }
    }
}

/// Tiles of the same kind in rows of at most `per`, spread so that no row has a single leftover.
fn tiles(cards: Vec<Card>, per: usize) -> Vec<Band> {
    let n = cards.len();
    if n == 0 {
        return Vec::new();
    }
    let rows = n.div_ceil(per.max(1));
    let mut out = Vec::with_capacity(rows);
    let mut cards = cards.into_iter();
    for i in 0..rows {
        let take = n / rows + usize::from(i < n % rows);
        let mut row: Vec<Card> = cards.by_ref().take(take).collect();
        for c in &mut row {
            c.w = 2;
        }
        out.push(Band::Row(row));
    }
    out
}

/// One proposal.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub id: String,
    pub title: String,
    pub description: String,
    pub widgets: Vec<DashboardWidget>,
    /// What can be switched on and off, and whether it is on.
    pub groups: Vec<GroupState>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupState {
    pub id: Group,
    pub label: &'static str,
    pub on: bool,
}

/// All proposals that make sense for this home, the most useful one first.
pub fn propose(home: &Home<'_>, options: &Options) -> Vec<Proposal> {
    let facts = Facts::new(home, options);
    let mut seen = HashSet::new();
    Style::ALL
        .into_iter()
        .filter(|s| styles::suits(*s, &facts))
        .map(|s| build(s, home, &facts, options))
        // In a small home two of them may come out the same.
        .filter(|p| {
            let cards: Vec<String> = p
                .widgets
                .iter()
                .map(|w| format!("{} {}", w.kind, w.config))
                .collect();
            !p.widgets.is_empty() && seen.insert(cards.join("\n"))
        })
        .collect()
}

/// The proposal shown while a person has not arranged anything themselves.
pub fn default_widgets(home: &Home<'_>) -> Vec<DashboardWidget> {
    let options = Options::default();
    let facts = Facts::new(home, &options);
    build(Style::Overview, home, &facts, &options).widgets
}

fn build(style: Style, home: &Home<'_>, facts: &Facts<'_>, options: &Options) -> Proposal {
    let plan = styles::plan(style, facts, options);
    let mut groups: Vec<GroupState> = Vec::new();
    let on = |g: Group, optional: bool| {
        !options.hide.contains(&g) && (!optional || options.show.contains(&g))
    };
    for (band, optional) in &plan {
        for g in band.cards().iter().filter_map(|c| group_of(c)) {
            let state = on(g, *optional);
            match groups.iter_mut().find(|s| s.id == g) {
                Some(s) => s.on |= state,
                None => groups.push(GroupState {
                    id: g,
                    label: g.label(),
                    on: state,
                }),
            }
        }
    }
    let mut bands: Vec<Band> = plan
        .into_iter()
        .map(|(band, optional)| {
            band.filter(&|c| {
                group_of(c).is_none_or(|g| on(g, optional)) && !options.without.contains(&c.key())
            })
        })
        .collect();
    // Rows with a wanted group go up; the sections of rooms stay together in their order.
    if !options.first.is_empty() && style != Style::Rooms {
        bands.sort_by_key(|b| {
            !b.cards()
                .iter()
                .any(|c| group_of(c).is_some_and(|g| options.first.contains(&g)))
        });
    }
    Proposal {
        id: json!(style).as_str().unwrap_or_default().to_string(),
        title: style.title().to_string(),
        description: style.description().to_string(),
        widgets: place(bands, home),
        groups,
    }
}

fn group_of(c: &Card) -> Option<Group> {
    // A list says by its title what is in it; everything else by its kind.
    match (c.kind.as_str(), c.title.as_str()) {
        ("devices", "Blinds") => Some(Group::Blinds),
        ("devices", "Media") => Some(Group::Media),
        ("readings", "Doors and windows") => Some(Group::Openings),
        ("readings", "Cameras") => Some(Group::Cameras),
        ("heading", _) => None,
        (k, _) => kind_of(k).map(|k| k.group),
    }
}

/// Checks and lays out cards from somewhere else, such as an AI: cards that point at nothing or
/// appear twice are dropped, sizes are limited and every row is filled.
pub fn arrange(cards: Vec<Card>, home: &Home<'_>) -> Vec<DashboardWidget> {
    let mut rows: Vec<Vec<Card>> = Vec::new();
    for c in valid(cards, home).into_iter().take(24) {
        let Some(k) = kind_of(&c.kind) else { continue };
        let fits = rows.last().is_some_and(|r| {
            let same_height = r
                .iter()
                .filter_map(|x| kind_of(&x.kind))
                .all(|o| o.h.0.max(k.h.0) <= o.h.1.min(k.h.1));
            same_height && r.iter().map(|x| x.w).sum::<u8>() + c.w <= COLUMNS
        });
        if fits && let Some(row) = rows.last_mut() {
            row.push(c);
        } else {
            rows.push(vec![c]);
        }
    }
    place(rows.into_iter().map(Band::Row).collect(), home)
}

/// Drops what cannot be shown and limits sizes.
fn valid(cards: Vec<Card>, home: &Home<'_>) -> Vec<Card> {
    let entity = |id: &String| home.entities.iter().find(|e| e.id == *id);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for mut c in cards {
        let Some(k) = kind_of(&c.kind) else { continue };
        let fits = |e: &Entity| match k.name {
            "climate" | "climate_list" => e.domain == Domain::Climate,
            "sensor_graph" => {
                matches!(e.domain, Domain::Sensor | Domain::Power) && e.unit.is_some()
            }
            "devices" => facts::controllable(e),
            "readings" => !facts::controllable(e) && e.domain != Domain::Climate,
            _ => true,
        };
        match k.target {
            Target::None => c.targets.clear(),
            Target::Area | Target::Areas => {
                c.targets
                    .retain(|id| home.areas.iter().any(|a| a.id == *id));
            }
            Target::Entity | Target::Entities => {
                c.targets.retain(|id| entity(id).is_some_and(fits));
            }
            Target::Battery => c
                .targets
                .retain(|id| home.entities.iter().any(|e| e.device_id == *id)),
        }
        // Lines with different units cannot share one axis.
        if k.name == "sensor_graph" {
            let unit = c
                .targets
                .first()
                .and_then(entity)
                .and_then(|e| e.unit.clone());
            c.targets
                .retain(|id| entity(id).is_some_and(|e| e.unit == unit));
            c.targets.truncate(5);
        }
        if matches!(k.target, Target::Area | Target::Entity | Target::Battery) {
            c.targets.truncate(1);
        }
        let needs = !matches!(k.target, Target::None | Target::Areas) && c.kind != "heading";
        if (needs && c.targets.is_empty()) || !seen.insert((c.key(), c.title.clone())) {
            continue;
        }
        c.w = c.w.clamp(1, COLUMNS);
        c.h = c.h.clamp(k.h.0, k.h.1);
        out.push(c);
    }
    out
}

/// Shares the 12 columns: whoever is still below what suits it grows first.
fn widths(row: &mut [Card]) {
    let range = |c: &Card| kind_of(&c.kind).map_or((1, COLUMNS), |k| k.w);
    let sum = |row: &[Card]| row.iter().map(|c| c.w).sum::<u8>();
    while sum(row) > COLUMNS {
        let Some(c) = row.iter_mut().max_by_key(|c| c.w).filter(|c| c.w > 1) else {
            return;
        };
        c.w -= 1;
    }
    while sum(row) < COLUMNS {
        let under = row
            .iter()
            .enumerate()
            .filter(|(_, c)| c.w < range(c).1)
            .min_by_key(|(_, c)| c.w)
            .map(|(i, _)| i);
        // All as wide as they like: the last ones take the rest, so that the edges still meet.
        let at = under.or_else(|| {
            row.iter()
                .enumerate()
                .min_by_key(|(i, c)| (c.w, Reverse(*i)))
                .map(|(i, _)| i)
        });
        let Some(i) = at else { return };
        row[i].w += 1;
    }
}

/// Height that shows all rooms as tiles of a good size.
fn rooms_height(c: &Card) -> u8 {
    let per = usize::from((c.w / 2).max(1));
    let rows = c.targets.len().div_ceil(per).max(1);
    let each = c.h.clamp(2, 3);
    u8::try_from(rows).unwrap_or(4).min(5) * each
}

/// Turns bands into widgets. Every band is a full rectangle, so the grid has no gaps.
fn place(bands: Vec<Band>, home: &Home<'_>) -> Vec<DashboardWidget> {
    let mut out: Vec<Card> = Vec::new();
    let mut shown = HashSet::new();
    let mut queue: std::collections::VecDeque<Band> = bands.into();
    while let Some(band) = queue.pop_front() {
        match band {
            Band::Row(row) => {
                let mut row = valid(row, home);
                row.retain(|c| c.kind == "heading" || !shown.contains(&c.key()));
                if row.is_empty() {
                    continue;
                }
                widths(&mut row);
                let height = row
                    .iter()
                    .map(|c| {
                        if c.kind == "rooms" {
                            rooms_height(c)
                        } else {
                            c.h
                        }
                    })
                    .max()
                    .unwrap_or(3);
                for c in &mut row {
                    c.h = height;
                    shown.insert(c.key());
                }
                out.append(&mut row);
            }
            Band::Split(main, side) => {
                let mut main = valid(vec![main], home);
                let mut side = valid(side, home);
                side.retain(|c| !shown.contains(&c.key()));
                let Some(mut main) = main.pop().filter(|_| !side.is_empty()) else {
                    main.append(&mut side);
                    queue.push_front(Band::Row(main));
                    continue;
                };
                if main.kind == "rooms" {
                    main.h = rooms_height(&main);
                }
                // What does not fit next to the large card gets a row of its own below.
                let low = |c: &Card| kind_of(&c.kind).map_or(2, |k| k.h.0);
                let mut rest = Vec::new();
                while side.len() > 1 && side.iter().map(low).sum::<u8>() > main.h {
                    rest.extend(side.pop());
                }
                main.h = main.h.max(side.iter().map(low).sum());
                for c in &mut side {
                    c.w = COLUMNS - main.w;
                }
                // Shrink or grow the ones on the side until both columns end together.
                while side.iter().map(|c| c.h).sum::<u8>() > main.h {
                    let Some(c) = side.iter_mut().filter(|c| c.h > low(c)).max_by_key(|c| c.h)
                    else {
                        break;
                    };
                    c.h -= 1;
                }
                while side.iter().map(|c| c.h).sum::<u8>() < main.h {
                    if let Some(c) = side.iter_mut().min_by_key(|c| c.h) {
                        c.h += 1;
                    }
                }
                shown.insert(main.key());
                shown.extend(side.iter().map(Card::key));
                out.push(main);
                out.append(&mut side);
                if !rest.is_empty() {
                    rest.reverse();
                    queue.push_front(Band::Row(rest));
                }
            }
        }
    }
    drop_empty_sections(&mut out);
    // Cutting inside a row would leave a hole, so whole rows go.
    while out.len() > MAX_CARDS {
        out.pop();
    }
    while !out.is_empty() && !is_gap_free(&out) {
        out.pop();
    }
    out.into_iter()
        .enumerate()
        .map(|(i, c)| widget(i, c))
        .collect()
}

/// A heading without anything under it says nothing.
fn drop_empty_sections(cards: &mut Vec<Card>) {
    let heading: Vec<bool> = cards.iter().map(|c| c.kind == "heading").collect();
    let mut i = 0;
    cards.retain(|_| {
        let keep = !heading[i] || heading.get(i + 1) == Some(&false);
        i += 1;
        keep
    });
}

fn widget(index: usize, c: Card) -> DashboardWidget {
    let mut config = json!({ "w": c.w, "h": c.h });
    if let Some(k) = kind_of(&c.kind) {
        let first = c.targets.first();
        match k.target {
            Target::None => {}
            Target::Area => {
                if let Some(id) = first {
                    config["areaId"] = json!(id);
                }
            }
            Target::Areas => config["areaIds"] = json!(c.targets),
            Target::Entity => config["entityId"] = json!(first),
            Target::Battery => config["deviceId"] = json!(first),
            Target::Entities if c.targets.len() == 1 && c.kind == "sensor_graph" => {
                config["entityId"] = json!(first);
            }
            Target::Entities => config["entityIds"] = json!(c.targets),
        }
    }
    if let Some(label) = &c.label {
        config["label"] = json!(label);
    }
    DashboardWidget {
        id: format!("w-{}-{}", c.kind, index + 1),
        title: c.title.trim().chars().take(60).collect(),
        kind: c.kind,
        span: c.w,
        config,
    }
}

/// Places cards like the grid of the web interface does: each one takes the first free spot,
/// rows from the top, columns from the left. True when that leaves no hole.
fn is_gap_free(cards: &[Card]) -> bool {
    let mut taken: Vec<[bool; COLUMNS as usize]> = Vec::new();
    for c in cards {
        let (w, h) = (usize::from(c.w), usize::from(c.h));
        let mut y = 0;
        'search: loop {
            while taken.len() < y + h {
                taken.push([false; COLUMNS as usize]);
            }
            for x in 0..=usize::from(COLUMNS) - w {
                if taken[y..y + h].iter().all(|r| !r[x..x + w].contains(&true)) {
                    for r in &mut taken[y..y + h] {
                        r[x..x + w].fill(true);
                    }
                    break 'search;
                }
            }
            y += 1;
        }
    }
    taken
        .iter()
        .take_while(|r| r.contains(&true))
        .all(|r| !r.contains(&false))
        && taken
            .iter()
            .rposition(|r| r.contains(&true))
            .map_or(0, |i| i + 1)
            == taken.iter().take_while(|r| r.contains(&true)).count()
}

/// Devices that no card of the dashboard shows, and cards for them.
pub fn missing<'d>(
    home: &Home<'_>,
    devices: &'d [Device],
    widgets: &[DashboardWidget],
) -> (Vec<&'d Device>, Vec<DashboardWidget>) {
    let text = |w: &DashboardWidget, key: &str| -> Vec<String> {
        match w.config.get(key) {
            Some(Value::String(s)) => vec![s.clone()],
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect(),
            _ => Vec::new(),
        }
    };
    let mut ids: HashSet<String> = HashSet::new();
    let mut rooms: HashSet<String> = HashSet::new();
    let mut kinds: HashSet<&str> = HashSet::new();
    for w in widgets {
        kinds.insert(&w.kind);
        ids.extend(text(w, "entityId"));
        ids.extend(text(w, "entityIds"));
        ids.extend(text(w, "deviceId"));
        rooms.extend(text(w, "areaId"));
        rooms.extend(text(w, "areaIds"));
    }
    let every_room = widgets
        .iter()
        .any(|w| w.kind == "rooms" && w.config.get("areaIds").is_none());
    let covered = |e: &Entity| {
        ids.contains(&e.id)
            || ids.contains(&e.device_id)
            || e.area_id
                .as_ref()
                .is_some_and(|a| every_room || rooms.contains(a))
            || (kinds.contains("alerts") && facts::watched(e))
            || (kinds.contains("energy_flow") && facts::is_power(e))
            || (kinds.contains("climate") && e.domain == Domain::Climate && ids.is_empty())
    };
    let flow = live_flow(home.entities);
    let mut out = Vec::new();
    let mut cards = Vec::new();
    for d in devices {
        let useful: Vec<&Entity> = home
            .entities
            .iter()
            .filter(|e| e.device_id == d.id && facts::worth_showing(e))
            .collect();
        if useful.is_empty() || useful.iter().any(|e| covered(e)) {
            continue;
        }
        if let Some(c) = card_for(d, &useful, &flow, home) {
            out.push(d);
            cards.push(c);
        }
    }
    let (charts, small): (Vec<Card>, Vec<Card>) = cards
        .into_iter()
        .partition(|c| c.kind == "sensor_graph" || c.kind == "battery");
    let mut bands = tiles(small, 4);
    bands.extend(tiles(charts, 3));
    (out, place(bands, home))
}

/// The card that suits one device best.
fn card_for(d: &Device, useful: &[&Entity], flow: &EnergyFlow, home: &Home<'_>) -> Option<Card> {
    if flow.batteries.iter().any(|b| b.device_id == d.id) {
        return Some(Card::new("battery", &d.name, &[&d.id], 4, 3));
    }
    let main = useful
        .iter()
        .find(|e| e.domain == Domain::Climate)
        .or_else(|| useful.iter().find(|e| facts::controllable(e)));
    if let Some(e) = main {
        return Some(Card::new("entity", &e.name, &[&e.id], 3, 2));
    }
    let measured = useful
        .iter()
        .filter(|e| e.unit.is_some())
        .min_by_key(|e| facts::reading_rank(e));
    if let Some(e) = measured {
        let room = home
            .areas
            .iter()
            .find(|a| Some(&a.id) == e.area_id.as_ref());
        return Some(Card::new(
            "sensor_graph",
            reading_title(e, room),
            &[&e.id],
            4,
            3,
        ));
    }
    useful
        .first()
        .map(|e| Card::new("entity", &e.name, &[&e.id], 3, 2))
}

/// True for a battery that waits for a power cut.
fn is_backup(kind: BatteryKind) -> bool {
    matches!(kind, BatteryKind::Backup)
}

#[cfg(test)]
mod tests;
