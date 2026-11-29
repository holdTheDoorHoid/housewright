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

/// A subscription event. `txn` names the checkout it came from; `hint` is
/// what the custom data claims.
#[allow(clippy::too_many_arguments)]
fn sub_event(
    id: &str,
    sub: &str,
    txn: Option<&str>,
    hint: &str,
    status: &str,
    occurred: &str,
    plan_price: Option<&str>,
    blocks: u32,
) -> Value {
    let mut items = vec![];
    if let Some(p) = plan_price {
        items.push(json!({"price": {"id": p}, "quantity": 1}));
    }
    if blocks > 0 {
        items.push(json!({"price": {"id": "pri_test_block_month"}, "quantity": blocks}));
    }
    json!({
        "event_id": id, "event_type": "subscription.updated", "occurred_at": occurred,
        "data": {"id": sub, "status": status, "customer_id": "ctm_1", "transaction_id": txn,
                 "custom_data": {"household": hint},
                 "billing_cycle": {"interval": "month", "frequency": 1},
                 "items": items}
    })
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

/// Pay for a monthly plan: checkout, then Paddle's (signed) event.
fn pay(lab: &Lab, d: &mut Device, session: &str, sub: &str) {
    let txn = checkout_ref(lab, d, session, "month");
    let r = webhook(
        lab,
        &sub_event(
            &format!("evt_pay_{sub}"),
            sub,
            Some(&txn),
            "whatever",
            "active",
            "2027-01-15T10:00:00Z",
            Some("pri_test_month"),
            0,
        ),
    );
    assert_eq!(r.status, 200);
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

    // Review M4: the e-mail never shows the number; the page needs it
    // typed from the device that asked.
    let s = d.client.signin_start(URL, "pat@example.org").unwrap();
    let mail = emails_to(&lab, "pat@example.org").pop().unwrap();
    assert!(!mail.text.contains(&format!(" {} ", s.match_number)));
    assert!(!mail.text.contains("showing the number"));
    let t = link_token(&lab, "pat@example.org");
    assert_eq!(
        j(&post(&lab, "/v1/account/signin/look", json!({"token": t}))),
        json!({"pending": true}),
        "the page learns nothing it could show"
    );
    let wrong = if s.match_number == "0000" {
        "1111"
    } else {
        "0000"
    };
    let r = post(
        &lab,
        "/v1/account/signin/confirm",
        json!({"token": t, "match_number": wrong}),
    );
    assert_eq!((r.status, code(&r)), (401, "wrong_number".into()));
    // Reuse: the link works once.
    assert_eq!(
        post(
            &lab,
            "/v1/account/signin/confirm",
            json!({"token": t, "match_number": s.match_number})
        )
        .status,
        200
    );
    let again = post(
        &lab,
        "/v1/account/signin/confirm",
        json!({"token": t, "match_number": s.match_number}),
    );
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

    // Per mailbox and source (review pass 2, P2): nobody is refused; a new
    // start replaces the source's oldest waiting link, and one source can
    // cause at most four e-mails an hour.
    lab.clock.advance(60 * 60 * 1000);
    for _ in 0..5 {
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
    assert_eq!(emails_to(&lab, "flood@example.org").len(), 4);
    let waiting: i64 = accounts_db(&lab)
        .query_row(
            "SELECT COUNT(*) FROM signins WHERE email = 'flood@example.org' AND state = 'pending'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(waiting, 3);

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

    // Paid (a checkout this server made, then Paddle's event): 1 GB.
    pay(&lab, &mut d, &session, "sub_1");
    d.sync();
    let p = d.client.hosting_plan(&d.store).unwrap();
    assert_eq!(p.state, "active");
    assert_eq!(p.quota_bytes, 1 << 30);
    assert!(p.used_bytes > 0);
    // Extra storage blocks follow the subscription (now known by its id).
    assert_eq!(
        webhook(
            &lab,
            &sub_event(
                "evt_2",
                "sub_1",
                None,
                "x",
                "active",
                "2027-01-16T10:00:00Z",
                Some("pri_test_month"),
                2
            )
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
    let (mut d, session) = hosted_household(&lab, "Ana", "ana@example.org");
    let txn = checkout_ref(&lab, &mut d, &session, "month");
    let ev = sub_event(
        "evt_a",
        "sub_1",
        Some(&txn),
        "x",
        "active",
        "2027-01-15T10:00:00Z",
        Some("pri_test_month"),
        0,
    );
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
    // The same event again (Paddle retries): no change.
    let ttxn = checkout_ref(&lab, &mut d, &session, "texts");
    let topup = json!({"event_id": "evt_t", "event_type": "transaction.completed",
        "data": {"id": ttxn, "custom_data": {"household": "x"}, "items": [{"price": {"id": "pri_test_texts"}, "quantity": 1}]}});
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
    // A top-up for a transaction this server never made: ignored.
    let fake = json!({"event_id": "evt_t2", "event_type": "transaction.completed",
        "data": {"id": "txn_elsewhere", "custom_data": {"household": household_ref(&lab, "ana@example.org")},
                 "items": [{"price": {"id": "pri_test_texts"}, "quantity": 1}]}});
    assert_eq!(webhook(&lab, &fake).status, 200);
    assert_eq!(
        d.client
            .hosting_plan(&d.store)
            .unwrap()
            .usage
            .texts_topup_left,
        100
    );
    // An older event arriving late does not undo a newer one.
    assert_eq!(
        webhook(
            &lab,
            &sub_event(
                "evt_old",
                "sub_1",
                None,
                "x",
                "past_due",
                "2027-01-01T10:00:00Z",
                Some("pri_test_month"),
                0
            )
        )
        .status,
        200
    );
    assert_eq!(d.client.hosting_plan(&d.store).unwrap().state, "active");
    let _ = d.sync();
}

/// Review M2: only the plan's own price, from a checkout this server made,
/// grants the plan; custom data never decides; a Paddle trial is not a
/// payment; a second or orphaned subscription is cancelled (review L3).
#[test]
fn only_the_plan_price_from_our_own_checkout_grants_the_plan() {
    let lab = Lab::hosted("hosted-m2", |_| {});
    let (mut d, session) = hosted_household(&lab, "Ana", "ana@example.org");
    let (mut v, vsession) = hosted_household(&lab, "Vic", "vic@example.org");
    let victim = household_ref(&lab, "vic@example.org");
    let mine = household_ref(&lab, "ana@example.org");
    // A block price alone (or any other product), even trialing, even
    // naming the household: nothing.
    let txn = checkout_ref(&lab, &mut d, &session, "month");
    for (i, (status, price)) in [
        ("trialing", Some("pri_test_month")),
        ("active", None),
        ("active", Some("pri_other_product")),
    ]
    .into_iter()
    .enumerate()
    {
        let e = sub_event(
            &format!("evt_m2_{i}"),
            &format!("sub_x{i}"),
            Some(&txn),
            &mine,
            status,
            "2027-01-15T10:00:00Z",
            price,
            1,
        );
        assert_eq!(webhook(&lab, &e).status, 200);
        assert_eq!(
            d.client.hosting_plan(&d.store).unwrap().state,
            "trial",
            "{status} {price:?}"
        );
    }
    // Custom data naming another household is ignored: the server's own
    // checkout record decides.
    let e = sub_event(
        "evt_m2_ok",
        "sub_ana",
        Some(&txn),
        &victim,
        "active",
        "2027-01-15T10:00:00Z",
        Some("pri_test_month"),
        0,
    );
    assert_eq!(webhook(&lab, &e).status, 200);
    assert_eq!(d.client.hosting_plan(&d.store).unwrap().state, "active");
    assert_eq!(v.client.hosting_plan(&v.store).unwrap().state, "trial");
    // No checkout at all (custom data only): ignored and flagged.
    let e = sub_event(
        "evt_m2_none",
        "sub_vic_forged",
        None,
        &victim,
        "active",
        "2027-01-15T10:00:00Z",
        Some("pri_test_month"),
        0,
    );
    assert_eq!(webhook(&lab, &e).status, 200);
    assert_eq!(v.client.hosting_plan(&v.store).unwrap().state, "trial");
    let flags: i64 = accounts_db(&lab)
        .query_row("SELECT COUNT(*) FROM billing_flags", [], |r| r.get(0))
        .unwrap();
    assert!(flags >= 4, "{flags}");
    // A second paid subscription for the same household is cancelled.
    let txn2 = {
        // (a checkout opened before the first one was paid)
        accounts_db(&lab)
            .execute(
                "INSERT INTO checkouts (id, household, what, created_ms) VALUES ('txn_second', ?1, 'month', 0)",
                [&mine],
            )
            .unwrap();
        "txn_second".to_string()
    };
    let e = sub_event(
        "evt_m2_dup",
        "sub_dup",
        Some(&txn2),
        &mine,
        "active",
        "2027-01-15T11:00:00Z",
        Some("pri_test_month"),
        0,
    );
    assert_eq!(webhook(&lab, &e).status, 200);
    assert!(lab.outbox().items().iter().any(|i| i.kind == "billing"
        && i.subject == "cancel"
        && i.to == "sub_dup"
        && i.text == "now"));
    // A checkout left open by an account that was then deleted: its
    // payment is cancelled, not kept.
    let vtxn = checkout_ref(&lab, &mut v, &vsession, "month");
    v.client
        .delete_account(URL, &vsession, "vic@example.org")
        .unwrap();
    let e = sub_event(
        "evt_m2_orphan",
        "sub_orphan",
        Some(&vtxn),
        &victim,
        "active",
        "2027-01-15T12:00:00Z",
        Some("pri_test_month"),
        0,
    );
    assert_eq!(webhook(&lab, &e).status, 200);
    assert!(
        lab.outbox()
            .items()
            .iter()
            .any(|i| i.subject == "cancel" && i.to == "sub_orphan")
    );
}

/// Review L3: when the server's record is stale (Paddle already ended the
/// subscription), cancelling and deleting still work.
#[test]
fn cancel_and_delete_work_when_the_local_state_is_stale() {
    let lab = Lab::hosted("hosted-l3", |_| {});
    let (mut d, session) = hosted_household(&lab, "Ana", "ana@example.org");
    pay(&lab, &mut d, &session, "sub_gone_1");
    assert_eq!(d.client.hosting_plan(&d.store).unwrap().state, "active");
    // The payment service refuses to cancel (it already ended): the server
    // asks it, and takes its word.
    d.client.cancel_plan(URL, &session).unwrap();
    assert_eq!(d.client.hosting_plan(&d.store).unwrap().state, "read_only");
    d.client
        .delete_account(URL, &session, "ana@example.org")
        .unwrap();
    assert!(d.client.account(URL, &session).is_err());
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
    // The server's own words are kept for logs, never shown (review SY-7).
    assert!(
        matches!(&e, housewright_sync::SyncError::Server { message, .. } if message.contains("without task titles"))
    );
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
        c.caps.texts = 2;
        c.caps.labels = 1;
    });
    let (mut d, session) = hosted_household(&lab, "Ana", "ana@example.org");
    d.sync();
    // Review H2: no texts or AI label reading in the trial.
    for extra in ["text_reminders", "ai_labels"] {
        let e = d.client.extra_on(&d.store, extra, 1).unwrap_err();
        assert_eq!(e.code(), "paid_plan_needed", "{extra}");
    }
    pay(&lab, &mut d, &session, "sub_caps");
    d.client.extra_on(&d.store, "text_reminders", 1).unwrap();
    d.client.extra_on(&d.store, "email_reminders", 1).unwrap();
    d.client.extra_on(&d.store, "ai_labels", 1).unwrap();
    // Only US numbers: not abroad, not the Caribbean, not Canada.
    let sms = |n: &str| NewDestination {
        channel: "sms".into(),
        address: Some(n.into()),
        push: None,
        include_title: true,
    };
    for n in [
        "+447700900123",
        "+18765550123",
        "+18095550123",
        "+12845550123",
        "+14165550123",
        "+19005550123",
    ] {
        assert!(d.client.add_destination(&d.store, &sms(n)).is_err(), "{n}");
    }
    assert!(
        lab.outbox().items().iter().all(|i| i.kind != "sms"),
        "no code went out"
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

    // A top-up from this server's own checkout.
    let ltxn = checkout_ref(&lab, &mut d, &session, "labels");
    let topup = json!({"event_id": "evt_t1", "event_type": "transaction.completed",
        "data": {"id": ltxn, "items": [{"price": {"id": "pri_test_labels"}, "quantity": 1}]}});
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

/// Review H2: a service-wide daily ceiling on texts and AI calls; past it
/// the extras fall back calmly, whatever households have left.
#[test]
fn the_service_wide_daily_ceiling_falls_back_calmly() {
    let lab = Lab::hosted("hosted-ceiling", |c| {
        c.limits.daily_texts = 1;
        c.limits.daily_labels = 1;
    });
    let (mut d, session) = hosted_household(&lab, "Ana", "ana@example.org");
    d.sync();
    pay(&lab, &mut d, &session, "sub_ceiling");
    d.client.extra_on(&d.store, "text_reminders", 1).unwrap();
    d.client.extra_on(&d.store, "ai_labels", 1).unwrap();
    let sms = |n: &str| NewDestination {
        channel: "sms".into(),
        address: Some(n.into()),
        push: None,
        include_title: false,
    };
    d.client
        .add_destination(&d.store, &sms("+12155550123"))
        .unwrap();
    let e = d
        .client
        .add_destination(&d.store, &sms("+12155550124"))
        .unwrap_err();
    assert_eq!(e.code(), "texts_used_up");
    let photo = vec![0xFFu8, 0xD8, 0xFF, 0xE0, 1];
    d.client.read_label(&d.store, "image/jpeg", &photo).unwrap();
    let e = d
        .client
        .read_label(&d.store, "image/jpeg", &photo)
        .unwrap_err();
    assert_eq!(e.code(), "labels_busy");
    assert!(e.plain().contains("type the details"));
    // The next day it is open again.
    lab.clock.advance(DAY);
    d.client.read_label(&d.store, "image/jpeg", &photo).unwrap();
}

/// Review M3: codes are limited per recipient and per household, with
/// counts that survive removing and adding again.
#[test]
fn codes_to_one_address_are_limited_even_after_remove_and_re_add() {
    let lab = Lab::hosted("hosted-m3", |_| {});
    let (mut d, _) = hosted_household(&lab, "Ana", "ana@example.org");
    d.sync();
    d.client.extra_on(&d.store, "email_reminders", 1).unwrap();
    let to = |a: &str| NewDestination {
        channel: "email".into(),
        address: Some(a.into()),
        push: None,
        include_title: false,
    };
    for _ in 0..3 {
        let x = d
            .client
            .add_destination(&d.store, &to("stranger@victim.example"))
            .unwrap();
        d.client.remove_destination(&d.store, &x.id).unwrap();
    }
    let e = d
        .client
        .add_destination(&d.store, &to("stranger@victim.example"))
        .unwrap_err();
    assert_eq!(e.code(), "rate_limited");
    assert_eq!(emails_to(&lab, "stranger@victim.example").len(), 3);
    // Per household: 10 adds a day in all, removed ones included.
    for i in 0..7 {
        lab.clock.advance(60_000); // the per-address request limit refills
        let x = d
            .client
            .add_destination(&d.store, &to(&format!("a{i}@example.org")))
            .unwrap();
        d.client.remove_destination(&d.store, &x.id).unwrap();
    }
    let e = d
        .client
        .add_destination(&d.store, &to("another@example.org"))
        .unwrap_err();
    assert_eq!(e.code(), "rate_limited");
    lab.clock.advance(DAY);
    assert!(
        d.client
            .add_destination(&d.store, &to("another@example.org"))
            .is_ok()
    );
}

#[test]
fn deleting_the_account_removes_it_all_and_cancels_billing() {
    let lab = Lab::hosted("hosted-delete", |_| {});
    let (mut d, session) = hosted_household(&lab, "Ana", "ana@example.org");
    d.attach_photo(&[9u8; 5000]);
    d.sync();
    pay(&lab, &mut d, &session, "sub_1");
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
    let c = d.client.check_link_page(URL, 0).unwrap();
    assert_eq!(c.release, housewright_crypto::page::PAGE_RELEASE);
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

/// Review M4: "This was not me" kills the link, and three wrong numbers do.
#[test]
fn a_sign_in_can_be_refused_from_the_e_mail() {
    let lab = Lab::hosted("hosted-m4", |_| {});
    let mut d = lab.device("A");
    let s = d.client.signin_start(URL, "pat@example.org").unwrap();
    let t = link_token(&lab, "pat@example.org");
    assert_eq!(
        post(&lab, "/v1/account/signin/cancel", json!({"token": t})).status,
        200
    );
    let r = post(
        &lab,
        "/v1/account/signin/confirm",
        json!({"token": t, "match_number": s.match_number}),
    );
    assert_eq!(r.status, 404);
    assert_eq!(
        d.client
            .signin_poll(URL, &s.signin, &s.poll_secret, None)
            .unwrap()
            .state,
        "expired"
    );
    // Guessing the number: three tries, then the link is dead.
    let s = d.client.signin_start(URL, "pat@example.org").unwrap();
    let t = link_token(&lab, "pat@example.org");
    let wrong = if s.match_number == "0000" {
        "1111"
    } else {
        "0000"
    };
    for _ in 0..3 {
        assert_ne!(
            post(
                &lab,
                "/v1/account/signin/confirm",
                json!({"token": t, "match_number": wrong})
            )
            .status,
            200
        );
    }
    let r = post(
        &lab,
        "/v1/account/signin/confirm",
        json!({"token": t, "match_number": s.match_number}),
    );
    assert_eq!(r.status, 404);
}

/// Review M5: junk from many addresses cannot lock everyone out; a
/// mailbox is limited by links still waiting, so using one frees it.
#[test]
fn many_addresses_cannot_lock_everyone_out_of_signing_in() {
    let lab = Lab::hosted("hosted-m5", |_| {});
    lab.behind_proxy.store(true, Ordering::SeqCst);
    lab.restart();
    for i in 0..60 {
        for _ in 0..5 {
            let ip = format!("198.51.100.{i}");
            raw(
                &lab,
                "POST",
                "/v1/account/signin",
                &[("x-forwarded-for", &ip)],
                json!({"email": format!("junk{i}@example.org")})
                    .to_string()
                    .as_bytes(),
            );
        }
    }
    let r = raw(
        &lab,
        "POST",
        "/v1/account/signin",
        &[("x-forwarded-for", "203.0.113.7")],
        json!({"email": "real@example.org"}).to_string().as_bytes(),
    );
    assert_eq!(r.status, 200, "a new customer still gets in");
}

/// Review pass 2, P2: attackers from several addresses keep starting
/// sign-ins for a victim's mailbox; the victim still gets a working link.
#[test]
fn attackers_cannot_keep_a_person_from_getting_a_working_link() {
    let lab = Lab::hosted("hosted-p2", |_| {});
    lab.behind_proxy.store(true, Ordering::SeqCst);
    lab.restart();
    let victim = "victim@example.org";
    let start = |ip: &str| {
        raw(
            &lab,
            "POST",
            "/v1/account/signin",
            &[("x-forwarded-for", ip)],
            json!({"email": victim}).to_string().as_bytes(),
        )
    };
    let attack = |lab: &Lab| {
        for i in 0..6 {
            let ip = format!("198.51.100.{i}");
            let _ = raw(
                lab,
                "POST",
                "/v1/account/signin",
                &[("x-forwarded-for", &ip)],
                json!({"email": victim}).to_string().as_bytes(),
            );
        }
    };
    // Two hours of attackers re-filling every slot they can, once a minute.
    for _ in 0..120 {
        attack(&lab);
        lab.clock.advance(60_000);
    }
    // The victim, from their own address, asks for a link.
    let r = start("203.0.113.7");
    assert_eq!(r.status, 200);
    let s: SigninStarted = serde_json::from_slice(&r.body).unwrap();
    let t = link_token(&lab, victim);
    // The attackers carry on; the victim's link stays alive.
    for _ in 0..10 {
        attack(&lab);
        lab.clock.advance(30_000);
    }
    let r = post(
        &lab,
        "/v1/account/signin/confirm",
        json!({"token": t, "match_number": s.match_number}),
    );
    assert_eq!(r.status, 200, "the victim's link still works");
    let mut d = lab.device("V");
    let st = d
        .client
        .signin_poll(URL, &s.signin, &s.poll_secret, None)
        .unwrap();
    assert!(st.session.is_some());
    // And the mailbox got a bounded number of e-mails: at most four an hour
    // per attacking source (six sources) plus the victim's own.
    let mails = emails_to(&lab, victim).len();
    assert!(mails <= 6 * 4 * 3 + 1, "{mails}");
}

/// Review L2 and N2: sent titles are gone after a week (even if the device
/// never comes back), and the server takes reminders only 61 days ahead.
#[test]
fn shared_reminders_follow_the_documented_retention_and_horizon() {
    let lab = Lab::hosted("hosted-l2", |_| {});
    let (mut d, _) = hosted_household(&lab, "Ana", "ana@example.org");
    d.sync();
    d.client.extra_on(&d.store, "email_reminders", 1).unwrap();
    let dest = d
        .client
        .add_destination(
            &d.store,
            &NewDestination {
                channel: "email".into(),
                address: Some("ana@example.org".into()),
                push: None,
                include_title: true,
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
    d.client.verify_destination(&d.store, &dest.id, &c).unwrap();
    let now = lab.clock.now_ms();
    let far = ReminderSchedule {
        reminders: vec![SharedReminder {
            due_ms: now + 62 * DAY,
            title: None,
        }],
    };
    assert!(
        d.client.put_reminders(&d.store, &dest.id, &far).is_err(),
        "beyond the 60 days disclosed"
    );
    let soon = ReminderSchedule {
        reminders: vec![SharedReminder {
            due_ms: now + 1000,
            title: Some("Check the sump pump".into()),
        }],
    };
    d.client.put_reminders(&d.store, &dest.id, &soon).unwrap();
    lab.clock.advance(2000);
    lab.tick();
    let n = |lab: &Lab| -> i64 {
        accounts_db(lab)
            .query_row("SELECT COUNT(*) FROM reminders", [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!(n(&lab), 1, "kept a week after sending");
    lab.clock.advance(8 * DAY);
    lab.tick();
    assert_eq!(n(&lab), 0, "then gone, without the device coming back");
    let all = std::fs::read(lab.dir.join("accounts.db")).unwrap();
    assert!(!all.windows(14).any(|w| w == b"Check the sump"));
}

/// Review M1: push endpoints are parsed, and tricks are refused.
#[test]
fn push_endpoints_cannot_smuggle_another_host() {
    use p256::elliptic_curve::sec1::ToSec1Point as _;
    let lab = Lab::hosted("hosted-m1", |_| {});
    let (mut d, _) = hosted_household(&lab, "Ana", "ana@example.org");
    d.sync();
    d.client.extra_on(&d.store, "push_reminders", 1).unwrap();
    let ua = p256::SecretKey::from_slice(&[3u8; 32]).unwrap();
    let p256dh = housewright_crypto::encoding::b64(ua.public_key().to_sec1_point(false).as_bytes());
    let auth = housewright_crypto::encoding::b64(&[5u8; 16]);
    for bad in [
        "https://evil.example?.notify.windows.com/x",
        "https://169.254.169.254#.notify.windows.com",
        "https://fcm.googleapis.com@evil.example/x",
        "https://127.0.0.1/x",
    ] {
        let r = d.client.add_destination(
            &d.store,
            &NewDestination {
                channel: "push".into(),
                address: None,
                push: Some(PushSubscription {
                    endpoint: bad.into(),
                    p256dh: p256dh.clone(),
                    auth: auth.clone(),
                }),
                include_title: false,
            },
        );
        assert!(r.is_err(), "{bad}");
    }
}

/// Review N1: the test checkout page exists only in test mode.
#[test]
fn the_test_checkout_page_is_only_for_the_test_provider() {
    let lab = Lab::hosted("hosted-n1", |_| {});
    assert_eq!(raw(&lab, "GET", "/a/test-checkout", &[], b"").status, 200);
    let real = Lab::hosted("hosted-n1-real", |c| {
        c.providers.billing = "paddle".into();
        let dir = std::env::temp_dir().join(format!("hw-n1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("k"), "not-a-real-key").unwrap();
        c.paddle.api_key_file = Some(dir.join("k"));
    });
    assert_eq!(raw(&real, "GET", "/a/test-checkout", &[], b"").status, 404);
}

/// Review pass 2, P1: a household whose server copy was deleted after a
/// lapse can pay again; it gets a fresh, empty space, and the payment is
/// never cancelled (the reviewer's probe q3).
#[test]
fn a_deleted_household_can_pay_again_and_start_fresh() {
    let lab = Lab::hosted("hosted-p1", |_| {});
    let (mut d, session) = hosted_household(&lab, "Ana", "ana@example.org");
    d.sync();
    for _ in 0..95 {
        lab.clock.advance(DAY);
        lab.tick();
    }
    // (90-day sessions have ended too: sign in again.)
    let session = {
        let _ = session;
        sign_in(&lab, &mut d, "ana@example.org")
    };
    assert_eq!(
        d.client.account(URL, &session).unwrap().plan.state,
        "deleted"
    );
    pay(&lab, &mut d, &session, "sub_return");
    assert!(
        !lab.outbox()
            .items()
            .iter()
            .any(|i| i.subject == "cancel" && i.to == "sub_return"),
        "the new payment is kept"
    );
    let v = d.client.account(URL, &session).unwrap();
    assert_eq!(v.plan.state, "active");
    assert!(!v.household_ready, "a fresh space, not yet made");
    // A device makes the new, empty space with a new claim.
    let claim = d.client.household_claim(URL, &session).unwrap();
    let mut fresh = lab.device("A2");
    fresh.init("Ana");
    fresh
        .client
        .setup(&mut fresh.store, URL, "phone", Some(&claim))
        .unwrap();
    fresh.sync();
    assert_eq!(
        fresh.client.hosting_plan(&fresh.store).unwrap().state,
        "active"
    );
}

/// Review pass 2, P3: one household cannot lock an address out for
/// others; refused codes give their counters back; trials have their own,
/// smaller share of the service's code e-mails.
#[test]
fn code_limits_are_per_household_and_trials_have_their_own_share() {
    let lab = Lab::hosted("hosted-p3", |c| {
        c.limits.daily_code_mail_trial = 4;
    });
    let to = |a: &str| NewDestination {
        channel: "email".into(),
        address: Some(a.into()),
        push: None,
        include_title: false,
    };
    let (mut eve, _) = hosted_household(&lab, "Eve", "eve@example.org");
    eve.sync();
    eve.client
        .extra_on(&eve.store, "email_reminders", 1)
        .unwrap();
    for _ in 0..3 {
        let x = eve
            .client
            .add_destination(&eve.store, &to("ana@example.org"))
            .unwrap();
        eve.client.remove_destination(&eve.store, &x.id).unwrap();
    }
    assert_eq!(
        eve.client
            .add_destination(&eve.store, &to("ana@example.org"))
            .unwrap_err()
            .code(),
        "rate_limited"
    );
    // Ana's own household can still add her address.
    let (mut ana, ana_session) = hosted_household(&lab, "Ana", "ana@example.org");
    ana.sync();
    pay(&lab, &mut ana, &ana_session, "sub_ana");
    ana.client
        .extra_on(&ana.store, "email_reminders", 1)
        .unwrap();
    assert!(
        ana.client
            .add_destination(&ana.store, &to("ana@example.org"))
            .is_ok()
    );
    // Eve's trial has used 3 of the trials' 4 code e-mails today: one more,
    // then trials are refused, and the refusal takes nothing.
    assert!(
        eve.client
            .add_destination(&eve.store, &to("x1@example.org"))
            .is_ok()
    );
    let before: i64 = accounts_db(&lab)
        .query_row(
            "SELECT COALESCE(SUM(count), 0) FROM counters WHERE key LIKE 'rcpt%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let e = eve
        .client
        .add_destination(&eve.store, &to("x2@example.org"))
        .unwrap_err();
    assert_eq!(e.code(), "busy");
    let after: i64 = accounts_db(&lab)
        .query_row(
            "SELECT COALESCE(SUM(count), 0) FROM counters WHERE key LIKE 'rcpt%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(before, after, "counters given back");
    // A paid household is not held up by the trials' share.
    assert!(
        ana.client
            .add_destination(&ana.store, &to("ana+2@example.org"))
            .is_ok()
    );
}

/// Review pass 3, Q1 (the reviewer's probe q4b): 2,000 IPv6 /64s from one
/// /48, five starts each, against one mailbox. The mail stays bounded (the
/// /48 counts as one network, and the mailbox has its own hourly total),
/// and the person's own link still works.
#[test]
fn a_network_of_sources_cannot_flood_a_mailbox() {
    let lab = Lab::hosted("hosted-q1", |_| {});
    lab.behind_proxy.store(true, Ordering::SeqCst);
    lab.restart();
    let victim = "victim@example.org";
    let r = raw(
        &lab,
        "POST",
        "/v1/account/signin",
        &[("x-forwarded-for", "203.0.113.7")],
        json!({"email": victim}).to_string().as_bytes(),
    );
    assert_eq!(r.status, 200);
    let s: SigninStarted = serde_json::from_slice(&r.body).unwrap();
    let t = link_token(&lab, victim);
    let flood = |lab: &Lab, from: u32, to: u32| {
        for n in from..to {
            let ip = format!("2001:db8:1:{:x}::1", n + 1);
            for _ in 0..5 {
                let r = raw(
                    lab,
                    "POST",
                    "/v1/account/signin",
                    &[("x-forwarded-for", &ip)],
                    json!({"email": victim}).to_string().as_bytes(),
                );
                assert_eq!(r.status, 200, "answered the same as always");
            }
            if n % 40 == 39 {
                lab.clock.advance(60_000);
            }
        }
    };
    // Ten minutes of flood: the person's own link, from before, still works.
    flood(&lab, 0, 400);
    let r = post(
        &lab,
        "/v1/account/signin/confirm",
        json!({"token": t, "match_number": s.match_number}),
    );
    assert_eq!(r.status, 200);
    let mut d = lab.device("V");
    assert!(
        d.client
            .signin_poll(URL, &s.signin, &s.poll_secret, None)
            .unwrap()
            .session
            .is_some()
    );
    // The rest of the 2,000 sources: the mailbox gets at most 10 in the hour.
    flood(&lab, 400, 2000);
    let mails = emails_to(&lab, victim).len();
    assert!(mails <= 10, "{mails} e-mails in under an hour");
    // Once the hour turns, the person gets a fresh link again.
    lab.clock.advance(3_600_000);
    let r = raw(
        &lab,
        "POST",
        "/v1/account/signin",
        &[("x-forwarded-for", "203.0.113.7")],
        json!({"email": victim}).to_string().as_bytes(),
    );
    let s2: SigninStarted = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(emails_to(&lab, victim).len(), mails + 1);
    let t2 = link_token(&lab, victim);
    assert_eq!(
        post(
            &lab,
            "/v1/account/signin/confirm",
            json!({"token": t2, "match_number": s2.match_number})
        )
        .status,
        200
    );
    // And over a day, at most 30.
    for h in 0..30u32 {
        lab.clock.advance(3_600_000);
        for n in 0..20u32 {
            let ip = format!("2001:db8:{:x}:{:x}::1", h + 2, n + 1);
            let _ = raw(
                &lab,
                "POST",
                "/v1/account/signin",
                &[("x-forwarded-for", &ip)],
                json!({"email": victim}).to_string().as_bytes(),
            );
        }
    }
    let mails = emails_to(&lab, victim).len();
    assert!(
        mails <= 30 + 30,
        "{mails}: at most 30 a UTC day (the run spans two)"
    );
}

/// Review pass 3, Q3: other households cannot use up the codes for the
/// paying account's own sign-in address.
#[test]
fn the_accounts_own_address_cannot_be_used_up_by_others() {
    let lab = Lab::hosted("hosted-q3", |_| {});
    let to = |a: &str| NewDestination {
        channel: "email".into(),
        address: Some(a.into()),
        push: None,
        include_title: false,
    };
    for i in 0..4 {
        let (mut e, _) = hosted_household(&lab, &format!("E{i}"), &format!("e{i}@example.org"));
        e.sync();
        e.client.extra_on(&e.store, "email_reminders", 1).unwrap();
        for _ in 0..3 {
            if let Ok(x) = e.client.add_destination(&e.store, &to("ana@example.org")) {
                e.client.remove_destination(&e.store, &x.id).unwrap();
            }
            lab.clock.advance(60_000);
        }
    }
    // A stranger's address is used up for today (accepted, documented)...
    let (mut f, _) = hosted_household(&lab, "F", "f@example.org");
    f.sync();
    f.client.extra_on(&f.store, "email_reminders", 1).unwrap();
    assert_eq!(
        f.client
            .add_destination(&f.store, &to("ana@example.org"))
            .unwrap_err()
            .code(),
        "rate_limited"
    );
    // ...but Ana, whose sign-in address it is, can still add it.
    let (mut ana, _) = hosted_household(&lab, "Ana", "ana@example.org");
    ana.sync();
    ana.client
        .extra_on(&ana.store, "email_reminders", 1)
        .unwrap();
    assert!(
        ana.client
            .add_destination(&ana.store, &to("ana@example.org"))
            .is_ok()
    );
}
