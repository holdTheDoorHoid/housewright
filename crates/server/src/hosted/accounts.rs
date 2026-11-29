//! Accounts (D-197): who pays, nothing more. Sign-in is a magic link by
//! e-mail, never a password; the account holds an e-mail address and a
//! link (an opaque reference) to one household's plan.
//!
//! Sign-in, step by step:
//!
//! 1. The app sends an address (`/v1/account/signin`). The answer has the
//!    same shape and is sent just the same whether or not an account
//!    exists, and the e-mail goes out either way, so the request says
//!    nothing about who has an account (enumeration). Rate-limited per
//!    address and per e-mail address.
//! 2. The e-mail holds a link (`/a/#t=<token>`: in the fragment, so it is
//!    never in a server log or a referrer) and a code. The page shows the
//!    four-digit number the app shows, and asks before confirming, so a
//!    mail scanner that opens links does not sign anyone in, and a
//!    sign-in someone else started is easy to spot.
//! 3. The app polls with its own secret and receives a session token
//!    once, or the person types the code (five tries).
//!
//! Tokens, codes, poll secrets and sessions are random, kept only as
//! SHA-256 hashes, single-use, and expire (15 minutes; sessions 90 days).

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use housewright_crypto::wire::*;
use rusqlite::{OptionalExtension, params};
use serde::de::DeserializeOwned;
use subtle::ConstantTimeEq;

use super::plans::{self, Plan};
use super::providers::{BillingKind, CheckoutParams, Email, WebhookError};
use super::{Hosted, hash, random_hex, random_token};
use crate::handlers::ClientIp;
use crate::{ApiErr, AppState};

type R<T> = Result<T, ApiErr>;

const SIGNIN_MS: u64 = 15 * 60 * 1000;
const SESSION_MS: u64 = 90 * 86_400_000;
const CODE_TRIES: i64 = 5;
/// Wrong sign-in codes one mailbox may see in a UTC day (review HO-11).
/// A person mistyping needs a handful; 50 is ten whole sign-ins' worth.
const WRONG_CODES_PER_MAILBOX_DAY: u32 = 50;
/// Wrong numbers typed on the sign-in page before the link dies.
const PAGE_TRIES: i64 = 3;
/// Sign-in links that may wait, unused, for one mailbox from one source;
/// a new start replaces that source's oldest (review pass 2, P2).
const MAILBOX_WAITING: i64 = 3;
/// Sign-in e-mails one network (IPv6 /48, IPv4 /24) may cause to one
/// mailbox in an hour.
const MAILS_PER_SOURCE_HOUR: u32 = 4;

fn hosted(s: &AppState) -> R<&Hosted> {
    s.hosted().ok_or_else(ApiErr::not_found)
}

/// Sign-in requests must say they are JSON (review HO-7). A web page can
/// send a "simple" cross-origin request (a form's content types) without
/// asking the browser first; one that says `application/json` needs a
/// preflight, which CORS answers only for the app's own origins.
fn require_json(headers: &HeaderMap) -> R<()> {
    let ok = headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"));
    if ok {
        Ok(())
    } else {
        Err(ApiErr::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "json_only",
            "send this request as application/json",
        ))
    }
}

fn json<T: DeserializeOwned>(body: &[u8]) -> R<T> {
    serde_json::from_slice(body).map_err(|e| ApiErr::bad(format!("bad request body: {e}")))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> R<T> + Send + 'static) -> R<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiErr::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", "busy"))?
}

