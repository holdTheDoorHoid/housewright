//! Bringing old records in from a spreadsheet (D-318), end to end through
//! the command surface: preview, import, and importing the same file again.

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

fn setup() -> Api {
    let store = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    let mut a = Api::with_blobs(store, Box::new(SqliteBlobs::in_memory().unwrap())).unwrap();
    call(
        &mut a,
        "init",
        json!({"property_name": "Home", "your_name": "Alex", "time_zone": "America/New_York"}),
    );
    a
}

#[test]
fn a_notebook_comes_in_as_completions_and_dated_notes() {
    let mut a = setup();
    let item = call(
        &mut a,
        "add_from_template",
        json!({"template": "smoke-alarm"}),
    )["item_id"]
        .as_str()
        .unwrap()
        .to_string();
    call(&mut a, "start_small", json!({"item_id": item}));
    let detail = call(&mut a, "item", json!({"id": item}));
    let thing = detail["row"]["name"].as_str().unwrap().to_string();
    let task = detail["tasks"][0].clone();
    let title = task["title"].as_str().unwrap().to_string();

    // As a person would type it: their own column names and date styles,
    // the task title in lower case without "the".
    let loose = title.to_lowercase().replace("the ", "");
    let csv = format!(
        "When,Job,Appliance,Cost,Vendor\n\
         3/14/2026,{loose},{thing},12.50,Hardware store\n\
         2009-06,Replaced the pressure tank,{thing},640,Joe's Well Service\n\
         March 2015,Roof inspected after the storm,,,\n\
         someday,Cleaned gutters,,,\n\
         3/14/2026,{loose},{thing},,\n"
    );
    let p = call(&mut a, "history_import_preview", json!({"csv": csv}));
    assert_eq!(p["completions"], 1, "{p:#}");
    assert_eq!(p["notes"], 2, "{p:#}");
    assert_eq!(p["skipped"], 1);
    assert_eq!(
        p["already"], 1,
        "the same job twice in one file counts once"
    );
    let rows = p["rows"].as_array().unwrap();
    assert_eq!(rows[0]["outcome"]["kind"], "completion");
    assert_eq!(rows[0]["outcome"]["task_title"], title.as_str());
    assert_eq!(rows[1]["outcome"]["kind"], "note_on_thing");
    assert_eq!(rows[2]["outcome"]["kind"], "note_on_house");
    assert!(
        rows[3]["outcome"]["reason"]
            .as_str()
            .unwrap()
            .contains("date")
    );
    assert_eq!(p["extra_columns"], json!(["Vendor"]));
    // A preview writes nothing.
    let before = call(&mut a, "item", json!({"id": item}));
    assert_eq!(
        before["history"].as_array().map(Vec::len),
        detail["history"].as_array().map(Vec::len)
    );

    let done = call(&mut a, "history_import", json!({"csv": csv}));
    assert_eq!(
        done,
        json!({"completions": 1, "notes": 2, "already": 1, "skipped": 1})
    );

    // The completion is dated 2026-03-14 and carries its cost.
    let t = call(&mut a, "task", json!({"id": task["id"]}));
    assert_eq!(t["card"]["last_done"], "2026-03-14", "{t:#}");
    let costs = call(&mut a, "costs", json!({"year": 2026}));
    assert!(costs.to_string().contains("1250"), "{costs}");

    // The same file again records nothing twice.
    let again = call(&mut a, "history_import_preview", json!({"csv": csv}));
    assert_eq!(again["completions"], 0, "{again:#}");
    assert_eq!(again["notes"], 0);
    assert_eq!(again["already"], 4);
}

#[test]
fn a_file_without_named_columns_is_refused_plainly() {
    let mut a = setup();
    let e = a
        .call(
            "history_import_preview",
            json!({"csv": "2026-03-14,filter\n"}),
        )
        .unwrap_err();
    assert!(
        e.message.contains("first row must name the columns"),
        "{}",
        e.message
    );
}
