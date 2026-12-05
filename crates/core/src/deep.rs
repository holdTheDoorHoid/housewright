//! "Get to know your home" (D-369): the deeper, optional questionnaire that
//! fills in the house binder a few questions at a time.
//!
//! This module is pure: the one catalogue of questions, the sections they
//! are grouped in, and which questions apply to a home given its profile
//! and recorded things. Every answer is stored as an ordinary record the
//! binder already prints (a home fact, a quirk note, a contractor), so
//! nothing here needs storage of its own and answers sync like any other
//! record.

use serde::Serialize;

use crate::facts;
use crate::model::{Fact, Item, Sensitivity};
use crate::profile::{Cooling, Feature, Heating, Profile, Sewer, WaterHeaterKind, WaterSupply};

/// How a question is answered, and where the answer is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// One home fact, keyed by the question (`water_main`).
    Fact,
    /// Several home facts with the same key, each optionally about a room
    /// (paint colours room by room).
    Facts,
    /// A quirk note (D-86) about the house, a room or a thing. Several
    /// answers allowed. The note's text starts with the question's label,
    /// so the binder reads well and the answer is recognised again.
    Quirk,
    /// A contractor or contact in "Who to call".
    Contact,
    /// A utility or account: the provider is an ordinary fact; the account
    /// number, if given, is a separate sensitive fact for the sealed volume.
    Account,
}

/// When a question applies to a home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Always,
    Gas,
    Oil,
    Well,
    CityWater,
    Septic,
    /// Forced air: a furnace, heat pump or central air filter.
    Ducted,
    /// Heating equipment worth recording the age of.
    CentralHeat,
    CentralCooling,
    /// Its own roof and outside walls (a house, townhouse or mobile home;
    /// also asked when the home type is not known).
    Exterior,
    Has(Feature),
    /// A fireplace or a wood stove: a chimney.
    Chimney,
}

/// One question in the catalogue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Question {
    /// Stored on the fact that answers it (or used to recognise a quirk or
    /// a contact), so it is never asked twice. Shared with the facts sheet's
    /// suggested prompts where they ask the same thing.
    pub key: &'static str,
    pub section: &'static str,
    pub kind: Kind,
    /// The facts group (`facts::GROUPS`) for fact, facts and account
    /// questions; empty otherwise.
    pub group: &'static str,
    /// The fact's label, the quirk's lead-in, or the contact's trade.
    pub label: &'static str,
    pub question: &'static str,
    /// A placeholder showing the kind of answer wanted.
    pub example: &'static str,
    /// Kept for the sealed volume unless the person says otherwise.
    pub sensitive: bool,
    #[serde(skip)]
    pub when: When,
    /// Contacts: listed under "Who to call" on the emergency page.
    pub emergency: bool,
    /// Contacts: a contractor whose trades contain one of these (lower
    /// case) already answers the question.
    #[serde(skip)]
    pub matches: &'static [&'static str],
}

/// The sections, in order: (key, title, one-line introduction).
pub const SECTIONS: &[(&str, &str, &str)] = &[
    (
        "emergency",
        "In an emergency",
        "Where things are when something goes wrong. These go on the binder's emergency page.",
    ),
    (
        "utilities",
        "Utilities and accounts",
        "Who supplies what. Account numbers are kept for the sealed volume.",
    ),
    (
        "sizes",
        "Sizes and supplies",
        "The sizes and colours you look up every time you go to the store.",
    ),
    (
        "systems",
        "Systems and their ages",
        "How old the big things are. It helps plan repairs, and a buyer will ask.",
    ),
    (
        "outside",
        "Outside",
        "Taps, lines and the spots that need watching.",
    ),
    (
        "quirks",
        "Quirks only you know",
        "The tricks and habits that live in your head. Answer as many times as you like.",
    ),
    (
        "people",
        "People to call",
        "Who you call, and who can help when you are away.",
    ),
];

pub fn section_title(key: &str) -> &'static str {
    SECTIONS
        .iter()
        .find(|(k, _, _)| *k == key)
        .map(|(_, t, _)| *t)
        .unwrap_or("Other")
}

#[allow(clippy::too_many_arguments)]
const fn q(
    key: &'static str,
    section: &'static str,
    kind: Kind,
    group: &'static str,
    label: &'static str,
    question: &'static str,
    example: &'static str,
    sensitive: bool,
    when: When,
) -> Question {
    Question {
        key,
        section,
        kind,
        group,
        label,
        question,
        example,
        sensitive,
        when,
        emergency: false,
        matches: &[],
    }
}

