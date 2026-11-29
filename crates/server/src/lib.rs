//! `housewright-server`: the sync relay (D-14, D-89 to D-96).
//!
//! It stores and relays **only ciphertext**: households are opaque ids,
//! devices are public keys, operations are encrypted signed batches in
//! arrival order, files are encrypted blobs under keyed-hash names, key
//! envelopes are sealed to one device each, and pairing invitations are
//! sealed with a secret the server never sees. There are no accounts, no
//! e-mail addresses and no passwords: a device is its key, and every
//! request is signed by it ([`housewright_crypto::request`]).
//!
//! What the server can see is listed plainly in `docs/SECURITY.md`.
//!
//! Licensed AGPL-3.0-only.

mod handlers;
pub mod hosted;
mod limit;
pub mod links;
pub mod recalls;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use housewright_crypto::request::{H_SERVER_TIME, RequestAuth, verify_request};
use housewright_crypto::roster::DeviceRole;
use housewright_crypto::wire::{ErrorBody, ErrorInfo};
use housewright_crypto::{DeviceId, DevicePublic, MAX_CLOCK_AHEAD_MS, SpaceId};
use rusqlite::{Connection, OptionalExtension, params};

pub use limit::Limiter;

/// The server's clock, in milliseconds. Injected so tests can move it.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

pub fn system_clock() -> Clock {
    Arc::new(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    })
}

/// Largest JSON request body (operation pushes are split to fit).
pub const MAX_BODY: usize = 4 * 1024 * 1024;
/// Largest encrypted file: a 25 MB PDF (D-72) plus padding and headers.
pub const MAX_BLOB: usize = 26 * 1024 * 1024 + 8192;

#[derive(Clone)]
pub struct Config {
    pub data_dir: PathBuf,
    /// Trust `X-Forwarded-For` for rate limiting (only behind a proxy you run).
    pub behind_proxy: bool,
    /// When set, creating a household needs this token.
    pub registration_token: Option<String>,
    pub max_households: u64,
    /// Bytes one household may store (batches and files).
    pub quota_bytes: u64,
    /// Bytes one household's links may hold (manifests, reports not yet
    /// acknowledged, replies). Separate from `quota_bytes` (D-189).
    pub link_quota_bytes: u64,
    pub clock: Clock,
    /// The public recall list this server downloads and serves (D-154).
    pub recalls: recalls::RecallFeedConfig,
    /// Housewright hosting (Phase 11): `None` for a self-hosted server,
    /// which then behaves exactly as before.
    pub hosted: Option<hosted::HostedSetup>,
    /// Proxies (besides this machine) whose `X-Forwarded-For` is believed
    /// when `behind_proxy` is set (review SV-5).
    pub trusted_proxies: Vec<Cidr>,
    /// Web app origins that may add a household from a browser when
    /// registration is open (review SV-7). Unused with a token or hosted.
    pub app_origins: Vec<String>,
    /// Timeouts and how many requests may send a body at once (SV-3).
    pub http: HttpLimits,
}

/// How long a connection may take, and how many requests may be sending
/// a body at once (review SV-3). The numbers are chosen so a slow phone
/// on a poor mobile connection still finishes a 26 MB file:
#[derive(Clone, Debug)]
pub struct HttpLimits {
    /// Reading a request's headers (and, on a new connection, the first
    /// request's headers). Headers are a few hundred bytes: 15 s is many
    /// round trips even on a bad line.
    pub header_read: std::time::Duration,
    /// The longest pause between two pieces of a request body. It is
    /// reset by every piece that arrives, so a slow but moving upload is
    /// never cut off; only a stalled one is.
    pub body_idle: std::time::Duration,
    /// The whole of an ordinary request (bodies up to 4 MB): 4 MB at
    /// 128 kbit/s takes about 4.5 minutes, so 5 minutes.
    pub request: std::time::Duration,
    /// The whole of a file request (26 MB): 26 MB at 64 kbit/s takes
    /// about 55 minutes, so an hour.
    pub blob_request: std::time::Duration,
    /// Requests with a body (up to 4 MB each) handled at once; more are
    /// answered "busy" (503) at once instead of waiting. 64 bodies are at
    /// most 256 MB of memory.
    pub bodies: usize,
    /// File uploads (up to 26 MB each) handled at once; 8 are at most
    /// 210 MB of memory.
    pub blob_bodies: usize,
}

impl Default for HttpLimits {
    fn default() -> Self {
        use std::time::Duration;
        Self {
            header_read: Duration::from_secs(15),
            body_idle: Duration::from_secs(30),
            request: Duration::from_secs(5 * 60),
            blob_request: Duration::from_secs(60 * 60),
            bodies: 64,
            blob_bodies: 8,
        }
    }
}

pub use limit::Cidr;

impl Config {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            behind_proxy: false,
            registration_token: None,
            max_households: 20,
            quota_bytes: 2 * 1024 * 1024 * 1024,
            link_quota_bytes: 256 * 1024 * 1024,
            clock: system_clock(),
            recalls: recalls::RecallFeedConfig::default(),
            hosted: None,
            trusted_proxies: Vec::new(),
            app_origins: Vec::new(),
            http: HttpLimits::default(),
        }
    }
}

