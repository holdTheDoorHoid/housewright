//! Tools and supplies (D-166 to D-178).
//!
//! Three parts, all pure:
//!
//! - the **vocabulary** (`supplies/types.toml`): generic kinds of thing a
//!   task can need ("silicone lubricant", "furnace filter" with a size),
//!   each with how it is used up, where it is bought and words that help
//!   suggest it while typing;
//! - **needs**: what a template's task says it needs, turned into concrete
//!   needs for one thing (its own fields and its model family's parts give
//!   the exact size or part number);
//! - **matching**: a need against the household's inventory ([`Supply`]
//!   records) says "you have it (where)", "running low" or "need to buy",
//!   and the same rules build the shopping list, the reminder's clause and
//!   the "used up" offers after a task is done.
//!
//! Nothing here blocks anything: a task with every need missing can still
//! be marked done (P1).

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::ids::{RoomId, SupplyId, TaskId};

/// The only vocabulary format this build reads.
pub const VOCABULARY_FORMAT: u32 = 1;
/// The shopping list's default look-ahead (D-173: three weeks).
pub const DEFAULT_SHOPPING_DAYS: u32 = 21;
/// The longest look-ahead the setting allows.
pub const MAX_SHOPPING_DAYS: u32 = 120;
/// A snooze with this reason waits for the next hardware-store trip
/// (D-174, P7).
pub const STORE_TRIP: &str = "store_trip";
/// A snooze with this reason ends a [`STORE_TRIP`] snooze early, because
/// what the task needed was bought. It is folded into the snooze it ends,
/// so it does not count as another snooze.
pub const STORE_TRIP_DONE: &str = "store_trip_done";
/// A store-trip snooze comes back after this many days even if nothing
/// was bought, so a task can never wait for ever.
pub const STORE_TRIP_MAX_DAYS: i64 = 30;
/// The most of one thing a need may ask for.
pub const MAX_QTY: u32 = 24;

/// How a kind of thing is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupplyKind {
    /// Kept and used again (a caulk gun).
    Tool,
    /// Used up a little at a time (silicone lubricant).
    Supply,
    /// Used up one at a time, so it has a count (furnace filters).
    Counted,
}

/// Where a kind of thing is usually bought (D-173).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StoreType {
    Hardware,
    GroceryPharmacy,
    ApplianceParts,
    PoolSupply,
    GardenCentre,
}

impl StoreType {
    /// In the order the shopping list shows them.
    pub const ALL: [StoreType; 5] = [
        StoreType::Hardware,
        StoreType::GroceryPharmacy,
        StoreType::ApplianceParts,
        StoreType::PoolSupply,
        StoreType::GardenCentre,
    ];

    pub fn label(self) -> &'static str {
        match self {
            StoreType::Hardware => "Hardware store",
            StoreType::GroceryPharmacy => "Grocery or pharmacy",
            StoreType::ApplianceParts => "Appliance parts or online",
            StoreType::PoolSupply => "Pool supply",
            StoreType::GardenCentre => "Garden centre",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            StoreType::Hardware => "hardware",
            StoreType::GroceryPharmacy => "grocery_pharmacy",
            StoreType::ApplianceParts => "appliance_parts",
            StoreType::PoolSupply => "pool_supply",
            StoreType::GardenCentre => "garden_centre",
        }
    }
}

/// A size or part number that has to match.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attribute {
    /// `size` or `part`.
    pub key: String,
    /// What people see ("Size", "Part number").
    pub label: String,
    /// Usual values, used to read one out of typed text ("9V").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
}

/// One kind of tool or supply in the vocabulary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupplyType {
    /// Lowercase letters, digits and hyphens.
    pub id: String,
    pub name: String,
    /// How it reads inside a sentence ("a caulk gun"); the name in lower
    /// case when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phrase: Option<String>,
    /// How the name reads with its size ("{value} battery"); "name value"
    /// when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with_attribute: Option<String>,
    pub kind: SupplyKind,
    pub store: StoreType,
    /// Most households have one: when not recorded it is "check you have
    /// it", never "need to buy".
    #[serde(default)]
    pub common: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub synonyms: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribute: Option<Attribute>,
    /// Other kinds that also do this job.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accepts: Vec<String>,
}

impl SupplyType {
    /// The name with its size or part ("Furnace filter 16x25x1", "9V
    /// battery").
    pub fn display(&self, attr: Option<&str>) -> String {
        match attr.filter(|a| !a.trim().is_empty()) {
            None => self.name.clone(),
            Some(a) => match &self.with_attribute {
                Some(p) => p.replace("{value}", a.trim()),
                None => format!("{} {}", self.name, a.trim()),
            },
        }
    }

