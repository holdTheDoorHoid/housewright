//! Sync through the command surface, over a real local socket: set up,
//! show the recovery key once, pair, a large file fetched when opened,
//! remove, the sealed volume's recovery page.

use std::net::SocketAddr;

use housewright_api::Api;
use housewright_core::store::{Store, SystemClock};
use housewright_server::{AppState, Config, Listen, serve};
use housewright_sync::native::UreqTransport;
use serde_json::{Value, json};

fn server() -> (String, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("hw-api-sync-{}", uuid::Uuid::now_v7()));
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
    let mut cfg = Config::new(&dir);
    // No downloads from the real CPSC in tests.
    cfg.recalls.enabled = false;
    let state = AppState::open(cfg).unwrap();
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(serve(state, "", Listen::Plain(addr)))
            .unwrap();
    });
    let url = format!("http://127.0.0.1:{port}");
    for _ in 0..50 {
        if std::net::TcpStream::connect(addr).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    (url, dir)
}

fn api() -> Api {
    let mut a = Api::new(Store::open_in_memory(Box::new(SystemClock)).unwrap()).unwrap();
    a.set_transport(Box::new(UreqTransport::default()));
    a
}

fn call(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args)
        .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

#[test]
fn sync_through_the_api() {
    let (url, dir) = server();
    let mut a = api();
    // Off by default, and says so.
    let s = call(&mut a, "sync_status", Value::Null);
    assert_eq!(s["enabled"], false);
    assert_eq!(s["available"], true);
    call(
        &mut a,
        "init",
        json!({"property_name": "Elm St", "your_name": "Ana", "time_zone": "America/New_York"}),
    );
    // A wrong address is explained, not a stack trace.
    let e = a
        .call(
            "sync_setup",
            json!({"server": "http://example.org", "device_name": "x"}),
        )
        .unwrap_err();
    assert!(e.message.contains("https://"), "{}", e.message);
    let out = call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    );
    let key = out["recovery_key"].as_str().unwrap().to_string();
    assert_eq!(key.len(), 44);
    assert_eq!(out["status"]["enabled"], true);
    assert_eq!(out["status"]["recovery_confirmed"], false);
    assert_eq!(out["status"]["pending_changes"], 0, "everything was pushed");
    // The key is not kept anywhere on the device.
    let snapshot = serde_json::to_string(&a.store().snapshot().unwrap().entities).unwrap();
    assert!(!snapshot.contains(&key));
    for k in ["config", "device_secret", "chain", "rosters", "status"] {
        assert!(
            !a.store()
                .sync_get(k)
                .unwrap()
                .unwrap_or_default()
                .contains(&key)
        );
    }
    // The sealed volume printed now shows the key; later prints do not,
    // and both count as the same section (no nudge to reprint).
    let mut data = housewright_binder::gather(a.store(), None, a.store().now()).unwrap();
    assert!(matches!(
        data.recovery,
        housewright_binder::Recovery::KeptSeparately { .. }
    ));
    let later =
        housewright_binder::build(&data, housewright_binder::Edition::Full, Default::default())
            .sealed
            .unwrap();
    data.recovery = housewright_binder::Recovery::Key {
        server: url.clone(),
        key: key.clone(),
    };
    let at_setup =
        housewright_binder::build(&data, housewright_binder::Edition::Full, Default::default())
            .sealed
            .unwrap();
    let rec = |d: &housewright_binder::Document| {
        d.sections
            .iter()
            .find(|s| s.key == "sealed:recovery")
            .unwrap()
            .clone()
    };
    assert!(rec(&at_setup).blocks.iter().any(|b| {
        let mut t = vec![];
        b.texts(&mut t);
        t.contains(&key)
    }));
    assert!(!format!("{:?}", rec(&later)).contains(&key));
    assert_eq!(rec(&at_setup).fingerprint(), rec(&later).fingerprint());
    let pdf = a
        .call_download(
            "binder_pdf",
            json!({"edition": "full", "volume": "sealed", "recovery_key": key, "record": false}),
        )
        .unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    call(&mut a, "sync_confirm_recovery", Value::Null);
    assert_eq!(
        call(&mut a, "sync_status", Value::Null)["recovery_confirmed"],
        true
    );

    // A big manual, attached on A, is fetched on B only when opened.
    let things = call(
        &mut a,
        "add_from_template",
        json!({"template": "water-heater", "new_room": "Basement"}),
    );
    let item = things["item_id"].as_str().unwrap().to_string();
    let mut pdf = b"%PDF-1.4\n".to_vec();
    pdf.resize(5 * 1024 * 1024, b' ');
    pdf.extend_from_slice(b"\n%%EOF\n");
    let att = a
        .call_upload(
            "attach",
            json!({"about_kind": "item", "about_id": item, "name": "Manual.pdf"}),
            &pdf,
        )
        .unwrap();
    call(&mut a, "sync_now", Value::Null);

    // Pair B as a new member.
    let inv = call(
        &mut a,
        "sync_invite",
        json!({"who": "person", "name": "Ben", "role": "member"}),
    );
    assert!(inv["qr_svg"].as_str().unwrap().starts_with("<svg"));
    let mut b = api();
    let s = call(
        &mut b,
        "sync_join",
        json!({"code": inv["qr_text"], "device_name": "Ben's phone"}),
    );
    assert_eq!(s["state"], "waiting");
    let pa = call(&mut a, "sync_invite_poll", Value::Null);
    let pb = call(&mut b, "sync_join_poll", Value::Null);
    assert_eq!(pa["state"], "compare");
    assert_eq!(pa["safety_number"], pb["safety_number"]);
    assert_eq!(
        call(&mut b, "sync_join_confirm", json!({"matches": true}))["state"],
        "waiting_for_other"
    );
    assert_eq!(
        call(&mut a, "sync_invite_confirm", json!({"matches": true}))["state"],
        "done"
    );
    assert_eq!(call(&mut b, "sync_join_poll", Value::Null)["state"], "done");
    let st = call(&mut b, "status", Value::Null);
    assert_eq!(st["initialized"], true);
    assert_eq!(st["me"]["name"], "Ben");
    assert_eq!(st["property"]["name"], "Elm St");
    // The manual was not downloaded during sync (too big) but opens.
    let hash = b
        .store()
        .list::<housewright_core::model::Attachment>()
        .unwrap()[0]
        .sha256
        .clone();
    assert!(!b.blobs().has(&hash).unwrap());
    let got = b
        .call_download("attachment_file", json!({"id": att["id"]}))
        .unwrap();
    assert_eq!(got, pdf);
    assert!(b.blobs().has(&hash).unwrap(), "kept for next time");

    // Devices, then removal.
    let devices = call(&mut a, "sync_devices", Value::Null);
    assert_eq!(devices.as_array().unwrap().len(), 2);
    let ben = devices
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["name"] == "Ben's phone")
        .unwrap()
        .clone();
    assert_eq!(ben["member_name"], "Ben");
    assert!(ben["last_seen"].is_string());
    let left = call(&mut a, "sync_remove_device", json!({"id": ben["id"]}));
    assert_eq!(left.as_array().unwrap().len(), 1);
    let e = b.call("sync_now", Value::Null).unwrap_err();
    assert_eq!(e.code, "removed");
    assert_eq!(call(&mut b, "sync_status", Value::Null)["removed"], true);
    // Ben's copy stays usable on his device.
    assert_eq!(call(&mut b, "status", Value::Null)["initialized"], true);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn restore_with_the_recovery_key_through_the_api() {
    let (url, dir) = server();
    let mut a = api();
    call(
        &mut a,
        "init",
        json!({"property_name": "Elm St", "your_name": "Ana", "time_zone": "America/New_York"}),
    );
    let key = call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    )["recovery_key"]
        .as_str()
        .unwrap()
        .to_string();
    let mut fresh = api();
    let e = fresh
        .call(
            "sync_restore",
            json!({"server": url, "recovery_key": "ABCD-EFGH", "device_name": "New"}),
        )
        .unwrap_err();
    assert!(e.message.contains("36"), "{}", e.message);
    let st = call(
        &mut fresh,
        "sync_restore",
        json!({"server": url, "recovery_key": key, "device_name": "New"}),
    );
    assert_eq!(st["initialized"], true);
    assert_eq!(st["me"]["name"], "Ana");
    assert_eq!(
        call(&mut fresh, "sync_status", Value::Null)["role"],
        "owner"
    );
    let _ = std::fs::remove_dir_all(dir);
}

