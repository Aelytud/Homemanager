//! Plain wishes such as "office first, no automations, big cards" without a model: known words
//! become options, and what was not understood is said.

use serde::Serialize;

use super::facts::{controllable, worth_showing};
use super::{Group, Home, Options, Size, Style};
use crate::naming::guess_room;

/// What a wish means.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Wish {
    /// The proposal it asks for, if it names one.
    pub style: Option<Style>,
    #[serde(skip)]
    pub options: Options,
    /// What was understood, in short sentences.
    pub understood: Vec<String>,
    /// Parts nothing was found for.
    pub unclear: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Show,
    Hide,
    First,
    Only,
}

const HIDE: [&str; 14] = [
    "no", "without", "hide", "not", "remove", "dont", "never", "kein", "keine", "keinen", "ohne",
    "nicht", "weg", "except",
];
const FIRST: [&str; 13] = [
    "first",
    "top",
    "important",
    "zuerst",
    "oben",
    "wichtig",
    "wichtigste",
    "vorne",
    "favorite",
    "favourite",
    "above",
    "prominent",
    "start",
];
const ONLY: [&str; 4] = ["only", "just", "nur", "bloß"];
const LARGE: [&str; 11] = [
    "big", "large", "bigger", "larger", "huge", "groß", "große", "größer", "gross", "grosse",
    "riesig",
];
const COMPACT: [&str; 8] = [
    "small", "compact", "smaller", "tiny", "dense", "klein", "kleine", "kompakt",
];

const GROUPS: [(Group, &[&str]); 14] = [
    (Group::Scenes, &["scene", "szene"]),
    (
        Group::Automations,
        &["automation", "automatisierung", "activity"],
    ),
    (
        Group::Alerts,
        &["attention", "alert", "warning", "warnung", "alarm"],
    ),
    (Group::Clock, &["clock", "time", "uhr"]),
    (
        Group::Batteries,
        &["ups", "battery", "batteries", "akku", "batterie", "usv"],
    ),
    (
        Group::Energy,
        &[
            "energy",
            "power",
            "solar",
            "strom",
            "energie",
            "consumption",
            "verbrauch",
        ],
    ),
    (
        Group::Heating,
        &[
            "heating",
            "thermostat",
            "radiator",
            "heizung",
            "climate",
            "klima",
        ],
    ),
    (
        Group::Blinds,
        &[
            "blind",
            "shutter",
            "cover",
            "rollo",
            "rolladen",
            "rollladen",
            "jalousie",
        ],
    ),
    (Group::Openings, &["door", "window", "tür", "fenster"]),
    (
        Group::Media,
        &["media", "music", "speaker", "musik", "fernseher", "tv"],
    ),
    (Group::Cameras, &["camera", "kamera"]),
    (
        Group::Charts,
        &[
            "chart",
            "graph",
            "history",
            "temperature",
            "humidity",
            "diagramm",
            "verlauf",
            "temperatur",
        ],
    ),
    (Group::Rooms, &["room", "räume", "raeume", "zimmer"]),
    (
        Group::Devices,
        &[
            "light", "switch", "licht", "lichter", "lampe", "schalter", "device", "gerät",
        ],
    ),
];

const STYLES: [(Style, &[&str]); 6] = [
    (Style::Wall, &["wall", "tablet", "display", "kiosk", "wand"]),
    (
        Style::Minimal,
        &[
            "minimal",
            "simple",
            "minimalistic",
            "einfach",
            "schlicht",
            "minimalistisch",
        ],
    ),
    (
        Style::Rooms,
        &[
            "by room",
            "per room",
            "each room",
            "every room",
            "nach räumen",
            "pro raum",
            "nach raum",
            "je raum",
        ],
    ),
    (
        Style::Overview,
        &["overview", "übersicht", "everything", "alles"],
    ),
    (
        Style::Energy,
        &["energy dashboard", "energy page", "energieseite"],
    ),
    (
        Style::Climate,
        &["climate dashboard", "climate page", "klimaseite"],
    ),
];

fn clauses(text: &str) -> Vec<String> {
    let mut t = format!(" {} ", text.to_lowercase().replace(['\'', '’'], ""));
    for sep in [" and ", " und ", " but ", " aber ", " plus ", " & "] {
        t = t.replace(sep, ",");
    }
    t.split([',', '.', ';', '\n', '!', '?'])
        .map(|c| c.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|c| !c.is_empty())
        .collect()
}

