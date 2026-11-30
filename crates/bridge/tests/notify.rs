//! Reminders to other apps (D-341 to D-352), end to end: a phone sets up
//! channels whose sender is the bridge; the bridge (and only the bridge)
//! sends what the reminder plan says, once, outside quiet hours, capped,
//! with private things never named and "no details" naming nothing.
//! Nothing is sent anywhere: the requests are caught before they leave.

use std::net::SocketAddr;

use housewright_api::Api;
use housewright_api::notify::{MAX_PER_DAY, Outgoing};
use housewright_bridge::*;
use housewright_core::notify::NotifyChannel;
use housewright_core::store::{ManualClock, Store, SystemClock};
use housewright_notify::{Failure, Service};
use housewright_server::{AppState, Config, Listen, serve};
use housewright_sync::native::UreqTransport;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use serde_json::{Value, json};

fn server() -> (String, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("hw-notify-{}", uuid::Uuid::now_v7()));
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
    (format!("http://127.0.0.1:{port}"), dir)
}

fn call(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args)
        .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

fn pair(a: &mut Api, b: &mut Bridge) {
    let inv = call(a, "sync_invite", json!({"who": "home_assistant"}));
    b.pair_start(PairIn {
        server: None,
        code: inv["qr_text"].as_str().unwrap().into(),
        device_name: None,
    })
    .unwrap();
    call(a, "sync_invite_poll", Value::Null);
    b.pair_poll().unwrap();
    b.pair_confirm(true).unwrap();
    assert_eq!(
        call(a, "sync_invite_confirm", json!({"matches": true}))["state"],
        "done"
    );
    assert_eq!(b.pair_poll().unwrap()["state"], "done");
}

/// One caught message.
#[derive(Debug)]
struct Caught {
    channel: String,
    service: Service,
    test: bool,
    body: Value,
}

/// Send nothing; remember what would have gone, and answer `answer`.
fn catch(api: &mut Api, mut answer: impl FnMut(&Outgoing) -> Result<(), Failure>) -> Vec<Caught> {
    let mut got = Vec::new();
    api.notify_once(&mut |o: &Outgoing| {
        // Nothing leaves for a real service.
        assert!(
            o.request.url.starts_with("http://127.0.0.1:9"),
            "{}",
            o.request.url
        );
        got.push(Caught {
            channel: o.channel.clone(),
            service: o.service,
            test: o.test,
            body: serde_json::from_slice(&o.request.body).unwrap(),
        });
        answer(o)
    })
    .unwrap();
    got
}

fn ny_ms(d: Date, h: i8, m: i8) -> u64 {
    d.to_datetime(Time::constant(h, m, 0, 0))
        .to_zoned_datetime(TimeZone::get("America/New_York").unwrap())
        .unwrap()
        .timestamp()
        .as_millisecond() as u64
}

fn channel(b: &mut Bridge, id: &str) -> NotifyChannel {
    b.api().store().fetch(id).unwrap()
}

