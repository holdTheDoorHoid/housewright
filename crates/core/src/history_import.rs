//! Bringing old records in (feature review 2026-11-29: the DIY veteran's
//! notebook, the inspector's "back-fill past work", the self-hoster's
//! spreadsheet). D-318.
//!
//! A spreadsheet saved as CSV, one row per job done: a date, what was done,
//! and optionally the thing, a cost and notes. Each row becomes one of:
//!
//! - a **completion** of a matching task on that date (so "Replace the
//!   furnace filter, 2026-03-14" counts as the last time it was done, if it
//!   is later than what is already recorded);
//! - a **dated note** on the thing, when no task matches ("Replaced the well
//!   pressure tank");
//! - a **dated note** on the house, when no thing is named or found.
//!
//! Nothing is lost, nothing is guessed silently: [`plan`] says what each row
//! will become, the person sees that, and only then [`apply`] writes it.
//! Importing the same file twice records nothing twice. Completions stay
//! append-only.

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::Serialize;

use crate::Result;
use crate::costs::parse_amount;
use crate::ids::*;
use crate::model::*;
use crate::store::Store;

/// The most rows one import takes; a larger file is refused, not cut.
pub const MAX_ROWS: usize = 5000;
/// The most text one import takes (about a decade of a busy notebook).
pub const MAX_BYTES: usize = 2 * 1024 * 1024;

/// Read CSV (RFC 4180): commas or semicolons, quoted fields with "" for a
/// quote, CRLF or LF. Returns rows of fields; blank rows are dropped.
pub fn parse_csv(text: &str) -> std::result::Result<Vec<Vec<String>>, String> {
    if text.len() > MAX_BYTES {
        return Err(format!(
            "the file is larger than {} MB: split it into a few files",
            MAX_BYTES / (1024 * 1024)
        ));
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // A spreadsheet in a comma-decimal country saves with semicolons.
    let first = text.lines().next().unwrap_or("");
    let sep = if first.matches(';').count() > first.matches(',').count() {
        ';'
    } else {
        ','
    };
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                c => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => quoted = true,
            c if c == sep => row.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                if row.iter().any(|f| !f.trim().is_empty()) {
                    rows.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                }
                if rows.len() > MAX_ROWS + 1 {
                    return Err(format!(
                        "more than {MAX_ROWS} rows: split it into a few files"
                    ));
                }
            }
            c => field.push(c),
        }
    }
    if quoted {
        return Err("a quote is never closed: check the file was saved as CSV".into());
    }
    row.push(field);
    if row.iter().any(|f| !f.trim().is_empty()) {
        rows.push(row);
    }
    Ok(rows)
}

/// Which column holds what, from the header row's words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Columns {
    pub date: Option<usize>,
    pub what: Option<usize>,
    pub thing: Option<usize>,
    pub cost: Option<usize>,
    /// Every other column with a header, kept in the note ("Vendor: ...").
    pub extra: Vec<(usize, String)>,
}

