//! Review finding SH-1 through the command surface: the device-local key
//! handed over by the platform, the "copy from another phone" state, the
//! "key not available right now" state, and the helpers the shells use.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use housewright_api::{Api, device_key_file, device_key_from_native};
use housewright_core::store::{DeviceKey, DeviceKeyBytes, Store};
use housewright_server::{AppState, Config, Listen, serve};
use housewright_sync::DeviceKeyOutcome;
use housewright_sync::native::UreqTransport;
use serde_json::{Value, json};

fn server() -> String {
    let dir = std::env::temp_dir().join(format!("hw-api-dk-{}", uuid::Uuid::now_v7()));
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
    let mut cfg = Config::new(&dir);
    cfg.recalls.enabled = false;
    let state = AppState::open(cfg).unwrap();
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(serve(state, "", Listen::Plain(addr)))
            .unwrap();
    });
    for _ in 0..50 {
        if std::net::TcpStream::connect(addr).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    format!("http://127.0.0.1:{port}")
}

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("hw-api-dk-{name}-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn key(b: u8) -> DeviceKey {
    DeviceKey::Key(DeviceKeyBytes::new([b; 32]))
}

fn open(path: &Path, k: DeviceKey) -> (Api, DeviceKeyOutcome) {
    let mut a = Api::new(Store::open(path).unwrap()).unwrap();
    a.set_transport(Box::new(UreqTransport::default()));
    let out = a.set_device_key(k).unwrap();
    (a, out)
}

fn call(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args)
        .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

/// A household with sync on, in a file, sealed under `k`.
fn synced_household(path: &Path, k: DeviceKey) -> String {
    let url = server();
    let (mut a, _) = open(path, k);
    call(
        &mut a,
        "init",
        json!({"property_name": "Elm St", "your_name": "Ana", "time_zone": "America/New_York"}),
    );
    call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's phone"}),
    );
    call(&mut a, "add_room", json!({"name": "Kitchen"}));
    assert_eq!(call(&mut a, "sync_status", Value::Null)["enabled"], true);
    url
}

fn rooms(a: &mut Api) -> Vec<String> {
    call(a, "rooms", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["name"].as_str().map(str::to_string))
        .collect()
}

#[test]
fn a_copy_from_another_phone_says_so_plainly_and_keeps_the_records() {
    let dir = temp_dir("moved");
    let path = dir.join("housewright.db");
    let url = synced_household(&path, key(1));

    // The same database on a phone with its own, different key.
    let (mut a, out) = open(&path, key(2));
    assert_eq!(out, DeviceKeyOutcome::MovedCopy);
    let s = call(&mut a, "sync_status", Value::Null);
    assert_eq!(s["enabled"], false, "{s}");
    assert_eq!(s["key_waiting"], false);
    let moved = &s["moved_copy"];
    assert!(
        moved["text"]
            .as_str()
            .unwrap()
            .contains("came from a backup or another phone"),
        "{s}"
    );
    assert_eq!(moved["server"], url.as_str());
    // Everything is still here and still changes.
    assert!(rooms(&mut a).contains(&"Kitchen".to_string()));
    call(&mut a, "add_room", json!({"name": "Porch"}));
    assert!(rooms(&mut a).contains(&"Porch".to_string()));
    // Not an error anywhere: "today" works, sync simply is off.
    call(&mut a, "today", Value::Null);
    // Shown once: OK makes it go away for good.
    let s = call(&mut a, "sync_dismiss_notices", Value::Null);
    assert!(s["moved_copy"].is_null(), "{s}");
    drop(a);
    let (mut a, out) = open(&path, key(2));
    assert_eq!(out, DeviceKeyOutcome::Nothing);
    assert!(call(&mut a, "sync_status", Value::Null)["moved_copy"].is_null());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn no_key_right_now_pauses_sync_and_the_key_brings_it_back() {
    let dir = temp_dir("waiting");
    let path = dir.join("housewright.db");
    synced_household(&path, key(3));

    let (mut a, out) = open(&path, DeviceKey::NotNow);
    assert_eq!(out, DeviceKeyOutcome::Nothing);
    let s = call(&mut a, "sync_status", Value::Null);
    assert_eq!(s["enabled"], true, "{s}");
    assert_eq!(s["key_waiting"], true);
    assert!(s["moved_copy"].is_null());
    let e = a.call("sync_step", Value::Null).unwrap_err();
    assert_eq!(e.code, "key_waiting", "{e:?}");
    call(&mut a, "add_room", json!({"name": "Attic"}));

    // A later "not now" never replaces a key; the key resumes sync.
    assert_eq!(a.set_device_key(key(3)).unwrap(), DeviceKeyOutcome::Nothing);
    assert_eq!(
        a.set_device_key(DeviceKey::NotNow).unwrap(),
        DeviceKeyOutcome::Nothing
    );
    assert!(a.store().device_key().key().is_some());
    let s = call(&mut a, "sync_status", Value::Null);
    assert_eq!(s["key_waiting"], false);
    let r = call(&mut a, "sync_now", Value::Null);
    assert!(r["status"]["last_error"].is_null(), "{r}");
    assert!(r["report"]["pushed_ops"].as_u64().unwrap() > 0, "{r}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_native_key_argument_is_strict() {
    use base64::Engine as _;
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    assert_eq!(
        device_key_from_native(&json!({"key": b64(&[9u8; 32])})).key(),
        Some(&[9u8; 32])
    );
    for bad in [
        json!({"key": null}),
        json!({}),
        Value::Null,
        json!({"key": b64(&[9u8; 31])}),
        json!({"key": b64(&[9u8; 33])}),
        json!({"key": "not base64!"}),
        json!({"key": 5}),
    ] {
        assert!(
            matches!(device_key_from_native(&bad), DeviceKey::NotNow),
            "{bad}"
        );
    }
}

#[test]
fn the_desktop_key_file_is_made_once_and_never_replaced() {
    let dir = temp_dir("file");
    let path = dir.join("housewright.key");
    let first = device_key_file(&path);
    let k1 = *first.key().expect("a new key");
    assert_ne!(k1, [0u8; 32]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    assert_eq!(device_key_file(&path).key(), Some(&k1));
    // A damaged file is "not now", and is left as it is: only a missing
    // file may lead to a new key.
    std::fs::write(&path, b"short").unwrap();
    assert!(matches!(device_key_file(&path), DeviceKey::NotNow));
    assert_eq!(std::fs::read(&path).unwrap(), b"short");
    let _ = std::fs::remove_dir_all(dir);
}
