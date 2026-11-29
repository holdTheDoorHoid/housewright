//! Security review 2026-11-29 (CO-1, interface half): when Today has to
//! leave a task out because its status cannot be worked out, it says how
//! many it left out instead of failing or hiding them silently.

use housewright_api::Api;
use housewright_core::model::Task;
use housewright_core::store::{ManualClock, Store};
use serde_json::{Value, json};

/// 2026-11-27 12:00 UTC.
const NOW_MS: u64 = 1_795_780_800_000;

fn call(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args)
        .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

#[test]
fn today_counts_the_tasks_it_could_not_show() {
    let dir = std::env::temp_dir().join(format!("hw-today-skipped-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("hw.db");
    let tasks = {
        let store = Store::open_with_clock(&path, Box::new(ManualClock::new(NOW_MS))).unwrap();
        let mut a = Api::new(store).unwrap();
        call(
            &mut a,
            "init",
            json!({"property_name": "Home", "your_name": "Alex", "time_zone": "America/New_York"}),
        );
        call(
            &mut a,
            "add_from_template",
            json!({"template": "smoke-alarm"}),
        );
        let all = a.store().list::<Task>().unwrap();
        for mut t in all.clone() {
            t.active = true;
            a.store_mut().put(&t).unwrap();
        }
        let today = call(&mut a, "today", Value::Null);
        assert_eq!(today["skipped_tasks"], 0, "nothing is left out normally");
        all.len()
    };
    assert!(tasks > 0);

    // A damaged row (not JSON at all) in the snooze table: every task's
    // status reads that table, so no status can be worked out.
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute(
        "INSERT INTO snooze (id, data) VALUES ('damaged', 'not json')",
        [],
    )
    .unwrap();
    drop(db);

    let store = Store::open_with_clock(&path, Box::new(ManualClock::new(NOW_MS))).unwrap();
    let mut a = Api::new(store).unwrap();
    let today = call(&mut a, "today", Value::Null);
    assert_eq!(today["tasks"].as_array().unwrap().len(), 0);
    assert_eq!(today["skipped_tasks"], tasks as u64);
    std::fs::remove_dir_all(&dir).ok();
}
