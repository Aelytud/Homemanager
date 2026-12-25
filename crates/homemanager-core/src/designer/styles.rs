//! The proposals: what each one shows and in which order.

use super::facts::{Facts, reading_title};
use super::{Band, Card, Options, Size, Style, tiles};
use crate::model::Entity;

/// A band, and whether it is only shown when somebody asks for it.
type Plan = Vec<(Band, bool)>;

/// Whether a proposal has enough to show in this home.
pub(super) fn suits(style: Style, f: &Facts<'_>) -> bool {
    match style {
        Style::Overview | Style::Wall => true,
        Style::Minimal => f.rooms.len() + f.loose.len() + f.temperatures.len() > 1,
        Style::Rooms => f.usable_rooms().len() > 1,
        Style::Energy => f.has_flow(),
        Style::Climate => f.temperatures.len() + f.climates.len() > 2,
    }
}

pub(super) fn plan(style: Style, f: &Facts<'_>, o: &Options) -> Plan {
    let b = Builder { f, size: o.size };
    let mut plan: Plan = b.pins().into_iter().map(|x| (x, false)).collect();
    plan.extend(match style {
        Style::Overview => b.overview(),
        Style::Rooms => b.by_room(),
        Style::Climate => b.climate(),
        Style::Energy => b.energy(),
        Style::Wall => b.wall(),
        Style::Minimal => b.minimal(),
    });
    plan
}

struct Builder<'f, 'a> {
    f: &'f Facts<'a>,
    size: Size,
}

/// Height of a card with a title and `n` lines of 40 pixels.
fn list_height(n: usize) -> u8 {
    let px = 72 + 40 * n.clamp(1, 9);
    u8::try_from((px + 16).div_ceil(72)).unwrap_or(5).max(3)
}

fn ids<'a>(list: &[&'a Entity]) -> Vec<&'a str> {
    list.iter().map(|e| e.id.as_str()).collect()
}

impl Builder<'_, '_> {
    fn per_row(&self) -> usize {
        match self.size {
            Size::Compact => 6,
            Size::Normal => 4,
            Size::Large => 3,
        }
    }

    fn tile_height(&self) -> u8 {
        if self.size == Size::Large { 3 } else { 2 }
    }

    fn tile(&self, e: &Entity) -> Card {
        Card::new("entity", &e.name, &[&e.id], 3, self.tile_height())
    }

    fn pins(&self) -> Vec<Band> {
        tiles(
            self.f.pins.iter().map(|e| self.tile(e)).collect(),
            self.per_row(),
        )
    }

    fn scenes(&self) -> Option<Band> {
        let rows = self.f.scenes.div_ceil(6);
        (rows > 0).then(|| {
            let h = u8::try_from(rows.min(2)).unwrap_or(1)
                * if self.size == Size::Large { 2 } else { 1 };
            Band::one(Card::new("scenes", "Scenes", &[], 12, h))
        })
    }

    fn alerts(&self, w: u8, h: u8) -> Option<Card> {
        self.f
            .watched
            .then(|| Card::new("alerts", "Needs attention", &[], w, h))
    }

    fn rooms(&self, w: u8) -> Card {
        let rooms = self.f.usable_rooms();
        let list: Vec<&str> = rooms.iter().map(|r| r.area.id.as_str()).collect();
        Card::new("rooms", "Rooms", &list, w, self.tile_height())
    }

    /// Current temperature of every room.
    fn temperatures(&self, w: u8) -> Option<Card> {
        let mut list = self.f.temperatures.clone();
        list.extend(self.f.outside);
        list.truncate(9);
        (list.len() > 2).then(|| {
            Card::new(
                "readings",
                "Temperature",
                &ids(&list),
                w,
                list_height(list.len()),
            )
        })
    }

