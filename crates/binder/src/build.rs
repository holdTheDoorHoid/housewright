//! The editions (D-42), as documents.
//!
//! Main-volume sections are built from a [`Public`] only, so they cannot
//! see a sensitive value. The sealed volume is built from the full data
//! and prints only what is sensitive.

use housewright_core::model::{AttachmentKind, EntityKind, Sensitivity};
use housewright_core::schedule::{
    Climate, Hemisphere, Interval, Schedule, Season, Unit, season_range,
};

use crate::data::{FactData, HouseData, ItemData, Recovery, SEALED_LOCATION_KEY, TaskData};
use crate::doc::{
    Action, Block, CalloutKind, Document, Edition, Photo, Section, Volume, YearGroup,
};
use crate::redact::Public;
use crate::text;

/// Choices that change what is printed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Options {
    /// Print what work cost (the handover edition may leave it out).
    pub include_costs: bool,
    /// Print "quirks only you know" notes (the handover edition may leave
    /// them out).
    pub include_notes: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            include_costs: true,
            include_notes: true,
        }
    }
}

impl Options {
    pub fn for_edition(e: Edition) -> Self {
        match e {
            Edition::Handover => Self {
                include_costs: false,
                include_notes: true,
            },
            _ => Self::default(),
        }
    }
}

/// Section names in the sealed volume, referred to from the main volume.
pub const SEALED_CODES: &str = "Codes and access";
pub const SEALED_ACCOUNTS: &str = "Accounts and utilities";
pub const SEALED_TRANSFER: &str = "Accounts to transfer";
pub const SEALED_PRIVATE: &str = "Valuables and private details";

const PREVIOUS_OWNER: &str = "Previous owner";
/// The heading over notes about the house, a room or a thing (D-86).
const QUIRKS: &str = "Quirks only you know";

fn photo_of(a: &housewright_core::model::Attachment, caption: &str) -> Option<Photo> {
    let is_photo = a.media_type.starts_with("image/") || a.thumb_sha256.is_some();
    is_photo.then(|| Photo {
        file: format!("img/{}.jpg", a.sha256),
        caption: caption.to_string(),
    })
}

fn kind_label(k: AttachmentKind) -> &'static str {
    match k {
        AttachmentKind::Manual => "Manual",
        AttachmentKind::Receipt => "Receipt",
        AttachmentKind::Warranty => "Warranty",
        AttachmentKind::Photo => "Photo",
        AttachmentKind::Other => "Document",
    }
}

struct Ctx<'a> {
    d: &'a HouseData,
    edition: Edition,
    opts: Options,
}

impl Ctx<'_> {
    fn handover(&self) -> bool {
        self.edition == Edition::Handover
    }

    fn who(&self, m: housewright_core::ids::MemberId) -> String {
        if self.handover() {
            PREVIOUS_OWNER.into()
        } else {
            self.d.member_name(m).to_string()
        }
    }

    /// "Quirks only you know" about something, if any (and if notes are
    /// printed in this edition).
    fn note_texts(&self, kind: EntityKind, id: &str) -> Option<Vec<String>> {
        if !self.opts.include_notes {
            return None;
        }
        let items: Vec<String> = self
            .d
            .notes_about(kind, id)
            .iter()
            .map(|n| n.text.value.clone())
            .collect();
        (!items.is_empty()).then_some(items)
    }

    fn fact(&self, key: &str) -> Option<&FactData> {
        self.d
            .facts
            .iter()
            .find(|f| f.fact.key.as_deref() == Some(key))
    }
}

// ---------------------------------------------------------------------
// The emergency page
// ---------------------------------------------------------------------

/// Shutoff facts, most important first: the suggested questions, then any
/// other fact in the shutoffs group, then anything about breakers.
fn shutoff_facts<'a>(c: &'a Ctx<'_>) -> Vec<&'a FactData> {
    let mut v: Vec<&FactData> = Vec::new();
    for k in [
        "water_main",
        "gas_shutoff",
        "electrical_panel",
        "well_pressure_switch",
    ] {
        if let Some(f) = c.fact(k) {
            v.push(f);
        }
    }
    for f in &c.d.facts {
        let breaker = f.fact.label.to_lowercase().contains("breaker");
        if (f.fact.category == "shutoffs" || breaker)
            && !v.iter().any(|x| x.fact.id == f.fact.id)
            && f.fact.key.as_deref() != Some(SEALED_LOCATION_KEY)
        {
            v.push(f);
        }
    }
    v.truncate(7);
    v
}

fn fact_place(c: &Ctx<'_>, f: &FactData) -> String {
    match c.d.room_name(f.fact.room) {
        Some(r) if !f.fact.value.contains(r) => format!("{} ({r})", f.fact.value),
        _ => f.fact.value.clone(),
    }
}

