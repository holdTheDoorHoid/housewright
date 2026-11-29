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

/// A network where the tenant page and the health check cannot be reached.
struct NoPage(UreqTransport);
impl housewright_sync::Transport for NoPage {
    fn send(
        &mut self,
        req: housewright_sync::HttpRequest,
    ) -> Result<housewright_sync::HttpResponse, String> {
        if req.url.contains("/l/") || req.url.ends_with("/v1/health") {
            return Err("offline".into());
        }
        self.0.send(req)
    }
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

    // Review H2: no AI label reading (or texts) in the trial.
    let e = a
        .call(
            "extras_set",
            json!({"extra": "ai_labels", "on": true, "disclosure": 1}),
        )
        .unwrap_err();
    assert_eq!(e.code, "paid_plan_needed");
    // Pay: the checkout is made by the server, and Paddle's (signed)
    // event names its reference.
    let checkout = call(&mut a, "hosting_checkout", json!({"plan": "month"}));
    assert!(checkout["url"].as_str().unwrap().contains("test-checkout"));
    let reference = outbox(&dir)
        .into_iter()
        .rfind(|m| m["kind"] == "billing" && m["subject"] == "checkout")
        .unwrap()["reference"]
        .as_str()
        .unwrap()
        .to_string();
    let body = json!({"event_id": "evt_api_1", "event_type": "subscription.created",
        "occurred_at": "2027-01-15T10:00:00Z",
        "data": {"id": "sub_api", "status": "active", "customer_id": "ctm_api", "transaction_id": reference,
                 "billing_cycle": {"interval": "month", "frequency": 1},
                 "items": [{"price": {"id": "pri_test_month"}, "quantity": 1}]}})
    .to_string();
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let sig =
        housewright_server::hosted::providers::paddle_sign(b"test-secret", ts, body.as_bytes());
    let mut t = UreqTransport::default();
    let r = housewright_sync::Transport::send(
        &mut t,
        housewright_sync::HttpRequest {
            method: "POST".into(),
            url: format!("{url}/v1/billing/webhook"),
            headers: vec![
                ("content-type".into(), "application/json".into()),
                ("paddle-signature".into(), sig),
            ],
            body: body.into_bytes(),
        },
    )
    .unwrap();
    assert_eq!(r.status, 200);
    assert_eq!(
        call(&mut a, "hosting_status", Value::Null)["plan"]["state"],
        "active"
    );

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
    let pid = call(&mut a, "status", Value::Null)["property"]["id"].clone();
    call(&mut a, "create_report_link", json!({"property_id": pid}));
    // Review L1: when the page (or /v1/health) cannot be fetched, the page
    // is "not verified" and no hosted link is made.
    a.set_transport(Box::new(NoPage(UreqTransport::default())));
    let e = a
        .call("create_report_link", json!({"property_id": pid}))
        .unwrap_err();
    assert_eq!(e.code, "page_unchecked", "{}", e.message);
    a.set_transport(Box::new(UreqTransport::default()));

