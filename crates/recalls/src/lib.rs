//! The public US product recall list, as Housewright keeps it (D-27).
//!
//! The source is the US Consumer Product Safety Commission's Recalls API
//! (public domain). This crate holds what both ends need and nothing about
//! any household:
//! - the compact [`Recall`] record, the date-range [`windows`] to download
//!   and [`parse_cpsc`], used by devices that fetch CPSC themselves and by
//!   a sync server that fetches it for its households;
//! - the recall *feed* a sync server serves ([`feed`]): pages of recalls
//!   by a cursor, with size limits and checks the device runs;
//! - when a device should check, and from where ([`check`]).
//!
//! Matching recalls against a household's things happens only on the
//! device (`housewright_core::recalls`). Licensed AGPL-3.0-only.

pub mod check;
pub mod feed;

use jiff::Span;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The CPSC Recalls API (checked 2026-11-28; it sends
/// `Access-Control-Allow-Origin: *`, so a browser may call it directly).
pub const CPSC_ENDPOINT: &str = "https://www.saferproducts.gov/RestWebServices/Recall";
/// How far back the first download goes.
pub const INITIAL_YEARS: i16 = 10;
/// Later downloads start this many days before the last one ended, to
/// catch recalls published late.
pub const OVERLAP_DAYS: i64 = 14;
/// Each request covers at most a year (about 1.3 MB of JSON).
pub const WINDOW_DAYS: i64 = 366;
/// Ask the app to wait this long between requests (a polite rate).
pub const PAUSE_MS: u64 = 1500;
/// The longest description kept.
pub const MAX_DESCRIPTION: usize = 2000;
/// The longest title, hazard or remedy kept.
pub const MAX_SHORT: usize = 400;

/// One recall, as kept on the device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recall {
    /// The CPSC recall number ("27054").
    pub number: String,
    pub date: Date,
    pub title: String,
    /// The official recall page.
    pub url: String,
    #[serde(default)]
    pub products: Vec<String>,
    #[serde(default)]
    pub types: Vec<String>,
    #[serde(default)]
    pub models: Vec<String>,
    /// Manufacturers, importers and distributors (name only).
    #[serde(default)]
    pub companies: Vec<String>,
    #[serde(default)]
    pub upcs: Vec<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub hazard: String,
    #[serde(default)]
    pub remedy: String,
}

/// A date range to download.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub start: Date,
    pub end: Date,
}

/// The request for one window: dates and format, nothing else.
pub fn cpsc_url(w: Window) -> String {
    cpsc_url_at(CPSC_ENDPOINT, w)
}

pub fn add_days(d: Date, n: i64) -> Date {
    d.checked_add(Span::new().days(n)).unwrap_or(d)
}

/// What to download next: everything from ten years ago the first time
/// (`synced_to` is `None`), afterwards from a little before the last
/// download's end. Oldest first, a year at most each, so an interrupted
/// first download resumes where it stopped.
pub fn windows(synced_to: Option<Date>, today: Date) -> Vec<Window> {
    let mut start = match synced_to {
        None => today
            .checked_sub(Span::new().years(INITIAL_YEARS))
            .unwrap_or(today),
        Some(d) => add_days(d, -OVERLAP_DAYS).min(today),
    };
    let mut out = Vec::new();
    while start <= today {
        let end = add_days(start, WINDOW_DAYS - 1).min(today);
        out.push(Window { start, end });
        start = add_days(end, 1);
    }
    out
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").trim().to_string()
}

fn cut(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(n).collect();
        t.push('…');
        t
    }
}

fn names(v: &Value, key: &str, field: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|x| text(&x[field]))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// "Hesung Innovation Corp, dba DREO, of Clifton, New Jersey" -> the
/// company part ("Hesung Innovation Corp, dba DREO").
fn company(s: &str) -> String {
    match s.find(", of ") {
        Some(i) => s[..i].trim().to_string(),
        None => s.trim().to_string(),
    }
}

/// Parse a CPSC Recalls API response (a JSON array). Records without a
/// number, a date or an https link to the recall are skipped; nothing in
/// them is trusted as markup (the interface shows text only).
pub fn parse_cpsc(json: &str) -> Result<Vec<Recall>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("not a recall list: {e}"))?;
    let arr = v
        .as_array()
        .ok_or_else(|| "not a recall list: expected an array".to_string())?;
    let mut out = Vec::new();
    for r in arr {
        let number = text(&r["RecallNumber"]);
        let date = text(&r["RecallDate"]);
        let date: Option<Date> = date.get(..10).and_then(|d| d.parse().ok());
        let url = text(&r["URL"]);
        let (Some(date), false, true) = (date, number.is_empty(), url.starts_with("https://"))
        else {
            continue;
        };
        if number.len() > 20
            || !number
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            continue;
        }
        let mut companies: Vec<String> = ["Manufacturers", "Importers", "Distributors"]
            .iter()
            .flat_map(|k| names(r, k, "Name"))
            .map(|n| company(&n))
            .collect();
        companies.dedup();
        out.push(Recall {
            number,
            date,
            title: cut(&text(&r["Title"]), MAX_SHORT),
            url: cut(&url, 500),
            products: names(r, "Products", "Name"),
            types: names(r, "Products", "Type"),
            models: names(r, "Products", "Model"),
            companies,
            upcs: r
                .get("ProductUPCs")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .map(|x| match x {
                            Value::String(s) => s.trim().to_string(),
                            other => text(&other["UPC"]),
                        })
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
            description: cut(&text(&r["Description"]), MAX_DESCRIPTION),
            hazard: cut(
                &names(r, "Hazards", "Name")
                    .first()
                    .cloned()
                    .unwrap_or_default(),
                MAX_SHORT,
            ),
            remedy: cut(
                &names(r, "Remedies", "Name")
                    .first()
                    .cloned()
                    .unwrap_or_default(),
                MAX_SHORT,
            ),
        });
    }
    Ok(out)
}

/// [`cpsc_url`] against another address (a test server standing in for
/// CPSC). `base` is the endpoint itself, without a query.
pub fn cpsc_url_at(base: &str, w: Window) -> String {
    format!(
        "{base}?format=json&RecallDateStart={}&RecallDateEnd={}",
        w.start, w.end
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn windows_first_time_and_after() {
        let today = date(2026, 11, 28);
        let w = windows(None, today);
        assert_eq!(w.first().unwrap().start, date(2016, 11, 28));
        assert_eq!(w.last().unwrap().end, today);
        assert!(w.len() >= 10 && w.len() <= 11);
        for p in w.windows(2) {
            assert_eq!(add_days(p[0].end, 1), p[1].start);
        }
        let w = windows(Some(date(2026, 11, 1)), today);
        assert_eq!(
            w,
            vec![Window {
                start: date(2026, 10, 18),
                end: today
            }]
        );
    }

    #[test]
    fn the_request_carries_dates_only() {
        let u = cpsc_url(Window {
            start: date(2025, 1, 1),
            end: date(2025, 12, 31),
        });
        assert_eq!(
            u,
            "https://www.saferproducts.gov/RestWebServices/Recall?format=json&RecallDateStart=2025-01-01&RecallDateEnd=2025-12-31"
        );
    }
}