#[test]
fn only_the_bridge_sends_once_quietly_capped_and_privately() {
    let (url, dir) = server();
    let mut a = Api::new(Store::open_in_memory(Box::new(SystemClock)).unwrap()).unwrap();
    a.set_transport(Box::new(UreqTransport::default()));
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
    // Enough jobs to reach the daily cap, one thing of them private.
    let mut tasks: Vec<(String, String)> = Vec::new();
    let mut private_titles = Vec::new();
    for (tpl, room) in [
        ("washing-machine", "Laundry"),
        ("dishwasher", "Kitchen"),
        ("refrigerator", "Kitchen"),
        ("water-heater", "Basement"),
        ("furnace", "Basement"),
        ("smoke-alarm", "Hall"),
    ] {
        let added = call(
            &mut a,
            "add_from_template",
            json!({"template": tpl, "new_room": room}),
        );
        if tpl == "furnace" {
            call(
                &mut a,
                "update_item",
                json!({"id": added["item_id"], "sensitive": true}),
            );
        }
        for t in added["tasks"].as_array().unwrap() {
            call(&mut a, "set_active", json!({"id": t["id"], "active": true}));
            let title = t["title"].as_str().unwrap().to_string();
            if tpl == "furnace" {
                private_titles.push(title.clone());
            }
            tasks.push((t["id"].as_str().unwrap().to_string(), title));
        }
    }
    assert!(tasks.len() > MAX_PER_DAY + 1, "{}", tasks.len());
    // Quiet from 09:30 to 10:00 (reminders come at 09:00).
    call(
        &mut a,
        "set_reminder_prefs",
        json!({"prefs": {"quiet_hours": {"start": "09:30", "end": "10:00"}}}),
    );
    // Every job moved to day D (one reminder each, at 09:00), but one to
    // D + 3; nothing else is due before then.
    let tz = TimeZone::get("America/New_York").unwrap();
    let today = tz.to_datetime(jiff::Timestamp::now()).date();
    let d = today.checked_add(jiff::Span::new().days(10)).unwrap();
    // D + 3 or 4, not a Sunday (the weekly list comes on Sundays).
    let mut d2 = today.checked_add(jiff::Span::new().days(13)).unwrap();
    if d2.weekday() == jiff::civil::Weekday::Sunday {
        d2 = d2.tomorrow().unwrap();
    }
    let (late_id, late_title) = tasks
        .iter()
        .find(|(_, t)| !private_titles.contains(t))
        .cloned()
        .unwrap();
    for (id, _) in &tasks {
        let until = if *id == late_id { d2 } else { d };
        call(
            &mut a,
            "snooze",
            json!({"id": id, "until": until.to_string()}),
        );
    }

    let bdir = std::env::temp_dir().join(format!("hw-notify-bridge-{}", uuid::Uuid::now_v7()));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let clock = ManualClock::new(now);
    let mut b = Bridge::open_with_clock(&bdir, Some(Box::new(clock.clone()))).unwrap();
    pair(&mut a, &mut b);

    // The phone offers the bridge as the sender, and is not one itself.
    let o = call(&mut a, "notify_channels", Value::Null);
    assert_eq!(o["sync_on"], true);
    let senders = o["senders"].as_array().unwrap();
    assert_eq!(senders.len(), 1, "{o}");
    assert_eq!(senders[0]["this_device"], false);
    let sender = senders[0]["id"].as_str().unwrap().to_string();

    // Two channels: full details (ntfy) and none (webhook).
    let full = call(
        &mut a,
        "notify_save",
        json!({"label": "My phone", "sender": sender, "settings": {
            "service": "ntfy", "server": "http://127.0.0.1:9", "topic": "house_jobs_0123456789"}}),
    );
    assert_eq!(full["warnings"].as_array().unwrap().len(), 1, "{full}");
    let full_id = full["channel"]["id"].as_str().unwrap().to_string();
    assert_eq!(full["channel"]["sender_name"], "Home Assistant");
    assert_eq!(full["channel"]["this_device_sends"], false);
    let plain = call(
        &mut a,
        "notify_save",
        json!({"label": "Automations", "sender": sender, "no_details": true, "settings": {
            "service": "webhook", "url": "http://127.0.0.1:9/hook", "token": "tok-123456789"}}),
    );
    let plain_id = plain["channel"]["id"].as_str().unwrap().to_string();
    // Details cannot be changed to another device without entering them.
    assert!(
        a.call(
            "notify_save",
            json!({"id": full_id, "label": "x", "sender": "00".repeat(16)})
        )
        .is_err()
    );
    // Relabelling keeps the sealed details.
    call(
        &mut a,
        "notify_save",
        json!({"id": full_id, "label": "My phone (ntfy)", "sender": sender}),
    );
    // The secrets are nowhere on the phone in the clear, nor in its export.
    let export = call(&mut a, "export", Value::Null)["json"]
        .as_str()
        .unwrap()
        .to_string();
    for secret in ["house_jobs_0123456789", "tok-123456789", "127.0.0.1:9"] {
        assert!(!export.contains(secret), "export holds {secret}");
    }
    assert!(export.contains("notify_channel"));
    call(&mut a, "notify_test", json!({"id": full_id}));
    call(&mut a, "sync_now", Value::Null);
    b.sync_quietly();

    // The phone is not the sender: nothing from it.
    assert!(catch(&mut a, |_| Ok(())).is_empty());
    // The bridge answers the test, and sends nothing planned before it
    // took the channels on.
    let got = catch(b.api(), |_| Ok(()));
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].test);
    assert_eq!(got[0].channel, full_id);
    assert!(
        got[0].body["message"]
            .as_str()
            .unwrap()
            .contains("Test message"),
        "{:?}",
        got[0].body
    );
    // Once.
    assert!(catch(b.api(), |_| Ok(())).is_empty());
    b.sync_quietly();
    call(&mut a, "sync_now", Value::Null);
    let o = call(&mut a, "notify_channels", Value::Null);
    let c = o["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == full_id.as_str())
        .unwrap();
    assert_eq!(c["test"]["ok"], true, "{c}");
    assert_eq!(c["test_waiting"], false);
    assert_eq!(c["label"], "My phone (ntfy)");

    // From here only the bridge's clock moves (it no longer syncs).
    // Day D, 09:01: every job's reminder is due, but each channel gets at
    // most MAX_PER_DAY.
    clock.set(ny_ms(d, 8, 0));
    assert!(catch(b.api(), |_| Ok(())).is_empty());
    clock.set(ny_ms(d, 9, 1));
    let got = catch(b.api(), |_| Ok(()));
    let on_full: Vec<&Caught> = got.iter().filter(|c| c.channel == full_id).collect();
    let on_plain: Vec<&Caught> = got.iter().filter(|c| c.channel == plain_id).collect();
    assert_eq!(on_full.len(), MAX_PER_DAY, "{got:?}");
    assert_eq!(on_plain.len(), MAX_PER_DAY);
    let mut named = 0;
    for c in &on_full {
        assert_eq!(c.service, Service::Ntfy);
        let title = c.body["title"].as_str().unwrap();
        for p in &private_titles {
            assert!(!title.contains(p.as_str()), "a private job named: {title}");
        }
        if title == "Housewright" {
            assert!(
                c.body["message"]
                    .as_str()
                    .unwrap()
                    .starts_with("A Housewright job is due")
            );
        } else {
            assert!(tasks.iter().any(|(_, t)| t == title), "{title}");
            named += 1;
        }
    }
    assert!(named > 0);
    for c in &on_plain {
        assert_eq!(c.body["kind"], "rescheduled");
        assert_eq!(c.body["title"], "Housewright");
        assert_eq!(
            c.body["message"],
            "A Housewright job is due. Open Housewright to see it."
        );
    }
    // No repeats, and the rest stay capped.
    clock.set(ny_ms(d, 9, 2));
    assert!(catch(b.api(), |_| Ok(())).is_empty());
    // Not after a restart either.
    drop(b);
    let mut b = Bridge::open_with_clock(&bdir, Some(Box::new(clock.clone()))).unwrap();
    clock.set(ny_ms(d, 9, 3));
    assert!(catch(b.api(), |_| Ok(())).is_empty());

    // Day D + 3: the one job left. Looked at before 09:00; at 09:45 it is
    // quiet hours, so it waits; at 10:05 it goes.
    clock.set(ny_ms(d2, 8, 59));
    assert!(catch(b.api(), |_| Ok(())).is_empty());
    clock.set(ny_ms(d2, 9, 45));
    assert!(catch(b.api(), |_| Ok(())).is_empty());
    clock.set(ny_ms(d2, 10, 5));
    // ntfy does not answer (tried again); the webhook refuses the token
    // (not tried again).
    let got = catch(b.api(), |o| {
        if o.service == Service::Ntfy {
            Err(Failure::Unreachable)
        } else {
            Err(Failure::Refused(401))
        }
    });
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!(
        got[0].body["title"].as_str().unwrap(),
        late_title,
        "{got:?}"
    );
    let st = channel(&mut b, &plain_id).status.unwrap();
    assert!(st.problem.unwrap().contains("token"));
    clock.set(ny_ms(d2, 10, 6));
    let got = catch(b.api(), |_| Ok(()));
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].channel, full_id);
    let st = channel(&mut b, &full_id).status.unwrap();
    assert!(st.problem.is_none());
    assert!(st.last_sent.is_some());
    clock.set(ny_ms(d2, 10, 7));
    assert!(catch(b.api(), |_| Ok(())).is_empty());

    // Paused: nothing at all, not even a test.
    let mut c = channel(&mut b, &full_id);
    c.paused = true;
    c.test_asked = Some(b.api().store().now());
    b.api().store_mut().put(&c).unwrap();
    assert!(catch(b.api(), |_| Ok(())).is_empty());

    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(bdir);
}