pub(crate) struct Inner {
    db: Mutex<Connection>,
    blob_dir: PathBuf,
    cfg: Config,
    limiter: Mutex<Limiter>,
    hosted: Option<hosted::Hosted>,
    /// Permits for requests that send a body (SV-3).
    bodies: Arc<tokio::sync::Semaphore>,
    blob_bodies: Arc<tokio::sync::Semaphore>,
}

#[derive(Clone)]
pub struct AppState(pub(crate) Arc<Inner>);

impl AppState {
    pub fn open(cfg: Config) -> Result<Self, String> {
        std::fs::create_dir_all(&cfg.data_dir).map_err(|e| format!("data folder: {e}"))?;
        let blob_dir = cfg.data_dir.join("blobs");
        std::fs::create_dir_all(&blob_dir).map_err(|e| format!("blob folder: {e}"))?;
        let conn = Connection::open(cfg.data_dir.join("housewright-server.db"))
            .map_err(|e| format!("database: {e}"))?;
        init_db(&conn).map_err(|e| format!("database: {e}"))?;
        recalls::init_db(&conn).map_err(|e| format!("database: {e}"))?;
        links::init_db(&conn).map_err(|e| format!("database: {e}"))?;
        let hosted = match cfg.hosted.clone() {
            Some(setup) => {
                // A deleted household's rows are overwritten, not left in
                // free pages (D-213). Hosted only: self-hosted is unchanged.
                conn.execute_batch("PRAGMA secure_delete = ON;")
                    .map_err(|e| format!("database: {e}"))?;
                Some(hosted::Hosted::open(setup, &cfg.data_dir)?)
            }
            None => None,
        };
        Ok(AppState(Arc::new(Inner {
            db: Mutex::new(conn),
            blob_dir,
            bodies: Arc::new(tokio::sync::Semaphore::new(cfg.http.bodies.max(1))),
            blob_bodies: Arc::new(tokio::sync::Semaphore::new(cfg.http.blob_bodies.max(1))),
            cfg,
            limiter: Mutex::new(Limiter::default()),
            hosted,
        })))
    }

    pub(crate) fn db(&self) -> MutexGuard<'_, Connection> {
        self.0.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn now(&self) -> u64 {
        (self.0.cfg.clock)()
    }

    pub(crate) fn cfg(&self) -> &Config {
        &self.0.cfg
    }

    /// One uploader's copy of a file (D-113).
    pub(crate) fn blob_copy_path(&self, space: SpaceId, name: &str, device: DeviceId) -> PathBuf {
        self.0
            .blob_dir
            .join(space.to_string())
            .join(format!("{name}.{device}"))
    }

    pub fn purge_nonces(&self) {
        let now = self.now();
        let _ = self
            .db()
            .execute("DELETE FROM nonces WHERE expires_ms < ?1", [now as i64]);
    }

    /// The minute timer's database work: expired nonces, invitations and
    /// links. Blocking; the timer runs it off the async workers (SV-1).
    pub fn purge_expired(&self) {
        self.purge_nonces();
        let _ = self.db().execute(
            "DELETE FROM invitations WHERE expires_ms < ?1",
            [self.now() as i64],
        );
        links::purge(self);
    }

    /// Would `bucket` let this address in, without spending anything?
    /// Used to refuse an address that is already over its own limit before
    /// any work is done for it (SV-2).
    pub(crate) fn limit_peek(&self, bucket: &'static str, ip: &str) -> Result<(), ApiErr> {
        let now = self.now();
        let l = self.0.limiter.lock().unwrap_or_else(|e| e.into_inner());
        if l.peek(bucket, ip, now) {
            Ok(())
        } else {
            Err(rate_limited())
        }
    }

    pub(crate) fn limit(&self, bucket: &'static str, ip: &str) -> Result<(), ApiErr> {
        let now = self.now();
        let mut l = self.0.limiter.lock().unwrap_or_else(|e| e.into_inner());
        if l.allow(bucket, ip, now) {
            Ok(())
        } else {
            Err(rate_limited())
        }
    }
}

fn rate_limited() -> ApiErr {
    ApiErr::new(
        StatusCode::TOO_MANY_REQUESTS,
        "rate_limited",
        "too many attempts; wait a minute and try again",
    )
}

