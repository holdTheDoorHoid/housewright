//! Regression tests for the 2026-11-29 server review (SV-1, SV-2, SV-4,
//! SV-6, SV-7, SV-8), driven in process like the other server tests.
//! The tests that need real sockets and timeouts (SV-3) are in
//! `server_hardening_net.rs`.

mod common;

use std::time::{Duration, Instant};

use common::*;
use housewright_core::model::*;
use housewright_core::store::WallClock;
use housewright_crypto::batch::{batch_hash, new_batch_id, seal_batch};
use housewright_crypto::encoding::unb64;
use housewright_crypto::wire::PushOps;
use housewright_crypto::{DeviceSecret, KeyChain, SpaceId};
use housewright_sync::{HttpRequest, HttpResponse, Invitee};

fn secret(d: &Device) -> DeviceSecret {
    DeviceSecret::from_bytes(&unb64(&d.store.sync_get("device_secret").unwrap().unwrap()).unwrap())
        .unwrap()
}
fn chain(d: &Device) -> KeyChain {
    KeyChain::from_bytes(&unb64(&d.store.sync_get("chain").unwrap().unwrap()).unwrap()).unwrap()
}
fn space(d: &Device) -> SpaceId {
    let c: serde_json::Value =
        serde_json::from_str(&d.store.sync_get("config").unwrap().unwrap()).unwrap();
    c["space"].as_str().unwrap().parse().unwrap()
}

fn request(
    lab: &Lab,
    method: &str,
    path: &str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
) -> HttpResponse {
    send_to(
        &lab.rt,
        &lab.app.lock().unwrap().clone(),
        HttpRequest {
            method: method.into(),
            url: format!("{URL}{path}"),
            headers,
            body,
        },
    )
    .unwrap()
}

fn signed(lab: &Lab, s: &DeviceSecret, method: &str, path: &str, body: Vec<u8>) -> HttpResponse {
    let auth =
        housewright_crypto::request::sign_request(s, method, path, lab.clock.now_ms(), &body)
            .unwrap();
    let headers = auth
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect();
    request(lab, method, path, headers, body)
}

fn code(r: &HttpResponse) -> String {
    let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
    v["error"]["code"].as_str().unwrap_or("").to_string()
}

fn header<'a>(r: &'a HttpResponse, name: &str) -> Option<&'a str> {
    r.headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// `n` chained batches from `d`, following what it has already sent.
fn batches(lab: &Lab, d: &Device, n: usize) -> PushOps {
    let s = secret(d);
    let ch = chain(d);
    let sp = space(d);
    let first: u64 =
        serde_json::from_str(&d.store.sync_get("next_device_seq").unwrap().unwrap()).unwrap();
    let mut head: String =
        serde_json::from_str(&d.store.sync_get("own_head").unwrap().unwrap()).unwrap();
    let mut out = Vec::new();
    for seq in first..first + n as u64 {
        let b = seal_batch(
            &s,
            &ch,
            sp,
            new_batch_id().unwrap(),
            seq,
            &head,
            lab.clock.now_ms(),
            br#"{"ops":[]}"#,
        )
        .unwrap();
        head = batch_hash(&b).unwrap();
        out.push(b);
    }
    PushOps { batches: out }
}

/// Fill a household with `mb` megabytes of stored batches (as another
/// device would have, over months), straight into the server's database.
fn seed(lab: &Lab, sp: SpaceId, mb: usize) {
    let mut db = lab.server_db();
    let tx = db.transaction().unwrap();
    let data = "x".repeat(1024 * 1024);
    for i in 0..mb {
        tx.execute(
            "INSERT INTO batches (space, seq, batch_id, device, device_seq, received_ms, data)
             VALUES (?1, ?2, ?3, 'seed', ?4, 0, ?5)",
            rusqlite::params![
                sp.to_string(),
                1_000_000 + i as i64,
                format!("seed-{i}"),
                i as i64 + 1,
                data
            ],
        )
        .unwrap();
    }
    tx.commit().unwrap();
}

fn counted(lab: &Lab, sp: SpaceId) -> (i64, i64) {
    let db = lab.server_db();
    let kept: i64 = db
        .query_row(
            "SELECT COALESCE((SELECT bytes FROM space_usage WHERE space = ?1), 0)",
            [sp.to_string()],
            |r| r.get(0),
        )
        .unwrap();
    let real: i64 = db
        .query_row(
            "SELECT (SELECT COALESCE(SUM(octet_length(data)), 0) FROM batches WHERE space = ?1)
                  + (SELECT COALESCE(SUM(size), 0) FROM blob_copies WHERE space = ?1)",
            [sp.to_string()],
            |r| r.get(0),
        )
        .unwrap();
    (kept, real)
}

