//! The sync client against a server that misbehaves on purpose (security
//! review 2026-11-29, findings SY-1 and later): a real server underneath,
//! with a hook that rewrites or answers chosen requests.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::*;
use housewright_core::model::Role;
use housewright_core::store::WallClock;
use housewright_sync::{HttpRequest, HttpResponse, SyncClient, Transport};
use serde_json::{Value, json};

type HookFn = Box<dyn FnMut(&mut HttpRequest) -> Option<HttpResponse> + Send>;

/// The lab's transport with a hook in front. Stops answering after 5000
/// requests, so a client that loops forever fails the test, not hangs it.
struct Hooked {
    inner: LabTransport,
    hook: HookFn,
    calls: Arc<AtomicUsize>,
}

impl Transport for Hooked {
    fn send(&mut self, mut req: HttpRequest) -> Result<HttpResponse, String> {
        if self.calls.fetch_add(1, Ordering::SeqCst) > 5000 {
            return Err("the test stopped a client that does not stop".into());
        }
        if let Some(r) = (self.hook)(&mut req) {
            return Ok(r);
        }
        self.inner.send(req)
    }
}

/// Give `d` a hooked transport; returns its request counter.
fn hook(
    lab: &Lab,
    d: &mut Device,
    f: impl FnMut(&mut HttpRequest) -> Option<HttpResponse> + Send + 'static,
) -> Arc<AtomicUsize> {
    let calls = Arc::new(AtomicUsize::new(0));
    d.client = SyncClient::new(Box::new(Hooked {
        inner: lab.transport(d.online.clone()),
        hook: Box::new(f),
        calls: calls.clone(),
    }));
    calls
}

fn answer(status: u16, v: Value) -> HttpResponse {
    HttpResponse {
        status,
        headers: vec![("content-type".into(), "application/json".into())],
        body: serde_json::to_vec(&v).unwrap(),
    }
}

