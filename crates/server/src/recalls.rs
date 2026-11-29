//! The recall feed (D-154, D-158): the server downloads the public US
//! recall list (CPSC) on a schedule and serves it to its households'
//! devices as pages by a cursor.
//!
//! This is the only thing the server fetches from anywhere, and the only
//! plaintext it keeps: public recall notices. A device's request carries a
//! cursor and nothing else, so the server learns that a device of some
//! household checks recalls, and when, but never what anyone owns; the
//! matching happens on the device.

use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use housewright_recalls::feed::{self, FEED_VERSION, FeedPage, MAX_PAGE_RECALLS, PAGE_BYTES};
use housewright_recalls::{Recall, Window, cpsc_url_at, parse_cpsc, windows};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};

use crate::{ApiErr, AppState, authenticate};

/// The largest CPSC answer the server reads (a year is about 1.3 MB).
pub const MAX_SOURCE_BYTES: u64 = 32 * 1024 * 1024;
/// The longest wait after failures.
pub const MAX_BACKOFF_MS: u64 = 24 * 60 * 60 * 1000;

/// How the server keeps its copy of the recall list.
#[derive(Clone, Debug)]
pub struct RecallFeedConfig {
    /// Download and serve the recall list (on by default; off means
    /// devices fetch from the CPSC themselves).
    pub enabled: bool,
    /// How often to download what is new.
    pub every_ms: u64,
    /// The CPSC Recalls API (a test server in tests).
    pub source: String,
    /// The pause between requests during a long first download.
    pub pause_ms: u64,
}

impl Default for RecallFeedConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            every_ms: 60 * 60 * 1000,
            source: housewright_recalls::CPSC_ENDPOINT.into(),
            pause_ms: housewright_recalls::PAUSE_MS,
        }
    }
}

pub(crate) fn init_db(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS recalls (
             number TEXT PRIMARY KEY, seq INTEGER NOT NULL, sha TEXT NOT NULL, data TEXT NOT NULL);
         CREATE INDEX IF NOT EXISTS recalls_seq ON recalls(seq);
         CREATE TABLE IF NOT EXISTS recall_state (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
    )
}

fn get(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT value FROM recall_state WHERE key = ?1",
        [key],
        |r| r.get(0),
    )
    .optional()
}

fn set(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO recall_state (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

/// One answer from the source.
#[derive(Clone, Debug, Default)]
pub struct Fetched {
    pub status: u16,
    pub body: Vec<u8>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

/// A blocking GET with conditional-request headers.
pub trait Fetch: Send + Sync {
    fn get(
        &self,
        url: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) -> Result<Fetched, String>;
}

/// The real source: HTTPS with rustls, a size limit and a timeout.
pub struct UreqFetch {
    agent: ureq::Agent,
}

impl Default for UreqFetch {
    fn default() -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(120)))
            .http_status_as_error(false)
            .user_agent("Housewright sync server (recall feed)")
            .build()
            .new_agent();
        Self { agent }
    }
}

impl Fetch for UreqFetch {
    fn get(
        &self,
        url: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) -> Result<Fetched, String> {
        let mut req = self.agent.get(url).header("Accept", "application/json");
        if let Some(e) = etag {
            req = req.header("If-None-Match", e);
        }
        if let Some(l) = last_modified {
            req = req.header("If-Modified-Since", l);
        }
        let mut res = req.call().map_err(|e| e.to_string())?;
        let status = res.status().as_u16();
        let h = |n: &str| {
            res.headers()
                .get(n)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        let etag = h("etag");
        let last_modified = h("last-modified");
        let body = if status == 200 {
            res.body_mut()
                .with_config()
                .limit(MAX_SOURCE_BYTES)
                .read_to_vec()
                .map_err(|e| e.to_string())?
        } else {
            vec![]
        };
        Ok(Fetched {
            status,
            body,
            etag,
            last_modified,
        })
    }
}

/// What one round of downloading did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Round {
    pub requests: usize,
    pub not_modified: usize,
    pub received: usize,
    /// New or changed recalls (each got a new sequence number).
    pub changed: usize,
    /// Recalls left out because they failed the feed's checks.
    pub refused: usize,
}

fn today(now_ms: u64) -> Date {
    jiff::Timestamp::from_millisecond(now_ms as i64)
        .map(|t| jiff::tz::TimeZone::UTC.to_datetime(t).date())
        .unwrap_or(Date::constant(2026, 1, 1))
}