/// SV-1: a push's quota check reads a running total, not every batch the
/// household stores, once per batch, under the global lock.
#[test]
fn sv1_a_push_into_a_full_household_does_not_scan_it_per_batch() {
    let lab = Lab::new("sv1-scan");
    let mut a = lab.device("Ana");
    a.init("Ana");
    a.setup();
    a.room(1, "Kitchen");
    a.sync();
    let sp = space(&a);
    seed(&lab, sp, 150);
    let body = serde_json::to_vec(&batches(&lab, &a, 64)).unwrap();
    let started = Instant::now();
    let r = signed(&lab, &secret(&a), "POST", &format!("/v1/s/{sp}/ops"), body);
    let took = started.elapsed();
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    // Before: 64 scans of 150 MB of text, 25 s on the test machine; now
    // well under a second (5 s allows for a loaded machine running other
    // tests at once).
    assert!(took < Duration::from_secs(5), "push took {took:?}");
    let (kept, real) = counted(&lab, sp);
    assert_eq!(kept, real, "the running total matches what is stored");
    assert!(kept > 150 * 1024 * 1024);
}

/// SV-1: one push may carry at most 64 batches (the client sends one).
#[test]
fn sv1_a_push_is_capped() {
    let lab = Lab::new("sv1-cap");
    let mut a = lab.device("Ana");
    a.init("Ana");
    a.setup();
    a.sync();
    let sp = space(&a);
    let body = serde_json::to_vec(&batches(&lab, &a, 65)).unwrap();
    let r = signed(&lab, &secret(&a), "POST", &format!("/v1/s/{sp}/ops"), body);
    assert_eq!(r.status, 413);
    assert_eq!(code(&r), "too_many_batches");
    // An honest device still syncs.
    a.room(2, "Hall");
    a.sync();
}

/// SV-1: the running total stays right through files replaced, batches
/// removed by hand, and an upgrade from a database without it.
#[test]
fn sv1_the_running_total_survives_every_path_and_the_upgrade() {
    let lab = Lab::new("sv1-total");
    let mut a = lab.device("Ana");
    a.init("Ana");
    a.setup();
    a.room(1, "Kitchen");
    a.attach_photo(&[7u8; 50_000]);
    a.sync();
    let sp = space(&a);
    let (kept, real) = counted(&lab, sp);
    assert_eq!(kept, real);
    assert!(kept > 50_000);
    // Rows changed and deleted outside the handlers (an operator, or
    // hosting's own code) are counted too.
    {
        let db = lab.server_db();
        db.execute(
            "UPDATE blob_copies SET size = size + 10 WHERE space = ?1",
            [sp.to_string()],
        )
        .unwrap();
        db.execute(
            "DELETE FROM batches WHERE space = ?1 AND seq = (SELECT MIN(seq) FROM batches WHERE space = ?1)",
            [sp.to_string()],
        )
        .unwrap();
    }
    let (kept, real) = counted(&lab, sp);
    assert_eq!(kept, real);
    // A database from before the running total: counted once at start.
    {
        let db = lab.server_db();
        db.execute_batch(
            "DROP TRIGGER space_usage_batch_add; DROP TRIGGER space_usage_batch_del;
             DROP TRIGGER space_usage_batch_upd; DROP TRIGGER space_usage_copy_add;
             DROP TRIGGER space_usage_copy_del; DROP TRIGGER space_usage_copy_upd;
             DROP TRIGGER space_usage_space_del; DROP TABLE space_usage;",
        )
        .unwrap();
    }
    lab.restart();
    let (kept2, real2) = counted(&lab, sp);
    assert_eq!((kept2, real2), (kept, real));
    a.room(2, "Hall");
    a.sync();
    let (kept, real) = counted(&lab, sp);
    assert_eq!(kept, real);
}