fn init_db(conn: &Connection) -> rusqlite::Result<()> {
    let _ = conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()));
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS spaces (
             id TEXT PRIMARY KEY, created_ms INTEGER NOT NULL,
             roster_version INTEGER NOT NULL, epoch INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS devices (
             id TEXT PRIMARY KEY, space TEXT NOT NULL, sign BLOB NOT NULL, dh BLOB NOT NULL,
             role TEXT NOT NULL, revoked INTEGER NOT NULL DEFAULT 0,
             added_ms INTEGER NOT NULL, last_seen_ms INTEGER);
         CREATE INDEX IF NOT EXISTS devices_space ON devices(space);
         CREATE TABLE IF NOT EXISTS rosters (
             space TEXT NOT NULL, version INTEGER NOT NULL, data TEXT NOT NULL,
             PRIMARY KEY (space, version));
         CREATE TABLE IF NOT EXISTS envelopes (
             space TEXT NOT NULL, device TEXT NOT NULL, epoch INTEGER NOT NULL, data TEXT NOT NULL,
             PRIMARY KEY (space, device, epoch));
         CREATE TABLE IF NOT EXISTS anchors (space TEXT PRIMARY KEY, data BLOB NOT NULL);
         CREATE TABLE IF NOT EXISTS batches (
             space TEXT NOT NULL, seq INTEGER NOT NULL, batch_id TEXT NOT NULL,
             device TEXT NOT NULL, device_seq INTEGER NOT NULL, received_ms INTEGER NOT NULL,
             data TEXT NOT NULL,
             PRIMARY KEY (space, seq), UNIQUE (space, batch_id), UNIQUE (space, device, device_seq));
         CREATE TABLE IF NOT EXISTS blobs (
             space TEXT NOT NULL, name TEXT NOT NULL, size INTEGER NOT NULL, created_ms INTEGER NOT NULL,
             PRIMARY KEY (space, name));
         CREATE TABLE IF NOT EXISTS invitations (
             id TEXT PRIMARY KEY, space TEXT NOT NULL, created_by TEXT NOT NULL,
             expires_ms INTEGER NOT NULL, offer BLOB NOT NULL, request BLOB, reveal BLOB,
             confirm BLOB, state TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS nonces (
             device TEXT NOT NULL, nonce TEXT NOT NULL, expires_ms INTEGER NOT NULL,
             PRIMARY KEY (device, nonce));",
    )?;
    // Added after the first Phase 6 build.
    let _ = conn.execute("ALTER TABLE invitations ADD COLUMN confirm BLOB", []);
    let _ = conn.execute(
        "ALTER TABLE blobs ADD COLUMN bad INTEGER NOT NULL DEFAULT 0",
        [],
    );
    // One copy per uploading device (D-113).
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS blob_copies (
             space TEXT NOT NULL, name TEXT NOT NULL, device TEXT NOT NULL,
             size INTEGER NOT NULL, created_ms INTEGER NOT NULL,
             PRIMARY KEY (space, name, device));",
    )?;
    // The minute timer deletes expired nonces by their expiry (SV-2).
    conn.execute_batch("CREATE INDEX IF NOT EXISTS nonces_expires ON nonces(expires_ms);")?;
    init_usage(conn)?;
    Ok(())
}

/// Each household's stored bytes (batches and file copies), kept as a
/// running total so a quota check reads one row instead of adding up
/// every batch (review SV-1).
///
/// The total is kept by triggers on the two tables, in the same
/// transaction as every insert, change and delete, whoever makes it:
/// pushes and uploads here, and also hosting's archive import and
/// household deletion, and an operator's own SQL. Nothing can leave it
/// out of step. Sizes are bytes (`octet_length`), as the quota means.
fn init_usage(conn: &Connection) -> rusqlite::Result<()> {
    let existed: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'space_usage')",
        [],
        |r| r.get(0),
    )?;
    if existed {
        return Ok(());
    }
    // First start after the upgrade: create the total and its triggers,
    // and count what is already stored once, all in one transaction.
    conn.execute_batch(
        "BEGIN IMMEDIATE;
         CREATE TABLE space_usage (space TEXT PRIMARY KEY, bytes INTEGER NOT NULL);
         CREATE TRIGGER space_usage_batch_add AFTER INSERT ON batches BEGIN
             INSERT INTO space_usage (space, bytes) VALUES (NEW.space, octet_length(NEW.data))
             ON CONFLICT(space) DO UPDATE SET bytes = bytes + excluded.bytes;
         END;
         CREATE TRIGGER space_usage_batch_del AFTER DELETE ON batches BEGIN
             UPDATE space_usage SET bytes = bytes - octet_length(OLD.data) WHERE space = OLD.space;
         END;
         CREATE TRIGGER space_usage_batch_upd AFTER UPDATE OF space, data ON batches BEGIN
             UPDATE space_usage SET bytes = bytes - octet_length(OLD.data) WHERE space = OLD.space;
             INSERT INTO space_usage (space, bytes) VALUES (NEW.space, octet_length(NEW.data))
             ON CONFLICT(space) DO UPDATE SET bytes = bytes + excluded.bytes;
         END;
         CREATE TRIGGER space_usage_copy_add AFTER INSERT ON blob_copies BEGIN
             INSERT INTO space_usage (space, bytes) VALUES (NEW.space, NEW.size)
             ON CONFLICT(space) DO UPDATE SET bytes = bytes + excluded.bytes;
         END;
         CREATE TRIGGER space_usage_copy_del AFTER DELETE ON blob_copies BEGIN
             UPDATE space_usage SET bytes = bytes - OLD.size WHERE space = OLD.space;
         END;
         CREATE TRIGGER space_usage_copy_upd AFTER UPDATE OF space, size ON blob_copies BEGIN
             UPDATE space_usage SET bytes = bytes - OLD.size WHERE space = OLD.space;
             INSERT INTO space_usage (space, bytes) VALUES (NEW.space, NEW.size)
             ON CONFLICT(space) DO UPDATE SET bytes = bytes + excluded.bytes;
         END;
         CREATE TRIGGER space_usage_space_del AFTER DELETE ON spaces BEGIN
             DELETE FROM space_usage WHERE space = OLD.id;
         END;
         INSERT INTO space_usage (space, bytes)
             SELECT space, SUM(n) FROM (
                 SELECT space, octet_length(data) AS n FROM batches
                 UNION ALL SELECT space, size AS n FROM blob_copies)
             GROUP BY space;
         COMMIT;",
    )
}