fn after_of(url: &str) -> u64 {
    url.split("after=")
        .nth(1)
        .and_then(|r| r.split('&').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

fn is_pull(req: &HttpRequest) -> bool {
    req.method == "GET" && req.url.contains("/ops?")
}

/// A hook that answers every pull with pages of one batch (the request is
/// signed, so it is sent unchanged and the answer cut short).
fn one_per_page(
    lab: &Lab,
    d: &Device,
    mut then: impl FnMut() + Send + 'static,
) -> impl FnMut(&mut HttpRequest) -> Option<HttpResponse> + Send + 'static {
    let mut inner = lab.transport(d.online.clone());
    move |req| {
        if !is_pull(req) {
            return None;
        }
        let mut r = inner.send(req.clone()).unwrap();
        let mut v: Value = serde_json::from_slice(&r.body).unwrap();
        let list = v["batches"].as_array_mut().unwrap();
        if list.len() > 1 {
            list.truncate(1);
            v["more"] = json!(true);
        }
        r.body = serde_json::to_vec(&v).unwrap();
        then();
        Some(r)
    }
}

// -- SY-1: every server-driven loop ends -----------------------------------

#[test]
fn a_server_that_always_has_more_cannot_keep_a_sync_going() {
    let lab = Lab::new("sy1-more");
    let mut a = lab.device("ana");
    a.init("Ana");
    a.room(1, "Hall");
    a.setup();
    a.sync();
    let calls = hook(&lab, &mut a, |req| {
        is_pull(req).then(|| {
            answer(
                200,
                json!({"batches": [], "more": true, "head": after_of(&req.url), "roster_version": 0}),
            )
        })
    });
    let e = a.try_sync().unwrap_err();
    assert_eq!(e.code(), "invalid", "{e}");
    assert!(
        calls.load(Ordering::SeqCst) < 20,
        "ended within a few requests"
    );
    assert!(!e.plain().contains('{'), "plain words: {}", e.plain());
}

#[test]
fn numbers_that_keep_going_back_are_not_a_restore() {
    let lab = Lab::new("sy1-back");
    let mut a = lab.device("ana");
    a.init("Ana");
    a.room(1, "Hall");
    a.setup();
    a.sync();
    let app = lab.transport(a.online.clone());
    let inner = Arc::new(std::sync::Mutex::new(app));
    let calls = hook(&lab, &mut a, move |req| {
        if !is_pull(req) {
            return None;
        }
        if after_of(&req.url) > 0 {
            // "I was restored": my numbers are below yours.
            return Some(answer(
                200,
                json!({"batches": [], "more": false, "head": 0, "roster_version": 0}),
            ));
        }
        // From the start: the real page, but always "more".
        let mut r = inner.lock().unwrap().send(req.clone()).unwrap();
        let mut v: Value = serde_json::from_slice(&r.body).unwrap();
        v["more"] = json!(true);
        r.body = serde_json::to_vec(&v).unwrap();
        Some(r)
    });
    let e = a.try_sync().unwrap_err();
    assert_eq!(e.code(), "invalid", "{e}");
    assert!(calls.load(Ordering::SeqCst) < 20);
}

#[test]
fn a_server_that_keeps_losing_this_devices_batches_cannot_loop_the_push() {
    let lab = Lab::new("sy1-chain");
    let mut a = lab.device("ana");
    a.init("Ana");
    a.setup();
    a.sync();
    // More than one batch's worth of changes.
    for i in 0..450u128 {
        a.room(1000 + i, &format!("Room {i}"));
    }
    let app = lab.transport(a.online.clone());
    let inner = Arc::new(std::sync::Mutex::new(app));
    let first: Arc<std::sync::Mutex<Option<u64>>> = Default::default();
    let calls = hook(&lab, &mut a, move |req| {
        if req.method == "POST" && req.url.ends_with("/ops") {
            let v: Value = serde_json::from_slice(&req.body).unwrap();
            let seq = v["batches"][0]["header"]["device_seq"].as_u64().unwrap();
            let mut f = first.lock().unwrap();
            if f.is_none() || *f == Some(seq) {
                // The first batch is always accepted...
                *f = Some(seq);
                return Some(inner.lock().unwrap().send(req.clone()).unwrap());
            }
            // ...every later one "breaks the chain"...
            return Some(answer(
                409,
                json!({"error": {"code": "chain", "message": "missing earlier batches"}}),
            ));
        }
        // ...and the server says it holds none of this device's batches.
        if req.method == "GET" && req.url.contains("/chain/") && req.url.matches('/').count() == 7 {
            return Some(answer(200, json!({"seq": 0, "missing": []})));
        }
        None
    });
    let e = a.try_sync().unwrap_err();
    assert_eq!(e.code(), "invalid", "{e}");
    assert!(
        calls.load(Ordering::SeqCst) < 30,
        "{} requests",
        calls.load(Ordering::SeqCst)
    );
}

/// An honest server that is slow: one sync stops after its time, cleanly,
/// and the next syncs carry on from where it stopped until everything is
/// here. Each page here takes two minutes and holds one batch.
#[test]
fn a_long_first_sync_stops_cleanly_and_carries_on() {
    let lab = Lab::new("sy1-budget");
    let mut a = lab.device("ana");
    let mut b = lab.device("ben");
    a.init("Ana");
    a.setup();
    pair(&mut a, &mut b, housewright_sync::Invitee::MyDevice);
    for i in 0..6u128 {
        a.room(10 + i, &format!("Room {i}"));
        a.sync();
    }
    let clock = lab.clock.clone();
    let f = one_per_page(&lab, &b, move || clock.advance(2 * 60_000));
    hook(&lab, &mut b, f);
    let r = b.sync();
    assert!(r.unfinished, "the first sync stops after its time");
    assert!(b.room_name(15).is_none(), "not everything is here yet");
    let s = b.client.status(&b.store).unwrap();
    assert!(s.last_error.is_none(), "stopping for now is not an error");
    let mut n = 1;
    while b.sync().unfinished {
        n += 1;
        assert!(n < 10, "every sync makes progress");
    }
    for i in 0..6u128 {
        assert_eq!(b.room_name(10 + i).as_deref(), Some(&*format!("Room {i}")));
    }
}

/// Part 2: the same sync as short steps, each a few requests, with
/// everything saved between them.
#[test]
fn sync_in_short_steps_gets_everything() {
    let lab = Lab::new("sy1-steps");
    let mut a = lab.device("ana");
    let mut b = lab.device("ben");
    a.init("Ana");
    a.setup();
    pair(&mut a, &mut b, housewright_sync::Invitee::MyDevice);
    for i in 0..6u128 {
        a.room(10 + i, &format!("Room {i}"));
        a.sync();
    }
    let photo = a.attach_photo(b"a small photo of the boiler");
    a.sync();
    b.room(500, "Ben's shed");
    let f = one_per_page(&lab, &b, || {});
    let calls = hook(&lab, &mut b, f);
    let mut steps = 0;
    let mut most = 0;
    loop {
        let before = calls.load(Ordering::SeqCst);
        let r = b
            .client
            .sync_step(&mut b.store, &mut b.blobs)
            .expect("each step succeeds");
        most = most.max(calls.load(Ordering::SeqCst) - before);
        steps += 1;
        assert!(steps < 50, "steps make progress");
        if !r.unfinished {
            break;
        }
    }
    assert!(steps > 2, "it took several steps ({steps})");
    assert!(most <= 8, "each step is short ({most} requests at most)");
    for i in 0..6u128 {
        assert_eq!(b.room_name(10 + i).as_deref(), Some(&*format!("Room {i}")));
    }
    assert!(has_blob(&b, &photo.sha256), "files came too");
    a.sync();
    assert_eq!(
        a.room_name(500).as_deref(),
        Some("Ben's shed"),
        "and went up"
    );
}

// -- SY-4: held batches are bounded and cleared ------------------------------

fn secret_of(d: &Device) -> housewright_crypto::DeviceSecret {
    use housewright_crypto::encoding::unb64;
    housewright_crypto::DeviceSecret::from_bytes(
        &unb64(&d.store.sync_get("device_secret").unwrap().unwrap()).unwrap(),
    )
    .unwrap()
}

fn chain_of(d: &Device) -> housewright_crypto::KeyChain {
    use housewright_crypto::encoding::unb64;
    housewright_crypto::KeyChain::from_bytes(
        &unb64(&d.store.sync_get("chain").unwrap().unwrap()).unwrap(),
    )
    .unwrap()
}

fn space_of(d: &Device) -> housewright_crypto::SpaceId {
    let c: Value = serde_json::from_str(&d.store.sync_get("config").unwrap().unwrap()).unwrap();
    c["space"].as_str().unwrap().parse().unwrap()
}

/// Batches `seqs` of device `d`, properly signed by it (a colluding member
/// hands them to the server), as pulled entries numbered from `first`.
fn forged_page(lab: &Lab, d: &Device, seqs: &[u64], first: u64, prev: &str) -> Vec<Value> {
    use housewright_crypto::batch::{new_batch_id, seal_batch};
    let s = secret_of(d);
    let ch = chain_of(d);
    let sp = space_of(d);
    let body = serde_json::to_vec(&json!({"rosters": [], "ops": []})).unwrap();
    seqs.iter()
        .enumerate()
        .map(|(i, &n)| {
            let b = seal_batch(
                &s,
                &ch,
                sp,
                new_batch_id().unwrap(),
                n,
                prev,
                lab.clock.now_ms(),
                &body,
            )
            .unwrap();
            json!({"seq": first + i as u64, "received_ms": lab.clock.now_ms(), "batch": b})
        })
        .collect()
}

#[test]
fn far_ahead_batches_are_not_hoarded_and_a_removed_device_leaves_none() {
    let lab = Lab::new("sy4-gap");
    let mut a = lab.device("ana");
    let mut b = lab.device("ben");
    a.init("Ana");
    a.setup();
    pair(
        &mut a,
        &mut b,
        housewright_sync::Invitee::NewPerson {
            name: "Ben".into(),
            role: Role::Member,
        },
    );
    b.room(5, "Shed");
    b.sync();
    a.sync();
    let ben = secret_of(&b).public().id;
    // Ten of Ben's batches a little ahead of his chain (kept while the gap
    // is filled) and 500 far ahead, shown once.
    let seqs: Vec<u64> = (5..15).chain(100..600).collect();
    let page = Arc::new(std::sync::Mutex::new(Some(forged_page(
        &lab,
        &b,
        &seqs,
        0,
        &"ab".repeat(32),
    ))));
    hook(&lab, &mut a, move |req| {
        if !is_pull(req) {
            return None;
        }
        let batches = page.lock().unwrap().take()?;
        let after = after_of(&req.url);
        let batches: Vec<Value> = batches
            .into_iter()
            .enumerate()
            .map(|(i, mut v)| {
                v["seq"] = json!(after + 1 + i as u64);
                v
            })
            .collect();
        let head = after + batches.len() as u64;
        Some(answer(
            200,
            json!({"batches": batches, "more": false, "head": head, "roster_version": 0}),
        ))
    });
    a.sync();
    let gap = a.store.sync_keys(&format!("gap:{ben}:")).unwrap().len();
    assert!((1..=64).contains(&gap), "{gap} batches held for one device");

    // Ben is removed: nothing of his is kept waiting.
    a.client
        .remove_device(&mut a.store, &mut a.blobs, &ben.to_string(), None)
        .unwrap();
    a.sync();
    assert!(
        a.store
            .sync_keys(&format!("gap:{ben}:"))
            .unwrap()
            .is_empty()
    );
    assert!(
        a.store
            .sync_keys(&format!("held:{ben}:"))
            .unwrap()
            .is_empty()
    );
}

// -- SY-5: founding history is applied only as the committed chain ---------

#[test]
fn a_forged_history_batch_is_never_applied() {
    use housewright_crypto::batch::{ZERO_HASH, new_batch_id, seal_batch};
    let lab = Lab::new("sy5-history");
    let mut a = lab.device("ana");
    a.init("Ana");
    // Enough history before sync is set up for several history batches.
    for i in 0..450u128 {
        a.room(1000 + i, &format!("Room {i}"));
    }
    a.setup();
    a.sync();
    let mut b = lab.device("ben");
    pair(
        &mut a,
        &mut b,
        housewright_sync::Invitee::NewPerson {
            name: "Ben".into(),
            role: Role::Member,
        },
    );
    // A change in Ben's name, never synced by Ben...
    b.room(9000, "Written as Ben");
    let ops: Vec<housewright_core::oplog::Op> = b
        .store
        .unsynced_ops(0, 10_000)
        .unwrap()
        .into_iter()
        .map(|(_, o)| o)
        .filter(|o| {
            o.entity == housewright_core::ids::RoomId(uuid::Uuid::from_u128(9000)).to_string()
        })
        .collect();
    assert!(!ops.is_empty());
    // ...that the founding device (colluding with the server) puts into a
    // forged "history batch 1", shown only to a new device.
    let founder = secret_of(&a);
    let forged = seal_batch(
        &founder,
        &chain_of(&a),
        space_of(&a),
        new_batch_id().unwrap(),
        1,
        ZERO_HASH,
        lab.clock.now_ms(),
        &serde_json::to_vec(&json!({"rosters": [], "ops": ops})).unwrap(),
    )
    .unwrap();
    let forged = serde_json::to_value(&forged).unwrap();
    let fid = founder.public().id.to_string();
    let mut c = lab.device("ana2");
    let mut inner = lab.transport(c.online.clone());
    hook(&lab, &mut c, move |req| {
        if !is_pull(req) {
            return None;
        }
        let mut r = inner.send(req.clone()).unwrap();
        let mut v: Value = serde_json::from_slice(&r.body).unwrap();
        for p in v["batches"].as_array_mut().unwrap() {
            let h = &p["batch"]["header"];
            if h["device"].as_str() == Some(&fid) && h["device_seq"] == json!(1) {
                p["batch"] = forged.clone();
            }
        }
        r.body = serde_json::to_vec(&v).unwrap();
        Some(r)
    });
    pair(&mut a, &mut c, housewright_sync::Invitee::MyDevice);
    c.sync();
    assert_eq!(c.room_name(9000), None, "nothing of the forged batch");
    assert_eq!(
        c.room_name(1000).as_deref(),
        Some("Room 0"),
        "the real history"
    );
    assert_eq!(c.room_name(1449).as_deref(), Some("Room 449"));
}

// -- SY-7: what other devices and the server write is shown safely ---------

#[test]
fn device_names_are_shown_short_and_plain() {
    let lab = Lab::new("sy7-names");
    let mut a = lab.device("ana");
    a.init("Ana");
    a.setup();
    let long = format!("Ben\u{202E}evil\u{0007}{}", "x".repeat(200));
    let mut b = lab.device(&long);
    pair(&mut a, &mut b, housewright_sync::Invitee::MyDevice);
    for d in a.client.devices(&a.store).unwrap() {
        assert!(d.name.chars().count() <= 64, "{}", d.name);
        assert!(!d.name.contains('\u{202E}') && !d.name.contains('\u{0007}'));
    }
}

// -- SY-8: unreadable batches are kept by the author's own number ----------

/// Batches `seqs` of `d`, each sealed over `plain` (not a batch this app
/// can read), chained from `prev`.
fn unreadable_chain(lab: &Lab, d: &Device, first: u64, n: u64, prev: &str) -> Vec<Value> {
    use housewright_crypto::batch::{batch_hash, new_batch_id, seal_batch};
    let s = secret_of(d);
    let ch = chain_of(d);
    let sp = space_of(d);
    let mut prev = prev.to_string();
    (first..first + n)
        .map(|seq| {
            let b = seal_batch(
                &s,
                &ch,
                sp,
                new_batch_id().unwrap(),
                seq,
                &prev,
                lab.clock.now_ms(),
                br#"{"from":"a newer version"}"#,
            )
            .unwrap();
            prev = batch_hash(&b).unwrap();
            serde_json::to_value(&b).unwrap()
        })
        .collect()
}

#[test]
fn unreadable_batches_under_one_server_number_are_both_kept() {
    let lab = Lab::new("sy8-unread");
    let mut a = lab.device("ana");
    let mut b = lab.device("ben");
    a.init("Ana");
    a.setup();
    pair(&mut a, &mut b, housewright_sync::Invitee::MyDevice);
    b.sync();
    a.sync();
    let next: u64 =
        serde_json::from_str(&b.store.sync_get("next_device_seq").unwrap().unwrap()).unwrap();
    let head: String =
        serde_json::from_str(&b.store.sync_get("own_head").unwrap().unwrap()).unwrap();
    let mut two = unreadable_chain(&lab, &b, next, 2, &head);
    let second = two.pop().unwrap();
    let first = two.pop().unwrap();
    // The server shows the first under number N, then "is restored" and
    // shows the second under the same N.
    let step = Arc::new(AtomicUsize::new(0));
    hook(&lab, &mut a, move |req| {
        if !is_pull(req) {
            return None;
        }
        let after = after_of(&req.url);
        let n = 1_000;
        let page = |batch: &Value| {
            json!({"batches": [{"seq": n, "received_ms": 0, "batch": batch}],
                   "more": false, "head": n, "roster_version": 0})
        };
        match step.fetch_add(1, Ordering::SeqCst) {
            0 => Some(answer(200, page(&first))),
            // "My numbers are below yours": read again from the start.
            1 if after == n => Some(answer(
                200,
                json!({"batches": [], "more": false, "head": 0, "roster_version": 0}),
            )),
            _ if after == 0 => Some(answer(200, page(&second))),
            _ => Some(answer(
                200,
                json!({"batches": [], "more": false, "head": n, "roster_version": 0}),
            )),
        }
    });
    a.sync();
    a.sync();
    assert_eq!(a.store.sync_keys("unread:").unwrap().len(), 2, "both kept");
}

// -- SY-10: numbers from the server are checked, never overflow -------------

fn huge_chain_head(req: &mut HttpRequest) -> Option<HttpResponse> {
    if req.method == "GET" && req.url.contains("/chain/") && req.url.matches('/').count() == 7 {
        return Some(answer(200, json!({"seq": u64::MAX, "missing": []})));
    }
    if req.method == "POST" && req.url.ends_with("/ops") {
        return Some(answer(
            409,
            json!({"error": {"code": "chain", "message": ""}}),
        ));
    }
    None
}

#[test]
fn a_chain_head_beyond_this_devices_numbers_is_refused() {
    // A device that has sent before: checked when sync starts.
    let lab = Lab::new("sy10-head");
    let mut a = lab.device("ana");
    a.init("Ana");
    a.room(1, "Hall");
    a.setup();
    a.sync();
    a.room(2, "Attic");
    hook(&lab, &mut a, huge_chain_head);
    assert_eq!(a.try_sync().unwrap_err().code(), "invalid");

    // A device that has never had an answer: checked after "chain".
    let lab = Lab::new("sy10-head2");
    let mut b = lab.device("ben");
    b.init("Ben");
    b.room(1, "Hall");
    b.setup();
    hook(&lab, &mut b, huge_chain_head);
    assert_eq!(b.try_sync().unwrap_err().code(), "invalid");
}

// -- SY-12: "stop syncing" keeps hosting's security state -------------------

#[test]
fn stop_syncing_keeps_the_page_floor_and_the_hosted_flag() {
    let lab = Lab::new("sy12-forget");
    let mut a = lab.device("ana");
    a.init("Ana");
    a.setup();
    let s = &a.store;
    s.sync_set("hosting:page_min_release:https://h.example", "7")
        .unwrap();
    s.sync_set("hosting:hosted:https://h.example", "1").unwrap();
    s.sync_set("hosting:consent:dest:abc", "{}").unwrap();
    s.sync_set("hosting:consent:extra:email_reminders", "1")
        .unwrap();
    a.client.forget(&a.store).unwrap();
    let s = &a.store;
    assert_eq!(
        s.sync_get("hosting:page_min_release:https://h.example")
            .unwrap()
            .as_deref(),
        Some("7")
    );
    assert_eq!(
        s.sync_get("hosting:hosted:https://h.example")
            .unwrap()
            .as_deref(),
        Some("1")
    );
    assert!(
        s.sync_keys("hosting:consent:").unwrap().is_empty(),
        "consent goes"
    );
    assert!(s.sync_get("config").unwrap().is_none(), "sync is off");
    assert!(
        s.sync_get("device_secret").unwrap().is_none(),
        "keys are gone"
    );
}

// -- SY-9: answers have a size limit fitting the request -------------------

#[test]
fn an_oversized_small_answer_is_refused() {
    let lab = Lab::new("sy9-size");
    let mut a = lab.device("ana");
    a.init("Ana");
    a.room(1, "Hall");
    a.setup();
    a.sync();
    a.room(2, "Attic");
    // A chain head padded to 2 MB (valid JSON, under the old 64 MB limit).
    hook(&lab, &mut a, |req| {
        if req.method == "GET" && req.url.contains("/chain/") && req.url.matches('/').count() == 7 {
            let mut body = br#"{"seq": 1, "missing": []"#.to_vec();
            body.extend(std::iter::repeat_n(b' ', 2 * 1024 * 1024));
            body.push(b'}');
            return Some(HttpResponse {
                status: 200,
                headers: vec![],
                body,
            });
        }
        None
    });
    let e = a.try_sync().unwrap_err();
    assert_eq!(e.code(), "offline", "{e}");
    assert!(e.to_string().contains("larger"), "{e}");
}
