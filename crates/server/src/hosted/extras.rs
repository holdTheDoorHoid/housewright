//! The paid extras (Owner, D-198; D-16): reminders by e-mail, web push and
//! text message, and AI label reading. Each is switched on per household
//! by an owner after a screen that lists exactly what will be shared
//! (D-214), and only that is accepted here: the request types refuse
//! unknown fields, titles are refused for a destination set up without
//! them, and nothing else about the household ever reaches the server
//! unencrypted. Turning an extra off deletes what was shared with it.
//!
//! What each extra receives:
//!
//! | Extra | Kept on the server | For how long |
//! |---|---|---|
//! | `email_reminders` | the address; each reminder's due time and (if chosen) title | until sent, or the extra is turned off |
//! | `push_reminders` | the browser's push address and keys; due time and (if chosen) title | the same |
//! | `text_reminders` | the phone number; due time and (if chosen) title | the same |
//! | `ai_labels` | nothing: the one photo is passed to the label reader and dropped | never stored |
//!
//! Texts and label readings are counted per household per month against
//! the included allowance and any top-ups (D-200). Past it, a text
//! reminder goes by e-mail or push if this person set one up, and label
//! reading says to type instead; nothing is ever billed by surprise.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use housewright_crypto::encoding::unb64;
use housewright_crypto::roster::DeviceRole;
use housewright_crypto::wire::*;
use rusqlite::{Connection, OptionalExtension, params};
use serde::de::DeserializeOwned;

use super::plans::{self, Plan};
use super::providers::{Email, PushMessage, PushOutcome};
use super::{Hosted, hash, random_hex};
use crate::{ApiErr, AppState, Authed, device_of};

type R<T> = Result<T, ApiErr>;

pub const EXTRAS: [&str; 4] = [
    "email_reminders",
    "push_reminders",
    "text_reminders",
    "ai_labels",
];
/// The disclosure screen's version the app must have shown (D-214). A
/// new screen (because more would be shared) bumps it, and the server
/// then refuses the old one.
pub const DISCLOSURE_VERSION: u32 = housewright_crypto::wire::EXTRAS_DISCLOSURE_VERSION;
/// Largest label photo (decoded): the app shrinks photos well below this.
pub const LABEL_BYTES: usize = 5 * 1024 * 1024;
pub const LABEL_BODY: usize = LABEL_BYTES * 4 / 3 + 4096;
const MAX_REMINDERS: usize = 400;
const MAX_TITLE: usize = 120;
/// How far ahead reminders may be shared: the 60 days the disclosure
/// screen says, plus a day of slack (review N2).
const HORIZON_MS: u64 = 61 * 86_400_000;
const PER_DEVICE: i64 = 5;
const PER_HOUSEHOLD: i64 = 30;
const CODE_MS: u64 = 15 * 60 * 1000;
/// A reminder more than this late is dropped, not sent (the device's own
/// notification has long since covered it).
const STALE_MS: u64 = 6 * 3600 * 1000;
/// How far in the past a shared due time may be (review HO-3). The app
/// shares only reminders still to come by its own clock, and a signed
/// request's clock is within five minutes of the server's, so ten
/// minutes refuses nothing an honest app sends; anything older is a
/// queue filled to be sent at once.
const PAST_MS: u64 = 10 * 60 * 1000;
/// Reminders of one household taken in each minute's round before any
/// household gets more (review HO-3): one household's queue can only
/// delay its own reminders.
const PER_HOUSEHOLD_ROUND: i64 = 5;
/// Reminders sent in one minute's round, in all.
const ROUND: i64 = 500;

fn extra_for(channel: &str) -> Option<&'static str> {
    match channel {
        "email" => Some("email_reminders"),
        "push" => Some("push_reminders"),
        "sms" => Some("text_reminders"),
        _ => None,
    }
}

fn json<T: DeserializeOwned>(body: &[u8]) -> R<T> {
    // Unknown fields are refused by the types (D-214): a client cannot
    // send more than the disclosure screen listed.
    serde_json::from_slice(body).map_err(|e| ApiErr::bad(format!("bad request body: {e}")))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> R<T> + Send + 'static) -> R<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| ApiErr::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", "busy"))?
}

/// The device, its household's plan, and the hosted state.
fn household(
    s: &AppState,
    space: &str,
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
    body: &[u8],
) -> R<(Authed, Plan)> {
    let h = s.hosted().ok_or_else(ApiErr::not_found)?;
    let sp = space.parse().map_err(|_| ApiErr::not_found())?;
    let me = device_of(s, method, uri, headers, body, sp)?;
    if me.role == DeviceRole::Recovery {
        return Err(ApiErr::forbidden("not for the recovery key"));
    }
    let p = plans::by_space(&h.db(), space)?.ok_or_else(ApiErr::not_found)?;
    Ok((me, p))
}

fn is_on(conn: &Connection, r: &str, extra: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM extras WHERE household = ?1 AND extra = ?2)",
        params![r, extra],
        |r| r.get(0),
    )
}

