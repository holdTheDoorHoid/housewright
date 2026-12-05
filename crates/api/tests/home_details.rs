//! Home details (D-368): change the ZIP code, names and time zone after
//! first run, with the household's roles respected.

use housewright_api::Api;
use housewright_core::ids::*;
use housewright_core::model::*;
use housewright_core::schedule::Climate;
use housewright_core::store::{ManualClock, Store};
use serde_json::{Value, json};

/// 2026-11-27 12:00 UTC.
const NOW_MS: u64 = 1_795_780_800_000;

fn call(api: &mut Api, cmd: &str, args: Value) -> Value {
    api.call(cmd, args)
        .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

fn setup() -> Api {
    let store = Store::open_in_memory(Box::new(ManualClock::new(NOW_MS))).unwrap();
    let mut a = Api::new(store).unwrap();
    call(
        &mut a,
        "init",
        json!({"property_name": "Home", "your_name": "Alex", "time_zone": "America/New_York"}),
    );
    a
}

fn property(a: &Api) -> Property {
    a.store().list::<Property>().unwrap().remove(0)
}

/// Another person in the household, made the device's member.
fn become_new(a: &mut Api, name: &str, role: Role) -> MemberId {
    let m = Member {
        id: MemberId::new(),
        name: name.into(),
        role,
        kind: MemberKind::Person,
        contact: None,
        reminders: None,
        helper: false,
        can_send: Vec::new(),
    };
    a.store_mut().put(&m).unwrap();
    a.store_mut().set_author(m.id).unwrap();
    a.store_mut()
        .set_meta("local_member", &m.id.to_string())
        .unwrap();
    m.id
}

#[test]
fn details_show_what_first_run_set_up() {
    let mut a = setup();
    let d = call(&mut a, "home_details", Value::Null);
    assert_eq!(d["home_name"], "Home");
    assert_eq!(d["my_name"], "Alex");
    assert_eq!(d["household_name"], "Alex's household");
    assert_eq!(d["time_zone"], "America/New_York");
    assert_eq!(d["zip"], Value::Null);
    assert_eq!(d["can"]["home"], true);
    assert_eq!(d["can"]["household"], true);
    assert_eq!(d["can"]["my_name"], true);
}

#[test]
fn changing_the_zip_changes_the_climate_and_keeps_other_answers() {
    let mut a = setup();
    call(
        &mut a,
        "onboard",
        json!({"profile": {"home_type": "house", "zip": "10001"}}),
    );
    let nyc = property(&a).climate;
    assert_ne!(nyc, Climate::default());

    let d = call(&mut a, "set_zip", json!({"zip": "85004"}));
    assert_eq!(d["zip"], "85004");
    assert_eq!(d["climate"]["lookup"]["zip"], "85004");
    let phoenix = property(&a).climate;
    assert_ne!(phoenix, nyc);
    assert_eq!(
        phoenix,
        housewright_core::climate::lookup_us_zip("85004")
            .unwrap()
            .climate
    );
    assert_eq!(d["profile"]["home_type"], "house", "other answers kept");
}

#[test]
fn clearing_the_zip_puts_the_general_climate_back() {
    let mut a = setup();
    call(&mut a, "set_zip", json!({"zip": "19103"}));
    assert_ne!(property(&a).climate, Climate::default());
    let d = call(&mut a, "set_zip", json!({"zip": ""}));
    assert_eq!(d["zip"], Value::Null);
    assert_eq!(d["climate"], Value::Null);
    assert_eq!(property(&a).climate, Climate::default());

    // Through the questions too: answering again without a ZIP code.
    call(&mut a, "set_zip", json!({"zip": "19103"}));
    call(
        &mut a,
        "onboard",
        json!({"profile": {"home_type": "house"}}),
    );
    assert_eq!(property(&a).climate, Climate::default());
}

#[test]
fn a_bad_zip_is_refused_and_changes_nothing() {
    let mut a = setup();
    call(&mut a, "set_zip", json!({"zip": "19103"}));
    let before = property(&a).climate;
    for bad in ["1910", "abcde", "1910x"] {
        let e = a.call("set_zip", json!({"zip": bad})).unwrap_err();
        assert!(e.message.contains("five-digit"), "{bad}: {e}");
    }
    assert_eq!(property(&a).climate, before);
    assert_eq!(call(&mut a, "home_details", Value::Null)["zip"], "19103");
}

#[test]
fn names_change_and_are_cleaned() {
    let mut a = setup();
    let d = call(
        &mut a,
        "set_my_name",
        json!({"name": "  Alexandra \u{202E} "}),
    );
    assert_eq!(d["my_name"], "Alexandra");
    let d = call(
        &mut a,
        "set_household_name",
        json!({"name": "The Elm Street house"}),
    );
    assert_eq!(d["household_name"], "The Elm Street house");
    assert_eq!(
        call(&mut a, "status", Value::Null)["household_name"],
        "The Elm Street house"
    );
    assert!(a.call("set_my_name", json!({"name": "   "})).is_err());
    assert!(a.call("set_household_name", json!({"name": ""})).is_err());
}

#[test]
fn the_time_zone_changes_the_home_and_the_household_default() {
    let mut a = setup();
    let d = call(
        &mut a,
        "set_time_zone",
        json!({"time_zone": "America/Chicago"}),
    );
    assert_eq!(d["time_zone"], "America/Chicago");
    assert_eq!(d["household_time_zone"], "America/Chicago");
    assert_eq!(property(&a).time_zone, "America/Chicago");
    assert_eq!(a.store().household().unwrap().time_zone, "America/Chicago");
}

#[test]
fn a_bad_time_zone_is_refused() {
    let mut a = setup();
    for bad in ["Mars/Olympus_Mons", "", "  "] {
        assert!(
            a.call("set_time_zone", json!({"time_zone": bad})).is_err(),
            "{bad:?}"
        );
    }
    assert_eq!(property(&a).time_zone, "America/New_York");
    assert_eq!(a.store().household().unwrap().time_zone, "America/New_York");
}

#[test]
fn a_member_changes_the_home_and_their_own_name_but_not_the_household() {
    let mut a = setup();
    let alex = a.store().author().unwrap();
    let ben = become_new(&mut a, "Ben", Role::Member);
    let d = call(&mut a, "home_details", Value::Null);
    assert_eq!(d["can"]["home"], true);
    assert_eq!(d["can"]["household"], false);
    assert_eq!(d["my_name"], "Ben");

    // Owner-only: the household's name and the time zone.
    let e = a
        .call("set_household_name", json!({"name": "Ben's place"}))
        .unwrap_err();
    assert!(e.message.contains("only an owner"), "{e}");
    assert!(
        a.call("set_time_zone", json!({"time_zone": "Europe/London"}))
            .is_err()
    );
    assert_eq!(a.store().household().unwrap().name, "Alex's household");
    assert_eq!(property(&a).time_zone, "America/New_York");

    // Allowed: the ZIP code and their own name, only their own.
    call(&mut a, "set_zip", json!({"zip": "19103"}));
    call(&mut a, "set_my_name", json!({"name": "Benjamin"}));
    let alex_m: Member = a.store().fetch(&alex.to_string()).unwrap();
    let ben_m: Member = a.store().fetch(&ben.to_string()).unwrap();
    assert_eq!(alex_m.name, "Alex", "nobody renames another member");
    assert_eq!(ben_m.name, "Benjamin");
    // Renaming themselves wrote only the name: their role is still the
    // owner's word.
    assert_eq!(ben_m.role, Role::Member);
    assert_eq!(
        a.store()
            .field_author(EntityKind::Member, &ben.to_string(), "name")
            .unwrap(),
        Some(ben)
    );
    assert_ne!(
        a.store()
            .field_author(EntityKind::Member, &ben.to_string(), "role")
            .unwrap(),
        Some(ben)
    );
    // An extra id in the arguments is ignored: still only their own.
    call(
        &mut a,
        "set_my_name",
        json!({"name": "Mallory", "member_id": alex.to_string()}),
    );
    let alex_m: Member = a.store().fetch(&alex.to_string()).unwrap();
    assert_eq!(alex_m.name, "Alex");
}

#[test]
fn a_limited_member_changes_only_their_own_name() {
    let mut a = setup();
    become_new(&mut a, "Pat", Role::Limited);
    let d = call(&mut a, "home_details", Value::Null);
    assert_eq!(d["can"]["home"], false);
    assert_eq!(d["can"]["household"], false);
    assert_eq!(d["can"]["my_name"], true);
    assert!(a.call("set_zip", json!({"zip": "19103"})).is_err());
    assert!(a.call("set_household_name", json!({"name": "x"})).is_err());
    assert_eq!(
        call(&mut a, "set_my_name", json!({"name": "Patricia"}))["my_name"],
        "Patricia"
    );
}

#[test]
fn saving_another_answer_keeps_frost_dates_set_by_hand() {
    // A ZIP code the table does not know, with frost dates set directly
    // (as the command line can): answering another question must not
    // reset them, because the ZIP code did not change.
    let mut a = setup();
    call(&mut a, "set_zip", json!({"zip": "00000"}));
    let mut p = property(&a);
    p.climate.first_frost_doy = Some(290);
    a.store_mut().put(&p).unwrap();
    call(
        &mut a,
        "onboard",
        json!({"profile": {"zip": "00000", "home_type": "house"}}),
    );
    assert_eq!(property(&a).climate.first_frost_doy, Some(290));
}

#[test]
fn a_limited_member_cannot_answer_the_home_questions() {
    let mut a = setup();
    become_new(&mut a, "Sam", Role::Limited);
    assert!(
        a.call("onboard", json!({"profile": {"zip": "19103"}}))
            .is_err()
    );
}