const fn fact(
    key: &'static str,
    section: &'static str,
    group: &'static str,
    label: &'static str,
    question: &'static str,
    example: &'static str,
    when: When,
) -> Question {
    q(
        key,
        section,
        Kind::Fact,
        group,
        label,
        question,
        example,
        false,
        when,
    )
}

const fn secret(
    key: &'static str,
    section: &'static str,
    label: &'static str,
    question: &'static str,
    example: &'static str,
) -> Question {
    q(
        key,
        section,
        Kind::Fact,
        "access",
        label,
        question,
        example,
        true,
        When::Always,
    )
}

const fn account(
    key: &'static str,
    label: &'static str,
    question: &'static str,
    example: &'static str,
    when: When,
) -> Question {
    q(
        key,
        "utilities",
        Kind::Account,
        "utilities",
        label,
        question,
        example,
        false,
        when,
    )
}

const fn quirk(
    key: &'static str,
    section: &'static str,
    label: &'static str,
    question: &'static str,
    example: &'static str,
    sensitive: bool,
    when: When,
) -> Question {
    q(
        key,
        section,
        Kind::Quirk,
        "",
        label,
        question,
        example,
        sensitive,
        when,
    )
}

#[allow(clippy::too_many_arguments)]
const fn contact(
    key: &'static str,
    section: &'static str,
    trade: &'static str,
    question: &'static str,
    example: &'static str,
    emergency: bool,
    matches: &'static [&'static str],
    when: When,
) -> Question {
    Question {
        key,
        section,
        kind: Kind::Contact,
        group: "",
        label: trade,
        question,
        example,
        sensitive: false,
        when,
        emergency,
        matches,
    }
}

