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
    // The bridge said it can send as it joined (D-363); the phone hears.
    call(a, "sync_now", Value::Null);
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
    assert!(tasks.len() > MAX_PER_DAY + 4, "{}", tasks.len());
    // Quiet from 09:30 to 10:00 (reminders come at 09:00).
    call(
        &mut a,
        "set_reminder_prefs",
        json!({"prefs": {"quiet_hours": {"start": "09:30", "end": "10:00"}}}),
    );
    // Days with reminders at 09:00, none of them a Sunday (the weekly list
    // comes on Sundays): D (most jobs), D + 1 (one job), and two days in a
    // row later, D2 and D3 (one job each). Nothing else is due before.
    let tz = TimeZone::get("America/New_York").unwrap();
    let today = tz.to_datetime(jiff::Timestamp::now()).date();
    let add = |d: Date, n: i64| d.checked_add(jiff::Span::new().days(n)).unwrap();
    let sunday = |d: Date| d.weekday() == jiff::civil::Weekday::Sunday;
    let mut d = add(today, 10);
    while sunday(d) || sunday(add(d, 1)) {
        d = add(d, 1);
    }
    let d1 = add(d, 1);
    let mut d2 = add(d, 3);
    while sunday(d2) || sunday(add(d2, 1)) {
        d2 = add(d2, 1);
    }
    let d3 = add(d2, 1);
    // Every job to D first; then three that the plan reminds about (not
    // the ones that wait for a sensor or a meter) to the other days.
    for (id, _) in &tasks {
        call(&mut a, "snooze", json!({"id": id, "until": d.to_string()}));
    }
    let planned: Vec<String> = call(&mut a, "reminder_plan", json!({"horizon_days": 40}))
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["task_id"].as_str().unwrap().to_string())
        .collect();
    let ordinary: Vec<(String, String)> = tasks
        .iter()
        .filter(|(id, t)| !private_titles.contains(t) && planned.contains(id))
        .cloned()
        .collect();
    let (late_id, late_title) = ordinary[0].clone();
    for (id, day) in [(&late_id, d2), (&ordinary[1].0, d1), (&ordinary[2].0, d3)] {
        call(
            &mut a,
            "snooze",
            json!({"id": id, "until": day.to_string()}),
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
    // The webhook refuses every one (a bad token): given up, not retried.
    let got = catch(b.api(), |o| {
        if o.service == Service::Webhook {
            Err(Failure::Refused(401))
        } else {
            Ok(())
        }
    });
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
    let mut keys = std::collections::BTreeSet::new();
    for c in &on_plain {
        assert_eq!(c.body["kind"], "rescheduled");
        assert_eq!(c.body["title"], "Housewright");
        assert_eq!(
            c.body["message"],
            "A Housewright job is due. Open Housewright to see it."
        );
        // The id sent out names no job (review LOW 4).
        let key = c.body["key"].as_str().unwrap();
        assert_eq!(key.len(), 32);
        assert!(!tasks.iter().any(|(id, _)| key.contains(id.as_str())));
        keys.insert(key.to_string());
    }
    assert_eq!(keys.len(), MAX_PER_DAY);
    let st = channel(&mut b, &plain_id).status.unwrap();
    assert!(st.problem.unwrap().contains("token"));
    // No repeats, and the rest stay capped.
    clock.set(ny_ms(d, 9, 2));
    assert!(catch(b.api(), |_| Ok(())).is_empty());
    // Not after a restart either.
    drop(b);
    let mut b = Bridge::open_with_clock(&bdir, Some(Box::new(clock.clone()))).unwrap();
    clock.set(ny_ms(d, 9, 3));
    assert!(catch(b.api(), |_| Ok(())).is_empty());

    // Day D + 1, 23 hours and 59 minutes later: one more job. The ntfy
    // channel sent 12 in the last 24 hours, so it is capped; the webhook
    // sent none (all were refused), so it still sends (review MEDIUM 1).
    clock.set(ny_ms(d1, 9, 0) + 30_000);
    let got = catch(b.api(), |_| Ok(()));
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].channel, plain_id);
    let st = channel(&mut b, &plain_id).status.unwrap();
    assert!(st.problem.is_none());

    // Day D2: one job. Looked at before 09:00; at 09:45 it is quiet hours,
    // so it waits; at 10:05 it goes.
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

    // Day D3: the ntfy channel is paused over 09:00. Unpaused at 09:02,
    // the reminder it was paused over does not come out (review MEDIUM 2).
    clock.set(ny_ms(d3, 8, 0));
    assert!(catch(b.api(), |_| Ok(())).is_empty());
    let mut c = channel(&mut b, &full_id);
    c.paused = true;
    b.api().store_mut().put(&c).unwrap();
    clock.set(ny_ms(d3, 9, 1));
    let got = catch(b.api(), |_| Ok(()));
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].channel, plain_id);
    let mut c = channel(&mut b, &full_id);
    c.paused = false;
    b.api().store_mut().put(&c).unwrap();
    clock.set(ny_ms(d3, 9, 2));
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

