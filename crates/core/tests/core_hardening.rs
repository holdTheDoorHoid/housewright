//! Security review 2026-11-29: hardening of the core's data handling
//! (findings CO-1, CO-2, CO-5, CO-6, CO-7, CO-9, CO-12, and the core half
//! of SY-3 and WE-1). Each test names the finding it covers.

use housewright_core::backup;
use housewright_core::blobs::MemoryBlobs;
use housewright_core::export;
use housewright_core::hlc::Hlc;
use housewright_core::ids::{MemberId, OpId};
use housewright_core::model::*;
use housewright_core::oplog::{MAX_VALUE_DEPTH, Op};
use housewright_core::store::{ManualClock, Store};
use serde_json::{Value, json};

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
             DELETE FROM schema_migrations WHERE version >= 11;
             DROP TABLE notify_channel;",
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
    remove_db(&path);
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

fn remove_db(path: &std::path::Path) {
    for ext in ["", "-wal", "-shm"] {
        let mut p = path.as_os_str().to_owned();
        p.push(ext);
        let _ = std::fs::remove_file(p);
    }
}

fn nested(depth: usize) -> Value {
    let mut v = json!("x");
    for _ in 0..depth {
        v = json!([v]);
    }
    v
}

fn household_store() -> (Store, Household) {
    let mut s = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    let (h, _) = s.init_household("Home", "Alex", "UTC").unwrap();
    (s, h)
}

/// An operation from another member, stamped "now".
fn remote(kind: EntityKind, entity: &str, field: &str, value: Value) -> Op {
    Op {
        id: OpId::new(),
        hlc: Hlc {
            wall_ms: NOW_MS,
            counter: 9,
        },
        author: MemberId(uuid::Uuid::from_u128(0xbad)),
        kind,
        entity: entity.to_string(),
        field: field.to_string(),
        value,
    }
}

/// CO-2: a value nested 124 deep (which syncs, but makes every later
/// backup unreadable) is refused when it arrives; the backup written
/// afterwards restores.
#[test]
fn co2_deeply_nested_synced_value_is_refused_and_backups_restore() {
    let (mut s, h) = household_store();
    let id = uuid::Uuid::now_v7().to_string();
    let ops = vec![
        remote(EntityKind::Room, &id, "name", json!("Hidden")),
        remote(EntityKind::Room, &id, "junk", nested(124)),
        remote(EntityKind::Room, &id, "ok", nested(MAX_VALUE_DEPTH - 1)),
        remote(
            EntityKind::Household,
            &h.id.to_string(),
            "x",
            nested(MAX_VALUE_DEPTH),
        ),
    ];
    let r = s.apply_synced_ops(&ops, NOW_MS).unwrap();
    assert_eq!(r.rejected, 1);
    assert_eq!(r.applied, 3);
    let raw = s.raw(EntityKind::Room, &id).unwrap().unwrap();
    assert!(!raw.data.contains_key("junk"));
    assert!(raw.data.contains_key("ok"));

    let zip = backup::write(&s, &MemoryBlobs::default()).unwrap();
    let mut fresh = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    backup::restore(&mut fresh, &mut MemoryBlobs::default(), &zip).unwrap();
    assert_eq!(
        fresh.snapshot().unwrap().entities,
        s.snapshot().unwrap().entities
    );
}

/// CO-2: the same rule applies to a file imported without history (each
/// entity is written as new local changes).
#[test]
fn co2_deeply_nested_value_in_an_import_is_refused() {
    let (s, _) = household_store();
    let mut e = export::export(&s).unwrap();
    e.operations.clear();
    let room = json!({"id": uuid::Uuid::now_v7().to_string(), "property": uuid::Uuid::now_v7().to_string(),
        "name": "Deep", "junk": nested(MAX_VALUE_DEPTH + 1)});
    e.entities.insert(
        EntityKind::Room,
        vec![serde_json::from_value(json!({"id": room["id"], "data": room})).unwrap()],
    );
    let mut fresh = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    let err = export::import(&mut fresh, &e, None).unwrap_err();
    assert!(err.to_string().contains("levels deep"), "{err}");
}

