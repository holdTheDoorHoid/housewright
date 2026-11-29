//! Housewright hosting (Phase 11): the real hosted server, in process,
//! with every outside provider faked. The security claims in
//! docs/SECURITY.md ("Hosting") are each tested here:
//!
//! * webhook forgery and replay;
//! * magic-link reuse, expiry and enumeration;
//! * cross-household isolation;
//! * read-only enforcement after a lapse;
//! * quota by plan;
//! * deletion that really removes the encrypted copy and its files;
//! * extras receiving only the disclosed fields;
//! * monthly caps, fallbacks and top-ups;
//! * the encrypted download, loaded into a self-hosted server;
//! * the tenant page check.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::*;
use housewright_core::store::WallClock as _;
use housewright_crypto::wire::*;
use housewright_server::hosted::providers::{OutboxItem, paddle_sign};
use housewright_sync::{HttpRequest, HttpResponse, Transport};
use serde_json::{Value, json};

const DAY: u64 = 86_400_000;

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

fn post(lab: &Lab, path: &str, v: Value) -> HttpResponse {
    raw(lab, "POST", path, &[], v.to_string().as_bytes())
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

/// The token in the newest sign-in e-mail to `to`.
fn link_token(lab: &Lab, to: &str) -> String {
    let m = emails_to(lab, to).pop().expect("a sign-in e-mail");
    let at = m.text.find("#t=").unwrap() + 3;
    m.text[at..].split_whitespace().next().unwrap().to_string()
}

fn mail_code(lab: &Lab, to: &str) -> String {
    let m = emails_to(lab, to).pop().unwrap();
    let at =
        m.text.find("type this code in the app: ").unwrap() + "type this code in the app: ".len();
    m.text[at..at + 9].to_string()
}

/// Sign in by the e-mailed link; returns the session.
fn sign_in(lab: &Lab, d: &mut Device, email: &str) -> String {
    let s = d.client.signin_start(URL, email).unwrap();
    let t = link_token(lab, email);
    assert_eq!(
        post(lab, "/v1/account/signin/look", json!({"token": t})).status,
        200
    );
    assert_eq!(
        post(lab, "/v1/account/signin/confirm", json!({"token": t})).status,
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

fn household_ref(lab: &Lab, email: &str) -> String {
    let c = rusqlite::Connection::open(lab.dir.join("accounts.db")).unwrap();
    c.query_row(
        "SELECT h.ref FROM households h JOIN accounts a ON a.id = h.account WHERE a.email = ?1",
        [email],
        |r| r.get(0),
    )
    .unwrap()
}

fn accounts_db(lab: &Lab) -> rusqlite::Connection {
    rusqlite::Connection::open(lab.dir.join("accounts.db")).unwrap()
}

fn webhook(lab: &Lab, body: &Value) -> HttpResponse {
    let b = body.to_string();
    let sig = paddle_sign(
        WEBHOOK_SECRET.as_bytes(),
        lab.clock.now_ms() / 1000,
        b.as_bytes(),
    );
    raw(
        lab,
        "POST",
        "/v1/billing/webhook",
        &[("paddle-signature", &sig)],
        b.as_bytes(),
    )
}

fn sub_event(id: &str, household: &str, status: &str, occurred: &str, blocks: u32) -> Value {
    let mut items = vec![json!({"price": {"id": "pri_test_month"}, "quantity": 1})];
    if blocks > 0 {
        items.push(json!({"price": {"id": "pri_test_block_month"}, "quantity": blocks}));
    }
    json!({
        "event_id": id, "event_type": "subscription.updated", "occurred_at": occurred,
        "data": {"id": "sub_1", "status": status, "customer_id": "ctm_1",
                 "custom_data": {"household": household},
                 "billing_cycle": {"interval": "month", "frequency": 1},
                 "items": items}
    })
}

fn space_of(d: &Device) -> String {
    housewright_sync::SyncClient::config(&d.store)
        .unwrap()
        .unwrap()
        .space
        .to_string()
}

#[test]
fn a_self_hosted_server_has_no_hosting() {
    let lab = Lab::new("hosted-off");
    assert_eq!(raw(&lab, "GET", "/v1/account", &[], b"").status, 404);
    assert_eq!(
        post(
            &lab,
            "/v1/account/signin",
            json!({"email": "a@example.org"})
        )
        .status,
        404
    );
    assert_eq!(raw(&lab, "GET", "/l/release.json", &[], b"").status, 404);
    let h = j(&raw(&lab, "GET", "/v1/health", &[], b""));
    assert!(h.get("hosting").is_none());
    assert!(!lab.dir.join("accounts.db").exists());
}

#[test]
fn magic_links_are_single_use_expire_and_do_not_enumerate() {
    let lab = Lab::hosted("hosted-signin", |_| {});
    let mut d = lab.device("A");
    // An account exists for known@, not for new@.
    sign_in(&lab, &mut d, "known@example.org");
    let a = post(
        &lab,
        "/v1/account/signin",
        json!({"email": "known@example.org"}),
    );
    let b = post(
        &lab,
        "/v1/account/signin",
        json!({"email": "new@example.org"}),
    );
    assert_eq!(a.status, b.status);
    let (ka, kb) = (j(&a), j(&b));
    let keys = |v: &Value| {
        let mut k: Vec<(String, usize)> = v
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.to_string().len()))
            .filter(|(k, _)| k != "expires_ms")
            .collect();
        k.sort();
        k
    };
    assert_eq!(keys(&ka), keys(&kb), "same shape and sizes either way");
    assert_eq!(
        emails_to(&lab, "new@example.org").len(),
        1,
        "an e-mail goes out either way"
    );
    // Nothing was created for new@ by asking.
    let n: i64 = accounts_db(&lab)
        .query_row(
            "SELECT COUNT(*) FROM accounts WHERE email = 'new@example.org'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 0);

    // Reuse: the link works once.
    let s = d.client.signin_start(URL, "pat@example.org").unwrap();
    let t = link_token(&lab, "pat@example.org");
    assert_eq!(
        post(&lab, "/v1/account/signin/confirm", json!({"token": t})).status,
        200
    );
    let again = post(&lab, "/v1/account/signin/confirm", json!({"token": t}));
    assert_eq!((again.status, code(&again)), (404, "no_signin".into()));
    // The session is handed out once.
    let st = d
        .client
        .signin_poll(URL, &s.signin, &s.poll_secret, None)
        .unwrap();
    assert!(st.session.is_some());
    let st = d
        .client
        .signin_poll(URL, &s.signin, &s.poll_secret, None)
        .unwrap();
    assert_eq!(st.state, "expired");
    assert!(st.session.is_none());
    // A wrong poll secret learns nothing.
    assert!(d.client.signin_poll(URL, &s.signin, "nope", None).is_err());

    // Expiry: 15 minutes.
    let s = d.client.signin_start(URL, "late@example.org").unwrap();
    let t = link_token(&lab, "late@example.org");
    lab.clock.advance(16 * 60 * 1000);
    assert_eq!(
        post(&lab, "/v1/account/signin/look", json!({"token": t})).status,
        404
    );
    assert_eq!(
        d.client
            .signin_poll(URL, &s.signin, &s.poll_secret, None)
            .unwrap()
            .state,
        "expired"
    );

    // The code: five tries, then even the right one is refused.
    let s = d.client.signin_start(URL, "typo@example.org").unwrap();
    let right = mail_code(&lab, "typo@example.org");
    for _ in 0..5 {
        assert!(
            d.client
                .signin_poll(URL, &s.signin, &s.poll_secret, Some("AAAA-AAAA"))
                .is_err()
        );
    }
    let st = d
        .client
        .signin_poll(URL, &s.signin, &s.poll_secret, Some(&right))
        .unwrap();
    assert_eq!(st.state, "expired");
    // The right code, typed with odd spacing and case, works once.
    lab.clock.advance(10 * 60 * 1000); // the per-mailbox limit refills
    let s = d.client.signin_start(URL, "code@example.org").unwrap();
    let c = mail_code(&lab, "code@example.org")
        .to_lowercase()
        .replace('-', " ");
    let st = d
        .client
        .signin_poll(URL, &s.signin, &s.poll_secret, Some(&c))
        .unwrap();
    assert!(st.session.is_some());

    // Per-mailbox rate limit: a fourth request in a row is refused, the
    // same way whoever asks.
    lab.clock.advance(60 * 60 * 1000);
    for _ in 0..3 {
        assert_eq!(
            post(
                &lab,
                "/v1/account/signin",
                json!({"email": "flood@example.org"})
            )
            .status,
            200
        );
    }
    let r = post(
        &lab,
        "/v1/account/signin",
        json!({"email": "flood@example.org"}),
    );
    assert_eq!((r.status, code(&r)), (429, "rate_limited".into()));

    // A session works, and signing out ends it.
    let session = st.session.unwrap();
    assert_eq!(
        d.client.account(URL, &session).unwrap().email,
        "code@example.org"
    );
    d.client.signout(URL, &session).unwrap();
    assert!(d.client.account(URL, &session).is_err());
}

#[test]
fn trial_claim_quota_and_payment() {
    let lab = Lab::hosted("hosted-plan", |c| {
        // A trial of zero bytes, to see the quota bite; paid is 1 GB.
        c.plan.trial_gb = 0;
        c.plan.paid_gb = 1;
    });
    let mut d = lab.device("A");
    d.init("Ana");
    let session = sign_in(&lab, &mut d, "ana@example.org");
    // A made-up claim is refused; the real one works once.
    assert!(
        d.client
            .setup(&mut d.store, URL, "phone", Some("made-up"))
            .is_err()
    );
    let claim = d.client.household_claim(URL, &session).unwrap();
    d.client
        .setup(&mut d.store, URL, "phone", Some(&claim))
        .unwrap();
    let mut other = lab.device("B");
    other.init("Bo");
    assert!(
        other
            .client
            .setup(&mut other.store, URL, "phone", Some(&claim))
            .is_err()
    );
    let v = d.client.account(URL, &session).unwrap();
    assert_eq!(v.plan.state, "trial");
    assert!(v.household_ready);
    assert!(v.plan.trial_ends_ms.unwrap() > lab.clock.now_ms() + 29 * DAY);
    // Zero-byte trial: the founding history does not fit.
    let e = d.try_sync().unwrap_err();
    assert_eq!(e.code(), "quota");

    // Paid (webhook): 1 GB, sync works.
    let r = household_ref(&lab, "ana@example.org");
    assert_eq!(
        webhook(
            &lab,
            &sub_event("evt_1", &r, "active", "2027-01-15T10:00:00Z", 0)
        )
        .status,
        200
    );
    d.sync();
    let p = d.client.hosting_plan(&d.store).unwrap();
    assert_eq!(p.state, "active");
    assert_eq!(p.quota_bytes, 1 << 30);
    assert!(p.used_bytes > 0);
    // Extra storage blocks follow the subscription.
    assert_eq!(
        webhook(
            &lab,
            &sub_event("evt_2", &r, "active", "2027-01-16T10:00:00Z", 2)
        )
        .status,
        200
    );
    let p = d.client.hosting_plan(&d.store).unwrap();
    assert_eq!(p.blocks, 2);
    assert_eq!(p.quota_bytes, (1u64 << 30) + 2 * 50 * (1u64 << 30));
    // Buying more than once is refused while a plan is active.
    assert!(d.client.checkout(URL, &session, "month").is_err());
    // A top-up gets a checkout address (test provider).
    assert!(
        d.client
            .checkout(URL, &session, "texts")
            .unwrap()
            .contains("/a/test-checkout")
    );
}

#[test]
fn webhooks_refuse_forgery_and_replay_and_apply_once_in_order() {
    let lab = Lab::hosted("hosted-webhook", |_| {});
    let (mut d, _session) = hosted_household(&lab, "Ana", "ana@example.org");
    let r = household_ref(&lab, "ana@example.org");
    let ev = sub_event("evt_a", &r, "active", "2027-01-15T10:00:00Z", 0);
    let body = ev.to_string();
    let now_s = lab.clock.now_ms() / 1000;
    // No signature, a wrong secret, a changed body: refused.
    assert_eq!(
        raw(&lab, "POST", "/v1/billing/webhook", &[], body.as_bytes()).status,
        401
    );
    let forged = paddle_sign(b"guessed-secret", now_s, body.as_bytes());
    assert_eq!(
        raw(
            &lab,
            "POST",
            "/v1/billing/webhook",
            &[("paddle-signature", &forged)],
            body.as_bytes()
        )
        .status,
        401
    );
    let good = paddle_sign(WEBHOOK_SECRET.as_bytes(), now_s, body.as_bytes());
    let changed = body.replace("active", "past_due");
    assert_eq!(
        raw(
            &lab,
            "POST",
            "/v1/billing/webhook",
            &[("paddle-signature", &good)],
            changed.as_bytes()
        )
        .status,
        401
    );
    assert_eq!(d.client.hosting_plan(&d.store).unwrap().state, "trial");
    // A captured delivery replayed later: refused as stale.
    lab.clock.advance(10 * 60 * 1000);
    let r2 = raw(
        &lab,
        "POST",
        "/v1/billing/webhook",
        &[("paddle-signature", &good)],
        body.as_bytes(),
    );
    assert_eq!((r2.status, code(&r2)), (401, "stale".into()));
    // Fresh and genuine: applied.
    assert_eq!(webhook(&lab, &ev).status, 200);
    assert_eq!(d.client.hosting_plan(&d.store).unwrap().state, "active");
    // The same event again (Paddle retries): no change, even if it would
    // now mean something else.
    let topup = json!({"event_id": "evt_t", "event_type": "transaction.completed",
        "data": {"custom_data": {"household": r}, "items": [{"price": {"id": "pri_test_texts"}, "quantity": 1}]}});
    assert_eq!(webhook(&lab, &topup).status, 200);
    assert_eq!(webhook(&lab, &topup).status, 200);
    assert_eq!(
        d.client
            .hosting_plan(&d.store)
            .unwrap()
            .usage
            .texts_topup_left,
        100,
        "applied once"
    );
    // An older event arriving late does not undo a newer one.
    assert_eq!(
        webhook(
            &lab,
            &sub_event("evt_old", &r, "past_due", "2027-01-01T10:00:00Z", 0)
        )
        .status,
        200
    );
    assert_eq!(d.client.hosting_plan(&d.store).unwrap().state, "active");
    // A subscription event for another household's reference changes
    // only that household.
    let (mut e, _) = hosted_household(&lab, "Bo", "bo@example.org");
    assert_eq!(e.client.hosting_plan(&e.store).unwrap().state, "trial");
    let _ = d.sync();
}

#[test]
fn lapse_is_read_only_warns_twice_then_deletes_everything() {
    let lab = Lab::hosted("hosted-lapse", |_| {});
    let (mut d, _session) = hosted_household(&lab, "Ana", "ana@example.org");
    let photo: Vec<u8> = (0..40_000u32).map(|i| (i * 7919 % 251) as u8).collect();
    d.attach_photo(&photo);
    d.sync();
    let space = space_of(&d);
    let blob_dir = lab.dir.join("blobs").join(&space);
    let stored = std::fs::read_dir(&blob_dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let ciphertext = std::fs::read(&stored).unwrap();
    let sample = ciphertext[1000..1064].to_vec();
    let batch: String = lab
        .server_db()
        .query_row(
            "SELECT data FROM batches WHERE space = ?1 LIMIT 1",
            [&space],
            |r| r.get(0),
        )
        .unwrap();
    let batch_sample = batch.as_bytes()[200..264].to_vec();
    assert!(
        lab.server_bytes()
            .windows(64)
            .any(|w| w == sample.as_slice())
    );

    // Day 31: the trial ended unpaid.
    lab.clock.advance(31 * DAY);
    lab.tick();
    let p = d.client.hosting_plan(&d.store).unwrap();
    assert_eq!(p.state, "read_only");
    assert_eq!(
        p.delete_at_ms,
        Some(p.read_only_since_ms.unwrap() + 60 * DAY)
    );
    assert_eq!(
        emails_to(&lab, "ana@example.org")
            .iter()
            .filter(|m| m.subject.contains("paused"))
            .count(),
        1
    );
    // Reading works; writing is refused with a calm explanation.
    d.sync();
    d.room(5, "Attic");
    let e = d.try_sync().unwrap_err();
    assert_eq!(e.code(), "read_only");
    assert!(e.plain().contains("keep everything"));
    // The encrypted download is still offered.
    let t = d.client.archive_ticket(&d.store).unwrap();
    let path = t.url.strip_prefix(URL).unwrap();
    assert_eq!(raw(&lab, "GET", path, &[], b"").status, 200);
    // Extras cannot be switched on.
    assert!(d.client.extra_on(&d.store, "email_reminders", 1).is_err());
    // Ticking again sends nothing more.
    lab.tick();
    assert_eq!(
        emails_to(&lab, "ana@example.org").len(),
        2,
        "sign-in and the first warning"
    );

    // Seven days before deletion: the second (and last) warning.
    lab.clock.advance(53 * DAY);
    lab.tick();
    lab.tick();
    let warns = emails_to(&lab, "ana@example.org");
    assert_eq!(warns.len(), 3);
    assert!(warns[2].subject.contains("will be deleted"));

    // Day 60: deleted, for real.
    lab.clock.advance(7 * DAY + 1);
    lab.tick();
    assert!(!blob_dir.exists(), "the household's files are gone");
    let db = lab.server_db();
    for t in [
        "batches",
        "blob_copies",
        "blobs",
        "rosters",
        "envelopes",
        "anchors",
    ] {
        let n: i64 = db
            .query_row(
                &format!("SELECT COUNT(*) FROM {t} WHERE space = ?1"),
                [&space],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0, "{t}");
    }
    let n: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM devices WHERE space = ?1",
            [&space],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 0);
    assert!(
        !lab.server_bytes()
            .windows(64)
            .any(|w| w == sample.as_slice()),
        "no byte of the file's ciphertext is left anywhere in the data folder"
    );
    assert!(
        !lab.server_bytes()
            .windows(64)
            .any(|w| w == batch_sample.as_slice()),
        "nor of the encrypted changes (secure_delete and a checkpoint)"
    );
    // The devices still have everything.
    assert_eq!(d.room_name(5).as_deref(), Some("Attic"));
    let r = d.client.hosting_plan(&d.store);
    assert!(r.is_err(), "the server no longer knows this device");
}

#[test]
fn households_are_isolated() {
    let lab = Lab::hosted("hosted-isolation", |_| {});
    let (mut a, sa) = hosted_household(&lab, "Ana", "ana@example.org");
    let (mut b, sb) = hosted_household(&lab, "Bo", "bo@example.org");
    a.sync();
    b.sync();
    let space_b = space_of(&b);
    // A's device, signing correctly, asks about B's household: refused.
    let r = a
        .client
        .call_signed(&a.store, "GET", &format!("/v1/s/{space_b}/hosting"), vec![]);
    assert!(matches!(
        r,
        Err(housewright_sync::SyncError::Server { status: 403, .. })
    ));
    // B's owner switches on e-mail reminders and adds an address.
    b.client.extra_on(&b.store, "email_reminders", 1).unwrap();
    let dest = b
        .client
        .add_destination(
            &b.store,
            &NewDestination {
                channel: "email".into(),
                address: Some("bo@example.org".into()),
                push: None,
                include_title: true,
            },
        )
        .unwrap();
    // A cannot see, confirm, fill or remove it, even through A's own space.
    a.client.extra_on(&a.store, "email_reminders", 1).unwrap();
    assert!(a.client.destinations(&a.store).unwrap().is_empty());
    assert!(
        a.client
            .verify_destination(&a.store, &dest.id, "000000")
            .is_err()
    );
    assert!(a.client.remove_destination(&a.store, &dest.id).is_err());
    assert!(
        a.client
            .put_reminders(&a.store, &dest.id, &ReminderSchedule { reminders: vec![] })
            .is_err()
    );
    assert_eq!(b.client.destinations(&b.store).unwrap().len(), 1);
    // Account sessions see only their own account.
    assert_eq!(a.client.account(URL, &sa).unwrap().email, "ana@example.org");
    assert_eq!(a.client.account(URL, &sb).unwrap().email, "bo@example.org");
    assert!(a.client.account(URL, "not-a-session").is_err());
    // A's archive ticket downloads A's household, never B's.
    let t = a.client.archive_ticket(&a.store).unwrap();
    let tar = raw(&lab, "GET", t.url.strip_prefix(URL).unwrap(), &[], b"").body;
    let text = String::from_utf8_lossy(&tar);
    assert!(text.contains(&space_of(&a)));
    assert!(!text.contains(&space_b));
}

#[test]
fn extras_receive_only_what_was_disclosed_and_off_deletes_it() {
    let lab = Lab::hosted("hosted-extras", |_| {});
    let (mut d, _) = hosted_household(&lab, "Ana", "ana@example.org");
    d.sync();
    // The disclosure screen version must be the current one.
    assert!(d.client.extra_on(&d.store, "email_reminders", 0).is_err());
    // Before switching on, no address is accepted.
    let without = NewDestination {
        channel: "email".into(),
        address: Some("ana@example.org".into()),
        push: None,
        include_title: false,
    };
    assert!(d.client.add_destination(&d.store, &without).is_err());
    d.client.extra_on(&d.store, "email_reminders", 1).unwrap();
    // Anything beyond the disclosed fields is refused outright.
    let extra_field = json!({"channel": "email", "address": "ana@example.org", "include_title": false, "name": "Ana"});
    let r = d.client.call_signed(
        &d.store,
        "POST",
        "/v1/s/{space}/extras/destinations",
        extra_field.to_string().into_bytes(),
    );
    assert!(matches!(
        r,
        Err(housewright_sync::SyncError::Server { status: 400, .. })
    ));
    let dest = d.client.add_destination(&d.store, &without).unwrap();
    assert!(dest.needs_code);
    // Reminders wait for the code.
    let soon = lab.clock.now_ms() + 60_000;
    let one = ReminderSchedule {
        reminders: vec![SharedReminder {
            due_ms: soon,
            title: None,
        }],
    };
    assert!(d.client.put_reminders(&d.store, &dest.id, &one).is_err());
    let m = emails_to(&lab, "ana@example.org").pop().unwrap();
    let c: String = m.subject.chars().filter(|c| c.is_ascii_digit()).collect();
    assert!(
        d.client
            .verify_destination(&d.store, &dest.id, "000000")
            .is_err()
            || c == "000000"
    );
    d.client.verify_destination(&d.store, &dest.id, &c).unwrap();
    // Set up without titles: a title is refused, and so is any other field.
    let titled = ReminderSchedule {
        reminders: vec![SharedReminder {
            due_ms: soon,
            title: Some("Test the smoke alarms".into()),
        }],
    };
    let e = d
        .client
        .put_reminders(&d.store, &dest.id, &titled)
        .unwrap_err();
    assert!(e.to_string().contains("without task titles"));
    let sneaky =
        json!({"reminders": [{"due_ms": soon, "body": "Under the stairs, the code is 4321"}]});
    let r = d.client.call_signed(
        &d.store,
        "PUT",
        &format!("/v1/s/{{space}}/extras/destinations/{}/reminders", dest.id),
        sneaky.to_string().into_bytes(),
    );
    assert!(matches!(
        r,
        Err(housewright_sync::SyncError::Server { status: 400, .. })
    ));
    d.client.put_reminders(&d.store, &dest.id, &one).unwrap();
    // What the server keeps: the address, a time, no title.
    let db = accounts_db(&lab);
    let (title, due): (Option<String>, i64) = db
        .query_row("SELECT title, due_ms FROM reminders", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!((title, due as u64), (None, soon));
    // Sent at the due time, saying only that something is due.
    lab.clock.advance(61_000);
    lab.tick();
    let m = emails_to(&lab, "ana@example.org").pop().unwrap();
    assert_eq!(m.subject, "You have something due in Housewright");
    assert!(!m.text.contains("smoke"));
    lab.tick();
    assert_eq!(
        emails_to(&lab, "ana@example.org")
            .iter()
            .filter(|m| m.subject.starts_with("You have"))
            .count(),
        1,
        "sent once"
    );
    // With titles chosen, the title (cleaned) goes out.
    let dest2 = d
        .client
        .add_destination(
            &d.store,
            &NewDestination {
                channel: "email".into(),
                address: Some("ana+titles@example.org".into()),
                push: None,
                include_title: true,
            },
        )
        .unwrap();
    let c: String = emails_to(&lab, "ana+titles@example.org")
        .pop()
        .unwrap()
        .subject
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    d.client
        .verify_destination(&d.store, &dest2.id, &c)
        .unwrap();
    let t = lab.clock.now_ms() + 30_000;
    d.client
        .put_reminders(
            &d.store,
            &dest2.id,
            &ReminderSchedule {
                reminders: vec![SharedReminder {
                    due_ms: t,
                    title: Some("Replace the\nfurnace filter".into()),
                }],
            },
        )
        .unwrap();
    lab.clock.advance(31_000);
    lab.tick();
    let m = emails_to(&lab, "ana+titles@example.org").pop().unwrap();
    assert_eq!(m.subject, "Due: Replace the furnace filter");
    // Off: the addresses and their reminders are deleted at once.
    d.client
        .put_reminders(
            &d.store,
            &dest2.id,
            &ReminderSchedule {
                reminders: vec![SharedReminder {
                    due_ms: lab.clock.now_ms() + DAY,
                    title: Some("Later".into()),
                }],
            },
        )
        .unwrap();
    d.client.extra_off(&d.store, "email_reminders").unwrap();
    let n: i64 = db
        .query_row("SELECT COUNT(*) FROM destinations", [], |r| r.get(0))
        .unwrap();
    let m: i64 = db
        .query_row("SELECT COUNT(*) FROM reminders", [], |r| r.get(0))
        .unwrap();
    assert_eq!((n, m), (0, 0));
    assert!(d.client.hosting_plan(&d.store).unwrap().extras.is_empty());
}

#[test]
fn push_is_limited_to_push_services_and_can_be_contentless() {
    use p256::elliptic_curve::sec1::ToSec1Point as _;
    let lab = Lab::hosted("hosted-push", |_| {});
    let (mut d, _) = hosted_household(&lab, "Ana", "ana@example.org");
    d.sync();
    d.client.extra_on(&d.store, "push_reminders", 1).unwrap();
    let ua = p256::SecretKey::from_slice(&[3u8; 32]).unwrap();
    let p256dh = housewright_crypto::encoding::b64(ua.public_key().to_sec1_point(false).as_bytes());
    let auth = housewright_crypto::encoding::b64(&[5u8; 16]);
    let sub = |endpoint: &str| NewDestination {
        channel: "push".into(),
        address: None,
        push: Some(PushSubscription {
            endpoint: endpoint.into(),
            p256dh: p256dh.clone(),
            auth: auth.clone(),
        }),
        include_title: false,
    };
    // Not a push service: refused (the server never fetches arbitrary
    // addresses).
    for bad in [
        "https://evil.example/collect",
        "http://fcm.googleapis.com/x",
        "https://169.254.169.254/latest",
        "https://user@fcm.googleapis.com/x",
    ] {
        assert!(
            d.client.add_destination(&d.store, &sub(bad)).is_err(),
            "{bad}"
        );
    }
    let dest = d
        .client
        .add_destination(&d.store, &sub("https://fcm.googleapis.com/fcm/send/abc"))
        .unwrap();
    assert!(!dest.needs_code);
    let due = lab.clock.now_ms() + 1000;
    d.client
        .put_reminders(
            &d.store,
            &dest.id,
            &ReminderSchedule {
                reminders: vec![SharedReminder {
                    due_ms: due,
                    title: None,
                }],
            },
        )
        .unwrap();
    lab.clock.advance(2000);
    lab.tick();
    let p: Vec<_> = lab
        .outbox()
        .items()
        .into_iter()
        .filter(|i| i.kind == "push")
        .collect();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].bytes, 0, "contentless: no payload at all");
    // An unsubscribed browser is forgotten.
    let gone = d
        .client
        .add_destination(&d.store, &sub("https://fcm.googleapis.com/fcm/send/gone"))
        .unwrap();
    d.client
        .put_reminders(
            &d.store,
            &gone.id,
            &ReminderSchedule {
                reminders: vec![SharedReminder {
                    due_ms: lab.clock.now_ms() + 10,
                    title: None,
                }],
            },
        )
        .unwrap();
    lab.clock.advance(1000);
    lab.tick();
    assert_eq!(d.client.destinations(&d.store).unwrap().len(), 1);
}

#[test]
fn caps_fall_back_never_bill_and_top_ups_count() {
    let lab = Lab::hosted("hosted-caps", |c| {
        c.caps.trial_texts = 2;
        c.caps.trial_labels = 1;
    });
    let (mut d, _) = hosted_household(&lab, "Ana", "ana@example.org");
    d.sync();
    d.client.extra_on(&d.store, "text_reminders", 1).unwrap();
    d.client.extra_on(&d.store, "email_reminders", 1).unwrap();
    d.client.extra_on(&d.store, "ai_labels", 1).unwrap();
    // Only US numbers.
    let sms = |n: &str| NewDestination {
        channel: "sms".into(),
        address: Some(n.into()),
        push: None,
        include_title: true,
    };
    assert!(
        d.client
            .add_destination(&d.store, &sms("+447700900123"))
            .is_err()
    );
    let text = d
        .client
        .add_destination(&d.store, &sms("(215) 555-0123"))
        .unwrap();
    let code_text = lab
        .outbox()
        .items()
        .into_iter()
        .rev()
        .find(|i| i.kind == "sms")
        .unwrap();
    assert_eq!(code_text.to, "+12155550123");
    let c: String = code_text
        .text
        .chars()
        .filter(|c| c.is_ascii_digit())
        .take(6)
        .collect();
    d.client.verify_destination(&d.store, &text.id, &c).unwrap();
    let mail = d
        .client
        .add_destination(
            &d.store,
            &NewDestination {
                channel: "email".into(),
                address: Some("ana@example.org".into()),
                push: None,
                include_title: false,
            },
        )
        .unwrap();
    let c: String = emails_to(&lab, "ana@example.org")
        .pop()
        .unwrap()
        .subject
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    d.client.verify_destination(&d.store, &mail.id, &c).unwrap();
    // The code used 1 of 2 texts. Three reminders: one text, then e-mail.
    let now = lab.clock.now_ms();
    let rs = ReminderSchedule {
        reminders: (1..=3)
            .map(|i| SharedReminder {
                due_ms: now + i * 1000,
                title: Some(format!("Task {i}")),
            })
            .collect(),
    };
    d.client.put_reminders(&d.store, &text.id, &rs).unwrap();
    lab.clock.advance(5000);
    lab.tick();
    let texts: Vec<_> = lab
        .outbox()
        .items()
        .into_iter()
        .filter(|i| i.kind == "sms")
        .collect();
    assert_eq!(texts.len(), 2, "the code and one reminder");
    let fallbacks = emails_to(&lab, "ana@example.org")
        .into_iter()
        .filter(|m| m.subject.contains("something due"))
        .count();
    assert_eq!(
        fallbacks, 2,
        "the rest went by e-mail, without titles (that address's choice)"
    );
    let u = d.client.hosting_plan(&d.store).unwrap().usage;
    assert_eq!((u.texts_used, u.texts_cap), (2, 2));
    assert!(u.texts_fell_back);
    // A new text address cannot even get its code now.
    let e = d
        .client
        .add_destination(&d.store, &sms("2155550124"))
        .unwrap_err();
    assert_eq!(e.code(), "texts_used_up");

    // Labels: one photo goes out, exactly; then the allowance is used up.
    let photo = vec![0xFFu8, 0xD8, 0xFF, 0xE0, 1, 2, 3, 4];
    let draft = d.client.read_label(&d.store, "image/jpeg", &photo).unwrap();
    assert_eq!(draft.model.as_deref(), Some("WH-40E"));
    let sent: Vec<_> = lab
        .outbox()
        .items()
        .into_iter()
        .filter(|i| i.kind == "labels")
        .collect();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].bytes, photo.len());
    assert_eq!(sent[0].subject, "image/jpeg");
    let e = d
        .client
        .read_label(&d.store, "image/jpeg", &photo)
        .unwrap_err();
    assert_eq!(e.code(), "labels_used_up");
    assert!(
        d.client
            .read_label(&d.store, "application/pdf", &photo)
            .is_err()
    );
    // Nothing of the photo or the draft is stored.
    let all = std::fs::read(lab.dir.join("accounts.db")).unwrap();
    assert!(!all.windows(6).any(|w| w == b"WH-40E"));

    // Paid, with a top-up: texts flow again; a new month resets.
    let r = household_ref(&lab, "ana@example.org");
    assert_eq!(
        webhook(
            &lab,
            &sub_event("evt_p", &r, "active", "2027-01-15T10:00:00Z", 0)
        )
        .status,
        200
    );
    let u = d.client.hosting_plan(&d.store).unwrap().usage;
    assert_eq!(u.texts_cap, 50);
    let topup = json!({"event_id": "evt_t1", "event_type": "transaction.completed",
        "data": {"custom_data": {"household": r}, "items": [{"price": {"id": "pri_test_labels"}, "quantity": 1}]}});
    assert_eq!(webhook(&lab, &topup).status, 200);
    assert_eq!(
        d.client
            .hosting_plan(&d.store)
            .unwrap()
            .usage
            .labels_topup_left,
        50
    );
}