/// The whole catalogue, in the order it is asked.
pub const CATALOGUE: &[Question] = &[
    // -- In an emergency ---------------------------------------------------
    fact(
        "water_main",
        "emergency",
        "shutoffs",
        "Water main shutoff",
        "Where is your water main shutoff?",
        "Basement, front wall, behind the boiler",
        When::Always,
    ),
    fact(
        "electrical_panel",
        "emergency",
        "shutoffs",
        "Electrical panel",
        "Where is the electrical panel?",
        "Garage, left of the door",
        When::Always,
    ),
    fact(
        "main_breaker",
        "emergency",
        "shutoffs",
        "Main breaker",
        "Which switch turns off all the power at once?",
        "The big one at the top of the panel, marked 200",
        When::Always,
    ),
    fact(
        "gas_shutoff",
        "emergency",
        "shutoffs",
        "Gas shutoff",
        "Where is the gas shutoff?",
        "At the meter, outside on the north side",
        When::Gas,
    ),
    fact(
        "well_pressure_switch",
        "emergency",
        "shutoffs",
        "Well pump switch",
        "Where is the well pump's switch or breaker?",
        "Breaker 14, labelled \"well\"",
        When::Well,
    ),
    fact(
        "septic_lid",
        "emergency",
        "shutoffs",
        "Septic tank lid",
        "Where is the septic tank lid?",
        "Back yard, 10 ft from the deck stairs",
        When::Septic,
    ),
    fact(
        "fixture_shutoffs",
        "emergency",
        "shutoffs",
        "Toilet and sink shutoffs",
        "Where are the small valves that shut off water to the toilets and sinks?",
        "Behind each toilet and under each sink. The upstairs one is stiff.",
        When::Always,
    ),
    fact(
        "washer_shutoff",
        "emergency",
        "shutoffs",
        "Washing machine taps",
        "Where are the taps that shut off the washing machine?",
        "Behind the washer, on the wall: turn both clockwise",
        When::Has(Feature::Washer),
    ),
    fact(
        "dishwasher_shutoff",
        "emergency",
        "shutoffs",
        "Dishwasher shutoff",
        "Where does the dishwasher's water shut off?",
        "Under the kitchen sink, the left-hand valve",
        When::Has(Feature::Dishwasher),
    ),
    fact(
        "water_heater_shutoff",
        "emergency",
        "shutoffs",
        "Water heater shutoff",
        "How do you shut off the water heater: its water valve, and its gas or power?",
        "Valve on the cold pipe at the top; breaker 7",
        When::Always,
    ),
    fact(
        "sump_pump",
        "emergency",
        "shutoffs",
        "Sump pump and backup",
        "Where is the sump pump, and is there a backup?",
        "Basement, back corner. Battery backup on the shelf beside it.",
        When::Has(Feature::SumpPump),
    ),
    fact(
        "fire_extinguishers",
        "emergency",
        "shutoffs",
        "Fire extinguishers",
        "Where are the fire extinguishers?",
        "Under the kitchen sink, and in the garage by the door",
        When::Always,
    ),
    fact(
        "first_aid",
        "emergency",
        "shutoffs",
        "First-aid kit",
        "Where is the first-aid kit?",
        "Hall closet, top shelf, red bag",
        When::Always,
    ),
    fact(
        "flashlights",
        "emergency",
        "shutoffs",
        "Flashlights and batteries",
        "Where are the flashlights and spare batteries?",
        "Kitchen drawer by the back door",
        When::Always,
    ),
    fact(
        "meeting_place",
        "emergency",
        "shutoffs",
        "Meeting place outside",
        "If everyone had to get out fast, where would you meet?",
        "The big oak at the end of the drive",
        When::Always,
    ),
    // Who holds a key is a sealed fact, not a contractor: contractors print
    // in the main volume, and "who has a key" is a way into the house.
    secret(
        "spare_key_holder",
        "emergency",
        "Spare key",
        "Who has a spare key? How do you reach them?",
        "Pat Lee next door, 215-555-0100",
    ),
    secret(
        "hidden_key",
        "emergency",
        "Hidden spare key",
        "Is a key hidden outside? Where exactly?",
        "Lockbox by the side gate",
    ),
    secret(
        "alarm_code",
        "emergency",
        "Alarm code",
        "If there is a house alarm, what turns it off?",
        "Panel by the front door: 4-digit code",
    ),
    // -- Utilities and accounts ----------------------------------------------
    account(
        "electric_provider",
        "Electricity",
        "Who supplies your electricity?",
        "PECO",
        When::Always,
    ),
    account(
        "gas_provider",
        "Gas",
        "Who supplies your gas?",
        "PGW",
        When::Gas,
    ),
    account(
        "fuel_delivery",
        "Heating oil or propane",
        "Who delivers heating oil or propane?",
        "Main Line Fuel, automatic delivery",
        When::Oil,
    ),
    account(
        "water_provider",
        "Water and sewer",
        "Who supplies your water and sewer?",
        "Philadelphia Water Department",
        When::CityWater,
    ),
    fact(
        "trash_day",
        "utilities",
        "utilities",
        "Rubbish and recycling day",
        "Which day do the bins go out, and who collects them?",
        "Rubbish Tuesday, recycling every other Tuesday (the city)",
        When::Always,
    ),
    account(
        "internet_provider",
        "Internet",
        "Who provides your internet?",
        "Verizon Fios",
        When::Always,
    ),
    fact(
        "wifi",
        "utilities",
        "access",
        "Wi-Fi network and password",
        "What is the Wi-Fi network and password?",
        "HomeNet / ••••••••",
        When::Always,
    ),
    account(
        "security_company",
        "Alarm or security company",
        "Is the house watched by an alarm or security company? Which one?",
        "SafeHome, monitored",
        When::Always,
    ),
    account(
        "hoa",
        "Homeowners' association",
        "Is there a homeowners' or condo association? Who manages it?",
        "Maple Court HOA, through Delta Management",
        When::Always,
    ),
    // -- Sizes and supplies ----------------------------------------------------
    fact(
        "hvac_filter_size",
        "sizes",
        "sizes",
        "Furnace filter size",
        "What size is the furnace or air filter?",
        "16 x 25 x 1",
        When::Ducted,
    ),
    fact(
        "fridge_water_filter",
        "sizes",
        "sizes",
        "Fridge water filter",
        "Which water filter does the fridge take?",
        "EveryDrop Filter 1",
        When::Has(Feature::FridgeWater),
    ),
    fact(
        "smoke_alarm_battery",
        "sizes",
        "sizes",
        "Smoke alarm battery",
        "What battery do the smoke alarms take?",
        "9V, or sealed 10-year",
        When::Always,
    ),
    fact(
        "odd_bulbs",
        "sizes",
        "sizes",
        "Unusual light bulbs",
        "Does any light take an unusual bulb?",
        "Bathroom vanity: G9; oven: 40 W appliance bulb",
        When::Always,
    ),
    q(
        "paint_colours",
        "sizes",
        Kind::Facts,
        "finishes",
        "Paint colour",
        "Which paint is on the walls? Pick a room for each one.",
        "Benjamin Moore, Pale Oak OC-20, eggshell",
        false,
        When::Always,
    ),
    fact(
        "spare_flooring",
        "sizes",
        "finishes",
        "Leftover flooring and tile",
        "Is any flooring or tile left over? Where is it kept?",
        "Two boxes of kitchen tile in the garage loft",
        When::Always,
    ),
    fact(
        "spare_parts",
        "sizes",
        "sizes",
        "Spare parts kept",
        "What spare parts do you keep, and where?",
        "Toilet flapper and fuses, in the drawer by the panel",
        When::Always,
    ),
    fact(
        "softener_salt",
        "sizes",
        "sizes",
        "Water softener salt",
        "What salt does the water softener take, and how often?",
        "Pellets, one 40 lb bag a month",
        When::Has(Feature::WaterSoftener),
    ),
    // -- Systems and their ages ------------------------------------------------
    fact(
        "water_heater_age",
        "systems",
        "systems",
        "Water heater",
        "How old is the water heater, and how big?",
        "Put in 2019, 50 gallons",
        When::Always,
    ),
    fact(
        "heating_age",
        "systems",
        "systems",
        "Furnace or boiler",
        "How old is the furnace, boiler or heat pump?",
        "2012, serviced every fall",
        When::CentralHeat,
    ),
    fact(
        "cooling_age",
        "systems",
        "systems",
        "Air conditioning",
        "How old is the central air or heat pump outside?",
        "2015",
        When::CentralCooling,
    ),
    fact(
        "roof_age",
        "systems",
        "systems",
        "Roof",
        "How old is the roof, and what is it made of?",
        "Asphalt shingles, replaced 2016",
        When::Exterior,
    ),
    fact(
        "chimney_swept",
        "systems",
        "systems",
        "Chimney last swept",
        "When was the chimney last swept or inspected?",
        "October 2024, by Clean Sweep",
        When::Chimney,
    ),
    fact(
        "septic_pumped",
        "systems",
        "systems",
        "Septic last pumped",
        "When was the septic tank last pumped, and by whom?",
        "May 2023, Acme Septic",
        When::Septic,
    ),
    fact(
        "well_tested",
        "systems",
        "systems",
        "Well water last tested",
        "When was the well water last tested?",
        "March 2024, all clear",
        When::Well,
    ),
    fact(
        "service_amps",
        "systems",
        "systems",
        "Electrical service",
        "How big is the electrical service?",
        "200 amps",
        When::Always,
    ),
    fact(
        "pipes",
        "systems",
        "systems",
        "Water pipes",
        "What are the water pipes made of?",
        "Copper, with some PEX in the basement",
        When::Always,
    ),
    fact(
        "windows_age",
        "systems",
        "systems",
        "Windows",
        "When were the windows put in?",
        "Front windows 2010; the rest are original",
        When::Exterior,
    ),
    fact(
        "generator",
        "systems",
        "systems",
        "Generator",
        "How do you start the generator, and what does it run?",
        "Transfer switch beside the panel; runs the fridge and furnace",
        When::Has(Feature::Generator),
    ),
    // -- Outside ---------------------------------------------------------------
    fact(
        "hose_bibs",
        "outside",
        "shutoffs",
        "Outside taps",
        "Where are the outside taps, and the valves inside that shut them off?",
        "Front and back; valves in the basement ceiling by the laundry",
        When::Exterior,
    ),
    fact(
        "irrigation",
        "outside",
        "shutoffs",
        "Sprinklers",
        "Is there a sprinkler system? Where are its controller and shutoff?",
        "Controller in the garage; shutoff in the box by the curb",
        When::Has(Feature::Yard),
    ),
    fact(
        "outside_lights",
        "outside",
        "other",
        "Outside lights",
        "Are the outside lights on a timer or sensor? Where is it set?",
        "Timer on the switch by the front door",
        When::Exterior,
    ),
    fact(
        "survey",
        "outside",
        "other",
        "Property line and survey",
        "Where is the property survey, and where do the lines run?",
        "Survey in the closing papers; the line runs along the fence",
        When::Exterior,
    ),
    fact(
        "buried_lines",
        "outside",
        "other",
        "Buried lines",
        "What runs underground in the yard? Call 811 before digging.",
        "Gas line from the street to the front corner; dog-fence wire",
        When::Has(Feature::Yard),
    ),
    fact(
        "pool_equipment",
        "outside",
        "other",
        "Pool equipment",
        "Where are the pool pump and its switch?",
        "Shed behind the pool; switch on the shed wall",
        When::Has(Feature::Pool),
    ),
    quirk(
        "quirk_gutters",
        "outside",
        "Gutters and drains",
        "Is there a gutter or drain that clogs or overflows?",
        "Back left downspout: clear it after the oaks drop their leaves",
        false,
        When::Exterior,
    ),
    quirk(
        "quirk_ice",
        "outside",
        "Icy spots",
        "Where does ice build up or snow drift in winter?",
        "The north steps stay icy: salt them first",
        false,
        When::Exterior,
    ),
    // -- Quirks only you know --------------------------------------------------
    quirk(
        "quirk_sticky_door",
        "quirks",
        "Sticking door or window",
        "Is there a door or window that sticks? What is the trick to it?",
        "The back door sticks in damp weather: lift the handle as you push",
        false,
        When::Always,
    ),
    quirk(
        "quirk_breaker",
        "quirks",
        "Breaker that trips",
        "Is there a breaker that trips? What sets it off?",
        "Kettle and toaster together trip the kitchen breaker",
        false,
        When::Always,
    ),
    quirk(
        "quirk_fixture",
        "quirks",
        "Tap or toilet trick",
        "Is there a tap or toilet with a trick to it?",
        "Upstairs toilet: jiggle the handle after flushing",
        false,
        When::Always,
    ),
    quirk(
        "quirk_rain",
        "quirks",
        "After heavy rain",
        "Does water show up anywhere after heavy rain?",
        "A puddle by the basement stairs: the window well needs clearing",
        false,
        When::Always,
    ),
    quirk(
        "quirk_normal_noise",
        "quirks",
        "A normal noise",
        "Is there a noise the house makes that is normal?",
        "The radiators bang for a minute when the heat comes on",
        false,
        When::Always,
    ),
    quirk(
        "quirk_trouble_noise",
        "quirks",
        "A noise that means trouble",
        "Is there a noise that means something is wrong?",
        "A hum from the sump pit means the pump is stuck",
        false,
        When::Always,
    ),
    quirk(
        "quirk_smell",
        "quirks",
        "Smells",
        "Is there a smell that is normal here, or one that means trouble?",
        "A sewer smell means the basement floor drain is dry: pour in water",
        false,
        When::Always,
    ),
    quirk(
        "quirk_told",
        "quirks",
        "Worth remembering",
        "Did the previous owner or a contractor tell you something you would hate to forget?",
        "The plumber said never to use drain cleaner: old cast-iron pipes",
        false,
        When::Always,
    ),
    quirk(
        "quirk_switch",
        "quirks",
        "Surprising switch",
        "Is there a light switch that controls something unexpected?",
        "The switch by the garage door runs the basement outlet",
        false,
        When::Always,
    ),
    quirk(
        "quirk_tucked_away",
        "quirks",
        "Tucked away",
        "Is something important kept in a drawer, cupboard or crawlspace?",
        "The deed and spare fuses are in the top hall-closet box",
        true,
        When::Always,
    ),
    quirk(
        "quirk_hot_cold",
        "quirks",
        "Hot or cold room",
        "Is a room always too hot or too cold? What helps?",
        "The back bedroom is cold: open its vent fully in winter",
        false,
        When::Always,
    ),
    quirk(
        "quirk_appliance",
        "quirks",
        "Appliance trick",
        "Does an appliance have a trick to it?",
        "The dryer only starts if you hold the button for two seconds",
        false,
        When::Always,
    ),
    quirk(
        "quirk_pests",
        "quirks",
        "Pests",
        "Do pests show up somewhere at a certain time of year?",
        "Ants in the kitchen every May: bait by the back door",
        false,
        When::Always,
    ),
    quirk(
        "quirk_seasonal",
        "quirks",
        "Seasonal habit",
        "What do you do each season out of habit?",
        "Turn off the outside tap in October; open the attic vents in May",
        false,
        When::Always,
    ),
    quirk(
        "quirk_house_sitter",
        "quirks",
        "For a house-sitter",
        "What must a house-sitter know on day one?",
        "The cat stays in; the back gate latch needs a hard push",
        false,
        When::Always,
    ),
    // -- People to call --------------------------------------------------------
    contact(
        "contact_plumber",
        "people",
        "Plumbing",
        "Who is your plumber?",
        "Joe Rossi, 215-555-0100",
        true,
        &["plumb"],
        When::Always,
    ),
    contact(
        "contact_electrician",
        "people",
        "Electrical",
        "Who is your electrician?",
        "Bright Spark Electric",
        true,
        &["electric"],
        When::Always,
    ),
    contact(
        "contact_hvac",
        "people",
        "Heating and cooling",
        "Who services the heating and cooling?",
        "Comfort Air, yearly tune-up in October",
        true,
        &["heating", "cooling", "hvac", "furnace", "boiler"],
        When::Always,
    ),
    contact(
        "contact_handyman",
        "people",
        "Handyman",
        "Who do you call for small jobs?",
        "Sam, does gutters and odd jobs",
        false,
        &["handy", "odd jobs"],
        When::Always,
    ),
    contact(
        "contact_roofer",
        "people",
        "Roofing",
        "Who did or checks the roof?",
        "Top Roofing, did the 2016 roof",
        false,
        &["roof"],
        When::Exterior,
    ),
    contact(
        "contact_septic",
        "people",
        "Septic service",
        "Who pumps the septic tank?",
        "Acme Septic",
        false,
        &["septic"],
        When::Septic,
    ),
    contact(
        "contact_neighbour",
        "people",
        "Neighbor who can help",
        "Which neighbor can help in a pinch?",
        "Pat Lee, number 12",
        true,
        &["neighbo"],
        When::Always,
    ),
    contact(
        "contact_away",
        "people",
        "Call if we are away",
        "Who should someone call if the house needs help while you are away?",
        "My sister Dana, 610-555-0199",
        false,
        &["away"],
        When::Always,
    ),
];