    /// How it reads in a sentence ("a 16x25x1 furnace filter", "a 9V
    /// battery"): the size goes before the name, a part number after it.
    pub fn phrase(&self, attr: Option<&str>) -> String {
        let base = self
            .phrase
            .clone()
            .unwrap_or_else(|| lower_first(&self.name));
        let Some(a) = attr.map(str::trim).filter(|a| !a.is_empty()) else {
            return base;
        };
        let size = self.attribute.as_ref().is_some_and(|x| x.key == "size");
        match base.split_once(' ') {
            Some(("a" | "an", rest)) if size => {
                // "an 8x20x1 filter", "an 11..."; "a 16x25x1 filter".
                let an = a.starts_with('8') || a.starts_with("11") || a.starts_with("18");
                format!("{} {a} {rest}", if an { "an" } else { "a" })
            }
            _ if size => format!("{a} {base}"),
            _ => format!("{base} {a}"),
        }
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VocabularyFile {
    format: u32,
    types: Vec<SupplyType>,
}

/// The checked list of supply types.
#[derive(Clone, Debug, Default)]
pub struct Vocabulary {
    types: Vec<SupplyType>,
    index: BTreeMap<String, usize>,
}

fn is_slug(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

impl Vocabulary {
    /// Parse and check `supplies/types.toml`.
    pub fn from_toml(text: &str) -> Result<Self, String> {
        let f: VocabularyFile = toml::from_str(text).map_err(|e| e.to_string())?;
        if f.format != VOCABULARY_FORMAT {
            return Err(format!(
                "format {} is not supported (expected {VOCABULARY_FORMAT})",
                f.format
            ));
        }
        Self::new(f.types)
    }

    pub fn new(types: Vec<SupplyType>) -> Result<Self, String> {
        let mut index = BTreeMap::new();
        for (n, t) in types.iter().enumerate() {
            if !is_slug(&t.id) {
                return Err(format!(
                    "id '{}' must be lowercase letters, digits and hyphens",
                    t.id
                ));
            }
            if t.name.trim().is_empty() {
                return Err(format!("'{}': the name is empty", t.id));
            }
            if index.insert(t.id.clone(), n).is_some() {
                return Err(format!("'{}' appears twice", t.id));
            }
            if let Some(a) = &t.attribute
                && !(a.key == "size" || a.key == "part")
            {
                return Err(format!("'{}': attribute must be size or part", t.id));
            }
            if t.with_attribute
                .as_ref()
                .is_some_and(|p| !p.contains("{value}"))
            {
                return Err(format!("'{}': with_attribute needs {{value}}", t.id));
            }
            if t.with_attribute.is_some() && t.attribute.is_none() {
                return Err(format!("'{}': with_attribute without an attribute", t.id));
            }
            if t.synonyms.iter().any(|s| s.trim().is_empty()) {
                return Err(format!("'{}': an empty synonym", t.id));
            }
        }
        for t in &types {
            for a in &t.accepts {
                if a == &t.id || !index.contains_key(a) {
                    return Err(format!("'{}': accepts unknown kind '{a}'", t.id));
                }
            }
        }
        Ok(Self { types, index })
    }

    pub fn get(&self, id: &str) -> Option<&SupplyType> {
        self.index.get(id).map(|&n| &self.types[n])
    }

    pub fn types(&self) -> &[SupplyType] {
        &self.types
    }

    pub fn len(&self) -> usize {
        self.types.len()
    }

    pub fn is_empty(&self) -> bool {
        self.types.is_empty()
    }

    /// Kinds that a product name could be, best first, with a size or
    /// part read out of the text when there is one ("16x25x1 filters" →
    /// furnace filter, 16x25x1). Only suggestions: the person picks.
    pub fn suggest(&self, query: &str, limit: usize) -> Vec<Suggestion> {
        let words = words(query);
        if words.is_empty() {
            return vec![];
        }
        let joined = format!(" {} ", words.join(" "));
        let mut scored: Vec<(u32, usize, Suggestion)> = Vec::new();
        for (n, t) in self.types.iter().enumerate() {
            let mut best = 0u32;
            for phrase in std::iter::once(&t.name).chain(t.synonyms.iter()) {
                let pw = words_of(phrase);
                if pw.is_empty() {
                    continue;
                }
                let whole = format!(" {} ", pw.join(" "));
                let score = if joined.contains(&whole) {
                    10 + pw.len() as u32
                } else {
                    pw.iter()
                        .filter(|w| w.len() >= 3 || w.chars().any(|c| c.is_ascii_digit()))
                        .filter(|w| words.iter().any(|q| q == *w || plural_of(q, w)))
                        .count() as u32
                };
                best = best.max(score);
            }
            if best == 0 {
                continue;
            }
            let attr = t.attribute.as_ref().and_then(|a| read_attribute(a, query));
            scored.push((
                best,
                n,
                Suggestion {
                    supply: t.id.clone(),
                    name: t.name.clone(),
                    attr,
                },
            ));
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        scored.into_iter().take(limit).map(|(_, _, s)| s).collect()
    }
}

/// A suggested kind for typed text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    pub supply: String,
    pub name: String,
    pub attr: Option<String>,
}

fn words_of(s: &str) -> Vec<String> {
    // "WD-40" and "wd40" read the same; other punctuation splits.
    let s = s.to_lowercase().replace(['-', '\''], "");
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

fn words(s: &str) -> Vec<String> {
    words_of(s)
}

fn plural_of(query: &str, word: &str) -> bool {
    query.strip_suffix('s') == Some(word)
        || query.strip_suffix("es") == Some(word)
        || word.strip_suffix('s') == Some(query)
}

/// A size like 16x25x1 or one of the attribute's usual values, read out
/// of typed text.
fn read_attribute(a: &Attribute, text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    for v in &a.values {
        let vl = v.to_lowercase();
        if lower
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| w == vl || w == format!("{vl}s"))
        {
            return Some(v.clone());
        }
    }
    if a.key == "size" {
        return read_dimensions(text);
    }
    None
}

/// "16 x 25 x 1" or "16x25x1" → "16x25x1".
fn read_dimensions(text: &str) -> Option<String> {
    let squashed: String = text
        .to_lowercase()
        .replace(['×', '*'], "x")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let chars: Vec<char> = squashed.chars().collect();
    let number_end = |mut j: usize| {
        while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == '.') {
            j += 1;
        }
        j
    };
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() && (i == 0 || !chars[i - 1].is_ascii_alphanumeric()) {
            let mut j = number_end(i);
            let mut parts = 1;
            while j + 1 < chars.len() && chars[j] == 'x' && chars[j + 1].is_ascii_digit() {
                j = number_end(j + 1);
                parts += 1;
            }
            if parts >= 2 {
                return Some(chars[i..j].iter().collect());
            }
            i = j.max(i + 1);
        } else {
            i += 1;
        }
    }
    None
}

/// The comparable form of a size or part number: lower case, letters,
/// digits, dots and slashes only, without a trailing unit of inches
/// ("16 x 25 x 1 in" → "16x25x1", "Z0F-C091" → "z0fc091").
pub fn normalise_attr(s: &str) -> String {
    let mut t = s.trim().to_lowercase().replace(['×', '*'], "x");
    for unit in ["inches", "inch", "in.", "in", "\""] {
        if let Some(rest) = t.strip_suffix(unit) {
            let rest = rest.trim_end();
            if rest.ends_with(|c: char| c.is_ascii_digit()) {
                t = rest.to_string();
                break;
            }
        }
    }
    t.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '/')
        .collect()
}

// -- needs in templates -----------------------------------------------------

fn one() -> u32 {
    1
}

fn is_one(n: &u32) -> bool {
    *n == 1
}

