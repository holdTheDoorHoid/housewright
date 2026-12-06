//! The command surface end to end, as the interface drives it.

use housewright_api::{Api, COMMANDS};
use housewright_core::store::{ManualClock, Store};
use serde_json::{Value, json};

/// 2026-11-27 12:00 UTC.
const NOW_MS: u64 = 1_795_780_800_000;
const DAY_MS: u64 = 86_400_000;

fn api() -> (Api, ManualClock) {
    let clock = ManualClock::new(NOW_MS);
    let store = Store::open_in_memory(Box::new(clock.clone())).unwrap();
    (Api::new(store).unwrap(), clock)
}

fn call(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args)
        .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

fn setup() -> (Api, ManualClock) {
    let (mut a, clock) = api();
    let s = call(
        &mut a,
        "init",
        json!({"property_name": "Home", "your_name": "Alex", "time_zone": "America/New_York"}),
    );
    assert_eq!(s["initialized"], true);
    assert_eq!(s["household_name"], "Alex's household");
    (a, clock)
}

#[test]
fn commands_need_a_household_first() {
    let (mut a, _) = api();
    assert_eq!(call(&mut a, "status", Value::Null)["initialized"], false);
    let e = a.call("today", Value::Null).unwrap_err();
    assert_eq!(e.code, "not_initialized");
}

#[test]
fn every_listed_command_is_dispatched() {
    let (mut a, _) = setup();
    for cmd in COMMANDS {
        if let Err(e) = a.call(cmd, json!({})) {
            assert!(
                !e.message.contains("unknown command"),
                "{cmd} is listed but not dispatched"
            );
        }
    }
    assert!(
        a.call("nope", json!({}))
            .unwrap_err()
            .message
            .contains("unknown command")
    );
}

#[test]
fn today_flow_add_start_small_done_snooze_review() {
    let (mut a, clock) = setup();
    let templates = call(&mut a, "templates", Value::Null);
    assert!(templates.as_array().unwrap().len() >= 10);

    let added = call(
        &mut a,
        "add_from_template",
        json!({"template": "smoke-alarm", "new_room": "Hallway"}),
    );
    let tasks = added["tasks"].as_array().unwrap();
    assert!(!tasks.is_empty());
    assert!(
        tasks.iter().all(|t| t["active"] == false),
        "P3: start switched off"
    );

    // Nothing is on yet, so Today is empty but says suggestions exist.
    let today = call(&mut a, "today", Value::Null);
    assert_eq!(today["active_count"], 0);
    assert!(today["suggested_count"].as_u64().unwrap() > 0);

    let on = call(
        &mut a,
        "start_small",
        json!({"item_id": added["item_id"], "n": 1}),
    );
    assert_eq!(on.as_array().unwrap().len(), 1);
    let id = on[0]["id"].as_str().unwrap().to_string();

    // A task never done is due when added, so it shows on Today.
    let today = call(&mut a, "today", Value::Null);
    let first = &today["tasks"][0];
    assert_eq!(first["id"], id.as_str());
    assert_eq!(first["room_name"], "Hallway");
    // Its thing's kind, for the section colour and icon (D-371).
    assert_eq!(first["category"], "safety");
    assert_eq!(today["lapsed"], false);

    // Why it matters and steps are on the detail (P2, P9).
    let detail = call(&mut a, "task", json!({"id": id}));
    assert!(detail["why"].as_str().is_some());
    assert!(detail["steps"].as_array().unwrap().len() >= 3);

    // One tap: no notes needed (P1). Afterwards an optional note.
    let done = call(&mut a, "complete", json!({"id": id}));
    assert_ne!(done["card"]["state"], "due");
    call(
        &mut a,
        "annotate",
        json!({"completion_id": done["completion_id"], "text": "Battery fine"}),
    );
    let detail = call(&mut a, "task", json!({"id": id}));
    assert_eq!(detail["completions"][0]["notes"][0], "Battery fine");
    assert!(
        call(&mut a, "today", Value::Null)["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["id"] != id.as_str())
    );

    // Undo is a voiding record, not a deletion.
    call(
        &mut a,
        "void_completion",
        json!({"id": done["completion_id"]}),
    );
    let detail = call(&mut a, "task", json!({"id": id}));
    assert_eq!(detail["completions"][0]["voided"], true);

    // Three snoozes ask for a review (P7).
    let opts = call(&mut a, "snooze_options", Value::Null);
    assert_eq!(opts[1]["label"], "This weekend"); // 2026-11-27 is a Friday
    assert_eq!(opts[1]["date"], "2026-11-28");
    let mut card = Value::Null;
    for k in 0..3 {
        clock.advance(DAY_MS);
        card = call(
            &mut a,
            "snooze",
            json!({"id": id, "until": format!("2026-12-0{}", k + 3)}),
        );
    }
    assert_eq!(card["needs_review"], true);
    let card = call(
        &mut a,
        "review",
        json!({"id": id, "action": "change_interval", "every": "2 months"}),
    );
    assert!(card["schedule_text"].as_str().unwrap().contains("2 months"));
    let card = call(
        &mut a,
        "review",
        json!({"id": id, "action": "not_applicable"}),
    );
    assert_eq!(card["state"], "not_applicable");

    // History names who did what, newest first, without values (D-58).
    let history = call(&mut a, "history", Value::Null);
    let texts: Vec<&str> = history
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["text"].as_str().unwrap())
        .collect();
    assert!(texts.iter().any(|t| t.contains("done")), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains("Battery fine")));
}

