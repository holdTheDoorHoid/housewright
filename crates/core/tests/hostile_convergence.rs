//! Security review 2026-11-29: the new refusal rules (undeletable
//! household, members and properties; values nested too deeply; malformed
//! attachment records) depend only on each operation, so devices that
//! receive the same operations in any order, in any batches, through sync
//! or the plain merge, still end in the same state.

use housewright_core::hlc::Hlc;
use housewright_core::ids::{MemberId, OpId};
use housewright_core::model::EntityKind;
use housewright_core::oplog::{DELETED_FIELD, MAX_VALUE_DEPTH, Op, RECORD_FIELD};
use housewright_core::store::{ManualClock, Store};
use proptest::prelude::*;
use serde_json::{Value, json};
use uuid::Uuid;

const NOW_MS: u64 = 1_795_780_800_000;
const HASH: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

fn op(
    n: u128,
    ms: u64,
    author: u128,
    kind: EntityKind,
    entity: &str,
    field: &str,
    value: Value,
) -> Op {
    Op {
        id: OpId(Uuid::from_u128(n)),
        hlc: Hlc {
            wall_ms: NOW_MS + ms,
            counter: 0,
        },
        author: MemberId(Uuid::from_u128(author)),
        kind,
        entity: entity.into(),
        field: field.into(),
        value,
    }
}

fn nested(depth: usize) -> Value {
    let mut v = json!(1);
    for _ in 0..depth {
        v = json!([v]);
    }
    v
}

fn attachment(id: &str, sha: &str, media: &str) -> Value {
    json!({"id": id, "sha256": sha, "name": "f", "media_type": media, "size": 1,
           "kind": "photo", "about": {"kind": "household", "id": "h"}})
}

/// Honest and hostile operations on the same few entities.
fn all_ops() -> Vec<Op> {
    let h = Uuid::from_u128(1).to_string();
    let m = Uuid::from_u128(2).to_string();
    let p = Uuid::from_u128(3).to_string();
    let r = Uuid::from_u128(4).to_string();
    let a1 = Uuid::from_u128(5).to_string();
    let a2 = Uuid::from_u128(6).to_string();
    use EntityKind::*;
    vec![
        op(10, 0, 0xa, Household, &h, "id", json!(h)),
        op(11, 0, 0xa, Household, &h, "name", json!("Home")),
        op(12, 3, 0xb, Household, &h, "name", json!(5)),
        op(13, 4, 0xb, Household, &h, DELETED_FIELD, json!(true)),
        op(14, 1, 0xa, Member, &m, "role", json!("owner")),
        op(15, 5, 0xb, Member, &m, DELETED_FIELD, json!(true)),
        op(16, 2, 0xa, Property, &p, "time_zone", json!("UTC")),
        op(17, 6, 0xb, Property, &p, "time_zone", json!("Not/AZone")),
        op(18, 7, 0xb, Property, &p, DELETED_FIELD, json!(true)),
        op(19, 2, 0xa, Room, &r, "name", json!("Kitchen")),
        op(20, 8, 0xb, Room, &r, "name", nested(MAX_VALUE_DEPTH + 1)),
        op(21, 8, 0xb, Room, &r, "floor", nested(MAX_VALUE_DEPTH)),
        op(22, 9, 0xa, Room, &r, DELETED_FIELD, json!(true)),
        op(
            23,
            1,
            0xb,
            Attachment,
            &a1,
            RECORD_FIELD,
            attachment(&a1, HASH, "text/html"),
        ),
        op(
            24,
            2,
            0xa,
            Attachment,
            &a1,
            RECORD_FIELD,
            attachment(&a1, HASH, "image/jpeg"),
        ),
        op(
            25,
            1,
            0xb,
            Attachment,
            &a2,
            RECORD_FIELD,
            attachment(&a2, "0", "image/jpeg"),
        ),
    ]
}

fn replay(order: &[usize], cuts: &[bool], synced: bool) -> housewright_core::store::Snapshot {
    let ops = all_ops();
    let mut s = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    let mut batch = Vec::new();
    for (i, &k) in order.iter().enumerate() {
        batch.push(ops[k].clone());
        if cuts[i] || i + 1 == order.len() {
            if synced {
                s.apply_synced_ops(&batch, NOW_MS + 60_000).unwrap();
            } else {
                s.apply_remote_ops(&batch).unwrap();
            }
            batch.clear();
        }
    }
    s.snapshot().unwrap()
}

proptest! {
    #[test]
    fn hostile_ops_converge_in_any_order(
        order in Just((0..all_ops().len()).collect::<Vec<_>>()).prop_shuffle(),
        dup in 0..16usize,
        cuts in proptest::collection::vec(any::<bool>(), 17),
        synced in any::<bool>(),
    ) {
        let reference = replay(&(0..all_ops().len()).collect::<Vec<_>>(), &[false; 16], false);
        let mut order = order;
        order.push(dup); // a duplicate delivery
        let got = replay(&order, &cuts, synced);
        prop_assert_eq!(got, reference);
    }
}
