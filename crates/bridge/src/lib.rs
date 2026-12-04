//! The Housewright bridge for Home Assistant (D-117).
//!
//! A headless Housewright device. It joins a household with the normal
//! pairing flow (code and safety number), keeps its own database and keys,
//! syncs with the household's server like any other device, and offers a
//! small JSON API on this computer (127.0.0.1 by default) for the Home
//! Assistant integration in `integrations/home-assistant/`.
//!
//! Every change goes through the core and the operation log, so it syncs
//! like a change made in the app. What leaves through the API is built
//! field by field in [`dto`]; nothing sensitive (D-41) is ever copied into
//! it: no serial numbers, custom fields, notes, costs, contacts, facts or
//! locations, and nothing about items marked sensitive.
//!
//! Licensed AGPL-3.0-only.

pub mod dto;
pub mod http;
pub mod matching;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use housewright_api::{Api, ApiError};
use housewright_core::blobs::DirBlobs;
use housewright_core::ids::*;
use housewright_core::model::*;
use housewright_core::schedule::{Schedule, TaskState, civil_date, valid_event_name};
use housewright_core::store::{Store, SystemClock, WallClock};
use housewright_crypto::roster::DeviceRole;
use housewright_sync::native::UreqTransport;
use jiff::Span;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

pub use dto::*;

/// What the bridge calls itself when it joins.
pub const DEFAULT_DEVICE_NAME: &str = "Home Assistant";

/// Readings sent with `throttle` are stored at most this often per meter
/// (D-121): Home Assistant sensors can change every few seconds, and every
/// stored reading is synced to every device for good.
pub const THROTTLE: Duration = Duration::from_secs(30 * 60);

/// The same event on the same item within this time is one event.
pub const EVENT_DEDUPE: Duration = Duration::from_secs(10 * 60);

/// Requests to the sync server give up after this long, so Home
/// Assistant is not kept waiting by an unreachable server.
pub const SYNC_TIMEOUT: Duration = Duration::from_secs(15);

/// How far back a completion may be dated from Home Assistant. An
/// automation may report something done a little late (a sensor that was
/// offline over a weekend); rewriting months of history from it may not.
pub const BACKDATE_LIMIT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

// Limits on what Home Assistant can write (security review BR-2). Every
// stored change syncs to every device in the household and is kept for
// good, so a misbehaving automation (or anyone holding the bridge's token)
// must not be able to fill everyone's phones. The numbers are far above
// what a normal home needs; docs/security-reviews/2026-11-29-fixes/
// ha-bridge.md explains each one.

/// At most one stored reading per meter this often, even without
/// `throttle`. No appliance finishes a cycle faster.
pub const READING_FLOOR: Duration = Duration::from_secs(5 * 60);

/// At most this many stored readings (events included) per meter in any
/// 24 hours. A sensor pushing with `throttle` stores at most 48; one
/// reporting hourly, 24.
pub const READINGS_PER_DAY: usize = 100;

/// At most this many meters (counters and event counters) on one thing.
/// The kinds in the library have one or two.
pub const METERS_PER_ITEM: usize = 16;

/// At most this many changes from Home Assistant per clock hour: marked
/// done, snoozed, readings and events stored, bought. Device imports have
/// their own budget.
pub const WRITES_PER_HOUR: u32 = 300;

/// At most this many devices added as things per day (UTC).
pub const IMPORTS_PER_DAY: u32 = 250;

const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 86_400_000;

/// Where the last refusal is kept (time and message), for the status.
const LIMIT_HIT_KEY: &str = "bridge_limit_hit";

/// The two budgets. Each is counted in a fixed window (the clock hour,
/// the UTC day) in the bridge's own database, which is not synced, so a
/// restart does not reset it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Budget {
    Writes,
    Imports,
}

impl Budget {
    fn key(self) -> &'static str {
        match self {
            Budget::Writes => "bridge_budget_writes",
            Budget::Imports => "bridge_budget_imports",
        }
    }

    fn window_ms(self) -> i64 {
        match self {
            Budget::Writes => HOUR_MS,
            Budget::Imports => DAY_MS,
        }
    }

    fn limit(self) -> u32 {
        match self {
            Budget::Writes => WRITES_PER_HOUR,
            Budget::Imports => IMPORTS_PER_DAY,
        }
    }

    fn refusal(self) -> String {
        match self {
            Budget::Writes => format!(
                "Home Assistant has sent {WRITES_PER_HOUR} changes this hour, the most the bridge accepts, so nothing more is recorded until the hour is over. An automation may be firing far too often."
            ),
            Budget::Imports => format!(
                "{IMPORTS_PER_DAY} devices have been added as things today, the most the bridge adds in a day. Add the rest tomorrow."
            ),
        }
    }
}

/// A refusal because a limit was reached (HTTP 429).
fn too_many(message: impl Into<String>) -> ApiError {
    ApiError {
        code: "too_many".into(),
        message: message.into(),
    }
}

fn not_found(what: &str) -> ApiError {
    ApiError {
        code: "not_found".into(),
        message: what.into(),
    }
}

fn not_paired() -> ApiError {
    ApiError {
        code: "not_paired".into(),
        message: "The bridge has not joined a household yet. Pair it from the Housewright app: Settings, Sync and devices, Add a device or person, Home Assistant.".into(),
    }
}

/// A headless household device.
pub struct Bridge {
    api: Api,
    /// The bundled kinds of things, loaded the first time an event needs
    /// them.
    library: Option<housewright_core::template::Library>,
}