/// Bytes a household stores (batches and file copies): one row (SV-1).
pub(crate) fn space_usage(conn: &Connection, space: &str) -> rusqlite::Result<u64> {
    let n: Option<i64> = conn
        .query_row(
            "SELECT bytes FROM space_usage WHERE space = ?1",
            [space],
            |r| r.get(0),
        )
        .optional()?;
    Ok(n.unwrap_or(0).max(0) as u64)
}

/// An error as the client sees it: a status and `{"error": {...}}`.
#[derive(Debug)]
pub struct ApiErr {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    pub server_time_ms: Option<u64>,
}

impl ApiErr {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            server_time_ms: None,
        }
    }
    pub fn bad(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid", message)
    }
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, "forbidden", message)
    }
    pub fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", "not found")
    }
    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, "conflict", message)
    }
}

impl From<rusqlite::Error> for ApiErr {
    fn from(e: rusqlite::Error) -> Self {
        // Never echo data; the message names only the kind of failure.
        eprintln!("housewright-server: database error: {e}");
        ApiErr::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "storage error",
        )
    }
}

impl From<housewright_crypto::CryptoError> for ApiErr {
    fn from(e: housewright_crypto::CryptoError) -> Self {
        ApiErr::bad(e.to_string())
    }
}

impl IntoResponse for ApiErr {
    fn into_response(self) -> Response {
        let body = ErrorBody {
            error: ErrorInfo {
                code: self.code.into(),
                message: self.message,
                server_time_ms: self.server_time_ms,
            },
        };
        (self.status, axum::Json(body)).into_response()
    }
}

/// A device that signed this request.
#[derive(Clone, Debug)]
pub(crate) struct Authed {
    pub id: DeviceId,
    pub role: DeviceRole,
}

pub(crate) struct DeviceRow {
    pub public: DevicePublic,
    pub space: SpaceId,
    pub role: DeviceRole,
    pub revoked: bool,
}