/// `GET /v1/s/{space}/hosting`: the plan, for every device of the
/// household (the calm lapse banner, storage, allowances).
pub async fn hosting_view(
    State(s): State<AppState>,
    Path(space): Path<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> R<Json<PlanView>> {
    blocking(move || {
        let (_, p) = household(&s, &space, &method, &uri, &headers, &body)?;
        Ok(Json(plans::view(&s, &p)?))
    })
    .await
}

/// `PUT /v1/s/{space}/extras/{extra}`: an owner switches it on.
pub async fn extra_on(
    State(s): State<AppState>,
    Path((space, extra)): Path<(String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> R<StatusCode> {
    blocking(move || {
        let (me, p) = household(&s, &space, &method, &uri, &headers, &body)?;
        if !me.role.can_manage() {
            return Err(ApiErr::forbidden("Only an owner can switch on an extra for the household."));
        }
        if !EXTRAS.contains(&extra.as_str()) {
            return Err(ApiErr::not_found());
        }
        if !plans::extras_run(&p) {
            return Err(plans::read_only_err());
        }
        let req: ExtraOn = json(&body)?;
        if req.disclosure != DISCLOSURE_VERSION {
            return Err(ApiErr::conflict(
                "This app shows an older description of what this extra shares. Update the app first.",
            ));
        }
        let h = s.hosted().ok_or_else(ApiErr::not_found)?;
        if matches!(extra.as_str(), "text_reminders" | "ai_labels") && !paid(&p) {
            return Err(paid_only());
        }
        if extra == "push_reminders" && h.vapid.is_none() {
            return Err(ApiErr::conflict("Push reminders are not offered by this server."));
        }
        h.db().execute(
            "INSERT INTO extras (household, extra, on_ms, disclosure) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(household, extra) DO UPDATE SET disclosure = excluded.disclosure",
            params![p.r#ref, extra, s.now() as i64, req.disclosure],
        )?;
        Ok(StatusCode::OK)
    })
    .await
}

/// `DELETE /v1/s/{space}/extras/{extra}`: off, and what was shared with it
/// is deleted now. Allowed in every state, read-only included.
pub async fn extra_off(
    State(s): State<AppState>,
    Path((space, extra)): Path<(String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> R<StatusCode> {
    blocking(move || {
        let (me, p) = household(&s, &space, &method, &uri, &headers, &body)?;
        if !me.role.can_manage() {
            return Err(ApiErr::forbidden("Only an owner can switch an extra off for the household. You can remove your own reminder addresses."));
        }
        if !EXTRAS.contains(&extra.as_str()) {
            return Err(ApiErr::not_found());
        }
        let h = s.hosted().ok_or_else(ApiErr::not_found)?;
        let mut conn = h.db();
        let tx = conn.transaction()?;
        let channel = match extra.as_str() {
            "email_reminders" => Some("email"),
            "push_reminders" => Some("push"),
            "text_reminders" => Some("sms"),
            _ => None,
        };
        if let Some(c) = channel {
            plans::forget_extras(&tx, &p.r#ref, Some(c))?;
        }
        tx.execute(
            "DELETE FROM extras WHERE household = ?1 AND extra = ?2",
            params![p.r#ref, extra],
        )?;
        tx.commit()?;
        Ok(StatusCode::OK)
    })
    .await
}

/// An address partly hidden, for lists.
fn shown(channel: &str, address: Option<&str>) -> String {
    match (channel, address) {
        ("email", Some(a)) => match a.split_once('@') {
            Some((l, d)) => format!("{}…@{d}", l.chars().next().unwrap_or('?')),
            None => "…".into(),
        },
        ("sms", Some(a)) => {
            let tail: String = a
                .chars()
                .rev()
                .take(4)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            format!("•••• {tail}")
        }
        ("push", _) => "this browser".into(),
        _ => "…".into(),
    }
}

/// `GET /v1/s/{space}/extras/destinations`: this device's.
pub async fn list_destinations(
    State(s): State<AppState>,
    Path(space): Path<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> R<Json<DestinationList>> {
    blocking(move || {
        let (me, p) = household(&s, &space, &method, &uri, &headers, &body)?;
        let h = s.hosted().ok_or_else(ApiErr::not_found)?;
        let conn = h.db();
        let mut stmt = conn.prepare(
            "SELECT id, channel, address, include_title, verified FROM destinations
             WHERE household = ?1 AND device = ?2 ORDER BY created_ms",
        )?;
        let destinations = stmt
            .query_map(params![p.r#ref, me.id.to_string()], |r| {
                let channel: String = r.get(1)?;
                let address: Option<String> = r.get(2)?;
                Ok(DestinationView {
                    id: r.get(0)?,
                    shown: shown(&channel, address.as_deref()),
                    channel,
                    include_title: r.get::<_, i64>(3)? != 0,
                    verified: r.get::<_, i64>(4)? != 0,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Json(DestinationList { destinations }))
    })
    .await
}

/// US numbers in E.164, area codes of the 50 states and DC only (D-06,
/// D-222; review H2).
pub(crate) fn phone_ok(p: &str) -> bool {
    super::nanp::us_mobile_ok(p)
}

fn push_ok(h: &Hosted, sub: &PushSubscription) -> bool {
    h.cfg.push.endpoint_ok(&sub.endpoint).is_some()
        && super::webpush::check_keys(&sub.p256dh, &sub.auth)
}

/// Texts and AI label reading come with a paid plan (D-221, review H2).
fn paid(p: &Plan) -> bool {
    matches!(p.state.as_str(), "active" | "past_due")
}

fn paid_only() -> ApiErr {
    ApiErr::new(
        StatusCode::CONFLICT,
        "paid_plan_needed",
        "Texts and AI label reading come with a paid plan. The free trial has e-mail and push reminders.",
    )
}

fn new_code() -> R<String> {
    let b = housewright_crypto::primitives::random::<4>()
        .map_err(|_| ApiErr::bad("random number generator failed"))?;
    Ok(format!("{:06}", u32::from_be_bytes(b) % 1_000_000))
}

/// `POST /v1/s/{space}/extras/destinations`.
pub async fn add_destination(
    State(s): State<AppState>,
    Path(space): Path<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> R<Json<DestinationCreated>> {
    blocking(move || {
        let (me, p) = household(&s, &space, &method, &uri, &headers, &body)?;
        let h = s.hosted().ok_or_else(ApiErr::not_found)?;
        let req: NewDestination = json(&body)?;
        let extra = extra_for(&req.channel).ok_or_else(|| ApiErr::bad("unknown channel"))?;
        if !plans::extras_run(&p) {
            return Err(plans::read_only_err());
        }
        if req.channel == "sms" && !paid(&p) {
            return Err(paid_only());
        }
        // Per household, after the signature (review HO-8).
        s.limit("destination", &format!("hh:{}", p.r#ref))?;
        let now = s.now();
        let (address, push) = match req.channel.as_str() {
            "email" => {
                if req.push.is_some() {
                    return Err(ApiErr::bad("an e-mail destination has no push subscription"));
                }
                let a = req
                    .address
                    .as_deref()
                    .and_then(super::accounts::normal_email)
                    .ok_or_else(|| ApiErr::bad("That doesn't look like an e-mail address."))?;
                (Some(a), None)
            }
            "sms" => {
                if req.push.is_some() {
                    return Err(ApiErr::bad("a text destination has no push subscription"));
                }
                let a: String = req
                    .address
                    .as_deref()
                    .unwrap_or("")
                    .chars()
                    .filter(|c| *c == '+' || c.is_ascii_digit())
                    .collect();
                let a = if a.len() == 10 { format!("+1{a}") } else { a };
                if !phone_ok(&a) {
                    return Err(ApiErr::bad("Texts go to US mobile numbers for now (+1 and ten digits)."));
                }
                (Some(a), None)
            }
            _ => {
                if req.address.is_some() {
                    return Err(ApiErr::bad("a push destination has no address"));
                }
                let sub = req.push.clone().ok_or_else(|| ApiErr::bad("the push subscription is missing"))?;
                if !push_ok(h, &sub) {
                    return Err(ApiErr::bad("This browser's push service is not one this server sends to."));
                }
                (None, Some(sub))
            }
        };
        let id = random_hex::<16>();
        let code = if push.is_none() { Some(new_code()?) } else { None };
        let mut spent = None;
        let mut taken: Vec<String> = Vec::new();
        {
            let conn = h.db();
            if !is_on(&conn, &p.r#ref, extra)? {
                return Err(ApiErr::conflict("An owner needs to switch this extra on for the household first."));
            }
            let mine: i64 = conn.query_row(
                "SELECT COUNT(*) FROM destinations WHERE household = ?1 AND device = ?2",
                params![p.r#ref, me.id.to_string()],
                |r| r.get(0),
            )?;
            let all: i64 = conn.query_row(
                "SELECT COUNT(*) FROM destinations WHERE household = ?1",
                [&p.r#ref],
                |r| r.get(0),
            )?;
            if mine >= PER_DEVICE || all >= PER_HOUSEHOLD {
                return Err(ApiErr::conflict("That is as many reminder addresses as one household can have. Remove one first."));
            }
            // Review M3 and pass 2, P3: codes go to strangers' addresses
            // too, so they are limited per (address, household), per
            // address overall (a higher ceiling, so one household cannot
            // lock an address out for everyone), per household and
            // service-wide, with trials limited to a smaller share. The
            // counters survive removing and adding again, and are given
            // back if the code is not sent.
            let refuse = |conn: &Connection, taken: &[String], code: &'static str, status: StatusCode, msg: &'static str| -> R<()> {
                for k in taken {
                    plans::unbump(conn, k, now)?;
                }
                Err(ApiErr::new(status, code, msg))
            };
            if let Some(a) = &address {
                let lim = &h.cfg.limits;
                // Counted per mailbox for e-mail (review HO-6), so `+tags` and
                // Gmail's dots do not multiply the limits.
                let addr = if req.channel == "email" {
                    h.keyed(&super::accounts::mailbox_key(a))
                } else {
                    h.keyed(a)
                };
                let checks: Vec<(String, u32, &'static str)> = {
                    let mut v = vec![
                        (format!("rcpt:{addr}:{}", p.r#ref), lim.codes_per_recipient_day, "That address has been sent as many codes from this household as it can get today. Try again tomorrow."),
                        (format!("adds:{}", p.r#ref), lim.adds_per_household_day, "This household has added as many reminder addresses as it can today. Try again tomorrow."),
                    ];
                    // The address-wide total, except for the paying
                    // account's own sign-in address: other households
                    // cannot use it up for its owner (review pass 3, Q3).
                    let own: Option<String> = conn
                        .query_row(
                            "SELECT a.email FROM accounts a JOIN households hh ON hh.account = a.id WHERE hh.ref = ?1",
                            [&p.r#ref],
                            |r| r.get(0),
                        )
                        .optional()?;
                    if !(req.channel == "email"
                        && own.as_deref().map(super::accounts::mailbox_key)
                            == Some(super::accounts::mailbox_key(a)))
                    {
                        v.push((format!("rcptall:{addr}"), lim.codes_per_address_day, "That address has been sent as many codes as it can get today. Try again tomorrow."));
                    }
                    if req.channel == "email" {
                        if !paid(&p) {
                            v.push(("svc:code_mail_trial".into(), lim.daily_code_mail_trial, "Housewright hosting has sent as many codes as it can today. Please try again tomorrow."));
                        }
                        v.push(("svc:code_mail".into(), lim.daily_code_mail, "Housewright hosting has sent as many codes as it can today. Please try again tomorrow."));
                    }
                    v
                };
                for (key, limit, msg) in checks {
                    if !plans::bump_if_under(&conn, &key, now, limit)? {
                        let (code, status) = if key.starts_with("svc:") {
                            ("busy", StatusCode::SERVICE_UNAVAILABLE)
                        } else {
                            ("rate_limited", StatusCode::TOO_MANY_REQUESTS)
                        };
                        refuse(&conn, &taken, code, status, msg)?;
                    }
                    taken.push(key);
                }
            }
            // The code text is reserved before it is sent (review L4).
            if req.channel == "sms" {
                spent = plans::spend(&conn, &h.cfg, &p, "texts", now)?;
                if spent.is_none() {
                    refuse(&conn, &taken, "texts_used_up", StatusCode::CONFLICT, "No texts are left to send the confirmation code now. Try again next month, or use e-mail or push meanwhile.")?;
                }
            }
            conn.execute(
                "INSERT INTO destinations (id, household, device, channel, address, endpoint, p256dh, auth, include_title, verified, code_hash, code_expires_ms, created_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![
                    id,
                    p.r#ref,
                    me.id.to_string(),
                    req.channel,
                    address,
                    push.as_ref().map(|x| x.endpoint.clone()),
                    push.as_ref().map(|x| x.p256dh.clone()),
                    push.as_ref().map(|x| x.auth.clone()),
                    req.include_title as i64,
                    code.is_none() as i64,
                    code.as_ref().map(|c| hash(&format!("{id}:{c}"))),
                    code.as_ref().map(|_| (now + CODE_MS) as i64),
                    now as i64
                ],
            )?;
        }
        if let (Some(c), Some(a)) = (&code, &address) {
            let sent = if req.channel == "email" {
                h.providers.mailer.send(&Email {
                    to: a.clone(),
                    subject: format!("Housewright reminder code: {c}"),
                    text: format!(
                        "Your code is {c}. Type it in Housewright to send reminders to this address.\n\nIf you did not ask for this, ignore it; nothing will be sent.\n\n{}",
                        h.cfg.seller_name
                    ),
                })
            } else {
                h.providers.sms.send(
                    a,
                    &format!("Housewright code: {c}. Type it in the app to get reminders by text here. Reply STOP to stop."),
                )
            };
            if let Err(e) = sent {
                eprintln!("housewright-server: confirmation code failed: {e}");
                let conn = h.db();
                conn.execute("DELETE FROM destinations WHERE id = ?1", [&id])?;
                if let Some(sp) = spent {
                    plans::refund(&conn, &p, "texts", sp, now)?;
                }
                for k in &taken {
                    plans::unbump(&conn, k, now)?;
                }
                return Err(ApiErr::new(
                    StatusCode::BAD_GATEWAY,
                    "send_failed",
                    "We couldn't send the code just now. Try again in a minute.",
                ));
            }
        }
        Ok(Json(DestinationCreated {
            id,
            needs_code: code.is_some(),
        }))
    })
    .await
}

fn own_destination(conn: &Connection, id: &str, r: &str, device: &str) -> R<(String, bool, bool)> {
    let row: Option<(String, String, i64, i64)> = conn
        .query_row(
            "SELECT device, channel, include_title, verified FROM destinations WHERE id = ?1 AND household = ?2",
            params![id, r],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    match row {
        Some((d, channel, t, v)) if d == device => Ok((channel, t != 0, v != 0)),
        _ => Err(ApiErr::not_found()),
    }
}

/// `POST /v1/s/{space}/extras/destinations/{id}/verify`.
pub async fn verify_destination(
    State(s): State<AppState>,
    Path((space, id)): Path<(String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> R<StatusCode> {
    blocking(move || {
        let (me, p) = household(&s, &space, &method, &uri, &headers, &body)?;
        let h = s.hosted().ok_or_else(ApiErr::not_found)?;
        let req: VerifyDestination = json(&body)?;
        let conn = h.db();
        own_destination(&conn, &id, &p.r#ref, &me.id.to_string())?;
        let (code_hash, expires, attempts): (Option<String>, Option<i64>, i64) = conn.query_row(
            "SELECT code_hash, code_expires_ms, code_attempts FROM destinations WHERE id = ?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let typed: String = req.code.chars().filter(|c| c.is_ascii_digit()).collect();
        let fresh = expires.is_some_and(|e| e as u64 > s.now()) && attempts < 5;
        let ok = fresh
            && code_hash.is_some_and(|c| {
                bool::from(subtle::ConstantTimeEq::ct_eq(
                    c.as_bytes(),
                    hash(&format!("{id}:{typed}")).as_bytes(),
                ))
            });
        if !ok {
            conn.execute(
                "UPDATE destinations SET code_attempts = code_attempts + 1 WHERE id = ?1",
                [&id],
            )?;
            return Err(ApiErr::new(
                StatusCode::UNAUTHORIZED,
                "wrong_code",
                if fresh {
                    "That code doesn't match. Check the message and try again."
                } else {
                    "That code has expired. Remove this address and add it again for a new one."
                },
            ));
        }
        conn.execute(
            "UPDATE destinations SET verified = 1, code_hash = NULL, code_expires_ms = NULL WHERE id = ?1",
            [&id],
        )?;
        Ok(StatusCode::OK)
    })
    .await
}

/// `DELETE /v1/s/{space}/extras/destinations/{id}`: always allowed; the
/// address and its reminders are deleted.
pub async fn remove_destination(
    State(s): State<AppState>,
    Path((space, id)): Path<(String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> R<StatusCode> {
    blocking(move || {
        let (me, p) = household(&s, &space, &method, &uri, &headers, &body)?;
        let h = s.hosted().ok_or_else(ApiErr::not_found)?;
        let mut conn = h.db();
        let owner = me.role.can_manage();
        let device: Option<String> = conn
            .query_row(
                "SELECT device FROM destinations WHERE id = ?1 AND household = ?2",
                params![id, p.r#ref],
                |r| r.get(0),
            )
            .optional()?;
        match device {
            Some(d) if d == me.id.to_string() || owner => {}
            _ => return Err(ApiErr::not_found()),
        }
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM reminders WHERE destination = ?1", [&id])?;
        tx.execute("DELETE FROM destinations WHERE id = ?1", [&id])?;
        tx.commit()?;
        Ok(StatusCode::OK)
    })
    .await
}

/// Make a title safe to put in an e-mail subject, a text or a push:
/// printable characters only, one line, at most 120 characters.
fn clean_title(t: &str) -> Option<String> {
    let t: String = t
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let t: String = t.chars().take(MAX_TITLE).collect();
    (!t.is_empty()).then_some(t)
}

/// `PUT /v1/s/{space}/extras/destinations/{id}/reminders`: the whole
/// upcoming schedule for one of this device's destinations.
pub async fn put_reminders(
    State(s): State<AppState>,
    Path((space, id)): Path<(String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> R<StatusCode> {
    blocking(move || {
        let (me, p) = household(&s, &space, &method, &uri, &headers, &body)?;
        if !plans::extras_run(&p) {
            return Err(plans::read_only_err());
        }
        let h = s.hosted().ok_or_else(ApiErr::not_found)?;
        let req: ReminderSchedule = json(&body)?;
        if req.reminders.len() > MAX_REMINDERS {
            return Err(ApiErr::bad("too many reminders at once"));
        }
        let now = s.now();
        let mut conn = h.db();
        let (_, include_title, verified) = own_destination(&conn, &id, &p.r#ref, &me.id.to_string())?;
        if !verified {
            return Err(ApiErr::conflict("Confirm this address with its code first."));
        }
        // Per destination (review HO-3): the app sends a schedule only when
        // it changed, after a sync.
        s.limit("reminders-put", &format!("dest:{id}"))?;
        let mut rows = Vec::with_capacity(req.reminders.len());
        for r in &req.reminders {
            if r.due_ms + PAST_MS < now || r.due_ms > now + HORIZON_MS {
                return Err(ApiErr::bad("a reminder's time is out of range"));
            }
            let title = match &r.title {
                Some(_) if !include_title => {
                    return Err(ApiErr::bad(
                        "This address was set up to get reminders without task titles, so titles are not accepted.",
                    ));
                }
                Some(t) => clean_title(t),
                None => None,
            };
            rows.push((r.due_ms, title));
        }
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM reminders WHERE destination = ?1 AND sent_ms IS NULL",
            [&id],
        )?;
        for (due, title) in rows {
            tx.execute(
                "INSERT INTO reminders (destination, due_ms, title) VALUES (?1, ?2, ?3)",
                params![id, due as i64, title],
            )?;
        }
        // Sent reminders are kept a week (so a resent schedule does not
        // send them twice), then dropped.
        tx.execute(
            "DELETE FROM reminders WHERE destination = ?1 AND sent_ms IS NOT NULL AND sent_ms < ?2",
            params![id, now as i64 - 7 * 86_400_000],
        )?;
        tx.commit()?;
        Ok(StatusCode::OK)
    })
    .await
}

/// `POST /v1/s/{space}/extras/labels`: read one photo (D-211). The photo
/// is never stored or logged; the draft is returned and forgotten.
pub async fn read_label(
    State(s): State<AppState>,
    Path(space): Path<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> R<Json<LabelDraft>> {
    blocking(move || {
        let (_, p) = household(&s, &space, &method, &uri, &headers, &body)?;
        let h = s.hosted().ok_or_else(ApiErr::not_found)?;
        if !plans::extras_run(&p) {
            return Err(plans::read_only_err());
        }
        if !paid(&p) {
            return Err(paid_only());
        }
        s.limit("labels", &format!("hh:{}", p.r#ref))?;
        let req: LabelPhoto = json(&body)?;
        if !matches!(req.media_type.as_str(), "image/jpeg" | "image/png" | "image/webp") {
            return Err(ApiErr::bad("Send a JPEG, PNG or WebP photo."));
        }
        let image = unb64(&req.image).map_err(|_| ApiErr::bad("bad photo"))?;
        if image.is_empty() || image.len() > LABEL_BYTES {
            return Err(ApiErr::new(StatusCode::PAYLOAD_TOO_LARGE, "too_large", "That photo is too large."));
        }
        let now = s.now();
        // Reserved before the call, atomically, and given back if it fails
        // (review L4): concurrent requests cannot overspend.
        let spent = {
            let conn = h.db();
            if !is_on(&conn, &p.r#ref, "ai_labels")? {
                return Err(ApiErr::conflict("An owner needs to switch on AI label reading first."));
            }
            match plans::spend(&conn, &h.cfg, &p, "labels", now)? {
                Some(sp) => sp,
                None if plans::service_full(&conn, &h.cfg, "labels", now)? => {
                    return Err(ApiErr::new(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "labels_busy",
                        "AI label reading has reached its limit for today. You can type the details in, or read the label on this device, and try again tomorrow.",
                    ));
                }
                None => {
                    return Err(ApiErr::new(
                        StatusCode::CONFLICT,
                        "labels_used_up",
                        "This month's AI label readings are used up. You can type the details in, or read the label on this device; the allowance resets on the first of the month.",
                    ));
                }
            }
        };
        match h.providers.labels.read(&req.media_type, &image) {
            Ok(draft) => Ok(Json(draft)),
            Err(e) => {
                eprintln!("housewright-server: label reading failed: {e}");
                plans::refund(&h.db(), &p, "labels", spent, now)?;
                Err(ApiErr::new(
                    StatusCode::BAD_GATEWAY,
                    "label_failed",
                    "The label couldn't be read just now. Nothing was counted; try again, or type the details in.",
                ))
            }
        }
    })
    .await
}

struct Due {
    id: i64,
    destination: String,
    household: String,
    device: String,
    channel: String,
    address: Option<String>,
    endpoint: Option<String>,
    p256dh: Option<String>,
    auth: Option<String>,
    title: Option<String>,
}

/// What may be sent now (review HO-3).
enum Gate {
    Send,
    /// This destination or household has had its day's share: dropped
    /// (its own queue, nobody else's).
    Drop,
    /// The service's daily ceiling for the channel is reached: wait.
    Wait,
}

/// The service-wide daily counter for e-mail or push reminders.
fn channel_ceiling(h: &Hosted, channel: &str) -> Option<(&'static str, u32)> {
    match channel {
        "email" => Some(("svc:reminder_mail", h.cfg.limits.daily_reminder_mail)),
        "push" => Some(("svc:push", h.cfg.limits.daily_push)),
        _ => None,
    }
}

/// Spend one of the destination's, the household's and (for e-mail and
/// push) the service's daily reminder sends. Texts have their own
/// ceiling ([`plans::spend`]).
fn gate(conn: &Connection, h: &Hosted, d: &Due, now: u64) -> rusqlite::Result<Gate> {
    let lim = &h.cfg.limits;
    let dest = format!("sent:dest:{}", d.destination);
    if !plans::bump_if_under(conn, &dest, now, lim.reminders_per_destination_day)? {
        return Ok(Gate::Drop);
    }
    let hh = format!("sent:hh:{}", d.household);
    if !plans::bump_if_under(conn, &hh, now, lim.reminders_per_household_day)? {
        plans::unbump(conn, &dest, now)?;
        return Ok(Gate::Drop);
    }
    if let Some((key, limit)) = channel_ceiling(h, &d.channel)
        && !plans::bump_if_under(conn, key, now, limit)?
    {
        plans::unbump(conn, &dest, now)?;
        plans::unbump(conn, &hh, now)?;
        super::alert_daily(
            conn,
            key,
            now,
            1,
            &format!(
                "the daily {} reminder ceiling ({limit}) is reached; reminders wait (devices still notify on their own)",
                d.channel
            ),
        );
        return Ok(Gate::Wait);
    }
    Ok(Gate::Send)
}

/// Send the reminders that are due (once a minute).
///
/// Fair by household (review HO-3): each round takes at most five due
/// reminders per household, earliest first, and only then orders by due
/// time, so a household that queues thousands delays only its own.
pub(crate) fn send_due(state: &AppState) {
    let Some(h) = state.hosted() else { return };
    let now = state.now();
    let due: Vec<Due> = {
        let conn = h.db();
        let _ = conn.execute(
            "UPDATE reminders SET sent_ms = ?1 WHERE sent_ms IS NULL AND due_ms < ?2",
            params![now as i64, now as i64 - STALE_MS as i64],
        );
        let r = conn.prepare(
            "SELECT id, dest, household, device, channel, address, endpoint, p256dh, auth, title FROM (
                 SELECT r.id AS id, d.id AS dest, d.household AS household, d.device AS device,
                        d.channel AS channel, d.address AS address, d.endpoint AS endpoint,
                        d.p256dh AS p256dh, d.auth AS auth, r.title AS title, r.due_ms AS due_ms,
                        ROW_NUMBER() OVER (PARTITION BY d.household ORDER BY r.due_ms, r.id) AS n
                 FROM reminders r JOIN destinations d ON d.id = r.destination
                 JOIN households hh ON hh.ref = d.household
                 WHERE r.sent_ms IS NULL AND r.due_ms <= ?1 AND d.verified = 1
                   AND hh.state IN ('trial', 'active', 'past_due')
                   AND EXISTS(SELECT 1 FROM extras e WHERE e.household = d.household AND e.extra =
                       CASE d.channel WHEN 'email' THEN 'email_reminders' WHEN 'push' THEN 'push_reminders' ELSE 'text_reminders' END))
             WHERE n <= ?2
             ORDER BY n, due_ms, id LIMIT ?3",
        );
        match r.and_then(|mut s| {
            s.query_map(params![now as i64, PER_HOUSEHOLD_ROUND, ROUND], |r| {
                Ok(Due {
                    id: r.get(0)?,
                    destination: r.get(1)?,
                    household: r.get(2)?,
                    device: r.get(3)?,
                    channel: r.get(4)?,
                    address: r.get(5)?,
                    endpoint: r.get(6)?,
                    p256dh: r.get(7)?,
                    auth: r.get(8)?,
                    title: r.get(9)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()
        }) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("housewright-server: reminder query failed: {e}");
                return;
            }
        }
    };
    if due.len() as i64 >= ROUND {
        // More is due than one round sends: reminders are queuing, and
        // ones six hours late are dropped. The operator should know.
        super::alert_daily(
            &h.db(),
            "reminder_backlog",
            now,
            1,
            "more reminders are due than one minute's round sends; some may be late",
        );
    }
    for d in due {
        let g = gate(&h.db(), h, &d, now);
        match g {
            Ok(Gate::Send) => {}
            Ok(Gate::Drop) => {
                let _ = h.db().execute(
                    "UPDATE reminders SET sent_ms = ?2 WHERE id = ?1",
                    params![d.id, now as i64],
                );
                continue;
            }
            Ok(Gate::Wait) => continue,
            Err(e) => {
                eprintln!("housewright-server: reminder counters failed: {e}");
                continue;
            }
        }
        let result = send_one(state, h, &d, now);
        let conn = h.db();
        match result {
            Ok(()) => {
                let _ = conn.execute(
                    "UPDATE reminders SET sent_ms = ?2 WHERE id = ?1",
                    params![d.id, now as i64],
                );
            }
            Err(e) => {
                eprintln!("housewright-server: reminder not sent ({}): {e}", d.channel);
                let _ = conn.execute(
                    "UPDATE reminders SET attempts = attempts + 1,
                         sent_ms = CASE WHEN attempts >= 2 THEN ?2 ELSE NULL END WHERE id = ?1",
                    params![d.id, now as i64],
                );
            }
        }
    }
}

fn reminder_email(h: &Hosted, to: &str, title: Option<&str>) -> Email {
    Email {
        to: to.into(),
        subject: match title {
            Some(t) => format!("Due: {t}"),
            None => "You have something due in Housewright".into(),
        },
        text: format!(
            "{}\n\nOpen Housewright to see it and mark it done.\n\nTo stop these e-mails: Housewright, Settings, Extras, E-mail reminders.\n\n{}",
            match title {
                Some(t) => format!("Due now: {t}"),
                None => "You have something due.".into(),
            },
            h.cfg.seller_name
        ),
    }
}

struct PushTo<'a> {
    endpoint: &'a str,
    p256dh: &'a str,
    auth: &'a str,
}

fn send_push(
    h: &Hosted,
    destination: &str,
    to: PushTo<'_>,
    title: Option<&str>,
    now: u64,
) -> Result<(), String> {
    let PushTo {
        endpoint,
        p256dh,
        auth,
    } = to;
    // Checked again at send time (review M1): the list may have changed,
    // and the parsed URL is what is requested.
    let Some(parsed) = h.cfg.push.endpoint_ok(endpoint) else {
        let conn = h.db();
        let _ = conn.execute(
            "DELETE FROM reminders WHERE destination = ?1",
            [destination],
        );
        let _ = conn.execute("DELETE FROM destinations WHERE id = ?1", [destination]);
        return Err("push endpoint no longer allowed; forgotten".into());
    };
    let endpoint = parsed.as_str();
    let payload = title.map(|t| serde_json::json!({ "title": t }).to_string().into_bytes());
    let out = h.providers.push.send(
        &PushMessage {
            endpoint,
            p256dh,
            auth,
            payload: payload.as_deref(),
        },
        now,
    )?;
    if out == PushOutcome::Gone {
        // The browser unsubscribed: forget it and its reminders.
        let conn = h.db();
        let _ = conn.execute(
            "DELETE FROM reminders WHERE destination = ?1",
            [destination],
        );
        let _ = conn.execute("DELETE FROM destinations WHERE id = ?1", [destination]);
    }
    Ok(())
}

fn send_one(state: &AppState, h: &Hosted, d: &Due, now: u64) -> Result<(), String> {
    let title = d.title.as_deref();
    match d.channel.as_str() {
        "email" => h.providers.mailer.send(&reminder_email(
            h,
            d.address.as_deref().unwrap_or(""),
            title,
        )),
        "push" => send_push(
            h,
            &d.destination,
            PushTo {
                endpoint: d.endpoint.as_deref().unwrap_or(""),
                p256dh: d.p256dh.as_deref().unwrap_or(""),
                auth: d.auth.as_deref().unwrap_or(""),
            },
            title,
            now,
        ),
        _ => {
            let plan = plans::by_ref(&h.db(), &d.household)
                .map_err(|e| e.to_string())?
                .ok_or("no plan")?;
            let spent =
                plans::spend(&h.db(), &h.cfg, &plan, "texts", now).map_err(|e| e.to_string())?;
            if let Some(sp) = spent {
                let text = match title {
                    Some(t) => format!("Housewright: due now: {t}. Reply STOP to stop."),
                    None => "Housewright: you have something due. Reply STOP to stop.".into(),
                };
                let sent = h
                    .providers
                    .sms
                    .send(d.address.as_deref().unwrap_or(""), &text);
                if sent.is_err() {
                    let _ = plans::refund(&h.db(), &plan, "texts", sp, now);
                }
                return sent;
            }
            fall_back(state, h, d, now)
        }
    }
}

/// Texts are used up this month (D-200): the same reminder goes to this
/// person's e-mail or push destination, if they set one up; otherwise
/// only the device's own notification remains. Never billed.
fn fall_back(_state: &AppState, h: &Hosted, d: &Due, now: u64) -> Result<(), String> {
    type Other = (
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        bool,
    );
    let other: Option<Other> = {
        let conn = h.db();
        let (month, _) = super::month_of(now);
        let _ = conn.execute(
            "INSERT INTO usage (household, month, fell_back) VALUES (?1, ?2, 1)
             ON CONFLICT(household, month) DO UPDATE SET fell_back = 1",
            params![d.household, month],
        );
        conn.query_row(
            "SELECT d.id, d.channel, d.address, d.endpoint, d.p256dh, d.auth, d.include_title FROM destinations d
             WHERE d.household = ?1 AND d.device = ?2 AND d.verified = 1 AND d.channel IN ('email', 'push')
               AND EXISTS(SELECT 1 FROM extras e WHERE e.household = d.household AND e.extra =
                   CASE d.channel WHEN 'email' THEN 'email_reminders' ELSE 'push_reminders' END)
             ORDER BY CASE d.channel WHEN 'email' THEN 0 ELSE 1 END LIMIT 1",
            params![d.household, d.device],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get::<_, i64>(6)? != 0)),
        )
        .optional()
        .map_err(|e| e.to_string())?
    };
    let Some((id, channel, address, endpoint, p256dh, auth, titles)) = other else {
        return Ok(());
    };
    // The fallback counts against its own channel's daily ceiling (HO-3).
    if let Some((key, limit)) = channel_ceiling(h, &channel)
        && !plans::bump_if_under(&h.db(), key, now, limit).map_err(|e| e.to_string())?
    {
        return Ok(());
    }
    // The other destination's own choice about titles wins.
    let title = if titles { d.title.as_deref() } else { None };
    if channel == "email" {
        h.providers
            .mailer
            .send(&reminder_email(h, address.as_deref().unwrap_or(""), title))
    } else {
        send_push(
            h,
            &id,
            PushTo {
                endpoint: endpoint.as_deref().unwrap_or(""),
                p256dh: p256dh.as_deref().unwrap_or(""),
                auth: auth.as_deref().unwrap_or(""),
            },
            title,
            now,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phones_and_titles() {
        assert!(phone_ok("+12155550123"));
        assert!(!phone_ok("+442071234567"));
        assert!(!phone_ok("+11155550123"));
        assert!(!phone_ok("2155550123"));
        assert_eq!(
            clean_title("  Test\nthe\u{7}  alarms ").as_deref(),
            Some("Test the alarms")
        );
        assert_eq!(clean_title(&"x".repeat(500)).unwrap().len(), MAX_TITLE);
        assert_eq!(clean_title(" \n "), None);
        assert_eq!(shown("email", Some("pat@example.org")), "p…@example.org");
        assert_eq!(shown("sms", Some("+12155550123")), "•••• 0123");
    }
}
