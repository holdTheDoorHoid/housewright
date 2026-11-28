//! Tools and supplies through the command surface (D-166 to D-178): the
//! owner's example (WD-40 Specialist Silicone on the garage shelf meets
//! the window task's silicone lubricant), the furnace filter's size from
//! the thing, the shopping list, bought, the store-trip snooze, the
//! reminder clause and "used up".

use housewright_api::Api;
use housewright_core::blobs::SqliteBlobs;
use housewright_core::store::{ManualClock, Store};
use serde_json::{Value, json};

/// 2026-11-27 12:00 UTC (07:00 in New York).
const NOW_MS: u64 = 1_795_780_800_000;
const DAY_MS: u64 = 86_400_000;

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

/// Add a thing and switch on the task with this key; returns its id.
fn task(a: &mut Api, template: &str, values: Value, title: &str) -> String {
    let added = call(
        a,
        "add_from_template",
        json!({"template": template, "values": values}),
    );
    let t = added["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["title"] == title)
        .unwrap_or_else(|| panic!("no task {title}: {added}"))
        .clone();
    let id = t["id"].as_str().unwrap().to_string();
    call(a, "set_active", json!({"id": id, "active": true}));
    id
}

fn need<'a>(detail: &'a Value, supply: &str) -> &'a Value {
    detail["needs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["supply"] == supply)
        .unwrap_or_else(|| panic!("no need {supply}: {}", detail["needs"]))
}

fn lines(shop: &Value) -> Vec<(String, String, u64, String)> {
    shop["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| {
            g["lines"].as_array().unwrap().iter().map(|l| {
                (
                    g["label"].as_str().unwrap().to_string(),
                    l["name"].as_str().unwrap().to_string(),
                    l["qty"].as_u64().unwrap(),
                    l["status"].as_str().unwrap().to_string(),
                )
            })
        })
        .collect()
}

#[test]
fn every_bundled_need_is_a_known_kind() {
    let lib = housewright_api::bundled_library().unwrap();
    let v = housewright_api::supplies::vocabulary();
    for id in lib.ids() {
        for t in lib.resolve(id).unwrap().tasks {
            for n in t.needs.unwrap_or_default() {
                n.validate(v)
                    .unwrap_or_else(|e| panic!("{id}/{}: {e}", t.key));
            }
        }
    }
}

#[test]
fn the_owners_example() {
    let (mut a, _) = setup();
    let id = task(
        &mut a,
        "windows-doors",
        json!({}),
        "Clean and lubricate window and door tracks",
    );
    // Nothing recorded yet: need to buy; the rag is a usual household thing.
    let d = call(&mut a, "task", json!({"id": id}));
    assert_eq!(need(&d, "silicone-lubricant")["status"], "buy");
    assert_eq!(need(&d, "rags")["status"], "check");

    // The suggestion while typing, then the record.
    let s = call(
        &mut a,
        "supply_suggest",
        json!({"query": "WD-40 Specialist Silicone"}),
    );
    assert_eq!(s[0]["supply"], "silicone-lubricant");
    let sup = call(
        &mut a,
        "save_supply",
        json!({"name": "WD-40 Specialist Silicone", "types": ["silicone-lubricant"], "location": "garage shelf"}),
    );
    let d = call(&mut a, "task", json!({"id": id}));
    let n = need(&d, "silicone-lubricant");
    assert_eq!(n["status"], "have");
    assert_eq!(n["have"][0]["location"], "garage shelf");
    assert_eq!(n["have"][0]["name"], "WD-40 Specialist Silicone");

    // Out: need to buy, and on the shopping list under the hardware store
    // (the task is due in spring, so look far enough ahead).
    call(
        &mut a,
        "update_supply",
        json!({"id": sup["id"], "status": "out"}),
    );
    let d = call(&mut a, "task", json!({"id": id}));
    let n = need(&d, "silicone-lubricant");
    assert_eq!(
        (n["status"].as_str(), n["out"].as_bool()),
        (Some("buy"), Some(true))
    );
    let shop = call(&mut a, "shopping_list", json!({"days": 120}));
    assert!(
        lines(&shop).contains(&(
            "Hardware store".into(),
            "Silicone lubricant".into(),
            1,
            "buy".into()
        )),
        "{shop}"
    );
}

