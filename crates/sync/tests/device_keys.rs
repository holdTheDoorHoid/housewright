//! Review finding SH-1: the device's sync secrets are sealed with a
//! device-local key, so a copy of the database (a phone backup, a
//! phone-to-phone transfer) carries no working identity, and a phone that
//! cannot reach its key right now never loses its own.

mod common;

use std::path::{Path, PathBuf};

use common::*;
use housewright_core::store::{DeviceKey, DeviceKeyBytes, Store};
use housewright_sync::{DeviceKeyOutcome, Invitee, SyncClient, SyncError};

const SESSION: &str = r#"{"server":"https://hosting.example","session":"SESSION-TOKEN-0123456789abcdef","email":"ana@example.org"}"#;

fn key(b: u8) -> DeviceKey {
    DeviceKey::Key(DeviceKeyBytes::new([b; 32]))
}

/// Reopen `d`'s database file, as the app does at every start.
fn reopen(lab: &Lab, d: &mut Device, path: &Path, k: DeviceKey) -> DeviceKeyOutcome {
    // Drop the old connection first (one Store per file per process).
    d.store = Store::open_in_memory(Box::new(lab.clock.clone())).unwrap();
    d.store = Store::open_with_clock(path, Box::new(lab.clock.clone())).unwrap();
    d.store.set_device_key(k);
    SyncClient::settle_device_key(&d.store).unwrap()
}

/// A device whose database is a file in the lab's folder.
fn on_disk(lab: &Lab, name: &str, k: DeviceKey) -> (Device, PathBuf) {
    let path = lab.dir.join(format!("{name}.db"));
    let mut d = lab.device(name);
    d.store = Store::open_with_clock(&path, Box::new(lab.clock.clone())).unwrap();
    d.store.set_device_key(k);
    (d, path)
}

/// The database file and its write-ahead log, as a backup would copy them.
fn file_bytes(path: &Path) -> Vec<u8> {
    let mut b = std::fs::read(path).unwrap();
    b.extend(std::fs::read(path.with_extension("db-wal")).unwrap_or_default());
    b
}

fn contains(hay: &[u8], needle: &str) -> bool {
    hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}

fn plain(d: &Device, name: &str) -> String {
    housewright_sync::get_secret(&d.store, name)
        .unwrap()
        .unwrap()
        .to_string()
}

#[test]
fn the_secrets_are_sealed_in_the_file_and_sync_works() {
    let lab = Lab::new("dk-sealed");
    let (mut a, path) = on_disk(&lab, "ana", key(1));
    a.init("Ana");
    a.setup();
    a.room(1, "Kitchen");
    a.sync();
    housewright_sync::put_secret(&a.store, "hosting:session", SESSION).unwrap();
    for name in ["device_secret", "chain", "hosting:session"] {
        let stored = a.store.sync_get(name).unwrap().unwrap();
        assert!(stored.starts_with("hwdk1:"), "{name} is stored plain");
    }
    let secret = plain(&a, "device_secret");
    let chain = plain(&a, "chain");
    a.store.sync_scrub();
    let bytes = file_bytes(&path);
    for (what, s) in [
        ("device secret", secret.as_str()),
        ("key chain", chain.as_str()),
        ("hosting session", "SESSION-TOKEN-0123456789abcdef"),
    ] {
        assert!(!contains(&bytes, s), "the {what} is readable in the file");
    }
    // Sealed state works as before: another device joins and sees the room.
    let mut b = lab.device("Ben");
    pair(&mut a, &mut b, Invitee::MyDevice);
    assert_eq!(b.room_name(1).as_deref(), Some("Kitchen"));
}

#[test]
fn the_right_key_opens_the_state_after_a_restart() {
    let lab = Lab::new("dk-right");
    let (mut a, path) = on_disk(&lab, "ana", key(2));
    a.init("Ana");
    a.setup();
    a.sync();
    let mut b = lab.device("Ben");
    pair(&mut a, &mut b, Invitee::MyDevice);
    let before = a.store.sync_get("device_secret").unwrap();
    assert_eq!(
        reopen(&lab, &mut a, &path, key(2)),
        DeviceKeyOutcome::Nothing
    );
    assert_eq!(a.store.sync_get("device_secret").unwrap(), before);
    a.room(3, "Hall");
    a.sync();
    b.sync();
    assert_eq!(b.room_name(3).as_deref(), Some("Hall"));
}