fn emergency_section(c: &Ctx<'_>) -> Section {
    let mut s = Section::new("emergency", "Emergency", "In an emergency");
    let shut = shutoff_facts(c);
    let shutoffs: Vec<(String, String)> = shut
        .iter()
        .map(|f| {
            let place = match f.fact.pin.and_then(|p| crate::plans::pin_place(c.d, p)) {
                Some(pin) => format!("{} ({pin})", clip(&fact_place(c, f), 110)),
                None => clip(&fact_place(c, f), 140),
            };
            (clip(&f.fact.label, 60), place)
        })
        .collect();
    let photos: Vec<Photo> = shut
        .iter()
        .flat_map(|f| {
            f.attachments
                .iter()
                .filter_map(|a| photo_of(a, &f.fact.label))
                .take(1)
        })
        .take(3)
        .collect();

    let mut calls: Vec<(String, String)> = Vec::new();
    for k in c.d.contractors.iter().filter(|k| k.emergency) {
        let how = [k.phone.clone(), k.email.clone()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
        let title = if k.trades.is_empty() {
            k.name.clone()
        } else {
            format!("{}: {}", capitalise(&k.trades.join(", ")), k.name)
        };
        let how = if how.is_empty() {
            "No number recorded".into()
        } else {
            how
        };
        calls.push((clip(&title, 60), clip(&how, 80)));
    }
    for f in c.d.facts.iter().filter(|f| f.fact.category == "utilities") {
        calls.push((clip(&f.fact.label, 60), clip(&f.fact.value, 80)));
    }
    calls.truncate(6);

    let loc = |k: &str| c.fact(k).map(|f| fact_place(c, f));
    let water = match loc("water_main") {
        Some(l) => format!("Turn off the water main: {l}."),
        None => "Turn off the water main. (Its place is not recorded: find it before you need it.)"
            .into(),
    };
    let panel = match loc("electrical_panel") {
        Some(l) => format!(" The panel is here: {l}."),
        None => String::new(),
    };
    let plumber =
        c.d.contractors
            .iter()
            .find(|k| k.emergency && k.trades.iter().any(|t| t.to_lowercase().contains("plumb")))
            .map(|k| match &k.phone {
                Some(p) => format!("Call a plumber: {} {p}.", k.name),
                None => format!("Call a plumber: {}.", k.name),
            })
            .unwrap_or_else(|| "Call a plumber.".into());
    let actions = vec![
        Action {
            title: "Gas smell".into(),
            steps: vec![
                "Do not switch lights or anything electrical on or off. No flames.".into(),
                "Get everyone out now. Leave the door open behind you.".into(),
                "From outside, call 911 or the gas company's emergency line.".into(),
                "Stay out until they say it is safe.".into(),
            ],
        },
        Action {
            title: "Carbon monoxide alarm".into(),
            steps: vec![
                "Get everyone, and pets, outside into fresh air now.".into(),
                "Call 911 from outside. Say if anyone feels dizzy, sick or has a headache.".into(),
                "Stay out until responders say it is safe.".into(),
            ],
        },
        Action {
            title: "Water leak".into(),
            steps: vec![
                water,
                "Keep away from water near outlets or appliances. Switch off power only if you can stand somewhere dry.".into(),
                plumber,
            ],
        },
        Action {
            title: "No power".into(),
            steps: vec![
                "Are the neighbors dark too? Then report the outage to the electric company.".into(),
                format!(
                    "Only your home? Check the panel for a switch that is off or in the middle: push it fully off, then on.{panel}"
                ),
                "Use flashlights, not candles. Never run a generator indoors or in a garage.".into(),
            ],
        },
    ];
    s.push(Block::Emergency {
        shutoffs,
        photos,
        calls,
        actions,
    });
    s
}

/// Life-safety text is never cut short: paper cannot be expanded, and
/// "painted bl…" is no help with water on the floor. A crowded page
/// carries on overleaf instead (see `hw-emergency`).
///
/// One bound remains, far above anything a person writes here: the text
/// comes from the household's shared records, and another device could
/// write a whole book into one entry and turn the emergency page into
/// hundreds of sheets (security review of this branch, 2026-11-29). Past
/// [`EMERGENCY_ENTRY_MAX`] characters an entry ends with a pointer to the
/// full text, which is still in the binder's own sections.
fn clip(s: &str, _max: usize) -> String {
    if s.chars().count() <= EMERGENCY_ENTRY_MAX {
        return s.to_string();
    }
    let mut t: String = s.chars().take(EMERGENCY_ENTRY_MAX).collect();
    t.push_str("… (the rest is further on in this binder)");
    t
}

/// The longest one entry on the emergency page may be: about 150 words,
/// several times the longest real shutoff or contact note.
const EMERGENCY_ENTRY_MAX: usize = 1000;

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

// ---------------------------------------------------------------------
// Main volume sections
// ---------------------------------------------------------------------

fn about_section(c: &Ctx<'_>, contents: &[(String, String)]) -> Section {
    let mut s = Section::new("about", "About", "About this binder");
    let name = &c.d.property.name;
    let intro = match c.edition {
        Edition::Handover => format!(
            "This binder is for the next owner or tenant of {name}. It describes the house's systems, how old they are, how they have been looked after and how often each job comes round. Personal details have been left out."
        ),
        Edition::Succession => format!(
            "This binder is for whoever looks after {name} next. It holds what the people who lived here knew: where things are, how they are looked after, who to call, and how often each job comes round. Accounts and codes are in a separate sealed volume."
        ),
        _ => format!(
            "This binder holds what the household knows about running {name}: where things are, how they are looked after, who to call and how often each job comes round. It is meant to make sense on its own, without the app."
        ),
    };
    s.push(Block::Para { text: intro });
    s.push(Block::Bullets {
        items: vec![
            "Each section starts on a new page and has its own page numbers (\"Water 3\"), so one section can be reprinted and swapped in on its own.".into(),
            "Codes printed on stickers (HW-…) match the stickers on the things themselves.".into(),
        ],
    });
    s.push(Block::Callout {
        kind: CalloutKind::GoodToKnow,
        title: "Made to last a year or two".into(),
        items: vec![
            "You do not need to print this often. It lists how often each job comes round, not dates that go out of date, and the month it was printed is at the foot of every page.".into(),
            "When something changes (a new water heater, a new plumber, a job done), write it in the blank spaces: every thing has lines for notes, the calendar has a line for when each job was last done, and the history has empty rows.".into(),
            "Reprint it every year or two. Or reprint only the sections that changed: the app keeps track of what changed since this copy was printed.".into(),
        ],
    });
    if c.edition.has_sealed() {
        s.push(Block::Heading {
            text: "The sealed volume".into(),
        });
        s.push(Block::Para {
            text: "Codes, passwords, account numbers and where valuables are kept are not in this binder. They are in a separate sealed volume.".into(),
        });
        match c.d.sealed_location() {
            Some(l) => s.push(Block::Pairs {
                rows: vec![("Where it is kept".into(), l.to_string())],
            }),
            None => s.push(Block::WriteIn {
                label: "The sealed volume is kept:".into(),
            }),
        }
    }
    s.push(Block::Heading {
        text: "What is in this binder".into(),
    });
    s.push(Block::Table {
        columns: vec!["Section".into(), "Covers".into()],
        rows: contents
            .iter()
            .map(|(a, b)| vec![a.clone(), b.clone()])
            .collect(),
    });
    s
}

/// The categories of the house's big systems, in the order a buyer asks
/// about them.
const SYSTEMS: [&str; 6] = [
    "structure",
    "heating_cooling",
    "plumbing",
    "electrical",
    "exterior",
    "safety",
];

/// At a glance, for a buyer (feature review 2026-11-29, the inspector
/// persona; D-319): when the house was built and, for each big system, when
/// it was put in, how old it is, when it was last looked after and whether
/// its warranty is still running. The first page after "About" in the
/// handover edition.
fn glance_section(c: &Ctx<'_>) -> Section {
    let mut s = Section::new("glance", "Glance", "At a glance");
    let built =
        c.d.profile
            .as_ref()
            .map(text::profile)
            .unwrap_or_default()
            .into_iter()
            .find(|(k, _)| k == "Built")
            .map(|(_, v)| v);
    s.push(Block::Pairs {
        rows: vec![(
            "Built".into(),
            built.unwrap_or_else(|| "Not recorded".into()),
        )],
    });
    let rank = |cat: &Option<String>| {
        cat.as_deref()
            .and_then(|k| SYSTEMS.iter().position(|x| *x == k))
            .unwrap_or(SYSTEMS.len())
    };
    let mut things: Vec<&ItemData> =
        c.d.items
            .iter()
            .filter(|i| i.item.sensitivity != Sensitivity::Sensitive)
            .filter(|i| rank(&i.item.category) < SYSTEMS.len() || i.item.installed.is_some())
            .collect();
    things.sort_by_key(|i| (rank(&i.item.category), i.item.name.to_lowercase()));
    let today = c.d.today;
    let rows: Vec<Vec<String>> = things
        .iter()
        .map(|i| {
            let installed = i.item.installed.or(i.item.purchased);
            let last =
                c.d.completions
                    .iter()
                    .find(|x| x.item == Some(i.item.id))
                    .map(|x| text::month(x.at));
            let warranty = match &i.item.warranty {
                Some(w) if w.expires >= today => format!(
                    "Until {}{}",
                    text::date(w.expires),
                    if w.transferable {
                        ", passes to a new owner"
                    } else {
                        ""
                    }
                ),
                Some(w) => format!("Ended {}", text::date(w.expires)),
                None => "None recorded".into(),
            };
            vec![
                i.item.name.clone(),
                installed
                    .map(|d| d.year().to_string())
                    .unwrap_or_else(|| "Not recorded".into()),
                last.unwrap_or_else(|| "Not recorded".into()),
                warranty,
            ]
        })
        .collect();
    if rows.is_empty() {
        s.push(Block::Para {
            text: "No systems recorded yet: the furnace, water heater, roof and electrical panel are what a buyer asks about first.".into(),
        });
    } else {
        s.push(Block::Table {
            columns: vec![
                "System".into(),
                "Put in".into(),
                "Last looked after".into(),
                "Warranty".into(),
            ],
            rows,
        });
        s.push(Block::Note {
            text: "Years come from the install or purchase dates the household recorded. \"Not recorded\" means nobody wrote it down, not that it was never done; the history section has every job on record.".into(),
        });
    }
    s
}

fn house_section(c: &Ctx<'_>) -> Section {
    let mut s = Section::new("house", "House", "The house");
    let mut rows = vec![("Name".to_string(), c.d.property.name.clone())];
    if let Some(a) = &c.d.property.address {
        rows.push(("Address".into(), a.value.clone()));
    }
    if let Some(p) = &c.d.profile {
        rows.extend(text::profile(p));
    }
    if !c.d.rooms.is_empty() {
        let mut names: Vec<&str> = c.d.rooms.values().map(|s| s.as_str()).collect();
        names.sort();
        rows.push(("Rooms recorded".into(), names.join(", ")));
    }
    let n = c.d.items.len();
    rows.push((
        "Things recorded".into(),
        format!("{n} {}", if n == 1 { "thing" } else { "things" }),
    ));
    s.push(Block::Pairs { rows });
    if let Some(items) = c.note_texts(EntityKind::Property, &c.d.property.id.to_string()) {
        s.push(Block::Callout {
            kind: CalloutKind::GoodToKnow,
            title: QUIRKS.into(),
            items,
        });
    }
    if c.opts.include_notes {
        let mut any = false;
        let mut rooms: Vec<(&housewright_core::ids::RoomId, &String)> = c.d.rooms.iter().collect();
        rooms.sort_by_key(|(_, n)| n.to_lowercase());
        for (id, name) in rooms {
            if let Some(items) = c.note_texts(EntityKind::Room, &id.to_string()) {
                if !any {
                    s.push(Block::Heading {
                        text: "Room by room".into(),
                    });
                    any = true;
                }
                s.push(Block::Subheading { text: name.clone() });
                s.push(Block::Bullets { items });
            }
        }
    }
    s
}

fn facts_section(c: &Ctx<'_>) -> Section {
    let mut s = Section::new("facts", "Facts", "Home facts");
    s.push(Block::Note {
        text: "Quick answers: shutoffs, sizes, paint colors and the like.".into(),
    });
    let mut any = false;
    for (key, label, _) in housewright_core::facts::GROUPS {
        let rows: Vec<(String, String)> =
            c.d.facts
                .iter()
                .filter(|f| {
                    f.fact.category == *key && f.fact.key.as_deref() != Some(SEALED_LOCATION_KEY)
                })
                .map(|f| (f.fact.label.clone(), fact_place(c, f)))
                .collect();
        if rows.is_empty() {
            continue;
        }
        any = true;
        s.push(Block::Heading {
            text: (*label).into(),
        });
        s.push(Block::Pairs { rows });
        let photos: Vec<Photo> =
            c.d.facts
                .iter()
                .filter(|f| f.fact.category == *key)
                .flat_map(|f| {
                    f.attachments
                        .iter()
                        .filter_map(|a| photo_of(a, &f.fact.label))
                })
                .take(6)
                .collect();
        if !photos.is_empty() {
            s.push(Block::Photos { photos });
        }
    }
    if !any {
        s.push(Block::Para {
            text: "No facts recorded yet.".into(),
        });
    }
    let hidden: usize = c.d.withheld.facts.values().sum();
    if hidden > 0 && c.edition.has_sealed() {
        s.push(Block::Note {
            text: format!(
                "{hidden} more {} kept in the sealed volume (sections \"{SEALED_CODES}\" and \"{}\").",
                if hidden == 1 { "fact is" } else { "facts are" },
                if c.edition == Edition::Succession {
                    SEALED_TRANSFER
                } else {
                    SEALED_ACCOUNTS
                }
            ),
        });
    }
    s
}

fn last_serviced(it: &ItemData, c: &Ctx<'_>) -> Option<jiff::civil::Date> {
    let id = it.item.id;
    c.d.completions
        .iter()
        .filter(|x| x.item == Some(id))
        .map(|x| x.at)
        .max()
}

/// A job on a thing's card, written to stay right between printings
/// (D-370): how often in the year-round wording, when it was last done
/// (a month, then a line to write the next time), how long it takes and
/// who looks after it. Never a due date: those go stale.
fn task_block(c: &Ctx<'_>, t: &TaskData, out: &mut Vec<Block>) {
    out.push(Block::Subheading {
        text: t.task.title.clone(),
    });
    let mut rows = vec![(
        "How often".to_string(),
        how_often(&when(t, &c.d.property.climate)),
    )];
    rows.push((
        "Last done".into(),
        t.eval
            .last_done
            .map(text::month)
            .unwrap_or_else(|| "Not recorded".into()),
    ));
    // An empty value prints as a line to write on.
    rows.push(("Done since".into(), String::new()));
    if let Some(m) = t.task.minutes {
        rows.push(("Takes about".into(), format!("{m} minutes")));
    }
    if !c.handover() {
        rows.push(("Looked after by".into(), c.who(t.task.owner)));
    }
    let safety = t.task.priority == housewright_core::priority::PriorityClass::LifeSafety;
    if let Some(w) = &t.task.why
        && !safety
    {
        rows.push(("Why".into(), format!("{} (Source: {})", w.text, w.source)));
    }
    out.push(Block::Pairs { rows });
    if let Some(w) = &t.task.why
        && safety
    {
        out.push(Block::SafetyLine {
            text: w.text.clone(),
            source: w.source.clone(),
        });
    }
    if !t.task.steps.is_empty() {
        out.push(Block::Steps {
            items: t.task.steps.clone(),
        });
    }
}

/// "How often" for a thing's card, in the same words as "Through the
/// year", with the months when the schedule has them.
fn how_often(w: &When) -> String {
    match w {
        When::Months(ms, p) => {
            if p.contains("around") || p.contains("frost") {
                return p.clone();
            }
            if ms.len() == 1 && p.starts_with("Every year") {
                return format!("{}, around {}", p, text::month_name(ms[0] as u8));
            }
            // "The second Saturday of March" already names its month.
            if ms.iter().any(|m| p.contains(text::month_name(*m as u8))) {
                return p.clone();
            }
            let names: Vec<&str> = ms.iter().map(|m| month_short(*m)).collect();
            format!("{p} ({})", names.join(", "))
        }
        When::AllYear(p)
        | When::Season(_, p)
        | When::Years(p)
        | When::Needed(p)
        | When::Once(p) => p.clone(),
    }
}

/// Where a thing is: the room, then the location note, without saying
/// the room twice when the note already starts with it.
fn place_text(room: Option<&str>, note: Option<&str>) -> String {
    match (room, note) {
        (Some(r), Some(n))
            if n.trim()
                .to_lowercase()
                .starts_with(&r.trim().to_lowercase()) =>
        {
            n.to_string()
        }
        (Some(r), Some(n)) => format!("{r}: {n}"),
        (Some(r), None) => r.to_string(),
        (None, Some(n)) => n.to_string(),
        (None, None) => String::new(),
    }
}

/// Ruled lines on every card, for what changes between printings.
const NOTES_SINCE: &str = "Notes since printing";

fn item_block(c: &Ctx<'_>, it: &ItemData, s: &mut Section) {
    let i = &it.item;
    let mut card: Vec<Block> = Vec::new();
    let mut rows: Vec<(String, String)> = Vec::new();
    let place = place_text(
        c.d.room_name(i.room),
        i.location_note.as_ref().map(|l| l.value.as_str()),
    );
    if !place.is_empty() {
        rows.push(("Where".into(), place));
    }
    if let Some(m) = &i.make {
        rows.push(("Make".into(), m.clone()));
    }
    if let Some(m) = &i.model {
        rows.push(("Model".into(), m.clone()));
    }
    if let Some(sn) = &i.serial {
        rows.push(("Serial".into(), sn.value.clone()));
    }
    if let Some(d) = i.installed {
        rows.push(("Installed".into(), text::date(d)));
    }
    if let Some(d) = i.purchased {
        rows.push(("Bought".into(), text::date(d)));
    }
    if let Some(w) = &i.warranty {
        let mut v = format!(
            "{} {}",
            if w.expires < c.d.today {
                "Ended"
            } else {
                "Until"
            },
            text::date(w.expires)
        );
        if let Some(p) = &w.provider {
            v.push_str(&format!(", {p}"));
        }
        if let Some(r) = &w.reference {
            v.push_str(&format!(", ref. {}", r.value));
        }
        v.push_str(if w.transferable {
            ". Transfers to a new owner."
        } else if c.handover() {
            ". Does not transfer to a new owner."
        } else {
            "."
        });
        rows.push(("Warranty".into(), v));
    }
    if let Some(d) = last_serviced(it, c) {
        rows.push(("Last serviced".into(), text::month(d)));
    }
    for f in &it.fields {
        if let Some(v) = i.custom.get(&f.key).and_then(|v| match &v.value {
            // A choice is one of the template's own words ("gas"), not
            // the household's: it starts with a capital like the rest.
            housewright_core::fields::FieldValue::Choice(x) => Some(capitalise(x)),
            other => text::field_value(other),
        }) {
            rows.push((f.label.clone(), v));
        }
    }
    rows.push((
        "Sticker code".into(),
        housewright_core::labels::short_code(i.id),
    ));
    card.push(Block::Pairs { rows });
    let photos: Vec<Photo> = it
        .attachments
        .iter()
        .filter(|a| a.kind == AttachmentKind::Photo)
        .filter_map(|a| photo_of(a, &i.name))
        .take(1)
        .collect();
    if !photos.is_empty() {
        card.push(Block::Photos { photos });
    }
    if let Some(items) = c.note_texts(EntityKind::Item, &i.id.to_string()) {
        card.push(Block::Callout {
            kind: CalloutKind::GoodToKnow,
            title: QUIRKS.into(),
            items,
        });
    }
    let docs: Vec<String> = it
        .attachments
        .iter()
        .filter(|a| a.kind != AttachmentKind::Photo)
        .map(|a| format!("{}: {}", kind_label(a.kind), a.name))
        .collect();
    if !docs.is_empty() {
        card.push(Block::Subheading {
            text: "Documents in the app".into(),
        });
        card.push(Block::Bullets { items: docs });
    }
    for t in &it.tasks {
        task_block(c, t, &mut card);
    }
    if it.tasks.is_empty() {
        card.push(Block::Note {
            text: "No regular maintenance switched on for this.".into(),
        });
    }
    card.push(Block::Lines {
        label: NOTES_SINCE.into(),
        lines: 2,
    });
    s.push(Block::Card {
        title: i.name.clone(),
        blocks: card,
    });
}

fn things_sections(c: &Ctx<'_>) -> Vec<Section> {
    let mut out = Vec::new();
    for cat in text::CATEGORY_ORDER {
        let mut its: Vec<&ItemData> =
            c.d.items
                .iter()
                .filter(|i| {
                    let k = i.item.category.as_deref().unwrap_or("general");
                    k == cat || (cat == "general" && !text::CATEGORY_ORDER.contains(&k))
                })
                .collect();
        let house_tasks = cat == "general" && !c.d.house_tasks.is_empty();
        if its.is_empty() && !house_tasks {
            continue;
        }
        its.sort_by_key(|i| {
            (
                c.d.room_name(i.item.room).unwrap_or("~").to_lowercase(),
                i.item.name.to_lowercase(),
            )
        });
        let (short, title) = text::category(Some(cat));
        let mut s = Section::new(format!("things:{cat}"), short, title);
        for it in its {
            item_block(c, it, &mut s);
        }
        if house_tasks {
            let mut card = Vec::new();
            for t in &c.d.house_tasks {
                task_block(c, t, &mut card);
            }
            card.push(Block::Lines {
                label: NOTES_SINCE.into(),
                lines: 2,
            });
            s.push(Block::Card {
                title: "Around the house".into(),
                blocks: card,
            });
        }
        out.push(s);
    }
    out
}

/// When a job comes round in an ordinary year, without any year in it,
/// so the page stays right however long ago it was printed.
#[derive(Debug, PartialEq)]
enum When {
    /// Often, or in four or more months: listed once under "All year".
    AllYear(String),
    /// In one to three months of the year: listed under each.
    Months(Vec<i8>, String),
    /// Once a season, at no particular month.
    Season(Season, String),
    /// Every two years or more.
    Years(String),
    /// On a meter reading or an alert.
    Needed(String),
    /// A one-off.
    Once(String),
}

const MONTH_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn month_short(m: i8) -> &'static str {
    MONTH_SHORT[usize::from((m.clamp(1, 12) - 1) as u8)]
}