    /// One card per thermostat while there are few, a list otherwise.
    fn heating(&self) -> Vec<Card> {
        let list = &self.f.climates;
        if list.len() <= 2 {
            list.iter()
                .map(|e| {
                    let title = self
                        .f
                        .room_of(e)
                        .map_or(e.name.as_str(), |a| a.name.as_str());
                    Card::new("climate", title, &[&e.id], 4, 3)
                })
                .collect()
        } else {
            vec![Card::new(
                "climate_list",
                "Heating",
                &ids(&list[..list.len().min(9)]),
                6,
                list_height(list.len()),
            )]
        }
    }

    /// Lines of up to four rooms in one chart, or the single one there is.
    fn chart(&self, title: &str, list: &[&Entity], w: u8, h: u8) -> Option<Card> {
        let first = list.first()?;
        let title = if list.len() == 1 {
            reading_title(first, self.f.room_of(first))
        } else {
            title.to_string()
        };
        Some(Card::new(
            "sensor_graph",
            title,
            &ids(&list[..list.len().min(4)]),
            w,
            h,
        ))
    }

    /// Lists of things that are spread over the rooms.
    fn groups(&self) -> Vec<Card> {
        let list = |kind: &str, title: &str, of: &[&Entity], least: usize| {
            (of.len() >= least).then(|| {
                Card::new(
                    kind,
                    title,
                    &ids(&of[..of.len().min(9)]),
                    4,
                    list_height(of.len().min(6)),
                )
            })
        };
        let mut all: Vec<Card> = [
            list("devices", "Blinds", &self.f.covers, 2),
            list("devices", "Media", &self.f.media, 2),
            list("readings", "Doors and windows", &self.f.openings, 3),
            list("readings", "Cameras", &self.f.cameras, 1),
        ]
        .into_iter()
        .flatten()
        .collect();
        // Long next to long, short next to short: cards of one row are equally high.
        all.sort_by_key(|c| std::cmp::Reverse(c.h));
        all
    }

    fn batteries(&self) -> Vec<Card> {
        let mut all = self.f.storages();
        all.extend(self.f.backups());
        all.iter()
            .take(3)
            .map(|(id, name)| Card::new("battery", *name, &[id], 4, 3))
            .collect()
    }

    fn backups(&self) -> Vec<Card> {
        self.f
            .backups()
            .iter()
            .take(3)
            .map(|(id, name)| Card::new("battery", *name, &[id], 4, 3))
            .collect()
    }

    fn automations() -> Band {
        Band::Row(vec![
            Card::new("automations", "Automations", &[], 6, 4),
            Card::new("activity", "Recent activity", &[], 6, 4),
        ])
    }