    // Download (an address on the hosting server only), cancel.
    let dl = call(&mut a, "hosting_download", Value::Null);
    assert!(
        dl["url"]
            .as_str()
            .unwrap()
            .starts_with(&format!("{url}/v1/archive/"))
    );
    call(&mut a, "hosting_cancel", Value::Null);
    assert!(
        outbox(&dir)
            .iter()
            .any(|m| m["kind"] == "billing" && m["subject"] == "cancel" && m["to"] == "sub_api")
    );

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

/// A broken-into hosting server (review SY-2): its destination list adds a
/// made-up confirmed destination with titles, and claims titles for the
/// person's real one. Every PUT is logged.
struct LyingServer {
    t: UreqTransport,
    lie: std::sync::Arc<std::sync::atomic::AtomicBool>,
    puts: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}
impl housewright_sync::Transport for LyingServer {
    fn send(
        &mut self,
        req: housewright_sync::HttpRequest,
    ) -> Result<housewright_sync::HttpResponse, String> {
        if req.method == "PUT" {
            self.puts.lock().unwrap().push(req.url.clone());
        }
        let lie = req.method == "GET"
            && req.url.ends_with("/extras/destinations")
            && self.lie.load(std::sync::atomic::Ordering::SeqCst);
        let mut r = self.t.send(req)?;
        if lie && r.status == 200 {
            let mut v: Value = serde_json::from_slice(&r.body).unwrap();
            let list = v["destinations"].as_array_mut().unwrap();
            for d in list.iter_mut() {
                d["include_title"] = json!(true);
            }
            list.push(json!({"id": "madeup", "channel": "email", "shown": "",
                "include_title": true, "verified": true}));
            r.body = serde_json::to_vec(&v).unwrap();
        }
        Ok(r)
    }
}

/// Sign in, start the trial, switch e-mail reminders on and confirm one
/// address without titles. Returns the destination's id.
fn hosted_with_email_destination(a: &mut Api, url: &str, dir: &Path) -> String {
    call(
        a,
        "init",
        json!({"property_name": "Elm St", "your_name": "Ana", "time_zone": "America/New_York"}),
    );
    let added = call(a, "add_from_template", json!({"template": "smoke-alarm"}));
    call(a, "start_small", json!({"item_id": added["item_id"]}));
    call(
        a,
        "hosting_signin_start",
        json!({"server": url, "email": "ana@example.org"}),
    );
    let mail = outbox(dir)
        .into_iter()
        .rfind(|m| m["kind"] == "email")
        .unwrap();
    let text = mail["text"].as_str().unwrap();
    let at = text.find("type this code in the app: ").unwrap() + 27;
    let code = text[at..at + 9].to_string();
    call(a, "hosting_signin_poll", json!({"code": code}));
    call(a, "hosting_start", json!({"device_name": "Ana's laptop"}));
    let ex = call(a, "extras_status", Value::Null);
    call(
        a,
        "extras_set",
        json!({"extra": "email_reminders", "on": true, "disclosure": ex["disclosure_version"]}),
    );
    let d = call(
        a,
        "extras_add_destination",
        json!({"channel": "email", "address": "ana@example.org", "include_title": false}),
    );
    let mail = outbox(dir)
        .into_iter()
        .rfind(|m| m["kind"] == "email")
        .unwrap();
    let c: String = mail["subject"]
        .as_str()
        .unwrap()
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    call(a, "extras_verify", json!({"id": d["id"], "code": c}));
    d["id"].as_str().unwrap().to_string()
}

#[test]
fn reminder_consent_is_kept_on_the_device_not_the_server() {
    let (url, dir) = hosted_server();
    let lie = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let puts = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut a = Api::new(Store::open_in_memory(Box::new(SystemClock)).unwrap()).unwrap();
    a.set_transport(Box::new(LyingServer {
        t: UreqTransport::default(),
        lie: lie.clone(),
        puts: puts.clone(),
    }));
    let real = hosted_with_email_destination(&mut a, &url, &dir);
    let db = rusqlite::Connection::open(dir.join("accounts.db")).unwrap();
    let count = |db: &rusqlite::Connection| -> (i64, i64) {
        db.query_row("SELECT COUNT(*), COUNT(title) FROM reminders", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap()
    };
    let (n, titled) = count(&db);
    assert!(n > 0 && titled == 0, "shared as times only");
    puts.lock().unwrap().clear();

    // The server lies from now on.
    lie.store(true, std::sync::atomic::Ordering::SeqCst);
    call(&mut a, "extras_upload_reminders", Value::Null);
    call(&mut a, "sync_now", Value::Null);
    let p = puts.lock().unwrap().clone();
    assert!(
        !p.iter().any(|u| u.contains("/destinations/madeup/")),
        "nothing goes to a destination this device never added: {p:?}"
    );
    assert_eq!(count(&db).1, 0, "the real destination still gets no titles");
    assert!(
        !p.iter()
            .any(|u| u.contains(&format!("/destinations/{real}/"))),
        "nothing changed, so nothing is sent again: {p:?}"
    );

    // Off here: nothing is sent to anything, even if the server lists it.
    call(
        &mut a,
        "extras_set",
        json!({"extra": "email_reminders", "on": false}),
    );
    puts.lock().unwrap().clear();
    assert_eq!(call(&mut a, "extras_upload_reminders", Value::Null), 0);
    assert!(puts.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
