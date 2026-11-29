//! File sync against bad records from a member (security review
//! 2026-11-29, finding SY-3).

mod common;

use common::*;
use housewright_core::blobs::{BlobStore, DirBlobs};
use housewright_core::ids::*;
use housewright_core::model::*;
use housewright_sync::Invitee;

/// A member's own attachment record names a thumbnail hash that is not a
/// hash at all. Since the core began checking attachment records (the same
/// review, CO-7), an honest store refuses to write one, and one arriving by
/// sync is refused on every device (`crates/core/tests/core_hardening.rs`,
/// `co7_sy3_we1_malformed_synced_attachments_are_refused`). The client's own
/// skip in `sync_files` stays as a second guard for records stored by
/// earlier builds. Here: the record cannot be made, and file sync between
/// the household's devices carries on as before.
#[test]
fn one_bad_file_hash_does_not_stop_file_sync() {
    let lab = Lab::new("sy3-bad-hash");
    let mut a = lab.device("ana");
    let mut c = lab.device("ana2");
    let mut b = lab.device("ben");
    a.init("Ana");
    a.setup();
    pair(&mut a, &mut c, Invitee::MyDevice);
    pair(
        &mut a,
        &mut b,
        Invitee::NewPerson {
            name: "Ben".into(),
            role: Role::Member,
        },
    );
    b.sync();
    b.room(5, "Shed");
    let bad = Attachment {
        id: AttachmentId(uuid::Uuid::from_u128(77)),
        sha256: "1".repeat(64),
        name: "x.jpg".into(),
        media_type: "image/jpeg".into(),
        size: 10,
        kind: AttachmentKind::Photo,
        about: EntityRef {
            kind: EntityKind::Room,
            id: RoomId(uuid::Uuid::from_u128(5)).to_string(),
        },
        sensitivity: Sensitivity::Normal,
        thumb_sha256: Some("0".into()),
        width: None,
        height: None,
        by: Some(b.store.author().unwrap()),
        at: None,
        source: None,
    };
    assert!(
        b.store.append(&bad).is_err(),
        "a record naming something that is not a hash is refused when written"
    );
    b.sync();
    let photo = a.attach_photo(b"the real photo of the boiler");
    a.sync();

    // Ana's other device keeps its files in folders, which refuse a name
    // that is not a hash.
    let dir = lab.dir.join("ana2-files");
    let mut files = DirBlobs::open(&dir).unwrap();
    let r = c
        .client
        .sync(&mut c.store, &mut files)
        .expect("sync carries on past the bad record");
    assert!(files.has(&photo.sha256).unwrap(), "the real photo arrived");
    assert_eq!(r.rejected_batches, 0, "{r:?}");
    // And again: it does not stick.
    c.client.sync(&mut c.store, &mut files).unwrap();
}