#[test]
fn a_copy_on_another_phone_keeps_the_data_and_no_identity() {
    let lab = Lab::new("dk-wrong");
    let (mut a, path) = on_disk(&lab, "ana", key(3));
    a.init("Ana");
    a.setup();
    a.room(1, "Kitchen");
    a.sync();
    housewright_sync::put_secret(&a.store, "hosting:session", SESSION).unwrap();
    a.store
        .sync_set("hosting:hosted:https://x.example", "1")
        .unwrap();
    let secret = a.store.sync_get("device_secret").unwrap().unwrap();
    let chain = a.store.sync_get("chain").unwrap().unwrap();

    // The same file, opened by a phone whose own key is another one.
    assert_eq!(
        reopen(&lab, &mut a, &path, key(4)),
        DeviceKeyOutcome::MovedCopy
    );
    // The household's data is all here and usable offline.
    assert_eq!(a.room_name(1).as_deref(), Some("Kitchen"));
    a.room(2, "Porch");
    assert_eq!(a.room_name(2).as_deref(), Some("Porch"));
    // Sync is off: no identity, no settings, no hosting sign-in.
    assert!(!SyncClient::is_set_up(&a.store).unwrap());
    for name in [
        "config",
        "device_secret",
        "chain",
        "hosting:session",
        "rosters",
    ] {
        assert_eq!(
            a.store.sync_get(name).unwrap(),
            None,
            "{name} is still there"
        );
    }
    // The hosting servers' security state stays, as with "stop syncing".
    assert!(
        a.store
            .sync_get("hosting:hosted:https://x.example")
            .unwrap()
            .is_some()
    );
    assert!(matches!(a.try_sync(), Err(SyncError::NotSetUp)));
    // A plain note, kept until the person says OK.
    let note = housewright_sync::moved_copy(&a.store).unwrap().unwrap();
    assert_eq!(note.server.as_deref(), Some(URL));
    // Nothing of the old sealed values is left in the file.
    let bytes = file_bytes(&path);
    assert!(!contains(&bytes, &secret) && !contains(&bytes, &chain));
    // Handing the key again changes nothing more.
    a.store.set_device_key(key(4));
    assert_eq!(
        SyncClient::settle_device_key(&a.store).unwrap(),
        DeviceKeyOutcome::Nothing
    );
    SyncClient::dismiss_notices(&a.store).unwrap();
    assert!(housewright_sync::moved_copy(&a.store).unwrap().is_none());
}

#[test]
fn no_key_right_now_leaves_everything_alone() {
    let lab = Lab::new("dk-waiting");
    let (mut a, path) = on_disk(&lab, "ana", key(5));
    a.init("Ana");
    a.setup();
    a.sync();
    let mut b = lab.device("Ben");
    pair(&mut a, &mut b, Invitee::MyDevice);
    let before: Vec<_> = ["config", "device_secret", "chain", "rosters"]
        .iter()
        .map(|k| a.store.sync_get(k).unwrap())
        .collect();

    // The phone started before its first unlock (or the key store failed),
    // and the bridge or CLI opening the same file has no key at all.
    for k in [DeviceKey::NotNow, DeviceKey::NotUsed] {
        assert_eq!(reopen(&lab, &mut a, &path, k), DeviceKeyOutcome::Nothing);
        assert!(SyncClient::waiting_for_key(&a.store).unwrap());
        let e = a.try_sync().unwrap_err();
        assert!(matches!(e, SyncError::KeyWaiting), "{e:?}");
        assert!(e.plain().contains("paused"), "{}", e.plain());
        let after: Vec<_> = ["config", "device_secret", "chain", "rosters"]
            .iter()
            .map(|k| a.store.sync_get(k).unwrap())
            .collect();
        assert_eq!(before, after, "sealed state was changed without a key");
        assert!(housewright_sync::moved_copy(&a.store).unwrap().is_none());
        // Local work goes on.
        a.room(7, "Attic");
    }

    // The key arrives later in the same process: sync carries on.
    a.store.set_device_key(key(5));
    assert_eq!(
        SyncClient::settle_device_key(&a.store).unwrap(),
        DeviceKeyOutcome::Nothing
    );
    assert!(!SyncClient::waiting_for_key(&a.store).unwrap());
    a.sync();
    b.sync();
    assert_eq!(b.room_name(7).as_deref(), Some("Attic"));
}