/// The months a job falls in, every `n` months from the month of `from`.
fn every_n_months(from: i8, n: i8) -> Vec<i8> {
    let mut v: Vec<i8> = (0..12 / n).map(|k| (from - 1 + k * n) % 12 + 1).collect();
    v.sort();
    v
}

fn months_phrase(every: &str, n: i8, months: &[i8]) -> String {
    let names: Vec<&str> = months.iter().map(|m| month_short(*m)).collect();
    format!("{every} {n} months ({})", names.join(", "))
}

/// The month a job is usually done in: from its next due dates, else its
/// due window, else when it was last done.
fn usual_month(t: &TaskData) -> Option<i8> {
    t.upcoming
        .last()
        .copied()
        .or(t.eval.window.map(|w| w.due))
        .or(t.eval.last_done)
        .map(|d| d.month())
}

/// How a task's schedule falls across an ordinary year. Pure: it reads the
/// schedule, the climate and the engine's projected dates, never a clock.
fn when(t: &TaskData, climate: &Climate) -> When {
    let interval = |e: &Interval, floating: bool| -> When {
        let after = if floating {
            ", counted from the last time"
        } else {
            ""
        };
        let n = i64::from(e.n).max(1);
        // Days and weeks are rounded to months ("About every 6 months");
        // short ones stay as they are ("Every 2 weeks").
        let (months, about) = match e.unit {
            Unit::Month => (n, false),
            Unit::Year => (n.saturating_mul(12), false),
            Unit::Day | Unit::Week => {
                let days = if e.unit == Unit::Week {
                    n.saturating_mul(7)
                } else {
                    n
                };
                if days < 42 {
                    return When::AllYear(format!("{}{after}", text::schedule(&t.task.schedule)));
                }
                ((((days as f64) / 30.4375).round() as i64).max(1), true)
            }
        };
        let every = if about { "About every" } else { "Every" };
        let phrase = |m: i64| -> String {
            match m {
                1 => format!("{every} month"),
                12 if about => "About once a year".into(),
                12 => "Every year".into(),
                m if m % 12 == 0 => format!("{every} {} years", m / 12),
                m => format!("{every} {m} months"),
            }
        };
        if months == 12 {
            return match usual_month(t) {
                Some(m) => When::Months(vec![m], format!("{}{after}", phrase(12))),
                None => When::AllYear(format!("Once a year{after}")),
            };
        }
        if months > 12 {
            // Only whole years come back in the same month; anything else
            // (18 months, 400 days) drifts, so no month is named.
            return When::Years(match usual_month(t) {
                Some(m) if months % 12 == 0 && !about => format!(
                    "{}, around {}{after}",
                    phrase(months),
                    text::month_name(m as u8)
                ),
                _ => format!("{}{after}", phrase(months)),
            });
        }
        if months == 1 {
            return When::AllYear(format!("{}{after}", phrase(1)));
        }
        let n = months as i8;
        match usual_month(t) {
            Some(m) if 12 % n == 0 => {
                let ms = every_n_months(m, n);
                if ms.len() >= 4 {
                    When::AllYear(format!("{}{after}", months_phrase(every, n, &ms)))
                } else {
                    When::Months(ms, format!("{}{after}", phrase(months)))
                }
            }
            _ => When::AllYear(format!("{}{after}", phrase(months))),
        }
    };
    match &t.task.schedule {
        Schedule::Fixed { every, .. } => interval(every, false),
        Schedule::Floating { every } => interval(every, true),
        Schedule::MonthsOfYear { months, .. } => {
            let ms: Vec<i8> = months.iter().map(|m| (*m).clamp(1, 12) as i8).collect();
            if ms.len() >= 4 || ms.is_empty() {
                When::AllYear(text::schedule(&t.task.schedule))
            } else {
                When::Months(ms, "Every year".into())
            }
        }
        Schedule::NthWeekday { months, .. } => {
            let ms: Vec<i8> = months.iter().map(|m| (*m).clamp(1, 12) as i8).collect();
            if ms.len() >= 4 || ms.is_empty() {
                When::AllYear(text::schedule(&t.task.schedule))
            } else {
                When::Months(ms, text::schedule(&t.task.schedule))
            }
        }
        Schedule::Seasonal { season } => match season {
            Season::BeforeFirstFrost | Season::AfterLastFrost => {
                // The middle of the window, in any year: only the month and
                // day are used.
                let mid = season_range(*season, climate, 2001).and_then(|(a, b)| {
                    let half = a.until(b).ok()?.get_days() / 2;
                    a.checked_add(jiff::Span::new().days(half)).ok()
                });
                let phrase = text::frost(*season, climate);
                let known = match season {
                    Season::BeforeFirstFrost => climate.first_frost_doy.is_some(),
                    _ => climate.last_frost_doy.is_some(),
                };
                // Without frost dates for this home, no month: the season.
                let general = if *season == Season::BeforeFirstFrost {
                    Season::Autumn
                } else {
                    Season::Spring
                };
                match mid {
                    Some(d) if known => When::Months(vec![d.month()], phrase),
                    _ => When::Season(general, phrase),
                }
            }
            s => When::Season(*s, text::schedule(&t.task.schedule)),
        },
        Schedule::Usage { .. } | Schedule::Triggered { .. } => {
            When::Needed(text::schedule(&t.task.schedule))
        }
        // A one-off: never its due date, which goes stale.
        Schedule::OneOff { .. } => When::Once(match t.eval.last_done {
            Some(d) => format!("Once (done {})", text::month(d)),
            None => "Once (not done yet)".into(),
        }),
    }
}