pub(crate) fn load_device(conn: &Connection, id: DeviceId) -> Result<Option<DeviceRow>, ApiErr> {
    type Row = (String, Vec<u8>, Vec<u8>, String, i64);
    let row: Option<Row> = conn
        .query_row(
            "SELECT space, sign, dh, role, revoked FROM devices WHERE id = ?1",
            [id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((space, sign, dh, role, revoked)) = row else {
        return Ok(None);
    };
    let corrupt = || {
        ApiErr::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "storage error",
        )
    };
    Ok(Some(DeviceRow {
        public: DevicePublic {
            id,
            sign: sign.try_into().map_err(|_| corrupt())?,
            dh: dh.try_into().map_err(|_| corrupt())?,
        },
        space: space.parse().map_err(|_| corrupt())?,
        role: DeviceRole::parse(&role).ok_or_else(corrupt)?,
        revoked: revoked != 0,
    }))
}

/// Check the request signature, the clock window and the nonce; return
/// the device. `known` supplies the key for a device that is registering
/// itself in this very request (creating a household).
pub(crate) fn authenticate(
    state: &AppState,
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
    body: &[u8],
    known: Option<&DevicePublic>,
) -> Result<Option<(RequestAuth, Option<DeviceRow>)>, ApiErr> {
    authenticate_in(state, method, uri, headers, body, known, None)
}

fn unsigned() -> ApiErr {
    ApiErr::new(
        StatusCode::UNAUTHORIZED,
        "unauthorized",
        "bad signature headers",
    )
}

fn unknown_device() -> ApiErr {
    ApiErr::new(
        StatusCode::UNAUTHORIZED,
        "unknown_device",
        "this device is not part of a household on this server",
    )
}

fn other_household() -> ApiErr {
    ApiErr::forbidden("this device belongs to another household")
}

/// The signature headers and the clock window: everything that can be
/// checked without the database or the body.
fn auth_headers(state: &AppState, headers: &HeaderMap) -> Result<Option<RequestAuth>, ApiErr> {
    let get = |n: &str| headers.get(n).and_then(|v| v.to_str().ok());
    if get(housewright_crypto::request::H_DEVICE).is_none() {
        return Ok(None);
    }
    let auth = RequestAuth::from_headers(get).map_err(|_| unsigned())?;
    let now = state.now();
    if auth.time_ms.abs_diff(now) > MAX_CLOCK_AHEAD_MS {
        let mut e = ApiErr::new(
            StatusCode::UNAUTHORIZED,
            "clock_skew",
            "this device's clock is more than five minutes from the server's",
        );
        e.server_time_ms = Some(now);
        return Err(e);
    }
    Ok(Some(auth))
}

/// [`authenticate`], and with `space` also that the device belongs to
/// that household, checked before the nonce is stored: a request that is
/// refused leaves nothing behind (SV-2).
///
/// The database lock is held only for the two short lookups, never while
/// the body is hashed or the signature checked (SV-1): a 26 MB body takes
/// tens of milliseconds to hash, and every other request waits for the
/// lock.
fn authenticate_in(
    state: &AppState,
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
    body: &[u8],
    known: Option<&DevicePublic>,
    space: Option<SpaceId>,
) -> Result<Option<(RequestAuth, Option<DeviceRow>)>, ApiErr> {
    let Some(auth) = auth_headers(state, headers)? else {
        return Ok(None);
    };
    let row = load_device(&state.db(), auth.device)?;
    let public = match (&row, known) {
        (Some(r), _) => r.public.clone(),
        (None, Some(k)) if k.id == auth.device => k.clone(),
        (None, _) => return Err(unknown_device()),
    };
    let path = uri.path_and_query().map(|p| p.as_str()).unwrap_or("/");
    verify_request(&public, &auth, method.as_str(), path, body).map_err(|_| {
        ApiErr::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "signature did not verify",
        )
    })?;
    if let Some(r) = &row
        && r.revoked
    {
        return Err(ApiErr::new(
            StatusCode::FORBIDDEN,
            "revoked",
            "this device has been removed from the household",
        ));
    }
    if let (Some(r), Some(sp)) = (&row, space)
        && r.space != sp
    {
        return Err(other_household());
    }
    // Replay protection: each nonce once per device within the window.
    // (Expired nonces are deleted by a timer; see `serve`.)
    let now = state.now();
    let conn = state.db();
    let fresh = conn.execute(
        "INSERT OR IGNORE INTO nonces (device, nonce, expires_ms) VALUES (?1, ?2, ?3)",
        params![
            auth.device.to_string(),
            housewright_crypto::encoding::hex(&auth.nonce),
            (auth.time_ms + 2 * MAX_CLOCK_AHEAD_MS) as i64
        ],
    )?;
    if fresh == 0 {
        return Err(ApiErr::new(
            StatusCode::UNAUTHORIZED,
            "replay",
            "this request was already received",
        ));
    }
    if row.is_some() {
        conn.execute(
            "UPDATE devices SET last_seen_ms = ?2 WHERE id = ?1 AND (last_seen_ms IS NULL OR last_seen_ms < ?3)",
            params![auth.device.to_string(), now as i64, now.saturating_sub(30_000) as i64],
        )?;
    }
    Ok(Some((auth, row)))
}

/// Authenticate a registered device of `space`.
pub(crate) fn device_of(
    state: &AppState,
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
    body: &[u8],
    space: SpaceId,
) -> Result<Authed, ApiErr> {
    let Some((auth, Some(row))) =
        authenticate_in(state, method, uri, headers, body, None, Some(space))?
    else {
        return Err(ApiErr::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "sign this request",
        ));
    };
    Ok(Authed {
        id: auth.device,
        role: row.role,
    })
}

/// Before a household route reads its body (review SV-3): the signature
/// headers are there, the time is in the window, and the device exists
/// and belongs to the household in the path. Junk and unknown devices are
/// refused here with the same answers the full check gives, before a byte
/// of the body is buffered. The full check (signature over the body,
/// nonce, revocation) still runs in the handler. A removed device is let
/// through: only a valid signature may learn that it was removed.
async fn precheck(
    axum::extract::State(state): axum::extract::State<AppState>,
    params: axum::extract::RawPathParams,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let space = params
        .iter()
        .find(|(k, _)| *k == "space")
        .and_then(|(_, v)| v.parse::<SpaceId>().ok());
    let Some(space) = space else {
        return ApiErr::not_found().into_response();
    };
    let auth = match auth_headers(&state, req.headers()) {
        Ok(Some(a)) => a,
        Ok(None) => {
            return ApiErr::new(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "sign this request",
            )
            .into_response();
        }
        Err(e) => return e.into_response(),
    };
    let st = state.clone();
    let row = tokio::task::spawn_blocking(move || load_device(&st.db(), auth.device)).await;
    match row {
        Ok(Ok(Some(r))) if r.space == space => next.run(req).await,
        Ok(Ok(Some(_))) => other_household().into_response(),
        Ok(Ok(None)) => unknown_device().into_response(),
        Ok(Err(e)) => e.into_response(),
        Err(_) => {
            ApiErr::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", "busy").into_response()
        }
    }
}