#[test]
fn the_furnace_filter_size_comes_from_the_thing() {
    let (mut a, _) = setup();
    let id = task(
        &mut a,
        "hvac-air-filter",
        json!({"filter_size": "16x25x1"}),
        "Check and replace the furnace filter",
    );
    let d = call(&mut a, "task", json!({"id": id}));
    assert_eq!(need(&d, "furnace-filter")["name"], "Furnace filter 16x25x1");
    let shop = call(&mut a, "shopping_list", json!({}));
    assert_eq!(shop["days"], 21);
    let l = lines(&shop);
    assert!(
        l.contains(&(
            "Hardware store".into(),
            "Furnace filter 16x25x1".into(),
            1,
            "buy".into()
        )),
        "{l:?}"
    );
    // A 20x25x1 on the shelf does not count.
    call(
        &mut a,
        "save_supply",
        json!({"name": "Big filters", "types": ["furnace-filter"], "attr": "20x25x1", "count": 4}),
    );
    let shop = call(&mut a, "shopping_list", json!({}));
    assert!(lines(&shop).iter().any(|x| x.1 == "Furnace filter 16x25x1"));

    // Bought at the store: now in the inventory with a count of one.
    let b = call(
        &mut a,
        "shopping_bought",
        json!({"key": "furnace-filter|16x25x1", "qty": 2, "location": "basement shelf"}),
    );
    assert_eq!(b["created"], true);
    assert_eq!(b["supply"]["count"], 2);
    assert_eq!(b["supply"]["attr"], "16x25x1");
    let shop = call(&mut a, "shopping_list", json!({}));
    assert!(!lines(&shop).iter().any(|x| x.1 == "Furnace filter 16x25x1"));
    let d = call(&mut a, "task", json!({"id": id}));
    let n = need(&d, "furnace-filter");
    assert_eq!(n["status"], "have");
    assert_eq!(n["have"][0]["location"], "basement shelf");

    // Done: "used up 1 x 16x25x1" is offered, and taking it counts down.
    let done = call(&mut a, "complete", json!({"id": id}));
    let offer = &done["supplies"][0];
    assert_eq!(offer["offer"], "use");
    assert_eq!(offer["qty"], 1);
    call(
        &mut a,
        "use_supplies",
        json!({"uses": [{"id": offer["supply_id"], "qty": 1}]}),
    );
    let inv = call(&mut a, "tools_supplies", json!({}));
    let f = inv["supplies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["attr"] == "16x25x1")
        .unwrap();
    assert_eq!(f["count"], 1);

    // Undo of a purchase puts the record back as it was.
    let b = call(
        &mut a,
        "shopping_bought",
        json!({"key": "furnace-filter|16x25x1"}),
    );
    assert_eq!(b["supply"]["count"], 2);
    call(
        &mut a,
        "shopping_undo",
        json!({"supply_id": b["supply"]["id"], "before": b["before"]}),
    );
    let inv = call(&mut a, "tools_supplies", json!({}));
    assert!(
        inv["supplies"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["attr"] == "16x25x1" && s["count"] == 1)
    );
}

#[test]
fn two_tasks_share_one_line_and_counts_add_up() {
    let (mut a, _) = setup();
    let t1 = task(
        &mut a,
        "hvac-air-filter",
        json!({"filter_size": "16x25x1"}),
        "Check and replace the furnace filter",
    );
    let _t2 = task(
        &mut a,
        "hvac-air-filter",
        json!({"filter_size": "16 x 25 x 1"}),
        "Check and replace the furnace filter",
    );
    call(
        &mut a,
        "save_supply",
        json!({"name": "Filters", "types": ["furnace-filter"], "attr": "16x25x1", "count": 1}),
    );
    // Each task alone is covered (the last one); together, one short.
    let d = call(&mut a, "task", json!({"id": t1}));
    assert_eq!(need(&d, "furnace-filter")["status"], "low");
    assert_eq!(need(&d, "furnace-filter")["last_one"], true);
    let shop = call(&mut a, "shopping_list", json!({}));
    let f = shop["groups"][0]["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["supply"] == "furnace-filter")
        .unwrap()
        .clone();
    assert_eq!(f["qty"], 1);
    assert_eq!(f["status"], "buy");
    assert_eq!(f["tasks"].as_array().unwrap().len(), 2);
}

#[test]
fn next_hardware_store_trip_waits_for_the_purchase() {
    let (mut a, clock) = setup();
    let id = task(
        &mut a,
        "hvac-air-filter",
        json!({"filter_size": "16x25x1"}),
        "Check and replace the furnace filter",
    );
    let card = call(&mut a, "snooze_store_trip", json!({"id": id}));
    assert_eq!(card["state"], "snoozed");
    let d = call(&mut a, "task", json!({"id": id}));
    assert_eq!(d["waiting_for_store"], true);
    let shop = call(&mut a, "shopping_list", json!({"days": 1}));
    assert_eq!(shop["waiting"][0]["task_id"], id.as_str());
    assert!(lines(&shop).iter().any(|x| x.1 == "Furnace filter 16x25x1"));

    // A day later the filter is bought: the task comes back today, and the
    // early return does not count as another snooze.
    clock.advance(DAY_MS);
    let b = call(
        &mut a,
        "shopping_bought",
        json!({"key": "furnace-filter|16x25x1"}),
    );
    assert_eq!(b["released"][0], "Check and replace the furnace filter");
    let d = call(&mut a, "task", json!({"id": id}));
    assert_eq!(d["waiting_for_store"], false);
    assert_ne!(d["card"]["state"], "snoozed");
    assert_eq!(d["card"]["snooze_count"], 1);

    // Without a purchase it still comes back after 30 days.
    let id2 = task(
        &mut a,
        "windows-doors",
        json!({}),
        "Check window and door weatherstripping",
    );
    call(&mut a, "snooze_store_trip", json!({"id": id2}));
    clock.advance(31 * DAY_MS);
    let d = call(&mut a, "task", json!({"id": id2}));
    assert_eq!(d["waiting_for_store"], false);
    assert_ne!(d["card"]["state"], "snoozed");
}

#[test]
fn reminders_name_at_most_two_missing_things() {
    let (mut a, _) = setup();
    let id = task(
        &mut a,
        "hvac-air-filter",
        json!({"filter_size": "16x25x1"}),
        "Check and replace the furnace filter",
    );
    let t = call(&mut a, "test_reminder", json!({"task_id": id}));
    assert!(
        t["body"]
            .as_str()
            .unwrap()
            .contains("You'll need a 16x25x1 furnace filter."),
        "{t}"
    );
    let plan = call(&mut a, "reminder_plan", json!({"horizon_days": 60}));
    let r = plan
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["task_id"] == id.as_str())
        .unwrap();
    assert!(
        r["body"]
            .as_str()
            .unwrap()
            .contains("You'll need a 16x25x1 furnace filter."),
        "{r}"
    );
    // Recorded and then run out: "you're out".
    call(
        &mut a,
        "save_supply",
        json!({"name": "Filters", "types": ["furnace-filter"], "attr": "16x25x1", "count": 0}),
    );
    let t = call(&mut a, "test_reminder", json!({"task_id": id}));
    assert!(
        t["body"]
            .as_str()
            .unwrap()
            .contains("16x25x1 furnace filter (you're out)."),
        "{t}"
    );
    // Bought: the clause goes away.
    call(
        &mut a,
        "shopping_bought",
        json!({"key": "furnace-filter|16x25x1"}),
    );
    let t = call(&mut a, "test_reminder", json!({"task_id": id}));
    assert!(!t["body"].as_str().unwrap().contains("You'll need"), "{t}");
}

#[test]
fn running_low_is_offered_after_done_and_shown() {
    let (mut a, _) = setup();
    let id = task(
        &mut a,
        "windows-doors",
        json!({}),
        "Clean and lubricate window and door tracks",
    );
    let s = call(
        &mut a,
        "save_supply",
        json!({"name": "Silicone spray", "types": ["silicone-lubricant"]}),
    );
    let done = call(&mut a, "complete", json!({"id": id}));
    let offer = done["supplies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["supply_id"] == s["id"])
        .unwrap()
        .clone();
    assert_eq!(offer["offer"], "low");
    call(&mut a, "use_supplies", json!({"low": [s["id"]]}));
    let d = call(&mut a, "task", json!({"id": id}));
    assert_eq!(need(&d, "silicone-lubricant")["status"], "low");
}

#[test]
fn checks_on_input() {
    let (mut a, _) = setup();
    assert!(
        a.call("save_supply", json!({"name": " ", "types": []}))
            .is_err()
    );
    assert!(
        a.call("save_supply", json!({"name": "x", "types": ["nope"]}))
            .is_err()
    );
    assert!(a.call("set_shopping_days", json!({"days": 0})).is_err());
    call(&mut a, "set_shopping_days", json!({"days": 35}));
    assert_eq!(
        call(&mut a, "tools_supplies", json!({}))["shopping_days"],
        35
    );
    assert!(a.call("shopping_bought", json!({"key": "nope|1"})).is_err());
    let types = call(&mut a, "supply_types", json!({}));
    assert!(types["types"].as_array().unwrap().len() >= 60);
    assert_eq!(types["stores"][0]["label"], "Hardware store");
}

#[test]
fn supplies_survive_export_and_a_version_9_file_imports() {
    let (mut a, _) = setup();
    call(
        &mut a,
        "save_supply",
        json!({"name": "WD-40 Specialist Silicone", "types": ["silicone-lubricant"], "location": "garage shelf"}),
    );
    call(&mut a, "set_shopping_days", json!({"days": 28}));
    let e = housewright_core::export::export(a.store()).unwrap();
    assert_eq!(e.version, housewright_core::export::EXPORT_VERSION);
    let text = housewright_core::export::to_json(&e).unwrap();
    let back = housewright_core::export::from_json(&text).unwrap();
    let mut fresh = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    housewright_core::export::import(&mut fresh, &back, None).unwrap();
    let s: Vec<housewright_core::supplies::Supply> = fresh.list().unwrap();
    assert_eq!(s[0].location.as_deref(), Some("garage shelf"));

    // An older file (version 9, no supplies) imports and has none.
    let mut v: Value = serde_json::from_str(&text).unwrap();
    v["version"] = json!(9);
    v["entities"].as_object_mut().unwrap().remove("supply");
    v.as_object_mut().unwrap().remove("operations");
    for h in v["entities"]["household"].as_array_mut().unwrap() {
        h["data"].as_object_mut().unwrap().remove("shopping_days");
    }
    let old = housewright_core::export::from_json(&v.to_string()).unwrap();
    let mut s9 = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    housewright_core::export::import(&mut s9, &old, None).unwrap();
    assert!(
        s9.list::<housewright_core::supplies::Supply>()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_model_familys_parts_become_the_need() {
    let (mut a, _) = setup();
    let added = call(
        &mut a,
        "add_from_template",
        json!({"template": "range-hood", "values": {"vent_type": "recirculating"},
               "make": "Broan", "model": "MTR1303SS",
               "family": "broan-nutone/under-cabinet-hoods"}),
    );
    let id = added["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["title"] == "Replace the range hood charcoal filter")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let d = call(&mut a, "task", json!({"id": id}));
    let n = need(&d, "charcoal-filter");
    // Three widths of hood, three parts: listed, none guessed.
    assert_eq!(n["options"].as_array().unwrap().len(), 3, "{n}");
    assert!(n["options"][0].as_str().unwrap().contains("S97020466"));
    // A spare of one of them counts.
    call(
        &mut a,
        "save_supply",
        json!({"name": "Hood filters", "types": ["charcoal-filter"], "attr": "S97020465", "count": 2}),
    );
    let d = call(&mut a, "task", json!({"id": id}));
    assert_eq!(need(&d, "charcoal-filter")["status"], "have");
}