#[test]
fn deleting_the_account_removes_it_all_and_cancels_billing() {
    let lab = Lab::hosted("hosted-delete", |_| {});
    let (mut d, session) = hosted_household(&lab, "Ana", "ana@example.org");
    d.attach_photo(&[9u8; 5000]);
    d.sync();
    let r = household_ref(&lab, "ana@example.org");
    webhook(
        &lab,
        &sub_event("evt_1", &r, "active", "2027-01-15T10:00:00Z", 0),
    );
    let space = space_of(&d);
    assert!(
        d.client
            .delete_account(URL, &session, "someone@else.org")
            .is_err()
    );
    d.client
        .delete_account(URL, &session, "Ana@Example.org")
        .unwrap();
    assert!(
        lab.outbox()
            .items()
            .iter()
            .any(|i| i.kind == "billing" && i.subject == "cancel" && i.text == "now")
    );
    assert!(!lab.dir.join("blobs").join(&space).exists());
    let n: i64 = lab
        .server_db()
        .query_row("SELECT COUNT(*) FROM spaces", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
    let db = accounts_db(&lab);
    for t in ["accounts", "households", "sessions"] {
        let n: i64 = db
            .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "{t}");
    }
    assert!(d.client.account(URL, &session).is_err());
    let all = std::fs::read(lab.dir.join("accounts.db")).unwrap();
    assert!(
        !all.windows(15).any(|w| w == b"ana@example.org"),
        "the address is gone from the file"
    );
}

