//! The owner's decision of 2026-11-29: reminder text can be hidden on the
//! lock screen, per device, off by default. The core says, for each
//! reminder in the plan it hands the phone, what may be shown there.

use housewright_api::{Api, LOCK_SCREEN_BODY, LOCK_SCREEN_TITLE};
use housewright_core::store::{ManualClock, Store};
use serde_json::{Value, json};

/// 2026-11-27 12:00 UTC.
const NOW_MS: u64 = 1_795_780_800_000;

fn call(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args)
        .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

/// A household with a smoke alarm switched on and done today, so its
/// next reminders lie ahead.
fn setup() -> Api {
    let store = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    let mut a = Api::new(store).unwrap();
    call(
        &mut a,
        "init",
        json!({"property_name": "Home", "your_name": "Alex", "time_zone": "America/New_York"}),
    );
    let added = call(
        &mut a,
        "add_from_template",
        json!({"template": "smoke-alarm"}),
    );
    call(&mut a, "start_small", json!({"item_id": added["item_id"]}));
    for t in call(&mut a, "today", Value::Null)["tasks"]
        .as_array()
        .unwrap()
        .clone()
    {
        call(&mut a, "complete", json!({"id": t["id"]}));
    }
    a
}

fn plan(a: &mut Api) -> Vec<Value> {
    call(a, "reminder_plan", json!({"horizon_days": 400}))
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn reminders_show_in_full_unless_this_device_hides_them() {
    let mut a = setup();
    // Off by default: exactly as before, no lock-screen text at all.
    assert_eq!(call(&mut a, "lock_screen_hidden", Value::Null), false);
    let before = plan(&mut a);
    assert!(!before.is_empty());
    for r in &before {
        assert!(r.get("public").is_none(), "{r}");
        assert!(!r["title"].as_str().unwrap().is_empty());
    }
    let test = call(&mut a, "test_reminder", json!({"in_seconds": 30}));
    assert!(test.get("public").is_none());

    // Switched on: every reminder carries only the plain line, and still
    // its task, time and full text (shown after unlocking on Android; the
    // buttons still need the task).
    assert_eq!(
        call(&mut a, "set_lock_screen_hidden", json!({"hidden": true})),
        true
    );
    let hidden = plan(&mut a);
    assert_eq!(hidden.len(), before.len());
    for (h, b) in hidden.iter().zip(&before) {
        assert_eq!(h["public"]["title"], LOCK_SCREEN_TITLE);
        assert_eq!(h["public"]["body"], LOCK_SCREEN_BODY);
        for k in ["task_id", "kind", "at_ms", "title", "body"] {
            assert_eq!(h[k], b[k], "{k}");
        }
        let shown = h["public"].to_string();
        assert!(!shown.contains(b["title"].as_str().unwrap()));
    }
    let test = call(&mut a, "test_reminder", json!({"in_seconds": 30}));
    assert_eq!(test["public"]["body"], LOCK_SCREEN_BODY);

    // Off again: back to exactly the plan as it was.
    call(&mut a, "set_lock_screen_hidden", json!({"hidden": false}));
    assert_eq!(plan(&mut a), before);
}

#[test]
fn the_setting_stays_on_this_device() {
    let mut a = setup();
    call(&mut a, "set_lock_screen_hidden", json!({"hidden": true}));
    // Not in the export, so neither a backup nor sync carries it.
    let export = call(&mut a, "export", Value::Null)["json"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(!export.contains("lock_screen"));
    assert!(
        a.store()
            .ops()
            .unwrap()
            .iter()
            .all(|op| !op.field.contains("lock_screen"))
    );
}
