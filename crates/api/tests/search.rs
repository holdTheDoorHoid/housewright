//! Search across everything (D-320), through the command surface.

use housewright_api::Api;
use housewright_core::blobs::SqliteBlobs;
use housewright_core::store::{ManualClock, Store};
use serde_json::{Value, json};

/// 2026-11-27 12:00 UTC.
const NOW_MS: u64 = 1_795_780_800_000;

fn call(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args)
        .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

fn titles(v: &Value) -> Vec<(String, String)> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|h| {
            (
                h["kind"].as_str().unwrap().to_string(),
                h["title"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[test]
fn finds_things_jobs_and_people_but_never_a_private_value() {
    let store = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    let mut a = Api::with_blobs(store, Box::new(SqliteBlobs::in_memory().unwrap())).unwrap();
    call(
        &mut a,
        "init",
        json!({"property_name": "Home", "your_name": "Alex", "time_zone": "America/New_York"}),
    );
    let furnace = call(&mut a, "add_from_template", json!({"template": "furnace"}))["item_id"]
        .as_str()
        .unwrap()
        .to_string();
    call(
        &mut a,
        "update_item",
        json!({"id": furnace, "make": "Carrier", "model": "59SC5A060E17",
               "serial": "SN-SECRET-123", "serial_sensitive": true}),
    );
    call(&mut a, "start_small", json!({"item_id": furnace}));
    let task = call(&mut a, "item", json!({"id": furnace}))["tasks"][0].clone();
    call(
        &mut a,
        "complete",
        json!({"id": task["id"], "notes": "Filter part FPR-1900 from the hardware store"}),
    );
    call(
        &mut a,
        "save_contractor",
        json!({"name": "Ana Ruiz", "company": "Ruiz Heating", "trades": ["heating"], "phone": "555-0101"}),
    );

    // A model number finds the thing.
    let r = call(&mut a, "search", json!({"q": "59sc5a"}));
    assert!(titles(&r).iter().any(|(k, _)| k == "thing"), "{r:#}");
    // A part number typed after Done finds the job; words in any order.
    let r = call(&mut a, "search", json!({"q": "fpr-1900 filter"}));
    let hit = &r[0];
    assert_eq!(hit["kind"], "job", "{r:#}");
    assert_eq!(
        hit["open"],
        format!("task/{}", task["id"].as_str().unwrap())
    );
    // A trade finds the contractor.
    let r = call(&mut a, "search", json!({"q": "HEATING ruiz"}));
    assert!(
        titles(&r).contains(&("contractor".into(), "Ruiz Heating".into())),
        "{r:#}"
    );
    // A private serial number is never searched.
    let r = call(&mut a, "search", json!({"q": "SN-SECRET"}));
    assert_eq!(r, json!([]));
    // One letter is not a search.
    assert_eq!(call(&mut a, "search", json!({"q": "a"})), json!([]));
}
