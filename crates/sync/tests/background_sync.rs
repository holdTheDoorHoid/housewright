//! Background sync steps (D-316, review B1): the phone's hourly sync while
//! the app is closed gets a short allowance, and the whole step must end
//! within it, whatever the server does. A step cut short leaves nothing
//! half done: the next step, in the background or in the open app,
//! carries on.

mod common;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use housewright_core::store::WallClock;
use housewright_sync::{HttpRequest, HttpResponse, Invitee, SyncClient, SyncReport, Transport};

const ALLOWANCE: u64 = 5_000;

/// What a recording transport saw: each request's address and time limit.
type Seen = Arc<Mutex<Vec<(String, Option<Duration>)>>>;

/// The lab's transport, writing down each request's time limit. It can
/// play a slow server (each answer takes `cost_ms` on the shared clock,
/// and a request whose limit is shorter fails the way the native
/// transport does) or one that stops answering after `answers` more
/// requests (`u64::MAX`: never stops).
struct Recorder {
    inner: LabTransport,
    seen: Seen,
    clock: housewright_core::store::ManualClock,
    cost_ms: Arc<AtomicU64>,
    answers: Arc<AtomicU64>,
}

/// What the native transport (ureq) says when a request runs out of time.
const TIMED_OUT: &str = "timeout: global";

impl Transport for Recorder {
    fn send(&mut self, req: HttpRequest) -> Result<HttpResponse, String> {
        self.send_within(req, usize::MAX, None)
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
        self.seen.lock().unwrap().push((req.url.clone(), timeout));
        let limit = timeout.map_or(u64::MAX, |t| t.as_millis() as u64);
        let left = self.answers.load(Ordering::SeqCst);
        if left != u64::MAX {
            self.answers.store(left.saturating_sub(1), Ordering::SeqCst);
        }
        if left == 0 {
            // Never answers: the request takes all the time it is given.
            assert!(timeout.is_some(), "a request without a limit would hang");
            self.clock.advance(limit);
            return Err(TIMED_OUT.into());
        }
        let cost = self.cost_ms.load(Ordering::SeqCst);
        if cost > limit {
            self.clock.advance(limit);
            return Err(TIMED_OUT.into());
        }
        self.clock.advance(cost);
        self.inner.send_limited(req, max)
    }
}

struct Handles {
    seen: Seen,
    cost_ms: Arc<AtomicU64>,
    answers: Arc<AtomicU64>,
}

fn record(lab: &Lab, d: &mut Device) -> Handles {
    let h = Handles {
        seen: Default::default(),
        cost_ms: Default::default(),
        answers: Arc::new(AtomicU64::new(u64::MAX)),
    };
    d.client = SyncClient::new(Box::new(Recorder {
        inner: lab.transport(d.online.clone()),
        seen: h.seen.clone(),
        clock: d.clock.clone(),
        cost_ms: h.cost_ms.clone(),
        answers: h.answers.clone(),
    }));
    h
}

fn bg_step(d: &mut Device) -> housewright_sync::Result<SyncReport> {
    d.client
        .sync_step_background(&mut d.store, &mut d.blobs, ALLOWANCE)
}

fn step(d: &mut Device) -> housewright_sync::Result<SyncReport> {
    d.client.sync_step(&mut d.store, &mut d.blobs)
}

/// Two devices of one household, each with changes the other lacks
/// (rooms and a photo), so a sync has pulls, pushes and files to do.
fn household(name: &str) -> (Lab, Device, Device, String) {
    let lab = Lab::new(name);
    let mut a = lab.device("ana");
    let mut b = lab.device("ben");
    a.init("Ana");
    a.setup();
    pair(&mut a, &mut b, Invitee::MyDevice);
    for i in 0..6u128 {
        a.room(10 + i, &format!("Room {i}"));
        a.sync();
    }
    let photo = a.attach_photo(b"a small photo of the boiler");
    a.sync();
    for i in 0..3u128 {
        b.room(500 + i, &format!("Ben's shed {i}"));
    }
    (lab, a, b, photo.sha256)
}

