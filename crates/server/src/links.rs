//! Report links and job links (Phase 12, D-180): the server side.
//!
//! The server keeps, per link, a hash of the link's server token, its
//! expiry, whether it is revoked, and an encrypted manifest; per report,
//! an encrypted body and a hash of the sender's report token; per reply,
//! an encrypted body. It can read none of them: the link secret lives
//! only in the URL fragment and in the household's own encrypted data.
//!
//! Two kinds of caller:
//! * household devices, with signed requests ([`crate::device_of`]),
//!   create, update and revoke links, fetch what arrived, and post
//!   replies;
//! * anyone holding a link, with the link's server token in the
//!   `hw-link-token` header, read the manifest, send a report (within the
//!   link's quotas) and read the replies to their own reports (with the
//!   report token in `hw-report-token`).
//!
//! The same small static page answers every link (`/l/`); it carries no
//! per-link content, so serving it says nothing about any link.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use housewright_crypto::encoding::{b64, unb64};
use housewright_crypto::link::token_matches;
use housewright_crypto::roster::DeviceRole;
use housewright_crypto::wire::*;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;

use crate::handlers::ClientIp;
use crate::{ApiErr, AppState, device_of};

type R<T> = Result<T, ApiErr>;

/// Link limits (D-180). Sizes are of the decoded ciphertext.
pub mod limits {
    /// Links a household may have that are still running.
    pub const LINKS_PER_SPACE: i64 = 200;
    /// The longest a link may run.
    pub const MAX_LIFETIME_MS: u64 = 400 * 24 * 3600 * 1000;
    pub const MANIFEST_BYTES: usize = 2_500_000;
    pub const SUBMISSION_BYTES: usize = 3_300_000;
    pub const REPLY_BYTES: usize = 16 * 1024;
    /// Reports per link in any 24 hours, and in all.
    pub const REPORTS_PER_DAY: i64 = 10;
    pub const REPORTS_TOTAL: i64 = 300;
    pub const REPLIES_PER_REPORT: i64 = 50;
    /// What one inbox page returns, about.
    pub const INBOX_BYTES: usize = 6_000_000;
    /// How long the server keeps a link's data after it ended.
    pub const KEEP_AFTER_END_MS: u64 = 90 * 24 * 3600 * 1000;
}

/// The body limit for the routes that carry a report (base64 grows it).
pub const SUBMIT_BODY: usize = limits::SUBMISSION_BYTES * 4 / 3 + 4096;

pub(crate) fn init_db(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS links (
             id TEXT PRIMARY KEY, space TEXT NOT NULL, kind TEXT NOT NULL,
             token_hash TEXT NOT NULL, expires_ms INTEGER NOT NULL,
             revoked_ms INTEGER, created_ms INTEGER NOT NULL, manifest BLOB);
         CREATE INDEX IF NOT EXISTS links_space ON links(space);
         CREATE TABLE IF NOT EXISTS link_reports (
             seq INTEGER PRIMARY KEY AUTOINCREMENT, link TEXT NOT NULL, space TEXT NOT NULL,
             report_id TEXT NOT NULL, token_hash TEXT NOT NULL, received_ms INTEGER NOT NULL,
             body BLOB NOT NULL, acked INTEGER NOT NULL DEFAULT 0, UNIQUE (link, report_id));
         CREATE INDEX IF NOT EXISTS link_reports_space ON link_reports(space, seq);
         CREATE TABLE IF NOT EXISTS link_replies (
             seq INTEGER PRIMARY KEY AUTOINCREMENT, link TEXT NOT NULL, report_id TEXT NOT NULL,
             reply_id TEXT NOT NULL UNIQUE, received_ms INTEGER NOT NULL, body BLOB NOT NULL);
         CREATE INDEX IF NOT EXISTS link_replies_report ON link_replies(link, report_id);",
    )?;
    // Added after the first Phase 12 build (D-189).
    let _ = conn.execute(
        "ALTER TABLE link_reports ADD COLUMN acked INTEGER NOT NULL DEFAULT 0",
        [],
    );
    Ok(())
}

