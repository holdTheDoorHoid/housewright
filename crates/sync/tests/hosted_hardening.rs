//! Regression tests for the 2026-11-29 review of the hosted service
//! (HO-1 to HO-16): the real hosted server, in process, with every
//! outside provider faked and the clock under the test's control. Tests
//! that need real sockets are in `hosted_hardening_net.rs`.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::*;
use housewright_core::store::WallClock as _;
use housewright_server::hosted::providers::{OutboxItem, paddle_sign};
use housewright_sync::{HttpRequest, HttpResponse, Transport};
use serde_json::{Value, json};

const DAY: u64 = 86_400_000;
const MIN: u64 = 60_000;

fn raw(lab: &Lab, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> HttpResponse {
    let mut t = lab.transport(Arc::new(AtomicBool::new(true)));
    let mut h = vec![("content-type".to_string(), "application/json".to_string())];
    h.extend(headers.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    t.send(HttpRequest {
        method: method.into(),
        url: format!("{URL}{path}"),
        headers: h,
        body: body.to_vec(),
    })
    .unwrap()
}

/// A request with exactly these headers (no default content type).
fn bare(
    lab: &Lab,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> HttpResponse {
    let mut t = lab.transport(Arc::new(AtomicBool::new(true)));
    t.send(HttpRequest {
        method: method.into(),
        url: format!("{URL}{path}"),
        headers: headers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        body: body.to_vec(),
    })
    .unwrap()
}

fn post(lab: &Lab, path: &str, v: Value) -> HttpResponse {
    raw(lab, "POST", path, &[], v.to_string().as_bytes())
}

fn post_from(lab: &Lab, ip: &str, path: &str, v: Value) -> HttpResponse {
    raw(
        lab,
        "POST",
        path,
        &[("x-forwarded-for", ip)],
        v.to_string().as_bytes(),
    )
}

fn j(r: &HttpResponse) -> Value {
    serde_json::from_slice(&r.body).unwrap_or(Value::Null)
}

fn code(r: &HttpResponse) -> String {
    j(r)["error"]["code"].as_str().unwrap_or("").to_string()
}

fn emails_to(lab: &Lab, to: &str) -> Vec<OutboxItem> {
    lab.outbox()
        .items()
        .into_iter()
        .filter(|i| i.kind == "email" && i.to == to)
        .collect()
}

fn link_token(lab: &Lab, to: &str) -> String {
    let m = emails_to(lab, to).pop().expect("a sign-in e-mail");
    let at = m.text.find("#t=").unwrap() + 3;
    m.text[at..].split_whitespace().next().unwrap().to_string()
}

/// Sign in by the e-mailed link; returns the session.
fn sign_in(lab: &Lab, d: &mut Device, email: &str) -> String {
    let s = d.client.signin_start(URL, email).unwrap();
    let t = link_token(lab, email);
    assert_eq!(
        post(
            lab,
            "/v1/account/signin/confirm",
            json!({"token": t, "match_number": s.match_number})
        )
        .status,
        200
    );
    let st = d
        .client
        .signin_poll(URL, &s.signin, &s.poll_secret, None)
        .unwrap();
    assert_eq!(st.state, "done");
    st.session.unwrap()
}

/// A device whose household is on hosting (trial). Returns its session.
fn hosted_household(lab: &Lab, name: &str, email: &str) -> (Device, String) {
    let mut d = lab.device(name);
    d.init(name);
    let session = sign_in(lab, &mut d, email);
    let claim = d.client.household_claim(URL, &session).unwrap();
    d.client
        .setup(&mut d.store, URL, &format!("{name}'s phone"), Some(&claim))
        .unwrap();
    (d, session)
}

fn accounts_db(lab: &Lab) -> rusqlite::Connection {
    rusqlite::Connection::open(lab.dir.join("accounts.db")).unwrap()
}

fn household_ref(lab: &Lab, email: &str) -> String {
    accounts_db(lab)
        .query_row(
            "SELECT h.ref FROM households h JOIN accounts a ON a.id = h.account WHERE a.email = ?1",
            [email],
            |r| r.get(0),
        )
        .unwrap()
}

fn plan_state(lab: &Lab, email: &str) -> String {
    accounts_db(lab)
        .query_row(
            "SELECT h.state FROM households h JOIN accounts a ON a.id = h.account WHERE a.email = ?1",
            [email],
            |r| r.get(0),
        )
        .unwrap()
}

fn signed(lab: &Lab, body: &Value) -> String {
    paddle_sign(
        WEBHOOK_SECRET.as_bytes(),
        lab.clock.now_ms() / 1000,
        body.to_string().as_bytes(),
    )
}

fn webhook_from(lab: &Lab, ip: &str, body: &Value) -> HttpResponse {
    let sig = signed(lab, body);
    raw(
        lab,
        "POST",
        "/v1/billing/webhook",
        &[("paddle-signature", &sig), ("x-forwarded-for", ip)],
        body.to_string().as_bytes(),
    )
}

fn webhook(lab: &Lab, body: &Value) -> HttpResponse {
    webhook_from(lab, "203.0.113.200", body)
}

/// Paddle's `data` for a monthly subscription.
fn sub_data(sub: &str, txn: Option<&str>, customer: &str, status: &str, updated: &str) -> Value {
    json!({"id": sub, "status": status, "customer_id": customer, "transaction_id": txn,
           "updated_at": updated,
           "billing_cycle": {"interval": "month", "frequency": 1},
           "items": [{"price": {"id": "pri_test_month"}, "quantity": 1}]})
}

fn sub_event(id: &str, kind: &str, data: Value, occurred: &str) -> Value {
    json!({"event_id": id, "event_type": kind, "occurred_at": occurred, "data": data})
}

/// Open a checkout from the app and return the server's reference for it.
fn checkout_ref(lab: &Lab, d: &mut Device, session: &str, plan: &str) -> String {
    d.client.checkout(URL, session, plan).unwrap();
    lab.outbox()
        .items()
        .into_iter()
        .rev()
        .find(|i| i.kind == "billing" && i.subject == "checkout")
        .unwrap()
        .reference
}

fn book(lab: &Lab) -> housewright_server::hosted::providers::FakeBook {
    lab.hosted
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .providers
        .book
        .clone()
}

fn behind_proxy(lab: &Lab) {
    lab.behind_proxy.store(true, Ordering::SeqCst);
    lab.restart();
}

// -- HO-1 ----------------------------------------------------------------------

/// Junk from four addresses cannot block the payment service's deliveries.
#[test]
fn ho1_junk_webhooks_do_not_block_signed_ones() {
    let lab = Lab::hosted("ho1-junk", |_| {});
    behind_proxy(&lab);
    let (mut d, session) = hosted_household(&lab, "Pat", "pat@example.org");
    let txn = checkout_ref(&lab, &mut d, &session, "month");
    // 2400 unsigned deliveries from four addresses in one minute.
    let mut refused = 0;
    for i in 0..2400 {
        let ip = format!("198.51.100.{}", i % 4 + 1);
        let r = raw(
            &lab,
            "POST",
            "/v1/billing/webhook",
            &[("x-forwarded-for", &ip), ("paddle-signature", "ts=1;h1=00")],
            b"{}",
        );
        assert!(r.status == 401 || r.status == 429, "{}", r.status);
        refused += 1;
    }
    assert_eq!(refused, 2400);
    // Paddle's own delivery, from a fifth address, still lands.
    let e = sub_event(
        "evt_ho1_created",
        "subscription.created",
        sub_data(
            "sub_ho1",
            Some(&txn),
            "ctm_x",
            "active",
            "2027-01-15T10:00:00Z",
        ),
        "2027-01-15T10:00:00Z",
    );
    let r = webhook_from(&lab, "203.0.113.50", &e);
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(plan_state(&lab, "pat@example.org"), "active");
    // And a signed delivery from one of the junk addresses too.
    let e = sub_event(
        "evt_ho1_updated",
        "subscription.updated",
        sub_data("sub_ho1", None, "ctm_x", "active", "2027-01-16T10:00:00Z"),
        "2027-01-16T10:00:00Z",
    );
    assert_eq!(webhook_from(&lab, "198.51.100.1", &e).status, 200);
}

/// A lost `subscription.created`: the next event names an unknown
/// subscription without a transaction. The payment service is asked.
#[test]
fn ho1_a_lost_created_event_is_recovered_from_the_next_one() {
    let lab = Lab::hosted("ho1-lost", |_| {});
    let (mut d, session) = hosted_household(&lab, "Pat", "pat@example.org");
    let txn = checkout_ref(&lab, &mut d, &session, "month");
    let data = sub_data(
        "sub_lost",
        Some(&txn),
        "ctm_x",
        "active",
        "2027-01-15T10:00:00Z",
    );
    book(&lab).set_subscription(data, vec![txn.clone()]);
    // `subscription.created` never arrives; an update does, without the
    // transaction (as Paddle sends it).
    let e = sub_event(
        "evt_ho1_upd",
        "subscription.updated",
        sub_data("sub_lost", None, "ctm_x", "active", "2027-01-20T10:00:00Z"),
        "2027-01-20T10:00:00Z",
    );
    assert_eq!(webhook(&lab, &e).status, 200);
    assert_eq!(plan_state(&lab, "pat@example.org"), "active");
    // A stranger's subscription (the payment service knows nothing of it
    // for our checkouts) is still ignored.
    let (_v, _) = hosted_household(&lab, "Vic", "vic@example.org");
    let e = sub_event(
        "evt_ho1_stranger",
        "subscription.updated",
        sub_data(
            "sub_stranger",
            None,
            "ctm_s",
            "active",
            "2027-01-20T10:00:00Z",
        ),
        "2027-01-20T10:00:00Z",
    );
    assert_eq!(webhook(&lab, &e).status, 200);
    assert_eq!(plan_state(&lab, "vic@example.org"), "trial");
}

/// No webhook at all: the daily check finds the payment.
#[test]
fn ho1_the_daily_check_finds_a_payment_whose_webhooks_were_all_lost() {
    let lab = Lab::hosted("ho1-daily", |_| {});
    let (mut d, session) = hosted_household(&lab, "Pat", "pat@example.org");
    let txn = checkout_ref(&lab, &mut d, &session, "month");
    lab.tick();
    assert_eq!(plan_state(&lab, "pat@example.org"), "trial");
    book(&lab).set_subscription(
        sub_data(
            "sub_quiet",
            Some(&txn),
            "ctm_x",
            "active",
            "2027-01-15T10:00:00Z",
        ),
        vec![txn.clone()],
    );
    // Once a day: the same day's tick has already looked.
    lab.tick();
    assert_eq!(plan_state(&lab, "pat@example.org"), "trial");
    lab.clock.advance(DAY);
    lab.tick();
    assert_eq!(plan_state(&lab, "pat@example.org"), "active");
    let sub: String = accounts_db(&lab)
        .query_row(
            "SELECT subscription FROM households WHERE ref = ?1",
            [household_ref(&lab, "pat@example.org")],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(sub, "sub_quiet");
}

// -- HO-3 ----------------------------------------------------------------------

use housewright_crypto::wire::{
    NewDestination, PushSubscription, ReminderSchedule, SharedReminder,
};

fn push_destination(d: &mut Device, n: u8) -> String {
    use p256::elliptic_curve::sec1::ToSec1Point as _;
    let ua = p256::SecretKey::from_slice(&[3u8; 32]).unwrap();
    let p256dh = housewright_crypto::encoding::b64(ua.public_key().to_sec1_point(false).as_bytes());
    let auth = housewright_crypto::encoding::b64(&[5u8; 16]);
    d.client
        .add_destination(
            &d.store,
            &NewDestination {
                channel: "push".into(),
                address: None,
                push: Some(PushSubscription {
                    endpoint: format!("https://fcm.googleapis.com/fcm/send/a{n}"),
                    p256dh,
                    auth,
                }),
                include_title: false,
            },
        )
        .unwrap()
        .id
}

fn email_destination(lab: &Lab, d: &mut Device, address: &str) -> String {
    let dest = d
        .client
        .add_destination(
            &d.store,
            &NewDestination {
                channel: "email".into(),
                address: Some(address.into()),
                push: None,
                include_title: false,
            },
        )
        .unwrap();
    let c: String = emails_to(lab, address)
        .pop()
        .unwrap()
        .subject
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    d.client.verify_destination(&d.store, &dest.id, &c).unwrap();
    dest.id
}

fn schedule(dues: impl IntoIterator<Item = u64>) -> ReminderSchedule {
    ReminderSchedule {
        reminders: dues
            .into_iter()
            .map(|due_ms| SharedReminder {
                due_ms,
                title: None,
            })
            .collect(),
    }
}

fn reminder_mail(lab: &Lab, to: &str) -> usize {
    emails_to(lab, to)
        .iter()
        .filter(|m| m.subject.starts_with("You have something due"))
        .count()
}

/// One household's queue cannot starve another's reminders.
#[test]
fn ho3_one_household_cannot_starve_the_others() {
    let lab = Lab::hosted("ho3-fair", |_| {});
    let (mut a, _) = hosted_household(&lab, "Mal", "mal@example.org");
    a.sync();
    a.client.extra_on(&a.store, "push_reminders", 1).unwrap();
    let now = lab.clock.now_ms();
    let dests: Vec<String> = (0..5).map(|n| push_destination(&mut a, n)).collect();
    // Back-dated far into the past: refused.
    assert!(
        a.client
            .put_reminders(&a.store, &dests[0], &schedule([now - 6 * 3_600_000]))
            .is_err()
    );
    for id in &dests {
        a.client
            .put_reminders(&a.store, id, &schedule((0..400).map(|_| now - 9 * MIN)))
            .unwrap();
    }
    let (mut b, _) = hosted_household(&lab, "Bea", "bea@example.org");
    b.sync();
    b.client.extra_on(&b.store, "email_reminders", 1).unwrap();
    let dest = email_destination(&lab, &mut b, "bea@example.org");
    b.client
        .put_reminders(&b.store, &dest, &schedule([lab.clock.now_ms() + 1000]))
        .unwrap();
    lab.clock.advance(2000);
    lab.tick();
    assert_eq!(
        reminder_mail(&lab, "bea@example.org"),
        1,
        "sent in the first round"
    );
}

/// Daily caps per destination and household, and the service's ceiling.
#[test]
fn ho3_daily_send_caps_hold() {
    let lab = Lab::hosted("ho3-caps", |c| {
        c.limits.reminders_per_destination_day = 4;
        c.limits.reminders_per_household_day = 6;
        c.limits.daily_reminder_mail = 1;
    });
    let (mut a, _) = hosted_household(&lab, "Mal", "mal@example.org");
    a.sync();
    a.client.extra_on(&a.store, "push_reminders", 1).unwrap();
    let now = lab.clock.now_ms();
    for n in 0..3 {
        let id = push_destination(&mut a, n);
        a.client
            .put_reminders(&a.store, &id, &schedule((0..10).map(|i| now + i)))
            .unwrap();
    }
    lab.clock.advance(MIN);
    for _ in 0..5 {
        lab.tick();
    }
    let pushes = lab
        .outbox()
        .items()
        .iter()
        .filter(|i| i.kind == "push")
        .count();
    assert_eq!(pushes, 6, "the household's day");
    // The service's e-mail ceiling (1 here): the second waits, unsent,
    // and goes the next day.
    let (mut b, _) = hosted_household(&lab, "Bea", "bea@example.org");
    b.sync();
    b.client.extra_on(&b.store, "email_reminders", 1).unwrap();
    let dest = email_destination(&lab, &mut b, "bea@example.org");
    let t = lab.clock.now_ms();
    b.client
        .put_reminders(&b.store, &dest, &schedule([t + 1000, t + 2000]))
        .unwrap();
    lab.clock.advance(3000);
    lab.tick();
    assert_eq!(reminder_mail(&lab, "bea@example.org"), 1);
    let waiting: i64 = accounts_db(&lab)
        .query_row(
            "SELECT COUNT(*) FROM reminders WHERE destination = ?1 AND sent_ms IS NULL",
            [&dest],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(waiting, 1, "waiting, not marked sent");
}

// -- HO-4 ----------------------------------------------------------------------

fn customer_of(lab: &Lab, email: &str) -> Option<String> {
    accounts_db(lab)
        .query_row(
            "SELECT h.customer FROM households h JOIN accounts a ON a.id = h.account WHERE a.email = ?1",
            [email],
            |r| r.get(0),
        )
        .unwrap()
}

/// Someone pays from their own trial but types a victim's address at the
/// checkout, and the payment service files it under the victim's
/// customer: the payer's household keeps its own customer, and its
/// billing page is never the victim's.
#[test]
fn ho4_an_event_cannot_hand_a_household_someone_elses_customer() {
    let lab = Lab::hosted("ho4", |_| {});
    let (mut a, sa) = hosted_household(&lab, "Vic", "vic@example.org");
    let txn_a = checkout_ref(&lab, &mut a, &sa, "month");
    let ca = customer_of(&lab, "vic@example.org").expect("made at the first checkout");
    let e = sub_event(
        "evt_ho4_a",
        "subscription.created",
        sub_data(
            "sub_vic",
            Some(&txn_a),
            &ca,
            "active",
            "2027-01-15T10:00:00Z",
        ),
        "2027-01-15T10:00:00Z",
    );
    assert_eq!(webhook(&lab, &e).status, 200);
    let (mut b, sb) = hosted_household(&lab, "Mal", "mal@example.org");
    let txn_b = checkout_ref(&lab, &mut b, &sb, "month");
    let cb = customer_of(&lab, "mal@example.org").unwrap();
    assert_ne!(ca, cb);
    // Every checkout named the household's own customer.
    let e = sub_event(
        "evt_ho4_b",
        "subscription.created",
        sub_data(
            "sub_mal",
            Some(&txn_b),
            &ca,
            "active",
            "2027-01-15T11:00:00Z",
        ),
        "2027-01-15T11:00:00Z",
    );
    assert_eq!(webhook(&lab, &e).status, 200);
    assert_eq!(plan_state(&lab, "mal@example.org"), "active");
    assert_eq!(
        customer_of(&lab, "mal@example.org").as_deref(),
        Some(cb.as_str())
    );
    let flags: i64 = accounts_db(&lab)
        .query_row(
            "SELECT COUNT(*) FROM billing_flags WHERE subscription = 'sub_mal'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(flags >= 1);
    // "Manage billing": the household's own customer and subscription.
    b.client.billing_portal(URL, &sb).unwrap();
    let p = lab
        .outbox()
        .items()
        .into_iter()
        .rev()
        .find(|i| i.kind == "billing" && i.subject == "portal")
        .unwrap();
    assert_eq!(p.to, cb);
    assert_eq!(p.text, "sub_mal");
    // A household with no customer yet is never given another's.
    let (_c, _) = hosted_household(&lab, "Cy", "cy@example.org");
    let cref = household_ref(&lab, "cy@example.org");
    accounts_db(&lab)
        .execute(
            "INSERT INTO checkouts (id, household, what, created_ms) VALUES ('txn_cy', ?1, 'month', 0)",
            [&cref],
        )
        .unwrap();
    let e = sub_event(
        "evt_ho4_c",
        "subscription.created",
        sub_data(
            "sub_cy",
            Some("txn_cy"),
            &ca,
            "active",
            "2027-01-15T12:00:00Z",
        ),
        "2027-01-15T12:00:00Z",
    );
    assert_eq!(webhook(&lab, &e).status, 200);
    assert_eq!(customer_of(&lab, "cy@example.org"), None);
}

// -- HO-12 ---------------------------------------------------------------------

fn sha256_hex(s: &str) -> String {
    housewright_crypto::encoding::hex(&housewright_crypto::primitives::sha256(s.as_bytes()))
}

/// Addresses, networks and mailboxes are kept as keyed hashes, the key is
/// never in a backup, and backups hold no sign-ins or counters.
#[test]
fn ho12_no_plain_hashes_and_no_sign_in_records_in_backups() {
    let lab = Lab::hosted("ho12", |_| {});
    behind_proxy(&lab);
    let r = post_from(
        &lab,
        "198.51.100.77",
        "/v1/account/signin",
        json!({"email": "pat@example.org"}),
    );
    assert_eq!(r.status, 200);
    let db = std::fs::read(lab.dir.join("accounts.db")).unwrap();
    let wal = std::fs::read(lab.dir.join("accounts.db-wal")).unwrap_or_default();
    for plain in [
        sha256_hex("198.51.100.77"),
        sha256_hex("198.51.100.0/24"),
        sha256_hex("pat@example.org"),
    ] {
        let p = plain.as_bytes();
        assert!(
            !db.windows(p.len()).any(|w| w == p) && !wal.windows(p.len()).any(|w| w == p),
            "a plain SHA-256 is stored"
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let m = std::fs::metadata(lab.dir.join("hash-key")).unwrap();
        assert_eq!(m.permissions().mode() & 0o777, 0o600);
        assert_eq!(m.len(), 32);
    }
    let out = lab.dir.join("snapshot-test");
    housewright_server::snapshot(&lab.dir, &out).unwrap();
    assert!(!out.join("hash-key").exists());
    let c = rusqlite::Connection::open(out.join("accounts.db")).unwrap();
    for t in ["signins", "counters"] {
        let n: i64 = c
            .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "{t}");
    }
    let copy = std::fs::read(out.join("accounts.db")).unwrap();
    assert!(!copy.windows(15).any(|w| w == b"pat@example.org"));
}

// -- HO-6 ----------------------------------------------------------------------

/// `+tags`, Gmail's dots and googlemail.com reach one mailbox: they share
/// its limits. The address mailed is still the one typed.
#[test]
fn ho6_tags_and_dots_share_one_mailboxs_limits() {
    let lab = Lab::hosted("ho6", |_| {});
    behind_proxy(&lab);
    for n in 0..40 {
        let addr = if n % 2 == 0 {
            format!("victim+{n}@gmail.com")
        } else {
            format!("v.i.c.t.i.m+{n}@googlemail.com")
        };
        let ip = format!("2001:db8:{n:x}::1");
        assert_eq!(
            post_from(&lab, &ip, "/v1/account/signin", json!({ "email": addr })).status,
            200
        );
    }
    let mails: Vec<OutboxItem> = lab
        .outbox()
        .items()
        .into_iter()
        .filter(|i| i.kind == "email")
        .collect();
    assert_eq!(mails.len(), 10, "the mailbox's hourly total");
    assert!(mails.iter().all(|m| m.to.contains('+')), "mailed as typed");
    // Strict addresses: no comments or quoting.
    assert_eq!(
        post(
            &lab,
            "/v1/account/signin",
            json!({"email": "victim(x)@gmail.com"})
        )
        .status,
        400
    );
}

// -- HO-5 ----------------------------------------------------------------------

fn session_for(lab: &Lab, email: &str) -> (Device, String) {
    let mut d = lab.device(email);
    d.init("Someone");
    let s = sign_in(lab, &mut d, email);
    (d, s)
}

/// One trial per mailbox, remembered after the account is deleted; a
/// daily ceiling on new trials.
#[test]
fn ho5_one_trial_per_mailbox_and_a_daily_ceiling() {
    let lab = Lab::hosted("ho5-trials", |c| c.limits.daily_new_trials = 3);
    let (mut d, s) = session_for(&lab, "amy@example.org");
    d.client.household_claim(URL, &s).unwrap();
    d.client.delete_account(URL, &s, "amy@example.org").unwrap();
    // The same mailbox again, by a tag: no second trial, but it can pay.
    let (mut d, s) = session_for(&lab, "amy+again@example.org");
    let e = d.client.household_claim(URL, &s).unwrap_err();
    assert_eq!(e.code(), "plan_needed");
    let txn = checkout_ref(&lab, &mut d, &s, "month");
    let ev = sub_event(
        "evt_ho5",
        "subscription.created",
        sub_data(
            "sub_amy",
            Some(&txn),
            "ctm_x",
            "active",
            "2027-01-15T10:00:00Z",
        ),
        "2027-01-15T10:00:00Z",
    );
    assert_eq!(webhook(&lab, &ev).status, 200);
    assert!(
        d.client.household_claim(URL, &s).is_ok(),
        "paid: it can start"
    );
    // Two more new trials today, then the ceiling.
    for e in ["bo@example.org", "cy@example.org"] {
        let (mut d, s) = session_for(&lab, e);
        d.client.household_claim(URL, &s).unwrap();
    }
    let (mut d, s) = session_for(&lab, "dee@example.org");
    assert_eq!(
        d.client.household_claim(URL, &s).unwrap_err().code(),
        "trials_paused"
    );
    lab.clock.advance(DAY);
    assert!(d.client.household_claim(URL, &s).is_ok());
}

/// Below the free-disk marks: trial households cannot add data first,
/// then nobody can.
#[test]
fn ho5_a_nearly_full_disk_refuses_trials_first() {
    let free = Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX));
    let lab = Lab::hosted("ho5-disk", |c| {
        c.limits.trial_min_free_gb = 10;
        c.limits.min_free_gb = 2;
    });
    {
        let f = free.clone();
        let mut g = lab.hosted.lock().unwrap();
        g.as_mut().unwrap().free_space = Arc::new(move |_| Some(f.load(Ordering::SeqCst)));
    }
    lab.restart();
    let gb = 1024 * 1024 * 1024u64;
    let (mut t, _) = hosted_household(&lab, "Tia", "tia@example.org");
    let (mut p, ps) = hosted_household(&lab, "Pam", "pam@example.org");
    let txn = checkout_ref(&lab, &mut p, &ps, "month");
    let ev = sub_event(
        "evt_ho5_disk",
        "subscription.created",
        sub_data(
            "sub_pam",
            Some(&txn),
            "ctm_x",
            "active",
            "2027-01-15T10:00:00Z",
        ),
        "2027-01-15T10:00:00Z",
    );
    assert_eq!(webhook(&lab, &ev).status, 200);
    free.store(5 * gb, Ordering::SeqCst);
    t.room(1, "Kitchen");
    let e = t.try_sync().unwrap_err();
    assert_eq!(e.code(), "server_full", "{e:?}");
    p.room(1, "Kitchen");
    p.try_sync().expect("paid households still sync");
    free.store(gb, Ordering::SeqCst);
    p.room(2, "Hall");
    assert_eq!(p.try_sync().unwrap_err().code(), "server_full");
    free.store(50 * gb, Ordering::SeqCst);
    t.try_sync()
        .expect("space again: the trial's change goes up");
    assert_eq!(t.room_name(1).as_deref(), Some("Kitchen"));
}

// -- HO-7 ----------------------------------------------------------------------

/// One /48 cannot use up the service's daily sign-in mail.
#[test]
fn ho7_one_network_cannot_use_up_the_days_sign_in_mail() {
    // Scaled down (each start is a few database writes): a day of 100
    // e-mails, of which one network may cause 20.
    let lab = Lab::hosted("ho7-net", |c| {
        c.limits.daily_signin_mail = 100;
        c.limits.signin_mail_per_network_day = 20;
    });
    behind_proxy(&lab);
    for n in 0..20u32 {
        for k in 0..5 {
            let ip = format!("2001:db8:7:{n:x}::1");
            let r = post_from(
                &lab,
                &ip,
                "/v1/account/signin",
                json!({ "email": format!("x{n}-{k}@example.org") }),
            );
            assert_eq!(r.status, 200);
        }
    }
    let sent = lab
        .outbox()
        .items()
        .iter()
        .filter(|i| i.kind == "email")
        .count();
    assert_eq!(sent, 20, "the network's share of the day");
    let r = post_from(
        &lab,
        "198.51.100.9",
        "/v1/account/signin",
        json!({"email": "real@example.org"}),
    );
    assert_eq!(r.status, 200);
    assert_eq!(emails_to(&lab, "real@example.org").len(), 1);
}

/// Sign-in starts must be JSON (a web page cannot send one without the
/// browser asking first), and the browser asks only for the app's own
/// origins.
#[test]
fn ho7_web_pages_cannot_start_sign_ins() {
    let lab = Lab::hosted("ho7-cors", |_| {});
    let body = br#"{"email":"pat@example.org"}"#;
    for ct in [
        None,
        Some("text/plain"),
        Some("application/x-www-form-urlencoded"),
    ] {
        let h: Vec<(&str, &str)> = ct.map(|c| ("content-type", c)).into_iter().collect();
        let r = bare(&lab, "POST", "/v1/account/signin", &h, body);
        assert_eq!(r.status, 415, "{ct:?}");
        assert_eq!(code(&r), "json_only");
    }
    assert!(emails_to(&lab, "pat@example.org").is_empty());
    let preflight = |origin: &str| {
        bare(
            &lab,
            "OPTIONS",
            "/v1/account/signin",
            &[
                ("origin", origin),
                ("access-control-request-method", "POST"),
                ("access-control-request-headers", "content-type"),
            ],
            b"",
        )
    };
    let allowed = |r: &HttpResponse| {
        r.headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("access-control-allow-origin"))
    };
    assert!(!allowed(&preflight("https://evil.example")));
    for ok in [
        "tauri://localhost",
        "http://tauri.localhost",
        "https://tauri.localhost",
        "http://127.0.0.1:1",
    ] {
        assert!(allowed(&preflight(ok)), "{ok}");
    }
    // Other routes are unchanged.
    let r = bare(
        &lab,
        "OPTIONS",
        "/v1/account/signin/poll",
        &[
            ("origin", "https://evil.example"),
            ("access-control-request-method", "POST"),
        ],
        b"",
    );
    assert!(allowed(&r));
}

// -- HO-8 ----------------------------------------------------------------------

/// Junk tickets from many addresses cannot use up real downloads.
#[test]
fn ho8_bad_tickets_cannot_block_real_downloads() {
    let lab = Lab::hosted("ho8", |_| {});
    behind_proxy(&lab);
    let (mut d, _) = hosted_household(&lab, "Pat", "pat@example.org");
    d.sync();
    for i in 0..2000u32 {
        let ip = format!("10.{}.{}.1", i % 200 / 100, i % 100);
        let r = raw(
            &lab,
            "GET",
            &format!("/v1/archive/not-a-ticket-{i}"),
            &[("x-forwarded-for", &ip)],
            b"",
        );
        assert!(r.status == 404 || r.status == 429, "{}", r.status);
    }
    let t = d.client.archive_ticket(&d.store).unwrap();
    let path = &t.url[t.url.find("/v1/archive/").unwrap()..];
    let r = raw(
        &lab,
        "GET",
        path,
        &[("x-forwarded-for", "203.0.113.9")],
        b"",
    );
    assert_eq!(r.status, 200);
    assert!(r.body.len() > 1024);
}

// -- HO-9 ----------------------------------------------------------------------

/// A payment that arrives while a lapsed household is being deleted is
/// answered "try again"; the retry, after the deletion, restores it as a
/// fresh household. Deletion clears the subscription.
#[test]
fn ho9_a_payment_during_deletion_is_retried_not_lost() {
    let lab = Lab::hosted("ho9", |_| {});
    let (mut d, s) = hosted_household(&lab, "Pat", "pat@example.org");
    let r = household_ref(&lab, "pat@example.org");
    let txn = checkout_ref(&lab, &mut d, &s, "month");
    let pay = |id: &str, at: &str| {
        sub_event(
            id,
            "subscription.updated",
            sub_data("sub_pat", Some(&txn), "ctm_x", "active", at),
            at,
        )
    };
    assert_eq!(
        webhook(&lab, &pay("evt_ho9_1", "2027-01-15T10:00:00Z")).status,
        200
    );
    // Lapsed long ago; the deletion tick has claimed it.
    accounts_db(&lab)
        .execute(
            "UPDATE households SET state = 'deleting', delete_at_ms = 0 WHERE ref = ?1",
            [&r],
        )
        .unwrap();
    let again = pay("evt_ho9_2", "2027-01-15T11:00:00Z");
    assert_eq!(webhook(&lab, &again).status, 503);
    lab.tick();
    assert_eq!(plan_state(&lab, "pat@example.org"), "deleted");
    let sub: Option<String> = accounts_db(&lab)
        .query_row(
            "SELECT subscription FROM households WHERE ref = ?1",
            [&r],
            |x| x.get(0),
        )
        .unwrap();
    assert_eq!(sub, None);
    // Paddle retries the same event: now it applies.
    assert_eq!(webhook(&lab, &again).status, 200);
    assert_eq!(plan_state(&lab, "pat@example.org"), "active");
}

// -- HO-10 ---------------------------------------------------------------------

/// Checkouts are reused within the hour and capped per account a day.
#[test]
fn ho10_checkouts_are_reused_and_capped() {
    let lab = Lab::hosted("ho10", |_| {});
    let (mut d, s) = hosted_household(&lab, "Pat", "pat@example.org");
    let n = |lab: &Lab| {
        lab.outbox()
            .items()
            .iter()
            .filter(|i| i.kind == "billing" && i.subject == "checkout")
            .count()
    };
    let a = d.client.checkout(URL, &s, "month").unwrap();
    let b = d.client.checkout(URL, &s, "month").unwrap();
    assert_eq!(a, b);
    assert_eq!(n(&lab), 1, "one transaction at the payment service");
    for _ in 0..9 {
        lab.clock.advance(61 * MIN);
        d.client.checkout(URL, &s, "month").unwrap();
    }
    lab.clock.advance(61 * MIN);
    let e = d.client.checkout(URL, &s, "month").unwrap_err();
    assert_eq!(e.code(), "rate_limited");
}

// -- HO-11 ---------------------------------------------------------------------

/// Wrong codes are counted per mailbox and day, over all its sign-ins.
#[test]
fn ho11_wrong_codes_are_capped_per_mailbox() {
    let lab = Lab::hosted("ho11", |c| {
        c.limits.signin_mail_per_mailbox_hour = 100;
        c.limits.signin_mail_per_mailbox_day = 100;
    });
    behind_proxy(&lab);
    let mut wrong = 0;
    for i in 0..11 {
        let r = post_from(
            &lab,
            &format!("198.51.{i}.1"),
            "/v1/account/signin",
            json!({"email": "pat@example.org"}),
        );
        let st = j(&r);
        for _ in 0..5 {
            let r = post(
                &lab,
                "/v1/account/signin/code",
                json!({"signin": st["signin"], "poll_secret": st["poll_secret"], "code": "AAAA-AAAA"}),
            );
            if r.status == 401 {
                wrong += 1;
            }
        }
    }
    assert_eq!(wrong, 50, "the mailbox's day");
    // The right code is refused too, today; the link still works.
    let r = post_from(
        &lab,
        "203.0.113.99",
        "/v1/account/signin",
        json!({"email": "pat@example.org"}),
    );
    let st = j(&r);
    let m = emails_to(&lab, "pat@example.org").pop().unwrap();
    let at = m.text.find("type this code in the app: ").unwrap() + 27;
    let code = &m.text[at..at + 9];
    let r = post(
        &lab,
        "/v1/account/signin/code",
        json!({"signin": st["signin"], "poll_secret": st["poll_secret"], "code": code}),
    );
    assert_eq!(j(&r)["state"], "expired");
    let t = link_token(&lab, "pat@example.org");
    let r = post(
        &lab,
        "/v1/account/signin/confirm",
        json!({"token": t, "match_number": st["match_number"]}),
    );
    assert_eq!(r.status, 200);
}

// -- HO-13 and HO-14 -------------------------------------------------------------

fn pay_month(lab: &Lab, d: &mut Device, s: &str, sub: &str) -> String {
    let txn = checkout_ref(lab, d, s, "month");
    let e = sub_event(
        &format!("evt_pay_{sub}"),
        "subscription.created",
        sub_data(sub, Some(&txn), "ctm_x", "active", "2027-01-15T10:00:00Z"),
        "2027-01-15T10:00:00Z",
    );
    assert_eq!(webhook(lab, &e).status, 200);
    txn
}

fn topups_left(lab: &Lab, r: &str, kind: &str) -> i64 {
    accounts_db(lab)
        .query_row(
            "SELECT COALESCE(SUM(remaining), 0) FROM topups WHERE household = ?1 AND kind = ?2",
            [r, kind],
            |x| x.get(0),
        )
        .unwrap()
}

/// A refunded top-up is taken back; a mixed top-up credits nothing.
#[test]
fn ho13_refunds_take_top_ups_back_and_mixed_ones_credit_nothing() {
    let lab = Lab::hosted("ho13", |_| {});
    let (mut d, s) = hosted_household(&lab, "Pat", "pat@example.org");
    pay_month(&lab, &mut d, &s, "sub_pat");
    let r = household_ref(&lab, "pat@example.org");
    let t1 = checkout_ref(&lab, &mut d, &s, "texts");
    let done = |id: &str, t: &str, items: Value| {
        json!({"event_id": id, "event_type": "transaction.completed",
               "occurred_at": "2027-01-16T10:00:00Z",
               "data": {"id": t, "items": items}})
    };
    let one = json!([{"price": {"id": "pri_test_texts"}, "quantity": 1}]);
    assert_eq!(webhook(&lab, &done("evt_t1", &t1, one)).status, 200);
    assert_eq!(topups_left(&lab, &r, "texts"), 100);
    let refund = json!({"event_id": "evt_adj", "event_type": "adjustment.updated",
        "occurred_at": "2027-01-17T10:00:00Z",
        "data": {"id": "adj_1", "action": "refund", "status": "approved", "transaction_id": t1}});
    assert_eq!(webhook(&lab, &refund).status, 200);
    assert_eq!(topups_left(&lab, &r, "texts"), 0);
    // A top-up bundled with something else: nothing credited, flagged.
    let t2 = checkout_ref(&lab, &mut d, &s, "texts");
    let mixed = json!([
        {"price": {"id": "pri_test_texts"}, "quantity": 1},
        {"price": {"id": "pri_test_labels"}, "quantity": 1}
    ]);
    assert_eq!(webhook(&lab, &done("evt_t2", &t2, mixed)).status, 200);
    assert_eq!(topups_left(&lab, &r, "texts"), 0);
    assert_eq!(topups_left(&lab, &r, "labels"), 0);
}

/// A known subscription whose items changed still has its cancellation
/// applied.
#[test]
fn ho14_a_cancellation_counts_even_when_the_items_changed() {
    let lab = Lab::hosted("ho14", |_| {});
    let (mut d, s) = hosted_household(&lab, "Pat", "pat@example.org");
    pay_month(&lab, &mut d, &s, "sub_pat");
    let mut data = sub_data("sub_pat", None, "ctm_x", "canceled", "2027-02-15T10:00:00Z");
    data["items"] = json!([{"price": {"id": "pri_unknown"}, "quantity": 1}]);
    let e = sub_event(
        "evt_ho14",
        "subscription.canceled",
        data,
        "2027-02-15T10:00:00Z",
    );
    assert_eq!(webhook(&lab, &e).status, 200);
    assert_eq!(plan_state(&lab, "pat@example.org"), "read_only");
}
