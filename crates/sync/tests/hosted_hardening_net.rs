//! Regression tests for the 2026-11-29 hosted review that need real
//! sockets (HO-2): archive downloads that are opened and never read. The
//! households are set up in process (`Lab`); a second server on the same
//! data folder listens on a real port.

mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use housewright_core::store::WallClock;
use housewright_crypto::DeviceSecret;
use housewright_crypto::encoding::unb64;
use housewright_server::{AppState, Config};

fn secret(d: &Device) -> DeviceSecret {
    DeviceSecret::from_bytes(&unb64(&d.store.sync_get("device_secret").unwrap().unwrap()).unwrap())
        .unwrap()
}

fn space(d: &Device) -> String {
    let c: serde_json::Value =
        serde_json::from_str(&d.store.sync_get("config").unwrap().unwrap()).unwrap();
    c["space"].as_str().unwrap().to_string()
}

struct Net {
    addr: SocketAddr,
    _rt: tokio::runtime::Runtime,
}

fn listen(lab: &Lab) -> Net {
    let mut cfg = Config::new(&lab.dir);
    let c = lab.clock.clone();
    cfg.clock = Arc::new(move || c.now_ms());
    cfg.recalls.enabled = false;
    cfg.hosted = lab.hosted.lock().unwrap().clone();
    let state = AppState::open(cfg).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    rt.spawn(async move { housewright_server::serve_listener(state, "", listener).await });
    Net { addr, _rt: rt }
}

fn open(addr: SocketAddr, method: &str, path: &str, headers: &str, body: &[u8]) -> TcpStream {
    let mut t = TcpStream::connect(addr).unwrap();
    t.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let head = format!(
        "{method} {path} HTTP/1.1\r\nhost: test\r\nconnection: close\r\ncontent-length: {}\r\n{headers}\r\n",
        body.len()
    );
    t.write_all(head.as_bytes()).unwrap();
    t.write_all(body).unwrap();
    t
}

/// The status line's code, reading nothing more.
fn status_only(t: &TcpStream) -> u16 {
    let mut line = String::new();
    BufReader::new(t).read_line(&mut line).unwrap();
    line.split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

fn whole(mut t: TcpStream) -> (u16, Vec<u8>) {
    let mut buf = Vec::new();
    let _ = t.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf[..buf.len().min(200)]).to_string();
    let code = text
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let at = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|p| p + 4)
        .unwrap_or(0);
    (code, buf[at..].to_vec())
}

/// A one-time download path for `d`'s household, asked for over the net.
fn ticket(lab: &Lab, net: &Net, d: &Device) -> String {
    let path = format!("/v1/s/{}/archive", space(d));
    let auth = housewright_crypto::request::sign_request(
        &secret(d),
        "POST",
        &path,
        lab.clock.now_ms(),
        b"",
    )
    .unwrap();
    let h: String = auth
        .headers()
        .iter()
        .map(|(k, v)| format!("{k}: {v}\r\n"))
        .collect();
    let (code, body) = whole(open(net.addr, "POST", &path, &h, b""));
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&body));
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let url = v["url"].as_str().unwrap();
    url[url.find("/v1/archive/").unwrap()..].to_string()
}

fn household(lab: &Lab, name: &str, email: &str) -> Device {
    let mut d = lab.device(name);
    d.init(name);
    let s = d.client.signin_start(URL, email).unwrap();
    let mail = lab
        .outbox()
        .items()
        .into_iter()
        .rev()
        .find(|i| i.kind == "email" && i.to == email)
        .unwrap();
    let at = mail.text.find("#t=").unwrap() + 3;
    let token = mail.text[at..]
        .split_whitespace()
        .next()
        .unwrap()
        .to_string();
    let mut t = lab.transport(Arc::new(std::sync::atomic::AtomicBool::new(true)));
    use housewright_sync::Transport;
    let r = t
        .send(housewright_sync::HttpRequest {
            method: "POST".into(),
            url: format!("{URL}/v1/account/signin/confirm"),
            headers: vec![("content-type".into(), "application/json".into())],
            body: serde_json::json!({"token": token, "match_number": s.match_number})
                .to_string()
                .into_bytes(),
        })
        .unwrap();
    assert_eq!(r.status, 200);
    let session = d
        .client
        .signin_poll(URL, &s.signin, &s.poll_secret, None)
        .unwrap()
        .session
        .unwrap();
    let claim = d.client.household_claim(URL, &session).unwrap();
    d.client
        .setup(&mut d.store, URL, &format!("{name}'s phone"), Some(&claim))
        .unwrap();
    d
}

/// Make the household's server copy big (`mb` megabytes of batches), so
/// a download that is never read fills every buffer on the way.
fn fill(lab: &Lab, d: &Device, mb: usize) {
    let db = lab.server_db();
    let sp = space(d);
    let row = "x".repeat(1024 * 1024);
    for i in 0..mb {
        db.execute(
            "INSERT INTO batches (space, seq, batch_id, device, device_seq, received_ms, data) VALUES (?1, ?2, ?3, 'filler', ?4, 0, ?5)",
            rusqlite::params![sp, 100_000 + i as i64, format!("fill-{i}"), i as i64, row],
        )
        .unwrap();
    }
}

/// HO-2: downloads that are opened and never read hold a slot (and a
/// thread) only until the stall timeout; beyond the service's limit (and
/// one per household) the answer is "busy"; the server keeps answering.
#[test]
fn ho2_stalled_downloads_are_capped_and_released() {
    let lab = Lab::hosted("ho2-stall", |c| {
        c.limits.archive_streams = 2;
        c.limits.archive_stall_seconds = 1;
    });
    let a = household(&lab, "Ann", "ann@example.org");
    let b = household(&lab, "Bob", "bob@example.org");
    let c = household(&lab, "Cy", "cy@example.org");
    fill(&lab, &a, 24);
    fill(&lab, &b, 24);
    let net = listen(&lab);
    let ta1 = ticket(&lab, &net, &a);
    let ta2 = ticket(&lab, &net, &a);
    let tb = ticket(&lab, &net, &b);
    let tc = ticket(&lab, &net, &c);
    // Two downloads that are opened and never read.
    let sa = open(net.addr, "GET", &ta1, "", b"");
    assert_eq!(status_only(&sa), 200);
    let sb = open(net.addr, "GET", &tb, "", b"");
    assert_eq!(status_only(&sb), 200);
    // A second one of the same household: busy.
    assert_eq!(whole(open(net.addr, "GET", &ta2, "", b"")).0, 503);
    // Another household while the service's two are taken: busy.
    assert_eq!(whole(open(net.addr, "GET", &tc, "", b"")).0, 503);
    // The server still answers at once.
    let started = Instant::now();
    let (code, _) = whole(open(
        net.addr,
        "POST",
        "/v1/account/signin",
        "content-type: application/json\r\n",
        br#"{"email":"someone@example.org"}"#,
    ));
    assert_eq!(code, 200);
    assert!(started.elapsed() < Duration::from_secs(1));
    // The stalled ones are given up after the stall timeout; their slots
    // come back, and the "busy" tickets still work.
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut got = 0;
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(300));
        let (code, body) = whole(open(net.addr, "GET", &tc, "", b""));
        if code == 200 {
            got = body.len();
            break;
        }
        assert_eq!(code, 503);
    }
    assert!(got > 1024, "the busy ticket works once a slot is free");
    let (code, _) = whole(open(net.addr, "GET", &ta2, "", b""));
    assert_eq!(code, 200, "and the household's own place came back");
    drop((sa, sb));
}
