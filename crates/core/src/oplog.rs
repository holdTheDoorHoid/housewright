//! The operation log (D-13).
//!
//! Every change is an [`Op`]: `{id, hlc, author, entity kind, entity id, field,
//! value}`. Ops are applied to SQLite by [`crate::store::Store`]; the same ops,
//! in any order and with duplicates, produce the same state on every device.
//!
//! Merge rules:
//!
//! * **Ordinary fields** (any field name not starting with `$`): last writer
//!   wins per field. "Later" is the total order [`OrderKey`]: HLC, then author
//!   id, then op id. A JSON `null` value clears the field.
//! * **`$record`** on append-only kinds (completions, snoozes, meter readings,
//!   attachments, notes): the whole record, written once. A later, different
//!   record for an id that already has one is ignored, whatever clock it
//!   claims (D-104), so nobody can replace someone else's record by
//!   backdating. Ids are random, so honest devices never collide.
//! * **`$deleted`**: a tombstone. Deletes win over every edit, before or after
//!   (an edit cannot resurrect a deleted entity). Completions and snoozes cannot
//!   be deleted; such ops are logged but have no effect.
//! * Field ops aimed at append-only kinds, `$record` aimed at ordinary kinds and
//!   unknown `$` fields are logged and ignored, deterministically.
//! * **Refused** ([`op_problem`]): an op whose value is nested deeper than
//!   [`MAX_VALUE_DEPTH`], or an attachment record whose hashes are not
//!   hashes or whose media type is not one the app makes. Such an op is not applied and not logged,
//!   wherever it comes from (made here, synced or imported). The rule looks
//!   only at the op itself, never at what the device already holds or at
//!   its clock, so every device refuses exactly the same ops and devices
//!   still converge.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::hlc::Hlc;
use crate::ids::{MemberId, OpId};
use crate::model::{ATTACHMENT_MEDIA_TYPES, EntityKind};

/// The field name of a whole-record write on an append-only kind.
pub const RECORD_FIELD: &str = "$record";
/// The field name of a tombstone.
pub const DELETED_FIELD: &str = "$deleted";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Op {
    pub id: OpId,
    pub hlc: Hlc,
    pub author: MemberId,
    pub kind: EntityKind,
    pub entity: String,
    pub field: String,
    pub value: Value,
}

impl Op {
    pub fn order_key(&self) -> OrderKey {
        OrderKey::new(self.hlc, self.author, self.id)
    }
}

/// How deeply a value may nest (an object or list inside another counts
/// one level). The app's deepest values (a completion record's custom
/// values, an inspection's rooms) are under 10 levels. The limit keeps
/// every export and backup readable: the JSON reader stops at 128 levels,
/// and an exported value sits 5 levels down in the file (review finding
/// CO-2).
pub const MAX_VALUE_DEPTH: usize = 32;

/// How deeply `v` nests: 0 for a plain value, 1 for a flat object or list.
/// Walks without recursion, so any value can be measured.
pub fn value_depth(v: &Value) -> usize {
    let mut max = 0;
    let mut stack: Vec<(&Value, usize)> = vec![(v, 0)];
    while let Some((v, d)) = stack.pop() {
        match v {
            Value::Array(a) => stack.extend(a.iter().map(|c| (c, d + 1))),
            Value::Object(o) => stack.extend(o.values().map(|c| (c, d + 1))),
            _ => continue,
        }
        max = max.max(d + 1);
    }
    max
}

/// Why an operation must be refused, or `None` when it may be applied.
/// A pure function of the operation (see the module notes).
pub fn op_problem(op: &Op) -> Option<String> {
    if value_depth(&op.value) > MAX_VALUE_DEPTH {
        return Some(format!(
            "a value nested more than {MAX_VALUE_DEPTH} levels deep"
        ));
    }
    if op.kind == EntityKind::Attachment
        && op.field == RECORD_FIELD
        && let Value::Object(record) = &op.value
    {
        return attachment_problem(record);
    }
    None
}

/// What is wrong with an attachment record, if anything: its file and
/// thumbnail must be named by SHA-256 hashes (file sync and the binder use
/// them as names; review findings SY-3 and CO-7), and its media type must
/// be one the app itself makes (the web app opens a file by this type;
/// review finding WE-1).
pub fn attachment_problem(record: &serde_json::Map<String, Value>) -> Option<String> {
    let is_hash = |v: &Value| v.as_str().is_some_and(crate::blobs::is_hash);
    if !record.get("sha256").is_some_and(is_hash) {
        return Some("an attachment's sha256 must be 64 lowercase hex characters".into());
    }
    if record
        .get("thumb_sha256")
        .is_some_and(|t| !t.is_null() && !is_hash(t))
    {
        return Some("an attachment's thumb_sha256 must be 64 lowercase hex characters".into());
    }
    let media = record.get("media_type").and_then(Value::as_str);
    if !media.is_some_and(|m| ATTACHMENT_MEDIA_TYPES.contains(&m)) {
        return Some(format!(
            "an attachment's media type must be one of {}",
            ATTACHMENT_MEDIA_TYPES.join(", ")
        ));
    }
    None
}

/// The total order used for last-writer-wins: HLC, then author (the tie-break
/// D-13 calls for), then op id (the same member on two devices can, rarely,
/// produce the same HLC). Stored as a fixed-width string whose lexical order is
/// this order.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OrderKey(pub String);

impl OrderKey {
    pub fn new(hlc: Hlc, author: MemberId, id: OpId) -> Self {
        // Hyphenated UUIDs are fixed-width lowercase hex, so this sorts right.
        OrderKey(format!("{hlc}|{author}|{id}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn value_depth_counts_nesting() {
        use serde_json::json;
        assert_eq!(value_depth(&json!(5)), 0);
        assert_eq!(value_depth(&json!({})), 1);
        assert_eq!(value_depth(&json!({"a": [1, {"b": []}]})), 4);
        let mut v = json!(1);
        for _ in 0..MAX_VALUE_DEPTH {
            v = json!([v]);
        }
        assert_eq!(value_depth(&v), MAX_VALUE_DEPTH);
    }

    #[test]
    fn order_key_tie_breaks_on_author_then_op() {
        let h = Hlc {
            wall_ms: 10,
            counter: 0,
        };
        let a1 = MemberId(Uuid::from_u128(1));
        let a2 = MemberId(Uuid::from_u128(2));
        let o1 = OpId(Uuid::from_u128(9));
        let o2 = OpId(Uuid::from_u128(3));
        assert!(OrderKey::new(h, a1, o1) < OrderKey::new(h, a2, o2));
        assert!(OrderKey::new(h, a1, o2) < OrderKey::new(h, a1, o1));
        let later = Hlc {
            wall_ms: 10,
            counter: 1,
        };
        assert!(OrderKey::new(h, a2, o1) < OrderKey::new(later, a1, o2));
    }
}
