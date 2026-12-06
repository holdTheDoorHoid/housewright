//! One command surface over `housewright-core`, shared by every front end.
//!
//! The Tauri app (Android, desktop) and the WebAssembly build (web page) both
//! call [`Api::call`] with a command name and JSON arguments and get JSON back.
//! That keeps the TypeScript side to a single, typed list of commands
//! (`app/src/lib/api/types.ts`) whichever backend is running, and means the
//! Android notification receiver records a completion through exactly the same
//! code as the "Done" button.
//!
//! Licensed AGPL-3.0-only.

mod alerts;
mod binder;
mod calendar;
mod contractors;
mod deep;
mod dto;
mod history;
mod home_details;
mod hosting;
mod insurance;
mod intensity;
mod inventory;
mod landlord;
mod learn;
pub mod library;
pub mod notify;
mod plan;
mod recalls;
mod records;
pub mod supplies;
mod sync;
mod templates;

use std::collections::BTreeMap;

use housewright_core::audit::audit_log;
use housewright_core::export;
use housewright_core::fields::{CustomValue, FieldType, FieldValue};
use housewright_core::ids::*;
use housewright_core::model::*;
use housewright_core::priority::{self, START_SMALL_DEFAULT, TaskStatus};
use housewright_core::profile::{Profile, starting_count};
use housewright_core::reminders::{self, PlanInput, ReminderPrefs, ReminderText};
use housewright_core::schedule::{Climate, Interval, Schedule, TaskState};
use housewright_core::store::Store;
use housewright_core::template::Library;
use jiff::civil::{Date, Weekday};
use jiff::{Span, Timestamp};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

pub use dto::*;
pub use hosting::{DISCLOSURES, EXTRAS_DISCLOSURE_VERSION, HOSTING_COMMANDS};
pub use notify::PlanFor;
pub use records::{DOWNLOAD_COMMANDS, UPLOAD_COMMANDS};
pub use sync::{
    MovedCopyOut, SYNC_COMMANDS, SyncStatusOut, device_key_file, device_key_from_native,
};

use housewright_core::blobs::{BlobStore, MemoryBlobs};
use housewright_media::ocr::Ocr;

/// Builds the OCR engine the first time label reading is used.
pub type OcrLoader = Box<dyn Fn() -> Result<Ocr, housewright_media::MediaError> + Send>;

/// Every command [`Api::call`] understands. The TypeScript client keeps the
/// same list; a test on each side checks it.
pub const COMMANDS: &[&str] = &[
    "status",
    "init",
    "today",
    "mark_seen",
    "task",
    "complete",
    "annotate",
    "void_completion",
    "snooze_options",
    "snooze",
    "quick_move",
    "review",
    "set_active",
    "items",
    "item",
    "rooms",
    "add_room",
    "members",
    "templates",
    "add_from_template",
    "start_small",
    "history",
    "set_reminder_prefs",
    "reminder_plan",
    "test_reminder",
    "lock_screen_hidden",
    "set_lock_screen_hidden",
    "export",
    "import",
    "climate_lookup",
    "profile",
    "onboard",
    "starting_plan",
    "all_suggested",
    "answer_suggestion",
    "intensity",
    "set_intensity",
    "was_due",
    "decide_interval",
    "notify_channels",
    "notify_save",
    "notify_remove",
    "notify_test",
    "history_import_preview",
    "history_import",
    "search",
    "set_member_helper",
    "attachments",
    "delete_attachment",
    "update_item",
    "add_field",
    "remove_field",
    "reveal_field",
    "add_details",
    "facts",
    "save_fact",
    "delete_fact",
    "reveal_fact",
    "costs",
    "set_currency",
    "label_sheet",
    "find_label",
    "binder",
    "set_sealed_location",
    "set_binder_reminder",
    "set_paper",
    "record_binder_print",
    "notes",
    "add_note",
    "delete_note",
    "contractors",
    "save_contractor",
    "delete_contractor",
    "contractor",
    "warranties",
    "recalls",
    "set_recalls",
    "recall_import",
    "recall_check",
    "recalls_enabled",
    "dismiss_recall",
    "undismiss_recall",
    "insurance",
    "inventory",
    "add_belonging",
    "rate_contractor",
    "add_contractor_note",
    "remove_contractor_note",
    "contractor_settings",
    "set_contractor_settings",
    "floors",
    "save_floor",
    "delete_floor",
    "floor_plan",
    "save_room_shape",
    "remove_room_shape",
    "save_walls",
    "delete_wall",
    "save_opening",
    "delete_opening",
    "save_pin",
    "delete_pin",
    "save_label",
    "delete_label",
    "set_background",
    "set_units",
    "plan_restore",
    "sync_status",
    "sync_check_server",
    "sync_setup",
    "sync_confirm_recovery",
    "sync_now",
    "sync_step",
    "sync_devices",
    "sync_invite",
    "sync_invite_poll",
    "sync_invite_confirm",
    "sync_invite_cancel",
    "sync_join",
    "sync_join_poll",
    "sync_join_confirm",
    "sync_restore",
    "sync_remove_device",
    "sync_set_bridge",
    "sync_new_recovery_key",
    "sync_stop",
    "sync_dismiss_notices",
    "sync_move_server",
    "hosting_info",
    "hosting_status",
    "hosting_signin_start",
    "hosting_signin_poll",
    "hosting_start",
    "hosting_checkout",
    "hosting_blocks",
    "hosting_portal",
    "hosting_cancel",
    "hosting_resume",
    "hosting_download",
    "hosting_delete_account",
    "hosting_signout",
    "hosting_page_check",
    "hosting_page_trust_again",
    "hosting_banner",
    "extras_status",
    "extras_set",
    "extras_add_destination",
    "extras_verify",
    "extras_remove",
    "extras_upload_reminders",
    "library",
    "library_set_updates",
    "library_check",
    "library_reset",
    "library_match",
    "library_families",
    "library_family",
    "set_family",
    "choose_guidance",
    "manual_source",
    "supplies",
    "supply_types",
    "supply_suggest",
    "tools_supplies",
    "save_supply",
    "update_supply",
    "delete_supply",
    "shopping_list",
    "shopping_bought",
    "shopping_undo",
    "set_shopping_days",
    "snooze_store_trip",
    "use_supplies",
    "properties",
    "add_property",
    "save_property",
    "set_current_property",
    "portfolio",
    "cost_report",
    "share_links",
    "link_options",
    "create_report_link",
    "create_job_link",
    "revoke_link",
    "extend_link",
    "links_check",
    "links_status",
    "reports",
    "report",
    "report_status",
    "report_to_task",
    "confirm_job",
    "delete_report",
    "inspections",
    "new_inspection",
    "inspection",
    "save_inspection",
    "sign_inspection",
    "delete_inspection",
    "contractor_jobs",
    "alarm_log",
    "report_stickers",
    "prepare_report_stickers",
    "remove_report_stickers",
    "home_details",
    "set_zip",
    "set_my_name",
    "set_household_name",
    "set_time_zone",
    "deep_questions",
    "deep_answer",
];

/// The bundled template library, parsed once.
pub fn bundled_library() -> Result<Library, ApiError> {
    let mut parsed = Vec::new();
    for (file, text) in templates::BUNDLED {
        let t = housewright_core::template::Template::from_toml(text, file)?;
        parsed.push((file.to_string(), t));
    }
    Ok(Library::new(parsed)?)
}

/// The appliance library snapshot compiled into the app, gzip-compressed
/// bundle bytes (D-147).
pub fn library_bundle_bytes() -> &'static [u8] {
    templates::LIBRARY_GZ
}

/// A household database plus the bundled templates.
pub struct Api {
    store: Store,
    library: Library,
    /// Attachment bytes (D-71).
    blobs: Box<dyn BlobStore>,
    ocr: Option<Ocr>,
    ocr_loader: Option<OcrLoader>,
    /// Sync, when the platform gave a transport (Phase 6).
    sync: Option<housewright_sync::SyncClient>,
    /// The appliance library, loaded the first time it is needed (D-147).
    appliances: std::cell::OnceCell<library::Appliances>,
    /// Tests only: make importing a link report fail as storage would.
    link_import_fault: bool,
    /// A sync has just finished on this device, so its records have caught
    /// up: the next link check may keep sticker pages in step (N-L3).
    pub(crate) links_caught_up: bool,
    /// Tests only: make acknowledging a link report fail as the network would.
    link_ack_fault: bool,
}

fn args<T: DeserializeOwned>(v: Value) -> Result<T, ApiError> {
    let v = if v.is_null() { json!({}) } else { v };
    serde_json::from_value(v).map_err(|e| ApiError::invalid(format!("bad arguments: {e}")))
}

fn ok<T: serde::Serialize>(v: T) -> Result<Value, ApiError> {
    serde_json::to_value(v).map_err(|e| ApiError::internal(e.to_string()))
}

