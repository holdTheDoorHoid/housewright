//! Security review 2026-11-29, finding CO-1: one operation from another
//! device (a faulty one, an old version, or a hostile member) must not stop
//! the app starting, the Today list, an item screen or a new device
//! joining. Each hostile operation is applied the way sync applies it
//! (`apply_synced_ops`), then the screens are opened.

use housewright_api::Api;
use housewright_core::hlc::Hlc;
use housewright_core::ids::{MemberId, OpId};
use housewright_core::model::{EntityKind, Household, Property, Task};
use housewright_core::oplog::{DELETED_FIELD, Op};
use housewright_core::store::{ManualClock, Store};
use serde_json::{Value, json};
use uuid::Uuid;

/// 2026-11-27 12:00 UTC.
const NOW_MS: u64 = 1_795_780_800_000;

fn call(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args)
        .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

/// A household with one thing and its tasks switched on.
fn setup() -> (Api, String) {
    let clock = ManualClock::new(NOW_MS);
    let store = Store::open_in_memory(Box::new(clock.clone())).unwrap();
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
    let item = added["item_id"].as_str().unwrap().to_string();
    for mut t in a.store().list::<Task>().unwrap() {
        t.active = true;
        a.store_mut().put(&t).unwrap();
    }
    (a, item)
}

/// An operation from another member, stamped "now".
fn op(kind: EntityKind, entity: &str, field: &str, value: Value) -> Op {
    Op {
        id: OpId::new(),
        hlc: Hlc {
            wall_ms: NOW_MS,
            counter: 7,
        },
        author: MemberId(Uuid::from_u128(0xbad)),
        kind,
        entity: entity.to_string(),
        field: field.to_string(),
        value,
    }
}

fn hostile_ops(a: &Api) -> Vec<(&'static str, Vec<Op>)> {
    let s = a.store();
    let household = s.meta("household_id").unwrap().unwrap();
    let owner = s.author().unwrap().to_string();
    let property = s.list::<Property>().unwrap()[0].id.to_string();
    let task = s.list::<Task>().unwrap()[0].id.to_string();
    let other = Uuid::now_v7().to_string();
    vec![
        (
            "delete the household",
            vec![op(
                EntityKind::Household,
                &household,
                DELETED_FIELD,
                json!(true),
            )],
        ),
        (
            "household name is a number",
            vec![op(EntityKind::Household, &household, "name", json!(5))],
        ),
        (
            "household time zone is nonsense",
            vec![op(
                EntityKind::Household,
                &household,
                "time_zone",
                json!("Not/AZone"),
            )],
        ),
        (
            "delete the owner's member record",
            vec![op(EntityKind::Member, &owner, DELETED_FIELD, json!(true))],
        ),
        (
            "owner's role is a number",
            vec![op(EntityKind::Member, &owner, "role", json!(7))],
        ),
        (
            "delete the property",
            vec![op(
                EntityKind::Property,
                &property,
                DELETED_FIELD,
                json!(true),
            )],
        ),
        (
            "property time zone is nonsense",
            vec![op(
                EntityKind::Property,
                &property,
                "time_zone",
                json!("Not/AZone"),
            )],
        ),
        (
            "property climate is the wrong type",
            vec![op(EntityKind::Property, &property, "climate", json!("hot"))],
        ),
        (
            "a task points at a property that does not exist",
            vec![op(EntityKind::Task, &task, "property", json!(other))],
        ),
        (
            "a second household record",
            vec![
                op(EntityKind::Household, &other, "id", json!(other)),
                op(EntityKind::Household, &other, "name", json!("Impostor")),
                op(EntityKind::Household, &other, "time_zone", json!("UTC")),
            ],
        ),
    ]
}

#[test]
fn hostile_synced_ops_leave_status_today_items_and_joining_working() {
    let (probe, _) = setup();
    let names: Vec<&str> = hostile_ops(&probe).into_iter().map(|(n, _)| n).collect();
    for (i, name) in names.iter().enumerate() {
        let (mut a, item) = setup();
        let household = a.store().meta("household_id").unwrap().unwrap();
        let before = call(&mut a, "today", Value::Null)["tasks"]
            .as_array()
            .unwrap()
            .len();
        assert!(before > 0, "the setup has tasks due");
        let ops = hostile_ops(&a).swap_remove(i).1;
        a.store_mut().apply_synced_ops(&ops, NOW_MS).unwrap();

        let st = a
            .call("status", Value::Null)
            .unwrap_or_else(|e| panic!("{name}: status failed: {e}"));
        assert_eq!(st["initialized"], true, "{name}");
        assert!(st["household_name"].is_string(), "{name}");
        assert!(st["me"]["id"].is_string(), "{name}");
        let today = a
            .call("today", Value::Null)
            .unwrap_or_else(|e| panic!("{name}: today failed: {e}"));
        assert_eq!(
            today["tasks"].as_array().unwrap().len(),
            before,
            "{name}: Today still lists every task"
        );
        a.call("item", json!({"id": item}))
            .unwrap_or_else(|e| panic!("{name}: item screen failed: {e}"));
        a.call("history", Value::Null)
            .unwrap_or_else(|e| panic!("{name}: history failed: {e}"));
        a.call("export", Value::Null)
            .unwrap_or_else(|e| panic!("{name}: export failed: {e}"));

        // A new device joining gets every operation and takes the real
        // household.
        let mut b = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
        b.apply_synced_ops(&a.store().ops().unwrap(), NOW_MS)
            .unwrap();
        let me = MemberId(Uuid::now_v7());
        let h = b
            .adopt_household(me)
            .unwrap_or_else(|e| panic!("{name}: joining failed: {e}"));
        assert_eq!(h.id.to_string(), household, "{name}");
        // And both devices hold the same state.
        assert_eq!(
            a.store().snapshot().unwrap().entities,
            b.snapshot().unwrap().entities,
            "{name}"
        );
    }
}

#[test]
fn joining_prefers_the_household_the_invitation_names() {
    let (a, _) = setup();
    let other = Uuid::now_v7().to_string();
    let mut b = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    let mut ops = a.store().ops().unwrap();
    ops.push(op(EntityKind::Household, &other, "id", json!(other)));
    ops.push(op(EntityKind::Household, &other, "name", json!("Other")));
    ops.push(op(EntityKind::Household, &other, "time_zone", json!("UTC")));
    b.apply_synced_ops(&ops, NOW_MS).unwrap();
    let want: Household = b.fetch(&other).unwrap();
    let got = b
        .adopt_household_preferring(MemberId(Uuid::now_v7()), Some(want.id))
        .unwrap();
    assert_eq!(got.id, want.id);
}
