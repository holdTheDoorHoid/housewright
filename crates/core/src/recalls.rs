//! US product recall checks, on the device (D-27, Phase 9).
//!
//! The device downloads the public recall list from the US Consumer Product
//! Safety Commission (CPSC Recalls API, public domain) by date range only,
//! keeps a compact copy, and compares it with the household's things here.
//! **Nothing about the household is ever sent**: the only request is
//! [`cpsc_url`], which carries two dates and the format.
//!
//! Matching is conservative (a wrong "your heater is recalled" is worse
//! than a missed long shot) and always shows its evidence:
//! - *model*: the thing's model number, written without spaces or dashes,
//!   is named in the recall (product name, model field, title or
//!   description). Unless the brand also matches, the model must be at
//!   least 6 characters.
//! - *model series*: the recall names a series the model starts with
//!   ("FTVN series" and a model "FTVN199"), and the brand matches.
//! - *brand and kind*: the brand matches and the recall is about the same
//!   kind of thing (a "Space heater" and "DREO Space Heaters"). Shown as
//!   "worth a look: check the model numbers in the recall".
//!
//! Pure apart from parsing: no clock, no storage, no network.

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::ids::ItemId;
use crate::model::Item;

pub use housewright_recalls::{
    CPSC_ENDPOINT, INITIAL_YEARS, OVERLAP_DAYS, PAUSE_MS, Recall, WINDOW_DAYS, Window, check,
    cpsc_url, feed, parse_cpsc, windows,
};

/// Uppercase letters and digits only: "dr-hsh015" -> "DRHSH015".
pub fn normalise(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Words as written (split on spaces and punctuation that never sits
/// inside a model number), each with its normalised form.
fn words(s: &str) -> Vec<(String, String)> {
    s.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                ',' | ';' | ':' | '(' | ')' | '[' | ']' | '"' | '“' | '”' | '‘' | '’' | '!' | '?'
            )
    })
    .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string())
    .filter(|w| !w.is_empty())
    .map(|w| {
        let n = normalise(&w);
        (w, n)
    })
    .filter(|(_, n)| !n.is_empty())
    .collect()
}

fn has_digit(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_digit())
}

fn singular(w: &str) -> String {
    let w = w.to_ascii_uppercase();
    if let Some(s) = w.strip_suffix("IES") {
        return format!("{s}Y");
    }
    if w.ends_with("SS") {
        return w;
    }
    w.strip_suffix('S').map(str::to_string).unwrap_or(w)
}

/// Words that say nothing about the kind of product.
const GENERIC: &[&str] = &[
    "THE",
    "AND",
    "FOR",
    "WITH",
    "SET",
    "KIT",
    "UNIT",
    "UNITS",
    "MODEL",
    "PRODUCT",
    "SYSTEM",
    "ELECTRIC",
    "PORTABLE",
    "OLD",
    "NEW",
    "MAIN",
    "SMALL",
    "LARGE",
    "BIG",
    "HOME",
    "HOUSE",
    "KITCHEN",
    "BASEMENT",
    "GARAGE",
    "BATHROOM",
    "OUTSIDE",
    "INSIDE",
    "UPSTAIRS",
    "DOWNSTAIRS",
    "WATER",
    "GAS",
    "BATTERY",
    "POWER",
    "LIGHT",
];

/// The strength of a match.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchLevel {
    /// The model number is named in the recall.
    Model,
    /// The recall names a model series the model starts with.
    ModelSeries,
    /// Same brand and the same kind of thing: worth a look.
    BrandAndKind,
}

/// A recall that may apply to one thing, with why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecallMatch {
    pub item: ItemId,
    pub number: String,
    pub level: MatchLevel,
    /// Plain sentences: what was found where.
    pub evidence: Vec<String>,
}

/// A short quote around `needle` (a normalised token) in `hay`.
fn quote(hay: &str, needle_words: usize, at: usize) -> String {
    let ws: Vec<&str> = hay.split_whitespace().collect();
    let from = at.saturating_sub(5);
    let to = (at + needle_words + 5).min(ws.len());
    let mut q = ws[from..to].join(" ");
    if from > 0 {
        q = format!("…{q}");
    }
    if to < ws.len() {
        q.push('…');
    }
    q
}

