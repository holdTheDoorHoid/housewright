//! The sync server's recall feed (D-154): downloading from a fake CPSC on
//! a schedule, serving deltas by a cursor, size limits, authentication,
//! and that the server never receives anything about the household.

mod common;

use std::sync::Mutex;
use std::sync::atomic::Ordering;

use common::*;
use housewright_core::ids::*;
use housewright_core::model::*;
use housewright_core::recalls::feed::{MAX_PAGE_RECALLS, PAGE_BYTES};
use housewright_server::recalls::{Fetch, Fetched, fetch_round};
use housewright_sync::{HttpRequest, SyncError};

const FIXTURE: &str = include_str!("../../core/tests/fixtures/cpsc/recalls-2026-10.json");

/// A stand-in for the CPSC: answers every window with `body`, gives an
/// ETag, and answers 304 when it is sent back.
struct FakeCpsc {
    body: Mutex<String>,
    seen: Mutex<Vec<(String, Option<String>)>>,
    fail: std::sync::atomic::AtomicBool,
}

impl FakeCpsc {
    fn new(body: &str) -> Self {
        Self {
            body: Mutex::new(body.into()),
            seen: Mutex::new(vec![]),
            fail: Default::default(),
        }
    }
}

impl Fetch for FakeCpsc {
    fn get(&self, url: &str, etag: Option<&str>, _lm: Option<&str>) -> Result<Fetched, String> {
        self.seen
            .lock()
            .unwrap()
            .push((url.to_string(), etag.map(str::to_string)));
        if self.fail.load(Ordering::SeqCst) {
            return Err("connection refused".into());
        }
        let body = self.body.lock().unwrap().clone();
        let tag = format!("\"{}\"", body.len());
        if etag == Some(tag.as_str()) {
            return Ok(Fetched {
                status: 304,
                etag: Some(tag),
                ..Default::default()
            });
        }
        Ok(Fetched {
            status: 200,
            body: body.into_bytes(),
            etag: Some(tag),
            last_modified: None,
        })
    }
}

fn state(lab: &Lab) -> housewright_server::AppState {
    lab.state.lock().unwrap().clone().unwrap()
}

fn owner(lab: &Lab) -> Device {
    let mut a = lab.device("Ana");
    a.init("Ana");
    a.setup();
    a
}

#[test]
fn the_server_downloads_on_a_schedule_and_serves_deltas() {
    let lab = Lab::new("recall-feed");
    let cpsc = FakeCpsc::new(FIXTURE);
    let pauses = Mutex::new(vec![]);
    let sleep = |ms: u64| pauses.lock().unwrap().push(ms);
    // First round: ten years in yearly windows, oldest first, with a
    // polite pause between requests.
    let r = fetch_round(&state(&lab), &cpsc, &sleep).unwrap();
    assert!(r.requests >= 10, "{r:?}");
    assert_eq!(pauses.lock().unwrap().len(), r.requests - 1);
    assert!(pauses.lock().unwrap().iter().all(|&p| p == 1500));
    // The same seven recalls in every window are kept once.
    assert_eq!(r.changed, 7);
    let urls: Vec<String> = cpsc
        .seen
        .lock()
        .unwrap()
        .iter()
        .map(|s| s.0.clone())
        .collect();
    assert!(urls.iter().all(|u| u.starts_with(
        "https://www.saferproducts.gov/RestWebServices/Recall?format=json&RecallDateStart="
    )));

    let mut a = owner(&lab);
    let p = a.client.recall_feed(&a.store, 0).unwrap();
    assert_eq!(p.recalls.len(), 7);
    assert_eq!(p.cursor, 7);
    assert!(!p.more);
    assert!(p.fetched_ms.is_some() && p.covers_to.is_some());
    // Nothing new after the cursor.
    let p = a.client.recall_feed(&a.store, 7).unwrap();
    assert!(p.recalls.is_empty());
    assert_eq!(p.cursor, 7);

    // An hour later: only the last few weeks are asked for; one recall
    // changed at the CPSC, so the feed has exactly that one after 7.
    lab.clock.advance(60 * 60 * 1000);
    *cpsc.body.lock().unwrap() = FIXTURE.replacen("DR-HSH015", "DR-HSH015 (updated)", 1);
    cpsc.seen.lock().unwrap().clear();
    let r = fetch_round(&state(&lab), &cpsc, &sleep).unwrap();
    assert_eq!(r.requests, 1);
    assert_eq!(r.changed, 1, "{r:?}");
    let p = a.client.recall_feed(&a.store, 7).unwrap();
    assert_eq!(p.recalls.len(), 1);
    assert_eq!(p.recalls[0].number, "27054");
    assert_eq!(p.cursor, 8);

    // The same request again: sent conditionally, answered "not modified".
    let r = fetch_round(&state(&lab), &cpsc, &sleep).unwrap();
    assert_eq!(r.not_modified, 1);
    let seen = cpsc.seen.lock().unwrap();
    assert!(seen.last().unwrap().1.is_some(), "If-None-Match was sent");
    drop(seen);

    // A failure leaves what is served untouched.
    cpsc.fail.store(true, Ordering::SeqCst);
    assert!(fetch_round(&state(&lab), &cpsc, &sleep).is_err());
    assert_eq!(a.client.recall_feed(&a.store, 0).unwrap().recalls.len(), 7);
}