/// CO-2: a backup that could not be restored (a value stored before the
/// limit, too deep for the reader) is reported when it is made.
#[test]
fn co2_backup_that_would_not_restore_is_reported_at_once() {
    let path = temp_db("co2");
    {
        let mut s = Store::open_with_clock(&path, Box::new(ManualClock::new(NOW_MS))).unwrap();
        s.init_household("Home", "Alex", "UTC").unwrap();
    }
    {
        // As a value accepted before the limit would sit in the database.
        let c = rusqlite::Connection::open(&path).unwrap();
        let data = json!({"name": "Deep", "junk": nested(124)}).to_string();
        c.execute(
            "INSERT INTO room (id, data) VALUES ('deep-room', ?1)",
            [data],
        )
        .unwrap();
    }
    let s = Store::open_with_clock(&path, Box::new(ManualClock::new(NOW_MS))).unwrap();
    let err = backup::write(&s, &MemoryBlobs::default()).unwrap_err();
    assert!(err.to_string().contains("would not restore"), "{err}");
    let err = export::to_json(&export::export(&s).unwrap()).unwrap_err();
    assert!(err.to_string().contains("would not restore"), "{err}");
    drop(s);
    remove_db(&path);
}

fn attachment_record(id: &str, about: &str, sha: &str, thumb: Option<&str>, media: &str) -> Value {
    let mut v = json!({
        "id": id, "sha256": sha, "name": "Furnace receipt.pdf", "media_type": media,
        "size": 10, "kind": "receipt", "about": {"kind": "household", "id": about},
    });
    if let Some(t) = thumb {
        v["thumb_sha256"] = json!(t);
    }
    v
}

const HASH: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

/// CO-7, SY-3, WE-1: an attachment record from another device whose hashes
/// are not hashes, or whose media type is not one the app makes, is
/// refused; a genuine one is kept. Devices applying them in either order
/// end the same.
#[test]
fn co7_sy3_we1_malformed_synced_attachments_are_refused() {
    let (mut a, h) = household_store();
    let hid = h.id.to_string();
    let rec = |sha: &str, thumb: Option<&str>, media: &str| {
        let id = uuid::Uuid::now_v7().to_string();
        let v = attachment_record(&id, &hid, sha, thumb, media);
        (
            id.clone(),
            remote(EntityKind::Attachment, &id, "$record", v),
        )
    };
    let bad = [
        rec("x", None, "image/jpeg"),
        rec(HASH, Some("0"), "image/jpeg"),
        rec(HASH, None, "text/html"),
        rec(HASH, None, "image/svg+xml"),
        rec(HASH, None, "application/xhtml+xml"),
        rec(HASH, None, "application/vnd.android.package-archive"),
    ];
    let good = rec(HASH, Some(HASH), "image/jpeg");
    let mut ops: Vec<Op> = bad.iter().map(|(_, o)| o.clone()).collect();
    ops.push(good.1.clone());
    let r = a.apply_synced_ops(&ops, NOW_MS).unwrap();
    assert_eq!((r.applied, r.rejected), (1, bad.len()));
    let kept: Vec<Attachment> = a.list().unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].id.to_string(), good.0);
    for (id, _) in &bad {
        assert!(a.raw(EntityKind::Attachment, id).unwrap().is_none());
    }

    // Another device getting the same ops the other way round.
    let mut b = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    let mut all = a.ops().unwrap();
    all.extend(ops.iter().cloned());
    all.reverse();
    b.apply_synced_ops(&all, NOW_MS).unwrap();
    assert_eq!(a.snapshot().unwrap(), b.snapshot().unwrap());
}

/// WE-1: an HTML "attachment" in an imported file never lands either.
#[test]
fn we1_html_attachment_in_an_imported_file_never_lands() {
    let (s, h) = household_store();
    let mut e = export::export(&s).unwrap();
    let id = uuid::Uuid::now_v7().to_string();
    let v = attachment_record(&id, &h.id.to_string(), HASH, None, "text/html");
    e.operations
        .push(remote(EntityKind::Attachment, &id, "$record", v.clone()));
    e.entities.insert(
        EntityKind::Attachment,
        vec![serde_json::from_value(json!({"id": id, "data": v})).unwrap()],
    );
    let mut fresh = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    // The rest of the file imports; the record is left out (CO-6).
    let r = export::import(&mut fresh, &e, None).unwrap();
    assert_eq!(r.refused, 1);
    assert!(fresh.list::<Attachment>().unwrap().is_empty());
    assert!(fresh.raw(EntityKind::Attachment, &id).unwrap().is_none());

    // Written without history, it is refused outright.
    e.operations.clear();
    let mut fresh = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    let err = export::import(&mut fresh, &e, None).unwrap_err();
    assert!(err.to_string().contains("media type"), "{err}");
}