/// Where in the recall the brand appears, if it does.
fn brand_found(make: &str, r: &Recall) -> Option<String> {
    let mw: Vec<String> = words(make).into_iter().map(|(_, n)| n).collect();
    if mw.is_empty() {
        return None;
    }
    let mut keys = vec![mw.clone()];
    if mw.len() > 1 && mw[0].len() >= 3 && !GENERIC.contains(&mw[0].as_str()) {
        keys.push(vec![mw[0].clone()]);
    }
    let title_brand = r.title.find(" Recall").map(|i| &r.title[..i]).unwrap_or("");
    let places: Vec<(&str, &str)> = [("the recall's title", title_brand)]
        .into_iter()
        .chain(r.products.iter().map(|p| ("the product name", p.as_str())))
        .chain(
            r.companies
                .iter()
                .map(|c| ("the company named", c.as_str())),
        )
        .collect();
    for (where_, text) in places {
        let tw: Vec<String> = words(text).into_iter().map(|(_, n)| n).collect();
        for k in &keys {
            if !k.is_empty() && tw.windows(k.len()).any(|w| w == k.as_slice()) {
                return Some(format!("The brand “{}” is in {where_}.", make.trim()));
            }
        }
    }
    None
}

/// Every place the recall's words appear, for model look-ups.
fn texts(r: &Recall) -> Vec<(&'static str, &str)> {
    let mut v: Vec<(&'static str, &str)> = Vec::new();
    for m in &r.models {
        v.push(("the recall's model list", m));
    }
    for p in &r.products {
        v.push(("the product name", p));
    }
    v.push(("the recall's title", &r.title));
    v.push(("the recall's description", &r.description));
    v
}

fn model_found(model: &str, r: &Recall, need: usize) -> Option<(MatchLevel, String)> {
    let m = normalise(model);
    if m.len() < need || !has_digit(&m) {
        return None;
    }
    // Exact: the model, as one to three adjacent words ("S1 Pro").
    for (where_, t) in texts(r) {
        let ws = words(t);
        for n in 1..=3 {
            for (i, w) in ws.windows(n).enumerate() {
                let joined: String = w.iter().map(|(_, x)| x.as_str()).collect();
                if joined == m {
                    let original = w
                        .iter()
                        .map(|(o, _)| o.as_str())
                        .collect::<Vec<_>>()
                        .join(" ");
                    let q = if where_ == "the recall's description" {
                        format!(": “{}”", quote(t, n, word_index(t, i)))
                    } else {
                        String::new()
                    };
                    return Some((
                        MatchLevel::Model,
                        format!(
                            "Your model “{}” is named in {where_} as “{original}”{q}.",
                            model.trim()
                        ),
                    ));
                }
            }
        }
    }
    None
}

/// The index in `t.split_whitespace()` of the `i`th word from [`words`]
/// (close enough for a quote).
fn word_index(t: &str, i: usize) -> usize {
    let mut seen = 0;
    for (k, raw) in t.split_whitespace().enumerate() {
        let n = words(raw).len();
        if seen + n > i {
            return k;
        }
        seen += n;
    }
    0
}

fn series_found(model: &str, r: &Recall) -> Option<String> {
    let m = normalise(model);
    if m.len() < 5 {
        return None;
    }
    for (where_, t) in texts(r) {
        for (orig, n) in words(t) {
            // A series is written in capitals or carries a digit, so an
            // ordinary word ("Space") is never taken for one.
            let looks_like_code =
                has_digit(&n) || (orig.chars().all(|c| !c.is_ascii_lowercase()) && n.len() >= 3);
            if n.len() >= 3
                && n.len() < m.len()
                && m.starts_with(&n)
                && looks_like_code
                && orig.chars().any(|c| c.is_ascii_alphabetic())
                && n.len() * 2 >= m.len().min(12)
            {
                return Some(format!(
                    "Your model “{}” starts with “{orig}”, which {where_} names.",
                    model.trim()
                ));
            }
        }
    }
    None
}

/// The kind words of a thing: its name and template ("space heater").
fn kind_phrases(i: &Item) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for src in [Some(i.name.as_str()), i.template.as_deref()] {
        let Some(s) = src else { continue };
        let s = s.replace(['-', '_'], " ");
        let ws: Vec<String> = words(&s)
            .into_iter()
            .map(|(_, n)| singular(&n))
            .filter(|w| w.len() >= 4 && !GENERIC.contains(&w.as_str()) && !has_digit(w))
            .collect();
        // The whole phrase, then its endings ("bedroom space heater" ->
        // "space heater" -> "heater"): the kind of thing is usually the
        // last words of a name, and the brand must match as well.
        for k in 0..ws.len() {
            let tail = ws[k..].to_vec();
            if !out.contains(&tail) {
                out.push(tail);
            }
        }
    }
    out
}