/// A season's jobs: those at no particular month, then month by month
/// (keyed by the month's place in its season).
type SeasonJobs = (
    Vec<(String, String)>,
    std::collections::BTreeMap<u8, Vec<(String, String)>>,
);

/// The season a month falls in, for this home's hemisphere.
fn season_of(m: i8, climate: &Climate) -> Season {
    let m = if climate.hemisphere == Hemisphere::South {
        (m + 5) % 12 + 1
    } else {
        m
    };
    match m {
        3..=5 => Season::Spring,
        6..=8 => Season::Summer,
        9..=11 => Season::Autumn,
        _ => Season::Winter,
    }
}

/// The year-round schedule (the owner's "evergreen" binder): every
/// switched-on job by season and month, with how often and a line to
/// write when it was last done. No year and no due date, so it stays right
/// until the plan itself changes.
fn calendar_section(c: &Ctx<'_>) -> Section {
    let mut s = Section::new("calendar", "Calendar", "Through the year");
    let climate = &c.d.property.climate;
    let all =
        c.d.items
            .iter()
            .flat_map(|i| i.tasks.iter().map(move |t| (Some(i.item.name.as_str()), t)))
            .chain(c.d.house_tasks.iter().map(|t| (None, t)));
    let mut jobs: Vec<(String, When)> = all
        .map(|(thing, t)| {
            let label = match thing {
                Some(n) if !t.task.title.contains(n) => format!("{} ({n})", t.task.title),
                _ => t.task.title.clone(),
            };
            (label, when(t, climate))
        })
        .collect();
    if jobs.is_empty() {
        s.push(Block::Para {
            text: "Nothing is scheduled. Switch on some tasks in the app to fill this page.".into(),
        });
        return s;
    }
    jobs.sort_by_key(|a| a.0.to_lowercase());
    s.push(Block::Note {
        text: "The same every year, so this page stays right until the plan changes. Each time a job is done, write the date on its line.".into(),
    });

    let mut all_year: Vec<(String, String)> = Vec::new();
    let mut years: Vec<(String, String)> = Vec::new();
    let mut needed: Vec<(String, String)> = Vec::new();
    // Per season: jobs at no particular month, then month by month.
    let mut seasons: std::collections::BTreeMap<u8, SeasonJobs> = std::collections::BTreeMap::new();
    let order = |s: Season| match s {
        Season::Spring => 0u8,
        Season::Summer => 1,
        Season::Autumn => 2,
        _ => 3,
    };
    // Months in the order they come in their season (December first in a
    // northern winter).
    let rank = |m: i8| -> u8 { ((m + 9) % 12) as u8 };
    for (label, w) in jobs {
        match w {
            When::AllYear(p) => all_year.push((label, p)),
            When::Years(p) => years.push((label, p)),
            When::Needed(p) => needed.push((label, p)),
            When::Once(p) => needed.push((label, p)),
            When::Season(se, p) => seasons.entry(order(se)).or_default().0.push((label, p)),
            When::Months(ms, p) => {
                for m in ms {
                    seasons
                        .entry(order(season_of(m, climate)))
                        .or_default()
                        .1
                        .entry(rank(m))
                        .or_default()
                        .push((label.clone(), p.clone()));
                }
            }
        }
    }
    let mut groups = Vec::new();
    if !all_year.is_empty() {
        groups.push(YearGroup {
            title: "All year round".into(),
            kind: "all".into(),
            months: vec![(String::new(), all_year)],
        });
    }
    let south = climate.hemisphere == Hemisphere::South;
    for (k, (any, months)) in seasons {
        let (title, kind, span) = match (k, south) {
            (0, false) => ("Spring", "spring", "March to May"),
            (1, false) => ("Summer", "summer", "June to August"),
            (2, false) => ("Fall", "autumn", "September to November"),
            (_, false) => ("Winter", "winter", "December to February"),
            (0, true) => ("Spring", "spring", "September to November"),
            (1, true) => ("Summer", "summer", "December to February"),
            (2, true) => ("Fall", "autumn", "March to May"),
            (_, true) => ("Winter", "winter", "June to August"),
        };
        let mut ms = Vec::new();
        if !any.is_empty() {
            ms.push(("Any time this season".to_string(), any));
        }
        for (r, jobs) in months {
            let m = ((i16::from(r) + 2) % 12 + 1) as u8;
            ms.push((text::month_name(m).to_string(), jobs));
        }
        groups.push(YearGroup {
            title: format!("{title} ({span})"),
            kind: kind.into(),
            months: ms,
        });
    }
    for (title, kind, list) in [
        ("Every few years", "years", years),
        ("When it's needed", "needed", needed),
    ] {
        if !list.is_empty() {
            groups.push(YearGroup {
                title: title.into(),
                kind: kind.into(),
                months: vec![(String::new(), list)],
            });
        }
    }
    s.push(Block::Year { groups });
    s
}