impl Wish {
    pub fn read(text: &str, home: &Home<'_>) -> Self {
        let mut out = Self::default();
        let mut only: Vec<String> = Vec::new();
        let mut mode = Mode::Show;
        for clause in clauses(text) {
            let words: Vec<&str> = clause
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .collect();
            let any = |list: &[&str]| words.iter().any(|w| list.contains(w));
            // "No scenes and automations": the second part goes on with what the first one said.
            let said = if any(&HIDE) {
                Some(Mode::Hide)
            } else if any(&ONLY) {
                Some(Mode::Only)
            } else if any(&FIRST) {
                Some(Mode::First)
            } else if any(&["show", "with", "more", "mit", "mehr", "zeige", "add"]) {
                Some(Mode::Show)
            } else {
                None
            };
            mode = said.unwrap_or(mode);
            let mut hit = out.sizes(&any) | out.style(&clause, &words);
            hit |= out.subject(&clause, &words, mode, said.is_some(), home, &mut only);
            if !hit {
                out.unclear.push(clause);
            }
        }
        if !only.is_empty() {
            let names: Vec<&str> = home
                .areas
                .iter()
                .filter(|a| only.contains(&a.id))
                .map(|a| a.name.as_str())
                .collect();
            out.understood.push(format!("Only {}", names.join(" and ")));
            out.options.skip_rooms = home
                .areas
                .iter()
                .filter(|a| !only.contains(&a.id))
                .map(|a| a.id.clone())
                .collect();
        }
        out
    }

    fn sizes(&mut self, any: &dyn Fn(&[&str]) -> bool) -> bool {
        let (size, say) = if any(&LARGE) {
            (Size::Large, "Large cards")
        } else if any(&COMPACT) {
            (Size::Compact, "Small cards")
        } else {
            return false;
        };
        self.options.size = size;
        self.understood.push(say.to_string());
        true
    }

    fn style(&mut self, clause: &str, words: &[&str]) -> bool {
        let found = STYLES.iter().find(|(_, names)| {
            names.iter().any(|n| {
                if n.contains(' ') {
                    clause.contains(n)
                } else {
                    words.contains(n)
                }
            })
        });
        let Some((style, _)) = found else {
            return false;
        };
        self.style = Some(*style);
        self.understood.push(style.title().to_string());
        true
    }

    /// The room, device or group a clause is about.
    fn subject(
        &mut self,
        clause: &str,
        words: &[&str],
        mode: Mode,
        said: bool,
        home: &Home<'_>,
        only: &mut Vec<String>,
    ) -> bool {
        // A device by its whole name wins over the room that is part of it.
        let device = home
            .entities
            .iter()
            .filter(|e| worth_showing(e) && controllable(e) && e.name.chars().count() > 3)
            .filter(|e| clause.contains(&e.name.to_lowercase()))
            .max_by_key(|e| e.name.len());
        if let Some(e) = device
            && mode != Mode::Hide
        {
            self.options.pins.push(e.id.clone());
            self.understood.push(format!("{} at the top", e.name));
            return true;
        }
        let room = guess_room(clause, home.areas).and_then(|g| Some((g.id?, g.name)));
        if let Some((id, name)) = room {
            match mode {
                Mode::Hide => {
                    self.understood.push(format!("Without {name}"));
                    self.options.skip_rooms.push(id);
                }
                Mode::Only => only.push(id),
                Mode::First | Mode::Show => {
                    self.understood.push(format!("{name} first"));
                    self.options.first_rooms.push(id);
                }
            }
            return true;
        }
        let mut hit = false;
        for (group, names) in &GROUPS {
            // Plurals and compounds: "scenes", "heizungen".
            let named = words.iter().any(|w| {
                names
                    .iter()
                    .any(|n| *w == *n || (n.len() > 3 && w.starts_with(n)))
            });
            if !named {
                continue;
            }
            hit = true;
            let label = group.label();
            match mode {
                Mode::Hide => {
                    self.understood
                        .push(format!("Without {}", label.to_lowercase()));
                    self.options.hide.push(*group);
                }
                Mode::First => {
                    self.understood.push(format!("{label} first"));
                    self.options.first.push(*group);
                    self.options.show.push(*group);
                }
                Mode::Show | Mode::Only => {
                    // "Big lights" is about the size, not about a group.
                    if said || self.options.size == Size::Normal {
                        self.understood
                            .push(format!("With {}", label.to_lowercase()));
                    }
                    self.options.show.push(*group);
                }
            }
        }
        hit
    }
}

impl Options {
    /// Puts a wish on top of what was chosen by hand.
    pub fn merge(&mut self, wish: &Self) {
        if wish.size != Size::Normal {
            self.size = wish.size;
        }
        // What is wanted in words beats a box that was ticked before.
        self.hide.retain(|g| !wish.show.contains(g));
        self.show.retain(|g| !wish.hide.contains(g));
        self.show.extend(&wish.show);
        self.hide.extend(&wish.hide);
        self.first.extend(&wish.first);
        self.pins.extend(wish.pins.iter().cloned());
        self.first_rooms
            .splice(0..0, wish.first_rooms.iter().cloned());
        self.skip_rooms.extend(wish.skip_rooms.iter().cloned());
    }
}