impl Bridge {
    /// Open (or create) the bridge's database and files in `dir`, with a
    /// network transport for sync.
    pub fn open(dir: &Path) -> Result<Self, String> {
        Self::open_with_clock(dir, None)
    }

    /// As [`Bridge::open`], with a clock (tests). `None`: the system clock.
    pub fn open_with_clock(dir: &Path, clock: Option<Box<dyn WallClock>>) -> Result<Self, String> {
        // The database holds the household's keys (D-95).
        http::private_dir(dir)?;
        let path = dir.join("bridge.db");
        let store = match clock {
            Some(c) => Store::open_with_clock(path, c),
            None => Store::open(path),
        }
        .map_err(|e| e.to_string())?;
        let blobs = DirBlobs::open(dir.join("files")).map_err(|e| e.to_string())?;
        let mut api = Api::with_blobs(store, Box::new(blobs)).map_err(|e| e.to_string())?;
        api.set_transport(Box::new(UreqTransport::with_timeout(SYNC_TIMEOUT)));
        Ok(Self { api, library: None })
    }

    /// In memory (tests). `clock` defaults to the system clock.
    pub fn in_memory(clock: Option<Box<dyn WallClock>>) -> Result<Self, ApiError> {
        let store = Store::open_in_memory(clock.unwrap_or_else(|| Box::new(SystemClock)))?;
        let mut api = Api::new(store)?;
        api.set_transport(Box::new(UreqTransport::with_timeout(SYNC_TIMEOUT)));
        Ok(Self { api, library: None })
    }

    pub fn api(&mut self) -> &mut Api {
        &mut self.api
    }

    fn store(&self) -> &Store {
        self.api.store()
    }

    pub fn is_paired(&self) -> bool {
        self.store().meta("household_id").ok().flatten().is_some()
    }

    fn need_household(&self) -> Result<(), ApiError> {
        if self.is_paired() {
            Ok(())
        } else {
            Err(not_paired())
        }
    }

    fn me(&self) -> Result<Member, ApiError> {
        let id = self.store().author()?;
        Ok(self.store().fetch(&id.to_string())?)
    }

    /// Sync now if sync is set up. Errors land in the status.
    pub fn sync_quietly(&mut self) {
        if self.is_paired() {
            // This bridge sends reminders to other apps: say so before
            // syncing, so the app offers it as a sender (D-363).
            let _ = self.api.notify_advertise();
            self.api.sync_quietly();
            // Someone else's change to it may have arrived (and won): say
            // it again, at once.
            if self.api.notify_advertise().unwrap_or(false) {
                self.api.sync_quietly();
            }
        }
    }

    // -- limits (security review BR-2) -------------------------------------

    /// Remember a refusal, so the status can say what happened.
    fn limit_hit(&self, message: &str) {
        let now = self.store().now().as_millisecond();
        let _ = self
            .store()
            .set_meta(LIMIT_HIT_KEY, &format!("{now}|{message}"));
    }

    /// What is left of `b` in the current window.
    fn budget_left(&self, b: Budget) -> Result<u32, ApiError> {
        let window = self
            .store()
            .now()
            .as_millisecond()
            .div_euclid(b.window_ms());
        let used = self
            .store()
            .meta(b.key())?
            .and_then(|v| {
                let (w, n) = v.split_once(':')?;
                (w.parse::<i64>().ok()? == window).then(|| n.parse::<u32>().ok())?
            })
            .unwrap_or(0);
        Ok(b.limit().saturating_sub(used))
    }

    /// Refuse (429) when `b` is used up.
    fn need_budget(&self, b: Budget) -> Result<u32, ApiError> {
        match self.budget_left(b)? {
            0 => {
                let m = b.refusal();
                self.limit_hit(&m);
                Err(too_many(m))
            }
            n => Ok(n),
        }
    }

    /// Count `n` changes against `b`.
    fn spend(&self, b: Budget, n: u32) -> Result<(), ApiError> {
        if n == 0 {
            return Ok(());
        }
        let window = self
            .store()
            .now()
            .as_millisecond()
            .div_euclid(b.window_ms());
        let used = b.limit() - self.budget_left(b)?.min(b.limit());
        self.store()
            .set_meta(b.key(), &format!("{window}:{}", used.saturating_add(n)))?;
        Ok(())
    }

    /// Whether a reading (or event) may be stored on `meter` now: at most
    /// one every [`READING_FLOOR`] and [`READINGS_PER_DAY`] in 24 hours.
    fn meter_room(&self, meter: &Meter, label: &str) -> Result<(), ApiError> {
        let now = self.store().now().as_millisecond();
        let readings = self.store().readings(meter.id)?;
        let day = readings
            .iter()
            .filter(|r| now - r.at.as_millisecond() < DAY_MS)
            .count();
        if day >= READINGS_PER_DAY {
            let m = format!(
                "{label} already has {READINGS_PER_DAY} readings from the last 24 hours, the most the bridge keeps, so this one was not recorded. An automation may be sending it far too often."
            );
            self.limit_hit(&m);
            return Err(too_many(m));
        }
        let floor = READING_FLOOR.as_millis() as i64;
        if readings.iter().any(|r| {
            let age = now - r.at.as_millisecond();
            (0..floor).contains(&age)
        }) {
            return Err(too_many(format!(
                "{label} got a reading less than {} minutes ago. Send at most one every {} minutes.",
                floor / 60_000,
                floor / 60_000
            )));
        }
        Ok(())
    }