#[test]
fn plain_state_from_an_earlier_build_is_sealed_and_the_plain_copy_is_gone() {
    let lab = Lab::new("dk-migrate");
    let (mut a, path) = on_disk(&lab, "ana", DeviceKey::NotUsed);
    a.init("Ana");
    a.setup();
    a.room(1, "Kitchen");
    a.sync();
    a.store.sync_set("hosting:session", SESSION).unwrap();
    let secret = a.store.sync_get("device_secret").unwrap().unwrap();
    let chain = a.store.sync_get("chain").unwrap().unwrap();
    assert!(
        !secret.starts_with("hwdk1:"),
        "an earlier build stored it plain"
    );
    a.store.sync_scrub();
    assert!(
        contains(&file_bytes(&path), &secret),
        "the test needs the plain copy first"
    );

    assert_eq!(
        reopen(&lab, &mut a, &path, key(6)),
        DeviceKeyOutcome::Sealed(3)
    );
    for name in ["device_secret", "chain", "hosting:session"] {
        assert!(
            a.store
                .sync_get(name)
                .unwrap()
                .unwrap()
                .starts_with("hwdk1:"),
            "{name} was not sealed"
        );
    }
    assert_eq!(plain(&a, "device_secret"), secret);
    let bytes = file_bytes(&path);
    for (what, s) in [
        ("device secret", secret.as_str()),
        ("key chain", chain.as_str()),
        ("hosting session", "SESSION-TOKEN-0123456789abcdef"),
    ] {
        assert!(
            !contains(&bytes, s),
            "the old plain {what} is still in the file"
        );
    }
    // And it still syncs as the same device.
    let mut b = lab.device("Ben");
    pair(&mut a, &mut b, Invitee::MyDevice);
    assert_eq!(b.room_name(1).as_deref(), Some("Kitchen"));
}

#[test]
fn stop_syncing_still_wipes_the_sealed_keys() {
    let lab = Lab::new("dk-stop");
    let (mut a, path) = on_disk(&lab, "ana", key(8));
    a.init("Ana");
    a.setup();
    a.sync();
    let sealed = a.store.sync_get("device_secret").unwrap().unwrap();
    let secret = plain(&a, "device_secret");
    let chain = plain(&a, "chain");
    a.client.forget(&a.store).unwrap();
    let bytes = file_bytes(&path);
    for s in [&sealed, &secret, &chain] {
        assert!(!contains(&bytes, s), "a key is still in the file");
    }
    assert!(!SyncClient::is_set_up(&a.store).unwrap());
}

#[test]
fn without_a_device_key_the_bridge_and_cli_keep_working_as_before() {
    let lab = Lab::new("dk-bridge");
    let mut a = lab.device("Ana");
    a.init("Ana");
    a.setup();
    a.room(1, "Kitchen");
    a.sync();
    assert!(
        !a.store
            .sync_get("device_secret")
            .unwrap()
            .unwrap()
            .starts_with("hwdk1:")
    );
    assert_eq!(
        SyncClient::settle_device_key(&a.store).unwrap(),
        DeviceKeyOutcome::Nothing
    );
    assert!(!SyncClient::waiting_for_key(&a.store).unwrap());
    let mut b = lab.device("Ben");
    pair(&mut a, &mut b, Invitee::MyDevice);
    assert_eq!(b.room_name(1).as_deref(), Some("Kitchen"));
}
