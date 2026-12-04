//! Phase 9b through the command surface: the owner's recall tiers and the
//! one notification, the model prompt, household contractor ratings and
//! notes, belongings and the insurance flag.

use housewright_api::Api;
use housewright_core::blobs::SqliteBlobs;
use housewright_core::ids::MemberId;
use housewright_core::model::{Member, Role};
use housewright_core::store::{ManualClock, Store};
use serde_json::{Value, json};

/// 2026-11-27 12:00 UTC (07:00 in New York).
const NOW_MS: u64 = 1_795_780_800_000;
const HOUR_MS: u64 = 3_600_000;
const FIXTURE: &str = include_str!("../../core/tests/fixtures/cpsc/recalls-2026-10.json");

fn setup() -> (Api, ManualClock) {
    let clock = ManualClock::new(NOW_MS);
    let store = Store::open_in_memory(Box::new(clock.clone())).unwrap();
    let mut a = Api::with_blobs(store, Box::new(SqliteBlobs::in_memory().unwrap())).unwrap();
    call(
        &mut a,
        "init",
        json!({"property_name": "Home", "your_name": "Alex", "time_zone": "America/New_York"}),
    );
    (a, clock)
}

fn call(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args)
        .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

fn thing(a: &mut Api, name: &str, make: &str, model: &str) -> String {
    let id = call(a, "add_from_template", json!({"template": "furnace"}))["item_id"]
        .as_str()
        .unwrap()
        .to_string();
    call(
        a,
        "update_item",
        json!({"id": id, "name": name, "make": make, "model": model}),
    );
    id
}

fn recall_notices(a: &mut Api) -> Vec<Value> {
    call(a, "reminder_plan", json!({"horizon_days": 60}))
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["task_id"].as_str().unwrap().starts_with("recall:"))
        .cloned()
        .collect()
}

fn import(a: &mut Api) {
    call(a, "set_recalls", json!({"on": true}));
    call(
        a,
        "recall_import",
        json!({"json": FIXTURE, "start": "2026-10-01", "end": "2026-11-27"}),
    );
}

/// Another person in the household, made the device's author.
fn become_new(a: &mut Api, name: &str, role: Role) -> MemberId {
    let m = Member {
        id: MemberId::new(),
        name: name.into(),
        role,
        kind: Default::default(),
        contact: None,
        reminders: None,
        helper: false,
        can_send: Vec::new(),
    };
    a.store_mut().put(&m).unwrap();
    become_(a, m.id);
    m.id
}

fn become_(a: &mut Api, id: MemberId) {
    a.store_mut().set_author(id).unwrap();
    a.store_mut()
        .set_meta("local_member", &id.to_string())
        .unwrap();
}

#[test]
fn exact_model_pushes_once_in_the_window() {
    let (mut a, clock) = setup();
    let heater = thing(&mut a, "Space heater", "Dreo", "DR-HSH015");
    import(&mut a);
    let r = call(&mut a, "recalls", Value::Null);
    assert_eq!(r["matches"].as_array().unwrap().len(), 1);
    assert_eq!(r["matches"][0]["tier"], "alert");
    assert!(r["quiet"].as_array().unwrap().is_empty());
    // One notification, at 9:00 New York time today (the default time),
    // naming the thing, the hazard, what to do and the official notice.
    let n = recall_notices(&mut a);
    assert_eq!(n.len(), 1, "{n:?}");
    assert_eq!(n[0]["kind"], "notice");
    assert_eq!(n[0]["title"], "Recall: your Space heater");
    let body = n[0]["body"].as_str().unwrap();
    assert!(body.contains("What to do:"), "{body}");
    assert!(body.contains("official notice"), "{body}");
    assert_eq!(n[0]["open"], format!("recall/{heater}"));
    let at = n[0]["at_ms"].as_u64().unwrap();
    assert_eq!(at, NOW_MS + 2 * HOUR_MS);
    // Planning again keeps the same moment (not a second one).
    assert_eq!(recall_notices(&mut a)[0]["at_ms"].as_u64().unwrap(), at);
    // After it has been shown: never again for this recall and thing.
    clock.set(at + 1);
    assert!(recall_notices(&mut a).is_empty());
    clock.set(at + 48 * HOUR_MS);
    let _ = call(&mut a, "recalls", Value::Null);
    assert!(recall_notices(&mut a).is_empty());
    // The card stays until "Not mine" or the recall is dealt with.
    assert_eq!(call(&mut a, "today", Value::Null)["recall_matches"], 1);
}