/// Both devices have everything.
fn converged(a: &mut Device, b: &mut Device, photo: &str) {
    a.sync();
    for i in 0..6u128 {
        assert_eq!(b.room_name(10 + i).as_deref(), Some(&*format!("Room {i}")));
    }
    for i in 0..3u128 {
        assert_eq!(
            a.room_name(500 + i).as_deref(),
            Some(&*format!("Ben's shed {i}"))
        );
    }
    assert!(has_blob(b, photo), "the file came too");
    assert_eq!(a.entities(), b.entities());
    assert_eq!(SyncClient::pending_count(&b.store).unwrap(), 0);
}

#[test]
fn every_request_of_a_background_step_carries_its_allowance() {
    let (lab, mut a, mut b, photo) = household("bg-limits");
    let h = record(&lab, &mut b);
    let mut steps = 0;
    loop {
        let r = bg_step(&mut b).expect("each background step succeeds");
        steps += 1;
        assert!(steps < 50, "background steps make progress");
        if !r.unfinished {
            break;
        }
    }
    let seen = std::mem::take(&mut *h.seen.lock().unwrap());
    assert!(seen.iter().any(|(u, _)| u.contains("/blobs/")), "files too");
    for (u, t) in &seen {
        assert_eq!(*t, Some(Duration::from_millis(ALLOWANCE)), "{u}");
    }
    // An ordinary step's requests carry none (the transport's own limit).
    b.room(600, "Porch");
    while step(&mut b).unwrap().unfinished {}
    let seen = std::mem::take(&mut *h.seen.lock().unwrap());
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|(_, t)| t.is_none()), "{seen:?}");
    converged(&mut a, &mut b, &photo);
}

#[test]
fn a_background_step_ends_within_its_allowance() {
    let (lab, mut a, mut b, photo) = household("bg-time");
    let h = record(&lab, &mut b);
    // A slow server: every answer takes 1.2 seconds.
    h.cost_ms.store(1_200, Ordering::SeqCst);
    let mut steps = 0;
    let mut most = 0;
    loop {
        let before = b.clock.now_ms();
        let n = h.seen.lock().unwrap().len();
        let r = bg_step(&mut b).expect("a slow server is only slow");
        let took = b.clock.now_ms() - before;
        let made = h.seen.lock().unwrap().len() - n;
        assert!(took <= ALLOWANCE, "a step took {took} ms");
        assert!(made <= 8, "a step made {made} requests");
        most = most.max(made);
        steps += 1;
        assert!(steps < 200, "background steps make progress");
        if !r.unfinished {
            break;
        }
    }
    assert!(most >= 2, "a step is not one request only ({most})");
    // Each request was given only what was left of the allowance.
    let seen = h.seen.lock().unwrap().clone();
    assert!(
        seen.iter()
            .any(|(_, t)| t.is_some_and(|t| t < Duration::from_millis(ALLOWANCE)))
    );
    h.cost_ms.store(0, Ordering::SeqCst);
    converged(&mut a, &mut b, &photo);
}

#[test]
fn a_very_slow_server_cannot_stretch_a_background_step() {
    let (lab, mut a, mut b, photo) = household("bg-slower");
    let h = record(&lab, &mut b);
    // Every answer takes 1.7 seconds: the third request of a step would
    // end past the allowance, so it is given only what is left.
    h.cost_ms.store(1_700, Ordering::SeqCst);
    for _ in 0..3 {
        let before = b.clock.now_ms();
        match bg_step(&mut b) {
            Err(e) => assert_eq!(e.code(), "offline", "{e}"),
            Ok(r) => assert!(r.unfinished, "{r:?}"),
        }
        let took = b.clock.now_ms() - before;
        assert!(took <= ALLOWANCE, "a step took {took} ms");
    }
    // The open app, later, with a healthy server: nothing was left broken.
    h.cost_ms.store(0, Ordering::SeqCst);
    b.sync();
    converged(&mut a, &mut b, &photo);
}

#[test]
fn a_background_step_makes_few_requests_even_on_a_fast_server() {
    let (lab, mut a, mut b, photo) = household("bg-count");
    let h = record(&lab, &mut b);
    loop {
        let n = h.seen.lock().unwrap().len();
        let r = bg_step(&mut b).unwrap();
        let made = h.seen.lock().unwrap().len() - n;
        assert!(made <= 8, "a step made {made} requests");
        if !r.unfinished {
            break;
        }
    }
    converged(&mut a, &mut b, &photo);
}