/// At most so many requests with a body at once (review SV-3). A request
/// that declares no body (most GETs) never waits for a permit, so health
/// checks, pulls and the link page answer however busy uploads are. When
/// none is free the answer is "busy" at once: a client tries again at its
/// next sync, and nothing queues up in memory.
async fn body_permit(
    sem: Arc<tokio::sync::Semaphore>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    use axum::body::HttpBody;
    // Hyper reports a body of known length exactly (0 for none) and a
    // chunked one as unknown: only a known-empty body skips the permit.
    if req.body().size_hint().exact() == Some(0) {
        return next.run(req).await;
    }
    match sem.try_acquire_owned() {
        Ok(permit) => {
            let res = next.run(req).await;
            drop(permit);
            res
        }
        Err(_) => {
            let mut r = ApiErr::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "busy",
                "the server is busy; try again in a moment",
            )
            .into_response();
            r.headers_mut()
                .insert("retry-after", HeaderValue::from_static("5"));
            r
        }
    }
}

async fn server_time(
    axum::extract::State(state): axum::extract::State<AppState>,
    mut res: Response,
) -> Response {
    if let Ok(v) = HeaderValue::from_str(&state.now().to_string()) {
        res.headers_mut().insert(H_SERVER_TIME, v);
    }
    let h = res.headers_mut();
    h.insert("cache-control", HeaderValue::from_static("no-store"));
    // Every answer, API, file, error or 404 (review SV-6): never sniffed
    // as something else, never framed. A page (the link page, hosting's
    // pages) sets its own policy, which is kept; everything else gets one
    // that allows nothing, so a stored file can never run as a page.
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    if !h.contains_key("x-frame-options") {
        h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    }
    if !h.contains_key("content-security-policy") {
        h.insert(
            "content-security-policy",
            HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'; sandbox"),
        );
    }
    res
}

/// May a web page from `origin` call this route from a browser? Every
/// route but one: any origin, since authentication is a signature in
/// headers, never a cookie, and the web app can be served from anywhere.
/// The exception (review SV-7): adding a household on a server with open
/// registration, where the request needs no secret at all, so any web
/// page a person on the home network opens could fill the server. There
/// only the origins in `--app-origin` may.
fn cors_allows(cfg: &Config, origin: &HeaderValue, path: &str) -> bool {
    // Hosted (review HO-7): starting a sign-in sends an e-mail to any
    // address, so only the app's own origins may start one from a
    // browser: the Tauri app's, the web app's (`--app-origin`) and the
    // hosting page's own. Native requests carry no Origin and are not
    // affected; every other route stays open as above.
    if let Some(h) = &cfg.hosted
        && path.trim_end_matches('/').ends_with("/v1/account/signin")
    {
        let o = origin.to_str().unwrap_or("");
        let own = url::Url::parse(&h.cfg.public_url)
            .map(|u| u.origin().ascii_serialization())
            .unwrap_or_default();
        return [
            "tauri://localhost",
            "http://tauri.localhost",
            "https://tauri.localhost",
        ]
        .iter()
        .any(|a| a.eq_ignore_ascii_case(o))
            || own.eq_ignore_ascii_case(o)
            || cfg
                .app_origins
                .iter()
                .any(|a| a.trim_end_matches('/').eq_ignore_ascii_case(o));
    }
    let open_registration = cfg.registration_token.is_none() && cfg.hosted.is_none();
    if !open_registration || !path.trim_end_matches('/').ends_with("/v1/spaces") {
        return true;
    }
    let o = origin.to_str().unwrap_or("");
    cfg.app_origins
        .iter()
        .any(|a| a.trim_end_matches('/').eq_ignore_ascii_case(o))
}