    fn overview(&self) -> Plan {
        let f = self.f;
        let mut out: Plan = Vec::new();
        out.push((Band::one(Card::new("clock", "Clock", &[], 12, 2)), true));
        out.extend(self.scenes().map(|b| (b, false)));

        let usable = f.usable_rooms();
        let mut temperatures_shown = false;
        let mut charted = false;
        let mut backups = self.backups();
        if usable.len() > 4 {
            // The rooms say their temperature themselves, so the side shows something else.
            let mut side: Vec<Card> = self.alerts(4, 3).into_iter().collect();
            if usable.len() <= 8 && !side.is_empty() {
                // Two lines of rooms are as high as one card.
            } else if let Some(battery) = backups.pop() {
                side.push(battery);
            } else if let Some(chart) = self.chart("Temperature", &f.temperatures, 4, 3) {
                charted = true;
                side.push(chart);
            }
            out.push((Band::Split(self.rooms(8), side), false));
        } else if !usable.is_empty() {
            // Few rooms: their lights and blinds fit on the page, too.
            let mut row: Vec<Card> = usable
                .iter()
                .map(|r| Card::new("area", &r.area.name, &[&r.area.id], 2, 2))
                .collect();
            if row.len() < 3 {
                row.extend(self.alerts(6, 2));
            }
            let has_alerts = row.iter().any(|c| c.kind == "alerts");
            out.push((Band::Row(row), false));
            let used: Vec<Card> = usable
                .iter()
                .flat_map(|r| r.controls())
                .take(8)
                .map(|e| self.tile(e))
                .collect();
            out.extend(tiles(used, self.per_row()).into_iter().map(|b| (b, false)));
            if !has_alerts {
                let row: Vec<Card> = [self.alerts(6, 3), self.temperatures(6)]
                    .into_iter()
                    .flatten()
                    .collect();
                temperatures_shown = row.iter().any(|c| c.kind == "readings");
                out.push((Band::Row(row), false));
            }
        }
        if !f.loose.is_empty() {
            let loose: Vec<Card> = f.loose.iter().take(8).map(|e| self.tile(e)).collect();
            out.extend(tiles(loose, self.per_row()).into_iter().map(|b| (b, false)));
        }
        if usable.is_empty() {
            out.extend(self.alerts(12, 2).map(|c| (Band::one(c), false)));
        }

        let mut heating = if usable.len() > 4 || f.climates.len() > 2 {
            self.heating()
        } else {
            Vec::new() // the thermostats are among the tiles above
        };
        if f.has_flow() {
            let mut row = vec![Card::new("energy_flow", "Energy now", &[], 6, 5)];
            if heating.len() == 1 {
                row.extend(heating);
            } else {
                // Two thermostats leave room for the UPS in their line.
                if heating.len() == 2 {
                    heating.extend(backups.pop());
                }
                out.push((Band::Row(heating), false));
                let beside = (!charted)
                    .then(|| self.chart("Temperature", &f.temperatures, 6, 5))
                    .flatten();
                charted |= beside.is_some();
                row.extend(
                    beside.or_else(|| Some(Card::new("consumers", "What uses power", &[], 6, 5))),
                );
            }
            out.push((Band::Row(row), false));
        } else {
            out.push((Band::Row(heating), false));
        }

        for band in tiles_wide(self.groups(), 3) {
            out.push((band, usable.len() <= 4));
        }
        // With few devices a chart is the main thing on the page and gets the room for it.
        let quiet = usable.is_empty() && f.loose.is_empty();
        let h = if quiet { 5 } else { 4 };
        let temperature = (!charted && (!temperatures_shown || !quiet))
            .then(|| self.chart("Temperature", &f.temperatures, 7, h))
            .flatten();
        let second = self
            .chart("CO₂", &f.co2, 5, h)
            .or_else(|| self.chart("Humidity", &f.humidities, 5, h))
            .or_else(|| self.chart("", &f.others[..f.others.len().min(1)], 5, h));
        out.push((
            Band::Row([temperature, second].into_iter().flatten().collect()),
            false,
        ));
        if quiet {
            let rest: Vec<Card> = f
                .others
                .iter()
                .take(3)
                .filter_map(|e| self.chart("", &[e], 4, 3))
                .collect();
            out.push((Band::Row(rest), false));
        }

        // A UPS with the course of what hangs on it.
        if !backups.is_empty() {
            let mut row = backups;
            if row.len() == 1 && !f.has_flow() {
                row.extend(self.load_chart(8, 3));
            }
            out.push((Band::Row(row), false));
        }
        if f.automations > 0 {
            out.push((Self::automations(), true));
        }
        out
    }

    /// The load behind the first UPS over the day.
    fn load_chart(&self, w: u8, h: u8) -> Option<Card> {
        let b = self
            .f
            .flow
            .batteries
            .iter()
            .find(|b| super::is_backup(b.kind))?;
        let id = b.trend_entity_id.as_deref()?;
        Some(Card::new(
            "sensor_graph",
            format!("Load on {}", b.name),
            &[id],
            w,
            h,
        ))
    }