#[test]
fn a_server_that_never_answers_stops_a_background_step_and_sync_carries_on() {
    let (lab, mut a, mut b, photo) = household("bg-hang");
    let h = record(&lab, &mut b);
    // The server answers a few requests (some work is saved), then never
    // again; then the same at the very next step.
    for answered in [3, 1] {
        h.answers.store(answered, Ordering::SeqCst);
        let before = b.clock.now_ms();
        let n = h.seen.lock().unwrap().len();
        // Either the step fails as "can't reach the server", or (a pull
        // page that does not arrive is asked for again, smaller: D-100)
        // the retry finds no time left and the step stops for now.
        match bg_step(&mut b) {
            Err(e) => assert_eq!(e.code(), "offline", "{e}"),
            Ok(r) => assert!(r.unfinished, "{r:?}"),
        }
        assert!(
            b.clock.now_ms() - before <= ALLOWANCE,
            "it returned promptly"
        );
        assert_eq!(
            h.seen.lock().unwrap().len() - n,
            answered as usize + 1,
            "the unanswered request was the step's last"
        );
    }
    // The server is healthy again: an ordinary sync completes and both
    // devices have everything.
    h.answers.store(u64::MAX, Ordering::SeqCst);
    let r = b.sync();
    assert!(!r.unfinished);
    assert!(b.client.status(&b.store).unwrap().last_error.is_none());
    converged(&mut a, &mut b, &photo);
}

#[test]
fn background_and_ordinary_steps_alternating_end_like_one_caller() {
    // The phone's receiver and the open app take turns on one core.
    let (lab, mut a, mut b, photo) = household("bg-alternate");
    let _h = record(&lab, &mut b);
    let mut background = true;
    let mut steps = 0;
    loop {
        let r = if background {
            bg_step(&mut b)
        } else {
            step(&mut b)
        }
        .expect("each step succeeds");
        background = !background;
        steps += 1;
        assert!(steps < 100, "the steps make progress");
        if !r.unfinished {
            break;
        }
    }
    converged(&mut a, &mut b, &photo);

    // The same household, synced by one caller: the same result.
    let (_lab2, mut a2, mut b2, photo2) = household("bg-one-caller");
    b2.sync();
    converged(&mut a2, &mut b2, &photo2);
    let names = |d: &Device| {
        (0..6u128)
            .map(|i| d.room_name(10 + i))
            .chain((0..3u128).map(|i| d.room_name(500 + i)))
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&b), names(&b2));
}

#[test]
fn a_background_allowance_outside_its_range_is_refused() {
    let (_lab, _a, mut b, _) = household("bg-range");
    for ms in [0, 999, 10_001, u64::MAX] {
        let e = b
            .client
            .sync_step_background(&mut b.store, &mut b.blobs, ms)
            .unwrap_err();
        assert_eq!(e.code(), "invalid");
    }
    assert!(
        b.client.status(&b.store).unwrap().last_error.is_none(),
        "nothing was tried"
    );
}

/// The real native transport against a server that accepts the
/// connection and never answers: the request returns after about its
/// time limit, not the transport's own 60 seconds.
#[cfg(feature = "native-http")]
#[test]
fn the_native_transport_gives_up_after_the_allowance() {
    use std::time::Instant;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for s in listener.incoming() {
            // Accept, read nothing, answer nothing.
            held.push(s);
        }
    });
    let mut t = housewright_sync::native::UreqTransport::default();
    let started = Instant::now();
    let e = t
        .send_within(
            HttpRequest {
                method: "GET".into(),
                url: format!("http://127.0.0.1:{port}/v1/health"),
                headers: vec![],
                body: vec![],
            },
            housewright_sync::limits::SMALL,
            Some(Duration::from_millis(1_500)),
        )
        .unwrap_err();
    let took = started.elapsed();
    assert!(e.contains("timeout"), "{e}");
    assert!(
        took >= Duration::from_millis(1_400) && took < Duration::from_secs(5),
        "took {took:?}"
    );
}