/// The HTTP routes, relative to the server's base path.
pub fn router(state: AppState) -> Router {
    use handlers::*;
    use tower_http::timeout::{RequestBodyTimeoutLayer, TimeoutLayer};
    let cfg = state.cfg().clone();
    let limits = cfg.http.clone();
    let cors = tower_http::cors::CorsLayer::new()
        .allow_origin(tower_http::cors::AllowOrigin::predicate(
            move |origin, parts| cors_allows(&cfg, origin, parts.uri.path()),
        ))
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        .allow_headers(tower_http::cors::Any)
        .expose_headers({
            let mut h = vec![
                axum::http::HeaderName::from_static(H_SERVER_TIME),
                axum::http::HeaderName::from_static("hw-copies"),
            ];
            // Hosted: the web app checks the tenant page's CSP header (D-216),
            // which a browser hides from another origin unless exposed.
            if state.hosted().is_some() {
                h.push(axum::http::HeaderName::from_static(
                    "content-security-policy",
                ));
            }
            h
        });
    let bodies = state.0.bodies.clone();
    let blob_bodies = state.0.blob_bodies.clone();
    let permit = move |sem: Arc<tokio::sync::Semaphore>| {
        axum::middleware::from_fn(move |req, next| body_permit(sem.clone(), req, next))
    };
    let precheck = axum::middleware::from_fn_with_state(state.clone(), precheck);
    let timeout = |d| TimeoutLayer::with_status_code(StatusCode::REQUEST_TIMEOUT, d);
    let link_send = Router::new()
        .route("/v1/l/{id}/reports", post(links::submit_report))
        .layer(DefaultBodyLimit::max(links::SUBMIT_BODY))
        .layer(permit(bodies.clone()))
        .layer(timeout(limits.request));
    let blobs = Router::new()
        .route("/v1/s/{space}/blobs/{name}", put(put_blob).get(get_blob))
        .layer(DefaultBodyLimit::max(MAX_BLOB))
        .layer(permit(blob_bodies))
        .route_layer(precheck.clone())
        .layer(timeout(limits.blob_request));
    // Every household route: the device is checked before its body is
    // read (SV-3).
    let household = Router::new()
        .merge(if state.hosted().is_some() {
            hosted::household_routes()
        } else {
            Router::new()
        })
        .route("/v1/s/{space}/roster", get(get_roster).post(update_roster))
        .route("/v1/s/{space}/keys", get(get_keys))
        .route("/v1/s/{space}/ops", get(pull_ops).post(push_ops))
        .route("/v1/s/{space}/blobs/missing", post(missing_blobs))
        .route("/v1/s/{space}/blobs/{name}/bad", post(report_bad_blob))
        .route("/v1/s/{space}/devices", get(list_devices))
        .route("/v1/s/{space}/chain/{device}", get(chain_head))
        .route("/v1/s/{space}/chain/{device}/{seq}", get(chain_batch))
        .route("/v1/s/{space}/invitations", post(create_invitation))
        .route(
            "/v1/s/{space}/invitations/{id}",
            get(invitation_state).delete(cancel_invitation),
        )
        .route(
            "/v1/s/{space}/invitations/{id}/reveal",
            post(reveal_invitation),
        )
        // Report and job links (Phase 12, D-180).
        .route("/v1/s/{space}/links", post(links::create_link))
        .route("/v1/s/{space}/links/inbox", get(links::inbox))
        .route(
            "/v1/s/{space}/links/{id}",
            put(links::update_link).delete(links::revoke_link),
        )
        .route("/v1/s/{space}/links/{id}/replies", post(links::post_reply))
        .route(
            "/v1/s/{space}/links/{id}/reports/{report}",
            axum::routing::delete(links::ack_report),
        )
        .route_layer(precheck);
    Router::new()
        .route("/v1/health", get(health))
        .route("/v1/spaces", post(create_space))
        .route("/v1/invitations/{id}", get(view_invitation))
        .route("/v1/invitations/{id}/join", post(join_invitation))
        .route("/v1/invitations/{id}/abort", post(abort_invitation))
        .route("/v1/invitations/{id}/confirm", post(confirm_invitation))
        .route("/v1/recovery", get(recovery))
        .route("/v1/recalls", get(recalls::recall_feed))
        .route("/v1/l/{id}", get(links::view_link))
        .route("/v1/l/{id}/reports/{report}", get(links::report_replies))
        .route("/l", get(links::page_redirect))
        .route("/l/", get(links::page_html))
        .route("/l/report.js", get(links::page_js))
        .route("/l/link-crypto.js", get(links::crypto_js))
        .route("/l/report.css", get(links::page_css))
        .merge(household)
        .merge(if state.hosted().is_some() {
            hosted::routes()
        } else {
            Router::new()
        })
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(permit(bodies))
        .layer(timeout(limits.request))
        .merge(blobs)
        .merge(link_send)
        // A request body that stops arriving for this long ends the
        // request; the timer restarts with every piece received (SV-3).
        .layer(RequestBodyTimeoutLayer::new(limits.body_idle))
        .layer(axum::middleware::map_response_with_state(
            state.clone(),
            server_time,
        ))
        .layer(cors)
        .with_state(state)
}

/// Mount the routes under a base path ("" or "/housewright").
pub fn app(state: AppState, base_path: &str) -> Router {
    let base = base_path.trim_end_matches('/');
    if base.is_empty() {
        router(state)
    } else {
        Router::new().nest(base, router(state))
    }
}

/// How the server listens.
pub enum Listen {
    Plain(SocketAddr),
    Tls {
        addr: SocketAddr,
        cert: PathBuf,
        key: PathBuf,
    },
}

/// The minute timer, the hosting timer and the recall downloader.
fn spawn_timers(state: &AppState) {
    // Expired nonces, invitations and links go once a minute (L5), off
    // the async workers: the database lock may be busy (SV-1).
    let st = state.clone();
    tokio::spawn(async move {
        let mut t = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            t.tick().await;
            let s2 = st.clone();
            let _ = tokio::task::spawn_blocking(move || s2.purge_expired()).await;
        }
    });
    // Hosting's timed work: lapses, warnings, deletions, reminders.
    if state.hosted().is_some() {
        let st = state.clone();
        tokio::spawn(async move {
            let mut t = tokio::time::interval(std::time::Duration::from_secs(60));
            loop {
                t.tick().await;
                let s2 = st.clone();
                let _ = tokio::task::spawn_blocking(move || hosted::tick(&s2)).await;
            }
        });
    }
    // The public recall list, on its own schedule (D-154).
    if state.cfg().recalls.enabled {
        tokio::spawn(recalls::run(
            state.clone(),
            std::sync::Arc::new(recalls::UreqFetch::default()),
        ));
    }
}