    /// The events tasks on `item` follow, and those its kind's tasks follow
    /// (so an event still counts after its suggested task was removed).
    fn followed_events(&mut self, item: &Item) -> Result<Vec<String>, ApiError> {
        let mut out: Vec<String> = Vec::new();
        for t in self.store().list_by::<Task>("item", &item.id.to_string())? {
            if let Schedule::Triggered { event } = t.schedule {
                out.push(event);
            }
        }
        if let Some(id) = item.template.as_deref() {
            if self.library.is_none() {
                self.library = Some(housewright_api::bundled_library()?);
            }
            if let Some(t) = self.library.as_ref().and_then(|l| l.resolve(id).ok()) {
                for k in t.tasks {
                    if let Schedule::Triggered { event } = k.schedule {
                        out.push(event);
                    }
                }
            }
        }
        Ok(out)
    }

    // -- reading ----------------------------------------------------------

    pub fn status(&mut self) -> Result<StatusOut, ApiError> {
        let mut warnings = Vec::new();
        let sync: Value = self.api.call("sync_status", Value::Null)?;
        if !self.is_paired() {
            return Ok(StatusOut {
                service: "housewright-bridge".into(),
                version: env!("CARGO_PKG_VERSION").into(),
                paired: false,
                household: None,
                member: None,
                sync: SyncOut::from_status(&sync),
                warnings,
            });
        }
        let me = self.me()?;
        if me.kind != MemberKind::HomeAssistant {
            warnings.push(
                "This bridge joined as a person, not as Home Assistant, so the app will not label its changes \"via Home Assistant\". Remove it in the app and pair again choosing Home Assistant.".to_string(),
            );
        }
        if me.role == Role::Owner {
            warnings.push(
                "This bridge acts as an owner. It should be a member: remove it in the app and pair again choosing Home Assistant.".to_string(),
            );
        }
        if let Some(w) = sync["warnings"].as_array() {
            warnings.extend(w.iter().filter_map(|x| x.as_str().map(String::from)));
        }
        // A limit reached in the last 24 hours (security review BR-2).
        if let Some((at, m)) = self
            .store()
            .meta(LIMIT_HIT_KEY)?
            .as_deref()
            .and_then(|v| v.split_once('|'))
            .and_then(|(at, m)| Some((at.parse::<i64>().ok()?, m.to_string())))
            && self.store().now().as_millisecond() - at < DAY_MS
        {
            let when = jiff::Timestamp::from_millisecond(at)
                .map(|t| t.strftime("%Y-%m-%d %H:%M UTC").to_string())
                .unwrap_or_default();
            warnings.push(format!(
                "Some changes from Home Assistant were refused ({when}): {m}"
            ));
        }
        Ok(StatusOut {
            service: "housewright-bridge".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            paired: true,
            household: Some(self.store().household()?.name),
            member: Some(MemberOut::of(&me)),
            sync: SyncOut::from_status(&sync),
            warnings,
        })
    }

    pub fn members(&self) -> Result<Vec<MemberOut>, ApiError> {
        self.need_household()?;
        let mut v: Vec<MemberOut> = self
            .store()
            .list::<Member>()?
            .iter()
            .map(MemberOut::of)
            .collect();
        v.sort_by_key(|m| m.name.to_lowercase());
        Ok(v)
    }

    fn view(&self) -> Result<View, ApiError> {
        let store = self.store();
        let items: BTreeMap<ItemId, Item> = store
            .list::<Item>()?
            .into_iter()
            .map(|i| (i.id, i))
            .collect();
        let rooms = store
            .list::<Room>()?
            .into_iter()
            .map(|r| (r.id, r.name))
            .collect();
        let members = store
            .list::<Member>()?
            .into_iter()
            .map(|m| (m.id, m.name))
            .collect();
        let tz = match store.list::<Property>()?.into_iter().next() {
            Some(p) => TimeZone::get(&p.time_zone)?,
            None => TimeZone::UTC,
        };
        Ok(View {
            items,
            rooms,
            members,
            today: civil_date(store.now(), &tz),
        })
    }

    /// Whether a task may be shown: not on an item marked sensitive.
    fn shown(v: &View, t: &Task) -> bool {
        t.item
            .and_then(|i| v.items.get(&i))
            .is_none_or(|i| i.sensitivity == Sensitivity::Normal)
    }

    fn task_out(&self, v: &View, t: &Task) -> Result<TaskOut, ApiError> {
        let s = self.store().task_status(t, self.store().now())?;
        let item = t.item.and_then(|i| v.items.get(&i));
        let room = t.room.or(item.and_then(|i| i.room));
        let w = s.eval.window;
        Ok(TaskOut {
            id: t.id.to_string(),
            title: t.title.clone(),
            state: state_key(s.eval.state).into(),
            state_label: s.eval.state.label().into(),
            active: t.active,
            due: w.map(|w| w.due),
            earliest: w.map(|w| w.earliest),
            overdue_after: w.map(|w| w.overdue_after),
            days_until: w.map(|w| days_between(v.today, w.due)),
            last_done: s.eval.last_done,
            item_id: item.map(|i| i.id.to_string()),
            item_name: item.map(|i| i.name.clone()),
            room_name: room.and_then(|r| v.rooms.get(&r).cloned()),
            owner_id: t.owner.to_string(),
            owner_name: v
                .members
                .get(&t.owner)
                .cloned()
                .unwrap_or_else(|| "someone".into()),
            priority: serde_json::to_value(t.priority)
                .ok()
                .and_then(|p| p.as_str().map(String::from))
                .unwrap_or_default(),
            priority_label: t.priority.label().into(),
            schedule_text: t.schedule.describe(),
            minutes: t.minutes,
            meter: match &t.schedule {
                Schedule::Usage { meter, .. } => Some(meter.clone()),
                _ => None,
            },
            usage_used: s.eval.usage.map(|u| u.used),
            usage_threshold: s.eval.usage.map(|u| u.threshold),
            event: match &t.schedule {
                Schedule::Triggered { event } => Some(event.clone()),
                _ => None,
            },
        })
    }