fn parse_id<T: std::str::FromStr>(s: &str, what: &str) -> Result<T, ApiError> {
    s.parse()
        .map_err(|_| ApiError::invalid(format!("'{s}' is not a {what} id")))
}

fn add_days(d: Date, n: i64) -> Date {
    d.checked_add(Span::new().days(n)).unwrap_or(d)
}

/// Where the current round of a task started (D-351): the last Done when
/// there is one before the due date, otherwise one interval before the due
/// date for "every N" schedules.
fn round_start(
    schedule: &Schedule,
    last_done: Option<jiff::civil::Date>,
    due: Option<jiff::civil::Date>,
) -> Option<jiff::civil::Date> {
    let due = due?;
    if let Some(d) = last_done.filter(|d| *d < due) {
        return Some(d);
    }
    match schedule {
        Schedule::Fixed { every, .. } | Schedule::Floating { every } => {
            every.add_times(due, -1).filter(|d| *d < due)
        }
        _ => None,
    }
}

impl Api {
    /// With attachments kept in memory (tests, and the web's fallback).
    pub fn new(store: Store) -> Result<Self, ApiError> {
        Self::with_blobs(store, Box::new(MemoryBlobs::default()))
    }

    pub fn with_blobs(store: Store, blobs: Box<dyn BlobStore>) -> Result<Self, ApiError> {
        Ok(Self {
            store,
            library: bundled_library()?,
            blobs,
            ocr: None,
            ocr_loader: None,
            sync: None,
            appliances: std::cell::OnceCell::new(),
            link_import_fault: false,
            links_caught_up: false,
            link_ack_fault: false,
        })
    }

    /// How to load the label reader when it is first needed (Android: from
    /// models compiled into the app).
    pub fn set_ocr_loader(&mut self, loader: OcrLoader) {
        self.ocr_loader = Some(loader);
    }

    /// Give a loaded label reader (the web worker loads the models itself).
    pub fn set_ocr(&mut self, ocr: Ocr) {
        self.ocr = Some(ocr);
    }

