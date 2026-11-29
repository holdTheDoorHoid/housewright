//! Background sync through the command surface (D-316, review B1), over a
//! real local socket to a hosted server: a background step never runs the
//! work after a sync (the tenant-report inbox, hosting), every request it
//! makes carries its allowance, and the next ordinary step does that work.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use housewright_api::Api;
use housewright_core::store::{Store, SystemClock};
use housewright_server::hosted::{HostedConfig, HostedSetup};
use housewright_server::{AppState, Config, Listen, serve};
use housewright_sync::native::UreqTransport;
use housewright_sync::{HttpRequest, HttpResponse, Transport};
use serde_json::{Value, json};

fn hosted_server() -> (String, PathBuf) {
    let dir = std::env::temp_dir().join(format!("hw-api-bg-{}", uuid::Uuid::now_v7()));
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
        std::thread::sleep(Duration::from_millis(50));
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

type Log = Arc<Mutex<Vec<(String, Option<Duration>)>>>;

/// The real transport, writing down each request's address and time limit.
struct Recording(UreqTransport, Log);

impl Transport for Recording {
    fn send(&mut self, req: HttpRequest) -> Result<HttpResponse, String> {
        self.send_within(req, housewright_sync::limits::PUBLIC, None)
    }
    fn send_limited(&mut self, req: HttpRequest, max: usize) -> Result<HttpResponse, String> {
        self.send_within(req, max, None)
    }
    fn send_within(
        &mut self,
        req: HttpRequest,
        max: usize,
        timeout: Option<Duration>,
    ) -> Result<HttpResponse, String> {
        self.1.lock().unwrap().push((req.url.clone(), timeout));
        self.0.send_within(req, max, timeout)
    }
}

fn call(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args)
        .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

/// Requests that belong to the work after a sync, not to sync itself.
fn after_sync_work(url: &str) -> bool {
    [
        "/links",
        "/hosting",
        "/extras",
        "/l/",
        "/v1/health",
        "/v1/account",
    ]
    .iter()
    .any(|p| url.contains(p))
}

/// Steps until `done`; every step must succeed.
fn steps(a: &mut Api, args: Value) -> usize {
    for n in 1..40 {
        let out = call(a, "sync_step", args.clone());
        assert!(out["status"]["last_error"].is_null(), "{out}");
        if out["done"] == true {
            return n;
        }
    }
    panic!("the steps never finished");
}

#[test]
fn a_background_step_leaves_the_work_after_sync_for_the_open_app() {
    let (url, dir) = hosted_server();
    let log: Log = Default::default();
    let mut a = Api::new(Store::open_in_memory(Box::new(SystemClock)).unwrap()).unwrap();
    a.set_transport(Box::new(Recording(UreqTransport::default(), log.clone())));
    call(
        &mut a,
        "init",
        json!({"property_name": "Elm St", "your_name": "Ana", "time_zone": "America/New_York"}),
    );
    // A hosted household (so the after-sync work includes hosting) with a
    // report link (so it includes the tenant-report inbox).
    call(
        &mut a,
        "hosting_signin_start",
        json!({"server": url, "email": "ana@example.org"}),
    );
    let mail = outbox(&dir)
        .into_iter()
        .rfind(|m| m["kind"] == "email")
        .unwrap();
    let text = mail["text"].as_str().unwrap();
    let at = text.find("type this code in the app: ").unwrap() + 27;
    let code = text[at..at + 9].to_string();
    call(&mut a, "hosting_signin_poll", json!({"code": code}));
    call(
        &mut a,
        "hosting_start",
        json!({"device_name": "Ana's phone"}),
    );
    let pid = call(&mut a, "status", Value::Null)["property"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    call(&mut a, "create_report_link", json!({"property_id": pid}));
    for t in ["smoke-alarm", "water-heater"] {
        call(&mut a, "add_from_template", json!({"template": t}));
    }

    // The arguments are checked.
    for bad in [
        json!({"background": true}),
        json!({"allowance_ms": 5000}),
        json!({"background": true, "allowance_ms": 999}),
        json!({"background": true, "allowance_ms": 10_001}),
        json!({"background": true, "allowance_ms": 5000, "extra": 1}),
    ] {
        let e = a.call("sync_step", bad.clone()).unwrap_err();
        assert_eq!(e.code, "invalid", "{bad}: {}", e.message);
    }

    log.lock().unwrap().clear();
    steps(&mut a, json!({"background": true, "allowance_ms": 5000}));
    let seen = std::mem::take(&mut *log.lock().unwrap());
    assert!(!seen.is_empty());
    for (u, t) in &seen {
        assert!(!after_sync_work(u), "a background step asked for {u}");
        assert!(
            t.is_some_and(|t| t <= Duration::from_millis(5000)),
            "{u} carried {t:?}"
        );
    }
    assert_eq!(
        call(&mut a, "sync_status", Value::Null)["pending_changes"],
        0,
        "the background steps did sync"
    );

    // The open app's next sync does the rest, with no time limits of its own.
    steps(&mut a, Value::Null);
    let seen = std::mem::take(&mut *log.lock().unwrap());
    assert!(seen.iter().all(|(_, t)| t.is_none()), "{seen:?}");
    assert!(
        seen.iter().any(|(u, _)| u.contains("/links/inbox")),
        "{seen:?}"
    );
    assert!(seen.iter().any(|(u, _)| u.contains("/hosting")), "{seen:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
