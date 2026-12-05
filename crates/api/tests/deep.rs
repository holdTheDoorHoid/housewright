//! "Get to know your home" (D-369): progress, where each answer lands in
//! the binder, sensitivity, and who may answer.

use housewright_api::Api;
use housewright_binder::{self as binder, Edition, Options};
use housewright_core::ids::*;
use housewright_core::model::*;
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
    call(
        &mut a,
        "onboard",
        json!({"profile": {"home_type": "house", "heating": ["gas_furnace"], "water_supply": "city", "sewer": "city"}}),
    );
    a
}

fn question<'a>(d: &'a Value, key: &str) -> &'a Value {
    d["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|s| s["questions"].as_array().unwrap())
        .find(|q| q["key"] == key)
        .unwrap_or_else(|| panic!("no question {key}"))
}

fn section<'a>(d: &'a Value, key: &str) -> &'a Value {
    d["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["key"] == key)
        .unwrap()
}

fn texts(doc: &binder::Document, section: &str) -> String {
    doc.sections
        .iter()
        .filter(|s| s.key == section)
        .flat_map(|s| s.texts())
        .collect::<Vec<_>>()
        .join("\n")
}

fn all_texts(doc: &binder::Document) -> String {
    doc.sections
        .iter()
        .flat_map(|s| s.texts())
        .collect::<Vec<_>>()
        .join("\n")
}

