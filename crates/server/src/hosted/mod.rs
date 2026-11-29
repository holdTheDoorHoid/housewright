//! Housewright hosting (Phase 11, D-195 to D-220): one deployment of the
//! sync server for many paying households.
//!
//! Off unless the server is started with `--hosted <settings.toml>`; a
//! self-hosted server is exactly as before (none of these routes exist,
//! quotas and registration work as they did).
//!
//! What hosting adds, and where it keeps it:
//!
//! * **The household's encrypted space** stays in `housewright-server.db`
//!   and `blobs/`, unchanged: ciphertext only (D-14).
//! * **Everything the operator can read** is in a separate database,
//!   `accounts.db`: the payer's e-mail address, sign-in and session
//!   hashes, the plan and billing references, and the data a household
//!   chose to share with an extra (D-16). The two are linked only by the
//!   household's opaque reference (`households.ref` to `households.space`).
//!
//! The pieces: [`accounts`] (magic-link sign-in, sessions, the account
//! page's requests), [`plans`] (trial, paid, read-only, deletion, quota),
//! [`extras`] (reminders by e-mail, push and text, AI label reading, caps),
//! [`archive`] (the full encrypted download), [`providers`] (Paddle,
//! Postmark, Twilio, Web Push, Claude, and their fakes), [`webpush`].

pub mod accounts;
pub mod archive;
pub mod config;
pub mod extras;
pub mod nanp;
pub mod plans;
pub mod providers;
pub mod webpush;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use housewright_crypto::page::{PageManifest, PageRelease};
use rusqlite::Connection;

pub use config::HostedConfig;
pub use providers::Providers;

use crate::AppState;

/// Free bytes on the disk that holds a folder (review HO-5). Injected so
/// tests can pretend the disk is full.
pub type FreeSpace = Arc<dyn Fn(&std::path::Path) -> Option<u64> + Send + Sync>;

/// The real free space: what an unprivileged process may still write.
pub fn disk_free_space() -> FreeSpace {
    Arc::new(|p: &std::path::Path| {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
            // SAFETY: `statvfs` writes only into `st`, which is a plain
            // C struct of integers, valid when zeroed; `c` is a
            // NUL-terminated path that outlives the call.
            let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
            let r = unsafe { libc::statvfs(c.as_ptr(), &mut st) };
            (r == 0).then(|| (st.f_bavail as u64).saturating_mul(st.f_frsize as u64))
        }
        #[cfg(not(unix))]
        {
            let _ = p;
            None
        }
    })
}

/// What `AppState::open` needs to run hosted.
#[derive(Clone)]
pub struct HostedSetup {
    pub cfg: HostedConfig,
    pub providers: Providers,
    pub vapid: Option<Arc<webpush::Vapid>>,
    /// Where free disk space is read (review HO-5).
    pub free_space: FreeSpace,
}

impl HostedSetup {
    /// Read the settings, the secrets they name, and the VAPID key.
    pub fn from_config(cfg: HostedConfig, data_dir: &std::path::Path) -> Result<Self, String> {
        cfg.check()?;
        std::fs::create_dir_all(data_dir).map_err(|e| format!("data folder: {e}"))?;
        let vapid = if cfg.push.enabled {
            Some(Arc::new(webpush::Vapid::load_or_create(data_dir)?))
        } else {
            None
        };
        let providers = providers::build(&cfg, vapid.clone())?;
        Ok(HostedSetup {
            cfg,
            providers,
            vapid,
            free_space: disk_free_space(),
        })
    }
}

pub(crate) struct Hosted {
    pub cfg: HostedConfig,
    pub providers: Providers,
    pub vapid: Option<Arc<webpush::Vapid>>,
    db: Mutex<Connection>,
    /// One-time download tickets: ticket hash to (space, expiry).
    pub tickets: Mutex<HashMap<String, (String, u64)>>,
    /// Archive downloads running now: a service-wide count, and which
    /// households have one (review HO-2).
    pub archive_slots: Arc<tokio::sync::Semaphore>,
    pub archive_busy: Mutex<std::collections::HashSet<String>>,
    pub page_release: PageRelease,
    /// The key for [`Hosted::keyed`] (review HO-12): a file beside the
    /// databases, never in them and never in a backup snapshot.
    hash_key: [u8; 32],
    free_space: FreeSpace,
    data_dir: std::path::PathBuf,
}