    fn by_room(&self) -> Plan {
        let mut out: Plan = Vec::new();
        out.extend(self.scenes().map(|b| (b, false)));
        out.extend(self.alerts(12, 2).map(|c| (Band::one(c), true)));
        let rooms = self.f.usable_rooms();
        // One or two cards do not fill a line: such rooms share one.
        let small = rooms.iter().filter(|r| r.controls().len() < 3).count();
        let least = if small > 1 { 3 } else { 2 };
        let mut single = Vec::new();
        for r in rooms {
            let mut used = r.controls();
            used.truncate(self.per_row() * 2);
            if used.len() < least {
                single.extend(used);
                continue;
            }
            let heading = Card::new("heading", &r.area.name, &[&r.area.id], 12, 1);
            let cards = used
                .iter()
                .map(|e| {
                    let mut c = self.tile(e);
                    c.label = short_name(&e.name, &r.area.name);
                    c
                })
                .collect();
            out.push((Band::one(heading), false));
            out.extend(tiles(cards, self.per_row()).into_iter().map(|b| (b, false)));
        }
        single.extend(self.f.loose.iter().copied().take(8));
        if !single.is_empty() {
            out.push((Band::one(Card::new("heading", "More", &[], 12, 1)), false));
            let cards = single.iter().map(|e| self.tile(e)).collect();
            out.extend(tiles(cards, self.per_row()).into_iter().map(|b| (b, false)));
        }
        out
    }

    fn climate(&self) -> Plan {
        let f = self.f;
        let mut out: Plan = Vec::new();
        let mut row = self.heating();
        // Two lists of the same rooms side by side end at the same line.
        row.extend(self.temperatures(6));
        out.push((Band::Row(row), false));
        out.extend(
            self.chart("Temperature, last 24 hours", &f.temperatures, 12, 5)
                .map(|c| (Band::one(c), false)),
        );
        out.push((
            Band::Row(
                [
                    self.chart("Humidity, last 24 hours", &f.humidities, 6, 4),
                    self.chart("CO₂, last 24 hours", &f.co2, 6, 4),
                    f.outside.and_then(|e| self.chart("", &[e], 6, 4)),
                ]
                .into_iter()
                .flatten()
                .collect(),
            ),
            false,
        ));
        let windows: Vec<Card> = self
            .groups()
            .into_iter()
            .filter(|c| matches!(c.title.as_str(), "Doors and windows" | "Blinds"))
            .collect();
        out.push((Band::Row(windows), false));
        out
    }

    fn energy(&self) -> Plan {
        let f = self.f;
        let mut out: Plan = Vec::new();
        let flow = Card::new("energy_flow", "Energy now", &[], 8, 6);
        let mut side = Vec::new();
        let batteries = self.batteries();
        side.extend(batteries.first().cloned());
        side.push(Card::new("consumers", "What uses power", &[], 4, 3));
        out.push((Band::Split(flow, side), false));
        out.push((
            Band::one(Card::new("energy_history", "Last 24 hours", &[], 12, 5)),
            false,
        ));
        let mut charts: Vec<Card> = batteries.into_iter().skip(1).collect();
        charts.extend(self.load_chart(4, 3));
        for e in f
            .meters
            .iter()
            .filter(|e| e.numeric_value.unwrap_or(0.0) > 1.0)
        {
            if charts.len() >= 3 {
                break;
            }
            charts.extend(self.chart("", &[e], 4, 3).map(|mut c| {
                c.title = e
                    .name
                    .trim_end_matches(" Power")
                    .trim_end_matches(" power")
                    .to_string();
                c
            }));
        }
        out.push((Band::Row(charts), false));
        out
    }

