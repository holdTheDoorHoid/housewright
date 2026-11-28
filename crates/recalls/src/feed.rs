//! The recall feed a household's sync server serves (D-153..D-155).
//!
//! The server downloads the public CPSC list on a schedule and keeps every
//! recall with a sequence number that grows each time a recall is new or
//! changes. A device asks for `GET /v1/recalls?since=<cursor>` (signed, like
//! every sync request) and gets a [`FeedPage`]: the recalls changed after
//! that cursor, oldest change first, and the cursor to ask from next. The
//! request carries the cursor and nothing else, so the server never learns
//! what anyone owns; matching happens on the device.
//!
//! The device does not take the server's word for anything it can check
//! ([`read_page`]): the page's size, its shape, every recall's fields and
//! lengths, links that point only at the CPSC's own sites, numbers that
//! are not repeated, a cursor that only moves forward, and a SHA-256 of the
//! recalls (which catches damage in transit or storage, not a server that
//! lies; see docs/SECURITY.md).

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{MAX_DESCRIPTION, MAX_SHORT, Recall};

/// The feed's format version.
pub const FEED_VERSION: u32 = 1;
/// A server keeps each page under this many bytes of JSON.
pub const PAGE_BYTES: usize = 1024 * 1024;
/// A device refuses a page larger than this.
pub const MAX_PAGE_BYTES: usize = 2 * 1024 * 1024;
/// At most this many recalls in one page.
pub const MAX_PAGE_RECALLS: usize = 1000;
/// At most this many products, models, companies or UPCs in one recall.
pub const MAX_LIST: usize = 200;
/// The longest product, model or company name.
pub const MAX_NAME: usize = 400;
/// The hosts a recall's official link may point at.
pub const RECALL_HOSTS: &[&str] = &[
    "cpsc.gov",
    "www.cpsc.gov",
    "saferproducts.gov",
    "www.saferproducts.gov",
];

/// One page of the feed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedPage {
    pub version: u32,
    /// Ask from here for the next page.
    pub cursor: u64,
    /// More pages are waiting after this one.
    pub more: bool,
    /// The last day the server's copy of the list covers (none until its
    /// first download has finished).
    pub covers_to: Option<Date>,
    /// When the server last downloaded the list without an error
    /// (milliseconds since 1970).
    pub fetched_ms: Option<u64>,
    pub recalls: Vec<Recall>,
    /// SHA-256 (hex) of the JSON of `recalls`.
    pub sha256: String,
}

/// The request path for the page after `since`: the cursor, nothing else.
pub fn feed_path(since: u64) -> String {
    format!("/v1/recalls?since={since}")
}

/// SHA-256 (hex) of the recalls as JSON.
pub fn digest(recalls: &[Recall]) -> String {
    let json = serde_json::to_vec(recalls).unwrap_or_default();
    Sha256::digest(&json)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Whether a link is https on one of the CPSC's own sites.
pub fn official_link(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    RECALL_HOSTS.contains(&host.to_ascii_lowercase().as_str())
}

fn short(s: &str, n: usize, what: &str) -> Result<(), String> {
    // `cut` in parse_cpsc adds one character (an ellipsis) to a cut text.
    if s.chars().count() > n + 1 {
        Err(format!("a recall's {what} is too long"))
    } else {
        Ok(())
    }
}

fn list(v: &[String], what: &str) -> Result<(), String> {
    if v.len() > MAX_LIST {
        return Err(format!("a recall lists too many {what}"));
    }
    for s in v {
        short(s, MAX_NAME, what)?;
    }
    Ok(())
}

/// The checks every recall passes, on the server before it is served and
/// on the device before it is kept.
pub fn check_recall(r: &Recall) -> Result<(), String> {
    if r.number.is_empty()
        || r.number.len() > 20
        || !r
            .number
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("a recall number is not in the CPSC's form".into());
    }
    if r.date.year() < 1970 {
        return Err("a recall's date is not plausible".into());
    }
    if r.url.len() > 500 || !official_link(&r.url) {
        return Err("a recall's link does not point at the CPSC's own site".into());
    }
    short(&r.title, MAX_SHORT, "title")?;
    short(&r.hazard, MAX_SHORT, "hazard")?;
    short(&r.remedy, MAX_SHORT, "remedy")?;
    short(&r.description, MAX_DESCRIPTION, "description")?;
    list(&r.products, "products")?;
    list(&r.types, "product types")?;
    list(&r.models, "models")?;
    list(&r.companies, "companies")?;
    list(&r.upcs, "UPCs")?;
    Ok(())
}