/// What a template's task needs (D-170).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Need {
    /// A [`SupplyType`] id.
    #[serde(rename = "type")]
    pub supply: String,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub qty: u32,
    /// Handy but not needed: never on the shopping list.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Take the size or part number from this field of the thing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_from: Option<String>,
    /// A fixed size or part number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
}

impl Need {
    /// Checks against the vocabulary (the template's own fields are
    /// checked by the template loader).
    pub fn validate(&self, vocab: &Vocabulary) -> Result<(), String> {
        let Some(t) = vocab.get(&self.supply) else {
            return Err(format!("unknown supply type '{}'", self.supply));
        };
        if self.qty == 0 || self.qty > MAX_QTY {
            return Err(format!("'{}': qty must be 1 to {MAX_QTY}", self.supply));
        }
        if (self.size_from.is_some() || self.size.is_some()) && t.attribute.is_none() {
            return Err(format!("'{}' has no size or part number", self.supply));
        }
        if self.size_from.is_some() && self.size.is_some() {
            return Err(format!(
                "'{}': give size or size_from, not both",
                self.supply
            ));
        }
        if self.qty > 1 && t.kind != SupplyKind::Counted {
            return Err(format!("'{}': only counted things take a qty", self.supply));
        }
        if self.note.as_ref().is_some_and(|n| n.chars().count() > 120) {
            return Err(format!(
                "'{}': the note is over 120 characters",
                self.supply
            ));
        }
        Ok(())
    }
}

/// A part from the thing's model family (the appliance library's
/// consumables for this task, D-168).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartHint {
    pub name: String,
    pub part: Option<String>,
    pub size: Option<String>,
    pub alternates: Vec<String>,
}

/// A need for one task on one thing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ResolvedNeed {
    pub supply: String,
    pub qty: u32,
    pub optional: bool,
    pub note: Option<String>,
    /// The size or part number, when known.
    pub attr: Option<String>,
    /// Other part numbers that fit (from the library).
    pub alternates: Vec<String>,
    /// The library's name for the exact part.
    pub part_name: Option<String>,
    /// Several library parts fit and the right one depends on the model
    /// ("Charcoal filter, 30 inch hoods (S97020466)"): the person picks.
    pub options: Vec<String>,
}

/// Turn a task's needs into needs for one thing: `field` reads the
/// thing's own fields (its filter size), and `hints` are its model
/// family's parts for this task. The household's own field wins over the
/// library; a library part with no matching need becomes a "replacement
/// part" need. Unknown kinds are left out.
pub fn resolve_needs(
    needs: &[Need],
    field: &dyn Fn(&str) -> Option<String>,
    hints: &[PartHint],
    vocab: &Vocabulary,
) -> Vec<ResolvedNeed> {
    let mut out: Vec<ResolvedNeed> = Vec::new();
    for n in needs {
        if vocab.get(&n.supply).is_none() {
            continue;
        }
        let attr = n
            .size
            .clone()
            .or_else(|| n.size_from.as_deref().and_then(field))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        out.push(ResolvedNeed {
            supply: n.supply.clone(),
            qty: n.qty.max(1),
            optional: n.optional,
            note: n.note.clone(),
            attr,
            alternates: vec![],
            part_name: None,
            options: vec![],
        });
    }
    // Library parts go to the first need whose kind takes a part number
    // (or a size); several parts for one need are choices ("30 inch
    // hoods", "24 inch hoods"), so none is picked for the person.
    let mut groups: BTreeMap<Option<usize>, Vec<(&PartHint, String)>> = BTreeMap::new();
    for h in hints {
        let wanted = if h.part.is_some() { "part" } else { "size" };
        let Some(value) = h.part.clone().or_else(|| h.size.clone()) else {
            continue;
        };
        let slot = out.iter().position(|r| {
            vocab
                .get(&r.supply)
                .and_then(|t| t.attribute.as_ref())
                .is_some_and(|a| a.key == wanted)
        });
        groups.entry(slot).or_default().push((h, value));
    }
    for (slot, hs) in groups {
        let i = match slot {
            Some(i) => i,
            None if vocab.get("replacement-part").is_some() => {
                out.push(ResolvedNeed {
                    supply: "replacement-part".into(),
                    qty: 1,
                    optional: false,
                    note: None,
                    attr: None,
                    alternates: vec![],
                    part_name: None,
                    options: vec![],
                });
                out.len() - 1
            }
            None => continue,
        };
        let r = &mut out[i];
        // The household's own field wins.
        if r.attr.is_some() {
            continue;
        }
        if let [(h, value)] = hs.as_slice() {
            r.attr = Some(value.clone());
            r.alternates = h.alternates.clone();
            r.part_name = Some(h.name.clone());
        } else {
            for (h, value) in &hs {
                r.alternates.push(value.clone());
                r.alternates.extend(h.alternates.iter().cloned());
                r.options.push(format!("{} ({value})", h.name));
            }
        }
    }
    out
}

// -- the household's inventory ---------------------------------------------

/// Have it, running low or out (D-166).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupplyStatus {
    #[default]
    Have,
    Low,
    Out,
}

/// A tool or supply the household has (D-171): "WD-40 Specialist
/// Silicone, garage shelf", "16x25x1 filters, 3". Synced like any record.
/// Where it is kept is not sensitive (it is a shelf, not a safe), so it
/// carries no flag.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Supply {
    pub id: SupplyId,
    /// The household's own name for it, often a product name.
    pub name: String,
    /// The vocabulary kinds it counts as (usually one).
    #[serde(default)]
    pub types: Vec<String>,
    #[serde(default)]
    pub status: SupplyStatus,
    /// Where it is kept, in the household's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<RoomId>,
    /// How many, for counted things.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    /// Its size or part number ("16x25x1").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attr: Option<String>,
}
crate::entity!(Supply, Supply);

impl Supply {
    /// Use `qty` of a counted thing: the count goes down, and at zero it
    /// is out. Without a count nothing changes.
    pub fn use_up(&mut self, qty: u32) {
        if let Some(c) = self.count {
            let left = c.saturating_sub(qty);
            self.count = Some(left);
            if left == 0 {
                self.status = SupplyStatus::Out;
            }
        }
    }

    /// Bought `qty` more: have it, and the count goes up.
    pub fn restock(&mut self, qty: u32, counted: bool) {
        self.status = SupplyStatus::Have;
        if counted {
            self.count = Some(self.count.unwrap_or(0).saturating_add(qty).min(999));
        }
    }
}