    pub fn has_ocr(&self) -> bool {
        self.ocr.is_some() || self.ocr_loader.is_some()
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Direct access to the store, for tests and tools that need to set
    /// something no command offers (a contractor's private rating).
    pub fn store_mut(&mut self) -> &mut Store {
        &mut self.store
    }

    /// Tests only: make the next link imports fail as a full disk would.
    #[doc(hidden)]
    pub fn set_link_import_fault(&mut self, on: bool) {
        self.link_import_fault = on;
    }

    /// Tests only: make acknowledgements to the server fail.
    #[doc(hidden)]
    pub fn set_link_ack_fault(&mut self, on: bool) {
        self.link_ack_fault = on;
    }

    /// The attachment bytes, for tests and tools.
    pub fn blobs(&self) -> &dyn BlobStore {
        self.blobs.as_ref()
    }

    /// Run one command. `args` is a JSON object (or null for none).
    pub fn call(&mut self, cmd: &str, a: Value) -> Result<Value, ApiError> {
        match cmd {
            "status" => ok(self.status()?),
            "init" => {
                let a: InitArgs = args(a)?;
                ok(self.init(a)?)
            }
            "import" => {
                let a: ImportArgs = args(a)?;
                ok(self.import(&a.json)?)
            }
            c if c.starts_with("sync_") => self.sync_call(c, a),
            c if c.starts_with("hosting_") || c.starts_with("extras_") => self.hosting_call(c, a),
            _ if self.store.meta("household_id")?.is_none() => Err(ApiError {
                code: "not_initialized".into(),
                message: "set up a household first".into(),
            }),
            "today" => ok(self.today()?),
            "mark_seen" => {
                self.store
                    .set_meta("last_seen", &self.store.now().to_string())?;
                ok(())
            }
            "task" => {
                let a: IdArgs = args(a)?;
                ok(self.task_detail(&a.id)?)
            }
            "complete" => {
                let a: CompleteArgs = args(a)?;
                ok(self.complete(a)?)
            }
            "annotate" => {
                let a: AnnotateArgs = args(a)?;
                self.annotate(a)?;
                ok(())
            }
            "void_completion" => {
                let a: IdArgs = args(a)?;
                let id: CompletionId = parse_id(&a.id, "completion")?;
                let c = self.store.void_completion(id, Some("undone"))?;
                ok(self.card_by_id(c.task)?)
            }
            "snooze_options" => ok(self.snooze_options()?),
            "snooze" => {
                let a: SnoozeArgs = args(a)?;
                let t = self.task(&a.id)?;
                self.store.snooze_task(t.id, a.until, a.reason.as_deref())?;
                ok(self.card_by_id(t.id)?)
            }
            "quick_move" => {
                let id = a
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let how = a
                    .get("how")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                ok(self.quick_move(&id, &how)?)
            }
            "review" => {
                let a: ReviewArgs = args(a)?;
                ok(self.review(a)?)
            }
            "set_active" => {
                let a: SetActiveArgs = args(a)?;
                let mut t = self.task(&a.id)?;
                t.active = a.active;
                if a.active {
                    t.paused = false;
                    t.not_applicable = false;
                }
                self.store.put(&t)?;
                ok(self.card_by_id(t.id)?)
            }
            "items" => ok(self.items()?),
            "item" => {
                let a: IdArgs = args(a)?;
                ok(self.item_detail(&a.id)?)
            }
            "rooms" => ok(self.rooms()?),
            "add_room" => {
                let a: NameArgs = args(a)?;
                ok(self.add_room(&a.name)?)
            }
            "members" => ok(self.members()?),
            "templates" => ok(self.templates()?),
            "add_from_template" => {
                let a: AddFromTemplateArgs = args(a)?;
                let out = self.add_from_template(a)?;
                self.apply_intensity_if_set()?;
                ok(out)
            }
            "start_small" => {
                let a: StartSmallArgs = args(a)?;
                ok(self.start_small(a)?)
            }
            "history" => ok(self.history()?),
            "set_reminder_prefs" => {
                let a: PrefsArgs = args(a)?;
                ok(self.set_prefs(a)?)
            }
            "reminder_plan" => {
                let a: PlanArgs = args(a)?;
                ok(self.scheduled_reminders(a.horizon_days)?)
            }
            "test_reminder" => {
                let a: TestReminderArgs = args(a)?;
                let r = self.test_reminder(a)?;
                ok(self.for_this_device(r)?)
            }
            "lock_screen_hidden" => ok(self.lock_screen_hidden()?),
            "set_lock_screen_hidden" => {
                let a: HiddenArgs = args(a)?;
                self.store
                    .set_meta(LOCK_SCREEN_HIDDEN, if a.hidden { "1" } else { "0" })?;
                ok(self.lock_screen_hidden()?)
            }
            "export" => {
                let e = export::export(&self.store)?;
                ok(ExportOut {
                    filename: format!(
                        "housewright-export-{}.json",
                        self.today_in(&self.household()?.time_zone)?
                    ),
                    json: export::to_json(&e)?,
                })
            }
            "climate_lookup" => {
                let a: ZipArgs = args(a)?;
                ok(climate_out(&a.zip))
            }
            "profile" => ok(self.profile()?),
            "onboard" => {
                // Answers change the plan: the same people as set_zip (D-368).
                self.need_writer()?;
                let a: OnboardArgs = args(a)?;
                let out = self.onboard(a)?;
                self.apply_intensity_if_set()?;
                ok(out)
            }
            "starting_plan" => ok(self.starting_plan_out(0, None)?),
            "all_suggested" => ok(self.all_suggested()?),
            "answer_suggestion" => {
                let a: AnswerArgs = args(a)?;
                let out = self.answer_suggestion(a)?;
                self.apply_intensity_if_set()?;
                ok(out)
            }
            "intensity" | "set_intensity" => self.intensity_call(cmd, a),
            "was_due" | "decide_interval" => self.learn_call(cmd, a),
            c if c.starts_with("notify_") => self.notify_call(c, a),
            "history_import_preview" | "history_import" => self.history_call(cmd, a),
            "search" => {
                // D-320: every word must appear; private values never.
                let q = a.get("q").and_then(Value::as_str).unwrap_or("").to_string();
                let me = self.store.author()?;
                let scope = self.scope()?;
                ok(housewright_core::search::search(
                    &self.store,
                    me,
                    scope,
                    &q,
                )?)
            }
            "set_member_helper" => {
                // D-314: only an owner says who helps from afar.
                let me = self.me()?;
                if me.role != Role::Owner {
                    return Err(ApiError::invalid(
                        "only an owner can change this".to_string(),
                    ));
                }
                let id = a.get("member_id").and_then(Value::as_str).unwrap_or("");
                let helper = a.get("helper").and_then(Value::as_bool).unwrap_or(false);
                let mut m: Member = self.store.fetch(id)?;
                if !m.kind.is_person() || m.role != Role::Member {
                    return Err(ApiError::invalid(
                        "only a member can be a helper (not an owner, a limited member or Home Assistant)"
                            .to_string(),
                    ));
                }
                m.helper = helper;
                self.store.put(&m)?;
                ok(Self::member_dto(&m))
            }
            other if home_details::HOME_DETAILS_COMMANDS.contains(&other) => self
                .home_details_call(other, a)
                .unwrap_or_else(|| Err(ApiError::invalid(format!("unknown command '{other}'")))),
            other if deep::DEEP_COMMANDS.contains(&other) => self
                .deep_call(other, a)
                .unwrap_or_else(|| Err(ApiError::invalid(format!("unknown command '{other}'")))),
            other => match self.plan_call(other, a.clone()) {
                Some(r) => r,
                None => match self.binder_call(other, a.clone()) {
                    Some(r) => r,
                    None => match self.contractor_call(other, a.clone()) {
                        Some(r) => r,
                        None => match self.alerts_call(other, a.clone()) {
                            Some(r) => r,
                            None => match self.library_call(other, a.clone()) {
                                Some(r) => r,
                                None => match self.inventory_call(other, a.clone()) {
                                    Some(r) => r,
                                    None => match self.supplies_call(other, a.clone()) {
                                        Some(r) => r,
                                        None => match self.landlord_call(other, a.clone()) {
                                            Some(r) => r,
                                            None => self.records_call(other, a),
                                        },
                                    },
                                },
                            },
                        },
                    },
                },
            },
        }
    }

    /// Like [`Api::call`] with JSON text in and out; what the wasm and JNI
    /// bridges use. Errors come back as `{"error": {...}}`.
    pub fn call_json(&mut self, cmd: &str, args_json: &str) -> String {
        let parsed = if args_json.trim().is_empty() {
            Ok(Value::Null)
        } else {
            serde_json::from_str(args_json)
                .map_err(|e| ApiError::invalid(format!("arguments are not JSON: {e}")))
        };
        let result = parsed.and_then(|a| self.call(cmd, a));
        let out = match result {
            Ok(v) => json!({ "ok": v }),
            Err(e) => json!({ "error": e }),
        };
        out.to_string()
    }

    // -- helpers ----------------------------------------------------------

    fn household(&self) -> Result<Household, ApiError> {
        Ok(self.store.household()?)
    }

    fn me(&self) -> Result<Member, ApiError> {
        let id = self.store.author()?;
        Ok(self.store.fetch(&id.to_string())?)
    }

    fn today_in(&self, tz: &str) -> Result<Date, ApiError> {
        let tz = housewright_core::repo::zone_or_utc(tz);
        Ok(housewright_core::schedule::civil_date(
            self.store.now(),
            &tz,
        ))
    }

    fn task(&self, id: &str) -> Result<Task, ApiError> {
        let id: TaskId = parse_id(id, "task")?;
        Ok(self.store.fetch(&id.to_string())?)
    }

    /// The property in view, or the first one when "All properties" is
    /// chosen. For dates and time zones; screens about one property use
    /// [`Api::focus_property`].
    fn first_property(&self) -> Result<Property, ApiError> {
        if let Some(id) = self.scope()? {
            return Ok(self.store.fetch(&id.to_string())?);
        }
        self.store
            .list::<Property>()?
            .into_iter()
            .next()
            .ok_or_else(|| ApiError::invalid("no property yet".to_string()))
    }

    /// The property a one-property screen is about (binder, plans, facts,
    /// home questions, adding a thing). With "All properties" chosen and
    /// more than one property, the screen must ask which
    /// (`choose_property`) rather than quietly use the first (Phase 12).
    fn focus_property(&self) -> Result<Property, ApiError> {
        match self.scope()? {
            Some(id) => Ok(self.store.fetch(&id.to_string())?),
            None => Err(ApiError {
                code: "choose_property".into(),
                message: "Choose which property first.".into(),
            }),
        }
    }

    /// The property in view: `None` means all of them (only possible
    /// with two or more).
    fn scope(&self) -> Result<Option<PropertyId>, ApiError> {
        let props: Vec<Property> = self.store.list()?;
        if props.len() <= 1 {
            return Ok(props.first().map(|p| p.id));
        }
        Ok(
            match self.store.meta(landlord::CURRENT_PROPERTY)?.as_deref() {
                Some(id) => props.iter().find(|p| p.id.to_string() == id).map(|p| p.id),
                None => None,
            },
        )
    }

    /// Whether something on property `p` is in view.
    fn in_scope(scope: Option<PropertyId>, p: PropertyId) -> bool {
        scope.is_none_or(|s| s == p)
    }

    fn names(&self) -> Result<Names, ApiError> {
        let items = self
            .store
            .list::<Item>()?
            .into_iter()
            .map(|i| (i.id, i))
            .collect();
        let rooms = self
            .store
            .list::<Room>()?
            .into_iter()
            .map(|r| (r.id, r.name))
            .collect();
        let members = self
            .store
            .list::<Member>()?
            .into_iter()
            .map(|m| (m.id, m.name))
            .collect();
        let props: Vec<Property> = self.store.list()?;
        let with_units = props
            .iter()
            .filter(|p| !p.units.is_empty())
            .map(|p| (p.id, p.clone()))
            .collect();
        // Named on cards and reminders only when there are several.
        let properties = if props.len() > 1 {
            props.into_iter().map(|p| (p.id, p.name)).collect()
        } else {
            BTreeMap::new()
        };
        Ok(Names {
            items,
            rooms,
            members,
            properties,
            with_units,
        })
    }

    fn card(&self, t: &Task, s: &TaskStatus, names: &Names) -> Card {
        let item = t.item.and_then(|i| names.items.get(&i));
        let room = t.room.or(item.and_then(|i| i.room));
        let unit = names
            .with_units
            .get(&t.property)
            .and_then(|p| housewright_core::landlord::unit_of(p, t, item.and_then(|i| i.room)));
        Card {
            property_name: names.properties.get(&t.property).cloned(),
            unit_id: unit.map(|u| u.id.clone()),
            unit_name: unit.map(|u| u.name.clone()),
            id: t.id.to_string(),
            title: t.title.clone(),
            item_id: t.item.map(|i| i.to_string()),
            item_name: item.map(|i| i.name.clone()),
            category: item.and_then(|i| i.category.clone()),
            room_name: room.and_then(|r| names.rooms.get(&r).cloned()),
            state: s.eval.state,
            state_label: s.eval.state.label().into(),
            priority: t.priority,
            priority_label: t.priority.label().into(),
            due: s.eval.window.map(|w| w.due),
            earliest: s.eval.window.map(|w| w.earliest),
            overdue_after: s.eval.window.map(|w| w.overdue_after),
            last_done: s.eval.last_done,
            since: round_start(&t.schedule, s.eval.last_done, s.eval.window.map(|w| w.due)),
            snooze_count: s.eval.snooze_count,
            needs_review: s.eval.needs_review,
            minutes: t.minutes,
            owner_id: t.owner.to_string(),
            owner_name: names
                .members
                .get(&t.owner)
                .cloned()
                .unwrap_or_else(|| "someone".into()),
            active: t.active,
            schedule_text: t.schedule.describe(),
        }
    }

    /// Who did it, as people read it: "Ana", or "Ana, via Home Assistant"
    /// when the bridge recorded it for her (D-117).
    fn done_by_name(&self, c: &Completion, names: &Names) -> String {
        let name = |m: &MemberId| {
            names
                .members
                .get(m)
                .cloned()
                .unwrap_or_else(|| "someone".into())
        };
        let via_ha = self
            .store
            .get::<Member>(&c.by.to_string())
            .ok()
            .flatten()
            .is_some_and(|m| m.kind == MemberKind::HomeAssistant);
        match (via_ha, &c.done_by) {
            (true, Some(m)) => format!("{}, via Home Assistant", name(m)),
            (true, None) => "Home Assistant".into(),
            (false, _) => name(&c.by),
        }
    }

    fn card_by_id(&self, id: TaskId) -> Result<Card, ApiError> {
        let t: Task = self.store.fetch(&id.to_string())?;
        let s = self.store.task_status(&t, self.store.now())?;
        Ok(self.card(&t, &s, &self.names()?))
    }

    fn member_dto(m: &Member) -> MemberDto {
        MemberDto {
            id: m.id.to_string(),
            name: m.name.clone(),
            role: m.role,
            reminders: m.reminders.clone().unwrap_or_default(),
            is_person: m.kind.is_person(),
            helper: m.helper,
        }
    }

    // -- commands ---------------------------------------------------------

    fn status(&self) -> Result<StatusOut, ApiError> {
        if self.store.meta("household_id")?.is_none() {
            return Ok(StatusOut {
                initialized: false,
                household_name: None,
                me: None,
                property: None,
                currency: None,
                units: None,
                properties: vec![],
                all_properties: false,
            });
        }
        let h = self.household()?;
        let all: Vec<Property> = self.store.list()?;
        let scope = self.scope()?;
        let p = scope.and_then(|id| all.iter().find(|p| p.id == id).cloned());
        Ok(StatusOut {
            all_properties: scope.is_none() && all.len() > 1,
            properties: all
                .iter()
                .map(|p| PropertyDto {
                    id: p.id.to_string(),
                    name: p.name.clone(),
                    time_zone: p.time_zone.clone(),
                })
                .collect(),
            initialized: true,
            currency: Some(h.currency().to_string()),
            units: Some(h.units()),
            household_name: Some(h.name),
            me: Some(Self::member_dto(&self.me()?)),
            property: p.map(|p| PropertyDto {
                id: p.id.to_string(),
                name: p.name,
                time_zone: p.time_zone,
            }),
        })
    }

    fn init(&mut self, a: InitArgs) -> Result<StatusOut, ApiError> {
        let need = |s: &str, what: &str| {
            if s.trim().is_empty() {
                Err(ApiError::invalid(format!("{what} is needed")))
            } else {
                Ok(())
            }
        };
        need(&a.your_name, "your name")?;
        need(&a.property_name, "a name for the house")?;
        let household = if a.household_name.trim().is_empty() {
            format!("{}'s household", a.your_name.trim())
        } else {
            a.household_name.trim().to_string()
        };
        self.store
            .init_household(&household, a.your_name.trim(), &a.time_zone)?;
        let p = Property {
            id: PropertyId::new(),
            name: a.property_name.trim().to_string(),
            address: None,
            time_zone: a.time_zone.clone(),
            climate: Climate::default(),
            units: vec![],
        };
        self.store.put(&p)?;
        self.store
            .set_meta("last_seen", &self.store.now().to_string())?;
        self.status()
    }

    fn import(&mut self, text: &str) -> Result<StatusOut, ApiError> {
        let e = export::from_json(text)?;
        export::import(&mut self.store, &e, None)?;
        self.status()
    }

    fn today(&mut self) -> Result<TodayOut, ApiError> {
        let me = self.store.author()?;
        let now = self.store.now();
        let scope = self.scope()?;
        let (ranked, skipped_tasks) = self.store.ranked_tasks_counted(me, now, true)?;
        let ranked: Vec<(Task, TaskStatus)> = ranked
            .into_iter()
            .filter(|(t, _)| Self::in_scope(scope, t.property))
            .collect();
        let names = self.names()?;
        let statuses: Vec<TaskStatus> = ranked
            .iter()
            .filter(|(t, _)| t.active)
            .map(|(_, s)| s.clone())
            .collect();
        let last_seen = self
            .store
            .meta("last_seen")?
            .and_then(|s| s.parse::<Timestamp>().ok());
        let lapsed = priority::is_lapsed(last_seen, now, &statuses);
        if !lapsed {
            self.store.set_meta("last_seen", &now.to_string())?;
        }
        let welcome_back = if lapsed {
            let wb = priority::welcome_back(&statuses);
            let focus = wb
                .focus
                .iter()
                .filter_map(|s| ranked.iter().find(|(t, _)| t.id == s.task))
                .map(|(t, s)| self.card(t, s, &names))
                .collect();
            Some(WelcomeBackOut {
                focus,
                others_overdue: wb.others_overdue,
            })
        } else {
            None
        };
        let mut tasks = Vec::new();
        let mut coming_up = Vec::new();
        let mut active = 0;
        let mut suggested = 0;
        for (t, s) in &ranked {
            if !t.active {
                if s.eval.state.is_live() {
                    suggested += 1;
                }
                continue;
            }
            active += 1;
            match s.eval.state {
                TaskState::DueSoon | TaskState::Due | TaskState::Overdue => {
                    tasks.push(self.card(t, s, &names))
                }
                TaskState::Scheduled | TaskState::Snoozed => {
                    coming_up.push(self.card(t, s, &names))
                }
                _ => {}
            }
        }
        coming_up.sort_by_key(|a| a.due);
        coming_up.truncate(5);
        // The weekly suggestion is about one property; with all of them
        // in view there is none (the portfolio says what matters).
        let (suggestion, has_profile) = match scope {
            Some(pid) => (
                self.store.weekly_suggestion(pid, now)?,
                self.store.profile(pid)?.is_some(),
            ),
            None => (None, true),
        };
        let (recall_matches, recall_quiet) = self.recall_alert_count()?;
        Ok(TodayOut {
            recall_matches,
            recall_quiet,
            suggestion,
            has_profile,
            tasks,
            coming_up,
            lapsed,
            welcome_back,
            active_count: active,
            suggested_count: suggested,
            skipped_tasks,
        })
    }

    fn task_detail(&self, id: &str) -> Result<TaskDetail, ApiError> {
        let t = self.task(id)?;
        let s = self.store.task_status(&t, self.store.now())?;
        let names = self.names()?;
        let completions = self.completions_of(&t, &names)?;
        let interval = match &t.schedule {
            Schedule::Fixed { every, .. } | Schedule::Floating { every } => Some(every.to_string()),
            _ => None,
        };
        Ok(TaskDetail {
            card: self.card(&t, &s, &names),
            steps: t.steps.clone(),
            why: t.why.as_ref().map(|w| w.text.clone()),
            source: t.why.as_ref().map(|w| w.source.clone()),
            source_link: t.why.as_ref().and_then(|w| w.link.clone()),
            interval,
            paused: t.paused,
            not_applicable: t.not_applicable,
            completions,
            completion_fields: t.completion_fields.clone(),
            needs: self.need_lines(&t, true),
            waiting_for_store: self.store_trip_waiting(&t).is_some(),
            units: names
                .with_units
                .get(&t.property)
                .map(|p| {
                    p.units
                        .iter()
                        .map(|u| UnitChoice {
                            id: u.id.clone(),
                            name: u.name.clone(),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            unit_set: t.unit.clone(),
            asks_was_due: housewright_core::learn::asks(&t.schedule, t.priority),
            interval_suggestion: self.interval_suggestion(&t)?,
            turns: t
                .rotation
                .iter()
                .map(|m| TurnOut {
                    id: m.to_string(),
                    name: self.store.member_name(*m),
                })
                .collect(),
            next_turn: housewright_core::turns::after(&t.rotation, t.owner)
                .map(|m| self.store.member_name(m)),
        })
    }

    fn completions_of(&self, t: &Task, names: &Names) -> Result<Vec<CompletionOut>, ApiError> {
        let all: Vec<Completion> = self.store.list_by("task", &t.id.to_string())?;
        let voided: Vec<CompletionId> = all.iter().filter_map(|c| c.voids).collect();
        let mut out = Vec::new();
        let all_notes: Vec<Note> = self.store.list()?;
        let contractors: BTreeMap<ContractorId, String> = self
            .store
            .list::<Contractor>()?
            .into_iter()
            .map(|k| {
                (
                    k.id,
                    k.company
                        .clone()
                        .map(|co| format!("{}, {co}", k.name))
                        .unwrap_or(k.name),
                )
            })
            .collect();
        for c in all.iter().filter(|c| c.voids.is_none()) {
            let details = self.store.completion_details(c.id)?;
            let who = housewright_core::contractors::effective_contractor(c, &details);
            let cid = c.id.to_string();
            let notes = all_notes
                .iter()
                .filter(|n| n.about.kind == EntityKind::Completion && n.about.id == cid)
                .cloned();
            let mut texts: Vec<String> = c.notes.iter().map(|n| n.value.clone()).collect();
            texts.extend(notes.into_iter().map(|n| n.text.value));
            let (attachments, costs, values) = self.completion_extras(c, t)?;
            let cost_total = (!costs.is_empty()).then(|| costs.iter().map(|l| l.minor).sum());
            out.push(CompletionOut {
                attachments,
                costs,
                cost_total,
                values,
                id: c.id.to_string(),
                task_id: t.id.to_string(),
                task_title: t.title.clone(),
                at: c.at,
                by_name: self.done_by_name(c, names),
                notes: texts,
                voided: voided.contains(&c.id),
                contractor_id: who.map(|k| k.to_string()),
                contractor_name: who.and_then(|k| contractors.get(&k).cloned()),
                via_link: match c.via_link {
                    Some(l) => Some(
                        match self
                            .store
                            .get::<housewright_core::landlord::ShareLink>(&l.to_string())?
                        {
                            Some(l) if l.contractor.is_some() => format!("via {}'s link", l.label),
                            _ => "via the job link".to_string(),
                        },
                    ),
                    None => None,
                },
                category: housewright_core::costs::effective_category(c, t, &details),
                was_due: details.iter().rev().find_map(|d| d.was_due),
            });
        }
        out.sort_by_key(|a| std::cmp::Reverse(a.at));
        Ok(out)
    }

    fn complete(&mut self, a: CompleteArgs) -> Result<CompleteOut, ApiError> {
        let t = self.task(&a.id)?;
        let at = match a.at_ms {
            Some(ms) => Some(Timestamp::from_millisecond(ms)?),
            None => None,
        };
        let notes = a.notes.filter(|n| !n.trim().is_empty());
        let c = self.store.complete_task(t.id, at, notes.as_deref())?;
        self.store
            .set_meta("last_seen", &self.store.now().to_string())?;
        Ok(CompleteOut {
            completion_id: c.id.to_string(),
            card: self.card_by_id(t.id)?,
            supplies: self.use_offers(&t),
        })
    }

    fn annotate(&mut self, a: AnnotateArgs) -> Result<(), ApiError> {
        let id: CompletionId = parse_id(&a.completion_id, "completion")?;
        let _: Completion = self.store.fetch(&id.to_string())?;
        if a.text.trim().is_empty() {
            return Ok(());
        }
        let n = Note {
            id: NoteId::new(),
            about: EntityRef {
                kind: EntityKind::Completion,
                id: id.to_string(),
            },
            by: self.store.author()?,
            at: self.store.now(),
            text: Flagged::normal(a.text.trim().to_string()),
        };
        self.store.append(&n)?;
        Ok(())
    }

    fn snooze_options(&self) -> Result<Vec<SnoozeOption>, ApiError> {
        let p = self.first_property()?;
        let today = self.today_in(&p.time_zone)?;
        let wd = today.weekday();
        // Days until the next Saturday; on a weekend, the following one.
        let to_sat = (Weekday::Saturday.to_monday_one_offset() - wd.to_monday_one_offset())
            .rem_euclid(7) as i64;
        let (weekend_label, to_sat) = match wd {
            Weekday::Saturday | Weekday::Sunday => {
                ("Next weekend", if to_sat == 0 { 7 } else { to_sat })
            }
            _ => ("This weekend", to_sat),
        };
        let to_mon = (8 - wd.to_monday_one_offset() as i64).rem_euclid(7);
        let to_mon = if to_mon == 0 { 7 } else { to_mon };
        Ok(vec![
            SnoozeOption {
                key: "tomorrow".into(),
                label: "Tomorrow".into(),
                date: add_days(today, 1),
            },
            SnoozeOption {
                key: "weekend".into(),
                label: weekend_label.into(),
                date: add_days(today, to_sat),
            },
            SnoozeOption {
                key: "next_week".into(),
                label: "Next week".into(),
                date: add_days(today, to_mon),
            },
            SnoozeOption {
                key: "next_month".into(),
                label: "In a month".into(),
                date: today.checked_add(Span::new().months(1)).unwrap_or(today),
            },
        ])
    }

    fn review(&mut self, a: ReviewArgs) -> Result<Card, ApiError> {
        let mut t = self.task(&a.id)?;
        match a.action.as_str() {
            "change_interval" => {
                let every: Interval = a
                    .every
                    .as_deref()
                    .ok_or_else(|| ApiError::invalid("say how often".to_string()))?
                    .parse()
                    .map_err(ApiError::invalid)?;
                t.schedule = match t.schedule {
                    Schedule::Fixed { anchor, .. } => Schedule::Fixed { every, anchor },
                    Schedule::Floating { .. } => Schedule::Floating { every },
                    // Other kinds become "N after last done".
                    _ => Schedule::Floating { every },
                };
                t.window = None;
            }
            "reassign" => {
                let m: MemberId = parse_id(
                    a.member
                        .as_deref()
                        .ok_or_else(|| ApiError::invalid("say who".to_string()))?,
                    "member",
                )?;
                let _: Member = self.store.fetch(&m.to_string())?;
                t.owner = m;
            }
            "set_turns" => {
                // D-350: two or more people take turns; none to stop.
                let mut list: Vec<MemberId> = Vec::new();
                for id in a.members.unwrap_or_default() {
                    let m: MemberId = parse_id(&id, "member")?;
                    let p: Member = self.store.fetch(&m.to_string())?;
                    if !p.kind.is_person() {
                        return Err(ApiError::invalid("only people take turns".to_string()));
                    }
                    if !list.contains(&m) {
                        list.push(m);
                    }
                }
                if list.len() == 1 {
                    return Err(ApiError::invalid(
                        "choose two or more people to take turns".to_string(),
                    ));
                }
                if !list.is_empty() && !list.contains(&t.owner) {
                    t.owner = list[0];
                }
                t.rotation = list;
            }
            "set_unit" => {
                // D-326: put a task on one unit, or back to "from its room".
                let p: Property = self.store.fetch(&t.property.to_string())?;
                t.unit = match a.unit.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
                    Some(u) => Some(
                        p.unit(u)
                            .ok_or_else(|| ApiError::invalid("no such unit".to_string()))?
                            .id
                            .clone(),
                    ),
                    None => None,
                };
            }
            "not_applicable" => t.not_applicable = true,
            "pause" => t.paused = true,
            "resume" => {
                t.paused = false;
                t.not_applicable = false;
            }
            other => {
                return Err(ApiError::invalid(format!(
                    "unknown review action '{other}'"
                )));
            }
        }
        self.store.put(&t)?;
        self.card_by_id(t.id)
    }

    fn items(&self) -> Result<Vec<ItemRow>, ApiError> {
        let names = self.names()?;
        let scope = self.scope()?;
        let now = self.store.now();
        let tasks: Vec<Task> = self.store.list()?;
        let mut rows = Vec::new();
        for i in names
            .items
            .values()
            .filter(|i| Self::in_scope(scope, i.property))
        {
            let mut next: Option<(TaskState, Option<Date>)> = None;
            for t in tasks.iter().filter(|t| t.item == Some(i.id) && t.active) {
                let s = self.store.task_status(t, now)?;
                if !s.eval.state.is_live() {
                    continue;
                }
                let cand = (s.eval.state, s.eval.window.map(|w| w.due));
                next = match next {
                    None => Some(cand),
                    Some(cur) => {
                        let better = cand.0.urgency() > cur.0.urgency()
                            || (cand.0.urgency() == cur.0.urgency() && cand.1 < cur.1);
                        Some(if better { cand } else { cur })
                    }
                };
            }
            rows.push(ItemRow {
                property_name: names.properties.get(&i.property).cloned(),
                id: i.id.to_string(),
                name: i.name.clone(),
                category: i.category.clone(),
                room_id: i.room.map(|r| r.to_string()),
                room_name: i.room.and_then(|r| names.rooms.get(&r).cloned()),
                template: i.template.clone(),
                state: next.map(|n| n.0),
                next_due: next.and_then(|n| n.1),
            });
        }
        rows.sort_by_key(|a| a.name.to_lowercase());
        Ok(rows)
    }

    fn item_detail(&self, id: &str) -> Result<ItemDetail, ApiError> {
        let id: ItemId = parse_id(id, "item")?;
        let item: Item = self.store.fetch(&id.to_string())?;
        let warranty = alerts::warranty_out(&item, self.item_today(&item)?);
        let names = self.names()?;
        let now = self.store.now();
        let row = self
            .items()?
            .into_iter()
            .find(|r| r.id == id.to_string())
            .ok_or_else(|| ApiError::internal("item vanished"))?;
        let template = match &item.template {
            Some(t) => self.store.get::<housewright_core::template::Template>(t)?,
            None => None,
        };
        let defs: Vec<_> = template
            .iter()
            .flat_map(|t| t.fields.iter())
            .chain(item.extra_fields.iter())
            .collect();
        let mut fields = Vec::new();
        for (key, v) in &item.custom {
            let label = defs
                .iter()
                .find(|d| &d.key == key)
                .map(|d| d.label.clone())
                .unwrap_or_else(|| key.clone());
            let sensitive = v.sensitivity == Sensitivity::Sensitive;
            fields.push(FieldOut {
                key: key.clone(),
                label,
                // Sensitive values stay on the device's database until the
                // person taps to reveal them (`reveal_field`).
                value: if sensitive {
                    String::new()
                } else {
                    value_text(&v.value)
                },
                sensitive,
            });
        }
        let mut tasks = Vec::new();
        let mut history = Vec::new();
        let mut item_tasks: Vec<Task> = self.store.list_by("item", &id.to_string())?;
        item_tasks.sort_by(|a, b| a.priority.cmp(&b.priority).then(a.title.cmp(&b.title)));
        for t in &item_tasks {
            let s = self.store.task_status(t, now)?;
            tasks.push(self.card(t, &s, &names));
            history.extend(self.completions_of(t, &names)?);
        }
        history.sort_by_key(|a| std::cmp::Reverse(a.at));
        let next = tasks
            .iter()
            .filter(|c| c.active && c.state.is_live())
            .max_by(|a, b| {
                a.state
                    .urgency()
                    .cmp(&b.state.urgency())
                    .then(b.due.cmp(&a.due))
            })
            .cloned();
        let attachments = self
            .store
            .attachments_about(&EntityRef {
                kind: EntityKind::Item,
                id: id.to_string(),
            })?
            .iter()
            .map(records::attachment_out)
            .collect();
        let edit = self.field_edits(&item)?;
        let serial_sensitive = item
            .serial
            .as_ref()
            .is_some_and(|s| s.sensitivity == Sensitivity::Sensitive);
        let pin = match self.store.pin_of(id)? {
            Some(p) => self
                .store
                .get::<Floor>(&p.floor.to_string())?
                .map(|f| ItemPinOut {
                    pin_id: p.id.to_string(),
                    floor_id: f.id.to_string(),
                    floor_name: f.name,
                    at: p.at,
                }),
            None => None,
        };
        let (maker, family_suggestion) = self.maker_parts(&item, &item_tasks);
        let insured = housewright_core::inventory::insured(&item);
        let insured_by_default = housewright_core::inventory::insured_by_default(&item);
        let wants_model = housewright_core::recalls::wants_model(&item);
        Ok(ItemDetail {
            maker,
            family_suggestion,
            pin,
            row,
            make: item.make,
            model: item.model,
            serial: item
                .serial
                .filter(|s| s.sensitivity == Sensitivity::Normal)
                .map(|s| s.value),
            installed: item.installed,
            purchased: item.purchased,
            fields,
            tasks,
            history,
            code: housewright_core::labels::short_code(id),
            next,
            attachments,
            edit,
            serial_sensitive,
            sensitive: item.sensitivity == Sensitivity::Sensitive,
            warranty,
            insured,
            insured_by_default,
            insure: item.insure.map(|b| if b { "yes" } else { "no" }),
            belonging: item
                .category
                .clone()
                .filter(|c| housewright_core::inventory::is_belonging(Some(c))),
            belonging_label: item
                .category
                .as_deref()
                .and_then(housewright_core::inventory::belonging_label)
                .map(str::to_string),
            wants_model,
            price: item.price,
            value: item.value,
        })
    }

    /// Today in the time zone of the item's home.
    pub(crate) fn item_today(&self, item: &Item) -> Result<Date, ApiError> {
        let tz = self
            .store
            .get::<Property>(&item.property.to_string())?
            .map(|p| p.time_zone)
            .unwrap_or_else(|| "UTC".into());
        self.today_in(&tz)
    }

    fn rooms(&self) -> Result<Vec<RoomDto>, ApiError> {
        let scope = self.scope()?;
        let mut r: Vec<RoomDto> = self
            .store
            .list::<Room>()?
            .into_iter()
            .filter(|r| Self::in_scope(scope, r.property))
            .map(|r| RoomDto {
                id: r.id.to_string(),
                name: r.name,
            })
            .collect();
        r.sort_by_key(|a| a.name.to_lowercase());
        Ok(r)
    }

    fn add_room(&mut self, name: &str) -> Result<RoomDto, ApiError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(ApiError::invalid("give the room a name".to_string()));
        }
        let p = self.focus_property()?;
        if let Some(r) = self
            .store
            .list::<Room>()?
            .into_iter()
            .find(|r| r.property == p.id && r.name.eq_ignore_ascii_case(name))
        {
            return Ok(RoomDto {
                id: r.id.to_string(),
                name: r.name,
            });
        }
        let r = Room {
            outline: None,
            id: RoomId::new(),
            property: p.id,
            floor: None,
            name: name.to_string(),
        };
        self.store.put(&r)?;
        Ok(RoomDto {
            id: r.id.to_string(),
            name: r.name,
        })
    }

    fn members(&self) -> Result<Vec<MemberDto>, ApiError> {
        Ok(self
            .store
            .list::<Member>()?
            .iter()
            .map(Self::member_dto)
            .collect())
    }

    fn templates(&self) -> Result<Vec<TemplateSummary>, ApiError> {
        let mut out = Vec::new();
        for id in self.library.ids() {
            let t = self.library.resolve(id)?;
            out.push(TemplateSummary {
                id: t.id.clone(),
                name: t.name.clone(),
                category: t.category.clone(),
                description: t.description.clone(),
                fields: t.fields.clone(),
                tasks: t
                    .tasks
                    .iter()
                    .map(|k| TemplateTaskSummary {
                        key: k.key.clone(),
                        title: k.title.clone(),
                        priority: k.priority,
                        schedule_text: k.schedule.describe(),
                    })
                    .collect(),
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    fn add_from_template(&mut self, a: AddFromTemplateArgs) -> Result<AddedItem, ApiError> {
        let t = self.library.resolve(&a.template)?;
        let p = self.focus_property()?;
        let room = match (a.room_id.as_deref(), a.new_room.as_deref()) {
            (Some(r), _) if !r.is_empty() => {
                let id: RoomId = parse_id(r, "room")?;
                let _: Room = self.store.fetch(&id.to_string())?;
                Some(id)
            }
            (_, Some(n)) if !n.trim().is_empty() => Some(parse_id(&self.add_room(n)?.id, "room")?),
            _ => None,
        };
        let name = a
            .name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| t.name.clone());
        let mut custom = BTreeMap::new();
        for (k, raw) in a.values {
            if raw.trim().is_empty() {
                continue;
            }
            let def = t
                .fields
                .iter()
                .find(|f| f.key == k)
                .ok_or_else(|| ApiError::invalid(format!("no field '{k}' on this template")))?;
            let value = parse_value(&def.field_type, raw.trim())?;
            def.check(&value).map_err(ApiError::invalid)?;
            custom.insert(
                k,
                CustomValue {
                    value,
                    sensitivity: def.sensitivity,
                },
            );
        }
        let none_if_blank = |s: Option<String>| s.filter(|s| !s.trim().is_empty());
        let family = self.family_for_new(a.family, &t.id)?;
        let item = Item {
            id: ItemId::new(),
            property: p.id,
            room,
            parent: None,
            name: name.trim().to_string(),
            category: t.category.clone(),
            make: none_if_blank(a.make),
            model: none_if_blank(a.model),
            serial: none_if_blank(a.serial).map(|s| Flagged::normal(s.trim().to_string())),
            purchased: None,
            installed: a.installed,
            warranty: None,
            location_note: None,
            template: Some(t.id.clone()),
            extra_fields: vec![],
            custom,
            sensitivity: Sensitivity::Normal,
            price: Default::default(),
            value: Default::default(),
            family,
            insure: None,
        };
        let me = self.store.author()?;
        let start = self.today_in(&p.time_zone)?;
        let tasks = self
            .store
            .batch(|s| s.add_item_from_template(&item, &t, me, start))?;
        let names = self.names()?;
        let now = self.store.now();
        let mut cards = Vec::new();
        for task in &tasks {
            let s = self.store.task_status(task, now)?;
            cards.push(self.card(task, &s, &names));
        }
        Ok(AddedItem {
            item_id: item.id.to_string(),
            tasks: cards,
        })
    }

    /// P3: switch on the top suggested tasks, for one item or the whole house.
    fn start_small(&mut self, a: StartSmallArgs) -> Result<Vec<Card>, ApiError> {
        let n = a.n.unwrap_or(START_SMALL_DEFAULT);
        let now = self.store.now();
        let picked = match a.item_id {
            None => self.store.start_small(n, now)?,
            Some(item) => {
                let item: ItemId = parse_id(&item, "item")?;
                let tasks: Vec<Task> = self.store.list_by("item", &item.to_string())?;
                let mut statuses = Vec::new();
                for t in tasks.iter().filter(|t| !t.active) {
                    statuses.push(self.store.task_status(t, now)?);
                }
                let picked = priority::start_small(&statuses, n);
                for id in &picked {
                    let mut t: Task = self.store.fetch(&id.to_string())?;
                    t.active = true;
                    self.store.put(&t)?;
                }
                picked
            }
        };
        picked.into_iter().map(|id| self.card_by_id(id)).collect()
    }

    fn history(&self) -> Result<Vec<HistoryEntry>, ApiError> {
        let h = self.household()?;
        let tz = housewright_core::repo::zone_or_utc(&h.time_zone);
        let names = self.names()?;
        let mut out: Vec<HistoryEntry> = audit_log(&self.store, &tz)?
            .into_iter()
            .map(|e| HistoryEntry {
                at: e.at,
                author: names
                    .members
                    .get(&e.author)
                    .cloned()
                    .unwrap_or_else(|| "someone".into()),
                text: e.text,
            })
            .collect();
        out.reverse();
        Ok(out)
    }

    fn set_prefs(&mut self, a: PrefsArgs) -> Result<MemberDto, ApiError> {
        let id: MemberId = match a.member_id {
            Some(m) => parse_id(&m, "member")?,
            None => self.store.author()?,
        };
        let mut m: Member = self.store.fetch(&id.to_string())?;
        m.reminders = if a.prefs == ReminderPrefs::default() {
            None
        } else {
            Some(a.prefs)
        };
        self.store.put(&m)?;
        Ok(Self::member_dto(&m))
    }

    /// Reminders this device should schedule for its own member.
    pub fn reminder_plan(&self, horizon_days: Option<i64>) -> Result<Vec<ReminderOut>, ApiError> {
        if self.store.meta("household_id")?.is_none() {
            return Ok(vec![]);
        }
        let me = self.me()?;
        self.person_plan(&me, self.store.now(), horizon_days, PlanFor::ThisDevice)
    }

    /// One person's reminders strictly after `now`, soonest first: their
    /// task reminders, notices and weekly list (D-59, D-140, D-311). For a
    /// channel (D-344) the same plan without what each device tells only
    /// once by itself (new reports, recall matches), and with things marked
    /// private never named.
    pub(crate) fn person_plan(
        &self,
        me: &Member,
        now: Timestamp,
        horizon_days: Option<i64>,
        for_: PlanFor,
    ) -> Result<Vec<ReminderOut>, ApiError> {
        let names = self.names()?;
        let mut by_tz: BTreeMap<String, Vec<(Task, TaskStatus)>> = BTreeMap::new();
        let props: BTreeMap<PropertyId, Property> = self
            .store
            .list::<Property>()?
            .into_iter()
            .map(|p| (p.id, p))
            .collect();
        for (t, s) in self.store.ranked_tasks(me.id, now, false)? {
            // Reminders go to the task's owner (P8).
            if t.owner != me.id {
                continue;
            }
            let tz = props
                .get(&t.property)
                .map(|p| p.time_zone.clone())
                .unwrap_or_else(|| "UTC".into());
            by_tz.entry(tz).or_default().push((t, s));
        }
        let prefs = me.reminders.clone().unwrap_or_default();
        let mut all = Vec::new();
        for (tz, tasks) in by_tz {
            let tz = housewright_core::repo::zone_or_utc(&tz);
            let statuses: Vec<TaskStatus> = tasks.iter().map(|(_, s)| s.clone()).collect();
            let texts: Vec<ReminderText> = tasks
                .iter()
                .map(|(t, _)| {
                    let mut r = reminder_text(t, &names);
                    r.needs = self.missing_clause(t);
                    r
                })
                .collect();
            all.extend(reminders::plan(&PlanInput {
                statuses: &statuses,
                texts: &texts,
                prefs: &prefs,
                now,
                tz: &tz,
                horizon_days: horizon_days.unwrap_or(reminders::DEFAULT_HORIZON_DAYS),
            }));
        }
        let mut out: Vec<ReminderOut> = all.into_iter().map(ReminderOut::from).collect();
        for r in &mut out {
            r.buttons = Some(self.buttons_for(&r.task_id)?);
        }
        out.extend(self.notice_plan(me, &prefs, horizon_days, now, for_)?);
        out.sort_by_key(|a| a.at_ms);
        out.truncate(reminders::MAX_PLANNED);
        Ok(out)
    }

    /// [`Api::reminder_plan`] as the phone schedules it: with what each
    /// reminder may show on the lock screen on this device.
    pub fn scheduled_reminders(
        &self,
        horizon_days: Option<i64>,
    ) -> Result<Vec<ScheduledReminderOut>, ApiError> {
        let hidden = self.lock_screen_hidden()?;
        Ok(self
            .reminder_plan(horizon_days)?
            .into_iter()
            .map(|r| lock_screen(r, hidden))
            .collect())
    }

    fn for_this_device(&self, r: ReminderOut) -> Result<ScheduledReminderOut, ApiError> {
        Ok(lock_screen(r, self.lock_screen_hidden()?))
    }

    /// "Hide reminder details on the lock screen": kept on this device
    /// only (never synced or exported), off unless switched on (the
    /// owner's decision of 2026-11-29).
    pub fn lock_screen_hidden(&self) -> Result<bool, ApiError> {
        Ok(self.store.meta(LOCK_SCREEN_HIDDEN)?.as_deref() == Some("1"))
    }

    /// A reminder for a real task a few seconds from now, so people (and the
    /// Phase 2 proof) can check that notifications and their buttons work.
    fn test_reminder(&self, a: TestReminderArgs) -> Result<ReminderOut, ApiError> {
        let me = self.store.author()?;
        let now = self.store.now();
        let task = match a.task_id {
            Some(id) => self.task(&id)?,
            None => self
                .store
                .ranked_tasks(me, now, false)?
                .into_iter()
                .find(|(_, s)| s.eval.state.is_live())
                .map(|(t, _)| t)
                .ok_or_else(|| {
                    ApiError::invalid("switch on a task first, then try a reminder".to_string())
                })?,
        };
        let names = self.names()?;
        let text = reminder_text(&task, &names);
        let mut body = String::from("Test reminder.");
        if let Some(i) = text.item {
            body.push_str(&format!(" {i}."));
        }
        if let Some(n) = self.missing_clause(&task) {
            body.push(' ');
            body.push_str(&n);
        }
        if let Some(w) = text.why {
            body.push(' ');
            body.push_str(&w);
        }
        let secs = a.in_seconds.unwrap_or(60).clamp(5, 3600);
        Ok(ReminderOut {
            task_id: task.id.to_string(),
            kind: reminders::ReminderKind::Due,
            at_ms: now.as_millisecond() + secs * 1000,
            title: task.title.clone(),
            body,
            open: None,
            buttons: Some(self.buttons_for(&task.id.to_string())?),
        })
    }

    /// D-323: which buttons a task's notification shows. Life-safety tasks
    /// get no one-tap skip.
    fn buttons_for(&self, task_id: &str) -> Result<Buttons, ApiError> {
        let t = self.task(task_id)?;
        let st = self.store.task_status(&t, self.store.now())?;
        Ok(
            if st.priority == housewright_core::priority::PriorityClass::LifeSafety {
                Buttons::LifeSafety
            } else {
                Buttons::Flexible
            },
        )
    }

    /// D-323: a notification's one-tap move. `tomorrow` and `saturday` are
    /// the "When would suit you?" choices of the same names; `skip` moves
    /// the task to its next regular date. Each is a snooze (P7: after a few,
    /// the app asks whether the plan is right).
    fn quick_move(&mut self, id: &str, how: &str) -> Result<QuickMoveOut, ApiError> {
        let t = self.task(id)?;
        let options = self.snooze_options()?;
        let pick = |key: &str| options.iter().find(|o| o.key == key).map(|o| o.date);
        let until = match how {
            "tomorrow" => pick("tomorrow"),
            "saturday" => pick("weekend"),
            "skip" => {
                if self.buttons_for(id)? == Buttons::LifeSafety {
                    return Err(ApiError::invalid(
                        "a safety check is not skipped: move it instead".to_string(),
                    ));
                }
                let p: Property = self.store.fetch(&t.property.to_string())?;
                let tz = housewright_core::repo::zone_or_utc(&p.time_zone);
                let now = self.store.now();
                let dates = housewright_core::calendar::upcoming(&self.store, &t, now, &tz, 800)?;
                // The next regular date after the one now owed.
                let today = self.today_in(&p.time_zone)?;
                dates.into_iter().filter(|d| *d > today).nth(
                    if self
                        .store
                        .task_status(&t, now)?
                        .eval
                        .window
                        .is_some_and(|w| w.due > today)
                    {
                        1
                    } else {
                        0
                    },
                )
            }
            other => {
                return Err(ApiError::invalid(format!("unknown move '{other}'")));
            }
        }
        .ok_or_else(|| {
            ApiError::invalid("this task has no next regular date: move it instead".to_string())
        })?;
        let reason = match how {
            "skip" => "skipped this time",
            _ => "moved from the notification",
        };
        self.store.snooze_task(t.id, until, Some(reason))?;
        Ok(QuickMoveOut {
            until,
            card: self.card_by_id(t.id)?,
        })
    }
}

/// Device-only setting (in `meta`, which is neither synced nor exported).
const LOCK_SCREEN_HIDDEN: &str = "reminders_lock_screen_hidden";

/// The words a hidden reminder shows where anyone can see the phone: no
/// task, thing or place.
pub const LOCK_SCREEN_TITLE: &str = "Housewright";
pub const LOCK_SCREEN_BODY: &str = "A reminder is due. Open Housewright to see it.";

#[derive(Deserialize)]
struct HiddenArgs {
    hidden: bool,
}

fn lock_screen(reminder: ReminderOut, hidden: bool) -> ScheduledReminderOut {
    ScheduledReminderOut {
        reminder,
        public: hidden.then(|| LockScreenText {
            title: LOCK_SCREEN_TITLE.into(),
            body: LOCK_SCREEN_BODY.into(),
        }),
    }
}

impl Api {
    fn profile(&self) -> Result<ProfileOut, ApiError> {
        let p = self.focus_property()?;
        let profile = self.store.profile(p.id)?;
        let climate = profile
            .as_ref()
            .and_then(|x| x.zip.as_ref())
            .and_then(|z| climate_out(&z.value));
        Ok(ProfileOut { profile, climate })
    }

    /// Save the answers and add what they imply. The first time (nothing
    /// switched on yet) a small starting plan is switched on; answering
    /// again only adds things and suggestions (D-65).
    fn onboard(&mut self, a: OnboardArgs) -> Result<StartingPlanOut, ApiError> {
        let p = self.focus_property()?;
        let mut answers = a.profile.answers;
        answers.insert("id".into(), json!(p.id.to_string()));
        if let Some(z) = answers.get("zip").cloned() {
            // Accept a bare string for convenience; store it flagged (D-41).
            if let Some(text) = z.as_str() {
                let text = text.trim();
                if text.is_empty() {
                    answers.remove("zip");
                } else {
                    if housewright_core::climate::parse_zip(text).is_none() {
                        return Err(ApiError::invalid(format!(
                            "'{text}' is not a five-digit ZIP code"
                        )));
                    }
                    answers.insert(
                        "zip".into(),
                        json!({"value": &text[..5], "sensitivity": "normal"}),
                    );
                }
            }
        }
        let profile: Profile = serde_json::from_value(Value::Object(answers))
            .map_err(|e| ApiError::invalid(format!("bad answers: {e}")))?;
        let first_time = !self
            .store
            .list::<Task>()?
            .iter()
            .any(|t| t.property == p.id && t.active);
        let me = self.store.author()?;
        let start = self.today_in(&p.time_zone)?;
        let now = self.store.now();
        let library = &self.library;
        // One transaction: twenty things and their tasks are hundreds of
        // changes, which is slow one by one on the web's storage.
        let (out, picked) = self.store.batch(|s| {
            let out = s.apply_profile(&profile, library, me, start)?;
            let picked = if first_time {
                s.switch_on_starting_plan(p.id, starting_count(&profile), now)?
            } else {
                vec![]
            };
            Ok((out, picked))
        })?;
        self.starting_plan_out(out.new_items.len(), Some(picked))
    }

    /// The switched-on tasks with their reasons. `order` puts the given
    /// tasks first in that order (the plan just chosen).
    fn starting_plan_out(
        &self,
        new_things: usize,
        order: Option<Vec<TaskId>>,
    ) -> Result<StartingPlanOut, ApiError> {
        let p = self.focus_property()?;
        let me = self.store.author()?;
        let now = self.store.now();
        let names = self.names()?;
        let ranked = self.store.ranked_tasks(me, now, true)?;
        let mut on: Vec<(&Task, &TaskStatus)> = ranked
            .iter()
            .filter(|(t, _)| t.active && t.property == p.id)
            .map(|(t, s)| (t, s))
            .collect();
        if let Some(order) = &order {
            on.sort_by_key(|(t, _)| order.iter().position(|x| *x == t.id).unwrap_or(usize::MAX));
        }
        let switched_on = on
            .iter()
            .map(|(t, s)| self.plan_task(t, s, &names))
            .collect();
        let suggested_count = ranked
            .iter()
            .filter(|(t, s)| !t.active && t.property == p.id && s.eval.state.is_live())
            .count();
        let things_recorded = names.items.values().filter(|i| i.property == p.id).count();
        let climate = self
            .store
            .profile(p.id)?
            .and_then(|x| x.zip)
            .and_then(|z| climate_out(&z.value));
        Ok(StartingPlanOut {
            switched_on,
            things_recorded,
            new_things,
            suggested_count,
            climate,
        })
    }

    fn plan_task(&self, t: &Task, s: &TaskStatus, names: &Names) -> PlanTask {
        PlanTask {
            card: self.card(t, s, names),
            why: t.why.as_ref().map(|w| w.text.clone()),
            source: t.why.as_ref().map(|w| w.source.clone()),
        }
    }

    /// "See everything we suggested": switched-off tasks, by thing.
    fn all_suggested(&self) -> Result<Vec<SuggestedGroup>, ApiError> {
        let me = self.store.author()?;
        let now = self.store.now();
        let names = self.names()?;
        let mut groups: Vec<SuggestedGroup> = Vec::new();
        let scope = self.scope()?;
        for (t, s) in self.store.ranked_tasks(me, now, true)? {
            if t.active || !s.eval.state.is_live() || !Self::in_scope(scope, t.property) {
                continue;
            }
            let item = t.item.and_then(|i| names.items.get(&i));
            let key = t.item.map(|i| i.to_string());
            let pt = self.plan_task(&t, &s, &names);
            match groups.iter_mut().find(|g| g.item_id == key) {
                Some(g) => g.tasks.push(pt),
                None => groups.push(SuggestedGroup {
                    item_id: key,
                    item_name: item
                        .map(|i| i.name.clone())
                        .unwrap_or_else(|| "Other".into()),
                    category: item.and_then(|i| i.category.clone()),
                    tasks: vec![pt],
                }),
            }
        }
        Ok(groups)
    }

    fn answer_suggestion(&mut self, a: AnswerArgs) -> Result<AnswerOut, ApiError> {
        let p = self.focus_property()?;
        let me = self.store.author()?;
        let now = self.store.now();
        let library = &self.library;
        let ids = self
            .store
            .batch(|s| s.answer_suggestion(p.id, &a.key, a.answer, library, me, now))?;
        let switched_on = ids
            .into_iter()
            .map(|id| self.card_by_id(id))
            .collect::<Result<_, _>>()?;
        Ok(AnswerOut { switched_on })
    }
}

/// Look up a ZIP code and write the dates out for people.
fn climate_out(zip: &str) -> Option<ClimateOut> {
    let lookup = housewright_core::climate::lookup_us_zip(zip)?;
    let day = |doy: Option<u16>| {
        let d = Date::new(2025, 1, 1)
            .ok()?
            .checked_add(Span::new().days(i64::from(doy?) - 1))
            .ok()?;
        Some(d.strftime("%b %-d").to_string())
    };
    let freezes = lookup.climate.freezes();
    Some(ClimateOut {
        first_frost: day(lookup.climate.first_frost_doy),
        last_frost: day(lookup.climate.last_frost_doy),
        freezes,
        lookup,
    })
}

struct Names {
    items: BTreeMap<ItemId, Item>,
    rooms: BTreeMap<RoomId, String>,
    members: BTreeMap<MemberId, String>,
    /// Property names, only when the household has more than one.
    properties: BTreeMap<PropertyId, String>,
    /// Properties that have units (D-185), to name a task's unit (D-326).
    with_units: BTreeMap<PropertyId, Property>,
}

fn reminder_text(t: &Task, names: &Names) -> ReminderText {
    let item = t.item.and_then(|i| names.items.get(&i));
    ReminderText {
        task: t.id,
        item: item.map(|i| i.name.clone()),
        place: {
            let room = t
                .room
                .or(item.and_then(|i| i.room))
                .and_then(|r| names.rooms.get(&r).cloned());
            // With several properties, say which one (Phase 12).
            match (room, names.properties.get(&t.property)) {
                (Some(r), Some(p)) => Some(format!("{r}, {p}")),
                (None, Some(p)) => Some(p.clone()),
                (r, None) => r,
            }
        },
        why: t.why.as_ref().map(|w| w.text.clone()),
        minutes: t.minutes,
        needs: None,
    }
}

fn parse_value(t: &FieldType, raw: &str) -> Result<FieldValue, ApiError> {
    Ok(match t {
        FieldType::Text => FieldValue::Text(raw.into()),
        FieldType::Number { unit } => FieldValue::Number {
            value: raw
                .parse()
                .map_err(|_| ApiError::invalid(format!("'{raw}' is not a number")))?,
            unit: unit.clone(),
        },
        FieldType::Date => FieldValue::Date(
            raw.parse()
                .map_err(|e| ApiError::invalid(format!("'{raw}' is not a date: {e}")))?,
        ),
        FieldType::YesNo => FieldValue::YesNo(match raw {
            "yes" | "true" => true,
            "no" | "false" => false,
            _ => return Err(ApiError::invalid(format!("'{raw}' should be yes or no"))),
        }),
        FieldType::Choice { .. } => FieldValue::Choice(raw.into()),
        FieldType::Photo => FieldValue::Photo(parse_id(raw, "photo")?),
    })
}

fn value_text(v: &FieldValue) -> String {
    match v {
        FieldValue::Text(s) | FieldValue::Choice(s) => s.clone(),
        FieldValue::Number { value, unit } => match unit {
            Some(u) => format!("{value} {u}"),
            None => value.to_string(),
        },
        FieldValue::Date(d) => d.to_string(),
        FieldValue::YesNo(b) => if *b { "yes" } else { "no" }.into(),
        FieldValue::Photo(_) => "photo".into(),
    }
}

#[derive(Deserialize)]
struct IdArgs {
    id: String,
}

#[derive(Deserialize)]
struct NameArgs {
    name: String,
}