struct FakeCpsc;

impl housewright_server::recalls::Fetch for FakeCpsc {
    fn get(
        &self,
        _url: &str,
        _etag: Option<&str>,
        _lm: Option<&str>,
    ) -> Result<housewright_server::recalls::Fetched, String> {
        Ok(housewright_server::recalls::Fetched {
            status: 200,
            body: include_bytes!("../../core/tests/fixtures/cpsc/recalls-2026-10.json").to_vec(),
            ..Default::default()
        })
    }
}

/// A server with the recall feed, filled from a stand-in CPSC (its own
/// schedule points at a closed port, so it never reaches the real one).
fn feed_server(on: bool) -> (String, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("hw-api-feed-{}", uuid::Uuid::now_v7()));
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
    let mut cfg = Config::new(&dir);
    cfg.recalls.enabled = on;
    cfg.recalls.source = "http://127.0.0.1:9/RestWebServices/Recall".into();
    cfg.recalls.every_ms = 24 * 60 * 60 * 1000;
    let state = AppState::open(cfg).unwrap();
    if on {
        housewright_server::recalls::fetch_round(&state, &FakeCpsc, &|_| {}).unwrap();
    }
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
    (format!("http://127.0.0.1:{port}"), dir)
}

fn synced_device(url: &str) -> Api {
    let mut a = api();
    call(
        &mut a,
        "init",
        json!({"property_name": "Elm St", "your_name": "Ana", "time_zone": "America/New_York"}),
    );
    let _ = url;
    a
}