/// What the home has, from its profile and its recorded things. Shared by
/// the facts sheet's prompts and this catalogue, so both ask the same
/// conditional questions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Traits {
    pub gas: bool,
    pub oil: bool,
    pub well: bool,
    pub city_water: bool,
    pub septic: bool,
    pub ducted: bool,
    pub central_heat: bool,
    pub central_cooling: bool,
    pub exterior: bool,
    pub chimney: bool,
    features: Vec<Feature>,
}

/// The template each checklist feature adds, so a recorded thing counts
/// as having it.
fn feature_templates(f: Feature) -> &'static [&'static str] {
    match f {
        Feature::SumpPump => &["sump-pump"],
        Feature::Fireplace => &["fireplace"],
        Feature::WoodStove => &["wood-stove"],
        Feature::Gutters => &["gutters"],
        Feature::Pool => &["pool"],
        Feature::Dishwasher => &["dishwasher"],
        Feature::Washer => &["washing-machine"],
        Feature::FridgeWater => &["refrigerator"],
        Feature::WaterSoftener => &["water-softener"],
        Feature::Generator => &["generator"],
        Feature::Yard => &["lawn-mower", "irrigation"],
        _ => &[],
    }
}

impl Traits {
    pub fn of(profile: Option<&Profile>, items: &[Item]) -> Self {
        let has_template = |ids: &[&str]| {
            items
                .iter()
                .any(|i| i.template.as_deref().is_some_and(|t| ids.contains(&t)))
        };
        let heating = profile.and_then(|p| p.heating.clone()).unwrap_or_default();
        let cooling = profile.and_then(|p| p.cooling.clone()).unwrap_or_default();
        let heats = |h: Heating| heating.contains(&h);
        let features: Vec<Feature> = Feature::ALL
            .iter()
            .copied()
            .filter(|f| {
                profile.and_then(|p| p.has(*f)) == Some(true) || has_template(feature_templates(*f))
            })
            .collect();
        let gas = heats(Heating::GasFurnace)
            || heats(Heating::Boiler)
            || profile.is_some_and(|p| p.water_heater == Some(WaterHeaterKind::TankGas))
            || has_template(&["furnace", "boiler"]);
        Traits {
            gas,
            oil: heats(Heating::Oil),
            well: profile.is_some_and(|p| p.water_supply == Some(WaterSupply::Well)),
            city_water: profile.is_none_or(|p| p.water_supply != Some(WaterSupply::Well)),
            septic: profile.is_some_and(|p| p.sewer == Some(Sewer::Septic)),
            ducted: has_template(&["furnace", "hvac-air-filter", "heat-pump", "central-ac"])
                || heats(Heating::GasFurnace)
                || heats(Heating::HeatPump),
            central_heat: heats(Heating::GasFurnace)
                || heats(Heating::Oil)
                || heats(Heating::Boiler)
                || heats(Heating::HeatPump)
                || has_template(&["furnace", "boiler", "heat-pump"]),
            central_cooling: cooling.contains(&Cooling::CentralAc)
                || cooling.contains(&Cooling::HeatPump)
                || has_template(&["central-ac", "heat-pump"]),
            exterior: profile
                .and_then(|p| p.home_type)
                .is_none_or(|t| t.has_exterior()),
            chimney: features.contains(&Feature::Fireplace)
                || features.contains(&Feature::WoodStove),
            features,
        }
    }