fn kind_found(i: &Item, r: &Recall) -> Option<String> {
    let phrases = kind_phrases(i);
    for (where_, t) in r
        .products
        .iter()
        .map(|p| ("the product name", p.as_str()))
        .chain(r.types.iter().map(|p| ("the product type", p.as_str())))
        .chain([("the recall's title", r.title.as_str())])
    {
        let tw: Vec<String> = words(t).into_iter().map(|(_, n)| singular(&n)).collect();
        for p in &phrases {
            if tw.windows(p.len()).any(|w| w == p.as_slice()) {
                return Some(format!(
                    "It is about the same kind of thing: “{}” in {where_}.",
                    p.join(" ").to_lowercase()
                ));
            }
        }
    }
    None
}

/// Compare one thing with one recall.
pub fn match_one(i: &Item, r: &Recall) -> Option<RecallMatch> {
    let brand = i.make.as_deref().and_then(|m| brand_found(m, r));
    let model = i.model.as_deref();
    let mut evidence = Vec::new();
    let level = if let Some((lvl, e)) =
        model.and_then(|m| model_found(m, r, if brand.is_some() { 4 } else { 6 }))
    {
        evidence.push(e);
        lvl
    } else if let (Some(_), Some(e)) = (&brand, model.and_then(|m| series_found(m, r))) {
        evidence.push(e);
        MatchLevel::ModelSeries
    } else if let (Some(_), Some(e)) = (&brand, kind_found(i, r)) {
        evidence.push(e);
        if let Some(m) = model.filter(|m| !m.trim().is_empty()) {
            evidence.push(format!(
                "Your model “{}” is not named, so check the model numbers on the recall page.",
                m.trim()
            ));
        }
        MatchLevel::BrandAndKind
    } else {
        return None;
    };
    if let Some(b) = brand {
        evidence.insert(0, b);
    } else if let Some(m) = i.make.as_deref().filter(|m| !m.trim().is_empty()) {
        evidence.push(format!(
            "The brand “{}” is not named in the recall.",
            m.trim()
        ));
    }
    Some(RecallMatch {
        item: i.id,
        number: r.number.clone(),
        level,
        evidence,
    })
}

/// Every match between these things and these recalls, strongest first,
/// leaving out the ones the household has said are not theirs. A thing
/// with neither a make nor a model is never matched.
pub fn matches(
    items: &[Item],
    recalls: &[Recall],
    dismissed: &BTreeSet<(ItemId, String)>,
) -> Vec<RecallMatch> {
    let mut out = Vec::new();
    for i in items {
        let has_make = i.make.as_deref().is_some_and(|m| !m.trim().is_empty());
        let has_model = i.model.as_deref().is_some_and(|m| !m.trim().is_empty());
        if !has_make && !has_model {
            continue;
        }
        for r in recalls {
            if dismissed.contains(&(i.id, r.number.clone())) {
                continue;
            }
            if let Some(m) = match_one(i, r) {
                out.push(m);
            }
        }
    }
    let dates: BTreeMap<&str, Date> = recalls
        .iter()
        .map(|r| (r.number.as_str(), r.date))
        .collect();
    out.sort_by(|a, b| {
        a.level.cmp(&b.level).then(
            dates
                .get(b.number.as_str())
                .cmp(&dates.get(a.number.as_str())),
        )
    });
    out
}

/// How a match reaches the household (D-153, Owner).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// The recall names the thing's model, or a series its model belongs
    /// to (with the brand matching): one notification, once, and a card.
    Alert,
    /// The thing has no model recorded and the recall is about the same
    /// brand and kind of thing: a quiet card in the app (no notification),
    /// with a prompt to add the model.
    Quiet,
}

fn has_model(i: &Item) -> bool {
    i.model.as_deref().is_some_and(|m| !m.trim().is_empty())
}

/// The tier of a match, or `None` when it should not be shown at all: a
/// thing whose model is recorded and not named in the recall is not
/// matched on brand and kind alone (no "maybe" noise).
pub fn tier(i: &Item, m: &RecallMatch) -> Option<Tier> {
    match m.level {
        MatchLevel::Model | MatchLevel::ModelSeries => Some(Tier::Alert),
        MatchLevel::BrandAndKind if has_model(i) => None,
        MatchLevel::BrandAndKind => Some(Tier::Quiet),
    }
}

/// Whether a thing would be matched more precisely with its model: it has
/// a brand but no model (the "add the model" prompt).
pub fn wants_model(i: &Item) -> bool {
    i.make.as_deref().is_some_and(|m| !m.trim().is_empty()) && !has_model(i)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalising() {
        assert_eq!(normalise("dr-hsh015"), "DRHSH015");
        assert_eq!(singular("Heaters"), "HEATER");
        assert_eq!(singular("Batteries"), "BATTERY");
        assert_eq!(singular("Glass"), "GLASS");
    }
}