    /// Everything has to fit on one screen: about eight rows.
    fn wall(&self) -> Plan {
        let f = self.f;
        let mut out: Plan = Vec::new();
        let mut top = vec![Card::new("clock", "Clock", &[], 4, 2)];
        if f.scenes > 0 {
            top.push(Card::new("scenes", "Scenes", &[], 8, 2));
        }
        let usable = f.usable_rooms();
        let mut right: Vec<Card> = Vec::new();
        right.extend(self.alerts(4, 3));
        right.extend(self.heating().into_iter().next().map(|mut c| {
            c.w = 4;
            c.h = 3;
            c
        }));
        if right.len() < 2 {
            right.extend(self.temperatures(4));
        }
        if usable.len() > 2 {
            out.push((Band::Row(top), false));
            let few = usable.len() < 5;
            let mut rooms = self.rooms(if few { 12 } else { 8 });
            rooms.targets.truncate(8);
            rooms.h = 3;
            if few {
                out.push((Band::one(rooms), false));
                out.push((Band::Row(right), false));
            } else {
                out.push((Band::Split(rooms, right), false));
            }
        } else {
            let controls: Vec<Card> = usable
                .iter()
                .flat_map(|r| r.controls())
                .chain(f.loose.iter().copied())
                .take(6)
                .map(|e| {
                    let mut c = self.tile(e);
                    c.h = 3;
                    c
                })
                .collect();
            if f.scenes == 0 {
                top.extend(self.backups().into_iter().next());
                top.extend(right.pop().filter(|_| top.len() < 2));
                for c in &mut top {
                    c.h = 3;
                }
            }
            out.push((Band::Row(top), false));
            let few = controls.is_empty();
            out.extend(tiles(controls, 3).into_iter().map(|b| (b, false)));
            out.push((Band::Row(right), false));
            let mut charts: Vec<Card> = Vec::new();
            charts.extend(self.chart("Temperature", &f.temperatures, 6, 4));
            if few {
                charts.extend(self.chart("Humidity", &f.humidities, 6, 4));
            }
            out.push((Band::Row(charts), false));
        }
        out.push((
            Band::one(Card::new("energy_flow", "Energy now", &[], 12, 5)),
            true,
        ));
        out.retain(|(b, _)| f.has_flow() || b.cards().iter().all(|c| c.kind != "energy_flow"));
        out
    }

    fn minimal(&self) -> Plan {
        let f = self.f;
        let mut out: Plan = Vec::new();
        out.extend(self.scenes().map(|b| (b, false)));
        // One light per room, for the rooms people are in most.
        let rooms = f.usable_rooms();
        let mut picked: Vec<&Entity> = rooms
            .iter()
            .filter_map(|r| r.controls().first().copied())
            .take(4)
            .collect();
        for e in rooms
            .iter()
            .flat_map(|r| r.controls())
            .chain(f.loose.iter().copied())
        {
            if picked.len() < 4 && !picked.iter().any(|p| p.id == e.id) {
                picked.push(e);
            }
        }
        let none = picked.is_empty();
        let cards = picked.iter().map(|e| self.tile(e)).collect();
        out.extend(tiles(cards, 4).into_iter().map(|b| (b, false)));
        let mut row: Vec<Card> = Vec::new();
        row.extend(self.alerts(6, 3));
        if let Some(first) = f.temperatures.first() {
            row.extend(self.chart("", &[first], 6, 3));
        }
        if none {
            row.extend(self.backups().into_iter().next());
        }
        out.push((Band::Row(row), false));
        out
    }
}

/// Lists next to each other, at most `per` in a row.
fn tiles_wide(cards: Vec<Card>, per: usize) -> Vec<Band> {
    let mut out = tiles(cards, per);
    for b in &mut out {
        if let Band::Row(row) = b {
            for c in row {
                c.w = 3;
            }
        }
    }
    out
}

/// "Ceiling" for "Kitchen ceiling" in the section of the kitchen.
fn short_name(name: &str, room: &str) -> Option<String> {
    let head = name.get(..room.len())?;
    let rest = name.get(room.len()..)?.trim_start_matches([' ', '-', '_']);
    if !head.eq_ignore_ascii_case(room) || rest.is_empty() || rest.len() == name.len() - room.len()
    {
        return None;
    }
    let mut chars = rest.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}