    /// Switched-on tasks, most urgent first.
    pub fn tasks(&self) -> Result<Vec<TaskOut>, ApiError> {
        self.need_household()?;
        let v = self.view()?;
        let me = self.store().author()?;
        let mut out = Vec::new();
        for (t, _) in self.store().ranked_tasks(me, self.store().now(), false)? {
            if Self::shown(&v, &t) {
                out.push(self.task_out(&v, &t)?);
            }
        }
        Ok(out)
    }

    pub fn items(&self) -> Result<Vec<ItemOut>, ApiError> {
        self.need_household()?;
        let v = self.view()?;
        let tasks: Vec<Task> = self.store().list()?;
        let mut out = Vec::new();
        for i in v.items.values() {
            if i.sensitivity != Sensitivity::Normal {
                continue;
            }
            let mut meters = Vec::new();
            let mut events = Vec::new();
            for m in self.store().list_by::<Meter>("item", &i.id.to_string())? {
                let last = self
                    .store()
                    .readings(m.id)?
                    .into_iter()
                    .max_by_key(|r| r.at);
                let is_event = tasks.iter().any(|t| {
                    t.item == Some(i.id)
                        && matches!(&t.schedule, Schedule::Triggered { event } if *event == m.key)
                });
                if is_event {
                    continue;
                }
                meters.push(MeterOut {
                    key: m.key,
                    name: m.name,
                    unit: m.unit,
                    last_value: last.as_ref().map(|r| r.value),
                    last_at: last.map(|r| r.at),
                });
            }
            for t in tasks.iter().filter(|t| t.item == Some(i.id)) {
                if let Schedule::Triggered { event } = &t.schedule
                    && !events.contains(event)
                {
                    events.push(event.clone());
                }
            }
            out.push(ItemOut {
                id: i.id.to_string(),
                name: i.name.clone(),
                category: i.category.clone(),
                room_name: i.room.and_then(|r| v.rooms.get(&r).cloned()),
                make: i.make.clone(),
                model: i.model.clone(),
                template: i.template.clone(),
                meters,
                events,
            });
        }
        out.sort_by_key(|i| i.name.to_lowercase());
        Ok(out)
    }

    pub fn snapshot(&mut self) -> Result<SnapshotOut, ApiError> {
        let status = self.status()?;
        if !status.paired {
            return Err(not_paired());
        }
        Ok(SnapshotOut {
            status,
            tasks: self.tasks()?,
            items: self.items()?,
            members: self.members()?,
            shopping: self.shopping()?,
        })
    }

    /// Missing tools and supplies for tasks coming due (D-177). Running
    /// low lines are left out: Home Assistant's list is for what is
    /// missing.
    pub fn shopping(&mut self) -> Result<ShoppingOut, ApiError> {
        self.need_household()?;
        let v = self
            .api
            .call("shopping_list", json!({"for_bridge": true}))?;
        let mut items = Vec::new();
        for g in v["groups"].as_array().into_iter().flatten() {
            for l in g["lines"].as_array().into_iter().flatten() {
                if l["status"] != "buy" {
                    continue;
                }
                let name = l["name"].as_str().unwrap_or_default().to_string();
                let qty = l["qty"].as_u64().unwrap_or(1) as u32;
                items.push(ShoppingItemOut {
                    key: l["key"].as_str().unwrap_or_default().to_string(),
                    text: if qty > 1 {
                        format!("{name} \u{d7}{qty}")
                    } else {
                        name.clone()
                    },
                    name,
                    qty,
                    store: g["store"].as_str().unwrap_or_default().to_string(),
                    store_label: g["label"].as_str().unwrap_or_default().to_string(),
                });
            }
        }
        Ok(ShoppingOut {
            days: v["days"].as_u64().unwrap_or(21) as u32,
            items,
        })
    }