#[test]
fn pages_are_limited_and_a_reset_cursor_is_said_plainly() {
    let lab = Lab::new("recall-pages");
    // 2,500 recalls in one answer.
    let many: Vec<serde_json::Value> = (0..2500)
        .map(|n| {
            serde_json::json!({
                "RecallNumber": format!("9{n:04}"),
                "RecallDate": "2026-11-01T00:00:00",
                "URL": format!("https://www.cpsc.gov/Recalls/2027/r{n}"),
                "Title": format!("Acme Recalls Widget {n}"),
                "Description": "x".repeat(300),
                "Products": [{"Name": format!("Acme Widget {n}"), "Model": format!("AW-{n}"), "Type": "Widgets"}],
            })
        })
        .collect();
    let cpsc = FakeCpsc::new(&serde_json::to_string(&many).unwrap());
    let r = fetch_round(&state(&lab), &cpsc, &|_| {}).unwrap();
    assert_eq!(r.changed, 2500);
    let mut a = owner(&lab);
    let (mut cursor, mut got, mut pages) = (0, 0, 0);
    loop {
        let p = a.client.recall_feed(&a.store, cursor).unwrap();
        assert!(p.recalls.len() <= MAX_PAGE_RECALLS);
        assert!(serde_json::to_vec(&p.recalls).unwrap().len() <= PAGE_BYTES + 4096);
        got += p.recalls.len();
        cursor = p.cursor;
        pages += 1;
        if !p.more {
            break;
        }
    }
    assert_eq!(got, 2500);
    assert!(pages >= 3);
    // A cursor from before the server's list was started again.
    match a.client.recall_feed(&a.store, 999_999) {
        Err(SyncError::Server { code, .. }) => assert_eq!(code, "recall_cursor_reset"),
        other => panic!("expected a reset, got {other:?}"),
    }
}

#[test]
fn records_that_fail_the_checks_are_not_served() {
    let lab = Lab::new("recall-checks");
    let bad = r#"[
        {"RecallNumber":"1","RecallDate":"2026-11-01T00:00:00","URL":"https://evil.example/recall","Title":"x"},
        {"RecallNumber":"2","RecallDate":"2026-11-01T00:00:00","URL":"https://www.cpsc.gov/Recalls/2","Title":"ok"}
    ]"#;
    let r = fetch_round(&state(&lab), &FakeCpsc::new(bad), &|_| {}).unwrap();
    // (Every window answers the same two, so the bad one is refused each time.)
    assert_eq!(r.changed, 1);
    assert!(r.refused >= 1);
    let mut a = owner(&lab);
    let p = a.client.recall_feed(&a.store, 0).unwrap();
    assert_eq!(p.recalls.len(), 1);
    assert_eq!(p.recalls[0].number, "2");
}

#[test]
fn only_registered_devices_may_ask() {
    let lab = Lab::new("recall-auth");
    let _a = owner(&lab);
    let app = lab.app.lock().unwrap().clone();
    let r = send_to(
        &lab.rt,
        &app,
        HttpRequest {
            method: "GET".into(),
            url: format!("{URL}/v1/recalls?since=0"),
            headers: vec![],
            body: vec![],
        },
    )
    .unwrap();
    assert_eq!(r.status, 401);
    // A device of no household on this server.
    let mut stranger = lab.device("Stranger");
    stranger.init("Stranger");
    assert!(stranger.client.recall_feed(&stranger.store, 0).is_err());
}

#[test]
fn a_server_without_the_feed_says_so() {
    let lab = Lab::new("recall-off");
    lab.recalls_off.store(true, Ordering::SeqCst);
    lab.restart();
    let mut a = owner(&lab);
    match a.client.recall_feed(&a.store, 0) {
        Err(SyncError::Server { status, code, .. }) => {
            assert_eq!(status, 404);
            assert_eq!(code, "no_recall_feed");
        }
        other => panic!("expected no feed, got {other:?}"),
    }
}

#[test]
fn the_server_never_receives_what_the_household_owns() {
    let lab = Lab::new("recall-private");
    fetch_round(&state(&lab), &FakeCpsc::new(FIXTURE), &|_| {}).unwrap();
    let mut a = owner(&lab);
    let p = a.store.list::<Property>().unwrap().pop();
    let property = match p {
        Some(p) => p.id,
        None => {
            let p = Property {
                id: PropertyId::new(),
                name: "Home".into(),
                address: None,
                time_zone: "America/New_York".into(),
                climate: Default::default(),
                units: vec![],
            };
            a.store.put(&p).unwrap();
            p.id
        }
    };
    let heater = Item {
        id: ItemId::new(),
        property,
        room: None,
        parent: None,
        name: "Quokka space heater".into(),
        category: None,
        make: Some("Dreo".into()),
        model: Some("DR-HSH015-QK77".into()),
        serial: None,
        purchased: None,
        installed: None,
        warranty: None,
        location_note: None,
        template: None,
        extra_fields: vec![],
        custom: Default::default(),
        sensitivity: Default::default(),
        price: None,
        value: None,
        family: None,
        insure: None,
    };
    a.store.put(&heater).unwrap();
    a.sync();
    lab.log.lock().unwrap().clear();
    let page = a.client.recall_feed(&a.store, 0).unwrap();
    assert_eq!(page.recalls.len(), 7);
    // The request: the path with the cursor, no body, nothing else.
    let log = lab.log.lock().unwrap().clone();
    assert_eq!(log.len(), 1);
    let req = &log[0];
    assert_eq!(req.method, "GET");
    assert_eq!(req.url, format!("{URL}/v1/recalls?since=0"));
    assert!(req.body.is_empty());
    for (k, v) in &req.headers {
        for needle in ["Dreo", "DR-HSH015", "Quokka", "heater"] {
            assert!(!v.contains(needle), "header {k} carries '{needle}'");
        }
    }
    // And nothing on the server's disk names the thing.
    lab.restart();
    let bytes = lab.server_bytes();
    for needle in ["Quokka space heater", "DR-HSH015-QK77"] {
        assert!(
            !bytes.windows(needle.len()).any(|w| w == needle.as_bytes()),
            "the server's files contain '{needle}'"
        );
    }
}