fn sha(s: &str) -> String {
    Sha256::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn store_recalls(conn: &mut Connection, list: &[Recall]) -> rusqlite::Result<(usize, usize)> {
    let tx = conn.transaction()?;
    let mut seq: i64 = tx.query_row("SELECT COALESCE(MAX(seq), 0) FROM recalls", [], |r| {
        r.get(0)
    })?;
    let (mut changed, mut refused) = (0, 0);
    for r in list {
        if feed::check_recall(r).is_err() {
            refused += 1;
            continue;
        }
        let Ok(data) = serde_json::to_string(r) else {
            refused += 1;
            continue;
        };
        // No recall bigger than half a feed page is kept (SV-8): real ones
        // are a few kilobytes.
        if data.len() > PAGE_BYTES / 2 {
            refused += 1;
            continue;
        }
        let h = sha(&data);
        let old: Option<String> = tx
            .query_row(
                "SELECT sha FROM recalls WHERE number = ?1",
                [&r.number],
                |x| x.get(0),
            )
            .optional()?;
        if old.as_deref() == Some(h.as_str()) {
            continue;
        }
        seq += 1;
        tx.execute(
            "INSERT INTO recalls (number, seq, sha, data) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(number) DO UPDATE SET seq = excluded.seq, sha = excluded.sha, data = excluded.data",
            params![r.number, seq, h, data],
        )?;
        changed += 1;
    }
    tx.commit()?;
    Ok((changed, refused))
}

/// Download what is missing, oldest first. Each finished window moves the
/// mark on, so an interrupted first download resumes. The same request
/// as last time is sent with `If-None-Match` / `If-Modified-Since` when
/// the source gave validators.
pub fn fetch_round(
    state: &AppState,
    fetch: &dyn Fetch,
    sleep: &dyn Fn(u64),
) -> Result<Round, String> {
    let cfg = state.cfg().recalls.clone();
    let synced: Option<Date> = get(&state.db(), "synced_to")
        .map_err(|e| e.to_string())?
        .and_then(|s| s.parse().ok());
    let plan: Vec<Window> = windows(synced, today(state.now()));
    let mut round = Round::default();
    for (i, w) in plan.iter().enumerate() {
        if i > 0 {
            sleep(cfg.pause_ms);
        }
        let url = cpsc_url_at(&cfg.source, *w);
        let (etag, lm) = {
            let conn = state.db();
            let same = get(&conn, "last_url").ok().flatten().as_deref() == Some(url.as_str());
            if same {
                (
                    get(&conn, "etag").ok().flatten(),
                    get(&conn, "last_modified").ok().flatten(),
                )
            } else {
                (None, None)
            }
        };
        round.requests += 1;
        let res = fetch.get(&url, etag.as_deref(), lm.as_deref())?;
        match res.status {
            304 => round.not_modified += 1,
            200 => {
                let text = String::from_utf8(res.body)
                    .map_err(|_| "the recall list was not text".to_string())?;
                let list = parse_cpsc(&text)?;
                round.received += list.len();
                let (c, r) = store_recalls(&mut state.db(), &list).map_err(|e| e.to_string())?;
                round.changed += c;
                round.refused += r;
            }
            s => return Err(format!("the recall service answered HTTP {s}")),
        }
        let conn = state.db();
        let ok = (|| -> rusqlite::Result<()> {
            set(&conn, "last_url", &url)?;
            set(&conn, "etag", res.etag.as_deref().unwrap_or(""))?;
            set(
                &conn,
                "last_modified",
                res.last_modified.as_deref().unwrap_or(""),
            )?;
            if synced.is_none_or(|d| w.end > d) {
                set(&conn, "synced_to", &w.end.to_string())?;
            }
            Ok(())
        })();
        ok.map_err(|e| e.to_string())?;
    }
    let conn = state.db();
    set(&conn, "fetched_ms", &state.now().to_string()).map_err(|e| e.to_string())?;
    Ok(round)
}

/// The wait before the next round: the configured interval, doubled for
/// each failure in a row, at most a day.
pub fn next_delay_ms(every_ms: u64, failures: u32) -> u64 {
    let f = failures.min(16);
    every_ms
        .max(60_000)
        .saturating_mul(1u64 << f)
        .min(MAX_BACKOFF_MS.max(every_ms))
}

/// Run forever: a round now, then on the schedule, backing off on errors.
pub async fn run(state: AppState, fetch: Arc<dyn Fetch>) {
    let mut failures: u32 = 0;
    loop {
        let st = state.clone();
        let f = fetch.clone();
        let res = tokio::task::spawn_blocking(move || {
            fetch_round(&st, f.as_ref(), &|ms| {
                std::thread::sleep(std::time::Duration::from_millis(ms))
            })
        })
        .await;
        match res {
            Ok(Ok(r)) => {
                failures = 0;
                if r.changed > 0 || r.refused > 0 {
                    eprintln!(
                        "housewright-server: recall list: {} new or changed, {} refused",
                        r.changed, r.refused
                    );
                }
            }
            Ok(Err(e)) => {
                failures = failures.saturating_add(1);
                eprintln!("housewright-server: recall list download failed: {e}");
            }
            Err(_) => failures = failures.saturating_add(1),
        }
        let wait = next_delay_ms(state.cfg().recalls.every_ms, failures);
        tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
    }
}

fn since_of(uri: &Uri) -> Result<u64, ApiErr> {
    let q = uri.query().unwrap_or("");
    let mut since = None;
    for part in q.split('&').filter(|p| !p.is_empty()) {
        match part.split_once('=') {
            Some(("since", v)) if since.is_none() => {
                since = Some(
                    v.parse::<u64>()
                        .map_err(|_| ApiErr::bad("since is a number"))?,
                )
            }
            // The request carries the cursor and nothing else.
            _ => return Err(ApiErr::bad("the recall feed takes only `since`")),
        }
    }
    Ok(since.unwrap_or(0))
}

/// `GET /v1/recalls?since=N`, signed by any registered device.
pub async fn recall_feed(
    axum::extract::State(s): axum::extract::State<AppState>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<FeedPage>, ApiErr> {
    // Off the async workers: the check takes the database lock (SV-1).
    let st = s.clone();
    let signed = tokio::task::spawn_blocking(move || {
        authenticate(&st, &method, &uri, &headers, &body, None).map(|a| (a, uri, body))
    })
    .await
    .map_err(|_| ApiErr::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", "busy"))??;
    let (Some((_, Some(_device))), uri, body) = signed else {
        return Err(ApiErr::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "sign this request",
        ));
    };
    if !s.cfg().recalls.enabled {
        return Err(ApiErr::new(
            StatusCode::NOT_FOUND,
            "no_recall_feed",
            "this server does not keep the recall list",
        ));
    }
    if !body.is_empty() {
        return Err(ApiErr::bad("the recall feed takes no body"));
    }
    let since = since_of(&uri)?;
    let st = s.clone();
    tokio::task::spawn_blocking(move || page(&st, since))
        .await
        .map_err(|_| ApiErr::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", "busy"))?
        .map(Json)
}

/// Build the page after `since`.
pub fn page(s: &AppState, since: u64) -> Result<FeedPage, ApiErr> {
    let conn = s.db();
    let max: i64 = conn.query_row("SELECT COALESCE(MAX(seq), 0) FROM recalls", [], |r| {
        r.get(0)
    })?;
    if since > max as u64 {
        return Err(ApiErr::new(
            StatusCode::CONFLICT,
            "recall_cursor_reset",
            "this server's recall list was started again; ask from the beginning",
        ));
    }
    let mut stmt =
        conn.prepare("SELECT seq, data FROM recalls WHERE seq > ?1 ORDER BY seq LIMIT ?2")?;
    let rows = stmt.query_map(params![since as i64, (MAX_PAGE_RECALLS + 1) as i64], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut recalls = Vec::new();
    let mut cursor = since;
    let mut bytes = 0usize;
    let mut more = false;
    for row in rows {
        let (seq, data) = row?;
        // One stored before the size check below existed: passed over,
        // so it cannot stall every device's feed (SV-8).
        if data.len() > PAGE_BYTES / 2 {
            cursor = seq as u64;
            continue;
        }
        // A page always carries at least one recall (review SV-8): one
        // larger than a page on its own must not stop the feed forever.
        if recalls.len() >= MAX_PAGE_RECALLS
            || (!recalls.is_empty() && bytes + data.len() > PAGE_BYTES)
        {
            more = true;
            break;
        }
        let Ok(r) = serde_json::from_str::<Recall>(&data) else {
            continue;
        };
        bytes += data.len() + 1;
        recalls.push(r);
        cursor = seq as u64;
    }
    let covers_to = get(&conn, "synced_to")?.and_then(|d| d.parse().ok());
    let fetched_ms = get(&conn, "fetched_ms")?.and_then(|d| d.parse().ok());
    Ok(FeedPage {
        version: FEED_VERSION,
        cursor,
        more,
        covers_to,
        fetched_ms,
        sha256: feed::digest(&recalls),
        recalls,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_off_doubles_to_a_day() {
        let h = 60 * 60 * 1000;
        assert_eq!(next_delay_ms(h, 0), h);
        assert_eq!(next_delay_ms(h, 1), 2 * h);
        assert_eq!(next_delay_ms(h, 3), 8 * h);
        assert_eq!(next_delay_ms(h, 10), 24 * h);
        // Never faster than a minute, whatever is configured.
        assert_eq!(next_delay_ms(1, 0), 60_000);
        // A configured interval longer than a day is kept.
        assert_eq!(next_delay_ms(48 * h, 2), 48 * h);
    }

    #[test]
    fn only_the_cursor() {
        let u = |s: &str| s.parse::<Uri>().unwrap();
        assert_eq!(since_of(&u("/v1/recalls?since=5")).unwrap(), 5);
        assert_eq!(since_of(&u("/v1/recalls")).unwrap(), 0);
        assert!(since_of(&u("/v1/recalls?since=5&model=X")).is_err());
        assert!(since_of(&u("/v1/recalls?since=-1")).is_err());
        assert!(since_of(&u("/v1/recalls?since=1&since=2")).is_err());
    }
}
