//! Regression tests for the 2026-11-29 server review that need real
//! sockets: timeouts, stalled connections, bodies refused before they are
//! read, the limit on uploads at once (SV-3), and the async workers kept
//! free while the database is busy (SV-1). The household is set up in
//! process (`Lab`); a second server on the same data folder listens on a
//! real port with short timeouts.

mod common;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use housewright_core::store::WallClock;
use housewright_crypto::encoding::unb64;
use housewright_crypto::{DeviceSecret, SpaceId};
use housewright_server::{AppState, Config, HttpLimits};

fn secret(d: &Device) -> DeviceSecret {
    DeviceSecret::from_bytes(&unb64(&d.store.sync_get("device_secret").unwrap().unwrap()).unwrap())
        .unwrap()
}
fn space(d: &Device) -> SpaceId {
    let c: serde_json::Value =
        serde_json::from_str(&d.store.sync_get("config").unwrap().unwrap()).unwrap();
    c["space"].as_str().unwrap().parse().unwrap()
}

/// A real server on the lab's data folder; dropped with the runtime.
struct Net {
    addr: SocketAddr,
    _rt: tokio::runtime::Runtime,
}

fn listen(lab: &Lab, workers: usize, edit: impl FnOnce(&mut HttpLimits)) -> Net {
    let mut cfg = Config::new(&lab.dir);
    let c = lab.clock.clone();
    cfg.clock = Arc::new(move || c.now_ms());
    cfg.recalls.enabled = false;
    cfg.http = HttpLimits {
        header_read: Duration::from_millis(500),
        body_idle: Duration::from_millis(500),
        request: Duration::from_secs(20),
        blob_request: Duration::from_secs(20),
        bodies: 1000,
        blob_bodies: 1000,
    };
    edit(&mut cfg.http);
    let state = AppState::open(cfg).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .enable_all()
        .build()
        .unwrap();
    rt.spawn(async move { housewright_server::serve_listener(state, "", listener).await });
    Net { addr, _rt: rt }
}

fn signed_headers(lab: &Lab, s: &DeviceSecret, method: &str, path: &str, body: &[u8]) -> String {
    let auth = housewright_crypto::request::sign_request(s, method, path, lab.clock.now_ms(), body)
        .unwrap();
    auth.headers()
        .iter()
        .map(|(k, v)| format!("{k}: {v}\r\n"))
        .collect()
}

/// Send a request head (and `body`, which may be shorter than `length`).
fn open(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &str,
    length: usize,
    body: &[u8],
) -> TcpStream {
    let mut t = TcpStream::connect(addr).unwrap();
    t.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let head = format!(
        "{method} {path} HTTP/1.1\r\nhost: test\r\nconnection: close\r\ncontent-length: {length}\r\n{headers}\r\n"
    );
    t.write_all(head.as_bytes()).unwrap();
    t.write_all(body).unwrap();
    t
}

/// The status of the answer on `t`, read until the server closes.
fn status(mut t: TcpStream) -> u16 {
    let mut buf = Vec::new();
    let _ = t.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    text.split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

fn call(addr: SocketAddr, method: &str, path: &str, headers: &str, body: &[u8]) -> (u16, Duration) {
    let started = Instant::now();
    let s = status(open(addr, method, path, headers, body.len(), body));
    (s, started.elapsed())
}

/// The server closed `t` (end of stream, or reset) within `within`.
fn closed(mut t: &TcpStream, within: Duration) -> bool {
    t.set_read_timeout(Some(within)).unwrap();
    let mut buf = [0u8; 4096];
    let deadline = Instant::now() + within;
    loop {
        match t.read(&mut buf) {
            Ok(0) => return true,
            Ok(_) => {} // an error answer before closing
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                return false;
            }
            Err(_) => return true,
        }
        if Instant::now() > deadline {
            return false;
        }
    }
}

/// `n` chained batches from `d`, following what it has already sent.
fn batches(lab: &Lab, d: &Device, n: usize) -> housewright_crypto::wire::PushOps {
    use housewright_crypto::batch::{batch_hash, new_batch_id, seal_batch};
    let s = secret(d);
    let ch = housewright_crypto::KeyChain::from_bytes(
        &unb64(&d.store.sync_get("chain").unwrap().unwrap()).unwrap(),
    )
    .unwrap();
    let sp = space(d);
    let first: u64 =
        serde_json::from_str(&d.store.sync_get("next_device_seq").unwrap().unwrap()).unwrap();
    let mut head: String =
        serde_json::from_str(&d.store.sync_get("own_head").unwrap().unwrap()).unwrap();
    let mut out = Vec::new();
    for seq in first..first + n as u64 {
        let b = seal_batch(
            &s,
            &ch,
            sp,
            new_batch_id().unwrap(),
            seq,
            &head,
            lab.clock.now_ms(),
            br#"{"ops":[]}"#,
        )
        .unwrap();
        head = batch_hash(&b).unwrap();
        out.push(b);
    }
    housewright_crypto::wire::PushOps { batches: out }
}