/// The most recent entries kept for each job; older ones are in the app.
const LOG_ROWS: usize = 3;
/// Blank rows under each job, to write in between printings.
const LOG_BLANK: u8 = 2;

fn history_section(c: &Ctx<'_>) -> Section {
    let mut s = Section::new("history", "History", "Maintenance history");
    s.push(Block::Note {
        text: format!(
            "The {LOG_ROWS} most recent times each job was done, with room to write the next ones. Older entries are in the app."
        ),
    });
    let names: std::collections::BTreeMap<String, String> =
        c.d.items
            .iter()
            .map(|i| (i.item.id.to_string(), i.item.name.clone()))
            .collect();
    let mut cols = vec!["Date".to_string(), "Done by".into()];
    if c.opts.include_costs {
        cols.push("Cost".into());
    }
    cols.push("Notes".into());
    // Group by job and thing, newest first within each (completions come
    // newest first).
    let mut jobs: std::collections::BTreeMap<(String, String), Vec<Vec<String>>> =
        std::collections::BTreeMap::new();
    let mut shown = 0usize;
    let mut total = 0i64;
    for x in &c.d.completions {
        let thing = x
            .item
            .and_then(|i| names.get(&i.to_string()).cloned())
            .unwrap_or_else(|| "The house".into());
        let title = if x.item.is_none() || x.task_title.contains(&thing) {
            x.task_title.clone()
        } else {
            format!("{} ({thing})", x.task_title)
        };
        let rows = jobs.entry((title.to_lowercase(), title)).or_default();
        if rows.len() >= LOG_ROWS {
            continue;
        }
        let by = match x
            .contractor
            .and_then(|k| c.d.contractors.iter().find(|y| y.id == k))
        {
            Some(k) if c.handover() => k.name.clone(),
            Some(k) => format!("{} ({})", c.who(x.by), k.name),
            None => c.who(x.by),
        };
        let mut row = vec![text::date(x.at), by];
        if c.opts.include_costs {
            let sum: i64 = x
                .costs
                .iter()
                .filter(|l| l.amount.currency == c.d.currency)
                .map(|l| l.amount.minor)
                .sum();
            total += sum;
            row.push(if sum == 0 {
                String::new()
            } else {
                text::money(sum, &c.d.currency)
            });
        }
        row.push(match &x.notes {
            Some(n) if c.opts.include_notes => n.value.clone(),
            _ => String::new(),
        });
        rows.push(row);
        shown += 1;
    }
    for ((_, title), rows) in jobs {
        s.push(Block::Log {
            title,
            columns: cols.clone(),
            rows,
            blank: LOG_BLANK,
        });
    }
    let mut other = vec!["Date".to_string(), "Job".into(), "Done by".into()];
    other.push("Notes".into());
    s.push(Block::Log {
        title: "Other work".into(),
        columns: other,
        rows: vec![],
        blank: 6,
    });
    if c.d.completions.len() > shown {
        s.push(Block::Note {
            text: format!(
                "{} older {} in the app.",
                c.d.completions.len() - shown,
                if c.d.completions.len() - shown == 1 {
                    "entry is"
                } else {
                    "entries are"
                }
            ),
        });
    }
    if c.opts.include_costs && total > 0 {
        s.push(Block::Note {
            text: format!(
                "Total of the costs above: {}.",
                text::money(total, &c.d.currency)
            ),
        });
    }
    s
}