// -- matching ----------------------------------------------------------------

/// What a need looks like against the inventory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NeedStatus {
    /// You have it.
    Have,
    /// You have it, but it is running low (or this uses the last one).
    Low,
    /// Need to buy.
    Buy,
    /// Not recorded, but most households have one, or it is optional:
    /// "check you have it". Never on the shopping list.
    Check,
}

/// One of the household's things that meets a need.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HaveRef {
    pub id: String,
    pub name: String,
    pub status: SupplyStatus,
    pub location: Option<String>,
    pub room: Option<RoomId>,
    pub count: Option<u32>,
    pub attr: Option<String>,
}

/// One line of "What you'll need" (D-172).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NeedLine {
    /// The same kind and size share a key (the shopping list's line).
    pub key: String,
    pub supply: String,
    /// "Furnace filter 16x25x1".
    pub name: String,
    pub kind: SupplyKind,
    pub store: StoreType,
    pub qty: u32,
    pub optional: bool,
    pub common: bool,
    pub note: Option<String>,
    pub attr: Option<String>,
    pub attr_label: Option<String>,
    pub alternates: Vec<String>,
    pub part_name: Option<String>,
    pub options: Vec<String>,
    pub status: NeedStatus,
    /// The household recorded it but is out (or has too few).
    pub out: bool,
    /// How many to buy (counted things); 1 otherwise.
    pub buy: u32,
    /// Doing the task uses the last one.
    pub last_one: bool,
    /// Something matched only because its size or part is not recorded.
    pub check_attr: bool,
    pub have: Vec<HaveRef>,
}

/// The shopping list key for a kind and size.
pub fn line_key(supply: &str, attr: Option<&str>) -> String {
    match attr.map(normalise_attr).filter(|a| !a.is_empty()) {
        Some(a) => format!("{supply}|{a}"),
        None => supply.to_string(),
    }
}

/// Split a key back into the kind and the comparable size.
pub fn parse_key(key: &str) -> (&str, Option<&str>) {
    match key.split_once('|') {
        Some((s, a)) => (s, Some(a)),
        None => (key, None),
    }
}

#[derive(PartialEq, Eq)]
enum AttrFit {
    Exact,
    /// One side has no size or part recorded.
    Unknown,
    No,
}

fn attr_fit(need: Option<&str>, alternates: &[String], have: Option<&str>) -> AttrFit {
    let need = need.map(normalise_attr).filter(|a| !a.is_empty());
    let have = have.map(normalise_attr).filter(|a| !a.is_empty());
    match (need, have) {
        // Several possible parts: one of them, or unknown.
        (None, Some(h)) if !alternates.is_empty() => {
            if alternates.iter().any(|a| normalise_attr(a) == h) {
                AttrFit::Exact
            } else {
                AttrFit::No
            }
        }
        (None, _) | (Some(_), None) => AttrFit::Unknown,
        (Some(n), Some(h)) => {
            if n == h || alternates.iter().any(|a| normalise_attr(a) == h) {
                AttrFit::Exact
            } else {
                AttrFit::No
            }
        }
    }
}

/// Match one need against the inventory (D-172). `None` for a kind the
/// vocabulary does not know.
pub fn match_need(
    need: &ResolvedNeed,
    inventory: &[Supply],
    vocab: &Vocabulary,
) -> Option<NeedLine> {
    let t = vocab.get(&need.supply)?;
    let mut accepted: Vec<&str> = vec![t.id.as_str()];
    accepted.extend(t.accepts.iter().map(String::as_str));
    let mut cands: Vec<(&Supply, bool)> = Vec::new();
    for s in inventory {
        if !s.types.iter().any(|k| accepted.contains(&k.as_str())) {
            continue;
        }
        // A size only matters when the kind has one: a different kind
        // accepted in its place ("white lithium grease") has no size.
        let sized = s.types.iter().any(|k| k == &t.id) && t.attribute.is_some();
        let fit = if sized {
            attr_fit(need.attr.as_deref(), &need.alternates, s.attr.as_deref())
        } else {
            AttrFit::Exact
        };
        match fit {
            AttrFit::No => {}
            AttrFit::Exact => cands.push((s, false)),
            AttrFit::Unknown => cands.push((s, need.attr.is_some())),
        }
    }
    cands.sort_by(|a, b| a.0.status.cmp(&b.0.status).then(a.1.cmp(&b.1)));
    let usable: Vec<&(&Supply, bool)> = cands
        .iter()
        .filter(|(s, _)| s.status != SupplyStatus::Out)
        .collect();
    let qty = need.qty.max(1);
    let mut last_one = false;
    let (status, buy) = if t.kind == SupplyKind::Counted {
        let known: u32 = usable.iter().map(|(s, _)| s.count.unwrap_or(qty)).sum();
        let all_counted = usable.iter().all(|(s, _)| s.count.is_some());
        if !usable.is_empty() && known >= qty {
            last_one = all_counted && known == qty;
            let low = last_one || usable.iter().all(|(s, _)| s.status == SupplyStatus::Low);
            (
                if low {
                    NeedStatus::Low
                } else {
                    NeedStatus::Have
                },
                0,
            )
        } else if cands.is_empty() && (need.optional || t.common) {
            (NeedStatus::Check, 0)
        } else {
            (NeedStatus::Buy, qty - known.min(qty))
        }
    } else if usable.iter().any(|(s, _)| s.status == SupplyStatus::Have) {
        (NeedStatus::Have, 0)
    } else if !usable.is_empty() {
        (NeedStatus::Low, 0)
    } else if cands.is_empty() && (need.optional || t.common) {
        (NeedStatus::Check, 0)
    } else {
        (NeedStatus::Buy, 1)
    };
    let shown: Vec<&(&Supply, bool)> = if status == NeedStatus::Buy {
        cands.iter().collect()
    } else {
        usable
    };
    Some(NeedLine {
        key: line_key(&t.id, need.attr.as_deref()),
        supply: t.id.clone(),
        name: t.display(need.attr.as_deref()),
        kind: t.kind,
        store: t.store,
        qty,
        optional: need.optional,
        common: t.common,
        note: need.note.clone(),
        attr: need.attr.clone(),
        attr_label: t.attribute.as_ref().map(|a| a.label.clone()),
        alternates: need.alternates.clone(),
        part_name: need.part_name.clone(),
        options: need.options.clone(),
        status,
        out: status == NeedStatus::Buy && !cands.is_empty(),
        buy,
        last_one,
        check_attr: status != NeedStatus::Buy
            && shown.iter().all(|(_, unsure)| *unsure)
            && !shown.is_empty(),
        have: shown
            .iter()
            .map(|(s, _)| HaveRef {
                id: s.id.to_string(),
                name: s.name.clone(),
                status: s.status,
                location: s.location.clone(),
                room: s.room,
                count: s.count,
                attr: s.attr.clone(),
            })
            .collect(),
    })
}