/// Bytes a household's links take (counted in its quota).
pub(crate) fn usage(conn: &Connection, space: &str) -> rusqlite::Result<i64> {
    let m: i64 = conn.query_row(
        "SELECT COALESCE(SUM(length(manifest)), 0) FROM links WHERE space = ?1",
        [space],
        |r| r.get(0),
    )?;
    let r: i64 = conn.query_row(
        "SELECT COALESCE(SUM(length(body)), 0) FROM link_reports WHERE space = ?1",
        [space],
        |r| r.get(0),
    )?;
    let p: i64 = conn.query_row(
        "SELECT COALESCE(SUM(length(rp.body)), 0) FROM link_replies rp JOIN links l ON l.id = rp.link WHERE l.space = ?1",
        [space],
        |r| r.get(0),
    )?;
    Ok(m + r + p)
}

/// Forget links that ended long ago, with everything sent to them.
pub fn purge(state: &AppState) {
    let now = state.now();
    let cut = now.saturating_sub(limits::KEEP_AFTER_END_MS) as i64;
    let conn = state.db();
    let ended = "SELECT id FROM links WHERE expires_ms < ?1 OR (revoked_ms IS NOT NULL AND revoked_ms < ?1)";
    let _ = conn.execute(
        &format!("DELETE FROM link_replies WHERE link IN ({ended})"),
        [cut],
    );
    let _ = conn.execute(
        &format!("DELETE FROM link_reports WHERE link IN ({ended})"),
        [cut],
    );
    let _ = conn.execute(
        "DELETE FROM links WHERE expires_ms < ?1 OR (revoked_ms IS NOT NULL AND revoked_ms < ?1)",
        [cut],
    );
}

fn hex_id(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn need_writer(role: DeviceRole) -> R<()> {
    match role {
        DeviceRole::Owner | DeviceRole::Member => Ok(()),
        _ => Err(ApiErr::forbidden(
            "only the household's owners and members manage links",
        )),
    }
}

fn decode(s: &str, max: usize, what: &str) -> R<Vec<u8>> {
    if s.len() > max * 4 / 3 + 8 {
        return Err(ApiErr::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            format!("the {what} is too large"),
        ));
    }
    let b = unb64(s).map_err(|_| ApiErr::bad(format!("bad {what}")))?;
    if b.len() > max {
        return Err(ApiErr::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            format!("the {what} is too large"),
        ));
    }
    Ok(b)
}

fn json<T: for<'de> Deserialize<'de>>(body: &[u8]) -> R<T> {
    serde_json::from_slice(body).map_err(|e| ApiErr::bad(format!("bad request body: {e}")))
}

fn space_id(s: &str) -> R<housewright_crypto::SpaceId> {
    s.parse().map_err(|_| ApiErr::not_found())
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> R<T> + Send + 'static) -> R<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiErr::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", "busy"))?
}

/// Links have their own quota, apart from sync's (D-189): a leaked link
/// can fill only this, never stop the household's sync.
fn quota_check(s: &AppState, conn: &Connection, space: &str, adding: usize) -> R<()> {
    let used = usage(conn, space)? as u64;
    if used + adding as u64 > s.cfg().link_quota_bytes {
        return Err(ApiErr::new(
            StatusCode::INSUFFICIENT_STORAGE,
            "link_quota",
            "this household's links have used all the space this server allows for them",
        ));
    }
    Ok(())
}

// -- household devices -------------------------------------------------------