impl Hosted {
    pub(crate) fn open(setup: HostedSetup, data_dir: &std::path::Path) -> Result<Self, String> {
        let conn = Connection::open(data_dir.join("accounts.db"))
            .map_err(|e| format!("accounts database: {e}"))?;
        init_db(&conn).map_err(|e| format!("accounts database: {e}"))?;
        let page_release = match &setup.cfg.page_release_file {
            Some(p) => {
                let text =
                    std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
                let r: PageRelease =
                    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", p.display()))?;
                if r.digest != PageManifest::current().digest() {
                    return Err(format!(
                        "{}: the signed release is for a different tenant page than this server serves",
                        p.display()
                    ));
                }
                r
            }
            None => PageRelease::unsigned(PageManifest::current()),
        };
        let hash_key = load_hash_key(data_dir)?;
        let h = Hosted {
            hash_key,
            free_space: setup.free_space.clone(),
            data_dir: data_dir.to_path_buf(),
            archive_slots: Arc::new(tokio::sync::Semaphore::new(
                (setup.cfg.limits.archive_streams as usize).max(1),
            )),
            archive_busy: Mutex::new(Default::default()),
            cfg: setup.cfg,
            providers: setup.providers,
            vapid: setup.vapid,
            db: Mutex::new(conn),
            tickets: Mutex::new(HashMap::new()),
            page_release,
        };
        h.remember_old_trials()
            .map_err(|e| format!("accounts database: {e}"))?;
        Ok(h)
    }

    /// Free bytes on the data folder's disk, if known.
    pub(crate) fn free_bytes(&self) -> Option<u64> {
        (self.free_space)(&self.data_dir)
    }

    /// The first start with the `trials` table: every account that has a
    /// household has had its trial (review HO-5).
    fn remember_old_trials(&self) -> rusqlite::Result<()> {
        let conn = self.db();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM trials", [], |r| r.get(0))?;
        if n > 0 {
            return Ok(());
        }
        let emails: Vec<(String, i64)> = conn
            .prepare("SELECT a.email, h.created_ms FROM accounts a JOIN households h ON h.account = a.id")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (e, at) in emails {
            conn.execute(
                "INSERT OR IGNORE INTO trials (mailbox, at_ms) VALUES (?1, ?2)",
                rusqlite::params![self.keyed(&accounts::mailbox_key(&e)), at],
            )?;
        }
        Ok(())
    }

    /// A keyed hash (HMAC-SHA-256, hex) of an address, network, mailbox
    /// or phone number (review HO-12): what counters and sign-ins keep
    /// instead of the value. Unlike a plain hash it cannot be reversed by
    /// trying every IPv4 address or a list of e-mail addresses without the
    /// key, which is not in the databases or the backups.
    pub(crate) fn keyed(&self, s: &str) -> String {
        use hmac::{Hmac, KeyInit as _, Mac};
        let mut m = <Hmac<sha2::Sha256>>::new_from_slice(&self.hash_key).expect("any key length");
        m.update(s.as_bytes());
        housewright_crypto::encoding::hex(&m.finalize().into_bytes())
    }

    /// The accounts database. Lock order: the main database may be held
    /// while taking this one, never the other way round.
    pub(crate) fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The keyed-hash key, `hash-key` in the data folder, made at first start
/// (32 random bytes, readable by the server's user only). Losing it only
/// resets counters and the one-trial-per-mailbox memory (review HO-12).
fn load_hash_key(data_dir: &std::path::Path) -> Result<[u8; 32], String> {
    let p = data_dir.join("hash-key");
    match std::fs::read(&p) {
        Ok(b) => b
            .try_into()
            .map_err(|_| "hash-key is damaged (it must be 32 bytes)".to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let k = housewright_crypto::primitives::random::<32>().map_err(|e| e.to_string())?;
            #[cfg(unix)]
            {
                use std::io::Write as _;
                use std::os::unix::fs::OpenOptionsExt;
                let mut f = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&p)
                    .map_err(|e| format!("hash-key: {e}"))?;
                f.write_all(&k).map_err(|e| format!("hash-key: {e}"))?;
            }
            #[cfg(not(unix))]
            std::fs::write(&p, k).map_err(|e| format!("hash-key: {e}"))?;
            Ok(k)
        }
        Err(e) => Err(format!("hash-key: {e}")),
    }
}

