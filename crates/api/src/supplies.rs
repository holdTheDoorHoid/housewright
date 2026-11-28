//! Tools and supplies (D-166 to D-178): the household's inventory, what
//! each task needs, the shopping list, "next hardware-store trip" and the
//! "used up" offers after a task is done. The rules are in
//! `housewright_core::supplies`; this file finds the inputs and shapes the
//! answers.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use housewright_core::ids::*;
use housewright_core::model::*;
use housewright_core::supplies::{
    self, DEFAULT_SHOPPING_DAYS, Demand, MAX_SHOPPING_DAYS, NeedLine, NeedStatus, PartHint,
    ResolvedNeed, STORE_TRIP, STORE_TRIP_DONE, STORE_TRIP_MAX_DAYS, ShoppingLine, StoreType,
    Supply, SupplyKind, SupplyStatus, UseOffer, Vocabulary,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::inventory::IdName;
use crate::*;

/// The bundled vocabulary (`supplies/types.toml`), parsed once.
pub fn vocabulary() -> &'static Vocabulary {
    static V: OnceLock<Vocabulary> = OnceLock::new();
    V.get_or_init(|| {
        // A test keeps the shipped file valid.
        Vocabulary::from_toml(templates::SUPPLY_TYPES)
            .unwrap_or_else(|e| panic!("supplies/types.toml: {e}"))
    })
}

/// Longest name for a tool or supply.
const MAX_NAME: usize = 120;

// -- outputs ------------------------------------------------------------------

#[derive(Serialize)]
pub struct StoreOut {
    pub key: &'static str,
    pub label: &'static str,
}

#[derive(Serialize)]
pub struct TypeOut {
    pub id: String,
    pub name: String,
    pub kind: SupplyKind,
    pub store: StoreType,
    pub store_label: &'static str,
    pub common: bool,
    pub attr_label: Option<String>,
    pub attr_key: Option<String>,
}

#[derive(Serialize)]
pub struct TypesOut {
    pub types: Vec<TypeOut>,
    pub stores: Vec<StoreOut>,
}

#[derive(Clone, Serialize)]
pub struct SupplyOut {
    pub id: String,
    pub name: String,
    pub types: Vec<String>,
    pub type_names: Vec<String>,
    pub status: SupplyStatus,
    pub location: Option<String>,
    pub room_id: Option<String>,
    pub room_name: Option<String>,
    /// "garage shelf", or the room, or both.
    pub place: Option<String>,
    pub count: Option<u32>,
    pub attr: Option<String>,
    pub attr_label: Option<String>,
    /// One of its kinds is used up one at a time (it keeps a count).
    pub counted: bool,
    pub kind: Option<SupplyKind>,
    pub store_label: Option<&'static str>,
}

#[derive(Serialize)]
pub struct SuppliesOut {
    pub supplies: Vec<SupplyOut>,
    pub rooms: Vec<IdName>,
    pub shopping_days: u32,
}

#[derive(Serialize)]
pub struct ShoppingGroup {
    pub store: StoreType,
    pub label: &'static str,
    pub lines: Vec<ShoppingLine>,
}

#[derive(Serialize)]
pub struct WaitingTask {
    pub task_id: String,
    pub title: String,
}

#[derive(Serialize)]
pub struct ShoppingOut {
    /// Which property each listed task is at (task id to name), when the
    /// household has several, so the list can be grouped by property.
    pub task_property: BTreeMap<String, String>,
    pub days: u32,
    pub groups: Vec<ShoppingGroup>,
    /// Lines to buy (not counting "running low").
    pub to_buy: usize,
    /// Tasks waiting for the next store trip (D-174).
    pub waiting: Vec<WaitingTask>,
}

#[derive(Serialize)]
pub struct BoughtOut {
    pub supply: SupplyOut,
    /// A new record was made, so the interface may ask where it lives.
    pub created: bool,
    /// The record as it was, for Undo (`None` when it was new).
    pub before: Option<Supply>,
    /// Tasks back from "next hardware-store trip".
    pub released: Vec<String>,
}

// -- arguments ----------------------------------------------------------------

#[derive(Deserialize)]
struct QueryArgs {
    #[serde(default)]
    query: String,
}

#[derive(Deserialize)]
struct SaveSupplyArgs {
    #[serde(default)]
    id: Option<String>,
    name: String,
    #[serde(default)]
    types: Vec<String>,
    #[serde(default)]
    status: Option<SupplyStatus>,
    #[serde(default)]
    location: Option<String>,
    #[serde(default)]
    room_id: Option<String>,
    #[serde(default)]
    count: Option<u32>,
    #[serde(default)]
    attr: Option<String>,
}

