//! A household's plan (D-196, D-198, D-201, D-213): trial, paid, past due,
//! read-only after a lapse, deleted; the quota that follows from it; the
//! timed work (trials ending, warnings, deletion); and deleting a
//! household's encrypted copy for real.
//!
//! States:
//!
//! * `trial`: 30 days, no card, 2 GB (Owner, D-201).
//! * `active`: paid; 25 GB plus purchased blocks (Owner, D-196).
//! * `past_due`: Paddle is retrying a payment; everything keeps working
//!   (D-209).
//! * `read_only`: the trial ended unpaid, or the plan ended. Devices keep
//!   working on their own copies; the server copy can be read and
//!   downloaded but not changed; extras stop. Two warning e-mails; after
//!   60 days the encrypted copy is deleted (Owner, D-199).
//! * `deleted`: nothing of the household is left on the server. The
//!   account may start again with a plan (one trial per account).

use axum::http::StatusCode;
use rusqlite::{Connection, OptionalExtension, params};

use super::providers::Email;
use super::{Hosted, HostedConfig, date_words, month_of};
use crate::{ApiErr, AppState};

#[derive(Clone, Debug)]
pub(crate) struct Plan {
    pub r#ref: String,
    pub account: String,
    pub space: Option<String>,
    pub state: String,
    pub period: Option<String>,
    pub trial_ends_ms: Option<u64>,
    pub ends_ms: Option<u64>,
    pub read_only_since_ms: Option<u64>,
    pub delete_at_ms: Option<u64>,
    pub paid_ever: bool,
    pub blocks: u32,
    pub customer: Option<String>,
    pub subscription: Option<String>,
    pub last_event_ms: u64,
}

const COLS: &str = "ref, account, space, state, period, trial_ends_ms, ends_ms, read_only_since_ms, delete_at_ms, paid_ever, blocks, customer, subscription, last_event_ms";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Plan> {
    let u = |i: usize| -> rusqlite::Result<Option<u64>> {
        Ok(r.get::<_, Option<i64>>(i)?.map(|v| v as u64))
    };
    Ok(Plan {
        r#ref: r.get(0)?,
        account: r.get(1)?,
        space: r.get(2)?,
        state: r.get(3)?,
        period: r.get(4)?,
        trial_ends_ms: u(5)?,
        ends_ms: u(6)?,
        read_only_since_ms: u(7)?,
        delete_at_ms: u(8)?,
        paid_ever: r.get::<_, i64>(9)? != 0,
        blocks: r.get::<_, i64>(10)?.max(0) as u32,
        customer: r.get(11)?,
        subscription: r.get(12)?,
        last_event_ms: r.get::<_, i64>(13)?.max(0) as u64,
    })
}

fn one(conn: &Connection, wher: &str, v: &str) -> rusqlite::Result<Option<Plan>> {
    conn.query_row(
        &format!("SELECT {COLS} FROM households WHERE {wher} = ?1"),
        [v],
        row,
    )
    .optional()
}

pub(crate) fn by_space(conn: &Connection, space: &str) -> rusqlite::Result<Option<Plan>> {
    one(conn, "space", space)
}
pub(crate) fn by_ref(conn: &Connection, r: &str) -> rusqlite::Result<Option<Plan>> {
    one(conn, "ref", r)
}
pub(crate) fn by_account(conn: &Connection, a: &str) -> rusqlite::Result<Option<Plan>> {
    one(conn, "account", a)
}

/// Writes (changes, files, links, extras) are allowed in these states.
pub(crate) fn writable(p: &Plan) -> bool {
    matches!(p.state.as_str(), "trial" | "active" | "past_due")
}

/// Extras run in these states.
pub(crate) fn extras_run(p: &Plan) -> bool {
    writable(p)
}