fn household(lab: &Lab) -> Device {
    let mut a = lab.device("Ana");
    a.init("Ana");
    a.setup();
    a.room(1, "Kitchen");
    a.sync();
    a
}

/// SV-3: 200 stalled connections (silent, half a header, half a body) do
/// not keep a real device out, and each is closed after the timeout.
#[test]
fn sv3_stalled_connections_are_closed_and_real_requests_still_answer() {
    let lab = Lab::new("sv3-stall");
    let a = household(&lab);
    let net = listen(&lab, 2, |_| {});
    let s = secret(&a);
    let sp = space(&a);
    let push = format!("/v1/s/{sp}/ops");
    let mut stalled = Vec::new();
    for i in 0..200 {
        let t = match i % 3 {
            0 => TcpStream::connect(net.addr).unwrap(),
            1 => {
                let mut t = TcpStream::connect(net.addr).unwrap();
                t.write_all(b"GET /v1/health HTTP/1.1\r\nhost: te").unwrap();
                t
            }
            _ => open(
                net.addr,
                "POST",
                &push,
                &signed_headers(&lab, &s, "POST", &push, b"{}"),
                1_000_000,
                b"{\"batches\":",
            ),
        };
        stalled.push(t);
    }
    let started = Instant::now();
    let keys = format!("/v1/s/{sp}/keys");
    let (st, took) = call(
        net.addr,
        "GET",
        &keys,
        &signed_headers(&lab, &s, "GET", &keys, b""),
        b"",
    );
    assert_eq!(st, 200);
    assert!(
        took < Duration::from_secs(1),
        "a real request took {took:?}"
    );
    let (st, _) = call(net.addr, "GET", "/v1/health", "", b"");
    assert_eq!(st, 200);
    // Every stalled connection is closed soon after the 0.5 s timeouts.
    std::thread::sleep(Duration::from_millis(1500).saturating_sub(started.elapsed()));
    let open_still = stalled
        .iter()
        .filter(|t| !closed(t, Duration::from_millis(1500)))
        .count();
    assert_eq!(open_still, 0, "{open_still} stalled connections still open");
}

/// SV-3: an upload from a device the server does not know is refused
/// from its headers, before any of its 26 MB is sent.
#[test]
fn sv3_an_unknown_device_is_refused_before_its_body_is_read() {
    let lab = Lab::new("sv3-unknown");
    let a = household(&lab);
    let net = listen(&lab, 2, |_| {});
    let sp = space(&a);
    let stranger = DeviceSecret::generate().unwrap();
    let path = format!("/v1/s/{sp}/blobs/{}", "ab".repeat(16));
    let started = Instant::now();
    // The headers promise 26 MB, and nothing more is ever sent.
    let t = open(
        net.addr,
        "PUT",
        &path,
        &signed_headers(&lab, &stranger, "PUT", &path, b"x"),
        26 * 1024 * 1024,
        b"",
    );
    assert_eq!(status(t), 401);
    // The 401 itself shows the body was never waited for (waiting would
    // end in a 408). The bound is loose so a busy machine cannot fail it.
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    // Headers that are not a signature at all: the same, at once.
    let t = open(net.addr, "PUT", &path, "", 26 * 1024 * 1024, b"");
    assert_eq!(status(t), 401);
    // A device of another household: refused for that, before its body.
    let mut b = lab.device("Ben");
    b.init("Ben");
    b.setup();
    let other = secret(&b);
    let t = open(
        net.addr,
        "PUT",
        &path,
        &signed_headers(&lab, &other, "PUT", &path, b"x"),
        26 * 1024 * 1024,
        b"",
    );
    assert_eq!(status(t), 403);
}