#[derive(Deserialize)]
struct UpdateSupplyArgs {
    id: String,
    #[serde(default)]
    status: Option<SupplyStatus>,
    /// Add to (or take from) the count.
    #[serde(default)]
    delta: Option<i32>,
}

#[derive(Deserialize)]
struct ShoppingArgs {
    #[serde(default)]
    days: Option<u32>,
    /// The Home Assistant bridge: leave out tasks on things marked
    /// private.
    #[serde(default)]
    for_bridge: bool,
}

#[derive(Deserialize)]
struct BoughtArgs {
    key: String,
    #[serde(default)]
    qty: Option<u32>,
    #[serde(default)]
    location: Option<String>,
    #[serde(default)]
    room_id: Option<String>,
}

#[derive(Deserialize)]
struct UndoBoughtArgs {
    supply_id: String,
    #[serde(default)]
    before: Option<Supply>,
}

#[derive(Deserialize)]
struct DaysArgs {
    days: u32,
}

#[derive(Deserialize)]
struct UseArg {
    id: String,
    #[serde(default = "one")]
    qty: u32,
}

fn one() -> u32 {
    1
}

#[derive(Deserialize)]
struct UseArgs {
    #[serde(default)]
    uses: Vec<UseArg>,
    #[serde(default)]
    low: Vec<String>,
}

// -- commands -------------------------------------------------------------------

fn clean(s: Option<String>) -> Option<String> {
    s.map(|x| x.trim().to_string()).filter(|x| !x.is_empty())
}

impl Api {
    pub(crate) fn supplies_call(&mut self, cmd: &str, a: Value) -> Option<Result<Value, ApiError>> {
        Some(match cmd {
            "supply_types" => ok(types_out()),
            "supply_suggest" => {
                args::<QueryArgs>(a).and_then(|a| ok(vocabulary().suggest(&a.query, 5)))
            }
            "tools_supplies" => self.supplies_out().and_then(ok),
            "save_supply" => args::<SaveSupplyArgs>(a).and_then(|a| ok(self.save_supply(a)?)),
            "update_supply" => args::<UpdateSupplyArgs>(a).and_then(|a| ok(self.update_supply(a)?)),
            "delete_supply" => args::<IdArgs>(a).and_then(|a| {
                let id: SupplyId = parse_id(&a.id, "supply")?;
                let _: Supply = self.store.fetch(&id.to_string())?;
                self.store.delete(EntityKind::Supply, &id.to_string())?;
                ok(())
            }),
            "shopping_list" => {
                args::<ShoppingArgs>(a).and_then(|a| ok(self.shopping(a.days, a.for_bridge)?))
            }
            "shopping_bought" => args::<BoughtArgs>(a).and_then(|a| ok(self.bought(a)?)),
            "shopping_undo" => args::<UndoBoughtArgs>(a).and_then(|a| {
                let id: SupplyId = parse_id(&a.supply_id, "supply")?;
                match a.before {
                    Some(b) if b.id == id => {
                        self.store.put(&b)?;
                    }
                    Some(_) => return Err(ApiError::invalid("that is a different record")),
                    None => self.store.delete(EntityKind::Supply, &id.to_string())?,
                }
                ok(())
            }),
            "set_shopping_days" => args::<DaysArgs>(a).and_then(|a| {
                if a.days == 0 || a.days > MAX_SHOPPING_DAYS {
                    return Err(ApiError::invalid(format!(
                        "choose 1 to {MAX_SHOPPING_DAYS} days"
                    )));
                }
                let mut h = self.household()?;
                h.shopping_days = (a.days != DEFAULT_SHOPPING_DAYS).then_some(a.days);
                self.store.put(&h)?;
                ok(a.days)
            }),
            "snooze_store_trip" => args::<IdArgs>(a).and_then(|a| {
                let t = self.task(&a.id)?;
                let p: Property = self.store.fetch(&t.property.to_string())?;
                let today = self.today_in(&p.time_zone)?;
                self.store.snooze_task(
                    t.id,
                    add_days(today, STORE_TRIP_MAX_DAYS),
                    Some(STORE_TRIP),
                )?;
                ok(self.card_by_id(t.id)?)
            }),
            "use_supplies" => args::<UseArgs>(a).and_then(|a| {
                self.use_supplies(a)?;
                ok(())
            }),
            _ => return None,
        })
    }