pub(crate) fn quota(cfg: &HostedConfig, p: &Plan) -> u64 {
    let paid = matches!(p.state.as_str(), "active" | "past_due")
        || (p.state == "read_only" && p.paid_ever);
    if paid {
        HostedConfig::gb(cfg.plan.paid_gb)
            .saturating_add(HostedConfig::gb(cfg.plan.block_gb).saturating_mul(p.blocks as u64))
    } else {
        HostedConfig::gb(cfg.plan.trial_gb)
    }
}

pub(crate) fn read_only_err() -> ApiErr {
    ApiErr::new(
        StatusCode::FORBIDDEN,
        "read_only",
        "Housewright hosting is paused for this household, so the server copy is read-only. Your devices keep everything and keep working; choose a plan in Settings, Sync to carry on syncing.",
    )
}

impl AppState {
    pub(crate) fn hosted(&self) -> Option<&Hosted> {
        self.0.hosted.as_ref()
    }

    /// The most this household may store (D-196, D-201); the server's one
    /// setting when self-hosted.
    pub(crate) fn quota_for(&self, space: &str) -> u64 {
        let Some(h) = self.hosted() else {
            return self.cfg().quota_bytes;
        };
        match by_space(&h.db(), space) {
            Ok(Some(p)) => quota(&h.cfg, &p),
            _ => 0,
        }
    }

    /// Refuse a write while the household's plan is read-only (D-199).
    /// Always allowed when self-hosted.
    pub(crate) fn write_check(&self, space: &str) -> Result<(), ApiErr> {
        let Some(h) = self.hosted() else {
            return Ok(());
        };
        let p = match by_space(&h.db(), space)? {
            Some(p) if writable(&p) => p,
            Some(_) => return Err(read_only_err()),
            None => return Err(ApiErr::not_found()),
        };
        disk_check(h, &p, self.now())
    }
}

/// The free-disk watermark (review HO-5): below `trial_min_free_gb` trial
/// households can no longer add data, below `min_free_gb` nobody can. Each
/// first refusal of a day logs an ALERT. Free space that cannot be read
/// refuses nothing.
fn disk_check(h: &Hosted, p: &Plan, now: u64) -> Result<(), ApiErr> {
    let Some(free) = h.free_bytes() else {
        return Ok(());
    };
    let paid = matches!(p.state.as_str(), "active" | "past_due");
    let lim = &h.cfg.limits;
    let (mark, who) = if paid {
        (HostedConfig::gb(lim.min_free_gb), "every household")
    } else {
        (HostedConfig::gb(lim.trial_min_free_gb), "trial households")
    };
    if free >= mark {
        return Ok(());
    }
    super::alert_daily(
        &h.db(),
        if paid { "disk_all" } else { "disk_trial" },
        now,
        1,
        &format!(
            "the disk is nearly full ({} MB free): {who} can no longer add data; add storage",
            free / (1024 * 1024)
        ),
    );
    Err(ApiErr::new(
        StatusCode::INSUFFICIENT_STORAGE,
        "server_full",
        "Housewright hosting is short of space just now, so this change was not stored on the server. Your device keeps it and will send it later; nothing is lost.",
    ))
}

/// Whether `claim` can still create a household: a cheap lookup made
/// before any other work on a request to create one (review SV-2).
pub(crate) fn claim_open(h: &Hosted, claim: &str) -> Result<bool, ApiErr> {
    if claim.is_empty() {
        return Ok(false);
    }
    Ok(h.db().query_row(
        "SELECT EXISTS(SELECT 1 FROM households WHERE claim_hash = ?1 AND space IS NULL AND state IN ('trial', 'active', 'past_due'))",
        [super::hash(claim)],
        |r| r.get(0),
    )?)
}