/// Read and check a page the server sent in answer to `since`.
pub fn read_page(body: &[u8], since: u64) -> Result<FeedPage, String> {
    if body.len() > MAX_PAGE_BYTES {
        return Err(format!(
            "the recall feed sent a page of {} KB; the most accepted is {} KB",
            body.len() / 1024,
            MAX_PAGE_BYTES / 1024
        ));
    }
    let page: FeedPage = serde_json::from_slice(body)
        .map_err(|e| format!("the recall feed sent something unexpected: {e}"))?;
    if page.version != FEED_VERSION {
        return Err(format!(
            "the recall feed is version {}; this app reads version {FEED_VERSION}",
            page.version
        ));
    }
    if page.recalls.len() > MAX_PAGE_RECALLS {
        return Err("the recall feed sent too many recalls in one page".into());
    }
    if page.cursor < since || (!page.recalls.is_empty() && page.cursor == since) {
        return Err("the recall feed's position went backwards".into());
    }
    let mut seen = std::collections::BTreeSet::new();
    for r in &page.recalls {
        check_recall(r)?;
        if !seen.insert(r.number.as_str()) {
            return Err("the recall feed repeated a recall in one page".into());
        }
    }
    if digest(&page.recalls) != page.sha256 {
        return Err("the recall feed's checksum does not match its contents".into());
    }
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn recall(n: &str) -> Recall {
        Recall {
            number: n.into(),
            date: date(2026, 11, 1),
            title: "Acme Recalls Heaters".into(),
            url: format!("https://www.cpsc.gov/Recalls/2027/acme-{n}"),
            products: vec!["Acme Heater".into()],
            types: vec![],
            models: vec!["AH-100".into()],
            companies: vec!["Acme".into()],
            upcs: vec![],
            description: String::new(),
            hazard: "Fire".into(),
            remedy: "Refund".into(),
        }
    }

    fn page(recalls: Vec<Recall>, cursor: u64) -> FeedPage {
        FeedPage {
            version: FEED_VERSION,
            cursor,
            more: false,
            covers_to: Some(date(2026, 11, 28)),
            fetched_ms: Some(1),
            sha256: digest(&recalls),
            recalls,
        }
    }

    fn bytes(p: &FeedPage) -> Vec<u8> {
        serde_json::to_vec(p).unwrap()
    }

    #[test]
    fn a_good_page_reads() {
        let p = page(vec![recall("27001"), recall("27002")], 9);
        assert_eq!(read_page(&bytes(&p), 3).unwrap(), p);
        // Nothing new: the cursor may stay where it was.
        let p = page(vec![], 3);
        assert!(read_page(&bytes(&p), 3).is_ok());
    }

    #[test]
    fn the_request_is_the_cursor_only() {
        assert_eq!(feed_path(42), "/v1/recalls?since=42");
    }

    #[test]
    fn bad_pages_are_refused() {
        // Too big.
        let big = vec![b' '; MAX_PAGE_BYTES + 1];
        assert!(read_page(&big, 0).unwrap_err().contains("KB"));
        // Not JSON, or another version.
        assert!(read_page(b"[]", 0).is_err());
        let mut p = page(vec![recall("1")], 2);
        p.version = 2;
        assert!(read_page(&bytes(&p), 0).is_err());
        // Cursor going backwards.
        let p = page(vec![recall("1")], 2);
        assert!(read_page(&bytes(&p), 5).is_err());
        assert!(read_page(&bytes(&p), 2).is_err());
        // Damaged: the checksum no longer matches.
        let mut p = page(vec![recall("1")], 2);
        p.recalls[0].remedy = "Keep using it".into();
        assert!(read_page(&bytes(&p), 0).unwrap_err().contains("checksum"));
        // A link to somewhere else.
        let mut r = recall("1");
        r.url = "https://cpsc.gov.example.com/Recalls/x".into();
        assert!(read_page(&bytes(&page(vec![r], 2)), 0).is_err());
        let mut r = recall("1");
        r.url = "http://www.cpsc.gov/Recalls/x".into();
        assert!(read_page(&bytes(&page(vec![r], 2)), 0).is_err());
        // A strange number, an overlong field, a repeated recall.
        assert!(read_page(&bytes(&page(vec![recall("<b>")], 2)), 0).is_err());
        let mut r = recall("1");
        r.hazard = "x".repeat(MAX_SHORT + 2);
        assert!(read_page(&bytes(&page(vec![r], 2)), 0).is_err());
        let mut r = recall("1");
        r.models = vec!["A".into(); MAX_LIST + 1];
        assert!(read_page(&bytes(&page(vec![r], 2)), 0).is_err());
        assert!(read_page(&bytes(&page(vec![recall("1"), recall("1")], 2)), 0).is_err());
    }

    #[test]
    fn official_links() {
        assert!(official_link("https://www.cpsc.gov/Recalls/2027/x"));
        assert!(official_link("https://cpsc.gov/Recalls/2027/x"));
        assert!(official_link("https://www.saferproducts.gov/x"));
        assert!(!official_link("https://evil.example/cpsc.gov"));
        assert!(!official_link("https://cpsc.gov@evil.example/"));
        assert!(!official_link("javascript:alert(1)"));
    }
}