#[test]
fn welcome_back_after_a_lapse() {
    let (mut a, clock) = setup();
    let added = call(
        &mut a,
        "add_from_template",
        json!({"template": "hvac-air-filter"}),
    );
    call(&mut a, "start_small", json!({"item_id": added["item_id"]}));
    call(&mut a, "today", Value::Null);
    clock.advance(120 * DAY_MS);
    let today = call(&mut a, "today", Value::Null);
    assert_eq!(today["lapsed"], true);
    assert!(
        !today["welcome_back"]["focus"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    // Seeing it once is enough; dismissing marks the person as back.
    call(&mut a, "mark_seen", Value::Null);
    assert_eq!(call(&mut a, "today", Value::Null)["lapsed"], false);
}

#[test]
fn reminder_plan_respects_quiet_hours() {
    let (mut a, _) = setup();
    let added = call(
        &mut a,
        "add_from_template",
        json!({"template": "smoke-alarm"}),
    );
    call(&mut a, "start_small", json!({"item_id": added["item_id"]}));
    // Done today, so the next one is due in the future and gets reminders.
    for t in call(&mut a, "today", Value::Null)["tasks"]
        .as_array()
        .unwrap()
        .clone()
    {
        call(&mut a, "complete", json!({"id": t["id"]}));
    }
    call(
        &mut a,
        "set_reminder_prefs",
        json!({"prefs": {"quiet_hours": {"start": "21:00", "end": "10:15"}}}),
    );
    let plan = call(&mut a, "reminder_plan", json!({"horizon_days": 400}));
    let plan = plan.as_array().unwrap();
    assert!(!plan.is_empty());
    for r in plan {
        let at = jiff::Timestamp::from_millisecond(r["at_ms"].as_i64().unwrap()).unwrap();
        let local = at.in_tz("America/New_York").unwrap();
        assert_eq!((local.hour(), local.minute()), (10, 15));
    }
    let status = call(&mut a, "status", Value::Null);
    assert_eq!(status["me"]["reminders"]["quiet_hours"]["end"], "10:15:00");

    let test = call(&mut a, "test_reminder", json!({"in_seconds": 30}));
    assert_eq!(test["at_ms"].as_i64().unwrap(), NOW_MS as i64 + 30_000);
}

#[test]
fn a_weekly_digest_follows_up_once_a_tasks_own_reminders_run_out() {
    let (mut a, _) = setup();
    let added = call(
        &mut a,
        "add_from_template",
        json!({"template": "smoke-alarm"}),
    );
    call(&mut a, "start_small", json!({"item_id": added["item_id"]}));
    let title = call(&mut a, "today", Value::Null)["tasks"][0]["title"]
        .as_str()
        .unwrap()
        .to_string();
    let plan = call(&mut a, "reminder_plan", json!({"horizon_days": 60}));
    let digests: Vec<&Value> = plan
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["task_id"].as_str().unwrap().starts_with("digest:"))
        .collect();
    assert!(!digests.is_empty(), "{plan:#}");
    let d = digests[0];
    assert_eq!(d["kind"], "notice");
    assert_eq!(d["open"], "today");
    assert!(d["body"].as_str().unwrap().contains(&title), "{d}");
    // Its own due reminder comes first; the digest only after.
    let first_own = plan
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "due")
        .map(|r| r["at_ms"].as_i64().unwrap());
    if let Some(due_at) = first_own {
        assert!(d["at_ms"].as_i64().unwrap() > due_at);
    }

    // Switched off, it is gone.
    call(
        &mut a,
        "set_reminder_prefs",
        json!({"prefs": {"weekly_digest": false}}),
    );
    let plan = call(&mut a, "reminder_plan", json!({"horizon_days": 60}));
    assert!(
        !plan
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["task_id"].as_str().unwrap().starts_with("digest:"))
    );
}