    pub(crate) fn shopping_days(&self) -> u32 {
        self.household()
            .ok()
            .and_then(|h| h.shopping_days)
            .unwrap_or(DEFAULT_SHOPPING_DAYS)
    }

    fn inventory_list(&self) -> Result<Vec<Supply>, ApiError> {
        Ok(self.store.list::<Supply>()?)
    }

    fn supply_out(&self, s: &Supply, rooms: &BTreeMap<RoomId, String>) -> SupplyOut {
        let v = vocabulary();
        let first = s.types.iter().find_map(|t| v.get(t));
        let room_name = s.room.and_then(|r| rooms.get(&r).cloned());
        SupplyOut {
            id: s.id.to_string(),
            name: s.name.clone(),
            types: s.types.clone(),
            type_names: s
                .types
                .iter()
                .filter_map(|t| v.get(t).map(|x| x.name.clone()))
                .collect(),
            status: s.status,
            location: s.location.clone(),
            room_id: s.room.map(|r| r.to_string()),
            place: place(s.location.as_deref(), room_name.as_deref()),
            room_name,
            count: s.count,
            attr: s.attr.clone(),
            attr_label: s
                .types
                .iter()
                .filter_map(|t| v.get(t))
                .find_map(|t| t.attribute.as_ref().map(|a| a.label.clone())),
            counted: s
                .types
                .iter()
                .filter_map(|t| v.get(t))
                .any(|t| t.kind == SupplyKind::Counted),
            kind: first.map(|t| t.kind),
            store_label: first.map(|t| t.store.label()),
        }
    }