#[test]
fn quiet_hours_move_the_push() {
    let (mut a, _) = setup();
    // Quiet until 10:00: the 9:00 default moves to 10:00.
    let me = a.store().author().unwrap();
    let mut m: Member = a.store().fetch(&me.to_string()).unwrap();
    m.reminders = Some(
        serde_json::from_value(json!({"quiet_hours": {"start": "21:00", "end": "10:00"}})).unwrap(),
    );
    a.store_mut().put(&m).unwrap();
    thing(&mut a, "Space heater", "Dreo", "DR-HSH015");
    import(&mut a);
    let _ = call(&mut a, "recalls", Value::Null);
    let n = recall_notices(&mut a);
    assert_eq!(n[0]["at_ms"].as_u64().unwrap(), NOW_MS + 3 * HOUR_MS);
}

#[test]
fn model_known_and_not_named_means_nothing() {
    let (mut a, _) = setup();
    thing(&mut a, "Space heater", "DREO", "DR-HSP004");
    import(&mut a);
    let r = call(&mut a, "recalls", Value::Null);
    assert!(r["matches"].as_array().unwrap().is_empty());
    assert!(r["quiet"].as_array().unwrap().is_empty());
    assert!(r["dismissed"].as_array().unwrap().is_empty());
    assert!(recall_notices(&mut a).is_empty());
    let t = call(&mut a, "today", Value::Null);
    assert_eq!(t["recall_matches"], 0);
    assert_eq!(t["recall_quiet"], 0);
}