fn documents_section(c: &Ctx<'_>) -> Section {
    let mut s = Section::new("documents", "Documents", "Manuals and documents");
    let mut rows = Vec::new();
    for it in &c.d.items {
        for a in it
            .attachments
            .iter()
            .filter(|a| a.kind != AttachmentKind::Photo)
        {
            rows.push(vec![
                it.item.name.clone(),
                kind_label(a.kind).to_string(),
                a.name.clone(),
            ]);
        }
    }
    if rows.is_empty() {
        s.push(Block::Para {
            text: "No manuals or documents are stored in the app yet.".into(),
        });
    } else {
        s.push(Block::Note {
            text: "These files are stored in the app and in its full backup. Printed copies can be filed behind this page.".into(),
        });
        s.push(Block::Table {
            columns: vec!["Thing".into(), "Kind".into(), "File".into()],
            rows,
        });
    }
    s
}

fn contacts_section(c: &Ctx<'_>) -> Section {
    let mut s = Section::new("contacts", "Contacts", "Who to call");
    if c.d.contractors.is_empty() {
        s.push(Block::Para {
            text: "No contractors recorded yet.".into(),
        });
        s.push(Block::WriteIn {
            label: "Plumber:".into(),
        });
        s.push(Block::WriteIn {
            label: "Electrician:".into(),
        });
        s.push(Block::WriteIn {
            label: "Heating and cooling:".into(),
        });
        return s;
    }
    for k in &c.d.contractors {
        s.push(Block::Subheading {
            text: if k.emergency {
                format!("{} (for emergencies)", k.name)
            } else {
                k.name.clone()
            },
        });
        let mut rows = Vec::new();
        if !k.trades.is_empty() {
            rows.push(("Does".to_string(), capitalise(&k.trades.join(", "))));
        }
        if let Some(p) = &k.phone {
            rows.push(("Phone".into(), p.clone()));
        }
        if let Some(e) = &k.email {
            rows.push(("Email".into(), e.clone()));
        }
        for (label, cred) in [("License", &k.licence), ("Insurance", &k.insurance)] {
            if let Some(x) = cred {
                let mut v = x.number.value.clone();
                if let Some(d) = x.expires {
                    v.push_str(&format!(" (until {})", text::date(d)));
                }
                rows.push((label.into(), v));
            }
        }
        if !c.handover()
            && let Some(n) = &k.notes
        {
            rows.push(("Notes".into(), n.value.clone()));
        }
        let jobs =
            c.d.completions
                .iter()
                .filter(|x| x.contractor == Some(k.id))
                .count();
        if jobs > 0 {
            rows.push((
                "Jobs here".into(),
                format!("{jobs} recorded (see Maintenance history)"),
            ));
        }
        s.push(Block::Pairs { rows });
    }
    s
}

fn accounts_section(c: &Ctx<'_>) -> Section {
    let mut s = Section::new("accounts", "Accounts", "Accounts and utilities to transfer");
    s.push(Block::Para {
        text: "Utilities and accounts that need to move to a new name. Tick each one off as it is done.".into(),
    });
    let rows: Vec<Vec<String>> =
        c.d.facts
            .iter()
            .filter(|f| f.fact.category == "utilities")
            .map(|f| vec![f.fact.label.clone(), f.fact.value.clone()])
            .collect();
    if !rows.is_empty() {
        s.push(Block::Checklist {
            columns: vec!["Account".into(), "Details".into()],
            rows: rows.clone(),
        });
    }
    let hidden = c.d.withheld.facts.get("utilities").copied().unwrap_or(0);
    if hidden > 0 {
        s.push(Block::Para {
            text: format!(
                "{hidden} {} with account numbers {} in the sealed volume, section \"{SEALED_TRANSFER}\".",
                if hidden == 1 { "account" } else { "accounts" },
                if hidden == 1 { "is" } else { "are" },
            ),
        });
    } else if rows.is_empty() {
        s.push(Block::Para {
            text: "No utilities or accounts are recorded. Common ones: electricity, gas, water, sewer, rubbish, internet, home insurance, property tax.".into(),
        });
    }
    s
}