    /// Mark a shopping item bought (from Home Assistant's list).
    pub fn bought(&mut self, a: BoughtIn) -> Result<BoughtOut, ApiError> {
        self.need_household()?;
        let key = a.key.trim().to_string();
        if key.is_empty() || key.len() > 200 {
            return Err(ApiError::invalid("say which item".to_string()));
        }
        let mut args = json!({"key": key});
        if let Some(q) = a.qty {
            args["qty"] = json!(q);
        }
        self.need_budget(Budget::Writes)?;
        let out = self.api.call("shopping_bought", args)?;
        self.spend(Budget::Writes, 1)?;
        Ok(BoughtOut {
            key,
            name: out["supply"]["name"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            released: out["released"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str().map(String::from))
                .collect(),
        })
    }

    // -- finding things by id or name --------------------------------------

    fn find_task(&self, v: &View, r: &str) -> Result<Task, ApiError> {
        let r = r.trim();
        let tasks: Vec<Task> = self.store().list()?;
        let shown: Vec<Task> = tasks.into_iter().filter(|t| Self::shown(v, t)).collect();
        if let Some(t) = shown.iter().find(|t| t.id.to_string() == r) {
            return Ok(t.clone());
        }
        let by_name: Vec<&Task> = shown
            .iter()
            .filter(|t| t.title.eq_ignore_ascii_case(r))
            .collect();
        // Several with one name (two smoke alarms): prefer switched-on ones.
        let active: Vec<&&Task> = by_name.iter().filter(|t| t.active).collect();
        match (by_name.len(), active.len()) {
            (1, _) => Ok(by_name[0].clone()),
            (_, 1) => Ok((*active[0]).clone()),
            (0, _) => Err(not_found(&format!("No task called '{r}'."))),
            (n, _) => Err(ApiError::invalid(format!(
                "{n} tasks are called '{r}'. Use the task's id instead."
            ))),
        }
    }

    fn find_item(&self, v: &View, r: &str) -> Result<Item, ApiError> {
        let r = r.trim();
        let shown: Vec<&Item> = v
            .items
            .values()
            .filter(|i| i.sensitivity == Sensitivity::Normal)
            .collect();
        if let Some(i) = shown.iter().find(|i| i.id.to_string() == r) {
            return Ok((*i).clone());
        }
        let by_name: Vec<&&Item> = shown
            .iter()
            .filter(|i| i.name.eq_ignore_ascii_case(r))
            .collect();
        match by_name.len() {
            1 => Ok((*by_name[0]).clone()),
            0 => Err(not_found(&format!("No thing called '{r}'."))),
            n => Err(ApiError::invalid(format!(
                "{n} things are called '{r}'. Use the thing's id instead."
            ))),
        }
    }

    fn find_member(&self, r: &str) -> Result<Member, ApiError> {
        let r = r.trim();
        let all: Vec<Member> = self.store().list()?;
        if let Some(m) = all.iter().find(|m| m.id.to_string() == r) {
            return Ok(m.clone());
        }
        let by_name: Vec<&Member> = all
            .iter()
            .filter(|m| m.name.eq_ignore_ascii_case(r))
            .collect();
        match by_name.len() {
            1 => Ok(by_name[0].clone()),
            0 => Err(not_found(&format!(
                "No one in the household is called '{r}'."
            ))),
            n => Err(ApiError::invalid(format!(
                "{n} people are called '{r}'. Use their id instead."
            ))),
        }
    }

    // -- changes ----------------------------------------------------------

    /// Mark a task done. `member` is who did it (default: nobody named,
    /// shown as "Home Assistant").
    pub fn complete(&mut self, a: CompleteIn) -> Result<TaskOut, ApiError> {
        self.need_household()?;
        let v = self.view()?;
        let t = self.find_task(&v, &a.task)?;
        let done_by = match a.member.as_deref().filter(|m| !m.trim().is_empty()) {
            Some(m) => Some(self.find_member(m)?.id),
            None => None,
        };
        let now = self.store().now();
        let at = match a.at {
            Some(at) if at > now => {
                return Err(ApiError::invalid("That time is in the future."));
            }
            Some(at)
                if now.as_millisecond() - at.as_millisecond()
                    > BACKDATE_LIMIT.as_millis() as i64 =>
            {
                return Err(ApiError::invalid(
                    "That time is more than a week ago. Record older work in the Housewright app.",
                ));
            }
            other => other,
        };
        self.need_budget(Budget::Writes)?;
        self.api
            .store_mut()
            .complete_task_for(t.id, at, None, done_by)?;
        self.spend(Budget::Writes, 1)?;
        let t: Task = self.store().fetch(&t.id.to_string())?;
        self.task_out(&v, &t)
    }

    /// Snooze (reschedule) to a date: `until`, or `days` from today
    /// (default 1).
    pub fn snooze(&mut self, a: SnoozeIn) -> Result<TaskOut, ApiError> {
        self.need_household()?;
        let v = self.view()?;
        let t = self.find_task(&v, &a.task)?;
        let until = match (a.until, a.days) {
            (Some(d), _) => d,
            (None, d) => v
                .today
                .checked_add(Span::new().days(i64::from(d.unwrap_or(1).clamp(1, 366))))
                .map_err(|e| ApiError::invalid(e.to_string()))?,
        };
        if until <= v.today {
            return Err(ApiError::invalid("Snooze to a day after today."));
        }
        if days_between(v.today, until) > 366 {
            return Err(ApiError::invalid("Snooze for at most a year."));
        }
        self.need_budget(Budget::Writes)?;
        self.api.call(
            "snooze",
            json!({"id": t.id.to_string(), "until": until.to_string()}),
        )?;
        self.spend(Budget::Writes, 1)?;
        self.task_out(&v, &t)
    }

    /// A meter reading (runtime hours, loads). With `delta`, the value is
    /// added to the last reading. A value lower than the last one is taken
    /// as a counter that started again from zero (D-121).
    pub fn reading(&mut self, a: ReadingIn) -> Result<ReadingOut, ApiError> {
        self.need_household()?;
        if !a.value.is_finite() || a.value < 0.0 {
            return Err(ApiError::invalid("A reading is a number, zero or more."));
        }
        let v = self.view()?;
        let item = self.find_item(&v, &a.item)?;
        let meters: Vec<Meter> = self.store().list_by("item", &item.id.to_string())?;
        let key = a.meter.trim();
        let meter = meters
            .iter()
            .find(|m| m.key == key || m.name.eq_ignore_ascii_case(key))
            .cloned()
            .ok_or_else(|| {
                let keys: Vec<&str> = meters.iter().map(|m| m.key.as_str()).collect();
                not_found(&if keys.is_empty() {
                    format!("{} has no meters.", item.name)
                } else {
                    format!(
                        "{} has no meter '{key}'. Its meters: {}.",
                        item.name,
                        keys.join(", ")
                    )
                })
            })?;
        let now = self.store().now();
        let last = self
            .store()
            .readings(meter.id)?
            .into_iter()
            .max_by_key(|r| r.at);
        let value = match (&last, a.delta) {
            (Some(l), true) => l.value + a.value,
            (None, true) => a.value,
            (Some(l), false) if a.value < l.value => l.value + a.value,
            _ => a.value,
        };
        let skip = |reason: &str| ReadingOut {
            stored: false,
            reason: Some(reason.into()),
            meter: meter.key.clone(),
            value: last.as_ref().map(|l| l.value).unwrap_or(value),
            tasks: vec![],
        };
        if a.throttle
            && let Some(l) = &last
        {
            if l.value == value {
                return Ok(skip("unchanged"));
            }
            let age = now.as_millisecond() - l.at.as_millisecond();
            if age >= 0 && (age as u128) < THROTTLE.as_millis() {
                return Ok(skip("too soon"));
            }
        }
        let label = format!("The meter '{}' on {}", meter.name, item.name);
        self.meter_room(&meter, &label)?;
        self.need_budget(Budget::Writes)?;
        self.api.store_mut().record_reading(meter.id, value, None)?;
        self.spend(Budget::Writes, 1)?;
        let tasks = self.item_tasks(
            &v,
            item.id,
            |s| matches!(s, Schedule::Usage { meter: m, .. } if *m == meter.key),
        )?;
        Ok(ReadingOut {
            stored: true,
            reason: None,
            meter: meter.key,
            value,
            tasks,
        })
    }

    fn item_tasks(
        &self,
        v: &View,
        item: ItemId,
        f: impl Fn(&Schedule) -> bool,
    ) -> Result<Vec<TaskOut>, ApiError> {
        let mut out = Vec::new();
        for t in self.store().list_by::<Task>("item", &item.to_string())? {
            if t.active && f(&t.schedule) {
                out.push(self.task_out(v, &t)?);
            }
        }
        Ok(out)
    }

    /// Something happened to an item ("leak", "battery_low"). Tasks on it
    /// triggered by that event become due; one that was only suggested is
    /// switched on (D-119).
    pub fn event(&mut self, a: EventIn) -> Result<EventOut, ApiError> {
        self.need_household()?;
        let event = a.event.trim().to_lowercase().replace([' ', '-'], "_");
        if !valid_event_name(&event) {
            return Err(ApiError::invalid(
                "An event name is lowercase letters, digits and underscores, like leak or battery_low.",
            ));
        }
        let v = self.view()?;
        let item = self.find_item(&v, &a.item)?;
        // Only events a task on the thing (or its kind) follows: each new
        // name would otherwise make a meter that syncs everywhere for good.
        if !self.followed_events(&item)?.contains(&event) {
            return Err(ApiError::invalid(format!(
                "No task on {} follows a {} alert, so nothing was recorded. Add a task that follows it in the Housewright app first.",
                item.name,
                event.replace('_', " ")
            )));
        }
        let meters: Vec<Meter> = self.store().list_by("item", &item.id.to_string())?;
        let count = meters.len();
        let found = meters.into_iter().find(|m| m.key == event);
        let now = self.store().now();
        let recent_on = |b: &Self, m: &Meter| -> Result<bool, ApiError> {
            Ok(b.store().readings(m.id)?.iter().any(|l| {
                let age = now.as_millisecond() - l.at.as_millisecond();
                age >= 0 && (age as u128) < EVENT_DEDUPE.as_millis()
            }))
        };
        // A repeat within the dedupe time changes nothing and is answered
        // as before; anything else counts against the limits.
        let repeat = match &found {
            Some(m) => recent_on(self, m)?,
            None => false,
        };
        if !repeat {
            if found.is_none() && count >= METERS_PER_ITEM {
                return Err(ApiError::invalid(format!(
                    "{} already has {METERS_PER_ITEM} meters and alerts, the most the bridge adds to one thing.",
                    item.name
                )));
            }
            if let Some(m) = &found {
                self.meter_room(
                    m,
                    &format!("The {} alerts on {}", event.replace('_', " "), item.name),
                )?;
            }
            self.need_budget(Budget::Writes)?;
        }
        let meter = match found {
            Some(m) => m,
            None => {
                let m = Meter {
                    id: MeterId::new(),
                    item: Some(item.id),
                    key: event.clone(),
                    name: format!("{} alerts", sentence(&event.replace('_', " "))),
                    unit: "alerts".into(),
                };
                self.api.store_mut().put(&m)?;
                m
            }
        };
        let now = self.store().now();
        let last = self
            .store()
            .readings(meter.id)?
            .into_iter()
            .max_by_key(|r| r.at);
        let recent = last.as_ref().is_some_and(|l| {
            let age = now.as_millisecond() - l.at.as_millisecond();
            age >= 0 && (age as u128) < EVENT_DEDUPE.as_millis()
        });
        let mut switched_on = Vec::new();
        if !recent {
            let n = last.map(|l| l.value).unwrap_or(0.0) + 1.0;
            self.api.store_mut().record_reading(meter.id, n, None)?;
            self.spend(Budget::Writes, 1)?;
        }
        let mine: Vec<Task> = self
            .store()
            .list_by::<Task>("item", &item.id.to_string())?
            .into_iter()
            .filter(|t| matches!(&t.schedule, Schedule::Triggered { event: e } if *e == event))
            .collect();
        if !mine.iter().any(|t| t.active) {
            for mut t in mine.into_iter().filter(|t| !t.paused && !t.not_applicable) {
                t.active = true;
                self.api.store_mut().put(&t)?;
                switched_on.push(t.id.to_string());
            }
        }
        let tasks = self.item_tasks(
            &v,
            item.id,
            |s| matches!(s, Schedule::Triggered { event: e } if *e == event),
        )?;
        let message = match (recent, tasks.is_empty()) {
            (true, _) => "Already reported in the last few minutes.".to_string(),
            (false, true) => format!(
                "Recorded. No task on {} is set to follow a {} alert.",
                item.name,
                event.replace('_', " ")
            ),
            (false, false) => "Recorded.".to_string(),
        };
        Ok(EventOut {
            recorded: !recent,
            event,
            message,
            switched_on,
            tasks,
        })
    }

    // -- devices from Home Assistant ---------------------------------------

    fn template_names(&mut self) -> Result<Vec<(String, String)>, ApiError> {
        let t = self.api.call("templates", Value::Null)?;
        Ok(t.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|t| {
                        Some((
                            t["id"].as_str()?.to_string(),
                            t["name"].as_str()?.to_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// The thing a device is already recorded as. Only things the API may
    /// show count: matching a sensitive one would tell Home Assistant it
    /// exists, and its id (D-41). A device named like one is added as a
    /// new, ordinary thing instead.
    fn existing(&self, v: &View, d: &DeviceIn) -> Option<String> {
        v.items
            .values()
            .find(|i| {
                i.sensitivity == Sensitivity::Normal
                    && i.name.eq_ignore_ascii_case(d.name.trim())
                    && i.make.as_deref().unwrap_or("") == d.manufacturer.as_deref().unwrap_or("")
                    && i.model.as_deref().unwrap_or("") == d.model.as_deref().unwrap_or("")
            })
            .map(|i| i.id.to_string())
    }

    /// Which kind of thing each device looks like, and whether it is
    /// already recorded.
    pub fn match_devices(&mut self, devices: Vec<DeviceIn>) -> Result<Vec<DeviceMatch>, ApiError> {
        self.need_household()?;
        let names = self.template_names()?;
        let v = self.view()?;
        Ok(devices
            .into_iter()
            .map(|d| {
                let template = matching::match_template(&d, &names);
                DeviceMatch {
                    template_name: template
                        .as_ref()
                        .and_then(|t| names.iter().find(|(id, _)| id == t))
                        .map(|(_, n)| n.clone()),
                    existing_item: self.existing(&v, &d),
                    template,
                    id: d.id,
                    name: d.name,
                }
            })
            .collect())
    }

    /// Add devices as things, each with its kind's tasks as suggestions
    /// (switched off; D-120).
    pub fn import_devices(&mut self, devices: Vec<DeviceIn>) -> Result<ImportOut, ApiError> {
        self.need_household()?;
        if devices.len() > 200 {
            return Err(ApiError::invalid("Import at most 200 devices at a time."));
        }
        let mut left = self.need_budget(Budget::Imports)?;
        let names = self.template_names()?;
        let mut out = ImportOut::default();
        for d in devices {
            let v = self.view()?;
            if d.name.trim().is_empty() {
                out.skipped.push(Skipped {
                    id: d.id,
                    reason: "no name".into(),
                });
                continue;
            }
            if self.existing(&v, &d).is_some() {
                out.skipped.push(Skipped {
                    id: d.id,
                    reason: "already recorded".into(),
                });
                continue;
            }
            let template = d
                .template
                .clone()
                .filter(|t| names.iter().any(|(id, _)| id == t))
                .or_else(|| matching::match_template(&d, &names));
            let Some(template) = template else {
                out.skipped.push(Skipped {
                    id: d.id,
                    reason: "no matching kind of thing".into(),
                });
                continue;
            };
            if left == 0 {
                out.skipped.push(Skipped {
                    id: d.id,
                    reason: format!(
                        "{IMPORTS_PER_DAY} devices were added today, the most in a day; add it tomorrow"
                    ),
                });
                continue;
            }
            let added = self.api.call(
                "add_from_template",
                json!({
                    "template": template,
                    "name": d.name.trim(),
                    "make": d.manufacturer,
                    "model": d.model,
                    "new_room": d.area,
                    "values": {},
                }),
            )?;
            out.added.push(Imported {
                id: d.id,
                item_id: added["item_id"].as_str().unwrap_or_default().to_string(),
                name: d.name.trim().to_string(),
                template,
                suggested_tasks: added["tasks"].as_array().map_or(0, |a| a.len()),
            });
            self.spend(Budget::Imports, 1)?;
            left -= 1;
        }
        if out
            .skipped
            .iter()
            .any(|s| s.reason.contains("most in a day"))
        {
            self.limit_hit(&Budget::Imports.refusal());
        }
        Ok(out)
    }

    // -- pairing ----------------------------------------------------------

    /// Start joining with the code the app shows.
    pub fn pair_start(&mut self, a: PairIn) -> Result<Value, ApiError> {
        let name = a
            .device_name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .unwrap_or(DEFAULT_DEVICE_NAME)
            .to_string();
        let s = self.api.call(
            "sync_join",
            json!({"server": a.server.unwrap_or_default(), "code": a.code, "device_name": name}),
        )?;
        let role = self.api.sync_client().and_then(|c| c.join_offer_role());
        if matches!(role, Some(DeviceRole::Owner) | Some(DeviceRole::Recovery)) {
            let _ = self
                .api
                .call("sync_join_confirm", json!({"matches": false}));
            return Err(ApiError::invalid(
                "That code adds another device of the household's owner, which would give Home Assistant an owner's powers. In the app, choose Add a device or person, then Home Assistant, and use that code.",
            ));
        }
        Ok(s)
    }

    pub fn pair_poll(&mut self) -> Result<Value, ApiError> {
        let v = self.api.call("sync_join_poll", Value::Null)?;
        if v["state"] == "done" {
            // Joined: say at once that this bridge can send (D-363).
            self.sync_quietly();
        }
        Ok(v)
    }

    pub fn pair_confirm(&mut self, matches: bool) -> Result<Value, ApiError> {
        self.api
            .call("sync_join_confirm", json!({"matches": matches}))
    }

    // -- a demo household --------------------------------------------------

    /// A sample household with no sync, for trying the integration and for
    /// tests (`housewright-bridge demo`). Includes sensitive things the API
    /// must never show.
    pub fn seed_demo(&mut self) -> Result<(), ApiError> {
        if self.is_paired() {
            return Err(ApiError::invalid("This bridge already has a household."));
        }
        let api = &mut self.api;
        api.call(
            "init",
            json!({"property_name": "Demo house", "your_name": "Ana", "household_name": "Demo household", "time_zone": "America/New_York"}),
        )?;
        for (t, room) in [
            ("washing-machine", "Laundry"),
            ("smoke-alarm", "Hallway"),
            ("water-heater", "Basement"),
            ("hvac-air-filter", "Basement"),
        ] {
            let values = match t {
                "smoke-alarm" => json!({"power": "battery"}),
                // A filter size, so the shopping list has an exact line.
                "hvac-air-filter" => json!({"filter_size": "16x25x1"}),
                _ => json!({}),
            };
            api.call(
                "add_from_template",
                json!({"template": t, "new_room": room, "values": values}),
            )?;
        }
        let ana = api.store().author()?;
        let store = api.store_mut();
        let property = store.list::<Property>()?.remove(0);
        let ben = Member {
            id: MemberId::new(),
            name: "Ben".into(),
            role: Role::Member,
            kind: MemberKind::Person,
            contact: Some(Flagged::sensitive("ben-SECRET-CONTACT@example.com".into())),
            reminders: None,
            helper: false,
            can_send: Vec::new(),
        };
        store.put(&ben)?;
        // Things the API must never show (D-41).
        let safe = Item {
            id: ItemId::new(),
            property: property.id,
            room: None,
            parent: None,
            name: "SECRET-SAFE-NAME".into(),
            category: None,
            make: None,
            model: None,
            serial: Some(Flagged::sensitive("SECRET-SERIAL-123".into())),
            purchased: None,
            installed: None,
            warranty: None,
            location_note: Some(Flagged::sensitive("SECRET-LOCATION-behind-mirror".into())),
            template: None,
            extra_fields: vec![],
            custom: Default::default(),
            sensitivity: Sensitivity::Sensitive,
            price: Default::default(),
            value: Default::default(),
            family: None,
            insure: None,
        };
        store.put(&safe)?;
        store.put(&Task {
            rotation: Vec::new(),
            id: TaskId::new(),
            property: property.id,
            item: Some(safe.id),
            room: None,
            title: "SECRET-SAFE-TASK".into(),
            owner: ana,
            priority: housewright_core::priority::PriorityClass::Cosmetic,
            schedule: Schedule::Floating {
                every: "1 month".parse().map_err(ApiError::invalid)?,
            },
            window: None,
            start: civil_date(store.now(), &TimeZone::get(&property.time_zone)?),
            steps: vec![],
            why: None,
            minutes: None,
            completion_fields: vec![],
            template: None,
            active: true,
            paused: false,
            not_applicable: false,
            guidance: None,
            contractor: None,
            cost_category: None,
            unit: None,
        })?;
        store.put(&Fact {
            pin: None,
            id: FactId::new(),
            property: property.id,
            category: "codes".into(),
            label: "Alarm code".into(),
            value: "SECRET-CODE-4321".into(),
            sensitivity: Sensitivity::Sensitive,
            key: None,
            room: None,
        })?;
        let mut items: Vec<Item> = store.list()?;
        for i in items
            .iter_mut()
            .filter(|i| i.template.as_deref() == Some("washing-machine"))
        {
            i.serial = Some(Flagged::sensitive("SECRET-WASHER-SERIAL".into()));
            store.put(i)?;
        }
        // Everything switched on except the triggered tasks, which stay
        // suggestions until their event arrives (D-119).
        for mut t in store.list::<Task>()? {
            if !matches!(t.schedule, Schedule::Triggered { .. }) {
                t.active = true;
                store.put(&t)?;
            }
        }
        // From here on, the bridge acts as Home Assistant.
        let ha = Member {
            id: MemberId::new(),
            name: "Home Assistant".into(),
            role: Role::Member,
            kind: MemberKind::HomeAssistant,
            contact: None,
            reminders: None,
            helper: false,
            can_send: Vec::new(),
        };
        store.put(&ha)?;
        store.set_author(ha.id)?;
        Ok(())
    }
}

struct View {
    items: BTreeMap<ItemId, Item>,
    rooms: BTreeMap<RoomId, String>,
    members: BTreeMap<MemberId, String>,
    today: Date,
}

/// The states Home Assistant sees.
pub fn state_key(s: TaskState) -> &'static str {
    match s {
        TaskState::Scheduled | TaskState::Completed => "ok",
        TaskState::DueSoon => "due_soon",
        TaskState::Due => "due",
        TaskState::Overdue => "overdue",
        TaskState::Snoozed => "snoozed",
        TaskState::Paused | TaskState::NotApplicable => "paused",
    }
}

/// All the states, for Home Assistant's enum sensor.
pub const STATES: &[&str] = &["ok", "due_soon", "due", "overdue", "snoozed", "paused"];

fn days_between(a: Date, b: Date) -> i64 {
    a.until(b).map(|s| i64::from(s.get_days())).unwrap_or(0)
}

fn sentence(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}