/// SV-2: on hosting, a create with a made-up claim does no signature work
/// and stores no nonce; past the address's budget it is refused before
/// its body is read.
#[test]
fn sv2_made_up_claims_store_nothing() {
    let lab = Lab::hosted("sv2", |_| {});
    let mut refused = 0;
    let mut limited = 0;
    for i in 0..40 {
        let mut d = lab.device(&format!("Eve{i}"));
        d.init("Eve");
        let e = d
            .client
            .setup(&mut d.store, URL, "phone", Some("not-a-real-claim"))
            .unwrap_err();
        match e.code() {
            "signup_code" => refused += 1,
            "rate_limited" => limited += 1,
            other => panic!("unexpected {other}: {e:?}"),
        }
    }
    assert_eq!(refused, 5, "the address's budget for wrong claims");
    assert_eq!(limited, 35);
    let nonces: i64 = lab
        .server_db()
        .query_row("SELECT COUNT(*) FROM nonces", [], |r| r.get(0))
        .unwrap();
    assert!(nonces <= 5, "{nonces} nonces stored for made-up claims");
}

/// SV-4: junk from many addresses cannot use up pairing or recovery for
/// everyone (as D-189 did for links).
#[test]
fn sv4_junk_cannot_block_pairing_or_recovery() {
    let lab = Lab::new("sv4");
    lab.behind_proxy
        .store(true, std::sync::atomic::Ordering::SeqCst);
    lab.restart();
    let mut a = lab.device("Ana");
    a.init("Ana");
    let key = a.setup();
    a.room(1, "Kitchen");
    a.sync();
    let junk = |i: usize| {
        vec![(
            "x-forwarded-for".to_string(),
            format!("10.9.{}.{}", i / 250, i % 250),
        )]
    };
    let mut limited = 0;
    for i in 0..600 {
        let r = request(&lab, "GET", "/v1/invitations/0000000000", junk(i), vec![]);
        assert!(r.status == 404 || r.status == 429, "{}", r.status);
        let r = request(
            &lab,
            "POST",
            "/v1/invitations/0000000000/join",
            junk(i),
            b"{}".to_vec(),
        );
        assert!(r.status == 404 || r.status == 429, "{}", r.status);
        let r = request(&lab, "GET", "/v1/recovery", junk(i), vec![]);
        assert!(r.status == 401 || r.status == 429, "{}", r.status);
        if r.status == 429 {
            limited += 1;
        }
    }
    assert!(limited > 100, "junk is still limited ({limited})");
    // A real pairing and a real restore, from the in-process address.
    let mut b = lab.device("Ben");
    pair(
        &mut a,
        &mut b,
        Invitee::NewPerson {
            name: "Ben".into(),
            role: Role::Member,
        },
    );
    let mut fresh = lab.device("Fresh");
    fresh
        .client
        .restore(&mut fresh.store, &mut fresh.blobs, URL, &key, "New phone")
        .unwrap();
    assert_eq!(fresh.room_name(1).as_deref(), Some("Kitchen"));
}

/// SV-6: every answer says nosniff and cannot be framed; only pages keep
/// their own policy.
#[test]
fn sv6_every_answer_carries_nosniff() {
    let lab = Lab::new("sv6");
    let mut a = lab.device("Ana");
    a.init("Ana");
    a.setup();
    a.attach_photo(&[1u8; 2_000]);
    a.sync();
    let sp = space(&a);
    let name: String = lab
        .server_db()
        .query_row("SELECT name FROM blob_copies LIMIT 1", [], |r| r.get(0))
        .unwrap();
    let s = secret(&a);
    let answers = [
        request(&lab, "GET", "/v1/health", vec![], vec![]),
        request(&lab, "GET", "/no/such/route", vec![], vec![]),
        request(&lab, "GET", &format!("/v1/s/{sp}/keys"), vec![], vec![]),
        signed(&lab, &s, "GET", &format!("/v1/s/{sp}/blobs/{name}"), vec![]),
        signed(&lab, &s, "GET", &format!("/v1/s/{sp}/devices"), vec![]),
        request(&lab, "GET", "/v1/invitations/0000000000", vec![], vec![]),
    ];
    for r in &answers {
        assert_eq!(
            header(r, "x-content-type-options"),
            Some("nosniff"),
            "{}",
            r.status
        );
        assert_eq!(header(r, "x-frame-options"), Some("DENY"));
        assert!(
            header(r, "content-security-policy").is_some_and(|c| c.contains("default-src 'none'")),
            "{:?}",
            header(r, "content-security-policy")
        );
    }
    assert_eq!(answers[3].status, 200, "the file itself");
    let page = request(&lab, "GET", "/l/", vec![], vec![]);
    assert_eq!(header(&page, "x-content-type-options"), Some("nosniff"));
    assert_eq!(
        header(&page, "content-security-policy"),
        Some(housewright_server::links::CSP),
        "the page keeps its own policy"
    );
}