/// An e-mail address in a strict, plain form (review HO-6), or `None`:
/// a local part of ASCII letters, digits and `!#$%&'*+/=?^_`{|}~-` with
/// single dots between (no quoting, no comments, no spaces), and a domain
/// of at least two labels; an international domain is turned into its
/// ASCII (`xn--`) form. Returned lower-cased, at most 254 characters. This
/// is the address that is mailed.
pub(crate) fn normal_email(s: &str) -> Option<String> {
    let e = s.trim();
    if e.len() > 254 * 4 {
        return None;
    }
    let (local, domain) = e.split_once('@')?;
    let atext = |c: char| c.is_ascii_alphanumeric() || "!#$%&'*+/=?^_`{|}~-".contains(c);
    if local.is_empty()
        || local.len() > 64
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local.chars().all(|c| atext(c) || c == '.')
        || domain.contains('@')
        || domain.ends_with('.')
    {
        return None;
    }
    let domain = match url::Host::parse(domain) {
        Ok(url::Host::Domain(d)) => d,
        _ => return None,
    };
    let labels: Vec<&str> = domain.split('.').collect();
    let label_ok = |l: &&str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if labels.len() < 2
        || !labels.iter().all(label_ok)
        || labels
            .last()
            .is_some_and(|t| t.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let out = format!("{}@{domain}", local.to_ascii_lowercase());
    (out.len() <= 254).then_some(out)
}

/// The mailbox an address delivers to, for counting and for the one
/// trial per mailbox (review HO-5, HO-6): the `+tag` dropped, and for
/// Gmail the dots too and `googlemail.com` as `gmail.com`. Takes the
/// output of [`normal_email`]. Never used as an address to mail.
pub(crate) fn mailbox_key(email: &str) -> String {
    let Some((local, domain)) = email.rsplit_once('@') else {
        return email.to_string();
    };
    let base = match local.split_once('+') {
        Some((b, _)) if !b.is_empty() => b,
        _ => local,
    };
    if matches!(domain, "gmail.com" | "googlemail.com") {
        let undotted: String = base.chars().filter(|c| *c != '.').collect();
        return format!("{undotted}@gmail.com");
    }
    format!("{base}@{domain}")
}

fn same(a: &str, b: &str) -> bool {
    bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}

/// `POST /v1/account/signin`.
pub async fn signin_start(
    State(s): State<AppState>,
    ip: ClientIp,
    headers: HeaderMap,
    body: Bytes,
) -> R<Json<SigninStarted>> {
    require_json(&headers)?;
    blocking(move || {
        let h = hosted(&s)?;
        let req: SigninStart = json(&body)?;
        let email = normal_email(&req.email)
            .ok_or_else(|| ApiErr::bad("That doesn't look like an e-mail address."))?;
        s.limit("signin", &ip.0)?;
        let now = s.now();
        // Per mailbox and source (review M5; pass 2, P2). Each source
        // (an IPv4 address, an IPv6 /64) keeps at most three links
        // waiting for a mailbox: a new start replaces that source's
        // oldest, so nobody is ever refused and one source can never
        // fill (or cancel) another's slots. E-mails to a mailbox are capped
        // per source and hour; past it the sign-in is made without a
        // mail (the answer is the same). A real person's own source is
        // untouched by anyone else's traffic, so they always get a link.
        let source = h.keyed(&crate::limit::client_key(&ip.0));
        let mailbox = h.keyed(&mailbox_key(&email));
        {
            let conn = h.db();
            let ids: Vec<String> = conn
                .prepare(
                    "SELECT id FROM signins WHERE email = ?1 AND source = ?2 AND state = 'pending' AND expires_ms > ?3
                     ORDER BY created_ms DESC",
                )?
                .query_map(params![email, source, now as i64], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for old in ids.iter().skip(MAILBOX_WAITING as usize - 1) {
                conn.execute(
                    "UPDATE signins SET state = 'cancelled', token_hash = NULL WHERE id = ?1",
                    [old],
                )?;
            }
        }
        // How much mail (review pass 3, Q1): per network (IPv6 /48, IPv4
        // /24) and mailbox, per mailbox in all (an hour and a day), and
        // for the whole service a day. Past any of them the sign-in is
        // still made, without a mail, and the answer is the same; the
        // person can use the link or code from an earlier e-mail, or try
        // again later. The slots above stay per source, so nobody can
        // cancel anyone else's link.
        let may_mail = {
            let conn = h.db();
            let hour = now / 3_600_000;
            let net = h.keyed(&crate::limit::network_key(&ip.0));
            let lim = &h.cfg.limits;
            let checks = [
                (format!("mail:{mailbox}:{net}:{hour}"), MAILS_PER_SOURCE_HOUR),
                (format!("mailh:{mailbox}:{hour}"), lim.signin_mail_per_mailbox_hour),
                (format!("maild:{mailbox}"), lim.signin_mail_per_mailbox_day),
                // One network's share of the day (review HO-7).
                (format!("netd:{net}"), lim.signin_mail_per_network_day),
                ("svc:signin_mail".to_string(), lim.daily_signin_mail),
            ];
            let mut taken: Vec<&str> = Vec::new();
            let mut ok = true;
            for (key, limit) in &checks {
                if super::plans::bump_if_under(&conn, key, now, *limit)? {
                    taken.push(key);
                } else {
                    ok = false;
                    if key.starts_with("svc:") {
                        // The operator's alarm: once, when it is first hit
                        // in a day.
                        if super::plans::bump_if_under(&conn, "alert:signin_mail", now, 1)? {
                            eprintln!(
                                "housewright-server: ALERT: the daily sign-in e-mail ceiling ({limit}) is reached; sign-ins continue without e-mail until midnight UTC"
                            );
                        }
                    }
                    break;
                }
            }
            if !ok {
                for k in taken {
                    super::plans::unbump(&conn, k, now)?;
                }
            }
            ok
        };
        let id = random_hex::<16>();
        let secret = random_token::<32>();
        let token = random_token::<32>();
        let code_raw = housewright_crypto::primitives::random::<5>()
            .map_err(|_| ApiErr::bad("random number generator failed"))?;
        let code = housewright_crypto::encoding::group(
            &housewright_crypto::encoding::base32(&code_raw),
            4,
        );
        let n = u16::from_be_bytes(
            housewright_crypto::primitives::random::<2>()
                .map_err(|_| ApiErr::bad("random number generator failed"))?,
        );
        let match_number = format!("{:04}", n % 10_000);
        let existing: bool = {
            let conn = h.db();
            conn.execute(
                "INSERT INTO signins (id, email, secret_hash, token_hash, code_hash, match_number, state, created_ms, expires_ms, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', ?7, ?8, ?9)",
                params![
                    id,
                    email,
                    hash(&secret),
                    hash(&token),
                    hash(&format!("{id}:{}", code_key(&code))),
                    match_number,
                    now as i64,
                    (now + SIGNIN_MS) as i64,
                    source
                ],
            )?;
            conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM accounts WHERE email = ?1)",
                [&email],
                |r| r.get(0),
            )?
        };
        let link = h.cfg.url(&format!("/a/#t={token}"));
        let first = if existing {
            "Someone (we hope you) asked to sign in to Housewright hosting with this address."
        } else {
            "Someone (we hope you) asked to start Housewright hosting with this address. Confirming creates an account that only records who pays; your home's records stay encrypted on your devices."
        };
        let mail = Email {
            to: email,
            subject: "Your Housewright sign-in link".into(),
            text: format!(
                "{first}\n\nOpen this link, then type the four-digit number your Housewright app is showing:\n{link}\n\nOr type this code in the app: {code}\n\nIf no app of yours is showing a number, you did not ask: ignore this e-mail, or open the link and choose \"This was not me\". Nothing happens.\n\nThe link and code work once, for 15 minutes.\n\n{}\n{}",
                h.cfg.seller_name, h.cfg.support_email
            ),
        };
        if !may_mail {
            eprintln!("housewright-server: sign-in e-mail skipped (a mail ceiling)");
        } else if let Err(e) = h.providers.mailer.send(&mail) {
            // Same answer either way: the app says to check the inbox, and
            // to try again if nothing arrives.
            eprintln!("housewright-server: sign-in e-mail failed: {e}");
        }
        Ok(Json(SigninStarted {
            signin: id,
            poll_secret: secret,
            match_number,
            expires_ms: now + SIGNIN_MS,
        }))
    })
    .await
}

