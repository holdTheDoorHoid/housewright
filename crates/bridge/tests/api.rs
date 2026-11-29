//! The bridge's local API: authentication, every path, and that nothing
//! sensitive ever comes out (D-41, D-117).

use axum::body::Body;
use axum::http::{Request, StatusCode};
use housewright_bridge::http::{Shared, router, token_matches};
use housewright_bridge::*;
use housewright_core::model::{Completion, Member, MemberKind};
use housewright_core::store::ManualClock;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;

const TOKEN: &str = "test-token-0123456789abcdefghijklmnop";
const DAY_MS: u64 = 86_400_000;

fn demo() -> (Shared, ManualClock) {
    // 2026-11-28 12:00 UTC.
    let clock = ManualClock::new(1_795_867_200_000);
    let mut b = Bridge::in_memory(Some(Box::new(clock.clone()))).unwrap();
    b.seed_demo().unwrap();
    (Shared::new(b, TOKEN), clock)
}

async fn send(
    s: &Shared,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Value,
) -> (StatusCode, Value) {
    let mut r = Request::builder().method(method).uri(path);
    if let Some(t) = token {
        r = r.header("authorization", format!("Bearer {t}"));
    }
    let req = if method == "GET" {
        r.body(Body::empty()).unwrap()
    } else {
        r.header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let res = router(s.clone()).oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let v = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, v)
}

async fn ok(s: &Shared, method: &str, path: &str, body: Value) -> Value {
    let (st, v) = send(s, method, path, Some(TOKEN), body).await;
    assert_eq!(st, StatusCode::OK, "{method} {path}: {v}");
    assert_no_secrets(&v);
    v
}

/// The demo household's sensitive values all contain SECRET.
fn assert_no_secrets(v: &Value) {
    let t = v.to_string();
    assert!(!t.contains("SECRET"), "sensitive data in a response: {t}");
}

fn task<'a>(tasks: &'a Value, title: &str) -> &'a Value {
    tasks
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["title"] == title)
        .unwrap_or_else(|| panic!("no task {title}"))
}

const ROUTES: &[(&str, &str)] = &[
    ("GET", "/api/v1/status"),
    ("GET", "/api/v1/snapshot"),
    ("GET", "/api/v1/tasks"),
    ("GET", "/api/v1/items"),
    ("GET", "/api/v1/members"),
    ("POST", "/api/v1/complete"),
    ("POST", "/api/v1/snooze"),
    ("POST", "/api/v1/readings"),
    ("POST", "/api/v1/events"),
    ("POST", "/api/v1/devices/match"),
    ("POST", "/api/v1/devices/import"),
    ("POST", "/api/v1/pairing"),
    ("GET", "/api/v1/pairing"),
    ("POST", "/api/v1/pairing/confirm"),
    ("POST", "/api/v1/sync"),
];

#[test]
fn token_compare() {
    let h: [u8; 32] = Sha256::digest(TOKEN.as_bytes()).into();
    assert!(token_matches(&h, TOKEN));
    assert!(!token_matches(&h, ""));
    assert!(!token_matches(&h, &TOKEN[..TOKEN.len() - 1]));
    assert!(!token_matches(&h, &format!("{TOKEN}x")));
    assert!(!token_matches(&h, &TOKEN.to_uppercase()));
}