/// Bind a new household's space to the plan whose claim this is. Returns
/// the plan's reference (to undo with [`unclaim`] if creating fails).
pub(crate) fn claim(h: &Hosted, claim: &str, space: &str) -> Result<String, ApiErr> {
    let conn = h.db();
    let hash = super::hash(claim);
    let r: Option<String> = conn
        .query_row(
            "SELECT ref FROM households WHERE claim_hash = ?1 AND space IS NULL AND state IN ('trial', 'active', 'past_due')",
            [&hash],
            |r| r.get(0),
        )
        .optional()?;
    let Some(r) = r else {
        return Err(claim_refused());
    };
    let n = conn.execute(
        "UPDATE households SET space = ?1, claim_hash = NULL WHERE ref = ?2 AND claim_hash = ?3 AND space IS NULL",
        params![space, r, hash],
    )?;
    if n == 0 {
        return Err(ApiErr::new(
            StatusCode::FORBIDDEN,
            "signup_code",
            "this sign-up code was just used",
        ));
    }
    Ok(r)
}

/// A household claim that cannot make a household (used, expired, or
/// made up). Its own code, so the app can say what to do (SY-7).
pub(crate) fn claim_refused() -> ApiErr {
    ApiErr::new(
        StatusCode::FORBIDDEN,
        "signup_code",
        "this sign-up code is not valid (it works once); sign in to Housewright hosting again",
    )
}

pub(crate) fn unclaim(h: &Hosted, r: &str, claim: &str) {
    let _ = h.db().execute(
        "UPDATE households SET space = NULL, claim_hash = ?2 WHERE ref = ?1",
        params![r, super::hash(claim)],
    );
}

/// Move a household to read-only now. Returns the first warning, to send
/// once the database is unlocked.
pub(crate) fn lapse(
    conn: &Connection,
    cfg: &HostedConfig,
    r: &str,
    now: u64,
) -> rusqlite::Result<Option<Email>> {
    let delete_at = now + cfg.plan.read_only_days as u64 * 86_400_000;
    let n = conn.execute(
        "UPDATE households SET state = 'read_only', read_only_since_ms = ?2, delete_at_ms = ?3,
             warned1_ms = ?2, warned2_ms = NULL, ends_ms = NULL
         WHERE ref = ?1 AND state IN ('trial', 'active', 'past_due')",
        params![r, now as i64, delete_at as i64],
    )?;
    if n == 0 {
        return Ok(None);
    }
    let Some(p) = by_ref(conn, r)? else {
        return Ok(None);
    };
    let had_space = p.space.is_some();
    Ok(account_email(conn, &p.account)?.map(|to| Email {
        to,
        subject: "Housewright hosting is paused: your devices keep everything".into(),
        text: warning_text(cfg, delete_at, true, had_space),
    }))
}

fn account_email(conn: &Connection, account: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT email FROM accounts WHERE id = ?1", [account], |r| {
        r.get(0)
    })
    .optional()
}

/// The two warnings (D-199). Calm, and they say what to do.
pub(crate) fn warning_text(
    cfg: &HostedConfig,
    delete_at: u64,
    first: bool,
    had_space: bool,
) -> String {
    let when = date_words(delete_at);
    let opening = if first {
        "Your Housewright hosting plan has ended (or the free trial finished without a plan), so syncing through our server has stopped."
    } else {
        "A reminder: syncing through Housewright hosting stopped a while ago."
    };
    let copy = if had_space {
        format!(
            "Nothing is lost. Every device keeps its full copy of your home's records and keeps working on its own. The encrypted copy on our server is kept read-only until {when}, then deleted for good.\n\n\
             - To carry on syncing: open Housewright, Settings, Sync, and choose a plan.\n\
             - To keep the server's copy yourself: Settings, Sync, \"Download everything\".\n\
             - To move to your own server or stay on one device: nothing to do; your devices already have everything."
        )
    } else {
        format!(
            "You had not set up a household on the server yet, so there is nothing to download. Your account stays; choose a plan in the app whenever you like. Anything we hold for it is deleted on {when}."
        )
    };
    format!(
        "{opening}\n\n{copy}\n\nYou will get {} more e-mail about this.\n\n{} (Housewright hosting)\n{}",
        if first { "one" } else { "no" },
        cfg.seller_name,
        cfg.support_email
    )
}