/// Codes are typed: ignore case, spaces and dashes.
fn code_key(c: &str) -> String {
    c.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn no_link() -> ApiErr {
    ApiErr::new(
        StatusCode::NOT_FOUND,
        "no_signin",
        "This sign-in link has expired or was already used. Ask the app for a new one.",
    )
}

fn pending_by_token(h: &Hosted, token: &str, now: u64) -> R<(String, String, i64)> {
    h.db()
        .query_row(
            "SELECT id, match_number, page_attempts FROM signins WHERE token_hash = ?1 AND state = 'pending' AND expires_ms > ?2",
            params![hash(token), now as i64],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(no_link)
}

/// `POST /v1/account/signin/look`: is the link still good? (Says nothing
/// else: the number to type is on the device that asked, review M4.)
pub async fn signin_look(
    State(s): State<AppState>,
    ip: ClientIp,
    headers: HeaderMap,
    body: Bytes,
) -> R<Json<SigninLook>> {
    require_json(&headers)?;
    let h = hosted(&s)?;
    s.limit("signin-link", &ip.0)?;
    let req: SigninToken = json(&body)?;
    pending_by_token(h, &req.token, s.now())?;
    Ok(Json(SigninLook { pending: true }))
}

/// `POST /v1/account/signin/confirm`: the person typed the number their
/// device shows (D-225). Three wrong numbers end the sign-in.
pub async fn signin_confirm(
    State(s): State<AppState>,
    ip: ClientIp,
    headers: HeaderMap,
    body: Bytes,
) -> R<StatusCode> {
    require_json(&headers)?;
    let h = hosted(&s)?;
    s.limit("signin-link", &ip.0)?;
    let req: SigninConfirm = json(&body)?;
    let (id, want, _) = pending_by_token(h, &req.token, s.now())?;
    let typed: String = req
        .match_number
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    // The try is taken before comparing, in one statement (review HO-11).
    let reserved = h.db().execute(
        "UPDATE signins SET page_attempts = page_attempts + 1 WHERE id = ?1 AND state = 'pending' AND page_attempts < ?2",
        params![id, PAGE_TRIES],
    )?;
    if reserved == 0 {
        return Err(no_link());
    }
    let tries: i64 = h.db().query_row(
        "SELECT page_attempts FROM signins WHERE id = ?1",
        [&id],
        |r| r.get(0),
    )?;
    if !same(&typed, &want) {
        let conn = h.db();
        if tries >= PAGE_TRIES {
            conn.execute(
                "UPDATE signins SET state = 'cancelled', token_hash = NULL WHERE id = ?1",
                [&id],
            )?;
            return Err(no_link());
        }
        return Err(ApiErr::new(
            StatusCode::UNAUTHORIZED,
            "wrong_number",
            "That is not the number the app is showing. If you did not ask to sign in, choose \"This was not me\".",
        ));
    }
    // Single use: the token's hash is dropped with the state change.
    let n = h.db().execute(
        "UPDATE signins SET state = 'approved', token_hash = NULL WHERE id = ?1 AND state = 'pending'",
        [&id],
    )?;
    if n == 0 {
        return Err(no_link());
    }
    Ok(StatusCode::OK)
}

/// `POST /v1/account/signin/cancel`: "This was not me". The link and the
/// code stop working at once (review M4).
pub async fn signin_cancel(
    State(s): State<AppState>,
    ip: ClientIp,
    headers: HeaderMap,
    body: Bytes,
) -> R<StatusCode> {
    require_json(&headers)?;
    let h = hosted(&s)?;
    s.limit("signin-link", &ip.0)?;
    let req: SigninToken = json(&body)?;
    let (id, _, _) = pending_by_token(h, &req.token, s.now())?;
    h.db().execute(
        "UPDATE signins SET state = 'cancelled', token_hash = NULL WHERE id = ?1",
        [&id],
    )?;
    Ok(StatusCode::OK)
}

/// Finish a sign-in: the account (made now if new) and a session.
fn finish(h: &Hosted, id: &str, now: u64) -> R<String> {
    let mut conn = h.db();
    let tx = conn.transaction()?;
    let email: String = tx.query_row("SELECT email FROM signins WHERE id = ?1", [id], |r| {
        r.get(0)
    })?;
    let n = tx.execute(
        "UPDATE signins SET state = 'used', token_hash = NULL WHERE id = ?1 AND state IN ('pending', 'approved')",
        [id],
    )?;
    if n == 0 {
        return Err(no_link());
    }
    let account: String = match tx
        .query_row("SELECT id FROM accounts WHERE email = ?1", [&email], |r| {
            r.get(0)
        })
        .optional()?
    {
        Some(a) => a,
        None => {
            let a = random_hex::<16>();
            tx.execute(
                "INSERT INTO accounts (id, email, created_ms) VALUES (?1, ?2, ?3)",
                params![a, email, now as i64],
            )?;
            a
        }
    };
    let session = random_token::<32>();
    tx.execute(
        "INSERT INTO sessions (token_hash, account, created_ms, expires_ms) VALUES (?1, ?2, ?3, ?4)",
        params![hash(&session), account, now as i64, (now + SESSION_MS) as i64],
    )?;
    tx.commit()?;
    Ok(session)
}

fn check_poll(h: &Hosted, req: &SigninPoll, now: u64) -> R<(String, i64, String)> {
    let row: Option<(String, String, i64, i64, String)> = h
        .db()
        .query_row(
            "SELECT secret_hash, state, expires_ms, attempts, code_hash FROM signins WHERE id = ?1",
            [&req.signin],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((secret_hash, state, expires, attempts, code_hash)) = row else {
        return Err(no_link());
    };
    if !same(&secret_hash, &hash(&req.poll_secret)) {
        return Err(no_link());
    }
    if (expires as u64) <= now || state == "used" {
        return Ok(("expired".into(), attempts, code_hash));
    }
    Ok((state, attempts, code_hash))
}

/// `POST /v1/account/signin/poll`.
pub async fn signin_poll(
    State(s): State<AppState>,
    ip: ClientIp,
    headers: HeaderMap,
    body: Bytes,
) -> R<Json<SigninState>> {
    require_json(&headers)?;
    blocking(move || {
        let h = hosted(&s)?;
        s.limit("signin-poll", &ip.0)?;
        let req: SigninPoll = json(&body)?;
        let now = s.now();
        let (state, _, _) = check_poll(h, &req, now)?;
        match state.as_str() {
            "approved" => Ok(Json(SigninState {
                state: "done".into(),
                session: Some(finish(h, &req.signin, now)?),
            })),
            "pending" => Ok(Json(SigninState {
                state: "waiting".into(),
                session: None,
            })),
            _ => Ok(Json(SigninState {
                state: "expired".into(),
                session: None,
            })),
        }
    })
    .await
}

/// `POST /v1/account/signin/code`: the code typed in the app.
pub async fn signin_code(
    State(s): State<AppState>,
    ip: ClientIp,
    headers: HeaderMap,
    body: Bytes,
) -> R<Json<SigninState>> {
    require_json(&headers)?;
    blocking(move || {
        let h = hosted(&s)?;
        s.limit("signin-poll", &ip.0)?;
        let req: SigninPoll = json(&body)?;
        let now = s.now();
        let (state, attempts, code_hash) = check_poll(h, &req, now)?;
        let expired = || {
            Ok(Json(SigninState {
                state: "expired".into(),
                session: None,
            }))
        };
        if !matches!(state.as_str(), "pending" | "approved") || attempts >= CODE_TRIES {
            return expired();
        }
        // Wrong codes per mailbox and day (review HO-11): each sign-in
        // allows five, and sign-ins can be started without limit, so the
        // mailbox has its own ceiling. Past it codes are refused for the
        // day; the e-mailed link still works.
        let email: String = h.db().query_row(
            "SELECT email FROM signins WHERE id = ?1",
            [&req.signin],
            |r| r.get(0),
        )?;
        let fails = format!("codefail:{}", h.keyed(&mailbox_key(&email)));
        let failed_today: i64 = h
            .db()
            .query_row(
                "SELECT count FROM counters WHERE key = ?1 AND day = ?2",
                params![fails, plans::day_of(now)],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        if failed_today >= WRONG_CODES_PER_MAILBOX_DAY as i64 {
            return expired();
        }
        // The try is taken before the code is compared, in one statement
        // (review HO-11): concurrent guesses cannot all pass a check made
        // before any of them is counted.
        let reserved = h.db().execute(
            "UPDATE signins SET attempts = attempts + 1 WHERE id = ?1 AND attempts < ?2",
            params![req.signin, CODE_TRIES],
        )?;
        if reserved == 0 {
            return expired();
        }
        let typed = hash(&format!(
            "{}:{}",
            req.signin,
            code_key(req.code.as_deref().unwrap_or(""))
        ));
        if !same(&typed, &code_hash) {
            plans::bump_if_under(&h.db(), &fails, now, u32::MAX)?;
            return Err(ApiErr::new(
                StatusCode::UNAUTHORIZED,
                "wrong_code",
                "That code doesn't match. Check the e-mail and try again.",
            ));
        }
        Ok(Json(SigninState {
            state: "done".into(),
            session: Some(finish(h, &req.signin, now)?),
        }))
    })
    .await
}

/// The signed-in account, from `authorization: Bearer <session>`.
pub(crate) struct Account {
    pub id: String,
    pub email: String,
    pub session_hash: String,
}

pub(crate) fn account_of(s: &AppState, headers: &HeaderMap) -> R<Account> {
    let h = hosted(s)?;
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    let unauthorized = || {
        ApiErr::new(
            StatusCode::UNAUTHORIZED,
            "signed_out",
            "You are signed out of Housewright hosting. Sign in again with your e-mail address.",
        )
    };
    if token.is_empty() || token.len() > 200 {
        return Err(unauthorized());
    }
    let th = hash(token);
    let conn = h.db();
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT a.id, a.email FROM sessions s JOIN accounts a ON a.id = s.account
             WHERE s.token_hash = ?1 AND s.expires_ms > ?2",
            params![th, s.now() as i64],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (id, email) = row.ok_or_else(unauthorized)?;
    Ok(Account {
        id,
        email,
        session_hash: th,
    })
}

fn plan_of(h: &Hosted, a: &Account) -> R<Option<Plan>> {
    Ok(plans::by_account(&h.db(), &a.id)?)
}

fn none_view() -> PlanView {
    PlanView {
        state: "none".into(),
        period: None,
        trial_ends_ms: None,
        ends_ms: None,
        read_only_since_ms: None,
        delete_at_ms: None,
        used_bytes: 0,
        quota_bytes: 0,
        blocks: 0,
        usage: UsageView::default(),
        extras: vec![],
    }
}

/// `GET /v1/account`.
pub async fn account_view(State(s): State<AppState>, headers: HeaderMap) -> R<Json<AccountView>> {
    blocking(move || {
        let h = hosted(&s)?;
        let a = account_of(&s, &headers)?;
        let p = plan_of(h, &a)?;
        let (plan, ready) = match &p {
            Some(p) => (plans::view(&s, p)?, p.space.is_some()),
            None => (none_view(), false),
        };
        Ok(Json(AccountView {
            email: a.email,
            plan,
            household_ready: ready,
        }))
    })
    .await
}

pub async fn signout(State(s): State<AppState>, headers: HeaderMap) -> R<StatusCode> {
    let h = hosted(&s)?;
    let a = account_of(&s, &headers)?;
    h.db().execute(
        "DELETE FROM sessions WHERE token_hash = ?1",
        [&a.session_hash],
    )?;
    Ok(StatusCode::OK)
}

/// `POST /v1/account/household`: start the trial (first time) and give a
/// one-time claim for the device that will create the household.
pub async fn household_claim(
    State(s): State<AppState>,
    headers: HeaderMap,
) -> R<Json<HouseholdClaim>> {
    blocking(move || {
        let h = hosted(&s)?;
        let a = account_of(&s, &headers)?;
        let now = s.now();
        let claim = random_token::<24>();
        let conn = h.db();
        match plans::by_account(&conn, &a.id)? {
            None => {
                // One free trial per mailbox, even after the account was
                // deleted (review HO-5; D-209 said per account). The
                // household is made without a trial: it can still pay.
                let mailbox = h.keyed(&mailbox_key(&a.email));
                let used: bool = conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM trials WHERE mailbox = ?1)",
                    [&mailbox],
                    |r| r.get(0),
                )?;
                if used {
                    conn.execute(
                        "INSERT INTO households (ref, account, state, created_ms) VALUES (?1, ?2, 'deleted', ?3)",
                        params![random_hex::<16>(), a.id, now as i64],
                    )?;
                    return Err(ApiErr::new(
                        StatusCode::PAYMENT_REQUIRED,
                        "plan_needed",
                        "This e-mail address has already had a free trial. Choose a plan to start.",
                    ));
                }
                if !plans::bump_if_under(&conn, "svc:new_trials", now, h.cfg.limits.daily_new_trials)? {
                    super::alert_daily(
                        &conn,
                        "new_trials",
                        now,
                        1,
                        &format!(
                            "the daily limit on new free trials ({}) is reached; new trials wait until midnight UTC",
                            h.cfg.limits.daily_new_trials
                        ),
                    );
                    return Err(ApiErr::new(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "trials_paused",
                        "New free trials are paused for today. Please try again tomorrow.",
                    ));
                }
                conn.execute(
                    "INSERT OR IGNORE INTO trials (mailbox, at_ms) VALUES (?1, ?2)",
                    params![mailbox, now as i64],
                )?;
                let trial_ends = now + h.cfg.plan.trial_days as u64 * 86_400_000;
                conn.execute(
                    "INSERT INTO households (ref, account, claim_hash, state, trial_ends_ms, created_ms)
                     VALUES (?1, ?2, ?3, 'trial', ?4, ?5)",
                    params![random_hex::<16>(), a.id, hash(&claim), trial_ends as i64, now as i64],
                )?;
            }
            Some(p) if p.space.is_some() => {
                return Err(ApiErr::conflict(
                    "This account's household is already on Housewright hosting. To add this device, pair it from a device that is already set up (Settings, Sync, Add a device).",
                ));
            }
            Some(p) if plans::writable(&p) => {
                conn.execute(
                    "UPDATE households SET claim_hash = ?2 WHERE ref = ?1",
                    params![p.r#ref, hash(&claim)],
                )?;
            }
            Some(_) => {
                return Err(ApiErr::new(
                    StatusCode::PAYMENT_REQUIRED,
                    "plan_needed",
                    "This account's free trial has been used. Choose a plan to start again.",
                ));
            }
        }
        Ok(Json(HouseholdClaim { claim }))
    })
    .await
}

fn need_plan(h: &Hosted, a: &Account) -> R<Plan> {
    plan_of(h, a)?.ok_or_else(|| ApiErr::conflict("Start the free trial first."))
}

/// The payment service says this subscription has already ended (so a
/// failed cancel is not a reason to keep anything, review L3).
fn ended_at_provider(h: &Hosted, sub: &str) -> bool {
    matches!(
        h.providers.billing.subscription_status(sub).as_deref(),
        Ok("canceled" | "paused")
    )
}

fn provider_err(e: String) -> ApiErr {
    eprintln!("housewright-server: payment provider: {e}");
    ApiErr::new(
        StatusCode::BAD_GATEWAY,
        "billing_unavailable",
        "The payment service did not answer. Nothing was changed; try again in a minute.",
    )
}

/// Requests that call the payment service, per account (review HO-10).
const CHECKOUTS_PER_DAY: u32 = 10;
const PORTALS_PER_HOUR: u32 = 30;
const BILLING_CHANGES_PER_DAY: u32 = 20;

/// Spend one of the account's own allowance for `what` (a day's, or this
/// hour's), or refuse: nobody else's requests count against it.
fn account_cap(h: &Hosted, a: &Account, what: &str, limit: u32, now: u64, hourly: bool) -> R<()> {
    let key = if hourly {
        format!("acct:{what}:{}:{}", a.id, now / 3_600_000)
    } else {
        format!("acct:{what}:{}", a.id)
    };
    if plans::bump_if_under(&h.db(), &key, now, limit)? {
        Ok(())
    } else {
        Err(ApiErr::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "That has been asked for many times already. Please try again later.",
        ))
    }
}

/// `POST /v1/account/checkout`: `month`, `year`, or a top-up (`texts`,
/// `labels`).
pub async fn checkout(
    State(s): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> R<Json<OpenUrl>> {
    blocking(move || {
        let h = hosted(&s)?;
        let a = account_of(&s, &headers)?;
        let req: CheckoutRequest = json(&body)?;
        let p = need_plan(h, &a)?;
        let paid_now =
            matches!(p.state.as_str(), "active" | "past_due") && p.subscription.is_some();
        match req.plan.as_str() {
            "month" | "year" if paid_now => {
                return Err(ApiErr::conflict(
                    "This household already has a plan. Use \"Manage billing\" to change it.",
                ));
            }
            "month" | "year" => {}
            "texts" | "labels" if !paid_now => {
                return Err(ApiErr::conflict(
                    "Top-ups are for paid plans. The free trial has its own small allowance.",
                ));
            }
            "texts" | "labels" => {}
            _ => return Err(ApiErr::bad("unknown plan")),
        }
        // A plan checkout opened in the last hour is offered again rather
        // than a new one made (review HO-10): pressing the button twice
        // makes one transaction at the payment service.
        if matches!(req.plan.as_str(), "month" | "year") {
            let open: Option<String> = h
                .db()
                .query_row(
                    "SELECT url FROM checkouts WHERE household = ?1 AND what = ?2 AND created_ms > ?3 AND url IS NOT NULL
                     ORDER BY created_ms DESC LIMIT 1",
                    params![p.r#ref, req.plan, s.now().saturating_sub(3_600_000) as i64],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(url) = open {
                return Ok(Json(OpenUrl { url }));
            }
        }
        account_cap(h, &a, "checkout", CHECKOUTS_PER_DAY, s.now(), false)?;
        // The household's customer at the payment service is made by the
        // server, from the account's verified address, and named on every
        // checkout (review HO-4): the payer never types an address there
        // that could be matched to someone else's customer.
        let customer = match &p.customer {
            Some(c) => c.clone(),
            None => {
                let c = h.providers.billing.customer(&a.email).map_err(provider_err)?;
                let conn = h.db();
                conn.execute(
                    "UPDATE households SET customer = ?2 WHERE ref = ?1 AND customer IS NULL",
                    params![p.r#ref, c],
                )?;
                // Whatever is stored now (a concurrent checkout may have
                // stored it first).
                conn.query_row(
                    "SELECT customer FROM households WHERE ref = ?1",
                    [&p.r#ref],
                    |r| r.get::<_, Option<String>>(0),
                )?
                .unwrap_or(c)
            }
        };
        let c = h
            .providers
            .billing
            .checkout(&CheckoutParams {
                household: &p.r#ref,
                what: &req.plan,
                customer: Some(&customer),
                email: &a.email,
            })
            .map_err(provider_err)?;
        // The server's own record of what this checkout is for; events
        // are matched against it, not against their custom data (M2).
        h.db().execute(
            "INSERT OR REPLACE INTO checkouts (id, household, what, created_ms, url) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![c.reference, p.r#ref, req.plan, s.now() as i64, c.url],
        )?;
        Ok(Json(OpenUrl { url: c.url }))
    })
    .await
}

/// `POST /v1/account/blocks`: how many extra storage blocks to pay for.
pub async fn blocks(State(s): State<AppState>, headers: HeaderMap, body: Bytes) -> R<StatusCode> {
    blocking(move || {
        let h = hosted(&s)?;
        let a = account_of(&s, &headers)?;
        let req: CheckoutRequest = json(&body)?;
        let n = req
            .blocks
            .ok_or_else(|| ApiErr::bad("say how many blocks"))?;
        if n > h.cfg.plan.max_blocks {
            return Err(ApiErr::bad(format!(
                "at most {} blocks; ask us for more",
                h.cfg.plan.max_blocks
            )));
        }
        let p = need_plan(h, &a)?;
        let (Some(sub), true) = (
            &p.subscription,
            matches!(p.state.as_str(), "active" | "past_due"),
        ) else {
            return Err(ApiErr::conflict("Extra storage needs a paid plan."));
        };
        account_cap(h, &a, "billing", BILLING_CHANGES_PER_DAY, s.now(), false)?;
        h.providers
            .billing
            .set_blocks(sub, p.period.as_deref().unwrap_or("month"), n)
            .map_err(provider_err)?;
        // The new number takes effect when the payment service confirms it.
        Ok(StatusCode::ACCEPTED)
    })
    .await
}

/// `POST /v1/account/portal`: the payment service's own page for cards,
/// invoices and receipts.
pub async fn portal(State(s): State<AppState>, headers: HeaderMap) -> R<Json<OpenUrl>> {
    blocking(move || {
        let h = hosted(&s)?;
        let a = account_of(&s, &headers)?;
        let p = need_plan(h, &a)?;
        account_cap(h, &a, "portal", PORTALS_PER_HOUR, s.now(), true)?;
        let (Some(customer), Some(sub)) = (p.customer, p.subscription) else {
            return Err(ApiErr::conflict(
                "There is nothing to manage yet: no plan has been paid for.",
            ));
        };
        let url = h
            .providers
            .billing
            .portal(&customer, &sub)
            .map_err(provider_err)?;
        Ok(Json(OpenUrl { url }))
    })
    .await
}

/// `POST /v1/account/cancel`: one request, no questions (D-218). The plan
/// runs to the end of the period already paid for.
pub async fn cancel(State(s): State<AppState>, headers: HeaderMap) -> R<StatusCode> {
    blocking(move || {
        let h = hosted(&s)?;
        let a = account_of(&s, &headers)?;
        let p = need_plan(h, &a)?;
        let sub = p.subscription.ok_or_else(|| {
            ApiErr::conflict(
                "There is no paid plan to cancel. The free trial simply ends; nothing is charged.",
            )
        })?;
        account_cap(h, &a, "billing", BILLING_CHANGES_PER_DAY, s.now(), false)?;
        if let Err(e) = h.providers.billing.cancel(&sub, false) {
            // Stale here? Ask the payment service (review L3).
            if ended_at_provider(h, &sub) {
                let mail = plans::lapse(&h.db(), &h.cfg, &p.r#ref, s.now())?;
                if let Some(m) = mail {
                    let _ = h.providers.mailer.send(&m);
                }
                return Ok(StatusCode::ACCEPTED);
            }
            return Err(provider_err(e));
        }
        Ok(StatusCode::ACCEPTED)
    })
    .await
}

/// `POST /v1/account/resume`: take back a cancellation not yet in effect.
pub async fn resume(State(s): State<AppState>, headers: HeaderMap) -> R<StatusCode> {
    blocking(move || {
        let h = hosted(&s)?;
        let a = account_of(&s, &headers)?;
        let p = need_plan(h, &a)?;
        let sub = p
            .subscription
            .ok_or_else(|| ApiErr::conflict("There is no plan to resume."))?;
        account_cap(h, &a, "billing", BILLING_CHANGES_PER_DAY, s.now(), false)?;
        h.providers.billing.resume(&sub).map_err(provider_err)?;
        Ok(StatusCode::ACCEPTED)
    })
    .await
}

/// `POST /v1/account/delete`: the account, its household's encrypted copy
/// and everything shared with extras, now. The paid plan is cancelled at
/// once first; if the payment service cannot be reached, nothing is
/// deleted (so nobody keeps paying for a deleted account).
pub async fn delete_account(
    State(s): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> R<StatusCode> {
    blocking(move || {
        let h = hosted(&s)?;
        let a = account_of(&s, &headers)?;
        let req: DeleteAccount = json(&body)?;
        if normal_email(&req.email).as_deref() != Some(a.email.as_str()) {
            return Err(ApiErr::bad(
                "Type the account's e-mail address to confirm deleting it.",
            ));
        }
        let p = plan_of(h, &a)?;
        if let Some(p) = &p {
            if let Some(sub) = &p.subscription
                && matches!(p.state.as_str(), "active" | "past_due")
                && let Err(e) = h.providers.billing.cancel(sub, true)
                && !ended_at_provider(h, sub)
            {
                return Err(provider_err(e));
            }
            plans::delete_household(&s, &p.r#ref)?;
        }
        let mut conn = h.db();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM households WHERE account = ?1", [&a.id])?;
        tx.execute("DELETE FROM sessions WHERE account = ?1", [&a.id])?;
        tx.execute("DELETE FROM signins WHERE email = ?1", [&a.email])?;
        tx.execute("DELETE FROM accounts WHERE id = ?1", [&a.id])?;
        tx.commit()?;
        let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        Ok(StatusCode::OK)
    })
    .await
}

/// `POST /v1/billing/webhook`: the payment service tells us what happened.
/// Checked in this order: signature and its age (forgery, replay), then
/// the event id (idempotency: a resent event changes nothing), then the
/// event's time against the newest already applied (order).
///
/// The signature is checked before anything else (review HO-1): a signed
/// delivery is never rate-limited, so junk from any number of addresses
/// cannot make the payment service's deliveries fail. Only requests that
/// fail the check spend a budget (`webhook-bad`, per address, with no
/// server-wide ceiling to use up), and each refusal logs an ALERT (at most
/// 50 a day).
pub async fn webhook(
    State(s): State<AppState>,
    ip: ClientIp,
    headers: HeaderMap,
    body: Bytes,
) -> R<StatusCode> {
    blocking(move || {
        let h = hosted(&s)?;
        let now = s.now();
        let sig = headers.get("paddle-signature").and_then(|v| v.to_str().ok());
        let ev = match h.providers.billing.webhook(sig, &body, now) {
            Ok(ev) => ev,
            Err(WebhookError::Malformed(m)) => {
                // Signed by the payment service, but not understood.
                super::alert(&format!("a signed billing webhook could not be read ({m}); nothing was applied"));
                return Err(ApiErr::bad(m));
            }
            Err(e) => {
                s.limit("webhook-bad", &ip.0)?;
                super::alert_daily(
                    &h.db(),
                    "webhook_refused",
                    now,
                    50,
                    "a billing webhook was refused (signature missing, wrong or too old); if Paddle's own deliveries fail, check the webhook secret",
                );
                return Err(match e {
                    WebhookError::Stale => ApiErr::new(StatusCode::UNAUTHORIZED, "stale", "signed too long ago"),
                    _ => ApiErr::new(StatusCode::UNAUTHORIZED, "bad_signature", "signature did not verify"),
                });
            }
        };
        let more = transactions_to_try(h, &ev);
        apply_event(h, &ev, now, &more)?;
        Ok(StatusCode::OK)
    })
    .await
}

/// For a subscription the server has no record of, and whose event names
/// no checkout of ours (Paddle names the transaction only on
/// `subscription.created`, so if that delivery was lost every later event
/// is a stranger): ask the payment service which transactions were billed
/// on it, so one of them can match a checkout (review HO-1). Asked before
/// the database is locked; a failure is logged and the event is then
/// handled as before (flagged).
fn transactions_to_try(h: &Hosted, ev: &super::providers::BillingEvent) -> Vec<String> {
    let BillingKind::Subscription {
        subscription,
        transaction,
        ..
    } = &ev.kind
    else {
        return vec![];
    };
    let known = {
        let conn = h.db();
        let has_sub: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM households WHERE subscription = ?1)",
                [subscription],
                |r| r.get(0),
            )
            .unwrap_or(true);
        let has_checkout: bool = match transaction {
            Some(t) => conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM checkouts WHERE id = ?1)",
                    [t],
                    |r| r.get(0),
                )
                .unwrap_or(true),
            None => false,
        };
        has_sub || has_checkout
    };
    if known {
        return vec![];
    }
    match h.providers.billing.lookup_subscription(subscription) {
        Ok(Some((_, txns))) => txns,
        Ok(None) => vec![],
        Err(e) => {
            eprintln!(
                "housewright-server: looking up a subscription at the payment service failed: {e}"
            );
            vec![]
        }
    }
}

/// Apply one verified billing event (a webhook, or the payment service's
/// own record found by [`reconcile`]). `more_transactions` are other
/// transactions of the event's subscription to match against the
/// server's checkouts.
pub(crate) fn apply_event(
    h: &Hosted,
    ev: &super::providers::BillingEvent,
    now: u64,
    more_transactions: &[String],
) -> R<()> {
    let mut mail = None;
    let mut to_cancel: Option<String> = None;
    {
        let mut conn = h.db();
        let tx = conn.transaction()?;
        let fresh = tx.execute(
            "INSERT OR IGNORE INTO webhook_events (id, received_ms) VALUES (?1, ?2)",
            params![ev.id, now as i64],
        )?;
        if fresh == 0 {
            return Ok(());
        }
        match &ev.kind {
            BillingKind::Subscription {
                household: hint,
                subscription,
                transaction,
                customer,
                status,
                period,
                blocks,
                ends_ms,
            } => {
                // Which household: the one that already has this
                // subscription, else the one the server's own checkout
                // record names. The event's custom data is only a hint
                // and never decides (review M2).
                let known = tx
                    .query_row(
                        "SELECT ref FROM households WHERE subscription = ?1",
                        [subscription],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()?;
                let mut from_checkout = None;
                for t in transaction.iter().chain(more_transactions) {
                    from_checkout = tx
                        .query_row(
                            "SELECT household FROM checkouts WHERE id = ?1 AND what IN ('month', 'year')",
                            [t],
                            |r| r.get::<_, String>(0),
                        )
                        .optional()?;
                    if from_checkout.is_some() {
                        break;
                    }
                }
                let target = known.clone().or(from_checkout.clone());
                if let (Some(t), Some(hint)) = (&target, hint)
                    && t != hint
                {
                    flag(
                        &tx,
                        now,
                        Some(subscription),
                        "custom data names another household; the server's record was used",
                    )?;
                }
                let plan = target.and_then(|r| plans::by_ref(&tx, &r).ok().flatten());
                if plan.as_ref().is_some_and(|p| p.state == "deleting") {
                    // Being deleted right now (review HO-9): nothing is
                    // recorded, and the payment service retries later,
                    // when paying restores it as a fresh household.
                    return Err(ApiErr::new(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "busy",
                        "this household is being deleted; try again in a minute",
                    ));
                }
                match (plan, period) {
                    (None, _) if from_checkout.is_some() && status != "ended" => {
                        // Our checkout, but the account was deleted
                        // meanwhile: never keep billing it (review L3).
                        flag(
                            &tx,
                            now,
                            Some(subscription),
                            "subscription for a deleted account; cancelled",
                        )?;
                        to_cancel = Some(subscription.clone());
                    }
                    (None, _) => {
                        flag(
                            &tx,
                            now,
                            Some(subscription),
                            "subscription for no checkout this server made; ignored",
                        )?;
                    }
                    (Some(p), None) if known.is_some() && status != "trialing" => {
                        // A subscription we already apply whose items
                        // changed into something that is not one plan
                        // price: its status still counts (a cancellation
                        // must never be lost); its period and blocks do
                        // not (review HO-14).
                        flag(
                            &tx,
                            now,
                            Some(subscription),
                            "subscription items are not exactly one plan price; its status was applied, its period and blocks were not",
                        )?;
                        if ev.occurred_ms >= p.last_event_ms {
                            tx.execute(
                                "UPDATE households SET ends_ms = ?2, last_event_ms = ?3 WHERE ref = ?1",
                                params![p.r#ref, ends_ms.map(|v| v as i64), ev.occurred_ms as i64],
                            )?;
                            match status.as_str() {
                                "active" | "past_due" => {
                                    tx.execute(
                                        "UPDATE households SET state = ?2 WHERE ref = ?1 AND state IN ('active', 'past_due')",
                                        params![p.r#ref, status],
                                    )?;
                                }
                                _ => mail = plans::lapse(&tx, &h.cfg, &p.r#ref, now)?,
                            }
                        }
                    }
                    (Some(_), None) => {
                        flag(
                            &tx,
                            now,
                            Some(subscription),
                            "subscription without exactly one plan price; ignored",
                        )?;
                    }
                    (Some(_), Some(_)) if status == "trialing" => {
                        flag(
                            &tx,
                            now,
                            Some(subscription),
                            "Paddle trial; not treated as paid",
                        )?;
                    }
                    (Some(p), Some(_))
                        if known.is_none()
                            && status != "ended"
                            && p.subscription.is_some()
                            && matches!(p.state.as_str(), "active" | "past_due") =>
                    {
                        // A second payment for a household that is
                        // already paid: cancel it at once (review L3).
                        // A household whose server copy was deleted is
                        // not this case: paying again restores it as a
                        // fresh, empty space (review pass 2, P1; D-209).
                        flag(
                            &tx,
                            now,
                            Some(subscription),
                            "duplicate subscription; cancelled",
                        )?;
                        to_cancel = Some(subscription.clone());
                    }
                    (Some(p), Some(period)) => {
                        if ev.occurred_ms >= p.last_event_ms {
                            let household = &p.r#ref;
                            let customer =
                                customer_to_keep(&tx, now, &p, customer.as_deref(), subscription)?;
                            tx.execute(
                                "UPDATE households SET subscription = ?2, customer = COALESCE(customer, ?3),
                                     period = ?4, blocks = ?5, ends_ms = ?6, last_event_ms = ?7
                                 WHERE ref = ?1",
                                params![
                                    household,
                                    subscription,
                                    customer,
                                    period,
                                    *blocks as i64,
                                    ends_ms.map(|v| v as i64),
                                    ev.occurred_ms as i64
                                ],
                            )?;
                            match status.as_str() {
                                "active" | "past_due" => {
                                    // Paid (again): out of trial or read-only.
                                    tx.execute(
                                        "UPDATE households SET state = ?2, paid_ever = 1, trial_ends_ms = NULL,
                                             read_only_since_ms = NULL, delete_at_ms = NULL,
                                             warned1_ms = NULL, warned2_ms = NULL
                                         WHERE ref = ?1",
                                        params![household, status],
                                    )?;
                                }
                                _ => {
                                    mail = plans::lapse(&tx, &h.cfg, household, now)?;
                                }
                            }
                        }
                    }
                }
            }
            BillingKind::Purchase {
                transaction,
                what,
                quantity,
            } => {
                // Top-ups only for a checkout this server made, for the
                // same thing (review M2).
                let rec = tx
                    .query_row(
                        "SELECT household FROM checkouts WHERE id = ?1 AND what = ?2",
                        params![transaction, what],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()?;
                match rec {
                    Some(household) => {
                        let each = if what == "texts" {
                            h.cfg.caps.texts_topup
                        } else {
                            h.cfg.caps.labels_topup
                        };
                        let amount = (each as i64) * (*quantity as i64);
                        tx.execute(
                            "INSERT INTO topups (household, kind, remaining) VALUES (?1, ?2, ?3)
                             ON CONFLICT(household, kind) DO UPDATE SET remaining = remaining + excluded.remaining",
                            params![household, what, amount],
                        )?;
                        // Remembered, so a refund or chargeback can take it
                        // back (review HO-13).
                        tx.execute(
                            "INSERT OR REPLACE INTO topup_credits (txn, household, kind, amount, at_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
                            params![transaction, household, what, amount, now as i64],
                        )?;
                    }
                    None => flag(
                        &tx,
                        now,
                        None,
                        "top-up for no checkout this server made; ignored",
                    )?,
                }
            }
            BillingKind::Refused(note) => flag(&tx, now, None, note)?,
            BillingKind::Adjustment {
                transaction,
                action,
                status,
            } => {
                // Refunds and chargebacks (review HO-13). A top-up's units
                // are taken back (what is left of them); anything else is
                // for the operator to look at.
                let money_back = matches!(action.as_str(), "refund" | "chargeback");
                let done = if action == "refund" {
                    "refunded"
                } else {
                    "charged back"
                };
                let credit: Option<(String, String, i64)> = tx
                    .query_row(
                        "SELECT household, kind, amount FROM topup_credits WHERE txn = ?1",
                        [transaction],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?;
                match (money_back && status == "approved", credit) {
                    (true, Some((household, kind, amount))) => {
                        tx.execute(
                            "UPDATE topups SET remaining = MAX(0, remaining - ?3) WHERE household = ?1 AND kind = ?2",
                            params![household, kind, amount],
                        )?;
                        tx.execute("DELETE FROM topup_credits WHERE txn = ?1", [transaction])?;
                        flag(
                            &tx,
                            now,
                            None,
                            &format!("a {kind} top-up was {done}; its units were taken back"),
                        )?;
                    }
                    (true, None) => flag(
                        &tx,
                        now,
                        None,
                        &format!(
                            "a payment ({transaction}) was {done}; check the subscription at the payment service"
                        ),
                    )?,
                    (false, _) if action.starts_with("chargeback") => flag(
                        &tx,
                        now,
                        None,
                        &format!("a chargeback event ({action}, {status}) for {transaction}"),
                    )?,
                    (false, _) => {}
                }
            }
            BillingKind::Ignored => {}
        }
        tx.commit()?;
    }
    if let Some(sub) = to_cancel
        && let Err(e) = h.providers.billing.cancel(&sub, true)
    {
        super::alert(&format!("cancelling an orphaned subscription failed: {e}"));
    }
    if let Some(m) = mail
        && let Err(e) = h.providers.mailer.send(&m)
    {
        eprintln!("housewright-server: warning e-mail failed: {e}");
    }
    Ok(())
}

/// The customer an event may record for a household (review HO-4): a
/// household keeps the customer the server made for it; an event naming
/// another is flagged and never replaces it, and a customer another
/// household already has is never given to this one.
fn customer_to_keep(
    tx: &rusqlite::Connection,
    now: u64,
    p: &Plan,
    named: Option<&str>,
    subscription: &String,
) -> rusqlite::Result<Option<String>> {
    let Some(named) = named else {
        return Ok(None);
    };
    match &p.customer {
        Some(c) if c == named => Ok(None),
        Some(_) => {
            flag(
                tx,
                now,
                Some(subscription),
                "the payment service names another customer for this household's subscription; the household's own customer was kept (someone may have typed another person's address at the checkout)",
            )?;
            Ok(None)
        }
        None => {
            let taken: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM households WHERE customer = ?1 AND ref != ?2)",
                params![named, p.r#ref],
                |r| r.get(0),
            )?;
            if taken {
                flag(
                    tx,
                    now,
                    Some(subscription),
                    "the payment service names another household's customer; not recorded",
                )?;
                Ok(None)
            } else {
                Ok(Some(named.to_string()))
            }
        }
    }
}

/// Checkouts for a plan that are this young are checked once a day (review
/// HO-1): a payment whose webhook never arrived still becomes the plan.
const RECONCILE_MS: u64 = 7 * 86_400_000;
/// At most so many checkouts are asked about in one day's check.
const RECONCILE_MAX: i64 = 200;

/// Once a UTC day (from the minute tick): for each plan checkout of the
/// last seven days whose household still has no subscription, ask the
/// payment service whether it became one, and if so apply the payment
/// service's own record of it exactly as a webhook would be applied. A
/// payment found this way logs an ALERT: a webhook was lost.
pub(crate) fn reconcile(s: &AppState) {
    let Some(h) = s.hosted() else { return };
    let now = s.now();
    let checkouts: Vec<String> = {
        let conn = h.db();
        if !plans::bump_if_under(&conn, "job:reconcile", now, 1).unwrap_or(false) {
            return;
        }
        conn.prepare(
            "SELECT c.id FROM checkouts c JOIN households hh ON hh.ref = c.household
             WHERE c.what IN ('month', 'year') AND c.created_ms > ?1
               AND hh.subscription IS NULL AND hh.state != 'deleting'
             ORDER BY c.created_ms DESC LIMIT ?2",
        )
        .and_then(|mut st| {
            st.query_map(
                params![now.saturating_sub(RECONCILE_MS) as i64, RECONCILE_MAX],
                |r| r.get(0),
            )?
            .collect()
        })
        .unwrap_or_default()
    };
    for txn in checkouts {
        let found = h
            .providers
            .billing
            .subscription_of(&txn)
            .and_then(|sub| match sub {
                Some(sub) => h.providers.billing.lookup_subscription(&sub),
                None => Ok(None),
            });
        let (mut ev, mut txns) = match found {
            Ok(Some(x)) => x,
            Ok(None) => continue,
            Err(e) => {
                eprintln!(
                    "housewright-server: the daily payment check could not ask the payment service: {e}"
                );
                continue;
            }
        };
        let BillingKind::Subscription { subscription, .. } = &ev.kind else {
            continue;
        };
        let sub = subscription.clone();
        // One application per subscription and day; a real webhook later
        // is still applied (its own id), in order of time.
        ev.id = format!("reconcile:{sub}:{}", plans::day_of(now));
        txns.push(txn);
        if let Err(e) = apply_event(h, &ev, now, &txns) {
            eprintln!("housewright-server: the daily payment check failed: {e:?}");
            continue;
        }
        let now_known: bool = h
            .db()
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM households WHERE subscription = ?1)",
                [&sub],
                |r| r.get(0),
            )
            .unwrap_or(false);
        if now_known {
            super::alert(&format!(
                "a payment had not reached the server (subscription {sub}); it was applied from the payment service's own record. Check the webhook deliveries in Paddle."
            ));
        }
    }
}

/// Something about billing the operator should look at (review L3). The
/// server logs an ALERT line too (review HO-1); `billing_flags` keeps the
/// detail.
fn flag(
    conn: &rusqlite::Connection,
    now: u64,
    subscription: Option<&String>,
    note: &str,
) -> rusqlite::Result<()> {
    super::alert(&format!("billing needs a look: {note}"));
    conn.execute(
        "INSERT INTO billing_flags (at_ms, subscription, note) VALUES (?1, ?2, ?3)",
        params![now as i64, subscription, note],
    )?;
    Ok(())
}

// -- pages -------------------------------------------------------------------

const SIGNIN_HTML: &str = include_str!("../../hosted-pages/signin.html");
const SIGNIN_JS: &str = include_str!("../../hosted-pages/signin.js");
const TEST_CHECKOUT: &str = include_str!("../../hosted-pages/test-checkout.html");
const PRIVACY: &str = include_str!("../../../../docs/legal/privacy-policy.md");
const TERMS: &str = include_str!("../../../../docs/legal/terms-of-service.md");
const PAGE_CSP: &str = "default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; connect-src 'self'; form-action 'none'; frame-ancestors 'none'; base-uri 'none'";

fn page(body: String, ctype: &'static str) -> Response {
    let mut r = body.into_response();
    let h = r.headers_mut();
    h.insert("content-type", HeaderValue::from_static(ctype));
    h.insert(
        "content-security-policy",
        HeaderValue::from_static(PAGE_CSP),
    );
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("cache-control", HeaderValue::from_static("no-store"));
    r
}

fn seller(s: &AppState, text: &str) -> String {
    let (name, mail) = s
        .hosted()
        .map(|h| (h.cfg.seller_name.clone(), h.cfg.support_email.clone()))
        .unwrap_or_default();
    text.replace("{{SELLER_NAME}}", &name)
        .replace("{{SUPPORT_EMAIL}}", &mail)
}

pub async fn page_html(State(s): State<AppState>) -> Response {
    page(seller(&s, SIGNIN_HTML), "text/html; charset=utf-8")
}
pub async fn page_js() -> Response {
    page(SIGNIN_JS.into(), "text/javascript; charset=utf-8")
}
pub async fn test_checkout(State(s): State<AppState>) -> Response {
    // Only with the test payment provider (review N1).
    if s.hosted().is_none_or(|h| h.cfg.providers.billing != "fake") {
        return StatusCode::NOT_FOUND.into_response();
    }
    page(seller(&s, TEST_CHECKOUT), "text/html; charset=utf-8")
}
pub async fn page_redirect() -> Response {
    let mut r = StatusCode::PERMANENT_REDIRECT.into_response();
    r.headers_mut()
        .insert("location", HeaderValue::from_static("a/"));
    r
}
pub async fn legal_privacy(State(s): State<AppState>) -> Response {
    page(seller(&s, PRIVACY), "text/plain; charset=utf-8")
}
pub async fn legal_terms(State(s): State<AppState>) -> Response {
    page(seller(&s, TERMS), "text/plain; charset=utf-8")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emails() {
        assert_eq!(
            normal_email(" Pat@Example.ORG ").as_deref(),
            Some("pat@example.org")
        );
        for bad in [
            "",
            "pat",
            "pat@",
            "@x.org",
            "pat@x",
            "a b@x.org",
            "a@b@x.org",
            "a@x.org,b@y.org",
            "a@.org",
            // Review HO-6: no comments, quoting, non-ASCII local parts,
            // address literals or doubled dots.
            "pat(comment)@x.org",
            "\"pat\"@x.org",
            "pät@x.org",
            "pat@[1.2.3.4]",
            "pat@1.2.3.4",
            "pa..t@x.org",
            ".pat@x.org",
            "pat@x..org",
            "pat@-x.org",
            "pat@x.123",
        ] {
            assert!(normal_email(bad).is_none(), "{bad}");
        }
        assert_eq!(
            normal_email("Pat@Bücher.example").as_deref(),
            Some("pat@xn--bcher-kva.example")
        );
        assert_eq!(
            normal_email("o'brien+x@x.org").as_deref(),
            Some("o'brien+x@x.org")
        );
        for (a, k) in [
            ("v.i.c+1@googlemail.com", "vic@gmail.com"),
            ("vic@gmail.com", "vic@gmail.com"),
            ("pat+news@x.org", "pat@x.org"),
            ("p.at@x.org", "p.at@x.org"),
            ("+x@x.org", "+x@x.org"),
        ] {
            assert_eq!(mailbox_key(a), k, "{a}");
        }
    }
}