    pub fn has(&self, f: Feature) -> bool {
        self.features.contains(&f)
    }

    pub fn allows(&self, w: When) -> bool {
        match w {
            When::Always => true,
            When::Gas => self.gas,
            When::Oil => self.oil,
            When::Well => self.well,
            When::CityWater => self.city_water,
            When::Septic => self.septic,
            When::Ducted => self.ducted,
            When::CentralHeat => self.central_heat,
            When::CentralCooling => self.central_cooling,
            When::Exterior => self.exterior,
            When::Has(f) => self.has(f),
            When::Chimney => self.chimney,
        }
    }
}

/// The questions that apply to this home, in catalogue order. Answered
/// ones are included: they can be looked at and changed.
pub fn questions(traits: &Traits) -> Vec<&'static Question> {
    CATALOGUE.iter().filter(|q| traits.allows(q.when)).collect()
}

pub fn find(key: &str) -> Option<&'static Question> {
    CATALOGUE.iter().find(|q| q.key == key)
}

/// The key of an account question's account-number fact.
pub fn account_key(key: &str) -> String {
    format!("{key}_account")
}

/// The label of an account question's account-number fact. Contains
/// "account", so it is sensitive by its words as well as by its group.
pub fn account_label(label: &str) -> String {
    format!("{label} account number")
}

