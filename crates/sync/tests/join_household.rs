//! Review finding CO-1 (joining is steerable): a member who plants a
//! second household record, backdated so it sorts first, must not steer a
//! newly joining or restoring device to it. The invitation (and the anchor
//! sealed with the recovery key) names the real household.

mod common;

use common::*;
use housewright_core::hlc::Hlc;
use housewright_core::ids::{MemberId, OpId};
use housewright_core::model::EntityKind;
use housewright_core::oplog::Op;
use housewright_core::store::{ManualClock, Store};
use housewright_sync::Invitee;
use serde_json::json;

/// The planted household's operations, written in `author`'s name with a
/// clock from 1970, so they come first in merge order.
fn planted(author: MemberId, id: &str) -> Vec<Op> {
    ["id", "name", "time_zone"]
        .into_iter()
        .zip([json!(id), json!("Impostor"), json!("UTC")])
        .enumerate()
        .map(|(i, (field, value))| Op {
            id: OpId::new(),
            hlc: Hlc {
                wall_ms: 1_000,
                counter: i as u32,
            },
            author,
            kind: EntityKind::Household,
            entity: id.to_string(),
            field: field.to_string(),
            value,
        })
        .collect()
}

#[test]
fn a_new_device_adopts_the_household_its_invitation_names() {
    let lab = Lab::new("join-household");
    let mut a = lab.device("ana");
    a.init("Ana");
    let key = a.setup();
    let real = a.store.household().unwrap().id;

    // A hostile device of the household plants a second, older-looking
    // household record and sends it.
    let mut b = lab.device("ben");
    pair(&mut a, &mut b, Invitee::MyDevice);
    let other = uuid::Uuid::now_v7().to_string();
    let author = b.store.author().unwrap();
    b.store.apply_remote_ops(&planted(author, &other)).unwrap();
    b.sync();
    a.sync();
    assert_eq!(a.store.household().unwrap().id, real, "A keeps its own");

    // A new device joins.
    let mut c = lab.device("cleo");
    pair(&mut a, &mut c, Invitee::MyDevice);
    assert_eq!(c.store.household().unwrap().id, real);
    assert_eq!(c.store.household().unwrap().name, "Our home");

    // The plant really would have steered it without the invitation's id.
    let mut blind = Store::open_in_memory(Box::new(ManualClock::new(0))).unwrap();
    blind
        .apply_synced_ops(&c.store.ops().unwrap(), u64::MAX / 2)
        .unwrap();
    let chosen = blind.adopt_household(MemberId::new()).unwrap();
    assert_eq!(
        chosen.id.to_string(),
        other,
        "the planted record sorts first; this test means something"
    );

    // Restoring with the recovery key (its anchor names the household).
    let mut fresh = lab.device("fresh");
    fresh
        .client
        .restore(&mut fresh.store, &mut fresh.blobs, URL, &key, "New phone")
        .unwrap();
    assert_eq!(fresh.store.household().unwrap().id, real);
}