/// "What you'll need" for one task, in the template's order.
pub fn match_needs(
    needs: &[ResolvedNeed],
    inventory: &[Supply],
    vocab: &Vocabulary,
) -> Vec<NeedLine> {
    needs
        .iter()
        .filter_map(|n| match_need(n, inventory, vocab))
        .collect()
}

/// The one short clause a reminder adds when something is missing
/// (D-175): at most two things named, "you're out" when the household
/// recorded it. `None` when nothing needs buying.
pub fn missing_clause(lines: &[NeedLine], vocab: &Vocabulary) -> Option<String> {
    let missing: Vec<String> = lines
        .iter()
        .filter(|l| l.status == NeedStatus::Buy && !l.optional)
        .map(|l| {
            let p = vocab
                .get(&l.supply)
                .map(|t| t.phrase(l.attr.as_deref()))
                .unwrap_or_else(|| lower_first(&l.name));
            if l.out {
                format!("{p} (you're out)")
            } else {
                p
            }
        })
        .collect();
    match missing.len() {
        0 => None,
        1 => Some(format!("You'll need {}.", missing[0])),
        2 => Some(format!("You'll need {} and {}.", missing[0], missing[1])),
        n => Some(format!(
            "You'll need {}, {} and {} more.",
            missing[0],
            missing[1],
            n - 2
        )),
    }
}

/// After "Done": what may have been used (D-176). Offered, never applied
/// without a tap.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UseOffer {
    pub supply_id: String,
    pub name: String,
    /// `use`: take `qty` off the count; `low`: ask "running low now?".
    pub offer: UseKind,
    pub qty: u32,
    pub attr: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UseKind {
    Use,
    Low,
}

pub fn use_offers(lines: &[NeedLine]) -> Vec<UseOffer> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for l in lines {
        if !matches!(l.status, NeedStatus::Have | NeedStatus::Low) {
            continue;
        }
        let Some(h) = l.have.iter().find(|h| h.status != SupplyStatus::Out) else {
            continue;
        };
        if !seen.insert(h.id.clone()) {
            continue;
        }
        match l.kind {
            SupplyKind::Counted if h.count.is_some() => out.push(UseOffer {
                supply_id: h.id.clone(),
                name: h.name.clone(),
                offer: UseKind::Use,
                qty: l.qty.min(h.count.unwrap_or(l.qty)).max(1),
                attr: h.attr.clone().or_else(|| l.attr.clone()),
            }),
            SupplyKind::Supply if h.status == SupplyStatus::Have => out.push(UseOffer {
                supply_id: h.id.clone(),
                name: h.name.clone(),
                offer: UseKind::Low,
                qty: 1,
                attr: None,
            }),
            _ => {}
        }
    }
    out
}

// -- the shopping list -------------------------------------------------------

/// One task's need, for the shopping list.
#[derive(Clone, Debug)]
pub struct Demand {
    pub task: TaskId,
    pub title: String,
    pub due: Option<Date>,
    pub need: ResolvedNeed,
}

/// The task a shopping line is for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShoppingTask {
    pub task_id: String,
    pub title: String,
    pub due: Option<Date>,
}

/// One line of the shopping list (D-173).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShoppingLine {
    pub key: String,
    pub supply: String,
    pub name: String,
    pub kind: SupplyKind,
    pub store: StoreType,
    /// How many to buy.
    pub qty: u32,
    /// `buy`, or `low` (still have some; worth picking up).
    pub status: NeedStatus,
    pub out: bool,
    pub attr: Option<String>,
    pub part_name: Option<String>,
    pub alternates: Vec<String>,
    pub options: Vec<String>,
    pub tasks: Vec<ShoppingTask>,
}