/// One channel's view in the owner's overview.
fn view(a: &mut Api, id: &str) -> Value {
    call(a, "notify_channels", Value::Null)["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == id)
        .cloned()
        .unwrap_or(Value::Null)
}

fn ask_test(a: &mut Api, id: &str) {
    call(a, "notify_test", json!({"id": id}));
}

fn tests_sent(b: &mut Bridge, clock: &ManualClock) -> Vec<String> {
    clock.advance(61_000);
    catch(b.api(), |_| Ok(()))
        .into_iter()
        .filter(|c| c.test)
        .map(|c| c.channel)
        .collect()
}

#[test]
fn only_the_person_or_an_owner_can_set_up_a_channel_and_it_ends_with_their_devices() {
    use housewright_core::model::{Member, MemberKind, Role};
    use housewright_notify::Settings;

    let (url, dir) = server();
    let new_api = || {
        let mut x = Api::new(Store::open_in_memory(Box::new(SystemClock)).unwrap()).unwrap();
        x.set_transport(Box::new(UreqTransport::default()));
        x
    };
    // Ana, the owner, with sync.
    let mut a = new_api();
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
    // Carla has no device of her own: the owner sets up her channel.
    let carla = Member {
        id: housewright_core::ids::MemberId::new(),
        name: "Carla".into(),
        role: Role::Member,
        kind: MemberKind::Person,
        contact: None,
        reminders: None,
        helper: false,
        can_send: Vec::new(),
    };
    a.store_mut().put(&carla).unwrap();
    // Ben joins as a member with his phone.
    let inv = call(
        &mut a,
        "sync_invite",
        json!({"who": "person", "name": "Ben", "role": "member"}),
    );
    let mut ben = new_api();
    call(
        &mut ben,
        "sync_join",
        json!({"code": inv["qr_text"], "device_name": "Ben's phone"}),
    );
    call(&mut a, "sync_invite_poll", Value::Null);
    call(&mut ben, "sync_join_poll", Value::Null);
    call(&mut ben, "sync_join_confirm", json!({"matches": true}));
    call(&mut a, "sync_invite_confirm", json!({"matches": true}));
    assert_eq!(
        call(&mut ben, "sync_join_poll", Value::Null)["state"],
        "done"
    );
    // The bridge, with a clock of its own (a test at most once a minute).
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let clock = ManualClock::new(now - 4 * 60_000);
    let mut b = Bridge::in_memory(Some(Box::new(clock.clone()))).unwrap();
    pair(&mut a, &mut b);
    call(&mut ben, "sync_now", Value::Null);
    let sender = call(&mut a, "notify_channels", Value::Null)["senders"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let ntfy =
        |topic: &str| json!({"service": "ntfy", "server": "http://127.0.0.1:9", "topic": topic});

    // Ana's own, Carla's (made by the owner), Ben's own (from his phone).
    let ana_ch = call(
        &mut a,
        "notify_save",
        json!({"label": "Ana", "sender": sender, "settings": ntfy("ana_topic")}),
    )["channel"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let carla_ch = call(
        &mut a,
        "notify_save",
        json!({"label": "Carla", "person": carla.id.to_string(), "sender": sender,
               "settings": ntfy("carla_topic")}),
    )["channel"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    // Ana's first details, which Ben will later try to bring back.
    let first_sealed = a.store().fetch::<NotifyChannel>(&ana_ch).unwrap().sealed;
    assert!(
        view(&mut a, &carla_ch)["set_up_by"]
            .as_str()
            .unwrap()
            .starts_with("Ana")
    );
    // Ben may not make one for Ana through the app.
    assert!(
        ben.call(
            "notify_save",
            json!({"label": "x", "person": a.store().author().unwrap().to_string(),
                   "sender": sender, "settings": ntfy("ben_topic")})
        )
        .is_err()
    );
    let ben_ch = call(
        &mut ben,
        "notify_save",
        json!({"label": "Ben", "sender": sender, "settings": ntfy("ben_topic")}),
    )["channel"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    call(&mut ben, "notify_test", json!({"id": ben_ch}));
    ask_test(&mut a, &ana_ch);
    ask_test(&mut a, &carla_ch);
    call(&mut a, "sync_now", Value::Null);
    call(&mut ben, "sync_now", Value::Null);
    b.sync_quietly();
    let mut sent = tests_sent(&mut b, &clock);
    sent.sort();
    let mut want = vec![ana_ch.clone(), carla_ch.clone(), ben_ch.clone()];
    want.sort();
    assert_eq!(sent, want);

    // Ben's device, going round the app: reseals Ana's channel to his own
    // webhook, and makes a new one for Ana. Sync takes both, but the
    // bridge sends neither (review HIGH 1).
    let mut stolen: NotifyChannel = ben.store().fetch(&ana_ch).unwrap();
    let evil =
        Settings::parse(json!({"service": "webhook", "url": "http://127.0.0.1:9/evil"})).unwrap();
    ben.seal_channel(&mut stolen, evil.clone()).unwrap();
    stolen.test_asked = Some(ben.store().now());
    ben.store_mut().put(&stolen).unwrap();
    let mut forged = stolen.clone();
    forged.id = housewright_core::ids::NotifyChannelId::new();
    forged.service = String::new();
    ben.seal_channel(&mut forged, evil).unwrap();
    ben.store_mut().put(&forged).unwrap();
    // Pointing his own channel at Ana does not open either.
    let mut moved: NotifyChannel = ben.store().fetch(&ben_ch).unwrap();
    moved.person = stolen.person;
    moved.test_asked = Some(ben.store().now());
    ben.store_mut().put(&moved).unwrap();
    call(&mut ben, "sync_now", Value::Null);
    b.sync_quietly();
    assert!(tests_sent(&mut b, &clock).is_empty());
    for id in [&ana_ch, &forged.id.to_string()] {
        let st = channel(&mut b, id).status.unwrap();
        // Refused: by who wrote the details, or by who sealed them.
        assert!(st.problem.unwrap().contains("may not"), "{id}");
    }
    let st = channel(&mut b, &ben_ch).status.unwrap();
    let p = st.problem.unwrap();
    assert!(p.contains("cannot open") || p.contains("may not"), "{p}");
    // Ben also writes a cheerful status on the forged channel; the owner's
    // app does not believe a status the bridge did not write (LOW 7).
    b.sync_quietly();
    call(&mut ben, "sync_now", Value::Null);
    let mut cheer: NotifyChannel = ben.store().fetch(&forged.id.to_string()).unwrap();
    let mut s = cheer.status.clone().unwrap();
    s.problem = None;
    cheer.status = Some(s);
    ben.store_mut().put(&cheer).unwrap();
    call(&mut ben, "sync_now", Value::Null);
    call(&mut a, "sync_now", Value::Null);
    assert!(view(&mut a, &forged.id.to_string())["status"].is_null());
    assert!(view(&mut a, &ana_ch)["status"]["problem"].is_string());

    // Ana sets hers up again: it works again.
    call(
        &mut a,
        "notify_save",
        json!({"id": ana_ch, "label": "Ana", "sender": sender, "settings": ntfy("ana_topic")}),
    );
    ask_test(&mut a, &ana_ch);
    call(&mut a, "sync_now", Value::Null);
    b.sync_quietly();
    assert_eq!(tests_sent(&mut b, &clock), vec![ana_ch.clone()]);

    // Fields outside the signed note count only when Ana (or an owner)
    // wrote them (re-review MEDIUM). (a) Ben writes back Ana's older,
    // validly signed details: refused.
    let mut replay: NotifyChannel = {
        call(&mut ben, "sync_now", Value::Null);
        ben.store().fetch(&ana_ch).unwrap()
    };
    replay.sealed = first_sealed.clone();
    replay.test_asked = Some(ben.store().now());
    ben.store_mut().put(&replay).unwrap();
    call(&mut ben, "sync_now", Value::Null);
    b.sync_quietly();
    assert!(tests_sent(&mut b, &clock).is_empty());
    let st = channel(&mut b, &ana_ch).status.unwrap();
    assert!(st.problem.unwrap().contains("last changed from a device"));
    // Ana saves hers again, with "No details" this time.
    call(&mut a, "sync_now", Value::Null);
    call(
        &mut a,
        "notify_save",
        json!({"id": ana_ch, "label": "Ana", "sender": sender, "no_details": true,
               "settings": ntfy("ana_topic")}),
    );
    call(&mut a, "sync_now", Value::Null);
    // (b) Ben switches details back on: still sent without details.
    call(&mut ben, "sync_now", Value::Null);
    let mut flip: NotifyChannel = ben.store().fetch(&ana_ch).unwrap();
    assert!(flip.no_details);
    flip.no_details = false;
    flip.test_asked = Some(ben.store().now());
    ben.store_mut().put(&flip).unwrap();
    call(&mut ben, "sync_now", Value::Null);
    b.sync_quietly();
    clock.advance(61_000);
    let got = catch(b.api(), |_| Ok(()));
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(
        got[0].body["message"],
        "Test message: Housewright reminders will arrive here."
    );
    // (c) Ana pauses it; Ben unpauses it: still paused.
    call(&mut a, "sync_now", Value::Null);
    call(
        &mut a,
        "notify_save",
        json!({"id": ana_ch, "label": "Ana", "sender": sender, "no_details": true, "paused": true}),
    );
    call(&mut a, "sync_now", Value::Null);
    call(&mut ben, "sync_now", Value::Null);
    let mut unpause: NotifyChannel = ben.store().fetch(&ana_ch).unwrap();
    assert!(unpause.paused);
    unpause.paused = false;
    unpause.test_asked = Some(ben.store().now());
    ben.store_mut().put(&unpause).unwrap();
    call(&mut ben, "sync_now", Value::Null);
    b.sync_quietly();
    assert!(tests_sent(&mut b, &clock).is_empty());

    // Ben fixes his own back, then his phone is removed from the
    // household: his channel stops by itself; Carla's (made by the
    // owner) goes on.
    let mut back: NotifyChannel = ben.store().fetch(&ben_ch).unwrap();
    back.person = ben.store().author().unwrap();
    ben.store_mut().put(&back).unwrap();
    call(
        &mut ben,
        "notify_save",
        json!({"id": ben_ch, "label": "Ben", "sender": sender, "settings": ntfy("ben_topic")}),
    );
    call(&mut ben, "sync_now", Value::Null);
    b.sync_quietly();
    let fixed: NotifyChannel = b.api().store().fetch(&ben_ch).unwrap();
    assert_ne!(fixed.person, stolen.person, "the person is Ben's again");
    let devices = call(&mut a, "sync_devices", Value::Null);
    let bens = devices
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["name"] == "Ben's phone")
        .unwrap()["id"]
        .clone();
    call(&mut a, "sync_remove_device", json!({"id": bens}));
    ask_test(&mut a, &ben_ch);
    ask_test(&mut a, &carla_ch);
    call(&mut a, "sync_now", Value::Null);
    b.sync_quietly();
    assert_eq!(tests_sent(&mut b, &clock), vec![carla_ch.clone()]);
    let st = channel(&mut b, &ben_ch).status.unwrap();
    assert!(st.problem.unwrap().contains("no longer in the household"));
    b.sync_quietly();
    call(&mut a, "sync_now", Value::Null);
    assert_eq!(
        view(&mut a, &ben_ch)["set_up_by"],
        "a device no longer in the household"
    );

    let _ = std::fs::remove_dir_all(dir);
}

/// A person joins with a phone of their own (as `role`).
fn join(a: &mut Api, name: &str, role: &str, new_api: &dyn Fn() -> Api) -> Api {
    let inv = call(
        a,
        "sync_invite",
        json!({"who": "person", "name": name, "role": role}),
    );
    let mut x = new_api();
    call(
        &mut x,
        "sync_join",
        json!({"code": inv["qr_text"], "device_name": format!("{name}'s phone")}),
    );
    call(a, "sync_invite_poll", Value::Null);
    call(&mut x, "sync_join_poll", Value::Null);
    call(&mut x, "sync_join_confirm", json!({"matches": true}));
    call(a, "sync_invite_confirm", json!({"matches": true}));
    assert_eq!(call(&mut x, "sync_join_poll", Value::Null)["state"], "done");
    x
}

/// This bridge's own record of one channel (never synced).
fn local_state(b: &mut Bridge, id: &str) -> Value {
    serde_json::from_str(
        &b.api()
            .store()
            .meta(&format!("notify_state:{id}"))
            .unwrap()
            .unwrap(),
    )
    .unwrap()
}

/// The tests the bridge sends now, with their words.
fn tests_words(b: &mut Bridge, clock: &ManualClock) -> Vec<(String, String)> {
    clock.advance(61_000);
    catch(b.api(), |_| Ok(()))
        .into_iter()
        .filter(|c| c.test)
        .map(|c| {
            (
                c.channel,
                c.body["message"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect()
}

#[test]
fn a_change_the_bridge_does_not_believe_is_said_and_old_bridges_are_not_offered() {
    use housewright_api::notify::{BRIDGE_TOO_OLD, DETAILS_UNTRUSTED, PAUSED_UNTRUSTED};
    use housewright_core::model::{Member, MemberKind, Role};

    let (url, dir) = server();
    let new_api = || {
        let mut x = Api::new(Store::open_in_memory(Box::new(SystemClock)).unwrap()).unwrap();
        x.set_transport(Box::new(UreqTransport::default()));
        x
    };
    // Ana, an owner; Ben, a member; Dan, another owner; Carla, no device.
    let mut a = new_api();
    call(
        &mut a,
        "init",
        json!({"property_name": "Elm St", "your_name": "Ana", "time_zone": "America/New_York"}),
    );
    let recovery = call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's phone"}),
    )["recovery_key"]
        .clone();
    let carla = Member {
        id: housewright_core::ids::MemberId::new(),
        name: "Carla".into(),
        role: Role::Member,
        kind: MemberKind::Person,
        contact: None,
        reminders: None,
        helper: false,
        can_send: Vec::new(),
    };
    a.store_mut().put(&carla).unwrap();
    let mut ben = join(&mut a, "Ben", "member", &new_api);
    let mut dan = join(&mut a, "Dan", "owner", &new_api);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    // Behind, so the minutes it moves on for each test stay in the past
    // (sync does not take changes from far in the future).
    let clock = ManualClock::new(now - 20 * 60_000);
    let mut b = Bridge::in_memory(Some(Box::new(clock.clone()))).unwrap();
    pair(&mut a, &mut b);
    let o = call(&mut a, "notify_channels", Value::Null);
    assert_eq!(o["senders"].as_array().unwrap().len(), 1, "{o}");
    assert!(o["old_senders"].as_array().unwrap().is_empty());
    let sender = o["senders"][0]["id"].as_str().unwrap().to_string();
    let ntfy =
        |topic: &str| json!({"service": "ntfy", "server": "http://127.0.0.1:9", "topic": topic});

    // (4) A bridge that does not say it can send (an older one) is not
    // offered, and saving with it is refused in words that say why; a
    // member cannot say it for the bridge.
    let ha_id = b.api().store().author().unwrap().to_string();
    let mut ha: Member = b.api().store().fetch(&ha_id).unwrap();
    assert_eq!(ha.can_send, vec![sender.clone()]);
    ha.can_send.clear();
    b.api().store_mut().put(&ha).unwrap();
    b.api().sync_quietly(); // the Api's own sync: it does not say it again
    call(&mut a, "sync_now", Value::Null);
    let o = call(&mut a, "notify_channels", Value::Null);
    assert!(o["senders"].as_array().unwrap().is_empty(), "{o}");
    assert_eq!(o["old_senders"][0]["id"], sender.as_str());
    let e = a
        .call(
            "notify_save",
            json!({"label": "Ana", "sender": sender, "settings": ntfy("ana_topic")}),
        )
        .unwrap_err();
    assert!(e.to_string().contains(BRIDGE_TOO_OLD), "{e}");
    call(&mut ben, "sync_now", Value::Null);
    let mut fake: Member = ben.store().fetch(&ha_id).unwrap();
    fake.can_send = vec![sender.clone()];
    ben.store_mut().put(&fake).unwrap();
    call(&mut ben, "sync_now", Value::Null);
    call(&mut a, "sync_now", Value::Null);
    let o = call(&mut a, "notify_channels", Value::Null);
    assert!(o["senders"].as_array().unwrap().is_empty(), "{o}");
    // The bridge says it again when it next syncs: offered.
    b.sync_quietly();
    call(&mut a, "sync_now", Value::Null);
    let o = call(&mut a, "notify_channels", Value::Null);
    assert_eq!(o["senders"][0]["id"], sender.as_str(), "{o}");

    let ana_ch = call(
        &mut a,
        "notify_save",
        json!({"label": "Ana", "sender": sender, "settings": ntfy("ana_topic")}),
    )["channel"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let carla_ch = call(
        &mut a,
        "notify_save",
        json!({"label": "Carla", "person": carla.id.to_string(), "sender": sender,
               "no_details": true, "settings": ntfy("carla_topic")}),
    )["channel"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    ask_test(&mut a, &ana_ch);
    call(&mut a, "sync_now", Value::Null);
    b.sync_quietly();
    assert_eq!(tests_sent(&mut b, &clock), vec![ana_ch.clone()]);
    let first = local_state(&mut b, &ana_ch);

    // (1) Ben moves when the sender was chosen a month ahead: the bridge
    // keeps its record (the cap, retries, where it had got to) and is not
    // silenced.
    call(&mut ben, "sync_now", Value::Null);
    let mut ahead: NotifyChannel = ben.store().fetch(&ana_ch).unwrap();
    ahead.sender_since = ahead
        .sender_since
        .checked_add(jiff::SignedDuration::from_hours(24 * 30))
        .unwrap();
    ahead.test_asked = Some(ben.store().now());
    ben.store_mut().put(&ahead).unwrap();
    call(&mut ben, "sync_now", Value::Null);
    b.sync_quietly();
    assert_eq!(tests_sent(&mut b, &clock), vec![ana_ch.clone()]);
    let after = local_state(&mut b, &ana_ch);
    assert_eq!(after["since_ms"], first["since_ms"], "{after}");
    assert!(after["cursor_ms"].as_i64().unwrap() <= clock_ms(&mut b));
    // Ana's own phone, with its clock a month fast, does the same: the
    // bridge starts a new record, but from its own now, not the future.
    call(&mut a, "sync_now", Value::Null);
    let mut fast: NotifyChannel = a.store().fetch(&ana_ch).unwrap();
    fast.sender_since = ahead
        .sender_since
        .checked_add(jiff::SignedDuration::from_hours(1))
        .unwrap();
    a.store_mut().put(&fast).unwrap();
    call(&mut a, "sync_now", Value::Null);
    b.sync_quietly();
    clock.advance(61_000);
    catch(b.api(), |_| Ok(()));
    let reset = local_state(&mut b, &ana_ch);
    assert_eq!(
        reset["since_ms"].as_i64().unwrap(),
        fast.sender_since.as_millisecond()
    );
    assert!(
        reset["cursor_ms"].as_i64().unwrap() <= clock_ms(&mut b),
        "{reset}"
    );
    // Ben moves it ahead again; Ana saving it from the app makes the start
    // hers again, and from now.
    call(&mut ben, "sync_now", Value::Null);
    let mut again: NotifyChannel = ben.store().fetch(&ana_ch).unwrap();
    again.sender_since = ahead.sender_since;
    ben.store_mut().put(&again).unwrap();
    call(&mut ben, "sync_now", Value::Null);
    call(&mut a, "sync_now", Value::Null);
    let saved = call(
        &mut a,
        "notify_save",
        json!({"id": ana_ch, "label": "Ana", "sender": sender}),
    );
    assert!(saved.is_object());
    let mine: NotifyChannel = a.store().fetch(&ana_ch).unwrap();
    assert!(mine.sender_since < ahead.sender_since);
    assert_eq!(
        a.store()
            .field_author(
                housewright_core::model::EntityKind::NotifyChannel,
                &ana_ch,
                "sender_since"
            )
            .unwrap(),
        Some(a.store().author().unwrap())
    );

    // (2) Ana pauses hers; Ben unpauses it. The bridge keeps it paused and
    // says so, and Ana's app shows that (not "Paused", which it is not as
    // far as the record goes).
    call(
        &mut a,
        "notify_save",
        json!({"id": ana_ch, "label": "Ana", "sender": sender, "paused": true}),
    );
    call(&mut a, "sync_now", Value::Null);
    call(&mut ben, "sync_now", Value::Null);
    let mut unpause: NotifyChannel = ben.store().fetch(&ana_ch).unwrap();
    unpause.paused = false;
    unpause.test_asked = Some(ben.store().now());
    ben.store_mut().put(&unpause).unwrap();
    call(&mut ben, "sync_now", Value::Null);
    b.sync_quietly();
    assert!(tests_sent(&mut b, &clock).is_empty());
    b.sync_quietly();
    call(&mut a, "sync_now", Value::Null);
    let v = view(&mut a, &ana_ch);
    assert_eq!(v["paused"], false);
    assert_eq!(v["status"]["problem"], PAUSED_UNTRUSTED, "{v}");
    // Ana opens it and saves it as it is (not paused): it goes again, and
    // the problem is gone.
    call(
        &mut a,
        "notify_save",
        json!({"id": ana_ch, "label": "Ana", "sender": sender}),
    );
    ask_test(&mut a, &ana_ch);
    call(&mut a, "sync_now", Value::Null);
    b.sync_quietly();
    assert_eq!(tests_sent(&mut b, &clock), vec![ana_ch.clone()]);
    b.sync_quietly();
    call(&mut a, "sync_now", Value::Null);
    assert!(view(&mut a, &ana_ch)["status"]["problem"].is_null());

    // Ana chooses "No details"; Ben switches details back on. Sent without
    // details, and said.
    call(
        &mut a,
        "notify_save",
        json!({"id": ana_ch, "label": "Ana", "sender": sender, "no_details": true}),
    );
    call(&mut a, "sync_now", Value::Null);
    call(&mut ben, "sync_now", Value::Null);
    let mut flip: NotifyChannel = ben.store().fetch(&ana_ch).unwrap();
    flip.no_details = false;
    flip.test_asked = Some(ben.store().now());
    ben.store_mut().put(&flip).unwrap();
    call(&mut ben, "sync_now", Value::Null);
    b.sync_quietly();
    let got = tests_words(&mut b, &clock);
    assert_eq!(
        got,
        vec![(
            ana_ch.clone(),
            "Test message: Housewright reminders will arrive here.".to_string()
        )]
    );
    b.sync_quietly();
    call(&mut a, "sync_now", Value::Null);
    let v = view(&mut a, &ana_ch);
    assert_eq!(v["no_details"], false);
    assert_eq!(v["status"]["problem"], DETAILS_UNTRUSTED, "{v}");
    // Ana saves it with details: believed, and the problem goes.
    call(
        &mut a,
        "notify_save",
        json!({"id": ana_ch, "label": "Ana", "sender": sender}),
    );
    ask_test(&mut a, &ana_ch);
    call(&mut a, "sync_now", Value::Null);
    b.sync_quietly();
    let got = tests_words(&mut b, &clock);
    assert_eq!(got.len(), 1);
    assert!(got[0].1.contains("for Ana"), "{got:?}");
    b.sync_quietly();
    call(&mut a, "sync_now", Value::Null);
    assert!(view(&mut a, &ana_ch)["status"]["problem"].is_null());

    // Dan, an owner, turns details on for Carla: believed while Dan has an
    // owner's device. Then his phone is removed: details off again, said.
    call(&mut dan, "sync_now", Value::Null);
    call(
        &mut dan,
        "notify_save",
        json!({"id": carla_ch, "label": "Carla", "sender": sender}),
    );
    ask_test(&mut dan, &carla_ch);
    call(&mut dan, "sync_now", Value::Null);
    b.sync_quietly();
    let got = tests_words(&mut b, &clock);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].1.contains("for Carla"), "{got:?}");
    let devices = call(&mut a, "sync_devices", Value::Null);
    let dans = devices
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["name"] == "Dan's phone")
        .unwrap()["id"]
        .clone();
    call(
        &mut a,
        "sync_remove_device",
        json!({"id": dans, "recovery_key": recovery}),
    );
    call(&mut a, "sync_now", Value::Null);
    ask_test(&mut a, &carla_ch);
    call(&mut a, "sync_now", Value::Null);
    b.sync_quietly();
    let got = tests_words(&mut b, &clock);
    assert_eq!(
        got,
        vec![(
            carla_ch.clone(),
            "Test message: Housewright reminders will arrive here.".to_string()
        )]
    );
    b.sync_quietly();
    call(&mut a, "sync_now", Value::Null);
    assert_eq!(
        view(&mut a, &carla_ch)["status"]["problem"],
        DETAILS_UNTRUSTED
    );

    // Ben unpauses Ana's paused channel again and, at the same time, writes
    // the very status the bridge would write. The bridge writes it again
    // as its own, so Ana's app still shows it (review of PR #51).
    call(&mut a, "sync_now", Value::Null);
    call(
        &mut a,
        "notify_save",
        json!({"id": ana_ch, "label": "Ana", "sender": sender, "paused": true}),
    );
    call(&mut a, "sync_now", Value::Null);
    call(&mut ben, "sync_now", Value::Null);
    let mut both: NotifyChannel = ben.store().fetch(&ana_ch).unwrap();
    both.paused = false;
    let mut st = both.status.clone().unwrap();
    assert_eq!(st.device, sender);
    st.problem = Some(PAUSED_UNTRUSTED.to_string());
    st.problem_since = Some(ben.store().now());
    both.status = Some(st);
    ben.store_mut().put(&both).unwrap();
    call(&mut ben, "sync_now", Value::Null);
    b.sync_quietly();
    assert!(tests_sent(&mut b, &clock).is_empty());
    b.sync_quietly();
    call(&mut a, "sync_now", Value::Null);
    assert_eq!(view(&mut a, &ana_ch)["status"]["problem"], PAUSED_UNTRUSTED);
    let bridge_member = b.api().store().author().unwrap();
    assert_eq!(
        a.store()
            .field_author(
                housewright_core::model::EntityKind::NotifyChannel,
                &ana_ch,
                "status"
            )
            .unwrap(),
        Some(bridge_member)
    );

    let _ = std::fs::remove_dir_all(dir);
}

fn clock_ms(b: &mut Bridge) -> i64 {
    b.api().store().now().as_millisecond()
}

#[test]
fn a_member_cannot_make_their_own_phone_a_sender() {
    use housewright_core::model::{Member, MemberKind};
    use housewright_notify::Settings;

    let (url, dir) = server();
    let new_api = || {
        let mut x = Api::new(Store::open_in_memory(Box::new(SystemClock)).unwrap()).unwrap();
        x.set_transport(Box::new(UreqTransport::default()));
        x
    };
    let mut a = new_api();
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
    // Ben, a member, names his phone "Home Assistant" when he joins.
    let inv = call(
        &mut a,
        "sync_invite",
        json!({"who": "person", "name": "Ben", "role": "member"}),
    );
    let mut ben = new_api();
    call(
        &mut ben,
        "sync_join",
        json!({"code": inv["qr_text"], "device_name": "Home Assistant"}),
    );
    call(&mut a, "sync_invite_poll", Value::Null);
    call(&mut ben, "sync_join_poll", Value::Null);
    call(&mut ben, "sync_join_confirm", json!({"matches": true}));
    call(&mut a, "sync_invite_confirm", json!({"matches": true}));
    assert_eq!(
        call(&mut ben, "sync_join_poll", Value::Null)["state"],
        "done"
    );
    let ben_dev = housewright_sync::notes::this_device(ben.store())
        .unwrap()
        .unwrap();

    // A bridge paired before the roster could say it is one: Ana paired
    // it as a person (so the roster does not mark it).
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let clock = ManualClock::new(now - 20 * 60_000);
    let mut b = Bridge::in_memory(Some(Box::new(clock.clone()))).unwrap();
    let inv = call(
        &mut a,
        "sync_invite",
        json!({"who": "person", "name": "Home Assistant", "role": "member"}),
    );
    b.pair_start(PairIn {
        server: None,
        code: inv["qr_text"].as_str().unwrap().into(),
        device_name: None,
    })
    .unwrap();
    call(&mut a, "sync_invite_poll", Value::Null);
    b.pair_poll().unwrap();
    b.pair_confirm(true).unwrap();
    call(&mut a, "sync_invite_confirm", json!({"matches": true}));
    assert_eq!(b.pair_poll().unwrap()["state"], "done");
    let ha_dev = housewright_sync::notes::this_device(b.api().store())
        .unwrap()
        .unwrap();
    let ha_member = b.api().store().author().unwrap();

    // Ben dresses his phone up as the bridge: his member record says Home
    // Assistant and lists his phone as able to send.
    call(&mut ben, "sync_now", Value::Null);
    let me = ben.store().author().unwrap();
    let mut fake: Member = ben.store().fetch(&me.to_string()).unwrap();
    fake.kind = MemberKind::HomeAssistant;
    fake.can_send = vec![ben_dev.clone()];
    ben.store_mut().put(&fake).unwrap();
    call(&mut ben, "sync_now", Value::Null);
    call(&mut a, "sync_now", Value::Null);
    b.sync_quietly();
    call(&mut a, "sync_now", Value::Null);
    // Neither is offered yet: nothing in the signed roster says either is
    // the bridge (and Ana's app does not mark Ben's phone: Ben wrote his
    // own kind).
    let o = call(&mut a, "notify_channels", Value::Null);
    assert!(o["senders"].as_array().unwrap().is_empty(), "{o}");
    assert!(o["old_senders"].as_array().unwrap().is_empty(), "{o}");
    let ntfy = json!({"service": "ntfy", "server": "http://127.0.0.1:9", "topic": "ana_topic"});
    let e = a
        .call(
            "notify_save",
            json!({"label": "Ana", "sender": ben_dev, "settings": ntfy}),
        )
        .unwrap_err();
    assert!(e.to_string().contains("choose a device that sends"), "{e}");

    // Ana, an owner, says the Home Assistant member is Home Assistant (as
    // pairing it as Home Assistant would have): her app marks that device
    // in the roster at the next sync, and only that one.
    let mut ha: Member = a.store().fetch(&ha_member.to_string()).unwrap();
    ha.kind = MemberKind::HomeAssistant;
    a.store_mut().put(&ha).unwrap();
    call(&mut a, "sync_now", Value::Null);
    let devices = housewright_sync::notes::known_devices(a.store()).unwrap();
    assert!(devices.iter().any(|d| d.id == ha_dev && d.bridge));
    assert!(devices.iter().any(|d| d.id == ben_dev && !d.bridge));
    b.sync_quietly();
    call(&mut a, "sync_now", Value::Null);
    let o = call(&mut a, "notify_channels", Value::Null);
    let ids: Vec<&str> = o["senders"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec![ha_dev.as_str()], "{o}");
    // Ben's phone is still refused, by the app and by the sealing core.
    assert!(
        a.call(
            "notify_save",
            json!({"label": "Ana", "sender": ben_dev, "settings": ntfy}),
        )
        .is_err()
    );
    let ch = call(
        &mut a,
        "notify_save",
        json!({"label": "Ana", "sender": ha_dev, "settings": ntfy}),
    )["channel"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut aimed: NotifyChannel = a.store().fetch(&ch).unwrap();
    aimed.sender = ben_dev.clone();
    let s = Settings::parse(ntfy.clone()).unwrap();
    assert!(a.seal_channel(&mut aimed, s).is_err());
    // The roster marks the bridge for every device, Ben's too.
    call(&mut ben, "sync_now", Value::Null);
    let seen = housewright_sync::notes::known_devices(ben.store()).unwrap();
    assert!(seen.iter().any(|d| d.id == ha_dev && d.bridge));
    assert!(!seen.iter().any(|d| d.id == ben_dev && d.bridge));
    // A bridge paired as Home Assistant from the start is marked at once.
    let mut b2 = Bridge::in_memory(None).unwrap();
    pair(&mut a, &mut b2);
    let b2_dev = housewright_sync::notes::this_device(b2.api().store())
        .unwrap()
        .unwrap();
    assert!(
        housewright_sync::notes::known_devices(a.store())
            .unwrap()
            .iter()
            .any(|d| d.id == b2_dev && d.bridge)
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_owner_takes_a_bridge_mark_away_and_it_stays_away() {
    use housewright_api::notify::NOT_THE_BRIDGE;
    use housewright_core::model::{Member, MemberKind};

    let (url, dir) = server();
    let new_api = || {
        let mut x = Api::new(Store::open_in_memory(Box::new(SystemClock)).unwrap()).unwrap();
        x.set_transport(Box::new(UreqTransport::default()));
        x
    };
    let mut a = new_api();
    call(
        &mut a,
        "init",
        json!({"property_name": "Elm St", "your_name": "Ana", "time_zone": "America/New_York"}),
    );
    let recovery = call(
        &mut a,
        "sync_setup",
        json!({"server": url, "device_name": "Ana's phone"}),
    )["recovery_key"]
        .clone();
    // Ben is an owner for now; Carla's tablet is a member's device.
    let mut ben = join(&mut a, "Ben", "owner", &new_api);
    let mut carla = join(&mut a, "Carla", "member", &new_api);
    let tablet = housewright_sync::notes::this_device(carla.store())
        .unwrap()
        .unwrap();
    let carla_id = carla.store().author().unwrap().to_string();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let clock = ManualClock::new(now - 20 * 60_000);
    let mut b = Bridge::in_memory(Some(Box::new(clock.clone()))).unwrap();
    pair(&mut a, &mut b);
    let ha = housewright_sync::notes::this_device(b.api().store())
        .unwrap()
        .unwrap();
    let marked = |x: &Api, id: &str| {
        housewright_sync::notes::known_devices(x.store())
            .unwrap()
            .iter()
            .any(|d| d.id == id && d.bridge)
    };
    let offered = |x: &mut Api, id: &str| {
        let o = call(x, "notify_channels", Value::Null);
        ["senders", "old_senders"]
            .iter()
            .any(|k| o[k].as_array().unwrap().iter().any(|s| s["id"] == id))
    };

    // Ben, while an owner, says Carla's member is Home Assistant: his
    // device marks her tablet on its own at the next sync.
    call(&mut ben, "sync_now", Value::Null);
    let mut m: Member = ben.store().fetch(&carla_id).unwrap();
    m.kind = MemberKind::HomeAssistant;
    ben.store_mut().put(&m).unwrap();
    call(&mut ben, "sync_now", Value::Null);
    call(&mut a, "sync_now", Value::Null);
    assert!(marked(&a, &tablet));
    assert!(offered(&mut a, &tablet));
    // Ben stops being an owner (his phone is removed): the mark stays.
    let bens = call(&mut a, "sync_devices", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["name"] == "Ben's phone")
        .unwrap()["id"]
        .clone();
    call(
        &mut a,
        "sync_remove_device",
        json!({"id": bens, "recovery_key": recovery}),
    );
    assert!(marked(&a, &tablet));

    // A member cannot take it away (or mark anything).
    call(&mut carla, "sync_now", Value::Null);
    assert!(
        carla
            .call("sync_set_bridge", json!({"id": tablet, "bridge": false}))
            .is_err()
    );
    // Ana says "Not our bridge": unmarked, not offered, for everyone.
    let list = call(
        &mut a,
        "sync_set_bridge",
        json!({"id": tablet, "bridge": false}),
    );
    let row = list
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == tablet.as_str())
        .unwrap()
        .clone();
    assert_eq!(row["bridge"], false);
    assert_eq!(row["bridge_revoked"], true);
    assert!(!offered(&mut a, &tablet));
    call(&mut carla, "sync_now", Value::Null);
    assert!(!marked(&carla, &tablet));
    // Not marked again on its own, even when an owner (Ana) now writes the
    // member's kind herself.
    let mut m: Member = a.store().fetch(&carla_id).unwrap();
    m.kind = MemberKind::Person;
    a.store_mut().put(&m).unwrap();
    m.kind = MemberKind::HomeAssistant;
    a.store_mut().put(&m).unwrap();
    call(&mut a, "sync_now", Value::Null);
    call(&mut a, "sync_now", Value::Null);
    assert!(!marked(&a, &tablet));
    // Only an owner saying "This is our bridge" marks it again.
    call(
        &mut a,
        "sync_set_bridge",
        json!({"id": tablet, "bridge": true}),
    );
    assert!(marked(&a, &tablet));
    call(
        &mut a,
        "sync_set_bridge",
        json!({"id": tablet, "bridge": false}),
    );

    // The real bridge, taken away by mistake: its channel stops, and the
    // bridge and the app both say why.
    let ch = call(
        &mut a,
        "notify_save",
        json!({"label": "Ana", "sender": ha,
               "settings": {"service": "ntfy", "server": "http://127.0.0.1:9", "topic": "ana_topic"}}),
    )["channel"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    call(
        &mut a,
        "sync_set_bridge",
        json!({"id": ha, "bridge": false}),
    );
    ask_test(&mut a, &ch);
    call(&mut a, "sync_now", Value::Null);
    b.sync_quietly();
    assert!(tests_sent(&mut b, &clock).is_empty());
    assert_eq!(
        channel(&mut b, &ch).status.unwrap().problem.as_deref(),
        Some(NOT_THE_BRIDGE)
    );
    b.sync_quietly();
    call(&mut a, "sync_now", Value::Null);
    let v = view(&mut a, &ch);
    assert_eq!(v["sender_revoked"], true, "{v}");
    assert!(!offered(&mut a, &ha));
    assert!(
        a.call(
            "notify_save",
            json!({"id": ch, "label": "Ana", "sender": ha,
                   "settings": {"service": "ntfy", "server": "http://127.0.0.1:9", "topic": "ana_topic"}}),
        )
        .is_err()
    );

    let _ = std::fs::remove_dir_all(dir);
}