fn init_db(conn: &Connection) -> rusqlite::Result<()> {
    let _ = conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()));
    // Deleted rows are overwritten, not left in free pages (D-213).
    conn.execute_batch("PRAGMA secure_delete = ON;")?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS accounts (
             id TEXT PRIMARY KEY, email TEXT NOT NULL UNIQUE, created_ms INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS signins (
             id TEXT PRIMARY KEY, email TEXT NOT NULL, secret_hash TEXT NOT NULL,
             token_hash TEXT UNIQUE, code_hash TEXT NOT NULL, match_number TEXT NOT NULL,
             attempts INTEGER NOT NULL DEFAULT 0, page_attempts INTEGER NOT NULL DEFAULT 0,
             state TEXT NOT NULL, created_ms INTEGER NOT NULL, expires_ms INTEGER NOT NULL,
             source TEXT NOT NULL DEFAULT '');
         CREATE TABLE IF NOT EXISTS sessions (
             token_hash TEXT PRIMARY KEY, account TEXT NOT NULL,
             created_ms INTEGER NOT NULL, expires_ms INTEGER NOT NULL);
         CREATE INDEX IF NOT EXISTS sessions_account ON sessions(account);
         CREATE TABLE IF NOT EXISTS households (
             ref TEXT PRIMARY KEY, account TEXT NOT NULL UNIQUE, space TEXT UNIQUE,
             claim_hash TEXT, state TEXT NOT NULL, period TEXT,
             trial_ends_ms INTEGER, ends_ms INTEGER, read_only_since_ms INTEGER,
             delete_at_ms INTEGER, warned1_ms INTEGER, warned2_ms INTEGER,
             paid_ever INTEGER NOT NULL DEFAULT 0, blocks INTEGER NOT NULL DEFAULT 0,
             customer TEXT, subscription TEXT, last_event_ms INTEGER NOT NULL DEFAULT 0,
             created_ms INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS counters (
             key TEXT NOT NULL, day TEXT NOT NULL, count INTEGER NOT NULL,
             PRIMARY KEY (key, day));
         CREATE TABLE IF NOT EXISTS checkouts (
             id TEXT PRIMARY KEY, household TEXT NOT NULL, what TEXT NOT NULL,
             created_ms INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS billing_flags (
             id INTEGER PRIMARY KEY AUTOINCREMENT, at_ms INTEGER NOT NULL, subscription TEXT,
             note TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS webhook_events (
             id TEXT PRIMARY KEY, received_ms INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS usage (
             household TEXT NOT NULL, month TEXT NOT NULL,
             texts INTEGER NOT NULL DEFAULT 0, labels INTEGER NOT NULL DEFAULT 0,
             fell_back INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (household, month));
         CREATE TABLE IF NOT EXISTS topups (
             household TEXT NOT NULL, kind TEXT NOT NULL, remaining INTEGER NOT NULL,
             PRIMARY KEY (household, kind));
         CREATE TABLE IF NOT EXISTS extras (
             household TEXT NOT NULL, extra TEXT NOT NULL, on_ms INTEGER NOT NULL,
             disclosure INTEGER NOT NULL, PRIMARY KEY (household, extra));
         CREATE TABLE IF NOT EXISTS destinations (
             id TEXT PRIMARY KEY, household TEXT NOT NULL, device TEXT NOT NULL,
             channel TEXT NOT NULL, address TEXT, endpoint TEXT, p256dh TEXT, auth TEXT,
             include_title INTEGER NOT NULL, verified INTEGER NOT NULL DEFAULT 0,
             code_hash TEXT, code_expires_ms INTEGER, code_attempts INTEGER NOT NULL DEFAULT 0,
             created_ms INTEGER NOT NULL);
         CREATE INDEX IF NOT EXISTS destinations_household ON destinations(household);
         CREATE TABLE IF NOT EXISTS reminders (
             id INTEGER PRIMARY KEY AUTOINCREMENT, destination TEXT NOT NULL,
             due_ms INTEGER NOT NULL, title TEXT, sent_ms INTEGER, attempts INTEGER NOT NULL DEFAULT 0);
         CREATE INDEX IF NOT EXISTS reminders_due ON reminders(sent_ms, due_ms);
         CREATE INDEX IF NOT EXISTS reminders_destination ON reminders(destination);",
    )?;
    // Lookups made on every claim, webhook and checkout (review SV-2 hand-off,
    // HO-1, HO-4): without them each is a scan of every household.
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS households_claim ON households(claim_hash);
         CREATE INDEX IF NOT EXISTS households_subscription ON households(subscription);
         CREATE INDEX IF NOT EXISTS households_customer ON households(customer);
         CREATE INDEX IF NOT EXISTS checkouts_household ON checkouts(household, created_ms);
         -- One free trial per mailbox, remembered after the account is
         -- deleted (review HO-5): only a keyed hash of the mailbox.
         CREATE TABLE IF NOT EXISTS trials (mailbox TEXT PRIMARY KEY, at_ms INTEGER NOT NULL);
         -- What each top-up transaction credited, to take back on a refund
         -- or chargeback (review HO-13).
         CREATE TABLE IF NOT EXISTS topup_credits (
             txn TEXT PRIMARY KEY, household TEXT NOT NULL, kind TEXT NOT NULL,
             amount INTEGER NOT NULL, at_ms INTEGER NOT NULL);",
    )?;
    // The checkout's address, to offer an open one again (review HO-10).
    let _ = conn.execute("ALTER TABLE checkouts ADD COLUMN url TEXT", []);
    Ok(())
}

/// A line for the operator: every alert starts `housewright-server:
/// ALERT:` so one journal filter finds them all (GO-LIVE monthly checks).
pub(crate) fn alert(msg: &str) {
    eprintln!("housewright-server: ALERT: {msg}");
}

/// [`alert`], at most `per_day` times a UTC day for `key` (so junk cannot
/// flood the journal).
pub(crate) fn alert_daily(conn: &Connection, key: &str, now: u64, per_day: u32, msg: &str) {
    if plans::bump_if_under(conn, &format!("alert:{key}"), now, per_day).unwrap_or(false) {
        alert(msg);
    }
}

/// SHA-256 of a secret, hex: what the accounts database keeps instead.
pub(crate) fn hash(s: &str) -> String {
    housewright_crypto::encoding::hex(&housewright_crypto::primitives::sha256(s.as_bytes()))
}

/// A random id or secret.
pub(crate) fn random_token<const N: usize>() -> String {
    housewright_crypto::encoding::b64(
        &housewright_crypto::primitives::random::<N>().expect("system random number generator"),
    )
}

pub(crate) fn random_hex<const N: usize>() -> String {
    housewright_crypto::encoding::hex(
        &housewright_crypto::primitives::random::<N>().expect("system random number generator"),
    )
}

/// `YYYY-MM` (UTC) and the first moment of the next month.
pub(crate) fn month_of(now_ms: u64) -> (String, u64) {
    let t = jiff::Timestamp::from_millisecond(now_ms as i64).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
    let d = t.to_zoned_datetime(jiff::tz::TimeZone::UTC).date();
    let next = if d.month() == 12 {
        jiff::civil::date(d.year() + 1, 1, 1)
    } else {
        jiff::civil::date(d.year(), d.month() + 1, 1)
    };
    let next_ms = next
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .map(|z| z.timestamp().as_millisecond() as u64)
        .unwrap_or(now_ms);
    (format!("{:04}-{:02}", d.year(), d.month()), next_ms)
}

/// A date for an e-mail ("14 January 2027").
pub(crate) fn date_words(ms: u64) -> String {
    let t = jiff::Timestamp::from_millisecond(ms as i64).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
    t.to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .strftime("%-d %B %Y")
        .to_string()
}

/// The hosted routes (merged into the main router only when hosted).
pub(crate) fn routes() -> axum::Router<AppState> {
    use axum::extract::DefaultBodyLimit;
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/v1/account/signin", post(accounts::signin_start))
        .route("/v1/account/signin/look", post(accounts::signin_look))
        .route("/v1/account/signin/confirm", post(accounts::signin_confirm))
        .route("/v1/account/signin/cancel", post(accounts::signin_cancel))
        .route("/v1/account/signin/poll", post(accounts::signin_poll))
        .route("/v1/account/signin/code", post(accounts::signin_code))
        .route("/v1/account", get(accounts::account_view))
        .route("/v1/account/signout", post(accounts::signout))
        .route("/v1/account/household", post(accounts::household_claim))
        .route("/v1/account/checkout", post(accounts::checkout))
        .route("/v1/account/blocks", post(accounts::blocks))
        .route("/v1/account/portal", post(accounts::portal))
        .route("/v1/account/cancel", post(accounts::cancel))
        .route("/v1/account/resume", post(accounts::resume))
        .route("/v1/account/delete", post(accounts::delete_account))
        .route(
            "/v1/billing/webhook",
            post(accounts::webhook).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route("/v1/archive/{ticket}", get(archive::download))
        .route("/a", get(accounts::page_redirect))
        .route("/a/", get(accounts::page_html))
        .route("/a/signin.js", get(accounts::page_js))
        .route("/a/test-checkout", get(accounts::test_checkout))
        .route("/legal/privacy", get(accounts::legal_privacy))
        .route("/legal/terms", get(accounts::legal_terms))
        .route("/l/release.json", get(page_release))
}

/// `GET /l/release.json`: the tenant page's release record (Q-42, D-216).
async fn page_release(
    axum::extract::State(s): axum::extract::State<AppState>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    match s.hosted() {
        Some(h) => axum::Json(h.page_release.clone()).into_response(),
        None => axum::http::StatusCode::NOT_FOUND.into_response(),
    }
}

impl Hosted {
    /// What `/v1/health` says about hosting.
    pub(crate) fn info(&self) -> housewright_crypto::wire::HostingInfo {
        use housewright_crypto::wire::{Caps, HostingInfo, PriceInfo};
        let c = &self.cfg;
        let p = |id: &str, label: &str| PriceInfo {
            id: id.into(),
            label: label.into(),
        };
        HostingInfo {
            seller: c.seller_name.clone(),
            trial_days: c.plan.trial_days,
            trial_gb: c.plan.trial_gb,
            paid_gb: c.plan.paid_gb,
            block_gb: c.plan.block_gb,
            read_only_days: c.plan.read_only_days,
            prices: vec![
                p("month", &c.prices.month),
                p("year", &c.prices.year),
                p("block", &c.prices.block),
                p("texts", &c.prices.texts),
                p("labels", &c.prices.labels),
            ],
            caps: Caps {
                texts: c.caps.texts,
                labels: c.caps.labels,
                trial_texts: c.caps.trial_texts,
                trial_labels: c.caps.trial_labels,
                texts_topup: c.caps.texts_topup,
                labels_topup: c.caps.labels_topup,
            },
            push_key: self.vapid.as_ref().map(|v| v.public_b64.clone()),
            privacy_url: c.url("/legal/privacy"),
            terms_url: c.url("/legal/terms"),
        }
    }
}

/// The hosted routes of one household (`/v1/s/{space}/...`), signed by
/// its devices. The main router puts them behind the same check as the
/// core household routes (review SV-3, HO-8): signature headers, clock and
/// device are checked before the body is read.
pub(crate) fn household_routes() -> axum::Router<AppState> {
    use axum::extract::DefaultBodyLimit;
    use axum::routing::{delete, get, post, put};
    axum::Router::new()
        .route("/v1/s/{space}/hosting", get(extras::hosting_view))
        .route("/v1/s/{space}/archive", post(archive::ticket))
        .route(
            "/v1/s/{space}/extras/destinations",
            get(extras::list_destinations).post(extras::add_destination),
        )
        .route(
            "/v1/s/{space}/extras/destinations/{id}",
            delete(extras::remove_destination),
        )
        .route(
            "/v1/s/{space}/extras/destinations/{id}/verify",
            post(extras::verify_destination),
        )
        .route(
            "/v1/s/{space}/extras/destinations/{id}/reminders",
            put(extras::put_reminders),
        )
        .route(
            "/v1/s/{space}/extras/labels",
            post(extras::read_label).layer(DefaultBodyLimit::max(extras::LABEL_BODY)),
        )
        .route(
            "/v1/s/{space}/extras/{extra}",
            put(extras::extra_on).delete(extras::extra_off),
        )
}

/// Run the timed work: lapses, warnings, deletions, reminders. Called
/// once a minute by the server, and directly by tests.
pub fn tick(state: &AppState) {
    if state.hosted().is_none() {
        return;
    }
    plans::tick(state);
    accounts::reconcile(state);
    extras::send_due(state);
}