fn become_new(a: &mut Api, role: Role) {
    let m = Member {
        id: MemberId::new(),
        name: "Sam".into(),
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
}

#[test]
fn progress_counts_answers_per_section_and_shares_fact_prompt_keys() {
    let mut a = setup();
    let d = call(&mut a, "deep_questions", Value::Null);
    assert_eq!(d["can_edit"], true);
    assert_eq!(d["answered"], 0);
    let total = d["total"].as_u64().unwrap();
    assert!(total >= 40, "{total}");
    assert!(
        question(&d, "gas_shutoff")["key"] == "gas_shutoff",
        "gas home"
    );
    let em = section(&d, "emergency");
    assert_eq!(em["answered"], 0);

    // An answer on the facts sheet's suggested prompt counts here too.
    call(
        &mut a,
        "save_fact",
        json!({"group": "shutoffs", "label": "Water main shutoff", "value": "Basement", "key": "water_main"}),
    );
    let d = call(
        &mut a,
        "deep_answer",
        json!({"key": "fire_extinguishers", "value": "Under the kitchen sink"}),
    );
    assert_eq!(d["answered"], 2);
    assert_eq!(section(&d, "emergency")["answered"], 2);
    assert_eq!(question(&d, "water_main")["fact"]["value"], "Basement");

    // Changing an answer edits the same fact, it does not add another.
    call(
        &mut a,
        "deep_answer",
        json!({"key": "fire_extinguishers", "value": "Kitchen and garage"}),
    );
    let n = a
        .store()
        .list::<Fact>()
        .unwrap()
        .into_iter()
        .filter(|f| f.key.as_deref() == Some("fire_extinguishers"))
        .count();
    assert_eq!(n, 1);
    // The facts sheet no longer suggests the shared one.
    let f = call(&mut a, "facts", Value::Null);
    assert!(
        !f["prompts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["key"] == "water_main")
    );
}

#[test]
fn quirks_take_several_answers_about_the_house_or_a_room() {
    let mut a = setup();
    let room = call(&mut a, "add_room", json!({"name": "Back bedroom"}));
    let room_id = room["id"].as_str().unwrap().to_string();
    call(
        &mut a,
        "deep_answer",
        json!({"key": "quirk_sticky_door", "value": "Lift the back door handle as you push"}),
    );
    let d = call(
        &mut a,
        "deep_answer",
        json!({"key": "quirk_sticky_door", "value": "The window sticks in August", "about_kind": "room", "about_id": room_id}),
    );
    let q = question(&d, "quirk_sticky_door");
    assert_eq!(q["answered"], true);
    let notes = q["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0]["text"], "Lift the back door handle as you push");
    assert_eq!(notes[1]["about"], "Back bedroom");
}

#[test]
fn every_answer_lands_where_the_binder_prints_it() {
    let mut a = setup();
    call(
        &mut a,
        "deep_answer",
        json!({"key": "quirk_breaker", "value": "Kettle plus toaster trips the kitchen"}),
    );
    call(
        &mut a,
        "deep_answer",
        json!({"key": "electric_provider", "value": "PECO", "account": "8812-44-1907"}),
    );
    call(
        &mut a,
        "deep_answer",
        json!({"key": "alarm_code", "value": "4417 then OFF"}),
    );
    call(
        &mut a,
        "deep_answer",
        json!({"key": "quirk_tucked_away", "value": "Deed in the blue box under the stairs"}),
    );
    call(
        &mut a,
        "deep_answer",
        json!({"key": "contact_plumber", "value": "Joe Rossi", "phone": "215-555-0100"}),
    );
    call(
        &mut a,
        "deep_answer",
        json!({"key": "roof_age", "value": "Shingles, 2016"}),
    );

    let data = binder::gather(a.store(), None, a.store().now()).unwrap();
    let b = binder::build(&data, Edition::Full, Options::for_edition(Edition::Full));
    let main = all_texts(&b.main);
    let house = texts(&b.main, "house");
    assert!(
        house.contains("Breaker that trips: Kettle plus toaster trips the kitchen"),
        "{house}"
    );
    let facts = texts(&b.main, "facts");
    assert!(facts.contains("PECO"), "provider in the facts: {facts}");
    assert!(facts.contains("Shingles, 2016"), "{facts}");
    assert!(facts.contains("Systems and ages"), "{facts}");
    let emergency = texts(&b.main, "emergency");
    assert!(emergency.contains("PECO"), "{emergency}");
    assert!(
        emergency.contains("Joe Rossi"),
        "plumber on the emergency page"
    );
    assert!(texts(&b.main, "contacts").contains("Joe Rossi"));

    for secret in ["8812-44-1907", "4417 then OFF", "Deed in the blue box"] {
        assert!(!main.contains(secret), "{secret} in the main volume");
    }
    let sealed = b.sealed.expect("full edition has a sealed volume");
    assert!(texts(&sealed, "sealed:accounts").contains("8812-44-1907"));
    assert!(texts(&sealed, "sealed:codes").contains("4417 then OFF"));
    assert!(texts(&sealed, "sealed:private").contains("Deed in the blue box"));

    // Succession: the provider is on the accounts-to-transfer list.
    let s = binder::build(
        &data,
        Edition::Succession,
        Options::for_edition(Edition::Succession),
    );
    assert!(texts(&s.main, "accounts").contains("PECO"));
}

#[test]
fn private_can_be_ticked_and_unticked() {
    let mut a = setup();
    // Ticked: an ordinary quirk goes to the sealed volume.
    let d = call(
        &mut a,
        "deep_answer",
        json!({"key": "quirk_switch", "value": "Garage switch runs the basement outlet", "sensitive": true}),
    );
    assert_eq!(question(&d, "quirk_switch")["notes"][0]["sensitive"], true);
    // Unticked: an ordinary quirk whose words are ordinary is printed.
    let d = call(
        &mut a,
        "deep_answer",
        json!({"key": "quirk_sticky_door", "value": "Back door sticks in damp weather", "sensitive": false}),
    );
    assert_eq!(
        question(&d, "quirk_sticky_door")["notes"][0]["sensitive"],
        false
    );
    // Unticked fact with ordinary words is printed too.
    let d = call(
        &mut a,
        "deep_answer",
        json!({"key": "water_main", "value": "Basement, front wall", "sensitive": false}),
    );
    assert_eq!(question(&d, "water_main")["fact"]["sensitive"], false);
}

#[test]
fn secrets_stay_sealed_when_private_is_unticked() {
    let mut a = setup();
    let d = call(&mut a, "deep_questions", Value::Null);
    for k in [
        "alarm_code",
        "wifi",
        "quirk_tucked_away",
        "spare_key_holder",
    ] {
        assert_eq!(question(&d, k)["always_sealed"], true, "{k}");
        assert_eq!(question(&d, k)["private_default"], true, "{k}");
    }
    assert_eq!(question(&d, "water_main")["always_sealed"], false);
    assert_eq!(question(&d, "water_main")["private_default"], false);

    for (k, v) in [
        ("alarm_code", "safe combination 12-34"),
        ("wifi", "HomeNet / hunter22"),
        ("quirk_tucked_away", "Deed in the blue box"),
    ] {
        call(
            &mut a,
            "deep_answer",
            json!({"key": k, "value": v, "sensitive": false}),
        );
    }
    let d = call(&mut a, "deep_questions", Value::Null);
    assert_eq!(question(&d, "alarm_code")["fact"]["sensitive"], true);
    assert_eq!(question(&d, "wifi")["fact"]["sensitive"], true);
    assert_eq!(
        question(&d, "quirk_tucked_away")["notes"][0]["sensitive"],
        true
    );
    // Un-ticking an existing secret afterwards changes nothing either.
    call(
        &mut a,
        "deep_answer",
        json!({"key": "alarm_code", "sensitive": false}),
    );
    let data = binder::gather(a.store(), None, a.store().now()).unwrap();
    let b = binder::build(&data, Edition::Full, Options::for_edition(Edition::Full));
    let main = all_texts(&b.main);
    for secret in ["12-34", "hunter22", "Deed in the blue box"] {
        assert!(!main.contains(secret), "{secret} in the main volume");
    }
}

#[test]
fn private_sounding_words_are_sealed_even_when_unticked() {
    let mut a = setup();
    call(
        &mut a,
        "deep_answer",
        json!({"key": "water_main", "value": "Behind the safe, combination 12-34", "sensitive": false}),
    );
    call(
        &mut a,
        "deep_answer",
        json!({"key": "quirk_switch", "value": "The spare key is taped behind the switch plate", "sensitive": false}),
    );
    let d = call(&mut a, "deep_questions", Value::Null);
    assert_eq!(question(&d, "water_main")["fact"]["sensitive"], true);
    assert_eq!(question(&d, "quirk_switch")["notes"][0]["sensitive"], true);
    let data = binder::gather(a.store(), None, a.store().now()).unwrap();
    let b = binder::build(&data, Edition::Full, Options::for_edition(Edition::Full));
    let main = all_texts(&b.main);
    assert!(!main.contains("12-34"), "{main}");
    assert!(!main.contains("taped behind"), "{main}");
}

#[test]
fn the_spare_key_holder_is_sealed_not_a_contractor() {
    let mut a = setup();
    call(
        &mut a,
        "deep_answer",
        json!({"key": "spare_key_holder", "value": "Pat Lee next door, 215-555-0199"}),
    );
    assert!(a.store().list::<Contractor>().unwrap().is_empty());
    let data = binder::gather(a.store(), None, a.store().now()).unwrap();
    let b = binder::build(&data, Edition::Full, Options::for_edition(Edition::Full));
    let main = all_texts(&b.main);
    assert!(
        !main.contains("Pat Lee"),
        "spare key holder in the main volume: {main}"
    );
    let sealed = all_texts(&b.sealed.expect("sealed volume"));
    assert!(
        sealed.contains("Pat Lee next door, 215-555-0199"),
        "{sealed}"
    );
}

#[test]
fn typed_fields_are_cleaned_and_limited() {
    let mut a = setup();
    // Bidi and invisible characters are stripped.
    let d = call(
        &mut a,
        "deep_answer",
        json!({"key": "water_main", "value": "Base\u{202E}ment\u{200B} wall"}),
    );
    assert_eq!(question(&d, "water_main")["fact"]["value"], "Basement wall");
    // Account, phone and "what for" have their own limits.
    let long = "9".repeat(200);
    assert!(
        a.call(
            "deep_answer",
            json!({"key": "electric_provider", "value": "PECO", "account": long})
        )
        .is_err()
    );
    assert!(
        a.call(
            "deep_answer",
            json!({"key": "contact_plumber", "value": "Joe", "phone": long})
        )
        .is_err()
    );
    assert!(
        a.call(
            "deep_answer",
            json!({"key": "contact_plumber", "value": "Joe", "notes": "x".repeat(600)})
        )
        .is_err()
    );
}

#[test]
fn a_room_must_be_in_this_home() {
    let mut a = setup();
    // A room that belongs to some other home.
    let room = RoomId::new();
    a.store_mut()
        .put(&Room {
            id: room,
            property: PropertyId::new(),
            floor: None,
            name: "Loft".into(),
            outline: None,
        })
        .unwrap();
    let e = a
        .call(
            "deep_answer",
            json!({"key": "paint_colours", "value": "White", "room_id": room.to_string()}),
        )
        .unwrap_err();
    assert!(e.message.contains("another home"), "{e}");
    let e = a
        .call(
            "save_fact",
            json!({"group": "sizes", "label": "x", "value": "y", "room_id": room.to_string()}),
        )
        .unwrap_err();
    assert!(e.message.contains("another home"), "{e}");
}

#[test]
fn only_owners_and_members_answer() {
    let mut a = setup();
    become_new(&mut a, Role::Limited);
    let d = call(&mut a, "deep_questions", Value::Null);
    assert_eq!(d["can_edit"], false);
    let e = a
        .call(
            "deep_answer",
            json!({"key": "water_main", "value": "Basement"}),
        )
        .unwrap_err();
    assert!(e.message.contains("owner or a member"), "{e}");
    assert!(a.store().list::<Fact>().unwrap().is_empty());

    become_new(&mut a, Role::Member);
    let d = call(
        &mut a,
        "deep_answer",
        json!({"key": "quirk_switch", "value": "Garage switch runs the basement"}),
    );
    let note = question(&d, "quirk_switch")["notes"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    // A limited member cannot remove an answer either.
    become_new(&mut a, Role::Limited);
    let e = a.call("delete_note", json!({"id": note})).unwrap_err();
    assert!(e.message.contains("owner or a member"), "{e}");
    become_new(&mut a, Role::Member);
    call(&mut a, "delete_note", json!({"id": note}));
}

#[test]
fn unknown_and_empty_answers_are_refused() {
    let mut a = setup();
    assert!(
        a.call("deep_answer", json!({"key": "nope", "value": "x"}))
            .is_err()
    );
    assert!(
        a.call("deep_answer", json!({"key": "water_main", "value": "  "}))
            .is_err()
    );
    assert!(
        a.call("deep_answer", json!({"key": "quirk_smell"}))
            .is_err()
    );
    assert!(
        a.call("deep_answer", json!({"key": "contact_plumber"}))
            .is_err()
    );
}