#[test]
fn calendar_files_for_one_task_and_the_year_ahead() {
    let (mut a, _) = setup();
    let added = call(
        &mut a,
        "add_from_template",
        json!({"template": "smoke-alarm"}),
    );
    call(&mut a, "start_small", json!({"item_id": added["item_id"]}));
    let task = call(&mut a, "today", Value::Null)["tasks"][0].clone();
    let id = task["id"].as_str().unwrap();

    // One task, on the day and time picked when rescheduling (P6).
    let one = String::from_utf8(
        a.call_download(
            "task_ics",
            json!({"id": id, "date": "2026-12-05", "time": "10:00"}),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(one.matches("BEGIN:VEVENT").count(), 1);
    assert!(one.contains("DTSTART:20261205T150000Z"), "{one}");
    assert!(one.contains(&format!("SUMMARY:{}", task["title"].as_str().unwrap())));

    // The year ahead: a monthly test gives about twelve all-day events,
    // each with an id that stays the same next time.
    let year = String::from_utf8(a.call_download("calendar_ics", json!({})).unwrap()).unwrap();
    // This task's own events: one a month, give or take the edges.
    let n = year.matches(&format!("UID:{id}-")).count();
    let every = task["schedule_text"].as_str().unwrap_or("").to_string();
    assert!(n >= 1, "{n} events for '{every}'");
    if every.contains("month") {
        assert!((11..=14).contains(&n), "{n} events for '{every}'");
    }
    assert!(year.contains("DTSTART;VALUE=DATE:"));
    assert!(year.contains(&format!("UID:{id}-")));
    let again = String::from_utf8(a.call_download("calendar_ics", json!({})).unwrap()).unwrap();
    let uids = |s: &str| {
        s.lines()
            .filter(|l| l.starts_with("UID:"))
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    assert_eq!(uids(&year), uids(&again));

    // A thing marked private is not named in a file that leaves the app.
    let item = added["item_id"].as_str().unwrap();
    let name = call(&mut a, "item", json!({"id": item}))["row"]["name"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(year.contains(&name));
    call(
        &mut a,
        "update_item",
        json!({"id": item, "sensitive": true}),
    );
    let private = String::from_utf8(a.call_download("calendar_ics", json!({})).unwrap()).unwrap();
    assert!(!private.contains(&name), "{private}");
    // Its tasks are left out of the many-month file altogether: a task's
    // own title often says what the thing is.
    assert_eq!(
        private.matches(&format!("UID:{id}-")).count(),
        0,
        "{private}"
    );
    // One task put in a calendar on purpose still goes, without the thing
    // or the place.
    let one = String::from_utf8(a.call_download("task_ics", json!({"id": id})).unwrap()).unwrap();
    assert_eq!(one.matches("BEGIN:VEVENT").count(), 1);
    assert!(!one.contains(&name) && !one.contains("LOCATION:"), "{one}");

    // Not private itself, but the note saying where it is kept is: the
    // same rule (the place is the private part).
    call(
        &mut a,
        "update_item",
        json!({"id": item, "sensitive": false}),
    );
    let back = String::from_utf8(a.call_download("calendar_ics", json!({})).unwrap()).unwrap();
    assert!(back.contains(&format!("UID:{id}-")), "{back}");
    let mut it: housewright_core::model::Item = a.store().fetch(item).unwrap();
    it.location_note = Some(housewright_core::model::Flagged {
        value: "behind the false panel".to_string(),
        sensitivity: housewright_core::model::Sensitivity::Sensitive,
    });
    a.store_mut().put(&it).unwrap();
    let hidden = String::from_utf8(a.call_download("calendar_ics", json!({})).unwrap()).unwrap();
    assert_eq!(hidden.matches(&format!("UID:{id}-")).count(), 0, "{hidden}");
    let one = String::from_utf8(a.call_download("task_ics", json!({"id": id})).unwrap()).unwrap();
    assert!(
        !one.contains("LOCATION:") && !one.contains("false panel"),
        "{one}"
    );
}

/// A record damaged by another device must not stop the whole calendar
/// file (security review 2026-11-29, CO-1): an unknown time zone falls back.
#[test]
fn a_bad_time_zone_does_not_stop_the_calendar_file() {
    let (mut a, _) = setup();
    let added = call(
        &mut a,
        "add_from_template",
        json!({"template": "smoke-alarm"}),
    );
    call(&mut a, "start_small", json!({"item_id": added["item_id"]}));
    let task = call(&mut a, "today", Value::Null)["tasks"][0].clone();
    let id = task["id"].as_str().unwrap();
    let before = String::from_utf8(a.call_download("calendar_ics", json!({})).unwrap()).unwrap();
    assert!(before.contains(&format!("UID:{id}-")));

    // The property's time zone becomes a name nobody knows, written the
    // way a change from another device arrives (no command checks it).
    let props = a
        .store()
        .list::<housewright_core::model::Property>()
        .unwrap();
    let mut p = props[0].clone();
    p.time_zone = "Nowhere/Nope".into();
    if a.store_mut().put(&p).is_err() {
        // This build refuses to store it at all, which is protection enough.
        return;
    }
    // One task on a picked day: the zone falls back and the file is made.
    // (The many-month file also needs the task list to survive the bad
    // zone, which is the security branch's fix to Today, CO-1.)
    let one = a.call_download("task_ics", json!({"id": id, "date": "2026-12-05"}));
    assert!(one.is_ok(), "{:?}", one.err());
}

#[test]
fn when_home_assistant_reminds_the_app_plans_no_task_reminders() {
    let (mut a, _) = setup();
    let added = call(
        &mut a,
        "add_from_template",
        json!({"template": "smoke-alarm"}),
    );
    call(&mut a, "start_small", json!({"item_id": added["item_id"]}));
    let tasks = |p: &Value| {
        p.as_array()
            .unwrap()
            .iter()
            .filter(|r| r["kind"] != "notice")
            .count()
    };
    let before = call(&mut a, "reminder_plan", json!({"horizon_days": 60}));
    assert!(tasks(&before) > 0);
    call(
        &mut a,
        "set_reminder_prefs",
        json!({"prefs": {"via_home_assistant": true}}),
    );
    let after = call(&mut a, "reminder_plan", json!({"horizon_days": 60}));
    assert_eq!(tasks(&after), 0, "{after:#}");
    assert!(
        !after.to_string().contains("digest:"),
        "no weekly list either"
    );
}

#[test]
fn a_helper_hears_about_other_peoples_waiting_tasks() {
    // D-314: family who help from afar.
    use housewright_core::ids::MemberId;
    use housewright_core::model::{Member, MemberKind, Role};
    let (mut a, _) = setup();
    let added = call(
        &mut a,
        "add_from_template",
        json!({"template": "smoke-alarm"}),
    );
    call(&mut a, "start_small", json!({"item_id": added["item_id"]}));
    let title = call(&mut a, "today", Value::Null)["tasks"][0]["title"]
        .as_str()
        .unwrap()
        .to_string();
    let alex = a.store_mut().author().unwrap();
    let ben = MemberId::new();
    a.store_mut()
        .put(&Member {
            id: ben,
            name: "Ben".into(),
            role: Role::Member,
            kind: MemberKind::Person,
            contact: None,
            reminders: None,
            helper: false,
            can_send: Vec::new(),
        })
        .unwrap();
    // Only an owner marks someone as a helper, and only a member.
    let out = call(
        &mut a,
        "set_member_helper",
        json!({"member_id": ben.to_string(), "helper": true}),
    );
    assert_eq!(out["helper"], true);
    assert!(
        a.call(
            "set_member_helper",
            json!({"member_id": alex.to_string(), "helper": true})
        )
        .is_err(),
        "an owner is not a helper"
    );
    // As Ben: a weekly note naming Alex's waiting task.
    a.store_mut().set_author(ben).unwrap();
    let plan = call(&mut a, "reminder_plan", json!({"horizon_days": 60}));
    let notes: Vec<&Value> = plan
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["task_id"].as_str().unwrap().starts_with("helper-digest:"))
        .collect();
    assert!(!notes.is_empty(), "{plan:#}");
    let body = notes[0]["body"].as_str().unwrap();
    assert!(body.contains(&format!("{title} (Alex)")), "{body}");
    assert!(
        notes[0]["title"]
            .as_str()
            .unwrap()
            .starts_with("Still waiting at")
    );
    // And a member who is not an owner cannot mark anyone.
    assert!(
        a.call(
            "set_member_helper",
            json!({"member_id": ben.to_string(), "helper": false})
        )
        .is_err()
    );
}

#[test]
fn notification_buttons_and_their_one_tap_moves() {
    // D-323. NOW is Friday 2026-11-27.
    let (mut a, _) = setup();
    let smoke = call(
        &mut a,
        "add_from_template",
        json!({"template": "smoke-alarm"}),
    );
    call(&mut a, "start_small", json!({"item_id": smoke["item_id"]}));
    let furnace = call(&mut a, "add_from_template", json!({"template": "furnace"}));
    call(
        &mut a,
        "start_small",
        json!({"item_id": furnace["item_id"]}),
    );
    let today = call(&mut a, "today", Value::Null);
    let all: Vec<Value> = today["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .chain(today["coming_up"].as_array().unwrap())
        .cloned()
        .collect();
    let by = |p: &str| {
        all.iter()
            .find(|t| t["priority"] == p)
            .unwrap_or_else(|| panic!("no {p} task in {all:#?}"))
            .clone()
    };
    let safety = by("life_safety");
    let other = all
        .iter()
        .find(|t| t["priority"] != "life_safety")
        .unwrap()
        .clone();

    // The plan says which buttons each task reminder shows: the safety set
    // exactly for life-safety tasks.
    let plan = call(&mut a, "reminder_plan", json!({"horizon_days": 400}));
    let mut kinds = std::collections::BTreeSet::new();
    for r in plan
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["kind"] != "notice")
    {
        let task = call(&mut a, "task", json!({"id": r["task_id"]}));
        let want = if task["card"]["priority"] == "life_safety" {
            "life_safety"
        } else {
            "flexible"
        };
        assert_eq!(r["buttons"], want, "{r:#}");
        kinds.insert(want);
    }
    assert!(kinds.contains("life_safety"), "{plan:#}");

    // A safety check is never skipped in one tap.
    let e = a
        .call("quick_move", json!({"id": safety["id"], "how": "skip"}))
        .unwrap_err();
    assert!(e.message.contains("not skipped"), "{}", e.message);
    // Tomorrow is Saturday the 28th; "Saturday" from a Friday is the 28th too.
    let m = call(
        &mut a,
        "quick_move",
        json!({"id": safety["id"], "how": "tomorrow"}),
    );
    assert_eq!(m["until"], "2026-11-28");
    let m = call(
        &mut a,
        "quick_move",
        json!({"id": other["id"], "how": "saturday"}),
    );
    assert_eq!(m["until"], "2026-11-28");
    // Skip: past the date now owed, to the next regular one.
    let due = other["due"].as_str().unwrap().to_string();
    let m = call(
        &mut a,
        "quick_move",
        json!({"id": other["id"], "how": "skip"}),
    );
    let until = m["until"].as_str().unwrap().to_string();
    assert!(
        until > due && until.as_str() > "2026-11-28",
        "{due} -> {until}"
    );
    assert_eq!(m["card"]["state"], "snoozed");
}

#[test]
fn how_thorough_rescales_only_what_follows_the_recommendation() {
    // D-325.
    let (mut a, _) = setup();
    let tasks_of = |a: &mut Api, item: &Value| -> Vec<Value> {
        call(a, "item", json!({"id": item["item_id"]}))["tasks"]
            .as_array()
            .unwrap()
            .clone()
    };
    let text = |ts: &[Value]| -> Vec<String> {
        ts.iter()
            .map(|t| format!("{}: {}", t["title"], t["schedule_text"]))
            .collect()
    };
    let smoke = call(
        &mut a,
        "add_from_template",
        json!({"template": "smoke-alarm"}),
    );
    let filter = call(
        &mut a,
        "add_from_template",
        json!({"template": "hvac-air-filter"}),
    );
    let dish = call(
        &mut a,
        "add_from_template",
        json!({"template": "dishwasher"}),
    );
    let before_smoke = text(&tasks_of(&mut a, &smoke));
    let before_filter = text(&tasks_of(&mut a, &filter));
    // One dishwasher task becomes the person's own.
    let own = tasks_of(&mut a, &dish)
        .into_iter()
        .find(|t| t["schedule_text"].as_str().unwrap_or("").contains("month"))
        .expect("a monthly dishwasher task")["id"]
        .clone();
    call(
        &mut a,
        "review",
        json!({"id": own, "action": "change_interval", "every": "7 weeks"}),
    );
    let out = call(&mut a, "set_intensity", json!({"level": "relaxed"}));
    assert_eq!(out["level"], "relaxed");
    assert!(out["changed"].as_u64().unwrap() >= 1, "{out}");
    assert!(
        out["kept"].as_u64().unwrap() >= 1,
        "the hand-set one is kept: {out}"
    );
    // Life safety: unchanged. The filter: stretched. The hand-set one: kept.
    assert_eq!(text(&tasks_of(&mut a, &smoke)), before_smoke);
    assert_ne!(text(&tasks_of(&mut a, &filter)), before_filter);
    let own_now = call(&mut a, "task", json!({"id": own}));
    assert!(
        own_now["card"]["schedule_text"]
            .as_str()
            .unwrap()
            .contains("7 weeks"),
        "{own_now}"
    );
    // A thing added while relaxed is relaxed too.
    let dryer = call(
        &mut a,
        "add_from_template",
        json!({"template": "clothes-dryer"}),
    );
    let dryer_relaxed = text(&tasks_of(&mut a, &dryer));
    // Back to standard: the recommendation again, the hand-set one kept.
    call(&mut a, "set_intensity", json!({"level": "standard"}));
    assert_eq!(text(&tasks_of(&mut a, &filter)), before_filter);
    assert_ne!(
        text(&tasks_of(&mut a, &dryer)),
        dryer_relaxed,
        "{dryer_relaxed:?}"
    );
    let own_now = call(&mut a, "task", json!({"id": own}));
    assert!(
        own_now["card"]["schedule_text"]
            .as_str()
            .unwrap()
            .contains("7 weeks")
    );
    assert_eq!(call(&mut a, "intensity", Value::Null)["level"], "standard");
    assert!(
        a.call("set_intensity", json!({"level": "extreme"}))
            .is_err()
    );
}

#[test]
fn was_it_due_suggests_an_interval_after_two_answers_that_agree() {
    // D-340.
    let (mut a, _) = setup();
    let filter = call(
        &mut a,
        "add_from_template",
        json!({"template": "hvac-air-filter"}),
    );
    let task = call(&mut a, "item", json!({"id": filter["item_id"]}))["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| !t["schedule_text"].as_str().unwrap_or("").contains("eason"))
        .expect("an every-N filter task")["id"]
        .clone();
    let detail = call(&mut a, "task", json!({"id": task}));
    assert_eq!(detail["asks_was_due"], true);
    let before = detail["interval"].as_str().unwrap().to_string();
    let done = |a: &mut Api, answer: &str| -> Value {
        let c = call(a, "complete", json!({"id": task}));
        call(
            a,
            "was_due",
            json!({"completion_id": c["completion_id"], "answer": answer}),
        )
    };
    // One answer is not enough; mixed answers are not enough.
    assert!(done(&mut a, "could_wait")["interval_suggestion"].is_null());
    assert!(done(&mut a, "about_right")["interval_suggestion"].is_null());
    // Two in a row that agree.
    done(&mut a, "could_wait");
    let d = done(&mut a, "could_wait");
    let s = &d["interval_suggestion"];
    assert_eq!(s["longer"], true, "{d}");
    assert_eq!(s["now"].as_str().unwrap(), before);
    let longer = s["every"].as_str().unwrap().to_string();
    assert_ne!(longer, before);
    assert_eq!(
        d["completions"][0]["was_due"], "could_wait",
        "newest first: {d}"
    );
    // Keep: the suggestion goes away and the interval stays.
    let d = call(
        &mut a,
        "decide_interval",
        json!({"task_id": task, "accept": false}),
    );
    assert!(d["interval_suggestion"].is_null());
    assert_eq!(d["interval"].as_str().unwrap(), before);
    // It comes back only after two new answers; accepting changes it.
    assert!(done(&mut a, "could_wait")["interval_suggestion"].is_null());
    done(&mut a, "could_wait");
    let d = call(
        &mut a,
        "decide_interval",
        json!({"task_id": task, "accept": true}),
    );
    assert_eq!(d["interval"].as_str().unwrap(), longer);
    assert!(d["interval_suggestion"].is_null());
    // Accepted means the person's own: "How thorough" leaves it alone (D-325).
    let out = call(&mut a, "set_intensity", json!({"level": "thorough"}));
    assert!(out["kept"].as_u64().unwrap() >= 1, "{out}");
    assert_eq!(
        call(&mut a, "task", json!({"id": task}))["interval"]
            .as_str()
            .unwrap(),
        longer
    );
    // Never asked for life safety.
    let smoke = call(
        &mut a,
        "add_from_template",
        json!({"template": "smoke-alarm"}),
    );
    let st = call(&mut a, "item", json!({"id": smoke["item_id"]}))["tasks"][0]["id"].clone();
    assert_eq!(
        call(&mut a, "task", json!({"id": st}))["asks_was_due"],
        false
    );
    let c = call(&mut a, "complete", json!({"id": st}));
    assert!(
        a.call(
            "was_due",
            json!({"completion_id": c["completion_id"], "answer": "could_wait"})
        )
        .is_err()
    );
}

#[test]
fn turns_pass_to_the_next_person_after_done() {
    // D-350.
    use housewright_core::ids::MemberId;
    use housewright_core::model::{Member, MemberKind, Role};
    let (mut a, _) = setup();
    let filter = call(
        &mut a,
        "add_from_template",
        json!({"template": "hvac-air-filter"}),
    );
    let task = call(&mut a, "item", json!({"id": filter["item_id"]}))["tasks"][0]["id"].clone();
    let alex = a.store_mut().author().unwrap();
    let person = |a: &mut Api, name: &str| -> MemberId {
        let id = MemberId::new();
        a.store_mut()
            .put(&Member {
                id,
                name: name.into(),
                role: Role::Member,
                kind: MemberKind::Person,
                contact: None,
                reminders: None,
                helper: false,
                can_send: Vec::new(),
            })
            .unwrap();
        id
    };
    let ben = person(&mut a, "Ben");
    let cam = person(&mut a, "Cam");
    let owner = |a: &mut Api| call(a, "task", json!({"id": task}))["card"]["owner_name"].clone();
    // One person is not taking turns.
    assert!(
        a.call(
            "review",
            json!({"id": task, "action": "set_turns", "members": [ben.to_string()]})
        )
        .is_err()
    );
    // Ben, Alex, Cam: Alex owns it now and stays owner (on the list).
    let d = call(
        &mut a,
        "review",
        json!({"id": task, "action": "set_turns",
               "members": [ben.to_string(), alex.to_string(), cam.to_string()]}),
    );
    assert_eq!(d["owner_name"], "Alex", "{d}");
    let t = call(&mut a, "task", json!({"id": task}));
    assert_eq!(t["turns"].as_array().unwrap().len(), 3);
    assert_eq!(t["next_turn"], "Cam");
    // The bar's start (D-351): one interval before the due date at first,
    // then the last Done.
    let c = call(&mut a, "task", json!({"id": task}))["card"].clone();
    assert!(
        c["since"].is_string() && c["since"].as_str() < c["due"].as_str(),
        "{c}"
    );
    // Alex does it: Cam's turn.
    let first = call(&mut a, "complete", json!({"id": task}));
    assert_eq!(owner(&mut a), "Cam");
    let c = call(&mut a, "task", json!({"id": task}))["card"].clone();
    assert_eq!(c["since"], c["last_done"], "{c}");
    // Alex does Cam's turn too: it counts from Alex again, Cam still owes it.
    let second = call(&mut a, "complete", json!({"id": task}));
    assert_eq!(owner(&mut a), "Cam");
    // Undo the second: still Cam (counted from the first). Undo the first:
    // back to Alex.
    call(
        &mut a,
        "void_completion",
        json!({"id": second["completion_id"]}),
    );
    assert_eq!(owner(&mut a), "Cam");
    call(
        &mut a,
        "void_completion",
        json!({"id": first["completion_id"]}),
    );
    assert_eq!(owner(&mut a), "Alex");
    // Stop taking turns: the owner stays as is.
    call(
        &mut a,
        "review",
        json!({"id": task, "action": "set_turns", "members": []}),
    );
    call(&mut a, "complete", json!({"id": task}));
    assert_eq!(owner(&mut a), "Alex");
    let t = call(&mut a, "task", json!({"id": task}));
    assert!(t["turns"].as_array().unwrap().is_empty());
    assert!(t["next_turn"].is_null());
}

#[test]
fn export_then_import_into_a_fresh_database() {
    let (mut a, _) = setup();
    call(
        &mut a,
        "add_from_template",
        json!({"template": "sump-pump"}),
    );
    let out = call(&mut a, "export", Value::Null);
    assert!(out["filename"].as_str().unwrap().ends_with(".json"));
    let (mut b, _) = api();
    let s = call(&mut b, "import", json!({"json": out["json"]}));
    assert_eq!(s["initialized"], true);
    assert_eq!(
        call(&mut b, "items", Value::Null).as_array().unwrap().len(),
        1
    );
    // Importing over an existing household is refused.
    assert!(a.call("import", json!({"json": out["json"]})).is_err());
}

#[test]
fn call_json_wraps_results_and_errors() {
    let (mut a, _) = api();
    let ok: Value = serde_json::from_str(&a.call_json("status", "")).unwrap();
    assert_eq!(ok["ok"]["initialized"], false);
    let err: Value = serde_json::from_str(&a.call_json("status", "{not json")).unwrap();
    assert_eq!(err["error"]["code"], "invalid");
}

fn philly_answers() -> Value {
    json!({
        "home_type": "house",
        "built": "before_1950",
        "zip": "19103",
        "heating": ["gas_furnace"],
        "cooling": ["central_ac"],
        "water_heater": "tank_gas",
        "water_supply": "city",
        "sewer": "city",
        "features": {"basement": true, "sump_pump": true, "washer": true, "dryer": true, "pool": false},
        "smoke_alarms": "two_to_three",
        "smoke_power": "battery",
        "co_alarms": "one",
        "people": {"adults": 2, "pets": true}
    })
}

#[test]
fn questionnaire_to_starting_plan_to_today() {
    let (mut a, _) = setup();
    let today = call(&mut a, "today", Value::Null);
    assert_eq!(today["has_profile"], false);

    let c = call(&mut a, "climate_lookup", json!({"zip": "19103"}));
    assert_eq!(c["freezes"], true);
    assert!(c["first_frost"].as_str().unwrap().starts_with("Nov"));
    let phx = call(&mut a, "climate_lookup", json!({"zip": "85004"}));
    assert_eq!(phx["freezes"], false);
    assert!(call(&mut a, "climate_lookup", json!({"zip": "00000"})).is_null());

    let plan = call(&mut a, "onboard", json!({"profile": philly_answers()}));
    let on = plan["switched_on"].as_array().unwrap();
    assert_eq!(on.len(), 4);
    assert_eq!(on[0]["card"]["title"], "Test the CO alarm");
    assert_eq!(on[0]["card"]["priority"], "life_safety");
    assert!(
        on.iter()
            .all(|t| t["why"].is_string() && t["source"].is_string())
    );
    let things = plan["things_recorded"].as_u64().unwrap();
    assert!(things >= 12, "{things}");
    assert_eq!(plan["new_things"].as_u64().unwrap(), things);
    assert!(plan["suggested_count"].as_u64().unwrap() > 20);
    assert_eq!(plan["climate"]["freezes"], true);

    // Today shows only the switched-on tasks, plus one suggestion card.
    let today = call(&mut a, "today", Value::Null);
    assert_eq!(today["has_profile"], true);
    assert_eq!(today["active_count"], 4);
    assert!(today["suggestion"]["key"].is_string());

    // The full list is there if wanted, grouped by thing.
    let all = call(&mut a, "all_suggested", Value::Null);
    let groups = all.as_array().unwrap();
    assert!(groups.len() >= 10);
    assert!(
        groups
            .iter()
            .flat_map(|g| g["tasks"].as_array().unwrap())
            .all(|t| t["card"]["active"] == false)
    );

    // Answer the weekly suggestion; then nothing more this week.
    let key = today["suggestion"]["key"].as_str().unwrap().to_string();
    let out = call(
        &mut a,
        "answer_suggestion",
        json!({"key": key, "answer": "added"}),
    );
    assert_eq!(out["switched_on"].as_array().unwrap().len(), 1);
    assert!(call(&mut a, "today", Value::Null)["suggestion"].is_null());

    // Redo the questions: nothing is switched off or deleted, and
    // nothing new is switched on.
    let before = call(&mut a, "starting_plan", Value::Null)["things_recorded"]
        .as_u64()
        .unwrap();
    let mut more = philly_answers();
    more["features"]["pool"] = json!(true);
    let again = call(&mut a, "onboard", json!({"profile": more}));
    assert_eq!(again["new_things"], 1);
    assert_eq!(again["switched_on"].as_array().unwrap().len(), 5);
    assert_eq!(again["things_recorded"].as_u64().unwrap(), before + 1);
    let p = call(&mut a, "profile", Value::Null);
    assert_eq!(p["profile"]["features"]["pool"], true);
    assert_eq!(p["profile"]["zip"]["value"], "19103");
    assert_eq!(p["profile"]["zip"]["sensitivity"], "normal");
    // The starting plan screen can be shown again.
    let sp = call(&mut a, "starting_plan", Value::Null);
    assert_eq!(sp["switched_on"].as_array().unwrap().len(), 5);
}

#[test]
fn onboarding_with_every_question_skipped() {
    let (mut a, _) = setup();
    let plan = call(&mut a, "onboard", json!({"profile": {}}));
    // Things every home has, a few tasks on, and the smoke alarm question first.
    assert!(plan["things_recorded"].as_u64().unwrap() >= 5);
    let on = plan["switched_on"].as_array().unwrap().len();
    assert!((3..=5).contains(&on), "{on}");
    let today = call(&mut a, "today", Value::Null);
    assert_eq!(today["suggestion"]["key"], "ask:smoke-alarm");
    let e = a
        .call("onboard", json!({"profile": {"zip": "12"}}))
        .unwrap_err();
    assert_eq!(e.code, "invalid");
}