/// The text a quirk answer is saved as: the question's label first, so the
/// binder's bullet reads on its own and the answer is recognised again.
pub fn quirk_text(q: &Question, answer: &str) -> String {
    format!("{}: {}", q.label, answer.trim())
}

/// Whether a note's text answers this quirk question.
pub fn is_quirk_answer(q: &Question, text: &str) -> bool {
    text.strip_prefix(q.label)
        .is_some_and(|rest| rest.starts_with(':'))
}

/// The sensitivity a new fact answer gets: the catalogue's choice, raised
/// to sensitive when its group or words say so (never lowered). Provider
/// names of accounts are the exception: the name of the electric company is
/// not a secret, and the binder's emergency page lists it; the account
/// number goes in its own sensitive fact.
pub fn fact_sensitivity(q: &Question) -> Sensitivity {
    if q.sensitive {
        return Sensitivity::Sensitive;
    }
    if q.kind == Kind::Account || q.key == "trash_day" {
        return Sensitivity::Normal;
    }
    facts::default_sensitivity(q.group, q.label)
}

/// Whether an answer to this question is always kept for the sealed volume,
/// whatever the "Private" tick says: the catalogue's secrets (a hidden key,
/// the alarm code, what is tucked away) and any fact whose group or label is
/// sensitive (the Wi-Fi password). Account numbers are sealed separately.
pub fn always_sealed(q: &Question) -> bool {
    match q.kind {
        Kind::Fact | Kind::Facts => fact_sensitivity(q) == Sensitivity::Sensitive,
        Kind::Quirk => q.sensitive,
        Kind::Account | Kind::Contact => false,
    }
}