    fn supplies_out(&self) -> Result<SuppliesOut, ApiError> {
        let rooms = self.room_names()?;
        let mut list: Vec<SupplyOut> = self
            .inventory_list()?
            .iter()
            .map(|s| self.supply_out(s, &rooms))
            .collect();
        list.sort_by(|a, b| {
            b.status
                .cmp(&a.status)
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        let mut room_list: Vec<IdName> = rooms
            .iter()
            .map(|(id, n)| IdName {
                id: id.to_string(),
                name: n.clone(),
            })
            .collect();
        room_list.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(SuppliesOut {
            supplies: list,
            rooms: room_list,
            shopping_days: self.shopping_days(),
        })
    }

    fn check_types(types: &[String]) -> Result<(), ApiError> {
        if types.len() > 4 {
            return Err(ApiError::invalid("choose at most four kinds"));
        }
        for t in types {
            if vocabulary().get(t).is_none() {
                return Err(ApiError::invalid(format!("'{t}' is not a known kind")));
            }
        }
        Ok(())
    }

    fn save_supply(&mut self, a: SaveSupplyArgs) -> Result<SupplyOut, ApiError> {
        let name = a.name.trim().to_string();
        if name.is_empty() || name.chars().count() > MAX_NAME {
            return Err(ApiError::invalid(format!(
                "give it a name of at most {MAX_NAME} characters"
            )));
        }
        let mut types = a.types.clone();
        types.dedup();
        Self::check_types(&types)?;
        let room = match a.room_id.as_deref().filter(|r| !r.is_empty()) {
            Some(r) => {
                let id: RoomId = parse_id(r, "room")?;
                let _: Room = self.store.fetch(&id.to_string())?;
                Some(id)
            }
            None => None,
        };
        if a.count.is_some_and(|c| c > 999) {
            return Err(ApiError::invalid("a count of at most 999"));
        }
        let existing: Option<Supply> = match &a.id {
            Some(id) => {
                let id: SupplyId = parse_id(id, "supply")?;
                Some(self.store.fetch(&id.to_string())?)
            }
            None => None,
        };
        let mut s = existing.unwrap_or(Supply {
            id: SupplyId::new(),
            name: String::new(),
            types: vec![],
            status: SupplyStatus::Have,
            location: None,
            room: None,
            count: None,
            attr: None,
        });
        s.name = name;
        s.types = types;
        if let Some(st) = a.status {
            s.status = st;
        }
        s.location = clean(a.location).map(|l| l.chars().take(MAX_NAME).collect());
        s.room = room;
        s.attr = clean(a.attr).map(|l| l.chars().take(60).collect());
        let counted = s
            .types
            .iter()
            .filter_map(|t| vocabulary().get(t))
            .any(|t| t.kind == SupplyKind::Counted);
        s.count = if counted { a.count } else { None };
        if s.count == Some(0) {
            s.status = SupplyStatus::Out;
        } else if a.status.is_none() && s.status == SupplyStatus::Out && s.count.is_some() {
            s.status = SupplyStatus::Have;
        }
        self.store.put(&s)?;
        self.release_store_trips()?;
        let rooms = self.room_names()?;
        Ok(self.supply_out(&s, &rooms))
    }

    fn update_supply(&mut self, a: UpdateSupplyArgs) -> Result<SupplyOut, ApiError> {
        let id: SupplyId = parse_id(&a.id, "supply")?;
        let mut s: Supply = self.store.fetch(&id.to_string())?;
        if let Some(d) = a.delta {
            let c = i64::from(s.count.unwrap_or(0)) + i64::from(d);
            s.count = Some(c.clamp(0, 999) as u32);
            s.status = if c <= 0 {
                SupplyStatus::Out
            } else if s.status == SupplyStatus::Out {
                SupplyStatus::Have
            } else {
                s.status
            };
        }
        if let Some(st) = a.status {
            s.status = st;
            if st == SupplyStatus::Out && s.count.is_some() {
                s.count = Some(0);
            }
        }
        self.store.put(&s)?;
        self.release_store_trips()?;
        let rooms = self.room_names()?;
        Ok(self.supply_out(&s, &rooms))
    }

    /// A task's needs for its own thing. `with_library` adds its model
    /// family's exact parts (the reminder path leaves the library unloaded,
    /// D-147).
    pub(crate) fn resolved_needs(&self, t: &Task, with_library: bool) -> Vec<ResolvedNeed> {
        let Some(r) = &t.template else {
            return vec![];
        };
        let Ok(tpl) = self.library.resolve(&r.template) else {
            return vec![];
        };
        let Some(tt) = tpl.tasks.iter().find(|x| x.key == r.task) else {
            return vec![];
        };
        let needs = tt.needs.clone().unwrap_or_default();
        let item: Option<Item> = t
            .item
            .and_then(|i| self.store.get::<Item>(&i.to_string()).ok().flatten());
        let field = |k: &str| -> Option<String> {
            item.as_ref()
                .and_then(|i| i.custom.get(k))
                .map(|c| crate::value_text(&c.value))
        };
        let mut hints = Vec::new();
        if with_library
            && let Some(fid) = item
                .as_ref()
                .and_then(|i| i.family.as_deref())
                .filter(|f| *f != NO_FAMILY)
            && let Some(f) = self.appliances().lib.family(fid)
        {
            for c in f
                .consumables
                .iter()
                .filter(|c| c.for_task.as_deref() == Some(&r.task))
            {
                hints.push(PartHint {
                    name: c.name.clone(),
                    part: c.part.clone(),
                    size: c.size.clone(),
                    alternates: c.alternates.clone(),
                });
            }
        }
        supplies::resolve_needs(&needs, &field, &hints, vocabulary())
    }

    /// "What you'll need" for a task (D-172), with where things are kept.
    pub(crate) fn need_lines(&self, t: &Task, with_library: bool) -> Vec<NeedLine> {
        let inv = self.inventory_list().unwrap_or_default();
        let mut lines =
            supplies::match_needs(&self.resolved_needs(t, with_library), &inv, vocabulary());
        if let Ok(rooms) = self.room_names() {
            for l in &mut lines {
                for h in &mut l.have {
                    let room = h.room.and_then(|r| rooms.get(&r).cloned());
                    h.location = place(h.location.as_deref(), room.as_deref());
                }
            }
        }
        lines
    }

    /// The reminder's clause about missing things (D-175).
    pub(crate) fn missing_clause(&self, t: &Task) -> Option<String> {
        let lines = self.need_lines(t, false);
        supplies::missing_clause(&lines, vocabulary())
    }

    /// The store-trip snooze a task is waiting on, if any (D-174).
    pub(crate) fn store_trip_waiting(&self, t: &Task) -> Option<Snooze> {
        let mut snoozes = self.store.snoozes(t.id).ok()?;
        snoozes.sort_by_key(|s| s.at);
        let last_done = self
            .store
            .effective_completions(t.id)
            .ok()?
            .last()
            .map(|c| c.at);
        let trip = snoozes.iter().rev().find(|s| {
            matches!(
                s.reason.as_deref(),
                Some(STORE_TRIP) | Some(STORE_TRIP_DONE)
            )
        })?;
        if trip.reason.as_deref() != Some(STORE_TRIP) || last_done.is_some_and(|l| l > trip.at) {
            return None;
        }
        // A later ordinary snooze replaces it.
        if snoozes.iter().any(|s| s.at > trip.at) {
            return None;
        }
        let p: Property = self.store.fetch(&t.property.to_string()).ok()?;
        let today = self.today_in(&p.time_zone).ok()?;
        (trip.until > today).then(|| trip.clone())
    }

    /// Bring back tasks waiting for a store trip whose needs are all met
    /// now. Runs after any change to the inventory.
    pub(crate) fn release_store_trips(&mut self) -> Result<Vec<String>, ApiError> {
        let mut released = Vec::new();
        let tasks: Vec<Task> = self.store.list()?;
        for t in tasks {
            if self.store_trip_waiting(&t).is_none() {
                continue;
            }
            if supplies::nothing_to_buy(&self.need_lines(&t, true)) {
                let p: Property = self.store.fetch(&t.property.to_string())?;
                let today = self.today_in(&p.time_zone)?;
                self.store.snooze_task(t.id, today, Some(STORE_TRIP_DONE))?;
                released.push(t.title.clone());
            }
        }
        Ok(released)
    }

    fn shopping(&self, days: Option<u32>, for_bridge: bool) -> Result<ShoppingOut, ApiError> {
        let days = days
            .unwrap_or_else(|| self.shopping_days())
            .clamp(1, MAX_SHOPPING_DAYS);
        let me = self.store.author()?;
        let now = self.store.now();
        let items: BTreeMap<ItemId, Item> = self
            .store
            .list::<Item>()?
            .into_iter()
            .map(|i| (i.id, i))
            .collect();
        let mut demands = Vec::new();
        let mut waiting = Vec::new();
        let mut today_cache: BTreeMap<PropertyId, Date> = BTreeMap::new();
        let scope = if for_bridge { None } else { self.scope()? };
        let props: BTreeMap<PropertyId, String> = self
            .store
            .list::<Property>()?
            .into_iter()
            .map(|p| (p.id, p.name))
            .collect();
        let mut task_property = BTreeMap::new();
        for (t, s) in self.store.ranked_tasks(me, now, false)? {
            if !s.eval.state.is_live() || !Self::in_scope(scope, t.property) {
                continue;
            }
            if for_bridge
                && t.item
                    .and_then(|i| items.get(&i))
                    .is_some_and(|i| i.sensitivity != Sensitivity::Normal)
            {
                continue;
            }
            let today = match today_cache.get(&t.property) {
                Some(d) => *d,
                None => {
                    let p: Property = self.store.fetch(&t.property.to_string())?;
                    let d = self.today_in(&p.time_zone)?;
                    today_cache.insert(t.property, d);
                    d
                }
            };
            let trip = self.store_trip_waiting(&t).is_some();
            let due = s.eval.window.map(|w| w.due);
            let soon = due.is_some_and(|d| d <= add_days(today, i64::from(days)));
            if !(trip || soon) {
                continue;
            }
            if trip {
                waiting.push(WaitingTask {
                    task_id: t.id.to_string(),
                    title: t.title.clone(),
                });
            }
            if props.len() > 1
                && let Some(n) = props.get(&t.property)
            {
                task_property.insert(t.id.to_string(), n.clone());
            }
            for need in self.resolved_needs(&t, true) {
                demands.push(Demand {
                    task: t.id,
                    title: t.title.clone(),
                    due: if trip { None } else { due },
                    need,
                });
            }
        }
        let inv = self.inventory_list()?;
        let lines = supplies::shopping_list(&demands, &inv, vocabulary());
        let to_buy = lines.iter().filter(|l| l.status == NeedStatus::Buy).count();
        let mut groups: Vec<ShoppingGroup> = Vec::new();
        for l in lines {
            match groups.iter_mut().find(|g| g.store == l.store) {
                Some(g) => g.lines.push(l),
                None => groups.push(ShoppingGroup {
                    store: l.store,
                    label: l.store.label(),
                    lines: vec![l],
                }),
            }
        }
        Ok(ShoppingOut {
            task_property,
            days,
            groups,
            to_buy,
            waiting,
        })
    }

    /// Tick a shopping line as bought (D-173): the matching record becomes
    /// "have it" (a counted one goes up), or a new one is made.
    fn bought(&mut self, a: BoughtArgs) -> Result<BoughtOut, ApiError> {
        let (supply, attr) = supplies::parse_key(&a.key);
        let Some(t) = vocabulary().get(supply) else {
            return Err(ApiError::invalid(format!("'{supply}' is not a known kind")));
        };
        let qty = a.qty.unwrap_or(1).clamp(1, 99);
        let counted = t.kind == SupplyKind::Counted;
        let inv = self.inventory_list()?;
        let fits = |s: &&Supply| {
            s.types.iter().any(|k| k == supply)
                && match attr {
                    None => true,
                    Some(want) => s
                        .attr
                        .as_deref()
                        .is_none_or(|h| supplies::normalise_attr(h) == want),
                }
        };
        // The best record: exact size first, then one that is out or low.
        let mut cands: Vec<&Supply> = inv.iter().filter(fits).collect();
        cands.sort_by_key(|s| {
            (
                attr.is_some() && s.attr.is_none(),
                std::cmp::Reverse(s.status),
            )
        });
        let room = match a.room_id.as_deref().filter(|r| !r.is_empty()) {
            Some(r) => Some(parse_id::<RoomId>(r, "room")?),
            None => None,
        };
        let (mut s, before, created) = match cands.first() {
            Some(s) => ((*s).clone(), Some((*s).clone()), false),
            None => {
                // The size as the shopping list showed it.
                let shown = self
                    .shopping(None, false)
                    .ok()
                    .and_then(|o| {
                        o.groups
                            .into_iter()
                            .flat_map(|g| g.lines)
                            .find(|l| l.key == a.key)
                    })
                    .and_then(|l| l.attr);
                let attr_text = shown.or_else(|| attr.map(String::from));
                (
                    Supply {
                        id: SupplyId::new(),
                        name: t.display(attr_text.as_deref()),
                        types: vec![t.id.clone()],
                        status: SupplyStatus::Have,
                        location: None,
                        room: None,
                        count: None,
                        attr: attr_text,
                    },
                    None,
                    true,
                )
            }
        };
        s.restock(qty, counted);
        if let Some(l) = clean(a.location) {
            s.location = Some(l.chars().take(MAX_NAME).collect());
        }
        if room.is_some() {
            s.room = room;
        }
        self.store.put(&s)?;
        let released = self.release_store_trips()?;
        let rooms = self.room_names()?;
        Ok(BoughtOut {
            supply: self.supply_out(&s, &rooms),
            created,
            before,
            released,
        })
    }

    /// "Used up" and "running low now?" after a task (D-176).
    fn use_supplies(&mut self, a: UseArgs) -> Result<(), ApiError> {
        for u in a.uses {
            let id: SupplyId = parse_id(&u.id, "supply")?;
            let mut s: Supply = self.store.fetch(&id.to_string())?;
            s.use_up(u.qty.clamp(1, 99));
            self.store.put(&s)?;
        }
        for id in a.low {
            let id: SupplyId = parse_id(&id, "supply")?;
            let mut s: Supply = self.store.fetch(&id.to_string())?;
            if s.status == SupplyStatus::Have {
                s.status = SupplyStatus::Low;
                self.store.put(&s)?;
            }
        }
        Ok(())
    }

    /// What may have been used, offered after "Done".
    pub(crate) fn use_offers(&self, t: &Task) -> Vec<UseOffer> {
        supplies::use_offers(&self.need_lines(t, true))
    }
}

fn place(location: Option<&str>, room: Option<&str>) -> Option<String> {
    match (location.filter(|l| !l.is_empty()), room) {
        (Some(l), Some(r)) if !l.to_lowercase().contains(&r.to_lowercase()) => {
            Some(format!("{r}, {l}"))
        }
        (Some(l), _) => Some(l.to_string()),
        (None, Some(r)) => Some(r.to_string()),
        (None, None) => None,
    }
}

fn types_out() -> TypesOut {
    TypesOut {
        types: vocabulary()
            .types()
            .iter()
            .map(|t| TypeOut {
                id: t.id.clone(),
                name: t.name.clone(),
                kind: t.kind,
                store: t.store,
                store_label: t.store.label(),
                common: t.common,
                attr_label: t.attribute.as_ref().map(|a| a.label.clone()),
                attr_key: t.attribute.as_ref().map(|a| a.key.clone()),
            })
            .collect(),
        stores: StoreType::ALL
            .iter()
            .map(|s| StoreOut {
                key: s.key(),
                label: s.label(),
            })
            .collect(),
    }
}