/// SV-3: when every upload slot is taken, another upload is told "busy"
/// at once (it does not queue in memory), and everything else answers.
#[test]
fn sv3_uploads_beyond_the_limit_are_told_busy() {
    let lab = Lab::new("sv3-busy");
    let a = household(&lab);
    let net = listen(&lab, 2, |l| {
        l.blob_bodies = 1;
        l.body_idle = Duration::from_millis(800);
    });
    let s = secret(&a);
    let sp = space(&a);
    let file = vec![9u8; 4096];
    let path = format!("/v1/s/{sp}/blobs/{}", "cd".repeat(16));
    // A slow upload holds the one slot.
    let slow = open(
        net.addr,
        "PUT",
        &path,
        &signed_headers(&lab, &s, "PUT", &path, &file),
        file.len(),
        &file[..100],
    );
    std::thread::sleep(Duration::from_millis(100));
    let other = format!("/v1/s/{sp}/blobs/{}", "ef".repeat(16));
    let (st, took) = call(
        net.addr,
        "PUT",
        &other,
        &signed_headers(&lab, &s, "PUT", &other, &file),
        &file,
    );
    assert_eq!(st, 503);
    // Told at once, not queued; a loose bound for a busy machine.
    assert!(took < Duration::from_secs(5));
    let (st, _) = call(net.addr, "GET", "/v1/health", "", b"");
    assert_eq!(st, 200);
    // The stalled one is ended by the body timeout; the slot comes back.
    assert_ne!(status(slow), 200);
    let (st, _) = call(
        net.addr,
        "PUT",
        &other,
        &signed_headers(&lab, &s, "PUT", &other, &file),
        &file,
    );
    assert_eq!(st, 200);
}

/// SV-1: `/v1/health` and the link page answer while a slow 20 MB upload,
/// a push into a household of 150 MB and a crowd of signed reads are in
/// progress, on a server with only two async workers.
#[test]
fn sv1_health_and_the_link_page_answer_while_the_server_is_busy() {
    let lab = Lab::new("sv1-busy");
    let a = household(&lab);
    let s = secret(&a);
    let sp = space(&a);
    {
        let mut db = lab.server_db();
        let tx = db.transaction().unwrap();
        let data = "x".repeat(1024 * 1024);
        for i in 0..150 {
            tx.execute(
                "INSERT INTO batches (space, seq, batch_id, device, device_seq, received_ms, data)
                 VALUES (?1, ?2, ?3, 'seed', ?4, 0, ?5)",
                rusqlite::params![
                    sp.to_string(),
                    1_000_000 + i,
                    format!("seed-{i}"),
                    i + 1,
                    data
                ],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    let net = listen(&lab, 2, |_| {});
    let addr = net.addr;
    let mut busy = Vec::new();
    // A slow upload: 20 MB in 1 MB pieces, one every 100 ms.
    {
        let file = vec![3u8; 20 * 1024 * 1024];
        let path = format!("/v1/s/{sp}/blobs/{}", "12".repeat(16));
        let headers = signed_headers(&lab, &s, "PUT", &path, &file);
        busy.push(std::thread::spawn(move || {
            let mut t = open(addr, "PUT", &path, &headers, file.len(), b"");
            for chunk in file.chunks(1024 * 1024) {
                t.write_all(chunk).unwrap();
                std::thread::sleep(Duration::from_millis(100));
            }
            status(t)
        }));
    }
    // A push of 64 batches into the 150 MB household.
    {
        let body = serde_json::to_vec(&batches(&lab, &a, 64)).unwrap();
        let path = format!("/v1/s/{sp}/ops");
        let headers = signed_headers(&lab, &s, "POST", &path, &body);
        busy.push(std::thread::spawn(move || {
            call(addr, "POST", &path, &headers, &body).0
        }));
    }
    // A crowd of signed reads that each take the database lock.
    for _ in 0..8 {
        for p in [
            format!("/v1/s/{sp}/keys"),
            format!("/v1/s/{sp}/devices"),
            format!("/v1/s/{sp}/roster"),
        ] {
            let headers = signed_headers(&lab, &s, "GET", &p, b"");
            busy.push(std::thread::spawn(move || {
                call(addr, "GET", &p, &headers, b"").0
            }));
        }
    }
    let mut worst = Duration::ZERO;
    let until = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < until {
        for p in ["/v1/health", "/l/"] {
            let (st, took) = call(addr, "GET", p, "", b"");
            assert_eq!(st, 200, "{p}");
            worst = worst.max(took);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // Before the fix one push held the lock for many seconds. Three
    // seconds is far below that and safe on a loaded test machine.
    assert!(
        worst < Duration::from_secs(3),
        "slowest answer {worst:?}"
    );
    for h in busy {
        assert_eq!(h.join().unwrap(), 200);
    }
}