pub async fn create_link(
    State(s): State<AppState>,
    Path(space): Path<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> R<StatusCode> {
    blocking(move || {
        let sp = space_id(&space)?;
        let me = device_of(&s, &method, &uri, &headers, &body, sp)?;
        need_writer(me.role)?;
        let req: CreateLink = json(&body)?;
        if !hex_id(&req.id) || !matches!(req.kind.as_str(), "report" | "job") {
            return Err(ApiErr::bad("bad link"));
        }
        let now = s.now();
        if req.expires_ms <= now || req.expires_ms > now + limits::MAX_LIFETIME_MS {
            return Err(ApiErr::bad("a link runs for at most 400 days"));
        }
        if unb64(&req.token_hash).map(|h| h.len()) != Ok(32) {
            return Err(ApiErr::bad("bad token"));
        }
        let manifest = decode(&req.manifest, limits::MANIFEST_BYTES, "manifest")?;
        let conn = s.db();
        let running: i64 = conn.query_row(
            "SELECT COUNT(*) FROM links WHERE space = ?1 AND revoked_ms IS NULL AND expires_ms > ?2",
            params![sp.to_string(), now as i64],
            |r| r.get(0),
        )?;
        if running >= limits::LINKS_PER_SPACE {
            return Err(ApiErr::conflict(
                "this household already has the most links a server allows; stop some first",
            ));
        }
        quota_check(&s, &conn, &sp.to_string(), manifest.len())?;
        let n = conn.execute(
            "INSERT OR IGNORE INTO links (id, space, kind, token_hash, expires_ms, created_ms, manifest)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![req.id, sp.to_string(), req.kind, req.token_hash, req.expires_ms as i64, now as i64, manifest],
        )?;
        if n == 0 {
            // A retry of the same request is fine; another household's id is not.
            let same: Option<String> = conn
                .query_row("SELECT space FROM links WHERE id = ?1", [&req.id], |r| r.get(0))
                .optional()?;
            if same.as_deref() != Some(sp.to_string().as_str()) {
                return Err(ApiErr::conflict("that link id is taken"));
            }
        }
        Ok(StatusCode::CREATED)
    })
    .await
}

fn own_link(conn: &Connection, id: &str, space: &str) -> R<()> {
    let owner: Option<String> = conn
        .query_row("SELECT space FROM links WHERE id = ?1", [id], |r| r.get(0))
        .optional()?;
    if owner.as_deref() == Some(space) {
        Ok(())
    } else {
        Err(ApiErr::not_found())
    }
}

pub async fn update_link(
    State(s): State<AppState>,
    Path((space, id)): Path<(String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> R<StatusCode> {
    blocking(move || {
        let sp = space_id(&space)?;
        let me = device_of(&s, &method, &uri, &headers, &body, sp)?;
        need_writer(me.role)?;
        let req: UpdateLink = json(&body)?;
        let now = s.now();
        if req.expires_ms <= now || req.expires_ms > now + limits::MAX_LIFETIME_MS {
            return Err(ApiErr::bad("a link runs for at most 400 days"));
        }
        let manifest = decode(&req.manifest, limits::MANIFEST_BYTES, "manifest")?;
        let conn = s.db();
        own_link(&conn, &id, &sp.to_string())?;
        let n = conn.execute(
            "UPDATE links SET manifest = ?2, expires_ms = ?3 WHERE id = ?1 AND revoked_ms IS NULL",
            params![id, manifest, req.expires_ms as i64],
        )?;
        if n == 0 {
            return Err(ApiErr::new(
                StatusCode::GONE,
                "revoked",
                "this link was stopped",
            ));
        }
        Ok(StatusCode::OK)
    })
    .await
}

/// Stop a link: from now on it opens nothing and accepts nothing. Its
/// manifest is deleted at once; what was sent stays until the household
/// has fetched it, and goes with the link 90 days later.
pub async fn revoke_link(
    State(s): State<AppState>,
    Path((space, id)): Path<(String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> R<StatusCode> {
    blocking(move || {
        let sp = space_id(&space)?;
        let me = device_of(&s, &method, &uri, &headers, &body, sp)?;
        need_writer(me.role)?;
        let conn = s.db();
        own_link(&conn, &id, &sp.to_string())?;
        conn.execute(
            "UPDATE links SET revoked_ms = COALESCE(revoked_ms, ?2), manifest = NULL WHERE id = ?1",
            params![id, s.now() as i64],
        )?;
        Ok(StatusCode::OK)
    })
    .await
}

#[derive(Deserialize)]
pub struct After {
    #[serde(default)]
    after: u64,
}

pub async fn inbox(
    State(s): State<AppState>,
    Path(space): Path<String>,
    Query(q): Query<After>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> R<Json<Inbox>> {
    blocking(move || {
        let sp = space_id(&space)?;
        let me = device_of(&s, &method, &uri, &headers, &body, sp)?;
        need_writer(me.role)?;
        let conn = s.db();
        let mut stmt = conn.prepare(
            "SELECT seq, link, report_id, received_ms, body FROM link_reports
             WHERE space = ?1 AND seq > ?2 AND acked = 0 ORDER BY seq LIMIT 50",
        )?;
        let rows = stmt.query_map(params![sp.to_string(), q.after as i64], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Vec<u8>>(4)?,
            ))
        })?;
        let mut items = Vec::new();
        let mut bytes = 0;
        let mut more = false;
        for row in rows {
            let (seq, link_id, report_id, received_ms, body) = row?;
            if !items.is_empty() && bytes + body.len() > limits::INBOX_BYTES {
                more = true;
                break;
            }
            bytes += body.len();
            items.push(InboxItem {
                seq: seq as u64,
                link_id,
                report_id,
                received_ms: received_ms as u64,
                body: b64(&body),
            });
        }
        if items.len() == 50 {
            more = true;
        }
        Ok(Json(Inbox { items, more }))
    })
    .await
}

pub async fn post_reply(
    State(s): State<AppState>,
    Path((space, id)): Path<(String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> R<StatusCode> {
    blocking(move || {
        let sp = space_id(&space)?;
        let me = device_of(&s, &method, &uri, &headers, &body, sp)?;
        need_writer(me.role)?;
        let req: PostReply = json(&body)?;
        if !hex_id(&req.report_id) || !hex_id(&req.reply_id) {
            return Err(ApiErr::bad("bad ids"));
        }
        let ct = decode(&req.body, limits::REPLY_BYTES, "reply")?;
        let conn = s.db();
        own_link(&conn, &id, &sp.to_string())?;
        let exists: Option<i64> = conn
            .query_row(
                "SELECT seq FROM link_reports WHERE link = ?1 AND report_id = ?2",
                params![id, req.report_id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(ApiErr::not_found());
        }
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM link_replies WHERE link = ?1 AND report_id = ?2",
            params![id, req.report_id],
            |r| r.get(0),
        )?;
        if count >= limits::REPLIES_PER_REPORT {
            return Err(ApiErr::conflict(
                "this report has the most replies a server keeps",
            ));
        }
        quota_check(&s, &conn, &sp.to_string(), ct.len())?;
        // The same reply sent twice (a retry, or two devices) is kept once.
        conn.execute(
            "INSERT OR IGNORE INTO link_replies (link, report_id, reply_id, received_ms, body)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, req.report_id, req.reply_id, s.now() as i64, ct],
        )?;
        Ok(StatusCode::OK)
    })
    .await
}

/// `DELETE /v1/s/{space}/links/{id}/reports/{report}`: a household device
/// has imported (or refused) this report, so the server drops its
/// ciphertext at once (D-189). The row stays (without the body) so the
/// sender can still read replies with their report token.
pub async fn ack_report(
    State(s): State<AppState>,
    Path((space, id, report)): Path<(String, String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> R<StatusCode> {
    blocking(move || {
        let sp = space_id(&space)?;
        let me = device_of(&s, &method, &uri, &headers, &body, sp)?;
        need_writer(me.role)?;
        if !hex_id(&report) {
            return Err(ApiErr::not_found());
        }
        let conn = s.db();
        own_link(&conn, &id, &sp.to_string())?;
        conn.execute(
            "UPDATE link_reports SET body = x'', acked = 1 WHERE link = ?1 AND report_id = ?2",
            params![id, report],
        )?;
        Ok(StatusCode::OK)
    })
    .await
}

// -- anyone holding a link ---------------------------------------------------

const H_LINK_TOKEN: &str = "hw-link-token";
const H_REPORT_TOKEN: &str = "hw-report-token";

fn header<'a>(h: &'a HeaderMap, n: &str) -> &'a str {
    h.get(n).and_then(|v| v.to_str().ok()).unwrap_or("")
}

fn inactive() -> ApiErr {
    ApiErr::new(
        StatusCode::GONE,
        "link_inactive",
        "this link has been stopped or has expired",
    )
}

/// Unknown link and wrong token look the same (404), so an id alone says
/// nothing; a stopped or expired link says so (410) only to someone who
/// holds it.
struct LinkRow {
    space: String,
    kind: String,
    expires_ms: u64,
    manifest: Option<Vec<u8>>,
}

fn check_link(conn: &Connection, s: &AppState, id: &str, token: &str) -> R<LinkRow> {
    if !hex_id(id) {
        return Err(ApiErr::not_found());
    }
    type Row = (String, String, String, i64, Option<i64>, Option<Vec<u8>>);
    let row: Option<Row> = conn
        .query_row(
            "SELECT space, kind, token_hash, expires_ms, revoked_ms, manifest FROM links WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?;
    let Some((space, kind, hash, expires, revoked, manifest)) = row else {
        return Err(ApiErr::not_found());
    };
    if !token_matches(token, &hash) {
        return Err(ApiErr::not_found());
    }
    if revoked.is_some() || (expires as u64) <= s.now() {
        return Err(inactive());
    }
    Ok(LinkRow {
        space,
        kind,
        expires_ms: expires as u64,
        manifest,
    })
}

/// Check the link and its token first, then spend rate-limit budget
/// (D-189): requests to unknown links or with wrong tokens draw only on
/// their own "link-bad" buckets, so junk cannot block real link holders;
/// valid ones draw on a per-address bucket (each link also has its own
/// quota).
async fn gate(s: &AppState, ip: &str, id: &str, token: &str, bucket: &'static str) -> R<LinkRow> {
    let st = s.clone();
    let (id2, token2) = (id.to_string(), token.to_string());
    let checked = blocking(move || {
        let conn = st.db();
        check_link(&conn, &st, &id2, &token2)
    })
    .await;
    match checked {
        Ok(l) => {
            s.limit(bucket, ip)?;
            // Each link's own ceiling on page loads and reply reads, so one
            // leaked link cannot pull gigabytes or hold the database
            // (review P2). Sending has its per-day quota instead.
            if bucket == "link" {
                s.limit("link-per-link", id)?;
            }
            Ok(l)
        }
        // The token matched but the link is stopped or expired: the holder
        // is real, so this spends link budget and they see "no longer
        // active", never junk's 429 (review P7).
        Err(e) if e.status == StatusCode::GONE => {
            s.limit(bucket, ip)?;
            Err(e)
        }
        Err(e) => {
            s.limit("link-bad", ip)?;
            Err(e)
        }
    }
}

pub async fn view_link(
    State(s): State<AppState>,
    ip: ClientIp,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> R<Json<LinkView>> {
    let l = gate(&s, &ip.0, &id, header(&headers, H_LINK_TOKEN), "link").await?;
    blocking(move || {
        let m = l.manifest.ok_or_else(inactive)?;
        Ok(Json(LinkView {
            kind: l.kind,
            expires_ms: l.expires_ms,
            manifest: b64(&m),
        }))
    })
    .await
}

pub async fn submit_report(
    State(s): State<AppState>,
    ip: ClientIp,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: axum::body::Body,
) -> R<StatusCode> {
    gate(&s, &ip.0, &id, header(&headers, H_LINK_TOKEN), "link-send").await?;
    // The body is read only after the token and the rate limit (D-189).
    let body = axum::body::to_bytes(body, SUBMIT_BODY).await.map_err(|_| {
        ApiErr::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            "the report is too large",
        )
    })?;
    blocking(move || {
        let req: SubmitReport = json(&body)?;
        if !hex_id(&req.report_id) || unb64(&req.report_token_hash).map(|h| h.len()) != Ok(32) {
            return Err(ApiErr::bad("bad report"));
        }
        let ct = decode(&req.body, limits::SUBMISSION_BYTES, "report")?;
        if ct.len() < 4 + 65 + 12 + 32 + 16 || !ct.starts_with(b"HWS1") {
            return Err(ApiErr::bad("bad report"));
        }
        let conn = s.db();
        let l = check_link(&conn, &s, &id, header(&headers, H_LINK_TOKEN))?;
        let now = s.now();
        let (day, total): (i64, i64) = conn.query_row(
            "SELECT COALESCE(SUM(received_ms > ?2), 0), COUNT(*) FROM link_reports WHERE link = ?1",
            params![id, now.saturating_sub(24 * 3600 * 1000) as i64],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if day >= limits::REPORTS_PER_DAY || total >= limits::REPORTS_TOTAL {
            return Err(ApiErr::new(
                StatusCode::TOO_MANY_REQUESTS,
                "link_quota",
                "this link has had as many reports as it takes for now; please call instead, or try again tomorrow",
            ));
        }
        quota_check(&s, &conn, &l.space, ct.len())?;
        let n = conn.execute(
            "INSERT OR IGNORE INTO link_reports (link, space, report_id, token_hash, received_ms, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, l.space, req.report_id, req.report_token_hash, now as i64, ct],
        )?;
        if n == 0 {
            return Err(ApiErr::conflict("this report was already sent"));
        }
        Ok(StatusCode::CREATED)
    })
    .await
}

pub async fn report_replies(
    State(s): State<AppState>,
    ip: ClientIp,
    Path((id, report)): Path<(String, String)>,
    headers: HeaderMap,
) -> R<Json<ReplyList>> {
    gate(&s, &ip.0, &id, header(&headers, H_LINK_TOKEN), "link").await?;
    blocking(move || {
        let conn = s.db();
        if !hex_id(&report) {
            return Err(ApiErr::not_found());
        }
        let hash: Option<String> = conn
            .query_row(
                "SELECT token_hash FROM link_reports WHERE link = ?1 AND report_id = ?2",
                params![id, report],
                |r| r.get(0),
            )
            .optional()?;
        match hash {
            Some(h) if token_matches(header(&headers, H_REPORT_TOKEN), &h) => {}
            _ => return Err(ApiErr::not_found()),
        }
        let mut stmt = conn.prepare(
            "SELECT reply_id, received_ms, body FROM link_replies WHERE link = ?1 AND report_id = ?2 ORDER BY seq",
        )?;
        let replies = stmt
            .query_map(params![id, report], |r| {
                Ok(ReplyItem {
                    reply_id: r.get(0)?,
                    received_ms: r.get::<_, i64>(1)? as u64,
                    body: b64(&r.get::<_, Vec<u8>>(2)?),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Json(ReplyList { replies }))
    })
    .await
}

// -- the page ------------------------------------------------------------

const PAGE_HTML: &str = include_str!("../page/index.html");
const PAGE_JS: &str = include_str!("../page/report.js");
const CRYPTO_JS: &str = include_str!("../page/link-crypto.js");
const PAGE_CSS: &str = include_str!("../page/report.css");

/// The page's Content Security Policy (D-180): its own scripts and styles
/// only, no inline code, no frames, nothing sent anywhere but this server,
/// photos shown only from `blob:` and `data:` URLs the page makes itself.
pub const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob: data:; connect-src 'self'; form-action 'none'; frame-ancestors 'none'; base-uri 'none'";

fn page(body: &'static str, ctype: &'static str) -> Response {
    let mut r = body.into_response();
    let h = r.headers_mut();
    h.insert("content-type", HeaderValue::from_static(ctype));
    h.insert("content-security-policy", HeaderValue::from_static(CSP));
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert(
        "cross-origin-opener-policy",
        HeaderValue::from_static("same-origin"),
    );
    h.insert(
        "permissions-policy",
        HeaderValue::from_static(
            "camera=(), microphone=(), geolocation=(), payment=(), usb=(), serial=(), bluetooth=(), hid=(), midi=(), display-capture=(), clipboard-read=(), clipboard-write=()",
        ),
    );
    r
}

pub async fn page_html() -> Response {
    page(PAGE_HTML, "text/html; charset=utf-8")
}
pub async fn page_js() -> Response {
    page(PAGE_JS, "text/javascript; charset=utf-8")
}
pub async fn crypto_js() -> Response {
    page(CRYPTO_JS, "text/javascript; charset=utf-8")
}
pub async fn page_css() -> Response {
    page(PAGE_CSS, "text/css; charset=utf-8")
}
pub async fn page_redirect() -> Response {
    // `/l` to `/l/` keeps the fragment (browsers carry it across redirects).
    let mut r = StatusCode::PERMANENT_REDIRECT.into_response();
    r.headers_mut()
        .insert("location", HeaderValue::from_static("l/"));
    r
}