/// SY-3: an attachment stored before records were checked, naming a file
/// by something that is not a hash, no longer reaches file sync or the
/// backup.
#[test]
fn sy3_old_bad_attachment_hashes_are_not_referenced() {
    let path = temp_db("sy3");
    let hid = {
        let mut s = Store::open_with_clock(&path, Box::new(ManualClock::new(NOW_MS))).unwrap();
        s.init_household("Home", "Alex", "UTC")
            .unwrap()
            .0
            .id
            .to_string()
    };
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        let id = uuid::Uuid::now_v7().to_string();
        let v = attachment_record(&id, &hid, "0", Some(HASH), "image/jpeg");
        c.execute(
            "INSERT INTO attachment (id, data) VALUES (?1, ?2)",
            [id, v.to_string()],
        )
        .unwrap();
    }
    let s = Store::open_with_clock(&path, Box::new(ManualClock::new(NOW_MS))).unwrap();
    assert_eq!(s.list::<Attachment>().unwrap().len(), 1);
    let refs = housewright_core::blobs::referenced(&s).unwrap();
    assert_eq!(refs.into_iter().collect::<Vec<_>>(), vec![HASH.to_string()]);
    backup::write(&s, &MemoryBlobs::default()).unwrap();
    drop(s);
    remove_db(&path);
}

/// One zip entry: its name and what writes its contents.
type Entry<'a> = (&'a str, &'a dyn Fn(&mut dyn std::io::Write));