#[test]
fn recalls_come_from_the_feed_and_fall_back_when_it_is_stale_or_off() {
    let (url, dir) = feed_server(true);
    let mut a = synced_device(&url);
    let id = call(&mut a, "add_from_template", json!({"template": "furnace"}))["item_id"]
        .as_str()
        .unwrap()
        .to_string();
    call(
        &mut a,
        "update_item",
        json!({"id": id, "name": "Space heater", "make": "Dreo", "model": "DR-HSH015"}),
    );
    call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    );
    // Without sync on this device the plan would be a direct download;
    // with it, the feed comes first and nothing is fetched from the CPSC.
    let r = call(&mut a, "set_recalls", json!({"on": true}));
    assert_eq!(r["source"]["sync"], true);
    assert!(r["source"]["direct_reason"].is_null());
    assert!(r["next"].as_array().unwrap().is_empty());
    let r = call(&mut a, "recall_check", json!({"force": true}));
    assert_eq!(r["stored"], 7, "{r}");
    assert_eq!(r["matches"].as_array().unwrap().len(), 1);
    assert!(r["source"]["feed_ok_at"].is_string());
    assert!(r["next"].as_array().unwrap().is_empty());
    // The server's copy four days old: this device also fetches directly.
    let mut cs: Value =
        serde_json::from_str(&a.store().meta("recalls_check").unwrap().unwrap()).unwrap();
    let four_days_ago = jiff::Timestamp::now().as_millisecond() - 4 * 86_400_000;
    cs["feed_fetched_ms"] = json!(four_days_ago);
    a.store()
        .set_meta("recalls_check", &cs.to_string())
        .unwrap();
    let then = jiff::tz::TimeZone::UTC
        .to_datetime(jiff::Timestamp::from_millisecond(four_days_ago).unwrap())
        .date();
    a.store()
        .set_meta("recalls_feed_covers_to", &then.to_string())
        .unwrap();
    let r = call(&mut a, "recalls", Value::Null);
    assert_eq!(r["source"]["direct_reason"], "feed_stale");
    assert!(!r["next"].as_array().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(dir);

    // A server without the feed: straight to the direct download.
    let (url, dir) = feed_server(false);
    let mut b = synced_device(&url);
    call(
        &mut b,
        "sync_setup",
        json!({"server": url, "device_name": "Ben's laptop"}),
    );
    call(&mut b, "set_recalls", json!({"on": true}));
    let r = call(&mut b, "recall_check", json!({"force": true}));
    assert_eq!(r["source"]["direct_reason"], "feed_off");
    assert!(!r["next"].as_array().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

/// Review SY-1, part 2: the shell can sync in short steps, releasing its
/// lock between them; the steps end with `done`.
#[test]
fn sync_in_steps_through_the_api() {
    let (url, dir) = server();
    let mut a = api();
    call(
        &mut a,
        "init",
        json!({"property_name": "Elm St", "your_name": "Ana", "time_zone": "America/New_York"}),
    );
    call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's laptop"}),
    );
    for t in ["smoke-alarm", "water-heater", "furnace"] {
        call(&mut a, "add_from_template", json!({"template": t}));
    }
    let mut steps = 0;
    loop {
        let out = call(&mut a, "sync_step", Value::Null);
        steps += 1;
        assert!(steps < 20, "steps end");
        assert!(out["status"]["last_error"].is_null(), "{out}");
        if out["done"] == true {
            break;
        }
    }
    assert_eq!(
        call(&mut a, "sync_status", Value::Null)["pending_changes"],
        0
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review SY-6: a server that answers with a redirect does not get this
/// device's signed requests sent on to another address (here a plain
/// http:// one), and the person is told plainly.
#[test]
fn redirects_are_not_followed() {
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};
    // The second host: counts every connection it gets.
    let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let other_port = other.local_addr().unwrap().port();
    let hits = std::sync::Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    std::thread::spawn(move || {
        for s in other.incoming() {
            h.fetch_add(1, Ordering::SeqCst);
            drop(s);
        }
    });
    // The first: every answer is "302, go there".
    let first = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = first.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in first.incoming() {
            let Ok(mut s) = s else { continue };
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let _ = write!(
                s,
                "HTTP/1.1 302 Found\r\nLocation: http://localhost:{other_port}/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
        }
    });
    let mut a = api();
    let e = a
        .call(
            "sync_check_server",
            json!({"server": format!("http://127.0.0.1:{port}")}),
        )
        .unwrap_err();
    assert_eq!(e.code, "redirect", "{}", e.message);
    assert!(e.message.contains("different address"), "{}", e.message);
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(hits.load(Ordering::SeqCst), 0, "the other host got nothing");

    // Plain http:// to anything but this device is refused by the
    // transport itself, before connecting.
    let mut t = UreqTransport::default();
    let r = housewright_sync::Transport::send(
        &mut t,
        housewright_sync::HttpRequest {
            method: "GET".into(),
            url: "http://example.org/v1/health".into(),
            headers: vec![],
            body: vec![],
        },
    );
    assert!(r.is_err());
}