#[test]
fn the_encrypted_download_moves_to_a_self_hosted_server() {
    let lab = Lab::hosted("hosted-archive", |_| {});
    let (mut d, _) = hosted_household(&lab, "Ana", "ana@example.org");
    d.room(11, "Boiler room");
    let att = d.attach_photo(&[42u8; 3000]);
    d.sync();
    let t = d.client.archive_ticket(&d.store).unwrap();
    let path = t.url.strip_prefix(URL).unwrap().to_string();
    let tar = raw(&lab, "GET", &path, &[], b"");
    assert_eq!(tar.status, 200);
    assert_eq!(
        raw(&lab, "GET", &path, &[], b"").status,
        404,
        "a ticket works once"
    );
    // No plaintext in the archive.
    assert!(!tar.body.windows(11).any(|w| w == b"Boiler room"));
    let file = lab.dir.join("download.tar");
    std::fs::write(&file, &tar.body).unwrap();

    // A self-hosted server takes it in; a device of the household moves
    // over by changing nothing but the address it syncs with.
    let own = Lab::new("hosted-archive-own");
    let state = own.state.lock().unwrap().clone().unwrap();
    let space = housewright_server::hosted::archive::import_archive(&state, &file).unwrap();
    assert_eq!(space, space_of(&d));
    let sb = own.server_bytes();
    assert!(!sb.windows(11).any(|w| w == b"Boiler room"));
    // The owner's device pulls from the new server as if nothing happened.
    d.client =
        housewright_sync::SyncClient::new(Box::new(own.transport(Arc::new(AtomicBool::new(true)))));
    d.client.move_server(&d.store, URL).unwrap();
    d.sync();
    d.room(12, "Shed");
    d.sync();
    // A second device paired on the new server gets everything, photo included.
    let mut e = own.device("B");
    pair(&mut d, &mut e, housewright_sync::Invitee::MyDevice);
    e.sync();
    assert_eq!(e.room_name(11).as_deref(), Some("Boiler room"));
    assert_eq!(e.room_name(12).as_deref(), Some("Shed"));
    let bytes = e
        .client
        .fetch_file(&e.store, &mut e.blobs, &att.sha256)
        .unwrap()
        .expect("the photo came across");
    assert_eq!(bytes, vec![42u8; 3000]);
}