/// Lapses, warnings and deletions that are due.
pub(crate) fn tick(state: &AppState) {
    let Some(h) = state.hosted() else { return };
    let now = state.now();
    let cfg = &h.cfg;
    let mut mail: Vec<Email> = Vec::new();
    let doomed: Vec<String>;
    {
        let conn = h.db();
        let refs = |sql: &str, p: &[&dyn rusqlite::ToSql]| -> Vec<String> {
            conn.prepare(sql)
                .and_then(|mut s| {
                    s.query_map(p, |r| r.get::<_, String>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()
                })
                .unwrap_or_default()
        };
        for r in refs(
            "SELECT ref FROM households WHERE state = 'trial' AND trial_ends_ms <= ?1",
            &[&(now as i64)],
        ) {
            if let Ok(Some(m)) = lapse(&conn, cfg, &r, now) {
                mail.push(m);
            }
        }
        let second = cfg.plan.second_warning_days as i64 * 86_400_000;
        for r in refs(
            "SELECT ref FROM households WHERE state = 'read_only' AND warned2_ms IS NULL AND delete_at_ms - ?2 <= ?1 AND delete_at_ms > ?1",
            &[&(now as i64), &second],
        ) {
            if let Ok(Some(p)) = by_ref(&conn, &r) {
                let _ = conn.execute(
                    "UPDATE households SET warned2_ms = ?2 WHERE ref = ?1",
                    params![r, now as i64],
                );
                if let Ok(Some(to)) = account_email(&conn, &p.account) {
                    mail.push(Email {
                        to,
                        subject: format!(
                            "Your home's encrypted copy on Housewright hosting will be deleted on {}",
                            date_words(p.delete_at_ms.unwrap_or(now))
                        ),
                        text: warning_text(cfg, p.delete_at_ms.unwrap_or(now), false, p.space.is_some()),
                    });
                }
            }
        }
        // Deletions due, and any a stopped server left half done. Each
        // is claimed (`deleting`) in one statement before anything is
        // deleted (review HO-9): a payment applied a moment earlier
        // means the claim changes nothing, and a payment arriving while
        // it runs is answered "try again" until it has finished.
        let mut d = refs("SELECT ref FROM households WHERE state = 'deleting'", &[]);
        for r in refs(
            "SELECT ref FROM households WHERE state = 'read_only' AND delete_at_ms <= ?1",
            &[&(now as i64)],
        ) {
            let claimed = conn
                .execute(
                    "UPDATE households SET state = 'deleting' WHERE ref = ?1 AND state = 'read_only' AND delete_at_ms <= ?2",
                    params![r, now as i64],
                )
                .unwrap_or(0);
            if claimed == 1 {
                d.push(r);
            }
        }
        doomed = d;
        // Housekeeping: sign-ins, sessions, old webhook ids.
        let _ = conn.execute(
            "DELETE FROM signins WHERE expires_ms < ?1",
            [now as i64 - 3_600_000],
        );
        let _ = conn.execute("DELETE FROM sessions WHERE expires_ms < ?1", [now as i64]);
        let _ = conn.execute(
            "DELETE FROM webhook_events WHERE received_ms < ?1",
            [now as i64 - 90 * 86_400_000],
        );
        // Checkouts: a webhook or the daily check needs one for a few
        // days at most; kept 90 days like event ids (review HO-10).
        let _ = conn.execute(
            "DELETE FROM checkouts WHERE created_ms < ?1",
            [now as i64 - 90 * 86_400_000],
        );
        // A chargeback can come months later; card networks allow about
        // 120 days, so top-up credits are kept 400 (review HO-13).
        let _ = conn.execute(
            "DELETE FROM topup_credits WHERE at_ms < ?1",
            [now as i64 - 400 * 86_400_000],
        );
        // Retention as documented (review L2): sent reminders (and their
        // titles) a week, monthly counts 13 months, daily counters 2 days.
        let _ = conn.execute(
            "DELETE FROM reminders WHERE sent_ms IS NOT NULL AND sent_ms < ?1",
            [now as i64 - 7 * 86_400_000],
        );
        let (this_month, _) = month_of(now);
        let y: i32 = this_month[..4].parse().unwrap_or(1970);
        let m: i32 = this_month[5..].parse().unwrap_or(1);
        let (cy, cm) = if m == 1 { (y - 2, 12) } else { (y - 1, m - 1) };
        let _ = conn.execute(
            "DELETE FROM usage WHERE month < ?1",
            [format!("{cy:04}-{cm:02}")],
        );
        let _ = conn.execute(
            "DELETE FROM counters WHERE day < ?1",
            [day_of(now.saturating_sub(2 * 86_400_000))],
        );
    }
    h.tickets
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|_, (_, exp)| *exp > now);
    for m in mail {
        if let Err(e) = h.providers.mailer.send(&m) {
            eprintln!("housewright-server: warning e-mail failed: {e}");
        }
    }
    for r in doomed {
        if let Err(e) = delete_household(state, &r) {
            eprintln!("housewright-server: deleting a lapsed household failed: {e:?}");
        }
    }
}