#[tokio::test]
async fn every_route_needs_the_token() {
    let (s, _) = demo();
    let (st, v) = send(&s, "GET", "/api/v1/health", None, Value::Null).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["service"], "housewright-bridge");
    for (m, p) in ROUTES {
        for tok in [None, Some("wrong"), Some(""), Some(&TOKEN[1..])] {
            let (st, v) = send(&s, m, p, tok, json!({})).await;
            assert_eq!(st, StatusCode::UNAUTHORIZED, "{m} {p} with {tok:?}");
            assert_eq!(v["error"]["code"], "unauthorized");
        }
    }
    // A wrong scheme is refused too.
    let req = Request::builder()
        .uri("/api/v1/status")
        .header("authorization", format!("Basic {TOKEN}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        router(s.clone()).oneshot(req).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let (st, _) = send(&s, "GET", "/nothing", Some(TOKEN), Value::Null).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn reading_paths_show_nothing_sensitive() {
    let (s, _) = demo();
    for p in [
        "/api/v1/status",
        "/api/v1/snapshot",
        "/api/v1/tasks",
        "/api/v1/items",
        "/api/v1/members",
    ] {
        ok(&s, "GET", p, Value::Null).await;
    }
    let snap = ok(&s, "GET", "/api/v1/snapshot", Value::Null).await;
    assert_eq!(snap["status"]["paired"], true);
    assert_eq!(snap["status"]["member"]["home_assistant"], true);
    // States are one of the six.
    for t in snap["tasks"].as_array().unwrap() {
        assert!(STATES.contains(&t["state"].as_str().unwrap()), "{t}");
        assert_eq!(t["active"], true);
    }
    // The sensitive item cannot be reached by name either.
    let (st, v) = send(
        &s,
        "POST",
        "/api/v1/events",
        Some(TOKEN),
        json!({"item": "SECRET-SAFE-NAME", "event": "leak"}),
    )
    .await;
    // Not found, exactly like a name that does not exist (the message
    // only repeats what was asked).
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(v["error"]["message"], "No thing called 'SECRET-SAFE-NAME'.");
    let (st, _) = send(
        &s,
        "POST",
        "/api/v1/complete",
        Some(TOKEN),
        json!({"task": "SECRET-SAFE-TASK"}),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    // Bad input is a 400 in the same shape.
    let (st, v) = send(
        &s,
        "POST",
        "/api/v1/complete",
        Some(TOKEN),
        json!({"nope": 1}),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(v["error"]["code"], "invalid");
}

#[tokio::test]
async fn complete_for_a_person_says_via_home_assistant() {
    let (s, _) = demo();
    let t = ok(
        &s,
        "POST",
        "/api/v1/complete",
        json!({"task": "test the smoke alarm", "member": "ben"}),
    )
    .await;
    assert_eq!(t["state"], "ok");
    assert_eq!(t["last_done"], "2026-11-28");
    // Without a member: "Home Assistant".
    ok(
        &s,
        "POST",
        "/api/v1/complete",
        json!({"task": "Inspect the anode rod"}),
    )
    .await;
    let (st, _) = send(
        &s,
        "POST",
        "/api/v1/complete",
        Some(TOKEN),
        json!({"task": "Inspect the anode rod", "member": "Nobody"}),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let mut b = s.bridge.lock().unwrap();
    let api = b.api();
    let ha: Member = api
        .store()
        .list::<Member>()
        .unwrap()
        .into_iter()
        .find(|m| m.kind == MemberKind::HomeAssistant)
        .unwrap();
    let ben = api
        .store()
        .list::<Member>()
        .unwrap()
        .into_iter()
        .find(|m| m.name == "Ben")
        .unwrap();
    let cs: Vec<Completion> = api.store().list().unwrap();
    assert_eq!(cs.len(), 2);
    // The record is the bridge's (D-104); Ben is its word for who did it.
    assert!(cs.iter().all(|c| c.by == ha.id));
    assert!(cs.iter().any(|c| c.done_by == Some(ben.id)));
    let h = api.call("history", Value::Null).unwrap().to_string();
    assert!(
        h.contains("Ben marked 'Test the smoke alarm' done on 2026-11-28, via Home Assistant"),
        "{h}"
    );
    assert!(
        h.contains("Marked 'Inspect the anode rod' done on 2026-11-28, via Home Assistant"),
        "{h}"
    );
}

#[tokio::test]
async fn snooze_to_a_day_or_by_days() {
    let (s, _) = demo();
    let t = ok(
        &s,
        "POST",
        "/api/v1/snooze",
        json!({"task": "Test the smoke alarm", "days": 3}),
    )
    .await;
    assert_eq!(t["state"], "snoozed");
    assert_eq!(t["due"], "2026-12-01");
    let t = ok(
        &s,
        "POST",
        "/api/v1/snooze",
        json!({"task": "Inspect the anode rod", "until": "2026-12-24"}),
    )
    .await;
    assert_eq!(t["due"], "2026-12-24");
    for bad in [
        json!({"task": "Inspect the anode rod", "until": "2026-11-28"}),
        json!({"task": "Inspect the anode rod", "until": "2028-01-01"}),
    ] {
        let (st, _) = send(&s, "POST", "/api/v1/snooze", Some(TOKEN), bad).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
    }
}

#[tokio::test]
async fn meter_readings_make_a_usage_task_due() {
    let (s, clock) = demo();
    let r = ok(
        &s,
        "POST",
        "/api/v1/readings",
        json!({"item": "Washing machine", "meter": "loads", "value": 100}),
    )
    .await;
    assert_eq!(r["stored"], true);
    let t = &r["tasks"][0];
    assert_eq!(t["title"], "Run a washer cleaning cycle");
    assert_eq!(t["state"], "ok");
    // Throttled pushes: unchanged and too soon are skipped.
    let r = ok(
        &s,
        "POST",
        "/api/v1/readings",
        json!({"item": "Washing machine", "meter": "loads", "value": 100, "throttle": true}),
    )
    .await;
    assert_eq!(
        (r["stored"].clone(), r["reason"].clone()),
        (json!(false), json!("unchanged"))
    );
    let r = ok(
        &s,
        "POST",
        "/api/v1/readings",
        json!({"item": "Washing machine", "meter": "Loads washed", "value": 120, "throttle": true}),
    )
    .await;
    assert_eq!(r["reason"], "too soon");
    clock.advance(DAY_MS);
    let r = ok(
        &s,
        "POST",
        "/api/v1/readings",
        json!({"item": "Washing machine", "meter": "loads", "value": 120, "throttle": true}),
    )
    .await;
    assert_eq!(r["stored"], true);
    // One more cycle, as a delta; then past the threshold of 40.
    clock.advance(DAY_MS);
    let r = ok(
        &s,
        "POST",
        "/api/v1/readings",
        json!({"item": "Washing machine", "meter": "loads", "value": 1, "delta": true}),
    )
    .await;
    assert_eq!(r["value"], 121.0);
    clock.advance(DAY_MS);
    // A counter that restarted from zero keeps counting up (D-121).
    let r = ok(
        &s,
        "POST",
        "/api/v1/readings",
        json!({"item": "Washing machine", "meter": "loads", "value": 25}),
    )
    .await;
    assert_eq!(r["value"], 146.0);
    assert_eq!(r["tasks"][0]["state"], "due");
    assert_eq!(r["tasks"][0]["usage_used"], 46.0);
    for bad in [
        json!({"item": "Washing machine", "meter": "hours", "value": 1}),
        json!({"item": "Fridge", "meter": "loads", "value": 1}),
    ] {
        let (st, v) = send(&s, "POST", "/api/v1/readings", Some(TOKEN), bad).await;
        assert_eq!(st, StatusCode::NOT_FOUND, "{v}");
    }
    let (st, _) = send(
        &s,
        "POST",
        "/api/v1/readings",
        Some(TOKEN),
        json!({"item": "Washing machine", "meter": "loads", "value": -1}),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let mut b = s.bridge.lock().unwrap();
    let h = b.api().call("history", Value::Null).unwrap().to_string();
    assert!(
        h.contains("Recorded a reading of 146 on meter 'Loads washed', via Home Assistant"),
        "{h}"
    );
}

#[tokio::test]
async fn events_trigger_tasks() {
    let (s, clock) = demo();
    let e = ok(
        &s,
        "POST",
        "/api/v1/events",
        json!({"item": "Smoke alarm", "event": "Battery low"}),
    )
    .await;
    assert_eq!(e["recorded"], true);
    assert_eq!(e["event"], "battery_low");
    assert_eq!(
        e["switched_on"].as_array().unwrap().len(),
        1,
        "the suggestion was switched on"
    );
    let t = &e["tasks"][0];
    assert_eq!(
        t["title"],
        "Change the smoke alarm battery after a low-battery alert"
    );
    assert_eq!(t["state"], "due");
    assert_eq!(t["event"], "battery_low");
    // The same event again within ten minutes is one event.
    let again = ok(
        &s,
        "POST",
        "/api/v1/events",
        json!({"item": "Smoke alarm", "event": "battery_low"}),
    )
    .await;
    assert_eq!(again["recorded"], false);
    // Done, then quiet; a later event fires it again.
    ok(&s, "POST", "/api/v1/complete", json!({"task": t["id"]})).await;
    let tasks = ok(&s, "GET", "/api/v1/tasks", Value::Null).await;
    assert_eq!(
        task(
            &tasks,
            "Change the smoke alarm battery after a low-battery alert"
        )["state"],
        "ok"
    );
    clock.advance(DAY_MS);
    let e = ok(
        &s,
        "POST",
        "/api/v1/events",
        json!({"item": "Smoke alarm", "event": "battery_low"}),
    )
    .await;
    assert_eq!(e["tasks"][0]["state"], "due");
    assert_eq!(e["switched_on"].as_array().unwrap().len(), 0);
    // An event no task follows is refused, and says so (BR-2).
    let (st, e) = send(
        &s,
        "POST",
        "/api/v1/events",
        Some(TOKEN),
        json!({"item": "Tank water heater", "event": "battery_low"}),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{e}");
    assert!(
        e["error"]["message"].as_str().unwrap().contains("No task"),
        "{e}"
    );
    let (st, _) = send(
        &s,
        "POST",
        "/api/v1/events",
        Some(TOKEN),
        json!({"item": "Smoke alarm", "event": "<script>"}),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let items = ok(&s, "GET", "/api/v1/items", Value::Null).await;
    let alarm = items
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"] == "Smoke alarm")
        .unwrap();
    assert_eq!(alarm["events"], json!(["battery_low"]));
    // The event counter is not listed as a meter.
    assert_eq!(alarm["meters"], json!([]));
}

#[tokio::test]
async fn devices_become_things_with_suggested_tasks() {
    let (s, _) = demo();
    let devices = json!({"devices": [
        {"id": "ha-1", "name": "Dishwasher", "manufacturer": "Bosch", "model": "SHPM88Z75N", "area": "Kitchen"},
        {"id": "ha-2", "name": "Upstairs smoke detector", "manufacturer": "Google", "model": "Nest Protect", "area": "Upstairs"},
        {"id": "ha-3", "name": "Living room lamp", "manufacturer": "Signify", "model": "LCT015", "area": "Living room"},
        {"id": "ha-4", "name": "Washing machine", "manufacturer": null, "model": null, "area": null}
    ]});
    let m = ok(&s, "POST", "/api/v1/devices/match", devices.clone()).await;
    let m = m.as_array().unwrap();
    assert_eq!(m[0]["template"], "dishwasher");
    assert_eq!(m[1]["template"], "smoke-alarm");
    assert_eq!(m[2]["template"], Value::Null);
    assert!(m[3]["existing_item"].is_string(), "already recorded");
    let out = ok(&s, "POST", "/api/v1/devices/import", devices).await;
    let added = out["added"].as_array().unwrap();
    assert_eq!(added.len(), 2);
    assert!(added[0]["suggested_tasks"].as_u64().unwrap() > 0);
    let skipped: Vec<&str> = out["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["reason"].as_str().unwrap())
        .collect();
    assert_eq!(skipped, ["no matching kind of thing", "already recorded"]);
    let items = ok(&s, "GET", "/api/v1/items", Value::Null).await;
    let dw = items
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"] == "Dishwasher")
        .unwrap();
    assert_eq!(dw["make"], "Bosch");
    assert_eq!(dw["room_name"], "Kitchen");
    // Imported tasks are suggestions: none switched on.
    let tasks = ok(&s, "GET", "/api/v1/tasks", Value::Null).await;
    assert!(
        !tasks
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["item_name"] == "Dishwasher")
    );
    // Importing again adds nothing.
    let again = ok(&s, "POST", "/api/v1/devices/import", json!({"devices": [{"id": "ha-1", "name": "Dishwasher", "manufacturer": "Bosch", "model": "SHPM88Z75N"}]})).await;
    assert_eq!(again["added"], json!([]));
}

#[tokio::test]
async fn an_unpaired_bridge_says_so() {
    let b = Bridge::in_memory(None).unwrap();
    let s = Shared::new(b, TOKEN);
    let st = ok(&s, "GET", "/api/v1/status", Value::Null).await;
    assert_eq!(st["paired"], false);
    let (code, v) = send(&s, "GET", "/api/v1/snapshot", Some(TOKEN), Value::Null).await;
    assert_eq!(code, StatusCode::CONFLICT);
    assert_eq!(v["error"]["code"], "not_paired");
}

/// The shapes Home Assistant relies on, kept in a file the Python tests
/// read (`integrations/home-assistant/tests/fixtures/bridge-schema.json`).
/// `UPDATE_FIXTURES=1 cargo test -p housewright-bridge` rewrites it.
#[tokio::test]
async fn schema_fixture_is_current() {
    let (s, _) = demo();
    let snap = ok(&s, "GET", "/api/v1/snapshot", Value::Null).await;
    let reading = ok(
        &s,
        "POST",
        "/api/v1/readings",
        json!({"item": "Washing machine", "meter": "loads", "value": 1}),
    )
    .await;
    let event = ok(
        &s,
        "POST",
        "/api/v1/events",
        json!({"item": "Washing machine", "event": "leak"}),
    )
    .await;
    let matched = ok(
        &s,
        "POST",
        "/api/v1/devices/match",
        json!({"devices": [{"id": "x", "name": "Dryer"}]}),
    )
    .await;
    let imported = ok(
        &s,
        "POST",
        "/api/v1/devices/import",
        json!({"devices": [{"id": "x", "name": "Dryer"}]}),
    )
    .await;
    let bought = ok(
        &s,
        "POST",
        "/api/v1/shopping/bought",
        json!({"key": snap["shopping"]["items"][0]["key"]}),
    )
    .await;
    let keys = |v: &Value| -> Value {
        let mut k: Vec<&String> = v.as_object().unwrap().keys().collect();
        k.sort();
        json!(k)
    };
    let schema = json!({
        "_comment": "Written by crates/bridge/tests/api.rs (schema_fixture_is_current). Keys of each object the bridge returns.",
        "status": keys(&snap["status"]),
        "status.sync": keys(&snap["status"]["sync"]),
        "member": keys(&snap["members"][0]),
        "task": keys(&snap["tasks"][0]),
        "item": keys(&snap["items"][0]),
        "meter": keys(&snap["items"].as_array().unwrap().iter().find(|i| !i["meters"].as_array().unwrap().is_empty()).unwrap()["meters"][0]),
        "snapshot": keys(&snap),
        "reading": keys(&reading),
        "event": keys(&event),
        "device_match": keys(&matched[0]),
        "import": keys(&imported),
        "imported": keys(&imported["added"][0]),
        "shopping": keys(&snap["shopping"]),
        "shopping_item": keys(&snap["shopping"]["items"][0]),
        "bought": keys(&bought),
        "states": STATES,
    });
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../integrations/home-assistant/tests/fixtures/bridge-schema.json"
    );
    let text = serde_json::to_string_pretty(&schema).unwrap() + "\n";
    if std::env::var("UPDATE_FIXTURES").is_ok() {
        std::fs::create_dir_all(std::path::Path::new(path).parent().unwrap()).unwrap();
        std::fs::write(path, &text).unwrap();
    }
    let on_disk = std::fs::read_to_string(path).unwrap_or_default();
    assert_eq!(
        on_disk, text,
        "run UPDATE_FIXTURES=1 cargo test -p housewright-bridge"
    );
}

/// Contractors (D-28) never reach Home Assistant: not their names, not the
/// household's private rating or notes, not what a job cost (Phase 9).
#[tokio::test]
async fn contractors_and_their_private_fields_never_come_out() {
    let clock = ManualClock::new(1_795_867_200_000);
    let mut b = Bridge::in_memory(Some(Box::new(clock.clone()))).unwrap();
    b.seed_demo().unwrap();
    let api = b.api();
    api.call(
        "save_contractor",
        json!({"name": "PRIVATE-CONTRACTOR Ruiz", "company": "PRIVATE-COMPANY",
               "phone": "555-0199", "private_rating": 1, "would_hire_again": "no",
               "private_notes": "PRIVATE-NOTE never again", "licence_number": "PRIVATE-LIC-1"}),
    )
    .unwrap();
    let k = api.call("contractors", Value::Null).unwrap()[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    // Per-person ratings and dated household notes (D-155) as well.
    api.call("rate_contractor", json!({"id": k, "rating": 2}))
        .unwrap();
    api.call(
        "add_contractor_note",
        json!({"id": k, "text": "PRIVATE-HOUSEHOLD-NOTE late again"}),
    )
    .unwrap();
    let t = api.call("today", Value::Null).unwrap();
    let task = t["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .chain(t["coming_up"].as_array().unwrap())
        .next()
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let done = api.call("complete", json!({"id": task})).unwrap();
    api.call(
        "add_details",
        json!({"completion_id": done["completion_id"], "contractor_id": k,
               "costs": {"contractor": "987.65"}}),
    )
    .unwrap();
    let s = Shared::new(b, TOKEN);
    for p in [
        "/api/v1/status",
        "/api/v1/snapshot",
        "/api/v1/tasks",
        "/api/v1/items",
        "/api/v1/members",
    ] {
        let v = ok(&s, "GET", p, Value::Null).await;
        let text = v.to_string();
        // (The cost as text or as minor units; a bare "987" can occur in a random id.)
        for bad in [
            "PRIVATE",
            "Ruiz",
            "555-0199",
            "987.65",
            ":98765",
            "never again",
        ] {
            assert!(!text.contains(bad), "{p} shows {bad}: {text}");
        }
    }
}

/// The shopping list for Home Assistant (D-177): what is missing for tasks
/// coming due, without places or anything from private things; marking an
/// item bought records it in the household's tools and supplies.
#[tokio::test]
async fn shopping_list_and_bought() {
    let (s, _) = demo();
    let shop = ok(&s, "GET", "/api/v1/shopping", Value::Null).await;
    assert_eq!(shop["days"], 21);
    let items = shop["items"].as_array().unwrap();
    let filter = items
        .iter()
        .find(|i| i["key"] == "furnace-filter|16x25x1")
        .unwrap_or_else(|| panic!("{shop}"));
    assert_eq!(filter["text"], "Furnace filter 16x25x1");
    assert_eq!(filter["store_label"], "Hardware store");
    let text = shop.to_string();
    assert!(!text.contains("SECRET"), "{text}");
    assert!(!text.contains("location"), "{text}");
    let b = ok(
        &s,
        "POST",
        "/api/v1/shopping/bought",
        json!({"key": "furnace-filter|16x25x1"}),
    )
    .await;
    assert_eq!(b["name"], "Furnace filter 16x25x1");
    let shop = ok(&s, "GET", "/api/v1/shopping", Value::Null).await;
    assert!(
        !shop["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["key"] == "furnace-filter|16x25x1")
    );
    // Bad input is refused plainly.
    let (code, v) = send(
        &s,
        "POST",
        "/api/v1/shopping/bought",
        Some(TOKEN),
        json!({"key": "nonsense|1"}),
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "{v}");
}

/// A thing marked sensitive must not be found through device matching
/// either: not its id, and not even that it exists (security review BR-3).
#[tokio::test]
async fn device_matching_does_not_reveal_a_sensitive_thing() {
    let (s, _) = demo();
    // The demo's safe: no make, no model.
    let probe = json!({"devices": [{"id": "x", "name": "secret-safe-name"}]});
    let (st, m) = send(
        &s,
        "POST",
        "/api/v1/devices/match",
        Some(TOKEN),
        probe.clone(),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{m}");
    assert_eq!(m[0]["existing_item"], Value::Null, "{m}");
    let (st, out) = send(
        &s,
        "POST",
        "/api/v1/devices/import",
        Some(TOKEN),
        json!({"devices": [{"id": "x", "name": "secret-safe-name", "template": "washing-machine"}]}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{out}");
    let skipped = out["skipped"].to_string();
    assert!(!skipped.contains("already recorded"), "{out}");
}

/// A completion may be dated a little in the past, never far back and
/// never in the future (security review BR-6).
#[tokio::test]
async fn completion_time_is_at_most_a_week_back() {
    let (s, _) = demo();
    // The demo's clock: 2026-11-28 12:00 UTC.
    for (at, want) in [
        ("2026-10-29T12:00:00Z", StatusCode::BAD_REQUEST), // 30 days
        ("2026-11-21T11:00:00Z", StatusCode::BAD_REQUEST), // a week and an hour
        ("2026-11-29T12:00:00Z", StatusCode::BAD_REQUEST), // tomorrow
        ("2026-11-26T12:00:00Z", StatusCode::OK),          // two days
    ] {
        let (st, v) = send(
            &s,
            "POST",
            "/api/v1/complete",
            Some(TOKEN),
            json!({"task": "Test the smoke alarm", "at": at}),
        )
        .await;
        assert_eq!(st, want, "{at}: {v}");
    }
    let mut b = s.bridge.lock().unwrap();
    let cs: Vec<Completion> = b.api().store().list().unwrap();
    assert_eq!(cs.len(), 1, "only the two-day-old one was recorded");
}

/// The data folder (the household's keys) and the token file are private
/// from the moment they exist (security review BR-4).
#[cfg(unix)]
#[test]
fn data_folder_and_token_are_private_from_the_start() {
    use housewright_bridge::http::stored_token;
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let top = std::env::temp_dir().join(format!("hw-bridge-perm-{}", uuid::Uuid::now_v7()));
    let dir = top.join("data");
    let t = stored_token(&dir).unwrap();
    assert_eq!(mode(&dir), 0o700, "the data folder");
    let p = dir.join("api-token");
    assert_eq!(mode(&p), 0o600, "the token file");
    assert_eq!(stored_token(&dir).unwrap(), t, "kept");
    assert_eq!(t.len(), 48);
    assert_eq!(housewright_bridge::http::token_file_warning(&p), None);
    // A token file others can read (an older version, or by hand): a
    // warning, and it is made private.
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(housewright_bridge::http::token_file_warning(&p).is_some());
    assert_eq!(stored_token(&dir).unwrap(), t);
    assert_eq!(mode(&p), 0o600);
    // A folder others could enter is tightened too.
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    stored_token(&dir).unwrap();
    assert_eq!(mode(&dir), 0o700);
    // Bridge::open on a fresh folder too.
    let dir2 = top.join("data2");
    drop(Bridge::open(&dir2).unwrap());
    assert_eq!(mode(&dir2), 0o700);
    let _ = std::fs::remove_dir_all(&top);
}

/// The local API's server closes a connection that never finishes its
/// headers, and serves at most so many connections at once (security
/// review BR-7).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn slow_or_many_connections_cannot_starve_the_bridge() {
    use housewright_bridge::http::{Limits, serve};
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;
    async fn start(limits: Limits) -> std::net::SocketAddr {
        let (s, _) = demo();
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(serve(l, router(s), limits, std::future::pending()));
        addr
    }
    async fn health(c: &mut TcpStream) -> String {
        c.write_all(b"GET /api/v1/health HTTP/1.1\r\nhost: x\r\n\r\n")
            .await
            .unwrap();
        let mut buf = [0u8; 512];
        let n = c.read(&mut buf).await.unwrap();
        String::from_utf8_lossy(&buf[..n]).into_owned()
    }
    // Half a request line, then nothing: closed after the timeout.
    let addr = start(Limits {
        max_connections: 4,
        header_timeout: Duration::from_millis(300),
    })
    .await;
    let mut slow = TcpStream::connect(addr).await.unwrap();
    slow.write_all(b"GET /api/v1/hea").await.unwrap();
    let mut buf = [0u8; 64];
    let r = tokio::time::timeout(Duration::from_secs(5), slow.read(&mut buf)).await;
    assert!(
        matches!(r, Ok(Ok(_)) | Ok(Err(_))),
        "a connection that never finished its headers was kept open"
    );
    // Two connections at most: a third waits until one goes away.
    let addr = start(Limits {
        max_connections: 2,
        header_timeout: Duration::from_secs(30),
    })
    .await;
    let mut a = TcpStream::connect(addr).await.unwrap();
    assert!(health(&mut a).await.contains("200 OK"));
    let b = TcpStream::connect(addr).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut c = TcpStream::connect(addr).await.unwrap();
    let waiting = tokio::time::timeout(Duration::from_millis(500), health(&mut c)).await;
    assert!(waiting.is_err(), "a third connection was served at once");
    drop(b);
    let mut buf = [0u8; 512];
    let n = tokio::time::timeout(Duration::from_secs(5), c.read(&mut buf))
        .await
        .expect("served once a slot was free")
        .unwrap();
    assert!(String::from_utf8_lossy(&buf[..n]).contains("200 OK"));
}

// -- limits on what Home Assistant can write (security review BR-2) ---------

const MINUTE_MS: u64 = 60_000;
const HOUR_MS: u64 = 3_600_000;

fn meters_on(s: &Shared, item: &str) -> usize {
    use housewright_core::model::{Item, Meter};
    let mut b = s.bridge.lock().unwrap();
    let store = b.api().store();
    let i = store
        .list::<Item>()
        .unwrap()
        .into_iter()
        .find(|i| i.name == item)
        .unwrap();
    store
        .list_by::<Meter>("item", &i.id.to_string())
        .unwrap()
        .len()
}

#[tokio::test]
async fn readings_have_a_floor_and_a_daily_cap() {
    let (s, clock) = demo();
    let post =
        |v: u64| json!({"item": "Washing machine", "meter": "loads", "value": v, "delta": false});
    let (st, _) = send(&s, "POST", "/api/v1/readings", Some(TOKEN), post(1)).await;
    assert_eq!(st, StatusCode::OK);
    // A second reading a minute later is refused, even without throttle.
    clock.advance(MINUTE_MS);
    let (st, v) = send(&s, "POST", "/api/v1/readings", Some(TOKEN), post(2)).await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS, "{v}");
    assert_eq!(v["error"]["code"], "too_many");
    // A thousand pushes, one every five minutes: at most the daily cap
    // in any 24 hours.
    let mut stored = 0;
    for n in 0..1000u64 {
        clock.advance(5 * MINUTE_MS);
        let (st, v) = send(&s, "POST", "/api/v1/readings", Some(TOKEN), post(10 + n)).await;
        match st {
            StatusCode::OK => stored += 1,
            StatusCode::TOO_MANY_REQUESTS => {}
            other => panic!("{other}: {v}"),
        }
    }
    // 1000 pushes span about 3.5 days: at most 100 a day.
    assert!(stored <= 4 * READINGS_PER_DAY, "{stored} stored");
    let mut at: Vec<i64> = {
        let mut b = s.bridge.lock().unwrap();
        let api = b.api();
        let m: housewright_core::model::Meter = api
            .store()
            .list::<housewright_core::model::Meter>()
            .unwrap()
            .into_iter()
            .find(|m| m.key == "loads")
            .unwrap();
        let rs = api.store().readings(m.id).unwrap();
        rs.iter().map(|r| r.at.as_millisecond()).collect()
    };
    at.sort();
    for w in at.windows(READINGS_PER_DAY + 1) {
        assert!(
            w[READINGS_PER_DAY] - w[0] >= DAY_MS as i64,
            "more than {READINGS_PER_DAY} readings within a day"
        );
    }
    let st = ok(&s, "GET", "/api/v1/status", Value::Null).await;
    assert!(
        st["warnings"].to_string().contains("readings"),
        "a status warning: {st}"
    );
}

#[tokio::test]
async fn events_must_be_ones_a_task_follows() {
    let (s, _) = demo();
    let before = meters_on(&s, "Washing machine");
    for n in 0..100 {
        let (st, v) = send(
            &s,
            "POST",
            "/api/v1/events",
            Some(TOKEN),
            json!({"item": "Washing machine", "event": format!("made_up_{n}")}),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    }
    assert_eq!(meters_on(&s, "Washing machine"), before, "no meters made");
    // One a task follows is fine.
    let e = ok(
        &s,
        "POST",
        "/api/v1/events",
        json!({"item": "Washing machine", "event": "leak"}),
    )
    .await;
    assert_eq!(e["recorded"], true);
}

#[tokio::test]
async fn an_event_its_kind_follows_counts_even_without_the_task() {
    use housewright_core::model::{EntityKind, Task};
    use housewright_core::schedule::Schedule;
    let (s, _) = demo();
    {
        // Remove the water heater's leak task: its kind still follows leaks.
        let mut b = s.bridge.lock().unwrap();
        let store = b.api().store_mut();
        let t: Task = store
            .list::<Task>()
            .unwrap()
            .into_iter()
            .find(|t| {
                t.title == "Check the tank water heater after a leak alert"
                    && matches!(&t.schedule, Schedule::Triggered { .. })
            })
            .unwrap();
        store.delete(EntityKind::Task, &t.id.to_string()).unwrap();
    }
    let e = ok(
        &s,
        "POST",
        "/api/v1/events",
        json!({"item": "Tank water heater", "event": "leak"}),
    )
    .await;
    assert_eq!(e["recorded"], true, "{e}");
}

#[tokio::test]
async fn meters_per_thing_are_capped() {
    use housewright_core::ids::TaskId;
    use housewright_core::model::Task;
    use housewright_core::schedule::Schedule;
    let (s, clock) = demo();
    {
        // Twenty tasks following twenty events (made in the app).
        let mut b = s.bridge.lock().unwrap();
        let store = b.api().store_mut();
        let leak: Task = store
            .list::<Task>()
            .unwrap()
            .into_iter()
            .find(|t| {
                t.title.contains("washer") && matches!(&t.schedule, Schedule::Triggered { .. })
            })
            .unwrap_or_else(|| {
                store
                    .list::<Task>()
                    .unwrap()
                    .into_iter()
                    .find(|t| matches!(&t.schedule, Schedule::Triggered { .. }))
                    .unwrap()
            });
        let item = store
            .list::<housewright_core::model::Item>()
            .unwrap()
            .into_iter()
            .find(|i| i.name == "Washing machine")
            .unwrap();
        for n in 0..20 {
            let mut t = leak.clone();
            t.id = TaskId::new();
            t.item = Some(item.id);
            t.schedule = Schedule::Triggered {
                event: format!("event_{n}"),
            };
            store.put(&t).unwrap();
        }
    }
    let mut refused = 0;
    for n in 0..20 {
        clock.advance(MINUTE_MS);
        let (st, v) = send(
            &s,
            "POST",
            "/api/v1/events",
            Some(TOKEN),
            json!({"item": "Washing machine", "event": format!("event_{n}")}),
        )
        .await;
        match st {
            StatusCode::OK => {}
            StatusCode::BAD_REQUEST => {
                assert!(
                    v["error"]["message"].as_str().unwrap().contains("16"),
                    "{v}"
                );
                refused += 1;
            }
            other => panic!("{other}: {v}"),
        }
    }
    assert!(refused > 0);
    assert_eq!(meters_on(&s, "Washing machine"), METERS_PER_ITEM);
}

#[tokio::test]
async fn an_hourly_budget_for_all_changes() {
    let (s, clock) = demo();
    let done = json!({"task": "Test the smoke alarm"});
    for n in 0..WRITES_PER_HOUR {
        let (st, v) = send(&s, "POST", "/api/v1/complete", Some(TOKEN), done.clone()).await;
        assert_eq!(st, StatusCode::OK, "change {n}: {v}");
    }
    let (st, v) = send(&s, "POST", "/api/v1/complete", Some(TOKEN), done.clone()).await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS, "{v}");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("this hour"),
        "{v}"
    );
    for p in ["/api/v1/snooze", "/api/v1/readings", "/api/v1/events"] {
        let body = match p {
            "/api/v1/snooze" => json!({"task": "Test the smoke alarm", "days": 2}),
            "/api/v1/readings" => json!({"item": "Washing machine", "meter": "loads", "value": 5}),
            _ => json!({"item": "Washing machine", "event": "leak"}),
        };
        let (st, v) = send(&s, "POST", p, Some(TOKEN), body).await;
        assert_eq!(st, StatusCode::TOO_MANY_REQUESTS, "{p}: {v}");
    }
    // Reading still works, and the status says why changes are refused.
    let st = ok(&s, "GET", "/api/v1/status", Value::Null).await;
    assert!(st["warnings"].to_string().contains("this hour"), "{st}");
    clock.advance(HOUR_MS);
    let (st, _) = send(&s, "POST", "/api/v1/complete", Some(TOKEN), done).await;
    assert_eq!(st, StatusCode::OK, "a new hour");
}

#[tokio::test]
async fn budgets_survive_a_restart() {
    let dir = std::env::temp_dir().join(format!("hw-bridge-budget-{}", uuid::Uuid::now_v7()));
    let clock = ManualClock::new(1_795_867_200_000);
    let mut b = Bridge::open_with_clock(&dir, Some(Box::new(clock.clone()))).unwrap();
    b.seed_demo().unwrap();
    let s = Shared::new(b, TOKEN);
    let done = json!({"task": "Test the smoke alarm"});
    for _ in 0..WRITES_PER_HOUR {
        let (st, v) = send(&s, "POST", "/api/v1/complete", Some(TOKEN), done.clone()).await;
        assert_eq!(st, StatusCode::OK, "{v}");
    }
    drop(s);
    let b = Bridge::open_with_clock(&dir, Some(Box::new(clock.clone()))).unwrap();
    let s = Shared::new(b, TOKEN);
    let (st, v) = send(&s, "POST", "/api/v1/complete", Some(TOKEN), done).await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS, "{v}");
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_daily_budget_for_imported_devices() {
    let (s, clock) = demo();
    let batch = |from: u32, n: u32| {
        let devices: Vec<Value> = (from..from + n)
            .map(|i| json!({"id": format!("d{i}"), "name": format!("Washer {i}"), "template": "washing-machine"}))
            .collect();
        json!({ "devices": devices })
    };
    let out = ok(&s, "POST", "/api/v1/devices/import", batch(0, 200)).await;
    assert_eq!(out["added"].as_array().unwrap().len(), 200);
    let out = ok(&s, "POST", "/api/v1/devices/import", batch(200, 100)).await;
    let added = out["added"].as_array().unwrap().len() as u32;
    assert_eq!(added, IMPORTS_PER_DAY - 200);
    assert!(out["skipped"].to_string().contains("today"), "{out}");
    let (st, v) = send(
        &s,
        "POST",
        "/api/v1/devices/import",
        Some(TOKEN),
        batch(400, 1),
    )
    .await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS, "{v}");
    clock.advance(DAY_MS);
    let out = ok(&s, "POST", "/api/v1/devices/import", batch(500, 1)).await;
    assert_eq!(out["added"].as_array().unwrap().len(), 1);
}
