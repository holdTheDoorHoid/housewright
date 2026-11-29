//! Housewright hosting through the command surface (Phase 11), over a
//! real local socket to a hosted server with fake providers: sign in by
//! the e-mailed code, start the trial, switch on an extra after its
//! disclosure, share reminders without titles, read a label with AI, the
//! tenant page gate, download, cancel, delete.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use housewright_api::Api;
use housewright_core::store::{Store, SystemClock};
use housewright_server::hosted::{HostedConfig, HostedSetup};
use housewright_server::{AppState, Config, Listen, serve};
use housewright_sync::native::UreqTransport;
use serde_json::{Value, json};

fn hosted_server() -> (String, PathBuf) {
    let dir = std::env::temp_dir().join(format!("hw-api-hosted-{}", uuid::Uuid::now_v7()));
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
    let url = format!("http://127.0.0.1:{port}");
    let mut cfg = Config::new(&dir);
    cfg.recalls.enabled = false;
    let mut h = HostedConfig::fake(&url);
    h.providers.outbox = Some(dir.join("outbox"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("webhook-secret"), "test-secret").unwrap();
    h.paddle.webhook_secret_file = Some(dir.join("webhook-secret"));
    cfg.hosted = Some(HostedSetup::from_config(h, &dir).unwrap());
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
    (url, dir)
}

fn outbox(dir: &Path) -> Vec<Value> {
    std::fs::read_to_string(dir.join("outbox").join("outbox.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn call(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args)
        .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

#[test]
fn hosting_through_the_api() {
    let (url, dir) = hosted_server();
    let mut a = Api::new(Store::open_in_memory(Box::new(SystemClock)).unwrap()).unwrap();
    a.set_transport(Box::new(UreqTransport::default()));
    let info = call(&mut a, "hosting_info", json!({"server": url}));
    assert_eq!(info["info"]["trial_days"], 30);
    call(
        &mut a,
        "init",
        json!({"property_name": "Elm St", "your_name": "Ana", "time_zone": "America/New_York"}),
    );
    let added = call(
        &mut a,
        "add_from_template",
        json!({"template": "smoke-alarm"}),
    );
    call(&mut a, "start_small", json!({"item_id": added["item_id"]}));
    assert_eq!(
        call(&mut a, "hosting_status", Value::Null)["signed_in"],
        false
    );

    // Sign in with the code from the e-mail.
    let s = call(
        &mut a,
        "hosting_signin_start",
        json!({"server": url, "email": "Ana@Example.org"}),
    );
    assert_eq!(s["match_number"].as_str().unwrap().len(), 4);
    let mail = outbox(&dir)
        .into_iter()
        .rfind(|m| m["kind"] == "email")
        .unwrap();
    let text = mail["text"].as_str().unwrap();
    let at = text.find("type this code in the app: ").unwrap() + 27;
    let code = &text[at..at + 9];
    assert_eq!(
        call(&mut a, "hosting_signin_poll", json!({}))["state"],
        "waiting"
    );
    assert_eq!(
        call(&mut a, "hosting_signin_poll", json!({"code": code}))["state"],
        "done"
    );

    // Start the trial: sync turns on with hosting, and a recovery key.
    let out = call(
        &mut a,
        "hosting_start",
        json!({"device_name": "Ana's laptop"}),
    );
    assert_eq!(out["recovery_key"].as_str().unwrap().len(), 44);
    let st = call(&mut a, "hosting_status", Value::Null);
    assert_eq!(st["hosted"], true);
    assert_eq!(st["plan"]["state"], "trial");
    assert_eq!(st["account"]["email"], "ana@example.org");
    assert!(st["banner"].is_null(), "no banner at the start of a trial");
    assert_eq!(
        call(&mut a, "hosting_banner", Value::Null)["banner"],
        Value::Null
    );

    // Extras: the disclosure version is required.
    let ex = call(&mut a, "extras_status", Value::Null);
    assert_eq!(ex["hosted"], true);
    assert_eq!(ex["disclosures"].as_array().unwrap().len(), 4);
    assert!(
        a.call(
            "extras_set",
            json!({"extra": "email_reminders", "on": true})
        )
        .is_err()
    );
    call(
        &mut a,
        "extras_set",
        json!({"extra": "email_reminders", "on": true, "disclosure": ex["disclosure_version"]}),
    );
    let d = call(
        &mut a,
        "extras_add_destination",
        json!({"channel": "email", "address": "ana@example.org", "include_title": false}),
    );
    assert_eq!(d["needs_code"], true);
    let mail = outbox(&dir)
        .into_iter()
        .rfind(|m| m["kind"] == "email")
        .unwrap();
    let c: String = mail["subject"]
        .as_str()
        .unwrap()
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    let ex = call(&mut a, "extras_verify", json!({"id": d["id"], "code": c}));
    assert_eq!(ex["destinations"][0]["verified"], true);
    // The upcoming reminders went up as times only.
    let db = rusqlite::Connection::open(dir.join("accounts.db")).unwrap();
    let (n, titled): (i64, i64) = db
        .query_row("SELECT COUNT(*), COUNT(title) FROM reminders", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert!(n > 0, "the smoke alarm tasks are shared as due times");
    assert_eq!(titled, 0, "and without their titles");
    // Unchanged: a second upload sends nothing.
    assert_eq!(call(&mut a, "extras_upload_reminders", Value::Null), 0);

    // AI label reading: one photo in, a draft out.
    call(
        &mut a,
        "extras_set",
        json!({"extra": "ai_labels", "on": true, "disclosure": 1}),
    );
    let jpeg = [
        0xFFu8, 0xD8, 0xFF, 0xE0, 0, 16, b'J', b'F', b'I', b'F', 0, 1,
    ];
    let draft = a.call_upload("read_label_ai", json!({}), &jpeg).unwrap();
    assert_eq!(draft["model"], "WH-40E");
    assert_eq!(draft["ai_confidence"], "medium");
    let sent: Vec<Value> = outbox(&dir)
        .into_iter()
        .filter(|m| m["kind"] == "labels")
        .collect();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["bytes"], jpeg.len());
    assert!(
        a.call_upload("read_label_ai", json!({}), b"not a photo")
            .is_err()
    );

    // The tenant page matches, so links are offered.
    let pc = call(&mut a, "hosting_page_check", Value::Null);
    assert_eq!(pc["matches"], true);
    let links = call(&mut a, "links_status", Value::Null);
    assert!(links["page_warning"].is_null());

    // Download, checkout, cancel (nothing to cancel in a trial: says so).
    let dl = call(&mut a, "hosting_download", Value::Null);
    assert!(dl["url"].as_str().unwrap().contains("/v1/archive/"));
    assert!(
        call(&mut a, "hosting_checkout", json!({"plan": "year"}))["url"]
            .as_str()
            .unwrap()
            .contains("test-checkout")
    );
    let e = a.call("hosting_cancel", Value::Null).unwrap_err();
    assert!(e.message.contains("nothing is charged"), "{}", e.message);

    // Off deletes what was shared.
    call(
        &mut a,
        "extras_set",
        json!({"extra": "email_reminders", "on": false}),
    );
    let n: i64 = db
        .query_row("SELECT COUNT(*) FROM reminders", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);

    // Stopping sync keeps the sign-in, so the account can still be deleted.
    call(&mut a, "sync_stop", Value::Null);
    assert_eq!(
        call(&mut a, "hosting_status", Value::Null)["signed_in"],
        true
    );
    assert!(
        a.call(
            "hosting_delete_account",
            json!({"email": "wrong@example.org"})
        )
        .is_err()
    );
    let st = call(
        &mut a,
        "hosting_delete_account",
        json!({"email": "ana@example.org"}),
    );
    assert_eq!(st["signed_in"], false);
    let n: i64 = db
        .query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
    // The records are still here.
    assert!(
        !call(&mut a, "items", json!({}))
            .as_array()
            .unwrap()
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(&dir);
}