/// Delete everything of a household's encrypted space: rows, files, and
/// (with `secure_delete` and a checkpoint) the bytes they occupied.
pub(crate) fn purge_space(state: &AppState, space: &str) -> Result<(), ApiErr> {
    {
        let mut conn = state.db();
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM link_replies WHERE link IN (SELECT id FROM links WHERE space = ?1)",
            [space],
        )?;
        for t in [
            "link_reports",
            "links",
            "batches",
            "blob_copies",
            "blobs",
            "rosters",
            "envelopes",
            "anchors",
            "invitations",
        ] {
            tx.execute(&format!("DELETE FROM {t} WHERE space = ?1"), [space])?;
        }
        tx.execute(
            "DELETE FROM nonces WHERE device IN (SELECT id FROM devices WHERE space = ?1)",
            [space],
        )?;
        tx.execute("DELETE FROM devices WHERE space = ?1", [space])?;
        tx.execute("DELETE FROM spaces WHERE id = ?1", [space])?;
        tx.commit()?;
        let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
    }
    let dir = state.0.blob_dir.join(space);
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => {
            eprintln!("housewright-server: deleting files failed: {}", e.kind());
            Err(ApiErr::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "storage error",
            ))
        }
    }
}

/// Delete a household: its encrypted space and everything an extra was
/// given. The plan row stays (state `deleted`) so the account can start
/// again with a plan.
pub(crate) fn delete_household(state: &AppState, r: &str) -> Result<(), ApiErr> {
    let h = state.hosted().ok_or_else(ApiErr::not_found)?;
    let space = by_ref(&h.db(), r)?.and_then(|p| p.space);
    if let Some(s) = &space {
        purge_space(state, s)?;
    }
    let mut conn = h.db();
    let tx = conn.transaction()?;
    forget_extras(&tx, r, None)?;
    tx.execute("DELETE FROM usage WHERE household = ?1", [r])?;
    tx.execute("DELETE FROM topups WHERE household = ?1", [r])?;
    tx.execute("DELETE FROM topup_credits WHERE household = ?1", [r])?;
    tx.execute(
        "UPDATE households SET state = 'deleted', space = NULL, claim_hash = NULL, period = NULL,
             trial_ends_ms = NULL, ends_ms = NULL, read_only_since_ms = NULL, delete_at_ms = NULL,
             blocks = 0, subscription = NULL WHERE ref = ?1",
        [r],
    )?;
    tx.commit()?;
    let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
    Ok(())
}