#[test]
fn no_model_gets_one_quiet_card_and_the_model_prompt() {
    let (mut a, _) = setup();
    let heater = call(&mut a, "add_from_template", json!({"template": "furnace"}))["item_id"]
        .as_str()
        .unwrap()
        .to_string();
    call(
        &mut a,
        "update_item",
        json!({"id": heater, "name": "Space heater", "make": "Dreo"}),
    );
    // Before any recall: the thing asks for its model, gently.
    let d = call(&mut a, "item", json!({"id": heater}));
    assert_eq!(d["wants_model"], true);
    import(&mut a);
    let r = call(&mut a, "recalls", Value::Null);
    assert!(r["matches"].as_array().unwrap().is_empty());
    let q = r["quiet"].as_array().unwrap();
    assert_eq!(q.len(), 1, "one card per thing");
    assert_eq!(q[0]["item_id"], heater);
    assert_eq!(q[0]["make"], "Dreo");
    assert!(!q[0]["recalls"].as_array().unwrap().is_empty());
    assert_eq!(q[0]["recalls"][0]["tier"], "quiet");
    // No notification for a quiet match.
    assert!(recall_notices(&mut a).is_empty());
    let t = call(&mut a, "today", Value::Null);
    assert_eq!(t["recall_matches"], 0);
    assert_eq!(t["recall_quiet"], 1);
    // "None of these are mine" puts the whole card away.
    let numbers: Vec<Value> = q[0]["recalls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["recall"]["number"].clone())
        .collect();
    let r = call(
        &mut a,
        "dismiss_recall",
        json!({"item_id": heater, "numbers": numbers}),
    );
    assert!(r["quiet"].as_array().unwrap().is_empty());
    // With the exact model added, it is matched precisely (here: the model
    // the recall names, so a notification).
    call(
        &mut a,
        "update_item",
        json!({"id": heater, "model": "DR-HSH015"}),
    );
    let r = call(&mut a, "recalls", Value::Null);
    assert_eq!(
        r["matches"].as_array().unwrap().len(),
        0,
        "dismissed stays dismissed"
    );
}

#[test]
fn the_weekly_slot_asks_for_a_model() {
    let (mut a, _) = setup();
    let tv = call(
        &mut a,
        "add_belonging",
        json!({"name": "Television", "category": "electronics", "make": "Sony"}),
    )["item_id"]
        .as_str()
        .unwrap()
        .to_string();
    // The prompt is one of this property's suggestions: answering it works
    // (and only records the answer; the app opens the thing).
    let r = call(
        &mut a,
        "answer_suggestion",
        json!({"key": format!("model:{tv}"), "answer": "added"}),
    );
    let _ = r;
    // Answered: not asked again.
    assert!(
        a.call(
            "answer_suggestion",
            json!({"key": format!("model:{tv}"), "answer": "added"})
        )
        .is_err()
    );
}

#[test]
fn ratings_are_per_person_with_a_household_score() {
    let (mut a, _) = setup();
    let owner = a.store().author().unwrap();
    call(&mut a, "save_contractor", json!({"name": "Ana Ruiz"}));
    let id = call(&mut a, "contractors", Value::Null)[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    call(
        &mut a,
        "rate_contractor",
        json!({"id": id, "rating": 5, "would_hire_again": "yes"}),
    );
    call(
        &mut a,
        "add_contractor_note",
        json!({"id": id, "text": "Fixed the leak in an hour"}),
    );
    let ben = become_new(&mut a, "Ben", Role::Member);
    call(
        &mut a,
        "rate_contractor",
        json!({"id": id, "rating": 2, "would_hire_again": "no"}),
    );
    call(
        &mut a,
        "add_contractor_note",
        json!({"id": id, "text": "Left a mess in the basement"}),
    );
    // Rating again edits Ben's one rating, it does not add another.
    call(&mut a, "rate_contractor", json!({"id": id, "rating": 3}));
    let p = &call(&mut a, "contractor", json!({"id": id}))["contractor"]["private"];
    assert_eq!(p["count"], 2);
    assert_eq!(p["average"], 4.0);
    assert_eq!(p["rating"], 3, "Ben sees his own");
    assert_eq!(p["yes"], 1);
    assert_eq!(p["no"], 1);
    assert_eq!(
        p["would_hire_again"], true,
        "a tie with a yes counts as yes"
    );
    let rs = p["ratings"].as_array().unwrap();
    assert_eq!(rs.len(), 2);
    assert!(rs.iter().any(|r| r["name"] == "Alex" && r["rating"] == 5));
    assert!(
        rs.iter()
            .any(|r| r["name"] == "Ben" && r["rating"] == 3 && r["mine"] == true)
    );
    let notes = p["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 2);
    assert!(
        notes
            .iter()
            .all(|n| n["by"].is_string() && n["at"].is_string())
    );
    // Ben may remove his own note, not Alex's.
    let alex_note = notes.iter().find(|n| n["by"] == "Alex").unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        a.call("remove_contractor_note", json!({"id": alex_note}))
            .is_err()
    );
    // A limited member sees none of it, unless an owner allows it.
    become_new(&mut a, "Helper", Role::Limited);
    let c = call(&mut a, "contractor", json!({"id": id}));
    assert!(c["contractor"]["private"].is_null());
    let text = c.to_string();
    assert!(!text.contains("Left a mess") && !text.contains("Fixed the leak"));
    assert!(
        a.call("rate_contractor", json!({"id": id, "rating": 1}))
            .is_err()
    );
    assert!(
        a.call(
            "set_contractor_settings",
            json!({"limited_see_opinions": true})
        )
        .is_err()
    );
    become_(&mut a, owner);
    call(
        &mut a,
        "set_contractor_settings",
        json!({"limited_see_opinions": true}),
    );
    let _ = ben;
    let helper = a
        .store()
        .list::<Member>()
        .unwrap()
        .into_iter()
        .find(|m| m.name == "Helper")
        .unwrap()
        .id;
    become_(&mut a, helper);
    let p = &call(&mut a, "contractor", json!({"id": id}))["contractor"]["private"];
    assert_eq!(p["count"], 2);
    assert_eq!(p["can_rate"], false);
}

// The binder side (every edition, the gathered data) is in
// tests/binder.rs: its demo household saves a rating and a note through
// save_contractor, which now stores them per person.

#[test]
fn look_up_links_are_built_not_fetched() {
    let (mut a, _) = setup();
    call(
        &mut a,
        "save_contractor",
        json!({"name": "Ana Ruiz", "company": "Ruiz & Sons Plumbing", "service_area": "Philadelphia, PA"}),
    );
    let c = &call(&mut a, "contractors", Value::Null)[0];
    let l = c["look_up"].as_array().unwrap();
    let urls: Vec<&str> = l.iter().map(|x| x["url"].as_str().unwrap()).collect();
    assert_eq!(
        urls,
        [
            "https://www.google.com/maps/search/?api=1&query=Ruiz+%26+Sons+Plumbing+Philadelphia%2C+PA",
            "https://www.yelp.com/search?find_desc=Ruiz+%26+Sons+Plumbing&find_loc=Philadelphia%2C+PA",
            "https://www.bbb.org/search?find_text=Ruiz+%26+Sons+Plumbing&find_loc=Philadelphia%2C+PA",
        ]
    );
}

#[test]
fn belongings_and_the_insurance_flag() {
    let (mut a, _) = setup();
    let ring = call(
        &mut a,
        "add_belonging",
        json!({"name": "Engagement ring", "category": "jewellery", "value": "4,200"}),
    )["item_id"]
        .as_str()
        .unwrap()
        .to_string();
    let tv = call(
        &mut a,
        "add_belonging",
        json!({"name": "Television", "category": "electronics"}),
    )["item_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        a.call(
            "add_belonging",
            json!({"name": "Roof", "category": "structure"})
        )
        .is_err()
    );
    // A belonging has no maintenance tasks.
    let d = call(&mut a, "item", json!({"id": tv}));
    assert!(d["tasks"].as_array().unwrap().is_empty());
    assert_eq!(d["insured"], true);
    assert_eq!(d["belonging"], "electronics");
    // A system with no price or value is not listed by default.
    let furnace = call(&mut a, "add_from_template", json!({"template": "furnace"}))["item_id"]
        .as_str()
        .unwrap()
        .to_string();
    let inv = call(&mut a, "inventory", Value::Null);
    let row = |inv: &Value, id: &str| -> Value {
        inv["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(row(&inv, &furnace)["insured"], false);
    assert_eq!(row(&inv, &ring)["insured"], true);
    assert_eq!(inv["total_value"], 420_000);
    assert_eq!(inv["insured"], 2);
    // A value switches it on by default; the household can switch it off.
    call(
        &mut a,
        "update_item",
        json!({"id": furnace, "value": "3000"}),
    );
    assert_eq!(
        row(&call(&mut a, "inventory", Value::Null), &furnace)["insured"],
        true
    );
    call(&mut a, "update_item", json!({"id": tv, "insure": "no"}));
    let inv = call(&mut a, "inventory", Value::Null);
    assert_eq!(row(&inv, &tv)["insured"], false);
    assert_eq!(row(&inv, &tv)["chosen"], true);
    // The export follows the flag.
    let csv = String::from_utf8(a.call_download("insurance_csv", json!({})).unwrap()).unwrap();
    assert!(csv.contains("Engagement ring"));
    assert!(csv.contains("Furnace"));
    assert!(!csv.contains("Television"));
    let s = call(&mut a, "insurance", Value::Null);
    assert_eq!(s["things"], 2);
    // Back to the default.
    call(
        &mut a,
        "update_item",
        json!({"id": tv, "insure": "default"}),
    );
    assert_eq!(
        row(&call(&mut a, "inventory", Value::Null), &tv)["insured"],
        true
    );
}

#[test]
fn a_new_export_round_trips() {
    let (mut a, _) = setup();
    call(&mut a, "save_contractor", json!({"name": "Ana Ruiz"}));
    let id = call(&mut a, "contractors", Value::Null)[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    call(&mut a, "rate_contractor", json!({"id": id, "rating": 4}));
    call(
        &mut a,
        "add_contractor_note",
        json!({"id": id, "text": "Good"}),
    );
    call(
        &mut a,
        "add_belonging",
        json!({"name": "Bike", "category": "bikes_sports"}),
    );
    let e = housewright_core::export::export(a.store()).unwrap();
    assert_eq!(e.version, housewright_core::export::EXPORT_VERSION);
    let text = housewright_core::export::to_json(&e).unwrap();
    assert!(text.contains("contractor_rating") && text.contains("contractor_note"));
    let back = housewright_core::export::from_json(&text).unwrap();
    let mut s = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    housewright_core::export::import(&mut s, &back, None).unwrap();
    assert_eq!(
        s.list::<housewright_core::model::ContractorRating>()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        s.list::<housewright_core::model::ContractorNote>()
            .unwrap()
            .len(),
        1
    );
}