/// Whether the words of an answer sound private (a code, a combination, a
/// password, a hiding place): the same check as notes and the facts sheet.
pub fn sounds_private(text: &str) -> bool {
    facts::default_sensitivity("other", text) == Sensitivity::Sensitive
}

/// Whether a fact answers this fact, facts or account question.
pub fn fact_answers(q: &Question, f: &Fact) -> bool {
    f.key.as_deref() == Some(q.key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::PropertyId;
    use crate::profile::HomeType;
    use std::collections::BTreeSet;

    #[test]
    fn keys_are_unique_and_sections_known() {
        let mut keys = BTreeSet::new();
        for q in CATALOGUE {
            assert!(keys.insert(q.key.to_string()), "duplicate key {}", q.key);
            if q.kind == Kind::Account {
                assert!(keys.insert(account_key(q.key)), "{}", q.key);
            }
            assert!(
                SECTIONS.iter().any(|(k, _, _)| *k == q.section),
                "{} has an unknown section",
                q.key
            );
            if matches!(q.kind, Kind::Fact | Kind::Facts | Kind::Account) {
                assert!(facts::is_group(q.group), "{} group {}", q.key, q.group);
            }
            assert!(!q.question.is_empty() && !q.example.is_empty(), "{}", q.key);
        }
        // Aim: about 50 to 70 short questions, a few at a time.
        assert!((50..=80).contains(&CATALOGUE.len()), "{}", CATALOGUE.len());
        for (k, _, _) in SECTIONS {
            assert!(CATALOGUE.iter().any(|q| q.section == *k), "{k} is empty");
        }
    }

    #[test]
    fn the_facts_sheet_prompts_are_asked_with_the_same_keys() {
        // Every suggested fact prompt is in the catalogue under its own key,
        // group and label, so one answer serves both.
        let mut p = Profile::empty(PropertyId::new());
        p.heating = Some(vec![Heating::GasFurnace]);
        p.sewer = Some(Sewer::Septic);
        p.water_supply = Some(WaterSupply::Well);
        for pr in facts::prompts(Some(&p), &[], &[]) {
            let q = find(pr.key).unwrap_or_else(|| panic!("{} not in the catalogue", pr.key));
            assert_eq!(q.group, pr.group, "{}", pr.key);
            if q.kind == Kind::Fact {
                assert_eq!(q.label, pr.label, "{}", pr.key);
            }
        }
    }

    #[test]
    fn conditional_questions_follow_the_home() {
        let pid = PropertyId::new();
        let keys = |p: Option<&Profile>| -> Vec<&str> {
            questions(&Traits::of(p, &[]))
                .iter()
                .map(|q| q.key)
                .collect()
        };
        let none = keys(None);
        for k in [
            "gas_shutoff",
            "gas_provider",
            "well_pressure_switch",
            "well_tested",
            "septic_pumped",
            "contact_septic",
            "pool_equipment",
            "sump_pump",
            "chimney_swept",
        ] {
            assert!(!none.contains(&k), "{k} asked without a reason");
        }
        assert!(none.contains(&"water_main"));
        assert!(none.contains(&"water_provider"), "city water unless told");
        assert!(none.contains(&"roof_age"), "a house unless told");

        let mut p = Profile::empty(pid);
        p.heating = Some(vec![Heating::GasFurnace]);
        p.water_supply = Some(WaterSupply::Well);
        p.sewer = Some(Sewer::Septic);
        p.features.insert(Feature::Pool, true);
        p.features.insert(Feature::SumpPump, true);
        p.features.insert(Feature::Fireplace, true);
        let some = keys(Some(&p));
        for k in [
            "gas_shutoff",
            "gas_provider",
            "well_pressure_switch",
            "well_tested",
            "septic_pumped",
            "contact_septic",
            "pool_equipment",
            "sump_pump",
            "chimney_swept",
            "hvac_filter_size",
        ] {
            assert!(some.contains(&k), "{k} missing");
        }
        assert!(!some.contains(&"water_provider"), "no water bill on a well");

        let mut flat = Profile::empty(pid);
        flat.home_type = Some(HomeType::Apartment);
        let flat = keys(Some(&flat));
        assert!(!flat.contains(&"roof_age"));
        assert!(!flat.contains(&"hose_bibs"));
        assert!(flat.contains(&"quirk_sticky_door"));
    }

    #[test]
    fn secrets_are_sensitive_and_quirk_labels_are_not() {
        for k in [
            "hidden_key",
            "alarm_code",
            "wifi",
            "quirk_tucked_away",
            "spare_key_holder",
        ] {
            assert!(always_sealed(find(k).unwrap()), "{k} always sealed");
        }
        for k in [
            "water_main",
            "quirk_switch",
            "electric_provider",
            "contact_plumber",
        ] {
            assert!(!always_sealed(find(k).unwrap()), "{k} may be printed");
        }
        assert!(sounds_private("safe combination 12-34"));
        assert!(sounds_private("The key is under the mat"));
        assert!(!sounds_private("Basement, front wall"));
        for k in ["hidden_key", "alarm_code", "wifi", "quirk_tucked_away"] {
            assert!(
                find(k).unwrap().sensitive
                    || fact_sensitivity(find(k).unwrap()) == Sensitivity::Sensitive,
                "{k}"
            );
        }
        for q in CATALOGUE
            .iter()
            .filter(|q| q.kind == Kind::Fact || q.kind == Kind::Facts)
        {
            // Never less private than the facts sheet would make it.
            if facts::default_sensitivity(q.group, q.label) == Sensitivity::Sensitive
                && q.key != "trash_day"
            {
                assert_eq!(fact_sensitivity(q), Sensitivity::Sensitive, "{}", q.key);
            }
        }
        // A quirk's lead-in alone never makes its answer sealed: only the
        // answer's own words (or the person) do.
        for q in CATALOGUE.iter().filter(|q| q.kind == Kind::Quirk) {
            assert_eq!(
                facts::default_sensitivity("other", &quirk_text(q, "lift it")),
                Sensitivity::Normal,
                "{}",
                q.key
            );
        }
        // Account numbers are sealed by their words and their group.
        let e = find("electric_provider").unwrap();
        assert_eq!(
            facts::default_sensitivity("utilities", &account_label(e.label)),
            Sensitivity::Sensitive
        );
        assert_eq!(fact_sensitivity(e), Sensitivity::Normal);
    }

    #[test]
    fn quirk_answers_are_recognised_by_their_lead_in() {
        let q = find("quirk_breaker").unwrap();
        let t = quirk_text(q, "  kettle and toaster ");
        assert_eq!(t, "Breaker that trips: kettle and toaster");
        assert!(is_quirk_answer(q, &t));
        assert!(!is_quirk_answer(q, "Breaker that tripsy thing"));
        assert!(!is_quirk_answer(find("quirk_switch").unwrap(), &t));
    }
}