/// Delete what a household shared with extras: all of it, or one
/// channel's destinations and reminders (turning an extra off, D-214).
pub(crate) fn forget_extras(
    conn: &Connection,
    r: &str,
    channel: Option<&str>,
) -> rusqlite::Result<()> {
    match channel {
        None => {
            conn.execute(
                "DELETE FROM reminders WHERE destination IN (SELECT id FROM destinations WHERE household = ?1)",
                [r],
            )?;
            conn.execute("DELETE FROM destinations WHERE household = ?1", [r])?;
            conn.execute("DELETE FROM extras WHERE household = ?1", [r])?;
        }
        Some(c) => {
            conn.execute(
                "DELETE FROM reminders WHERE destination IN (SELECT id FROM destinations WHERE household = ?1 AND channel = ?2)",
                params![r, c],
            )?;
            conn.execute(
                "DELETE FROM destinations WHERE household = ?1 AND channel = ?2",
                params![r, c],
            )?;
        }
    }
    Ok(())
}

/// This month's allowances (D-200).
pub(crate) fn usage_view(
    conn: &Connection,
    cfg: &HostedConfig,
    p: &Plan,
    now: u64,
) -> rusqlite::Result<housewright_crypto::wire::UsageView> {
    let (month, resets_ms) = month_of(now);
    let (texts, labels, fell): (i64, i64, i64) = conn
        .query_row(
            "SELECT texts, labels, fell_back FROM usage WHERE household = ?1 AND month = ?2",
            params![p.r#ref, month],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .unwrap_or((0, 0, 0));
    let topup = |k: &str| -> rusqlite::Result<u32> {
        Ok(conn
            .query_row(
                "SELECT remaining FROM topups WHERE household = ?1 AND kind = ?2",
                params![p.r#ref, k],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .unwrap_or(0)
            .max(0) as u32)
    };
    let trial = p.state == "trial";
    Ok(housewright_crypto::wire::UsageView {
        month,
        texts_used: texts.max(0) as u32,
        texts_cap: if trial {
            cfg.caps.trial_texts
        } else {
            cfg.caps.texts
        },
        texts_topup_left: topup("texts")?,
        labels_used: labels.max(0) as u32,
        labels_cap: if trial {
            cfg.caps.trial_labels
        } else {
            cfg.caps.labels
        },
        labels_topup_left: topup("labels")?,
        texts_fell_back: fell != 0,
        resets_ms,
    })
}

/// `YYYY-MM-DD` (UTC).
pub(crate) fn day_of(now_ms: u64) -> String {
    let t = jiff::Timestamp::from_millisecond(now_ms as i64).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
    t.to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .date()
        .to_string()
}

/// Add one to a daily counter if it is below `limit`; false if not. The
/// counters live in accounts.db, so they survive restarts, removing and
/// re-adding, and cannot be evicted (review M3, M5).
pub(crate) fn bump_if_under(
    conn: &Connection,
    key: &str,
    now: u64,
    limit: u32,
) -> rusqlite::Result<bool> {
    if limit == 0 {
        return Ok(false);
    }
    let n = conn.execute(
        "INSERT INTO counters (key, day, count) VALUES (?1, ?2, 1)
         ON CONFLICT(key, day) DO UPDATE SET count = count + 1 WHERE count < ?3",
        params![key, day_of(now), limit as i64],
    )?;
    Ok(n > 0)
}

pub(crate) fn unbump(conn: &Connection, key: &str, now: u64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE counters SET count = count - 1 WHERE key = ?1 AND day = ?2 AND count > 0",
        params![key, day_of(now)],
    )?;
    Ok(())
}

/// What [`spend`] took, so it can be given back.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Spent {
    topup: bool,
}

fn service_limit(cfg: &HostedConfig, kind: &str) -> u32 {
    if kind == "texts" {
        cfg.limits.daily_texts
    } else {
        cfg.limits.daily_labels
    }
}

/// Spend one of this month's allowance (or a top-up), and one of the
/// service's daily ceiling. `None` when either is used up: the caller
/// falls back, never bills (Owner, D-200; D-222). Done before the provider
/// is called, and given back with [`refund`] if it fails (review L4).
pub(crate) fn spend(
    conn: &Connection,
    cfg: &HostedConfig,
    p: &Plan,
    kind: &str,
    now: u64,
) -> rusqlite::Result<Option<Spent>> {
    if !bump_if_under(conn, &format!("svc:{kind}"), now, service_limit(cfg, kind))? {
        return Ok(None);
    }
    let u = usage_view(conn, cfg, p, now)?;
    let (used, cap) = if kind == "texts" {
        (u.texts_used, u.texts_cap)
    } else {
        (u.labels_used, u.labels_cap)
    };
    let mut topup = false;
    if used >= cap {
        let n = conn.execute(
            "UPDATE topups SET remaining = remaining - 1 WHERE household = ?1 AND kind = ?2 AND remaining > 0",
            params![p.r#ref, kind],
        )?;
        if n == 0 {
            unbump(conn, &format!("svc:{kind}"), now)?;
            return Ok(None);
        }
        topup = true;
    }
    let col = if kind == "texts" { "texts" } else { "labels" };
    conn.execute(
        &format!(
            "INSERT INTO usage (household, month, {col}) VALUES (?1, ?2, 1)
             ON CONFLICT(household, month) DO UPDATE SET {col} = {col} + 1"
        ),
        params![p.r#ref, u.month],
    )?;
    Ok(Some(Spent { topup }))
}

/// Give back what [`spend`] took (the provider call failed).
pub(crate) fn refund(
    conn: &Connection,
    p: &Plan,
    kind: &str,
    spent: Spent,
    now: u64,
) -> rusqlite::Result<()> {
    let (month, _) = month_of(now);
    let col = if kind == "texts" { "texts" } else { "labels" };
    conn.execute(
        &format!(
            "UPDATE usage SET {col} = {col} - 1 WHERE household = ?1 AND month = ?2 AND {col} > 0"
        ),
        params![p.r#ref, month],
    )?;
    if spent.topup {
        conn.execute(
            "UPDATE topups SET remaining = remaining + 1 WHERE household = ?1 AND kind = ?2",
            params![p.r#ref, kind],
        )?;
    }
    unbump(conn, &format!("svc:{kind}"), now)
}

/// Whether the service-wide daily ceiling for `kind` is reached.
pub(crate) fn service_full(
    conn: &Connection,
    cfg: &HostedConfig,
    kind: &str,
    now: u64,
) -> rusqlite::Result<bool> {
    let n: i64 = conn
        .query_row(
            "SELECT count FROM counters WHERE key = ?1 AND day = ?2",
            params![format!("svc:{kind}"), day_of(now)],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    Ok(n >= service_limit(cfg, kind) as i64)
}

/// The plan as people see it.
pub(crate) fn view(
    state: &AppState,
    p: &Plan,
) -> Result<housewright_crypto::wire::PlanView, ApiErr> {
    let h = state.hosted().ok_or_else(ApiErr::not_found)?;
    let used = match &p.space {
        Some(s) => {
            let conn = state.db();
            crate::handlers::usage_of(&conn, s)?
        }
        None => 0,
    };
    let now = state.now();
    let conn = h.db();
    let usage = usage_view(&conn, &h.cfg, p, now)?;
    let mut stmt = conn.prepare("SELECT extra FROM extras WHERE household = ?1 ORDER BY extra")?;
    let extras = stmt
        .query_map([&p.r#ref], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(housewright_crypto::wire::PlanView {
        state: p.state.clone(),
        period: p.period.clone(),
        trial_ends_ms: p.trial_ends_ms,
        ends_ms: p.ends_ms,
        read_only_since_ms: p.read_only_since_ms,
        delete_at_ms: p.delete_at_ms,
        used_bytes: used,
        quota_bytes: quota(&h.cfg, p),
        blocks: p.blocks,
        usage,
        extras,
    })
}