/// Header timeouts on a connection (review SV-3): a client gets
/// `header_read` for each request's headers, including the very first
/// request on a new connection and the next one on a kept-alive
/// connection, so a connection that sends nothing is closed.
fn http_timeouts<A, Acc>(server: &mut axum_server::Server<A, Acc>, limits: &HttpLimits)
where
    A: axum_server::Address,
{
    server
        .http_builder()
        .http1()
        .header_read_timeout(limits.header_read);
}

/// Serve plain HTTP on a listener that is already bound, with the same
/// connection limits as [`serve`] but without its timers or signal
/// handling (for tests that need real sockets and timeouts). Runs until
/// its runtime stops.
pub async fn serve_listener(
    state: AppState,
    base_path: &str,
    listener: std::net::TcpListener,
) -> Result<(), String> {
    let limits = state.cfg().http.clone();
    let app = app(state, base_path).into_make_service_with_connect_info::<SocketAddr>();
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("listener: {e}"))?;
    let mut server = axum_server::from_tcp(listener).map_err(|e| format!("listener: {e}"))?;
    http_timeouts(&mut server, &limits);
    server
        .first_request_timeout(limits.header_read)
        .serve(app)
        .await
        .map_err(|e| format!("serve: {e}"))
}

/// Run until Ctrl-C or SIGTERM.
pub async fn serve(state: AppState, base_path: &str, listen: Listen) -> Result<(), String> {
    spawn_timers(&state);
    let limits = state.cfg().http.clone();
    let app = app(state, base_path).into_make_service_with_connect_info::<SocketAddr>();
    let handle = axum_server::Handle::new();
    let h2 = handle.clone();
    tokio::spawn(async move {
        shutdown_signal().await;
        h2.graceful_shutdown(Some(std::time::Duration::from_secs(10)));
    });
    match listen {
        Listen::Plain(addr) => {
            let mut server = axum_server::bind(addr);
            http_timeouts(&mut server, &limits);
            server
                .first_request_timeout(limits.header_read)
                .handle(handle)
                .serve(app)
                .await
                .map_err(|e| format!("listen on {addr}: {e}"))
        }
        Listen::Tls { addr, cert, key } => {
            let _ = rustls::crypto::ring::default_provider().install_default();
            let tls = axum_server::tls_rustls::RustlsConfig::from_pem_file(&cert, &key)
                .await
                .map_err(|e| format!("TLS certificate or key: {e}"))?;
            let mut server = axum_server::bind_rustls(addr, tls);
            http_timeouts(&mut server, &limits);
            server
                .first_request_timeout(limits.header_read)
                .handle(handle)
                .serve(app)
                .await
                .map_err(|e| format!("listen on {addr}: {e}"))
        }
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = term => {},
    }
}

/// The registration token kept in the data folder, made on first use
/// (16 random bytes as Base32). Only the owner of the folder can read it.
pub fn stored_token(data_dir: &Path) -> Result<String, String> {
    std::fs::create_dir_all(data_dir).map_err(|e| format!("data folder: {e}"))?;
    let p = data_dir.join("registration-token");
    if let Ok(t) = std::fs::read_to_string(&p) {
        let t = t.trim().to_string();
        if !t.is_empty() {
            return Ok(t);
        }
    }
    let raw = housewright_crypto::primitives::random::<15>().map_err(|e| e.to_string())?;
    let t = housewright_crypto::encoding::group(&housewright_crypto::encoding::base32(&raw), 4);
    std::fs::write(&p, format!("{t}\n")).map_err(|e| format!("writing the token: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
    }
    Ok(t)
}

/// For tests: the data directory's files, to check they hold no plaintext.
pub fn data_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// Copy the databases consistently into `out` (for backups; the server
/// may keep running). `blobs/` is backed up as it is: files are written
/// under a temporary name and renamed, so a copy never holds half a file.
pub fn snapshot(data_dir: &Path, out: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    for name in ["housewright-server.db", "accounts.db"] {
        let src = data_dir.join(name);
        if !src.exists() {
            continue;
        }
        let dst = out.join(name);
        let _ = std::fs::remove_file(&dst);
        let conn = Connection::open(&src).map_err(|e| format!("{name}: {e}"))?;
        conn.execute("VACUUM INTO ?1", [dst.to_string_lossy().as_ref()])
            .map_err(|e| format!("{name}: {e}"))?;
        if name == "accounts.db" {
            // Sign-ins and rate counters are short-lived records of who
            // asked from where; backups keep months, so they are left out
            // (review HO-12). Deleted with secure_delete, then vacuumed,
            // so no free page of the copy holds them.
            let copy = Connection::open(&dst).map_err(|e| format!("{name}: {e}"))?;
            copy.execute_batch(
                "PRAGMA secure_delete = ON; DELETE FROM signins; DELETE FROM counters; VACUUM;",
            )
            .map_err(|e| format!("{name}: {e}"))?;
        }
    }
    // `hash-key` is deliberately not copied (review HO-12): the keyed
    // hashes in the copy cannot be checked against a list of addresses.
    for name in ["registration-token", "vapid-key"] {
        let src = data_dir.join(name);
        if src.exists() {
            std::fs::copy(&src, out.join(name)).map_err(|e| format!("{name}: {e}"))?;
        }
    }
    Ok(())
}