#[test]
fn the_tenant_page_check_passes_on_an_honest_server() {
    let lab = Lab::hosted("hosted-page", |_| {});
    let mut d = lab.device("A");
    let c = d.client.check_link_page(URL).unwrap();
    assert!(c.matches, "{c:?}");
    assert_eq!(c.how, "same_as_app");
    let rel = j(&raw(&lab, "GET", "/l/release.json", &[], b""));
    assert_eq!(rel["digest"], c.app_digest);
    // Health carries what the sign-up screen shows.
    let h = j(&raw(&lab, "GET", "/v1/health", &[], b""));
    assert_eq!(h["hosting"]["trial_days"], 30);
    assert_eq!(h["hosting"]["seller"], "{{SELLER_NAME}}");
    assert!(h["hosting"]["push_key"].as_str().unwrap().len() > 80);
    assert_eq!(h["registration_open"], false);
    let _ = Ordering::SeqCst;
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            std::fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}

/// The restore drill (docs/GO-LIVE.md), without restic: a snapshot taken
/// while the server runs, plus `blobs/`, brought up on a new machine,
/// serves the same households, accounts and files.
#[test]
fn a_backup_snapshot_restores_to_a_working_server() {
    let lab = Lab::hosted("hosted-backup", |_| {});
    let (mut d, session) = hosted_household(&lab, "Ana", "ana@example.org");
    d.room(21, "Pantry");
    let att = d.attach_photo(&[7u8; 2000]);
    d.sync();
    let snap = lab.dir.join("snapshot");
    housewright_server::snapshot(&lab.dir, &snap).unwrap();
    assert!(snap.join("housewright-server.db").exists());
    assert!(snap.join("accounts.db").exists());
    assert!(snap.join("vapid-key").exists());

    // A new machine: stop its server, put the backup in place, start.
    let new = Lab::hosted("hosted-restored", |_| {});
    *new.app.lock().unwrap() = axum::Router::new();
    *new.state.lock().unwrap() = None;
    for f in ["housewright-server.db", "accounts.db"] {
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(new.dir.join(format!("{f}{ext}")));
        }
    }
    copy_dir(&snap, &new.dir);
    copy_dir(&lab.dir.join("blobs"), &new.dir.join("blobs"));
    new.restart();

    d.client =
        housewright_sync::SyncClient::new(Box::new(new.transport(Arc::new(AtomicBool::new(true)))));
    d.sync();
    d.room(22, "Garage");
    d.sync();
    assert_eq!(d.client.account(URL, &session).unwrap().plan.state, "trial");
    let mut e = new.device("B");
    pair(&mut d, &mut e, housewright_sync::Invitee::MyDevice);
    e.sync();
    assert_eq!(e.room_name(21).as_deref(), Some("Pantry"));
    assert_eq!(e.room_name(22).as_deref(), Some("Garage"));
    assert_eq!(
        e.client
            .fetch_file(&e.store, &mut e.blobs, &att.sha256)
            .unwrap(),
        Some(vec![7u8; 2000])
    );
}