/// Everything to buy for these tasks' needs: one line per kind and size
/// (two tasks needing silicone lubricant are one line), counted things
/// summed before they are compared with the count on hand, optional
/// needs and "check you have it" left out, sorted by store, then name.
/// A thing that is only low because the task would use the last one is
/// not listed (it was often just bought); one marked running low is.
pub fn shopping_list(
    demands: &[Demand],
    inventory: &[Supply],
    vocab: &Vocabulary,
) -> Vec<ShoppingLine> {
    let mut groups: Vec<(String, ResolvedNeed, Vec<ShoppingTask>)> = Vec::new();
    for d in demands.iter().filter(|d| !d.need.optional) {
        let Some(t) = vocab.get(&d.need.supply) else {
            continue;
        };
        let key = line_key(&t.id, d.need.attr.as_deref());
        let task = ShoppingTask {
            task_id: d.task.to_string(),
            title: d.title.clone(),
            due: d.due,
        };
        match groups.iter_mut().find(|g| g.0 == key) {
            Some(g) => {
                if t.kind == SupplyKind::Counted {
                    g.1.qty = (g.1.qty + d.need.qty).min(MAX_QTY * 4);
                } else {
                    g.1.qty = g.1.qty.max(d.need.qty);
                }
                for a in &d.need.alternates {
                    if !g.1.alternates.contains(a) {
                        g.1.alternates.push(a.clone());
                    }
                }
                if g.1.part_name.is_none() {
                    g.1.part_name = d.need.part_name.clone();
                }
                if !g.2.iter().any(|x| x.task_id == task.task_id) {
                    g.2.push(task);
                }
            }
            None => groups.push((key, d.need.clone(), vec![task])),
        }
    }
    let mut out = Vec::new();
    for (key, need, tasks) in groups {
        let Some(line) = match_need(&need, inventory, vocab) else {
            continue;
        };
        // "This uses your last one" is said on the task; on the list it
        // would show a thing just bought, so only a record the household
        // marked running low is listed.
        let marked_low = line.have.iter().any(|h| h.status == SupplyStatus::Low);
        let qty = match line.status {
            NeedStatus::Low if line.last_one && !marked_low => continue,
            NeedStatus::Buy => line.buy.max(1),
            NeedStatus::Low if line.kind == SupplyKind::Counted => need.qty,
            NeedStatus::Low => 1,
            _ => continue,
        };
        out.push(ShoppingLine {
            key,
            supply: line.supply,
            name: line.name,
            kind: line.kind,
            store: line.store,
            qty,
            status: line.status,
            out: line.out,
            attr: line.attr,
            part_name: line.part_name,
            alternates: line.alternates,
            options: line.options,
            tasks,
        });
    }
    out.sort_by(|a, b| {
        a.store
            .cmp(&b.store)
            .then(a.status.cmp(&b.status))
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

/// Whether every need on the list for these lines is bought: the test
/// for bringing back a store-trip snooze.
pub fn nothing_to_buy(lines: &[NeedLine]) -> bool {
    !lines
        .iter()
        .any(|l| l.status == NeedStatus::Buy && !l.optional)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VOCAB: &str = r#"
format = 1

[[types]]
id = "silicone-lubricant"
name = "Silicone lubricant"
kind = "supply"
store = "hardware"
synonyms = ["silicone", "silicone spray"]

[[types]]
id = "white-lithium-grease"
name = "White lithium grease"
kind = "supply"
store = "hardware"
synonyms = ["lithium grease"]

[[types]]
id = "garage-door-lubricant"
name = "Garage door lubricant"
kind = "supply"
store = "hardware"
accepts = ["white-lithium-grease", "silicone-lubricant"]

[[types]]
id = "caulk-silicone-bath"
name = "Bathroom silicone caulk"
kind = "supply"
store = "hardware"
synonyms = ["silicone caulk", "bath caulk"]

[[types]]
id = "furnace-filter"
name = "Furnace filter"
phrase = "a furnace filter"
kind = "counted"
store = "hardware"
synonyms = ["air filter", "furnace filter"]
attribute = { key = "size", label = "Size" }

[[types]]
id = "battery"
name = "Battery"
phrase = "a battery"
with_attribute = "{value} battery"
kind = "counted"
store = "grocery_pharmacy"
synonyms = ["batteries"]
attribute = { key = "size", label = "Size", values = ["9V", "AA"] }

[[types]]
id = "charcoal-filter"
name = "Range hood charcoal filter"
kind = "counted"
store = "appliance_parts"
attribute = { key = "part", label = "Part number" }

[[types]]
id = "replacement-part"
name = "Replacement part"
kind = "counted"
store = "appliance_parts"
attribute = { key = "part", label = "Part number" }

[[types]]
id = "step-ladder"
name = "Step ladder"
phrase = "a step ladder"
kind = "tool"
store = "hardware"
common = true

[[types]]
id = "caulk-gun"
name = "Caulk gun"
phrase = "a caulk gun"
kind = "tool"
store = "hardware"
"#;

    fn vocab() -> Vocabulary {
        Vocabulary::from_toml(VOCAB).unwrap()
    }

    fn supply(name: &str, types: &[&str], status: SupplyStatus) -> Supply {
        Supply {
            id: SupplyId::new(),
            name: name.into(),
            types: types.iter().map(|s| s.to_string()).collect(),
            status,
            location: Some("garage shelf".into()),
            room: None,
            count: None,
            attr: None,
        }
    }

    fn need(supply: &str) -> ResolvedNeed {
        ResolvedNeed {
            supply: supply.into(),
            qty: 1,
            optional: false,
            note: None,
            attr: None,
            alternates: vec![],
            part_name: None,
            options: vec![],
        }
    }

    fn sized(supply: &str, attr: &str, qty: u32) -> ResolvedNeed {
        ResolvedNeed {
            attr: Some(attr.into()),
            qty,
            ..need(supply)
        }
    }

    #[test]
    fn the_shipped_vocabulary_is_valid() {
        let v = Vocabulary::from_toml(include_str!("../../../supplies/types.toml")).unwrap();
        assert!(v.len() >= 60, "{}", v.len());
    }

    #[test]
    fn vocabulary_errors() {
        let bad = VOCAB.replace("accepts = [\"white-lithium-grease\"", "accepts = [\"nope\"");
        assert!(Vocabulary::from_toml(&bad).unwrap_err().contains("nope"));
        let bad = VOCAB.replace("id = \"caulk-gun\"", "id = \"step-ladder\"");
        assert!(Vocabulary::from_toml(&bad).unwrap_err().contains("twice"));
        let bad = VOCAB.replace(
            "key = \"size\", label = \"Size\" }",
            "key = \"colour\", label = \"Size\" }",
        );
        assert!(Vocabulary::from_toml(&bad).is_err());
    }

    #[test]
    fn a_product_name_suggests_its_kind() {
        let v = vocab();
        let s = v.suggest("WD-40 Specialist Silicone", 3);
        assert_eq!(s[0].supply, "silicone-lubricant");
        assert!(s.iter().any(|x| x.supply == "caulk-silicone-bath"));
        let s = v.suggest("GE silicone caulk", 3);
        assert_eq!(s[0].supply, "caulk-silicone-bath");
        let s = v.suggest("16 x 25 x 1 air filters", 3);
        assert_eq!(s[0].supply, "furnace-filter");
        assert_eq!(s[0].attr.as_deref(), Some("16x25x1"));
        let s = v.suggest("9V batteries", 3);
        assert_eq!(s[0].supply, "battery");
        assert_eq!(s[0].attr.as_deref(), Some("9V"));
        assert!(v.suggest("", 3).is_empty());
        assert!(v.suggest("banana", 3).is_empty());
    }

    #[test]
    fn sizes_compare_loosely() {
        assert_eq!(normalise_attr("16 x 25 x 1 in"), "16x25x1");
        assert_eq!(normalise_attr("16×25×1\""), "16x25x1");
        assert_eq!(normalise_attr("Z0F-C091"), "z0fc091");
        assert_eq!(normalise_attr("9V"), "9v");
        assert_eq!(
            line_key("furnace-filter", Some("16 x 25 x 1")),
            "furnace-filter|16x25x1"
        );
    }

    #[test]
    fn have_it_with_where_it_is() {
        let v = vocab();
        let inv = vec![supply(
            "WD-40 Specialist Silicone",
            &["silicone-lubricant"],
            SupplyStatus::Have,
        )];
        let l = match_need(&need("silicone-lubricant"), &inv, &v).unwrap();
        assert_eq!(l.status, NeedStatus::Have);
        assert_eq!(l.have[0].location.as_deref(), Some("garage shelf"));
        assert_eq!(l.have[0].name, "WD-40 Specialist Silicone");
    }

    #[test]
    fn low_out_and_never_recorded() {
        let v = vocab();
        let low = vec![supply("Spray", &["silicone-lubricant"], SupplyStatus::Low)];
        assert_eq!(
            match_need(&need("silicone-lubricant"), &low, &v)
                .unwrap()
                .status,
            NeedStatus::Low
        );
        let out = vec![supply("Spray", &["silicone-lubricant"], SupplyStatus::Out)];
        let l = match_need(&need("silicone-lubricant"), &out, &v).unwrap();
        assert_eq!((l.status, l.out), (NeedStatus::Buy, true));
        let l = match_need(&need("silicone-lubricant"), &[], &v).unwrap();
        assert_eq!((l.status, l.out), (NeedStatus::Buy, false));
        // A common tool not recorded: check, not buy.
        assert_eq!(
            match_need(&need("step-ladder"), &[], &v).unwrap().status,
            NeedStatus::Check
        );
        // An optional one too.
        let opt = ResolvedNeed {
            optional: true,
            ..need("caulk-gun")
        };
        assert_eq!(match_need(&opt, &[], &v).unwrap().status, NeedStatus::Check);
        // A common tool recorded as out is to buy.
        let out = vec![supply("Ladder", &["step-ladder"], SupplyStatus::Out)];
        assert_eq!(
            match_need(&need("step-ladder"), &out, &v).unwrap().status,
            NeedStatus::Buy
        );
    }

    #[test]
    fn several_things_can_meet_one_need() {
        let v = vocab();
        let inv = vec![
            supply("Old spray", &["silicone-lubricant"], SupplyStatus::Out),
            supply("Grease tube", &["white-lithium-grease"], SupplyStatus::Have),
        ];
        let l = match_need(&need("garage-door-lubricant"), &inv, &v).unwrap();
        assert_eq!(l.status, NeedStatus::Have);
        assert_eq!(l.have.len(), 1);
        assert_eq!(l.have[0].name, "Grease tube");
        // But grease does not do the job of silicone lubricant.
        let l = match_need(&need("silicone-lubricant"), &inv, &v).unwrap();
        assert_eq!(l.status, NeedStatus::Buy);
    }

    #[test]
    fn sizes_must_match() {
        let v = vocab();
        let mut f = supply("Filters", &["furnace-filter"], SupplyStatus::Have);
        f.attr = Some("16x25x1".into());
        f.count = Some(3);
        let l = match_need(&sized("furnace-filter", "20x25x1", 1), &[f.clone()], &v).unwrap();
        assert_eq!(l.status, NeedStatus::Buy);
        assert_eq!(l.name, "Furnace filter 20x25x1");
        let l = match_need(&sized("furnace-filter", "16 x 25 x 1", 1), &[f.clone()], &v).unwrap();
        assert_eq!(l.status, NeedStatus::Have);
        assert!(!l.check_attr);
        // Size not known on the thing: any filter will do, shown with its size.
        let l = match_need(&need("furnace-filter"), &[f.clone()], &v).unwrap();
        assert_eq!(l.status, NeedStatus::Have);
        // Size not recorded on the filters: a possible match, flagged.
        f.attr = None;
        let l = match_need(&sized("furnace-filter", "20x25x1", 1), &[f], &v).unwrap();
        assert_eq!(l.status, NeedStatus::Have);
        assert!(l.check_attr);
    }

    #[test]
    fn counts_decide_counted_things() {
        let v = vocab();
        let mut f = supply("Filters", &["furnace-filter"], SupplyStatus::Have);
        f.attr = Some("16x25x1".into());
        f.count = Some(1);
        let l = match_need(&sized("furnace-filter", "16x25x1", 1), &[f.clone()], &v).unwrap();
        assert_eq!((l.status, l.last_one), (NeedStatus::Low, true));
        let l = match_need(&sized("furnace-filter", "16x25x1", 3), &[f.clone()], &v).unwrap();
        assert_eq!((l.status, l.buy, l.out), (NeedStatus::Buy, 2, true));
        let mut g = f.clone();
        g.id = SupplyId::new();
        g.count = Some(2);
        let l = match_need(&sized("furnace-filter", "16x25x1", 3), &[f.clone(), g], &v).unwrap();
        assert_eq!(l.status, NeedStatus::Low);
        f.count = Some(0);
        f.status = SupplyStatus::Out;
        let l = match_need(&sized("furnace-filter", "16x25x1", 1), &[f], &v).unwrap();
        assert_eq!((l.status, l.buy), (NeedStatus::Buy, 1));
    }

    #[test]
    fn sizes_come_from_the_thing_and_parts_from_the_library() {
        let v = vocab();
        let needs = vec![
            Need {
                supply: "furnace-filter".into(),
                qty: 1,
                optional: false,
                note: None,
                size_from: Some("filter_size".into()),
                size: None,
            },
            Need {
                supply: "charcoal-filter".into(),
                qty: 1,
                optional: false,
                note: None,
                size_from: None,
                size: None,
            },
        ];
        let field = |k: &str| (k == "filter_size").then(|| "16x25x1".to_string());
        let hints = vec![PartHint {
            name: "Charcoal filter kit".into(),
            part: Some("CFK5".into()),
            size: None,
            alternates: vec!["CFK5-B".into()],
        }];
        let r = resolve_needs(&needs, &field, &hints, &v);
        assert_eq!(r[0].attr.as_deref(), Some("16x25x1"));
        assert_eq!(r[1].attr.as_deref(), Some("CFK5"));
        assert_eq!(r[1].part_name.as_deref(), Some("Charcoal filter kit"));
        assert_eq!(r[1].alternates, vec!["CFK5-B".to_string()]);
        // A part for a task with no need that takes one: a replacement part.
        let grease = vec![PartHint {
            name: "Grease filter".into(),
            part: Some("GF1".into()),
            size: None,
            alternates: vec![],
        }];
        let r2 = resolve_needs(&needs[..1], &field, &grease, &v);
        assert_eq!(r2[1].supply, "replacement-part");
        assert_eq!(r2[1].attr.as_deref(), Some("GF1"));
        // Three charcoal filters for three hood widths: no guess.
        let three: Vec<PartHint> = ["A1", "B2", "C3"]
            .iter()
            .map(|p| PartHint {
                name: format!("Filter {p}"),
                part: Some(p.to_string()),
                size: None,
                alternates: vec![],
            })
            .collect();
        let r3 = resolve_needs(&needs[1..], &field, &three, &v);
        assert_eq!(r3.len(), 1);
        assert_eq!(r3[0].attr, None);
        assert_eq!(r3[0].options.len(), 3);
        let mut b2 = supply("Spare", &["charcoal-filter"], SupplyStatus::Have);
        b2.attr = Some("b2".into());
        assert_eq!(
            match_need(&r3[0], &[b2.clone()], &v).unwrap().status,
            NeedStatus::Have
        );
        b2.attr = Some("Z9".into());
        assert_eq!(
            match_need(&r3[0], &[b2], &v).unwrap().status,
            NeedStatus::Buy
        );
        // An alternate part number counts as the same part.
        let mut have = supply("Spare kit", &["charcoal-filter"], SupplyStatus::Have);
        have.attr = Some("cfk5-b".into());
        have.count = Some(2);
        assert_eq!(
            match_need(&r[1], &[have], &v).unwrap().status,
            NeedStatus::Have
        );
    }

    #[test]
    fn the_shopping_list_dedupes_and_sums() {
        let v = vocab();
        let t1 = TaskId::new();
        let t2 = TaskId::new();
        let demands = vec![
            Demand {
                task: t1,
                title: "Lubricate windows".into(),
                due: None,
                need: need("silicone-lubricant"),
            },
            Demand {
                task: t2,
                title: "Lubricate garage door".into(),
                due: None,
                need: need("silicone-lubricant"),
            },
            Demand {
                task: t1,
                title: "Furnace filter".into(),
                due: None,
                need: sized("furnace-filter", "16x25x1", 1),
            },
            Demand {
                task: t2,
                title: "Furnace filter 2".into(),
                due: None,
                need: sized("furnace-filter", "16 x 25 x 1", 1),
            },
            Demand {
                task: t2,
                title: "Smoke alarm".into(),
                due: None,
                need: sized("battery", "9V", 2),
            },
            Demand {
                task: t2,
                title: "Ladder".into(),
                due: None,
                need: need("step-ladder"),
            },
            Demand {
                task: t2,
                title: "Optional".into(),
                due: None,
                need: ResolvedNeed {
                    optional: true,
                    ..need("caulk-gun")
                },
            },
        ];
        let mut f = supply("Filters", &["furnace-filter"], SupplyStatus::Have);
        f.attr = Some("16x25x1".into());
        f.count = Some(1);
        let list = shopping_list(&demands, &[f], &v);
        let names: Vec<(&str, u32)> = list.iter().map(|l| (l.name.as_str(), l.qty)).collect();
        assert_eq!(
            names,
            vec![
                ("Furnace filter 16x25x1", 1),
                ("Silicone lubricant", 1),
                ("9V battery", 2),
            ]
        );
        assert_eq!(list[1].tasks.len(), 2);
        assert_eq!(list[2].store, StoreType::GroceryPharmacy);
    }

    #[test]
    fn the_reminder_clause_is_short() {
        let v = vocab();
        let out = vec![supply("Spray", &["silicone-lubricant"], SupplyStatus::Out)];
        let lines = match_needs(&[need("silicone-lubricant")], &out, &v);
        assert_eq!(
            missing_clause(&lines, &v).as_deref(),
            Some("You'll need silicone lubricant (you're out).")
        );
        let lines = match_needs(
            &[
                need("silicone-lubricant"),
                need("caulk-gun"),
                sized("battery", "9V", 1),
                need("step-ladder"),
            ],
            &[],
            &v,
        );
        assert_eq!(
            missing_clause(&lines, &v).as_deref(),
            Some("You'll need silicone lubricant, a caulk gun and 1 more.")
        );
        assert_eq!(
            missing_clause(&match_needs(&[need("step-ladder")], &[], &v), &v),
            None
        );
    }

    #[test]
    fn offers_after_done() {
        let v = vocab();
        let mut f = supply("Filters", &["furnace-filter"], SupplyStatus::Have);
        f.attr = Some("16x25x1".into());
        f.count = Some(3);
        let s = supply("Spray", &["silicone-lubricant"], SupplyStatus::Have);
        let lines = match_needs(
            &[
                sized("furnace-filter", "16x25x1", 1),
                need("silicone-lubricant"),
            ],
            &[f.clone(), s],
            &v,
        );
        let offers = use_offers(&lines);
        assert_eq!(offers.len(), 2);
        assert_eq!((offers[0].offer, offers[0].qty), (UseKind::Use, 1));
        assert_eq!(offers[1].offer, UseKind::Low);
        f.use_up(3);
        assert_eq!((f.count, f.status), (Some(0), SupplyStatus::Out));
        f.restock(2, true);
        assert_eq!((f.count, f.status), (Some(2), SupplyStatus::Have));
    }

    #[test]
    fn needs_validate() {
        let v = vocab();
        let mut n = Need {
            supply: "silicone-lubricant".into(),
            qty: 1,
            optional: false,
            note: None,
            size_from: None,
            size: None,
        };
        assert!(n.validate(&v).is_ok());
        n.size = Some("x".into());
        assert!(n.validate(&v).is_err());
        n.size = None;
        n.qty = 2;
        assert!(n.validate(&v).unwrap_err().contains("counted"));
        n.supply = "nope".into();
        assert!(n.validate(&v).unwrap_err().contains("unknown"));
    }
}