/// SV-7: with open registration, a web page from any origin cannot add a
/// household; household routes stay open to every origin (the web app).
#[test]
fn sv7_open_registration_refuses_other_origins() {
    let lab = Lab::new("sv7"); // the test server has open registration
    let preflight = |path: &str, origin: &str| {
        request(
            &lab,
            "OPTIONS",
            path,
            vec![
                ("origin".into(), origin.into()),
                ("access-control-request-method".into(), "POST".into()),
                (
                    "access-control-request-headers".into(),
                    "hw-device,content-type".into(),
                ),
            ],
            vec![],
        )
    };
    let r = preflight("/v1/spaces", "https://evil.example");
    assert!(
        header(&r, "access-control-allow-origin").is_none(),
        "{:?}",
        r.headers
    );
    let r = preflight("/v1/s/aaaa/ops", "https://app.example");
    assert!(header(&r, "access-control-allow-origin").is_some());
    // With a registration token, any origin (it needs the secret anyway).
    let dir = lab.dir.join("with-token");
    let mut cfg = housewright_server::Config::new(&dir);
    cfg.registration_token = Some("t".into());
    cfg.recalls.enabled = false;
    let app = housewright_server::router(housewright_server::AppState::open(cfg).unwrap());
    let r = send_to(
        &lab.rt,
        &app,
        HttpRequest {
            method: "OPTIONS".into(),
            url: format!("{URL}/v1/spaces"),
            headers: vec![
                ("origin".into(), "https://app.example".into()),
                ("access-control-request-method".into(), "POST".into()),
            ],
            body: vec![],
        },
    )
    .unwrap();
    assert!(header(&r, "access-control-allow-origin").is_some());
    // Open registration with the web app's origin listed.
    let dir = lab.dir.join("listed");
    let mut cfg = housewright_server::Config::new(&dir);
    cfg.app_origins = vec!["https://home.example:8443".into()];
    cfg.recalls.enabled = false;
    let app = housewright_server::router(housewright_server::AppState::open(cfg).unwrap());
    for (origin, allowed) in [
        ("https://home.example:8443", true),
        ("https://evil.example", false),
    ] {
        let r = send_to(
            &lab.rt,
            &app,
            HttpRequest {
                method: "OPTIONS".into(),
                url: format!("{URL}/v1/spaces"),
                headers: vec![
                    ("origin".into(), origin.into()),
                    ("access-control-request-method".into(), "POST".into()),
                ],
                body: vec![],
            },
        )
        .unwrap();
        assert_eq!(
            header(&r, "access-control-allow-origin").is_some(),
            allowed,
            "{origin}"
        );
    }
}

/// Defence in depth: a removal marks only that household's device.
#[test]
fn a_removal_is_scoped_to_its_household() {
    // Covered by the SQL itself (`AND space = ?2`); here, that removing
    // a device still works end to end.
    let lab = Lab::new("revoke-scope");
    let mut a = lab.device("Ana");
    a.init("Ana");
    let key = a.setup();
    a.sync();
    let mut b = lab.device("Ben");
    pair(&mut a, &mut b, Invitee::MyDevice);
    let id = b
        .client
        .devices(&b.store)
        .unwrap()
        .into_iter()
        .find(|x| x.this_device)
        .unwrap()
        .id;
    a.client
        .remove_device(&mut a.store, &mut a.blobs, &id, Some(&key))
        .unwrap();
    let revoked: i64 = lab
        .server_db()
        .query_row("SELECT revoked FROM devices WHERE id = ?1", [&id], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(revoked, 1);
}

/// SV-8: one stored recall larger than a feed page cannot stall every
/// device's recall feed: it is passed over and the cursor moves on.
#[test]
fn sv8_an_oversized_recall_does_not_stall_the_feed() {
    let lab = Lab::new("sv8");
    {
        let db = lab.server_db();
        let big = format!("{{\"pad\":\"{}\"}}", "x".repeat(2 * 1024 * 1024));
        for seq in 1..=2 {
            db.execute(
                "INSERT INTO recalls (number, seq, sha, data) VALUES (?1, ?2, 'x', ?3)",
                rusqlite::params![format!("big-{seq}"), seq, big],
            )
            .unwrap();
        }
    }
    let st = lab.state.lock().unwrap().clone().unwrap();
    let page = housewright_server::recalls::page(&st, 0).unwrap();
    assert_eq!(page.cursor, 2, "the cursor moves past it");
    assert!(page.recalls.is_empty());
    assert!(!page.more);
}