/// The main volume of an edition. Built only from public data.
pub fn main_volume(p: &Public, edition: Edition, opts: Options) -> Document {
    let d = p.data();
    let c = Ctx { d, edition, opts };
    let title = format!("{}: {}", edition.label(), d.property.name);
    if edition == Edition::Emergency {
        return Document {
            edition,
            volume: Volume::Main,
            title,
            sections: vec![emergency_section(&c)],
        };
    }
    let mut body = Vec::new();
    if edition == Edition::Handover {
        body.push(glance_section(&c));
    }
    body.extend([house_section(&c), facts_section(&c)]);
    body.extend(crate::plans::plan_sections(d, &shutoff_facts(&c)));
    body.extend(things_sections(&c));
    body.push(calendar_section(&c));
    body.push(history_section(&c));
    body.push(documents_section(&c));
    body.push(contacts_section(&c));
    if edition == Edition::Succession {
        body.push(accounts_section(&c));
    }
    let emergency = emergency_section(&c);
    let mut contents: Vec<(String, String)> = vec![
        (emergency.short.clone(), emergency.title.clone()),
        ("About".into(), "About this binder".into()),
    ];
    contents.extend(body.iter().map(|s| (s.short.clone(), s.title.clone())));
    let about = about_section(&c, &contents);
    let mut inside: Vec<(String, String)> = vec![
        (emergency.key.clone(), emergency.title.clone()),
        (about.key.clone(), about.title.clone()),
    ];
    inside.extend(body.iter().map(|s| (s.key.clone(), s.title.clone())));
    let mut cover = Section::new("cover", "Cover", d.property.name.clone());
    cover.push(Block::Front {
        title: d.property.name.clone(),
        // A buyer's copy leaves the household out (D-42).
        household: if edition == Edition::Handover {
            String::new()
        } else {
            d.household_name.clone()
        },
        edition: edition.label().into(),
        inside,
    });
    // The cover first, then the emergency page: one page turn away, and
    // the cover says so in red.
    let mut sections = vec![cover, emergency, about];
    sections.extend(body);
    Document {
        edition,
        volume: Volume::Main,
        title,
        sections,
    }
}

// ---------------------------------------------------------------------
// The sealed volume
// ---------------------------------------------------------------------

fn sens(s: Sensitivity) -> bool {
    s == Sensitivity::Sensitive
}