fn zip_of(entries: &[Entry<'_>]) -> Vec<u8> {
    use zip::write::SimpleFileOptions;
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    for (name, write) in entries {
        zw.start_file(*name, opts).unwrap();
        write(&mut zw);
    }
    zw.finish().unwrap().into_inner()
}

fn zeros(n: usize) -> impl Fn(&mut dyn std::io::Write) {
    move |w: &mut dyn std::io::Write| {
        let chunk = vec![0u8; 1 << 20];
        let mut left = n;
        while left > 0 {
            let k = left.min(chunk.len());
            w.write_all(&chunk[..k]).unwrap();
            left -= k;
        }
    }
}

fn sha_of_zeros(n: usize) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(vec![0u8; n]);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// CO-5: a small backup whose entries inflate far past anything a real
/// backup holds is refused, before or while inflating, and nothing is
/// written.
#[test]
fn co5_zip_bombs_are_refused() {
    let (s, _) = household_store();
    let json = export::to_json(&export::export(&s).unwrap()).unwrap();
    let export_entry = |w: &mut dyn std::io::Write| w.write_all(json.as_bytes()).unwrap();

    // One file larger than Housewright ever keeps (26 MB of zeros, a
    // few kilobytes zipped), named by its real hash.
    let big = 26 * 1024 * 1024;
    let name = format!("blobs/{}", sha_of_zeros(big));
    let z = zip_of(&[
        (backup::EXPORT_ENTRY, &export_entry),
        (name.as_str(), &zeros(big)),
    ]);
    assert!(z.len() < 1024 * 1024);
    let mut fresh = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    let err = backup::restore(&mut fresh, &mut MemoryBlobs::default(), &z).unwrap_err();
    assert!(err.to_string().contains("far larger"), "{err}");
    assert!(fresh.meta("household_id").unwrap().is_none());

    // Many files that together inflate past the allowance.
    let names: Vec<String> = (0..4)
        .map(|i| format!("blobs/{}", sha_of_zeros(20 * 1024 * 1024 + i)))
        .collect();
    let fills: Vec<_> = (0..4).map(|i| zeros(20 * 1024 * 1024 + i)).collect();
    let mut entries: Vec<Entry<'_>> = vec![(backup::EXPORT_ENTRY, &export_entry)];
    for (n, f) in names.iter().zip(&fills) {
        entries.push((n.as_str(), f));
    }
    let z = zip_of(&entries);
    let err = backup::restore(&mut fresh, &mut MemoryBlobs::default(), &z).unwrap_err();
    assert!(err.to_string().contains("far larger"), "{err}");

    // An export that inflates past its allowance (70 MB of spaces).
    let spaces = |w: &mut dyn std::io::Write| {
        w.write_all(json.as_bytes()).unwrap();
        let chunk = vec![b' '; 1 << 20];
        for _ in 0..70 {
            w.write_all(&chunk).unwrap();
        }
    };
    let z = zip_of(&[(backup::EXPORT_ENTRY, &spaces)]);
    let err = backup::restore(&mut fresh, &mut MemoryBlobs::default(), &z).unwrap_err();
    assert!(err.to_string().contains("far larger"), "{err}");
    assert!(fresh.meta("household_id").unwrap().is_none());
}

/// CO-6: an import that fails part way leaves the database empty, so the
/// person can try another file; nothing of the failed one remains.
#[test]
fn co6_failed_import_is_rolled_back() {
    let (mut s, _) = household_store();
    s.put(&Room {
        id: housewright_core::ids::RoomId::new(),
        property: housewright_core::ids::PropertyId::new(),
        floor: None,
        name: "Kitchen".into(),
        outline: None,
    })
    .unwrap();
    let good = export::export(&s).unwrap();
    // Hand-edited so that the history no longer matches the state.
    let mut bad = good.clone();
    let rooms = bad.entities.get_mut(&EntityKind::Room).unwrap();
    rooms[0].data.insert("name".into(), json!("Edited by hand"));

    let mut fresh = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    let err = export::import(&mut fresh, &bad, None).unwrap_err();
    assert!(err.to_string().contains("does not reproduce"), "{err}");
    assert!(fresh.meta("household_id").unwrap().is_none());
    assert!(fresh.ops().unwrap().is_empty());
    assert!(fresh.author().is_err());
    assert_eq!(fresh.hlc(), Hlc::ZERO);

    // Without history, a failure part way (a value nested too deeply in
    // the last room) leaves nothing either.
    let mut flat = good.clone();
    flat.operations.clear();
    let mut deep = flat.entities[&EntityKind::Room][0].clone();
    deep.id = uuid::Uuid::now_v7().to_string();
    deep.data.insert("junk".into(), nested(MAX_VALUE_DEPTH + 1));
    flat.entities.get_mut(&EntityKind::Room).unwrap().push(deep);
    assert!(export::import(&mut fresh, &flat, None).is_err());
    assert!(fresh.meta("household_id").unwrap().is_none());
    assert!(fresh.ops().unwrap().is_empty());

    // And the right file still imports into the same database.
    let r = export::import(&mut fresh, &good, None).unwrap();
    assert_eq!(r.refused, 0);
    assert_eq!(
        fresh.snapshot().unwrap().entities,
        s.snapshot().unwrap().entities
    );
}

/// CO-6: a change in a file dated at the end of time is left out, so this
/// device's clock is not dragged there (the next edit used to wrap or
/// panic), and a file that says it was written in the future is refused.
#[test]
fn co6_imported_clocks_are_checked_against_the_file() {
    let (s, h) = household_store();
    let mut e = export::export(&s).unwrap();
    let mut forged = remote(
        EntityKind::Household,
        &h.id.to_string(),
        "name",
        json!("Forged"),
    );
    forged.hlc = "ffffffffffffffff.ffffffff".parse().unwrap();
    e.operations.push(forged);
    let mut fresh = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    let r = export::import(&mut fresh, &e, None).unwrap();
    assert_eq!(r.refused, 1);
    assert_eq!(fresh.household().unwrap().name, "Home");
    assert!(fresh.hlc().wall_ms <= NOW_MS + housewright_core::store::MAX_CLOCK_AHEAD_MS);
    let mut hh = fresh.household().unwrap();
    hh.name = "Renamed".into();
    fresh.put(&hh).unwrap();

    // A whole file dated in 2100.
    let mut e = export::export(&s).unwrap();
    e.exported_at = "2100-01-01T00:00:00Z".parse().unwrap();
    let mut fresh = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    let err = export::import(&mut fresh, &e, None).unwrap_err();
    assert!(err.to_string().contains("in the future"), "{err}");
    assert!(fresh.meta("household_id").unwrap().is_none());
}

/// CO-6: a device whose clock was set back after changes were made still
/// writes a file its own import accepts.
#[test]
fn co6_export_after_the_clock_went_back_imports() {
    let clock = ManualClock::new(NOW_MS + 3_600_000);
    let mut s = Store::open_in_memory(Box::new(clock.clone())).unwrap();
    s.init_household("Home", "Alex", "UTC").unwrap();
    clock.set(NOW_MS);
    let e = export::export(&s).unwrap();
    let mut fresh = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    assert_eq!(export::import(&mut fresh, &e, None).unwrap().refused, 0);
}

/// CO-9: a completion dated in the year 9999 on a daily task does not
/// count (it would make every look at the task walk the search's whole
/// bound), so the task stays due and evaluating it is quick.
#[test]
fn co9_far_future_completion_does_not_count() {
    use housewright_core::schedule::*;
    let schedule = Schedule::Fixed {
        every: Interval::days(1),
        anchor: None,
    };
    let now = jiff::Timestamp::from_millisecond(NOW_MS as i64).unwrap();
    let far: jiff::Timestamp = "9999-12-01T00:00:00Z".parse().unwrap();
    let start = civil_date(now, &jiff::tz::TimeZone::UTC) - jiff::Span::new().days(10);
    let climate = Climate::default();
    let input = |completions: &[jiff::Timestamp]| -> Evaluation {
        evaluate(
            &ScheduleInput {
                schedule: &schedule,
                window: None,
                start,
                assumed_last_done: None,
                completions,
                snoozes: &[],
                readings: &[],
                climate: &climate,
                paused: false,
                not_applicable: false,
            },
            now,
            &jiff::tz::TimeZone::UTC,
        )
    };
    let plain = input(&[]);
    let t = std::time::Instant::now();
    for _ in 0..20 {
        let e = input(&[far]);
        assert_eq!(e.last_done, None);
        assert_eq!(e.state, plain.state);
    }
    assert!(t.elapsed() < std::time::Duration::from_millis(500));
    // A completion an hour ahead (clock error, time zones) still counts.
    let soon = now + jiff::SignedDuration::from_hours(1);
    assert!(input(&[soon]).last_done.is_some());
}

/// CO-12: plan records from another device with points far out of range
/// (which the editor never writes) are held to the editor's limits when
/// the plan is read, so drawing it, finding rooms and adding up areas
/// work instead of overflowing.
#[test]
fn co12_out_of_range_plan_records_are_dropped_or_clamped_when_read() {
    use housewright_core::ids::*;
    let (mut s, _) = household_store();
    let property = PropertyId::new();
    let floor = Floor {
        id: FloorId::new(),
        property,
        name: "Ground".into(),
        level: 0,
        background: None,
    };
    s.put(&floor).unwrap();
    let fid = floor.id.to_string();
    let wall = Wall {
        id: WallId::new(),
        floor: floor.id,
        a: Point::new(0, 0),
        b: Point::new(4000, 0),
        thickness: None,
    };
    s.put(&wall).unwrap();
    let far = json!({"x": i64::MAX, "y": i64::MIN});
    let bad_wall = uuid::Uuid::now_v7().to_string();
    let room = uuid::Uuid::now_v7().to_string();
    let pin = uuid::Uuid::now_v7().to_string();
    let label = uuid::Uuid::now_v7().to_string();
    let opening = uuid::Uuid::now_v7().to_string();
    let mut ops = vec![
        remote(
            EntityKind::Floor,
            &fid,
            "background",
            json!({
            "attachment": uuid::Uuid::now_v7().to_string(), "at": far, "width": i64::MAX, "opacity": 250}),
        ),
        remote(
            EntityKind::Wall,
            &wall.id.to_string(),
            "thickness",
            json!(i64::MAX),
        ),
    ];
    for (k, v) in [
        ("id", json!(bad_wall)),
        ("floor", json!(fid)),
        ("a", far.clone()),
        ("b", json!({"x": 0, "y": 0})),
    ] {
        ops.push(remote(EntityKind::Wall, &bad_wall, k, v));
    }
    for (k, v) in [
        ("id", json!(room)),
        ("property", json!(property)),
        ("floor", json!(fid)),
        ("name", json!("Huge")),
        ("outline", json!([{"x": 0, "y": 0}, far, {"x": 0, "y": 5}])),
    ] {
        ops.push(remote(EntityKind::Room, &room, k, v));
    }
    for (k, v) in [
        ("id", json!(pin)),
        ("floor", json!(fid)),
        ("at", far.clone()),
    ] {
        ops.push(remote(EntityKind::PlanPin, &pin, k, v));
    }
    for (k, v) in [
        ("id", json!(label)),
        ("floor", json!(fid)),
        ("at", far.clone()),
        ("text", json!("x")),
    ] {
        ops.push(remote(EntityKind::PlanLabel, &label, k, v));
    }
    for (k, v) in [
        ("id", json!(opening)),
        ("floor", json!(fid)),
        ("wall", json!(wall.id)),
        ("kind", json!("door")),
        ("offset", json!(i64::MIN)),
        ("width", json!(i64::MAX)),
    ] {
        ops.push(remote(EntityKind::Opening, &opening, k, v));
    }
    let r = s.apply_synced_ops(&ops, NOW_MS).unwrap();
    assert_eq!(r.rejected, 0);

    let plan = s.floor_plan(floor.id).unwrap();
    assert_eq!(plan.walls.len(), 1);
    assert_eq!(plan.walls[0].thickness(), 2000);
    assert!(plan.floor.background.is_none());
    assert_eq!(plan.rooms.len(), 1);
    assert!(plan.rooms[0].outline.is_none());
    assert!(plan.pins.is_empty() && plan.labels.is_empty());
    assert_eq!(plan.openings.len(), 1);
    assert_eq!((plan.openings[0].offset, plan.openings[0].width), (0, 4000));
    assert!(plan.unnamed_spaces().is_empty());
    assert_eq!(plan.total_area_mm2(), 0.0);
    let _ = plan.corners();
}
