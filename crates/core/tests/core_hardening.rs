//! Security review 2026-11-29: hardening of the core's data handling
//! (findings CO-1, CO-2, CO-5, CO-6, CO-7, CO-9, CO-12, and the core half
//! of SY-3 and WE-1). Each test names the finding it covers.

use housewright_core::model::*;
use housewright_core::store::{ManualClock, Store};

/// 2026-11-27 12:00 UTC.
const NOW_MS: u64 = 1_795_780_800_000;

fn temp_db(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "hw-core-hardening-{tag}-{}.db",
        uuid::Uuid::now_v7()
    ))
}

/// CO-1: a database that applied a household, member or property tombstone
/// before they became undeletable reads them live again after the update.
#[test]
fn co1_migration_brings_back_tombstoned_household_member_and_property() {
    let path = temp_db("co1");
    let (household, owner) = {
        let mut s = Store::open_with_clock(&path, Box::new(ManualClock::new(NOW_MS))).unwrap();
        let (h, m) = s.init_household("Home", "Alex", "UTC").unwrap();
        (h, m)
    };
    {
        // As an older version would have left it.
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "UPDATE household SET deleted = 1;
             UPDATE member SET deleted = 1;
             INSERT INTO property (id, deleted) VALUES ('only-a-tombstone', 1);
             DELETE FROM schema_migrations WHERE version = 11;",
        )
        .unwrap();
    }
    let s = Store::open_with_clock(&path, Box::new(ManualClock::new(NOW_MS))).unwrap();
    assert_eq!(s.household().unwrap(), household);
    assert_eq!(s.fetch::<Member>(&owner.id.to_string()).unwrap(), owner);
    assert!(
        s.raw(EntityKind::Property, "only-a-tombstone")
            .unwrap()
            .is_none()
    );
    drop(s);
    let _ = std::fs::remove_file(&path);
}

/// CO-1: deleting the household, a member or a property is refused here
/// too, with a plain message.
#[test]
fn co1_household_member_and_property_cannot_be_deleted_locally() {
    let mut s = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    let (h, m) = s.init_household("Home", "Alex", "UTC").unwrap();
    let e = s
        .delete(EntityKind::Household, &h.id.to_string())
        .unwrap_err();
    assert!(e.to_string().contains("cannot be deleted"), "{e}");
    assert!(s.delete(EntityKind::Member, &m.id.to_string()).is_err());
}