/// The sealed volume of an edition: only sensitive material. `None` for
/// editions without one.
pub fn sealed_volume(d: &HouseData, edition: Edition, opts: Options) -> Option<Document> {
    if !edition.has_sealed() {
        return None;
    }
    let c = Ctx { d, edition, opts };
    let title = format!("Sealed volume: {}", d.property.name);
    let mut cover = Section::new("sealed:cover", "Sealed", "SEALED — keep in a safe place");
    cover.push(Block::Cover {
        title: d.property.name.clone(),
        subtitle: "The sealed volume of the house binder".into(),
        lines: vec![
            "This volume holds the details that are not printed in the household binder: codes, passwords, account numbers and where valuables are kept.".into(),
            "Keep it somewhere safe and private, such as a fire safe or with a lawyer, and tell someone you trust where it is. The household binder has a page saying where.".into(),
            "If something has happened and you are now looking after the house: start with the household binder. Come here when it sends you.".into(),
        ],
    });

    let mut recovery = Section::new("sealed:recovery", "Recovery", "Recovery key");
    match &d.recovery {
        Recovery::SyncOff => {
            recovery.push(Block::Para {
                text: "Sync is off, so there is no recovery key yet.".into(),
            });
            recovery.push(Block::Note {
                text: "When sync is switched on, the app makes a recovery key: the only way to unlock the household's data if every device is lost. It is shown once, and printed on this page at that moment.".into(),
            });
        }
        Recovery::KeptSeparately { server } | Recovery::Key { server, .. } => {
            recovery.push(Block::Pairs {
                rows: vec![("Sync server".into(), server.clone())],
            });
            recovery.push(Block::RecoveryKey {
                key: match &d.recovery {
                    Recovery::Key { key, .. } => Some(key.clone()),
                    _ => None,
                },
            });
            recovery.push(Block::Steps {
                items: vec![
                    "If every phone and computer with the household on it is lost, install Housewright on a new one.".into(),
                    "Choose \"Restore with a recovery key\", type the server address above and this key.".into(),
                    "Everything comes back. Then, on that device, remove the lost devices (Settings, Sync).".into(),
                ],
            });
            recovery.push(Block::Note {
                text: "Anyone with this key and the server address can read the household's data and add a device, so keep it as safe as the rest of this volume. Losing every device and this key means the data cannot be recovered by anyone. If the key is lost, or seen by someone who should not have it, make a new one on an owner's device (Settings, Sync, Make a new recovery key); the old one then stops working.".into(),
            });
        }
    }

    let fact_rows = |f: &dyn Fn(&FactData) -> bool| -> Vec<(String, String)> {
        d.facts
            .iter()
            .filter(|x| sens(x.fact.sensitivity) && f(x))
            .map(|x| (x.fact.label.clone(), fact_place(&c, x)))
            .collect()
    };

    let mut codes = Section::new("sealed:codes", "Codes", SEALED_CODES);
    let mut any = false;
    for (key, label, _) in housewright_core::facts::GROUPS {
        if *key == "utilities" {
            continue;
        }
        let rows = fact_rows(&|x| x.fact.category == *key);
        if rows.is_empty() {
            continue;
        }
        any = true;
        codes.push(Block::Heading {
            text: (*label).into(),
        });
        codes.push(Block::Pairs { rows });
    }
    if !any {
        codes.push(Block::Para {
            text: "No codes or passwords recorded.".into(),
        });
    }

    let succession = edition == Edition::Succession;
    let mut accounts = Section::new(
        "sealed:accounts",
        "Accounts",
        if succession {
            SEALED_TRANSFER
        } else {
            SEALED_ACCOUNTS
        },
    );
    let rows = fact_rows(&|x| x.fact.category == "utilities");
    if rows.is_empty() {
        accounts.push(Block::Para {
            text: "No account details recorded.".into(),
        });
    } else if succession {
        accounts.push(Block::Para {
            text: "Each of these needs to move to a new name, or be closed. Tick each one off as it is done.".into(),
        });
        accounts.push(Block::Checklist {
            columns: vec!["Account".into(), "Details".into()],
            rows: rows.into_iter().map(|(a, b)| vec![a, b]).collect(),
        });
    } else {
        accounts.push(Block::Pairs { rows });
    }

    let mut private = Section::new("sealed:private", "Private", SEALED_PRIVATE);
    let mut any = false;
    for it in &d.items {
        let i = &it.item;
        let mut rows: Vec<(String, String)> = Vec::new();
        let whole = sens(i.sensitivity);
        if whole {
            if let Some(r) = d.room_name(i.room) {
                rows.push(("Room".into(), r.to_string()));
            }
            for (k, v) in [("Make", &i.make), ("Model", &i.model)] {
                if let Some(v) = v {
                    rows.push((k.into(), v.clone()));
                }
            }
        }
        if let Some(l) = &i.location_note
            && (whole || sens(l.sensitivity))
        {
            rows.push(("Where exactly".into(), l.value.clone()));
        }
        if let Some(sn) = &i.serial
            && (whole || sens(sn.sensitivity))
        {
            rows.push(("Serial".into(), sn.value.clone()));
        }
        if let Some(w) = &i.warranty
            && let Some(r) = &w.reference
            && (whole || sens(r.sensitivity))
        {
            rows.push(("Warranty reference".into(), r.value.clone()));
        }
        for f in &it.fields {
            if let Some(v) = i.custom.get(&f.key)
                && (whole || sens(v.sensitivity) || sens(f.sensitivity))
                && let Some(t) = text::field_value(&v.value)
            {
                rows.push((f.label.clone(), t));
            }
        }
        let notes: Vec<String> = d
            .notes_about(EntityKind::Item, &i.id.to_string())
            .iter()
            .filter(|n| whole || sens(n.text.sensitivity))
            .map(|n| n.text.value.clone())
            .collect();
        if rows.is_empty() && notes.is_empty() {
            continue;
        }
        any = true;
        private.push(Block::Heading {
            text: i.name.clone(),
        });
        if !rows.is_empty() {
            private.push(Block::Pairs { rows });
        }
        if !notes.is_empty() {
            private.push(Block::Bullets { items: notes });
        }
    }
    let house_notes: Vec<String> = d
        .notes
        .iter()
        .filter(|n| n.about.kind != EntityKind::Item && sens(n.text.sensitivity))
        .map(|n| {
            let place = match n.about.kind {
                EntityKind::Room => d
                    .rooms
                    .iter()
                    .find(|(id, _)| id.to_string() == n.about.id)
                    .map(|(_, name)| format!("{name}: "))
                    .unwrap_or_default(),
                _ => String::new(),
            };
            format!("{place}{}", n.text.value)
        })
        .collect();
    if !house_notes.is_empty() {
        any = true;
        private.push(Block::Heading {
            text: "Notes about the house".into(),
        });
        private.push(Block::Bullets { items: house_notes });
    }
    let mut krows = Vec::new();
    for k in &d.contractors {
        if let Some(n) = &k.notes
            && sens(n.sensitivity)
        {
            krows.push((format!("{}: notes", k.name), n.value.clone()));
        }
        for (label, cred) in [("license", &k.licence), ("insurance", &k.insurance)] {
            if let Some(x) = cred
                && sens(x.number.sensitivity)
            {
                krows.push((format!("{}: {label}", k.name), x.number.value.clone()));
            }
        }
    }
    if !krows.is_empty() {
        any = true;
        private.push(Block::Heading {
            text: "Contractors".into(),
        });
        private.push(Block::Pairs { rows: krows });
    }
    if !any {
        private.push(Block::Para {
            text: "Nothing private recorded about things in the house.".into(),
        });
    }

    Some(Document {
        edition,
        volume: Volume::Sealed,
        title,
        sections: vec![cover, recovery, codes, accounts, private],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_room_is_not_said_twice() {
        assert_eq!(
            place_text(Some("Basement"), Some("Basement, by the stairs")),
            "Basement, by the stairs"
        );
        assert_eq!(
            place_text(Some("basement"), Some("BASEMENT by the stairs")),
            "BASEMENT by the stairs"
        );
        assert_eq!(
            place_text(Some("Kitchen"), Some("Under the sink")),
            "Kitchen: Under the sink"
        );
        assert_eq!(place_text(Some("Hall"), None), "Hall");
        assert_eq!(place_text(None, Some("Shed")), "Shed");
    }

    #[test]
    fn how_often_has_no_date() {
        assert_eq!(
            how_often(&When::Months(vec![10], "Every year".into())),
            "Every year, around October"
        );
        assert_eq!(
            how_often(&When::Months(vec![5, 11], "Every 6 months".into())),
            "Every 6 months (May, Nov)"
        );
        assert_eq!(
            how_often(&When::Season(Season::Autumn, "Every fall".into())),
            "Every fall"
        );
    }

    /// A task with this schedule, last done (and next due) as given.
    fn task(
        sched: Schedule,
        last: Option<jiff::civil::Date>,
        next: Vec<jiff::civil::Date>,
    ) -> TaskData {
        use housewright_core::ids::{MemberId, PropertyId, TaskId};
        let mut t: housewright_core::model::Task = serde_json::from_value(serde_json::json!({
            "id": TaskId::new().to_string(),
            "property": PropertyId::new().to_string(),
            "title": "A job",
            "owner": MemberId::new().to_string(),
            "priority": "efficiency",
            "schedule": {"kind": "one_off", "due": "2026-11-01"},
            "start": "2026-01-01",
        }))
        .unwrap();
        t.schedule = sched;
        TaskData {
            task: t,
            eval: housewright_core::schedule::Evaluation {
                state: housewright_core::schedule::TaskState::Scheduled,
                window: None,
                last_done: last,
                snooze_count: 0,
                needs_review: false,
                usage: None,
            },
            upcoming: next,
        }
    }

    fn fixed(n: u32, unit: Unit) -> Schedule {
        Schedule::Fixed {
            every: Interval { n, unit },
            anchor: None,
        }
    }

    #[test]
    fn a_named_month_is_not_repeated() {
        let t = task(
            Schedule::NthWeekday {
                nth: 2,
                weekday: housewright_core::schedule::WeekdayName::Saturday,
                months: vec![3],
            },
            None,
            vec![],
        );
        let w = when(&t, &Climate::default());
        assert_eq!(how_often(&w), "The second Saturday of March");
    }

    #[test]
    fn weeks_and_days_round_to_months() {
        let oct = jiff::civil::date(2027, 4, 10);
        let c = Climate::default();
        // 26 weeks: about every 6 months, placed in its months.
        let w = when(&task(fixed(26, Unit::Week), None, vec![oct]), &c);
        assert_eq!(w, When::Months(vec![4, 10], "About every 6 months".into()));
        // Short ones stay as they are, all year round.
        let w = when(&task(fixed(2, Unit::Week), None, vec![oct]), &c);
        assert_eq!(w, When::AllYear("Every 2 weeks".into()));
        // 364 days: about once a year, in its month.
        let w = when(&task(fixed(364, Unit::Day), None, vec![oct]), &c);
        assert_eq!(w, When::Months(vec![4], "About once a year".into()));
    }

    #[test]
    fn drifting_intervals_name_no_month() {
        let c = Climate::default();
        let d = vec![jiff::civil::date(2027, 3, 1)];
        let w = when(&task(fixed(18, Unit::Month), None, d.clone()), &c);
        assert_eq!(w, When::Years("Every 18 months".into()));
        let w = when(&task(fixed(400, Unit::Day), None, d.clone()), &c);
        assert_eq!(w, When::Years("About every 13 months".into()));
        // Whole years come back in the same month.
        let w = when(&task(fixed(2, Unit::Year), None, d), &c);
        assert_eq!(w, When::Years("Every 2 years, around March".into()));
    }

    #[test]
    fn frost_jobs_without_climate_data_go_in_their_season() {
        let t = task(
            Schedule::Seasonal {
                season: Season::BeforeFirstFrost,
            },
            None,
            vec![],
        );
        let w = when(&t, &Climate::default());
        assert_eq!(
            w,
            When::Season(Season::Autumn, "Every year before the first frost".into())
        );
        // With frost dates, the month and a day without a year.
        let c = Climate {
            first_frost_doy: Some(305),
            ..Climate::default()
        };
        match when(&t, &c) {
            When::Months(ms, p) => {
                assert_eq!(ms, vec![10]);
                assert_eq!(p, "Every year before the first frost (around Nov 1)");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn one_offs_print_no_due_date() {
        let t = task(
            Schedule::OneOff {
                due: jiff::civil::date(2026, 11, 1),
            },
            None,
            vec![],
        );
        assert_eq!(
            when(&t, &Climate::default()),
            When::Once("Once (not done yet)".into())
        );
    }

    #[test]
    fn emergency_text_is_whole_unless_it_is_a_book() {
        // Far longer than the old cut-off of 60 to 140 characters: kept whole.
        let long =
            "Main water shutoff: ".to_string() + &"turn the red lever a quarter turn. ".repeat(12);
        assert!(long.chars().count() > 400);
        assert_eq!(clip(&long, 80), long);
        // A whole book in one entry ends with a pointer, not hundreds of pages.
        let book = "é".repeat(50_000);
        let cut = clip(&book, 80);
        assert!(
            cut.chars().count() < EMERGENCY_ENTRY_MAX + 60,
            "{}",
            cut.chars().count()
        );
        assert!(cut.ends_with("(the rest is further on in this binder)"));
    }
}