fn norm(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ')
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn columns(header: &[String]) -> Columns {
    let mut c = Columns::default();
    for (i, h) in header.iter().enumerate() {
        let n = norm(h);
        let pick = |slot: &mut Option<usize>, words: &[&str]| {
            if slot.is_none() && words.iter().any(|w| n == *w) {
                *slot = Some(i);
                true
            } else {
                false
            }
        };
        if pick(
            &mut c.date,
            &["date", "when", "done", "done on", "date done", "day"],
        ) || pick(
            &mut c.what,
            &[
                "what",
                "task",
                "job",
                "work",
                "work done",
                "description",
                "done what",
                "maintenance",
            ],
        ) || pick(
            &mut c.thing,
            &[
                "thing",
                "item",
                "appliance",
                "system",
                "equipment",
                "where",
                "location",
            ],
        ) || pick(
            &mut c.cost,
            &["cost", "price", "amount", "total", "paid", "spent"],
        ) {
            continue;
        }
        if !n.is_empty() {
            c.extra.push((i, h.trim().to_string()));
        }
    }
    c
}

/// A date as people write it in a notebook or spreadsheet: 2026-03-14,
/// 3/14/2026 (US order), 3/14/26, 2026-03, March 2026, 2026. A date with
/// only a month or year is taken as the first of it, and the note keeps
/// what was written.
pub fn parse_date(s: &str) -> Option<Date> {
    let s = s.trim();
    let num = |t: &str| t.trim().parse::<i32>().ok();
    let year = |y: i32| {
        if y < 100 {
            if y < 70 { 2000 + y } else { 1900 + y }
        } else {
            y
        }
    };
    let mk = |y: i32, m: i32, d: i32| -> Option<Date> {
        Date::new(
            i16::try_from(y).ok()?,
            i8::try_from(m).ok()?,
            i8::try_from(d).ok()?,
        )
        .ok()
    };
    // ISO, possibly with a time after it.
    let iso = s.split(['T', ' ']).next().unwrap_or(s);
    let p: Vec<&str> = iso.split('-').collect();
    if p.len() == 3 && p[0].len() == 4 {
        return mk(num(p[0])?, num(p[1])?, num(p[2])?);
    }
    if p.len() == 2 && p[0].len() == 4 {
        return mk(num(p[0])?, num(p[1])?, 1);
    }
    let p: Vec<&str> = s.split(['/', '.']).collect();
    if p.len() == 3 {
        // US order: month/day/year (Housewright is US first, D-06).
        return mk(year(num(p[2])?), num(p[0])?, num(p[1])?);
    }
    if p.len() == 2 {
        return mk(year(num(p[1])?), num(p[0])?, 1);
    }
    if s.len() == 4
        && let Some(y) = num(s)
    {
        return mk(y, 1, 1);
    }
    // "March 2026", "Mar 14, 2026", "14 March 2026".
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let words: Vec<String> = s
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let month = words
        .iter()
        .find_map(|w| MONTHS.iter().position(|m| w.starts_with(m)))?;
    let nums: Vec<i32> = words.iter().filter_map(|w| num(w)).collect();
    let y = *nums.iter().find(|n| **n > 31)?;
    let d = nums
        .iter()
        .find(|n| **n >= 1 && **n <= 31)
        .copied()
        .unwrap_or(1);
    mk(y, month as i32 + 1, d)
}

/// What one row will become.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    /// Recorded as done on that date.
    Completion { task: TaskId, task_title: String },
    /// A dated note on the thing.
    NoteOnThing { item: ItemId, thing_name: String },
    /// A dated note on the house.
    NoteOnHouse,
    /// The same row was imported before.
    AlreadyRecorded,
    /// Left out, with the reason in plain words.
    Skipped { reason: String },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlannedRow {
    /// The row's line in the file (the header is line 1).
    pub line: usize,
    pub date: Option<Date>,
    pub date_text: String,
    pub what: String,
    pub thing: Option<String>,
    pub cost_minor: Option<i64>,
    /// The other columns, as "Header: value".
    pub notes: Vec<String>,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Plan {
    pub columns: Columns,
    pub rows: Vec<PlannedRow>,
}

impl Plan {
    pub fn count(&self, f: impl Fn(&Outcome) -> bool) -> usize {
        self.rows.iter().filter(|r| f(&r.outcome)).count()
    }
}

/// Words of a title, for a forgiving match ("replace furnace filter" =
/// "Replace the furnace filter").
fn words(s: &str) -> Vec<String> {
    const SMALL: [&str; 8] = ["the", "a", "an", "of", "and", "on", "in", "to"];
    norm(s)
        .split(' ')
        .filter(|w| !w.is_empty() && !SMALL.contains(w))
        .map(str::to_string)
        .collect()
}

fn same_words(a: &str, b: &str) -> bool {
    let (a, b) = (words(a), words(b));
    !a.is_empty() && a == b
}

/// Noon on that day in the property's time zone: a completion or note dated
/// by a day, not a moment.
pub fn noon(d: Date, tz: &TimeZone) -> Timestamp {
    tz.to_timestamp(d.at(12, 0, 0, 0))
        .unwrap_or(Timestamp::UNIX_EPOCH)
}

fn note_text(r: &PlannedRow) -> String {
    let mut parts = vec![r.what.trim().trim_end_matches('.').to_string()];
    parts.extend(r.notes.iter().cloned());
    if let Some(c) = r.cost_minor {
        parts.push(format!("Cost {}.{:02}", c / 100, c % 100));
    }
    let mut t = parts
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(". ");
    t.push_str(&format!(
        " (done {}; brought in from old records)",
        r.date_text.trim()
    ));
    t
}

/// Work out what each row will become, without writing anything.
pub fn plan(store: &Store, property: PropertyId, csv: &str) -> Result<Plan> {
    let rows = parse_csv(csv).map_err(crate::error::Error::Invalid)?;
    let Some((header, body)) = rows.split_first() else {
        return Err(crate::error::Error::Invalid("the file is empty".into()));
    };
    let cols = columns(header);
    if cols.date.is_none() || cols.what.is_none() {
        return Err(crate::error::Error::Invalid(
            "the first row must name the columns, with at least a date column (Date, When) and one for what was done (What, Task, Job, Description)".into(),
        ));
    }
    let items: Vec<Item> = store
        .list::<Item>()?
        .into_iter()
        .filter(|i| i.property == property)
        .collect();
    let tasks: Vec<Task> = store
        .list::<Task>()?
        .into_iter()
        .filter(|t| t.property == property)
        .collect();
    let tz = crate::repo::zone_or_utc(
        &store
            .get::<Property>(&property.to_string())?
            .map(|p| p.time_zone)
            .unwrap_or_default(),
    );
    let notes: Vec<Note> = store.list::<Note>()?;
    let mut done_on: BTreeMap<TaskId, Vec<Date>> = BTreeMap::new();
    for t in &tasks {
        let days = store
            .effective_completions(t.id)?
            .iter()
            .map(|c| crate::schedule::civil_date(c.at, &tz))
            .collect();
        done_on.insert(t.id, days);
    }
    let cell = |r: &[String], i: Option<usize>| -> String {
        i.and_then(|i| r.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    let mut out = Vec::new();
    for (k, r) in body.iter().enumerate() {
        let line = k + 2;
        let date_text = cell(r, cols.date);
        let what = cell(r, cols.what);
        let thing_text = cell(r, cols.thing);
        let cost_text = cell(r, cols.cost);
        let extra: Vec<String> = cols
            .extra
            .iter()
            .filter_map(|(i, h)| {
                let v = r.get(*i)?.trim();
                (!v.is_empty()).then(|| format!("{h}: {v}"))
            })
            .collect();
        let mut row = PlannedRow {
            line,
            date: parse_date(&date_text),
            date_text: date_text.clone(),
            what: what.clone(),
            thing: (!thing_text.is_empty()).then(|| thing_text.clone()),
            cost_minor: (!cost_text.is_empty())
                .then(|| parse_amount(&cost_text))
                .flatten(),
            notes: extra,
            outcome: Outcome::NoteOnHouse,
        };
        let skip = |reason: &str| Outcome::Skipped {
            reason: reason.to_string(),
        };
        row.outcome = if what.is_empty() {
            skip("nothing says what was done")
        } else if row.date.is_none() {
            skip("the date could not be read (write it like 2026-03-14 or 3/14/2026)")
        } else if !cost_text.is_empty() && row.cost_minor.is_none() {
            skip("the cost could not be read (write it like 120 or 120.50)")
        } else {
            let date = row.date.expect("checked");
            let item = (!thing_text.is_empty())
                .then(|| {
                    items
                        .iter()
                        .find(|i| norm(&i.name) == norm(&thing_text))
                        .or_else(|| items.iter().find(|i| same_words(&i.name, &thing_text)))
                })
                .flatten();
            // A task: the thing's own first, then any of the property's.
            let task = tasks
                .iter()
                .filter(|t| item.is_none() || t.item == item.map(|i| i.id))
                .find(|t| same_words(&t.title, &what));
            match (task, item) {
                (Some(t), _) => {
                    if done_on.get(&t.id).is_some_and(|d| d.contains(&date)) {
                        Outcome::AlreadyRecorded
                    } else {
                        Outcome::Completion {
                            task: t.id,
                            task_title: t.title.clone(),
                        }
                    }
                }
                (None, Some(i)) => Outcome::NoteOnThing {
                    item: i.id,
                    thing_name: i.name.clone(),
                },
                (None, None) => Outcome::NoteOnHouse,
            }
        };
        // A note already brought in from the same row.
        if matches!(
            row.outcome,
            Outcome::NoteOnThing { .. } | Outcome::NoteOnHouse
        ) {
            let text = note_text(&row);
            if notes.iter().any(|n| n.text.value == text) {
                row.outcome = Outcome::AlreadyRecorded;
            }
        }
        out.push(row);
    }
    // The same task on the same day twice in one file: once.
    let mut seen: Vec<(TaskId, Date)> = Vec::new();
    for r in &mut out {
        if let (Outcome::Completion { task, .. }, Some(d)) = (&r.outcome, r.date) {
            if seen.contains(&(*task, d)) {
                r.outcome = Outcome::AlreadyRecorded;
            } else {
                seen.push((*task, d));
            }
        }
    }
    Ok(Plan {
        columns: cols,
        rows: out,
    })
}

/// What was written.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Applied {
    pub completions: usize,
    pub notes: usize,
    pub already: usize,
    pub skipped: usize,
}

/// Write the plan: completions dated at noon on their day, with the cost
/// and notes; dated notes for the rest. Run in one batch by the caller.
pub fn apply(
    store: &mut Store,
    property: PropertyId,
    plan: &Plan,
    currency: &str,
) -> Result<Applied> {
    let tz = crate::repo::zone_or_utc(
        &store
            .get::<Property>(&property.to_string())?
            .map(|p| p.time_zone)
            .unwrap_or_default(),
    );
    let me = store.author()?;
    let mut a = Applied::default();
    for r in &plan.rows {
        let Some(date) = r.date else {
            a.skipped += 1;
            continue;
        };
        match &r.outcome {
            Outcome::Completion { task, .. } => {
                let mut note: Vec<String> = r.notes.clone();
                note.push("Brought in from old records".into());
                let c = Completion {
                    id: CompletionId::new(),
                    task: *task,
                    by: me,
                    at: noon(date, &tz),
                    notes: Some(Flagged::normal(note.join(". "))),
                    cost: r.cost_minor.map(|minor| Money {
                        minor,
                        currency: currency.to_string(),
                    }),
                    values: Default::default(),
                    contractor: None,
                    attachments: vec![],
                    voids: None,
                    done_by: None,
                    via_link: None,
                };
                store.append(&c)?;
                a.completions += 1;
            }
            Outcome::NoteOnThing { item, .. } => {
                store.append(&Note {
                    id: NoteId::new(),
                    about: EntityRef {
                        kind: EntityKind::Item,
                        id: item.to_string(),
                    },
                    by: me,
                    at: noon(date, &tz),
                    text: Flagged::normal(note_text(r)),
                })?;
                a.notes += 1;
            }
            Outcome::NoteOnHouse => {
                store.append(&Note {
                    id: NoteId::new(),
                    about: EntityRef {
                        kind: EntityKind::Property,
                        id: property.to_string(),
                    },
                    by: me,
                    at: noon(date, &tz),
                    text: Flagged::normal(note_text(r)),
                })?;
                a.notes += 1;
            }
            Outcome::AlreadyRecorded => a.already += 1,
            Outcome::Skipped { .. } => a.skipped += 1,
        }
    }
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn reads_csv_as_spreadsheets_save_it() {
        let rows = parse_csv(
            "\u{feff}Date,What,Notes\r\n2026-03-14,\"Replace the filter, 16x25x1\",\"He said \"\"fine\"\"\"\r\n\r\n,,\r\n",
        )
        .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1][1], "Replace the filter, 16x25x1");
        assert_eq!(rows[1][2], "He said \"fine\"");
        let semi = parse_csv("Datum;Was\n14.3.2026;Filter\n").unwrap();
        assert_eq!(semi[1], vec!["14.3.2026".to_string(), "Filter".to_string()]);
        assert!(parse_csv("a,\"b\nc").is_err());
    }

    #[test]
    fn dates_as_people_write_them() {
        assert_eq!(parse_date("2026-03-14"), Some(date(2026, 3, 14)));
        assert_eq!(parse_date("2026-03-14T09:30:00"), Some(date(2026, 3, 14)));
        assert_eq!(parse_date("3/14/2026"), Some(date(2026, 3, 14)));
        assert_eq!(parse_date("3/14/09"), Some(date(2009, 3, 14)));
        assert_eq!(parse_date("2009-03"), Some(date(2009, 3, 1)));
        assert_eq!(parse_date("March 2009"), Some(date(2009, 3, 1)));
        assert_eq!(parse_date("Mar 14, 2009"), Some(date(2009, 3, 14)));
        assert_eq!(parse_date("1998"), Some(date(1998, 1, 1)));
        assert_eq!(parse_date("13/14/2026"), None);
        assert_eq!(parse_date("someday"), None);
    }

    #[test]
    fn headers_in_plain_words() {
        let c = columns(&[
            "When".into(),
            "Job".into(),
            "Appliance".into(),
            "Cost ($)".into(),
            "Vendor".into(),
            "Part #".into(),
            "".into(),
        ]);
        assert_eq!(c.date, Some(0));
        assert_eq!(c.what, Some(1));
        assert_eq!(c.thing, Some(2));
        assert_eq!(
            c.extra,
            vec![(4, "Vendor".to_string()), (5, "Part #".to_string())]
        );
        // "Cost ($)" normalises to "cost".
        assert_eq!(c.cost, Some(3));
    }

    #[test]
    fn titles_match_without_small_words_or_case() {
        assert!(same_words(
            "Replace the furnace filter",
            "replace furnace filter"
        ));
        assert!(!same_words(
            "Replace the furnace filter",
            "Replace the water filter"
        ));
    }
}
