//! Phase 12, landlord depth: several properties, the portfolio, yearly
//! costs per property, tenant report links, contractor job links, and
//! move-in / move-out inspections.
//!
//! Links (D-179 to D-182): the household's sync server keeps only
//! ciphertext. Everything that arrives through a link is decrypted and
//! checked here, on a household device, kept as plain text, and changes
//! nothing in the plan until a member says so.

use std::collections::BTreeMap;

use housewright_binder::{self as binder, Paper};
use housewright_core::costs;
use housewright_core::landlord::{
    self as ll, ContactPref, Inspection, InspectionKind, InspectionRoom, JobShare, LinkKind,
    LinkReply, LinkReport, LinkShares, Manifest, ManifestJob, ReplyMessage, ReportStatus,
    ShareLink, Signature, Submission, Urgency,
};
use housewright_core::records::NewFile;
use housewright_crypto::encoding::{b64, unb64};
use housewright_crypto::link::{LinkKey, LinkSecret, LinkSigningKey, ReplySecret, id16};
use housewright_crypto::wire::{CreateLink, PostReply, UpdateLink};
use housewright_media::{photo, qr, sheet};
use housewright_sync::SyncClient;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::*;

/// Device-local: the property in view, or "all" (Phase 12).
pub(crate) const CURRENT_PROPERTY: &str = "current_property";
const INBOX_AFTER: &str = "links_inbox_after";
const LINKS_ERROR: &str = "links_last_error";
const LINKS_REFUSED: &str = "links_refused";
const POSTED: &str = "link_reply_posted:";
/// Device-local: the server has confirmed this device's stop of a link.
const STOP_SENT: &str = "link_stop_sent:";
/// Device-local: how many times this device has tried an inbox item.
const ATTEMPTS: &str = "link_attempts:";
const MAX_ATTEMPTS: u32 = 2;
/// Device-local: acknowledgements the server has not taken yet (JSON).
const PENDING_ACKS: &str = "link_pending_acks";
/// The most things one link can have stickers for (D-352): keeps the
/// manifest small.
const MAX_STICKER_THINGS: usize = 200;

/// Commands in this module.
pub const LANDLORD_COMMANDS: &[&str] = &[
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
];

// -- arguments and answers ------------------------------------------------

#[derive(Deserialize)]
pub struct AddPropertyArgs {
    pub name: String,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub time_zone: Option<String>,
}

#[derive(Deserialize)]
pub struct UnitIn {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub room_ids: Vec<String>,
}

#[derive(Deserialize)]
pub struct SavePropertyArgs {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub address: Option<String>,
    #[serde(default)]
    pub units: Option<Vec<UnitIn>>,
}

#[derive(Deserialize)]
pub struct CurrentArgs {
    /// A property id, or null / "all" for all of them.
    #[serde(default)]
    pub id: Option<String>,
}

#[derive(Serialize)]
pub struct UnitOut {
    pub id: String,
    pub name: String,
    pub room_ids: Vec<String>,
}

#[derive(Serialize)]
pub struct PropertyOut {
    pub id: String,
    pub name: String,
    /// Shown to owners only when it is marked sensitive.
    pub address: Option<String>,
    pub time_zone: String,
    pub units: Vec<UnitOut>,
    pub rooms: Vec<RoomDto>,
    pub things: usize,
    pub has_profile: bool,
}

#[derive(Serialize)]
pub struct PortfolioRow {
    pub id: String,
    pub name: String,
    pub units: usize,
    pub things: usize,
    pub due: usize,
    pub overdue: usize,
    pub due_soon: usize,
    pub next_due: Option<Date>,
    pub open_reports: usize,
    pub urgent_reports: usize,
    pub spend_this_year: i64,
    pub warranties_ending: usize,
    pub recalls: usize,
    /// A calm one-line summary ("2 tasks to do this week").
    pub summary: String,
}

#[derive(Serialize)]
pub struct PortfolioOut {
    pub year: i16,
    pub currency: String,
    pub properties: Vec<PortfolioRow>,
}

#[derive(Deserialize, Default)]
pub struct CostReportArgs {
    #[serde(default)]
    pub year: Option<i16>,
    #[serde(default)]
    pub property_id: Option<String>,
}

#[derive(Serialize)]
pub struct CostReportOut {
    pub year: i16,
    pub years: Vec<i16>,
    pub currency: String,
    pub properties: Vec<costs::PropertyYear>,
    pub total: i64,
    pub filename: String,
}

#[derive(Serialize)]
pub struct LinkOut {
    /// For a stopped link: `done` (the server has stopped it), `pending`
    /// (stopped here, the server is told at the next check) or
    /// `other_server` (on a server this household no longer uses).
    pub stop_on_server: Option<String>,
    /// The sync server the link lives on.
    pub server: String,
    pub id: String,
    pub kind: LinkKind,
    pub label: String,
    pub property_id: String,
    pub property_name: String,
    pub unit_name: Option<String>,
    pub task_id: Option<String>,
    pub task_title: Option<String>,
    pub contractor_name: Option<String>,
    /// The whole link, with its secret. Owners and members only.
    pub url: Option<String>,
    /// A link made by a test build before manifests were signed: it no
    /// longer opens and has to be made again (review CR-2).
    pub needs_remaking: bool,
    /// The link as a QR code (SVG).
    pub qr_svg: Option<String>,
    pub created_at: Timestamp,
    pub expires: Timestamp,
    pub revoked_at: Option<Timestamp>,
    pub active: bool,
    pub reports: usize,
    pub open_reports: usize,
    pub shares: LinkShares,
    /// Lasts until move-out (D-328).
    pub until_move_out: bool,
    /// Made for "Report a problem" stickers (D-358).
    pub stickers: bool,
}

#[derive(Deserialize)]
pub struct LinkOptionsArgs {
    #[serde(default)]
    pub property_id: Option<String>,
    #[serde(default)]
    pub unit_id: Option<String>,
}

#[derive(Serialize)]
pub struct EmergencyChoice {
    pub label: String,
    pub phone: String,
    pub from: String,
}

#[derive(Serialize)]
pub struct LinkOptionsOut {
    pub property_id: String,
    pub title: String,
    pub areas: Vec<String>,
    pub emergency: Vec<EmergencyChoice>,
    /// Links need the household's own sync server.
    pub sync_ready: bool,
    pub server: Option<String>,
}

#[derive(Deserialize)]
pub struct ReportLinkArgs {
    pub property_id: String,
    #[serde(default)]
    pub unit_id: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub areas: Vec<String>,
    #[serde(default)]
    pub emergency: Vec<(String, String)>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub days: Option<u32>,
    /// Lasts while the tenant lives there (D-328): renewed by the
    /// household's devices, stopped by a move-out inspection.
    #[serde(default)]
    pub until_move_out: bool,
    /// Made for "Report a problem" stickers (D-358).
    #[serde(default)]
    pub stickers: bool,
}

#[derive(Deserialize)]
pub struct ReportStickersArgs {
    pub link_id: String,
    /// For `prepare_report_stickers`: the things to add to the link; for
    /// `remove_report_stickers`: the things to take off it.
    #[serde(default)]
    pub item_ids: Vec<String>,
    /// The person has confirmed putting stickers on a link that was not
    /// made for them (a tenant's own link, D-358).
    #[serde(default)]
    pub confirm_shared: bool,
}

/// One "Report a problem" sticker (D-352).
#[derive(Serialize)]
pub struct ReportStickerOut {
    #[serde(flatten)]
    pub sticker: StickerOut,
    /// Already offered by the link's page (printing needs this).
    pub on_link: bool,
}

#[derive(Serialize)]
pub struct ReportStickersOut {
    pub link: LinkOut,
    pub presets: Vec<SheetPreset>,
    /// The property's things that can have a sticker on this link.
    pub stickers: Vec<ReportStickerOut>,
    /// How many of the property's things are marked private, so have no
    /// sticker here (D-41): a count, never their names.
    pub private_left_out: usize,
}

/// What a "Report a problem" sticker says above the thing's name.
pub(crate) const REPORT_STICKER_HEADING: &str = "Report a problem";

#[derive(Deserialize)]
pub struct JobLinkArgs {
    pub task_id: String,
    #[serde(default)]
    pub contractor_id: Option<String>,
    #[serde(default = "yes")]
    pub include_steps: bool,
    #[serde(default = "yes")]
    pub include_place: bool,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub photo_ids: Vec<String>,
    #[serde(default)]
    pub days: Option<u32>,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
pub struct ExtendArgs {
    pub id: String,
    pub days: u32,
}

#[derive(Serialize, Default)]
pub struct LinksCheckOut {
    pub new_reports: usize,
    pub refused: usize,
    pub replies_sent: usize,
    pub error: Option<String>,
}

#[derive(Serialize)]
pub struct LinksStatusOut {
    /// Why the last check did not bring everything in, in plain words.
    pub last_error: Option<String>,
    /// Submissions refused on this device so far (forged, damaged, wrong).
    pub refused: usize,
    /// The tenant page on a hosted server did not match its release
    /// (D-216): new links are paused.
    pub page_warning: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct ReportsArgs {
    #[serde(default)]
    pub open_only: bool,
    #[serde(default)]
    pub link_id: Option<String>,
}

#[derive(Serialize)]
pub struct ReportRow {
    pub id: String,
    pub kind: LinkKind,
    pub link_label: String,
    pub property_name: String,
    pub unit_id: Option<String>,
    pub unit_name: Option<String>,
    pub received_at: Timestamp,
    pub area: Option<String>,
    pub urgency: Urgency,
    pub text: String,
    pub photos: usize,
    pub done: bool,
    pub status: ReportStatus,
    pub status_label: String,
    pub task_id: Option<String>,
    /// The thing it is about, when sent from a sticker (D-352).
    pub item_id: Option<String>,
    pub item_name: Option<String>,
}

#[derive(Serialize)]
pub struct ReplyOut {
    pub at: Timestamp,
    pub by_name: String,
    pub status_label: Option<String>,
    pub text: String,
}

#[derive(Serialize)]
pub struct ReportDetailOut {
    #[serde(flatten)]
    pub row: ReportRow,
    pub name: Option<String>,
    pub contact: Option<String>,
    pub contact_pref: Option<ContactPref>,
    pub photo_ids: Vec<String>,
    pub replies: Vec<ReplyOut>,
    pub task_title: Option<String>,
    pub completion_id: Option<String>,
    /// For a job update: the task and contractor it is about.
    pub job_task_id: Option<String>,
    pub contractor_name: Option<String>,
    pub link_active: bool,
}

#[derive(Deserialize)]
pub struct ReportStatusArgs {
    pub id: String,
    pub status: ReportStatus,
    #[serde(default)]
    pub text: Option<String>,
}

#[derive(Deserialize)]
pub struct ReportTaskArgs {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub owner_id: Option<String>,
    #[serde(default)]
    pub contractor_id: Option<String>,
    #[serde(default)]
    pub room_id: Option<String>,
    #[serde(default)]
    pub item_id: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Deserialize)]
pub struct ConfirmJobArgs {
    pub id: String,
    #[serde(default)]
    pub message: Option<String>,
    /// Confirm although another update through the same link was already
    /// confirmed (the job was done twice).
    #[serde(default)]
    pub again: bool,
}

#[derive(Deserialize)]
pub struct NewInspectionArgs {
    pub property_id: String,
    #[serde(default)]
    pub unit_id: Option<String>,
    pub kind: InspectionKind,
    #[serde(default)]
    pub date: Option<Date>,
    #[serde(default)]
    pub tenant: Option<String>,
    #[serde(default)]
    pub compare_to: Option<String>,
}

#[derive(Deserialize)]
pub struct SaveInspectionArgs {
    pub id: String,
    #[serde(default)]
    pub date: Option<Date>,
    #[serde(default)]
    pub tenant: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub rooms: Option<Vec<InspectionRoom>>,
}

#[derive(Deserialize)]
pub struct SignArgs {
    pub id: String,
    pub name: String,
    pub role: String,
    #[serde(default)]
    pub date: Option<Date>,
}

#[derive(Deserialize)]
pub struct InspectionPdfArgs {
    pub id: String,
    #[serde(default)]
    pub paper: Option<Paper>,
}

#[derive(Serialize)]
pub struct InspectionRow {
    pub id: String,
    pub kind: InspectionKind,
    pub kind_label: String,
    pub property_name: String,
    pub unit_name: Option<String>,
    pub date: Date,
    pub tenant: Option<String>,
    pub signed: usize,
    pub lines: usize,
    pub checked: usize,
    pub compare_to: Option<String>,
}

#[derive(Serialize)]
pub struct InspectionOut {
    #[serde(flatten)]
    pub row: InspectionRow,
    pub inspection: Inspection,
    pub compare: Vec<ll::CompareRow>,
    pub before_date: Option<Date>,
    pub filename: String,
}

/// One contractor's open jobs, each with its own job link (D-330).
#[derive(Serialize)]
pub struct ContractorJobsOut {
    pub contractor_name: String,
    pub jobs: Vec<ContractorJob>,
    /// Every job's link in one message to copy and send, or none when
    /// there is no open job with a working link.
    pub message: Option<String>,
}

#[derive(Serialize)]
pub struct ContractorJob {
    pub task_id: String,
    pub task_title: String,
    pub link_id: String,
    pub url: Option<String>,
    pub expires: Timestamp,
}

#[derive(Deserialize)]
pub struct AlarmLogArgs {
    #[serde(default)]
    pub property_id: Option<String>,
    /// One unit's own alarms; none for every alarm at the property.
    #[serde(default)]
    pub unit_id: Option<String>,
}

/// The smoke and CO alarm log (D-329).
#[derive(Serialize)]
pub struct AlarmLogOut {
    pub property_id: String,
    pub property_name: String,
    pub unit_id: Option<String>,
    pub unit_name: Option<String>,
    pub units: Vec<UnitOut>,
    /// Alarms recorded there, so an empty log can say "no tests yet" apart
    /// from "no alarms recorded".
    pub alarms: usize,
    pub lines: Vec<AlarmLogRow>,
    pub filename: String,
}

#[derive(Serialize)]
pub struct AlarmLogRow {
    pub completion_id: String,
    pub date: Date,
    pub kind: ll::AlarmKind,
    pub kind_label: String,
    pub alarm: String,
    pub room: Option<String>,
    pub unit_name: Option<String>,
    pub task: String,
    pub result: Option<String>,
    pub who: String,
}

fn blank(s: Option<String>) -> Option<String> {
    s.map(|x| x.trim().to_string()).filter(|x| !x.is_empty())
}

fn ms(t: Timestamp) -> u64 {
    t.as_millisecond().max(0) as u64
}

fn link_url(server: &str, fragment: &str) -> String {
    format!("{}/l/#{fragment}", server.trim_end_matches('/'))
}

/// The link as handed out: the secret and the fingerprint of the key that
/// signs its manifest. `None` for a link with no signing key (made before
/// manifests were signed) or whose stored keys do not read.
fn link_fragment(l: &ShareLink) -> Option<String> {
    let secret = LinkSecret::from_token(&l.secret.value).ok()?;
    let sk = LinkSigningKey::from_b64(&l.signing_key.as_ref()?.value).ok()?;
    Some(secret.fragment(&sk.public()))
}

fn reply_hex(id: LinkReplyId) -> String {
    housewright_crypto::encoding::hex(id.0.as_bytes())
}

fn offline(e: housewright_sync::SyncError) -> ApiError {
    e.into()
}

impl Api {
    pub(crate) fn landlord_call(&mut self, cmd: &str, a: Value) -> Option<Result<Value, ApiError>> {
        if !LANDLORD_COMMANDS.contains(&cmd) {
            return None;
        }
        Some(self.landlord_dispatch(cmd, a))
    }

    fn landlord_dispatch(&mut self, cmd: &str, a: Value) -> Result<Value, ApiError> {
        match cmd {
            "properties" => ok(self.properties_out()?),
            "add_property" => {
                let a: AddPropertyArgs = args(a)?;
                ok(self.add_property(a)?)
            }
            "save_property" => {
                let a: SavePropertyArgs = args(a)?;
                ok(self.save_property(a)?)
            }
            "set_current_property" => {
                let a: CurrentArgs = args(a)?;
                match blank(a.id).filter(|i| i != "all") {
                    Some(id) => {
                        let pid: PropertyId = parse_id(&id, "property")?;
                        let _: Property = self.store.fetch(&pid.to_string())?;
                        self.store.set_meta(CURRENT_PROPERTY, &pid.to_string())?;
                    }
                    None => self.store.set_meta(CURRENT_PROPERTY, "all")?,
                }
                ok(self.status()?)
            }
            "portfolio" => ok(self.portfolio()?),
            "cost_report" => {
                let a: CostReportArgs = args(a)?;
                ok(self.cost_report(a)?)
            }
            "share_links" => ok(self.share_links()?),
            "link_options" => {
                let a: LinkOptionsArgs = args(a)?;
                ok(self.link_options(a)?)
            }
            "create_report_link" => {
                let a: ReportLinkArgs = args(a)?;
                ok(self.create_report_link(a)?)
            }
            "create_job_link" => {
                let a: JobLinkArgs = args(a)?;
                ok(self.create_job_link(a)?)
            }
            "revoke_link" => {
                let a: IdArgs = args(a)?;
                ok(self.revoke_link(&a.id)?)
            }
            "extend_link" => {
                let a: ExtendArgs = args(a)?;
                ok(self.extend_link(a)?)
            }
            "links_check" => ok(self.links_check()),
            "report_stickers" => {
                let a: ReportStickersArgs = args(a)?;
                ok(self.report_stickers(&a.link_id)?)
            }
            "prepare_report_stickers" => {
                let a: ReportStickersArgs = args(a)?;
                ok(self.prepare_report_stickers(a)?)
            }
            "remove_report_stickers" => {
                let a: ReportStickersArgs = args(a)?;
                ok(self.remove_report_stickers(a)?)
            }
            "links_status" => {
                self.need_writer()?;
                ok(LinksStatusOut {
                    last_error: self.store.meta(LINKS_ERROR)?.filter(|e| !e.is_empty()),
                    refused: self
                        .store
                        .meta(LINKS_REFUSED)?
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0),
                    page_warning: self.page_warning(),
                })
            }
            "reports" => {
                let a: ReportsArgs = args(a)?;
                ok(self.reports(a)?)
            }
            "report" => {
                let a: IdArgs = args(a)?;
                ok(self.report_detail(&a.id, true)?)
            }
            "report_status" => {
                let a: ReportStatusArgs = args(a)?;
                ok(self.report_status(a)?)
            }
            "report_to_task" => {
                let a: ReportTaskArgs = args(a)?;
                ok(self.report_to_task(a)?)
            }
            "confirm_job" => {
                let a: ConfirmJobArgs = args(a)?;
                ok(self.confirm_job(a)?)
            }
            "delete_report" => {
                let a: IdArgs = args(a)?;
                self.need_writer()?;
                let id: LinkReportId = parse_id(&a.id, "report")?;
                let _: LinkReport = self.store.fetch(&id.to_string())?;
                self.store.delete(EntityKind::LinkReport, &id.to_string())?;
                ok(())
            }
            "inspections" => ok(self.inspections()?),
            "new_inspection" => {
                let a: NewInspectionArgs = args(a)?;
                ok(self.new_inspection(a)?)
            }
            "inspection" => {
                let a: IdArgs = args(a)?;
                ok(self.inspection_out(&a.id)?)
            }
            "save_inspection" => {
                let a: SaveInspectionArgs = args(a)?;
                ok(self.save_inspection(a)?)
            }
            "sign_inspection" => {
                let a: SignArgs = args(a)?;
                ok(self.sign_inspection(a)?)
            }
            "delete_inspection" => {
                let a: IdArgs = args(a)?;
                self.need_writer()?;
                let id: InspectionId = parse_id(&a.id, "inspection")?;
                let _: Inspection = self.store.fetch(&id.to_string())?;
                self.store.delete(EntityKind::Inspection, &id.to_string())?;
                ok(())
            }
            "contractor_jobs" => {
                let a: IdArgs = args(a)?;
                ok(self.contractor_jobs(&a.id)?)
            }
            "alarm_log" => {
                let a: AlarmLogArgs = args(a)?;
                ok(self.alarm_log(&a)?)
            }
            other => Err(ApiError::invalid(format!("unknown command '{other}'"))),
        }
    }

    pub(crate) fn need_writer(&self) -> Result<Member, ApiError> {
        let me = self.me()?;
        if me.role.can_edit_plan() {
            Ok(me)
        } else {
            Err(ApiError::invalid(
                "ask the household's owner or a member to do this".to_string(),
            ))
        }
    }

    // -- properties ---------------------------------------------------------

    fn property_out(&self, p: &Property) -> Result<PropertyOut, ApiError> {
        let see = self.me()?.role.can_see_sensitive();
        let mut rooms: Vec<RoomDto> = self
            .store
            .list_by::<Room>("property", &p.id.to_string())?
            .into_iter()
            .map(|r| RoomDto {
                id: r.id.to_string(),
                name: r.name,
            })
            .collect();
        rooms.sort_by_key(|r| r.name.to_lowercase());
        Ok(PropertyOut {
            id: p.id.to_string(),
            name: p.name.clone(),
            address: p
                .address
                .as_ref()
                .filter(|a| see || a.sensitivity == Sensitivity::Normal)
                .map(|a| a.value.clone()),
            time_zone: p.time_zone.clone(),
            units: p
                .units
                .iter()
                .map(|u| UnitOut {
                    id: u.id.clone(),
                    name: u.name.clone(),
                    room_ids: u.rooms.iter().map(|r| r.to_string()).collect(),
                })
                .collect(),
            rooms,
            things: self
                .store
                .list_by::<Item>("property", &p.id.to_string())?
                .len(),
            has_profile: self.store.profile(p.id)?.is_some(),
        })
    }

    fn properties_out(&self) -> Result<Vec<PropertyOut>, ApiError> {
        self.store
            .list::<Property>()?
            .iter()
            .map(|p| self.property_out(p))
            .collect()
    }

    /// "Add another property" (Phase 12): a new house with the household's
    /// time zone; the home questions follow, for that property.
    fn add_property(&mut self, a: AddPropertyArgs) -> Result<PropertyOut, ApiError> {
        let me = self.me()?;
        if !me.role.can_manage_members() {
            return Err(ApiError::invalid(
                "only the household's owner can add a property".to_string(),
            ));
        }
        let name = a.name.trim();
        if name.is_empty() {
            return Err(ApiError::invalid(
                "a name for the property is needed".to_string(),
            ));
        }
        let tz = blank(a.time_zone).unwrap_or(self.household()?.time_zone);
        jiff::tz::TimeZone::get(&tz)?;
        let p = Property {
            id: PropertyId::new(),
            name: name.chars().take(120).collect(),
            // An address is personal: sensitive unless the owner says (D-41).
            address: blank(a.address).map(Flagged::sensitive),
            time_zone: tz,
            climate: housewright_core::schedule::Climate::default(),
            units: vec![],
        };
        self.store.put(&p)?;
        self.store.set_meta(CURRENT_PROPERTY, &p.id.to_string())?;
        self.property_out(&p)
    }

    fn save_property(&mut self, a: SavePropertyArgs) -> Result<PropertyOut, ApiError> {
        self.need_writer()?;
        let id: PropertyId = parse_id(&a.id, "property")?;
        let mut p: Property = self.store.fetch(&id.to_string())?;
        let name = a.name.trim();
        if name.is_empty() {
            return Err(ApiError::invalid(
                "a name for the property is needed".to_string(),
            ));
        }
        p.name = name.chars().take(120).collect();
        if let Some(addr) = a.address {
            p.address = blank(Some(addr)).map(|v| Flagged {
                value: v,
                sensitivity: p
                    .address
                    .as_ref()
                    .map(|x| x.sensitivity)
                    .unwrap_or(Sensitivity::Sensitive),
            });
        }
        if let Some(units) = a.units {
            let rooms: Vec<Room> = self.store.list_by("property", &id.to_string())?;
            let mut out = Vec::new();
            for u in units {
                let n = u.name.trim();
                if n.is_empty() {
                    continue;
                }
                let mut ids = Vec::new();
                for r in u.room_ids {
                    let rid: RoomId = parse_id(&r, "room")?;
                    if !rooms.iter().any(|x| x.id == rid) {
                        return Err(ApiError::invalid(
                            "that room is in another property".to_string(),
                        ));
                    }
                    ids.push(rid);
                }
                out.push(Unit {
                    id: blank(u.id).unwrap_or_else(uuid_string),
                    name: n.chars().take(80).collect(),
                    rooms: ids,
                });
            }
            p.units = out;
        }
        self.store.put(&p)?;
        self.property_out(&p)
    }

    // -- the portfolio --------------------------------------------------------

    fn portfolio(&self) -> Result<PortfolioOut, ApiError> {
        let props: Vec<Property> = self.store.list()?;
        let me = self.store.author()?;
        let now = self.store.now();
        let ranked = self.store.ranked_tasks(me, now, false)?;
        let reports: Vec<LinkReport> = self.store.list()?;
        let ledger = costs::ledger(&self.store)?;
        let items: Vec<Item> = self.store.list()?;
        let recalls = self.recall_alerts_by_property()?;
        let first_tz = props
            .first()
            .map(|p| p.time_zone.clone())
            .unwrap_or_default();
        let year = self.today_in(&first_tz)?.year();
        let mut rows = Vec::new();
        for p in &props {
            let today = self.today_in(&p.time_zone)?;
            let (mut due, mut overdue, mut soon) = (0, 0, 0);
            let mut next_due: Option<Date> = None;
            for (t, s) in ranked
                .iter()
                .filter(|(t, _)| t.property == p.id && t.active)
            {
                let _ = t;
                match s.eval.state {
                    TaskState::Overdue => overdue += 1,
                    TaskState::Due => due += 1,
                    TaskState::DueSoon => soon += 1,
                    _ => {}
                }
                if s.eval.state.is_live()
                    && let Some(w) = s.eval.window
                {
                    next_due = Some(next_due.map_or(w.due, |d: Date| d.min(w.due)));
                }
            }
            let open: Vec<&LinkReport> = reports
                .iter()
                .filter(|r| r.property == p.id && r.status.open())
                .collect();
            let spend = costs::year_report(&ledger, year, Some(p.id))
                .first()
                .map(|y| y.total)
                .unwrap_or(0);
            let soon_limit = add_days(today, 90);
            let warranties_ending = items
                .iter()
                .filter(|i| i.property == p.id)
                .filter_map(|i| crate::alerts::warranty_out(i, today))
                .filter(|w| w.ends >= today && w.ends <= soon_limit)
                .count();
            let things = items.iter().filter(|i| i.property == p.id).count();
            let todo = due + overdue;
            let urgent = open
                .iter()
                .filter(|r| r.urgency == Urgency::Emergency)
                .count();
            let mut parts = Vec::new();
            if urgent > 0 {
                parts.push(format!(
                    "{urgent} urgent {}",
                    if urgent == 1 { "report" } else { "reports" }
                ));
            } else if !open.is_empty() {
                parts.push(format!(
                    "{} open {}",
                    open.len(),
                    if open.len() == 1 { "report" } else { "reports" }
                ));
            }
            if todo > 0 {
                parts.push(format!(
                    "{todo} {} to do",
                    if todo == 1 { "task" } else { "tasks" }
                ));
            } else if soon > 0 {
                parts.push(format!("{soon} coming up"));
            }
            let summary = if parts.is_empty() {
                "Nothing needs you right now".to_string()
            } else {
                parts.join(", ")
            };
            rows.push(PortfolioRow {
                id: p.id.to_string(),
                name: p.name.clone(),
                units: p.units.len(),
                things,
                due,
                overdue,
                due_soon: soon,
                next_due,
                open_reports: open.len(),
                urgent_reports: urgent,
                spend_this_year: spend,
                warranties_ending,
                recalls: recalls.get(&p.id).copied().unwrap_or(0),
                summary,
            });
        }
        Ok(PortfolioOut {
            year,
            currency: self.household()?.currency().to_string(),
            properties: rows,
        })
    }

    // -- costs per property ---------------------------------------------------

    fn cost_report(&self, a: CostReportArgs) -> Result<CostReportOut, ApiError> {
        self.need_writer()?;
        let ledger = costs::ledger(&self.store)?;
        let years = costs::years(&ledger);
        let p = self.first_property()?;
        let this_year = self.today_in(&p.time_zone)?.year();
        let year = a.year.unwrap_or(this_year);
        let pid = blank(a.property_id)
            .map(|x| parse_id::<PropertyId>(&x, "property"))
            .transpose()?;
        let properties = costs::year_report(&ledger, year, pid);
        let total = properties.iter().map(|p| p.total).sum();
        let mut years = years;
        if !years.contains(&this_year) {
            years.insert(0, this_year);
        }
        Ok(CostReportOut {
            year,
            years,
            currency: self.household()?.currency().to_string(),
            properties,
            total,
            filename: format!("housewright-costs-{year}.csv"),
        })
    }

    pub(crate) fn landlord_download(
        &mut self,
        cmd: &str,
        a: Value,
    ) -> Option<Result<Vec<u8>, ApiError>> {
        Some(match cmd {
            "costs_csv" => args(a).and_then(|a: CostReportArgs| {
                self.need_writer()?;
                let ledger = costs::ledger(&self.store)?;
                let p = self.first_property()?;
                let year = a.year.unwrap_or(self.today_in(&p.time_zone)?.year());
                let pid = blank(a.property_id)
                    .map(|x| parse_id::<PropertyId>(&x, "property"))
                    .transpose()?;
                let currency = self.household()?.currency().to_string();
                Ok(costs::year_csv(&ledger, year, pid, &currency).into_bytes())
            }),
            "inspection_bundle" => args(a).and_then(|a: InspectionPdfArgs| {
                self.inspection_bundle(&a)?
                    .to_zip()
                    .map_err(|e| ApiError::internal(e.to_string()))
            }),
            "inspection_pdf" => args(a).and_then(|a: InspectionPdfArgs| self.inspection_pdf(&a)),
            "alarm_log_csv" => args(a).and_then(|a: AlarmLogArgs| self.alarm_log_csv(&a)),
            _ => return None,
        })
    }

    // -- links ------------------------------------------------------------

    fn link_out(&self, l: &ShareLink, with_secret: bool) -> Result<LinkOut, ApiError> {
        let p: Option<Property> = self.store.get(&l.property.to_string())?;
        let reports: Vec<LinkReport> = self.store.list_by("link", &l.id.to_string())?;
        let task: Option<Task> = match l.task {
            Some(t) => self.store.get(&t.to_string())?,
            None => None,
        };
        let contractor: Option<Contractor> = match l.contractor {
            Some(c) => self.store.get(&c.to_string())?,
            None => None,
        };
        let url = if with_secret {
            link_fragment(l).map(|f| link_url(&l.server, &f))
        } else {
            None
        };
        let now = self.store.now();
        Ok(LinkOut {
            id: l.id.to_string(),
            kind: l.kind,
            label: l.label.clone(),
            property_id: l.property.to_string(),
            property_name: p.as_ref().map(|p| p.name.clone()).unwrap_or_default(),
            unit_name: l
                .unit
                .as_deref()
                .and_then(|u| p.as_ref().and_then(|p| p.unit(u)).map(|u| u.name.clone())),
            task_id: l.task.map(|t| t.to_string()),
            task_title: task.map(|t| t.title),
            contractor_name: contractor.map(|c| c.name),
            qr_svg: match (&url, l.active(now)) {
                (Some(u), true) => qr::svg(u).ok(),
                _ => None,
            },
            url,
            needs_remaking: !l.usable(),
            created_at: l.created_at,
            expires: l.expires,
            revoked_at: l.revoked_at,
            stop_on_server: match l.revoked_at {
                None => None,
                Some(_) => Some(
                    if !same_server(
                        &l.server,
                        &SyncClient::link_server(&self.store).unwrap_or_default(),
                    ) {
                        "other_server".to_string()
                    } else if self.store.meta(&format!("{STOP_SENT}{}", l.id))?.as_deref()
                        == Some("1")
                    {
                        "done".to_string()
                    } else {
                        "pending".to_string()
                    },
                ),
            },
            server: l.server.clone(),
            active: l.active(now),
            reports: reports.len(),
            open_reports: reports.iter().filter(|r| r.status.open()).count(),
            shares: l.shares.clone(),
            until_move_out: l.until_move_out,
            stickers: l.stickers,
        })
    }

    fn share_links(&self) -> Result<Vec<LinkOut>, ApiError> {
        let me = self.me()?;
        let scope = self.scope()?;
        let mut links: Vec<ShareLink> = self
            .store
            .list::<ShareLink>()?
            .into_iter()
            .filter(|l| Self::in_scope(scope, l.property))
            .collect();
        links.sort_by_key(|a| std::cmp::Reverse(a.created_at));
        links
            .iter()
            .map(|l| self.link_out(l, me.role.can_edit_plan()))
            .collect()
    }

    fn rooms_for(&self, p: &Property, unit: Option<&str>) -> Result<Vec<Room>, ApiError> {
        let mut rooms: Vec<Room> = self.store.list_by("property", &p.id.to_string())?;
        if let Some(u) = unit.and_then(|u| p.unit(u)) {
            let in_other: Vec<RoomId> = p
                .units
                .iter()
                .filter(|x| x.id != u.id)
                .flat_map(|x| x.rooms.iter().copied())
                .collect();
            rooms.retain(|r| u.rooms.contains(&r.id) || !in_other.contains(&r.id));
        }
        rooms.sort_by_key(|r| r.name.to_lowercase());
        Ok(rooms)
    }

    fn link_options(&self, a: LinkOptionsArgs) -> Result<LinkOptionsOut, ApiError> {
        self.need_writer()?;
        let p = match blank(a.property_id) {
            Some(id) => self
                .store
                .fetch::<Property>(&parse_id::<PropertyId>(&id, "property")?.to_string())?,
            None => self.focus_property()?,
        };
        let unit = blank(a.unit_id);
        let mut areas: Vec<String> = self
            .rooms_for(&p, unit.as_deref())?
            .into_iter()
            .map(|r| r.name)
            .collect();
        for extra in ["Outside", "Whole home"] {
            if !areas.iter().any(|x| x.eq_ignore_ascii_case(extra)) {
                areas.push(extra.into());
            }
        }
        let mut emergency = Vec::new();
        for c in self.store.list::<Contractor>()? {
            if let Some(ph) = c.phone.as_deref().filter(|p| digits(p) >= 7) {
                emergency.push(EmergencyChoice {
                    label: match &c.trades.first() {
                        Some(t) => format!("{} ({t})", c.name),
                        None => c.name.clone(),
                    },
                    phone: ph.to_string(),
                    from: if c.emergency {
                        "Emergency contact".into()
                    } else {
                        "Contractor".into()
                    },
                });
            }
        }
        emergency.sort_by_key(|e| e.from != "Emergency contact");
        for f in self.store.list_by::<Fact>("property", &p.id.to_string())? {
            if f.sensitivity == Sensitivity::Normal && digits(&f.value) >= 7 && f.value.len() <= 40
            {
                emergency.push(EmergencyChoice {
                    label: f.label.clone(),
                    phone: f.value.clone(),
                    from: "Home facts".into(),
                });
            }
        }
        let server = SyncClient::link_server(&self.store).ok();
        Ok(LinkOptionsOut {
            property_id: p.id.to_string(),
            title: match unit.as_deref().and_then(|u| p.unit(u)) {
                Some(u) => format!("{}, {}", p.name, u.name),
                None => p.name.clone(),
            },
            areas,
            emergency,
            sync_ready: server.is_some() && self.sync.is_some(),
            server,
        })
    }

    fn need_link_server(&self) -> Result<String, ApiError> {
        if self.sync.is_none() {
            return Err(ApiError {
                code: "unavailable".into(),
                message: "This version of the app cannot make links.".into(),
            });
        }
        SyncClient::link_server(&self.store).map_err(|_| ApiError {
            code: "needs_sync".into(),
            message: "Links live on your own sync server. Set up sync first (Settings, Sync and devices).".into(),
        })
    }

    /// Make the secret and keys, send the encrypted manifest, then record
    /// the link. Nothing is recorded if the server did not take it.
    #[allow(clippy::too_many_arguments)]
    fn make_link(
        &mut self,
        kind: LinkKind,
        property: PropertyId,
        unit: Option<String>,
        task: Option<TaskId>,
        contractor: Option<ContractorId>,
        label: String,
        shares: LinkShares,
        manifest_job: Option<ManifestJob>,
        days: u32,
        until_move_out: bool,
        stickers: bool,
    ) -> Result<LinkOut, ApiError> {
        let me = self.need_writer()?;
        let server = self.need_link_server()?;
        // On Housewright hosting the page the link opens must be the
        // published release (Owner, Q-42; D-216).
        self.hosted_page_gate(&server)?;
        let secret = LinkSecret::generate()?;
        let key = LinkKey::generate()?;
        let signing = LinkSigningKey::generate()?;
        let now = self.store.now();
        let version = u64::try_from(now.as_millisecond()).unwrap_or(1).max(1);
        let days = days.clamp(1, 400);
        let expires = now
            .checked_add(jiff::SignedDuration::from_hours(24 * i64::from(days)))
            .map_err(|e| ApiError::internal(e.to_string()))?;
        let manifest = Manifest {
            v: 1,
            kind,
            title: shares.title.clone(),
            areas: shares.areas.clone(),
            emergency: shares.emergency.clone(),
            note: shares.note.clone(),
            pk: key.public().to_b64(),
            expires_ms: ms(expires),
            job: manifest_job,
            things: vec![],
        };
        let json = serde_json::to_vec(&manifest).map_err(|e| ApiError::internal(e.to_string()))?;
        let sealed = secret.seal_manifest(&signing, version, &json)?;
        // The same limit as the server's (N2).
        if sealed.len() > ll::limits::MANIFEST_BYTES {
            return Err(ApiError::invalid(
                "that is too much to share in one link: include fewer photos".to_string(),
            ));
        }
        let req = CreateLink {
            id: secret.id_hex(),
            kind: match kind {
                LinkKind::Report => "report".into(),
                LinkKind::Job => "job".into(),
            },
            token_hash: secret.server_token_hash(),
            expires_ms: ms(expires),
            manifest: b64(&sealed),
        };
        let store = &self.store;
        self.sync
            .as_mut()
            .expect("checked")
            .link_create(store, &req)
            .map_err(offline)?;
        let l = ShareLink {
            id: ShareLinkId::new(),
            kind,
            property,
            unit,
            task,
            contractor,
            label,
            server,
            server_id: secret.id_hex(),
            secret: Flagged::sensitive(secret.token()),
            private_key: Flagged::sensitive(key.to_b64()),
            signing_key: Some(Flagged::sensitive(signing.to_b64())),
            manifest_version: version,
            shares,
            created_by: me.id,
            created_at: now,
            expires,
            revoked_at: None,
            until_move_out: until_move_out && kind == LinkKind::Report,
            stickers: stickers && kind == LinkKind::Report,
        };
        self.store.put(&l)?;
        self.link_out(&l, true)
    }

    fn create_report_link(&mut self, a: ReportLinkArgs) -> Result<LinkOut, ApiError> {
        let pid: PropertyId = parse_id(&a.property_id, "property")?;
        let p: Property = self.store.fetch(&pid.to_string())?;
        let unit = blank(a.unit_id);
        let unit_name = match unit.as_deref() {
            Some(u) => Some(
                p.unit(u)
                    .ok_or_else(|| ApiError::invalid("no such unit".to_string()))?
                    .name
                    .clone(),
            ),
            None => None,
        };
        let default_title = match &unit_name {
            Some(u) => format!("{}, {u}", p.name),
            None => p.name.clone(),
        };
        let clean = |s: &str, n| ll::clean_text(s, n, false);
        let title = blank(a.title)
            .map(|t| clean(&t, 120))
            .unwrap_or(default_title.clone());
        let areas: Vec<String> = a
            .areas
            .iter()
            .map(|x| clean(x, ll::limits::SHORT))
            .filter(|x| !x.is_empty())
            .take(60)
            .collect();
        let emergency: Vec<(String, String)> = a
            .emergency
            .iter()
            .map(|(l, n)| (clean(l, 80), clean(n, 40)))
            .filter(|(l, n)| !l.is_empty() && digits(n) >= 3)
            .take(8)
            .collect();
        let shares = LinkShares {
            title,
            areas,
            emergency,
            note: blank(a.note).map(|n| ll::clean_text(&n, 500, true)),
            job: None,
            things: vec![],
        };
        let label = blank(a.label).unwrap_or_else(|| format!("Tenants at {default_title}"));
        self.make_link(
            LinkKind::Report,
            pid,
            unit,
            None,
            None,
            label,
            shares,
            None,
            if a.until_move_out {
                ll::TENANCY_RENEW_DAYS
            } else {
                a.days.unwrap_or(365)
            },
            a.until_move_out,
            a.stickers,
        )
    }

    fn create_job_link(&mut self, a: JobLinkArgs) -> Result<LinkOut, ApiError> {
        let t = self.task(&a.task_id)?;
        let contractor: Option<Contractor> =
            match blank(a.contractor_id).or(t.contractor.map(|c| c.to_string())) {
                Some(c) => Some(
                    self.store
                        .fetch(&parse_id::<ContractorId>(&c, "contractor")?.to_string())?,
                ),
                None => None,
            };
        let names = self.names()?;
        let item = t.item.and_then(|i| names.items.get(&i));
        // A thing marked sensitive (a safe, valuables) is never named or
        // located through a link, and its photos never go in one (L1).
        let sensitive_thing = item.is_some_and(|i| i.sensitivity == Sensitivity::Sensitive);
        // A thing whose whereabouts are marked sensitive is treated the same
        // for "where it is", as the binder treats it (review CO-10).
        let private_place = item.is_some_and(private_location);
        let place = if a.include_place && !sensitive_thing && !private_place {
            let room = t
                .room
                .or(item.and_then(|i| i.room))
                .and_then(|r| names.rooms.get(&r).cloned());
            let mut parts: Vec<String> = Vec::new();
            if let Some(i) = item {
                parts.push(i.name.clone());
            }
            if let Some(r) = room {
                parts.push(r);
            }
            (!parts.is_empty()).then(|| parts.join(", "))
        } else {
            None
        };
        // The parts list can identify a sensitive thing's model: left out
        // (review P4, D-193).
        let resolved = if sensitive_thing {
            vec![]
        } else {
            self.resolved_needs(&t, true)
        };
        let needs: Vec<String> = resolved
            .into_iter()
            .map(|n| {
                let name = n
                    .part_name
                    .clone()
                    .unwrap_or_else(|| n.supply.replace(['_', '-'], " "));
                match n.attr {
                    Some(at) => format!("{name} ({at})"),
                    None => name,
                }
            })
            .collect();
        let mut photo_ids = Vec::new();
        let mut photos_b64 = Vec::new();
        for pid in a.photo_ids.iter().take(4) {
            let id: AttachmentId = parse_id(pid, "photo")?;
            let att: Attachment = self.store.fetch(&id.to_string())?;
            if !self.shareable_photo(&att, &t)? {
                return Err(ApiError::invalid(
                    "only photos of this task's own thing, not marked sensitive, can go in a link"
                        .to_string(),
                ));
            }
            // A photo whose file is missing or does not read is left out;
            // the link is still made (review CO-7, CO-8).
            if let Some(b) = self.link_photo_b64(&att) {
                photos_b64.push(b);
                photo_ids.push(id);
            }
        }
        let notes = blank(a.notes).map(|n| ll::clean_text(&n, 2000, true));
        let steps = if a.include_steps {
            t.steps.clone()
        } else {
            vec![]
        };
        let p: Property = self.store.fetch(&t.property.to_string())?;
        let job = JobShare {
            title: t.title.clone(),
            place: place.clone(),
            steps: steps.clone(),
            notes: notes.clone(),
            needs: needs.clone(),
            photos: photo_ids,
        };
        let shares = LinkShares {
            title: format!("{} at {}", t.title, p.name),
            areas: vec![],
            emergency: vec![],
            note: None,
            job: Some(job),
            things: vec![],
        };
        let mj = ManifestJob {
            title: t.title.clone(),
            place,
            steps,
            notes,
            needs,
            photos: photos_b64,
        };
        let label = contractor
            .as_ref()
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "Job link".into());
        self.make_link(
            LinkKind::Job,
            t.property,
            None,
            Some(t.id),
            contractor.map(|c| c.id),
            label,
            shares,
            Some(mj),
            a.days.unwrap_or(30),
            false,
            false,
        )
    }

    fn link(&self, id: &str) -> Result<ShareLink, ApiError> {
        let id: ShareLinkId = parse_id(id, "link")?;
        Ok(self.store.fetch(&id.to_string())?)
    }

    /// Stop a link. It is stopped here at once (nothing more is imported
    /// from it); the server is told now, or at the next check by any of the
    /// household's devices if this one is offline (D-191).
    fn revoke_link(&mut self, id: &str) -> Result<LinkOut, ApiError> {
        self.need_writer()?;
        let mut l = self.link(id)?;
        if l.revoked_at.is_none() {
            l.revoked_at = Some(self.store.now());
            self.store.put(&l)?;
        }
        self.retry_revokes();
        self.link_out(&l, true)
    }

    /// Every device tells the server about every stopped link until the
    /// server has said yes to that device once (L3, D-191): `revoked_at`
    /// syncs, so a stop pressed on a phone that then stays offline is
    /// still carried out by any other device. The server's stop is
    /// idempotent; a link it no longer knows counts as stopped.
    fn retry_revokes(&mut self) {
        let Some(c) = self.sync.as_mut() else {
            return;
        };
        let Ok(links) = self.store.list::<ShareLink>() else {
            return;
        };
        let current = SyncClient::link_server(&self.store).unwrap_or_default();
        let same = |a: &str| same_server(a, &current);
        for l in links.iter().filter(|l| l.revoked_at.is_some()) {
            // A link made on another sync server (the household moved) can
            // be stopped only there; this device cannot reach it, so it is
            // not marked stopped (review P6; SECURITY.md).
            if !same(&l.server) {
                continue;
            }
            let key = format!("{STOP_SENT}{}", l.id);
            if self.store.meta(&key).ok().flatten().as_deref() == Some("1") {
                continue;
            }
            match c.link_revoke(&self.store, &l.server_id) {
                Ok(()) => {
                    let _ = self.store.set_meta(&key, "1");
                }
                Err(housewright_sync::SyncError::Server { status: 404, .. }) => {
                    let _ = self.store.set_meta(&key, "1");
                }
                Err(_) => {}
            }
        }
    }

    /// Whether a photo may go in a job link (L1, review CO-10). Allowed,
    /// not blocked: only an image, not marked sensitive, attached to the
    /// task's own thing, which is itself not marked sensitive. Everything
    /// else (completion photos, inspection photos, floor plans, other
    /// things' and home facts' photos) stays out.
    fn shareable_photo(&self, att: &Attachment, task: &Task) -> Result<bool, ApiError> {
        if att.sensitivity == Sensitivity::Sensitive || !att.media_type.starts_with("image/") {
            return Ok(false);
        }
        let Some(item_id) = task.item else {
            return Ok(false);
        };
        if att.about.kind != EntityKind::Item || att.about.id != item_id.to_string() {
            return Ok(false);
        }
        Ok(self
            .store
            .get::<Item>(&att.about.id)?
            .is_some_and(|i| i.sensitivity != Sensitivity::Sensitive))
    }

    /// A photo shrunk for a job link's manifest (1024 px, quality 75), or
    /// `None` when its file is missing or does not read. A stored file may
    /// have come from another device, so it is decoded with the link
    /// budget (`decode_stored`: JPEG only, bounded size and memory; CO-8).
    fn link_photo_b64(&self, att: &Attachment) -> Option<String> {
        let Ok(Some(bytes)) = self.blobs.get(&att.sha256) else {
            return None;
        };
        let img = photo::decode_stored(&bytes).ok()?;
        let small = photo::fit(&img, 1024);
        let jpg = photo::encode_jpeg(&small, 75).ok()?;
        use base64::Engine as _;
        Some(base64::engine::general_purpose::STANDARD.encode(&jpg))
    }

    fn extend_link(&mut self, a: ExtendArgs) -> Result<LinkOut, ApiError> {
        self.need_writer()?;
        let l = self.link(&a.id)?;
        if l.revoked_at.is_some() {
            return Err(ApiError::invalid(
                "a stopped link cannot be started again; make a new one".to_string(),
            ));
        }
        let expires = self
            .store
            .now()
            .checked_add(jiff::SignedDuration::from_hours(
                24 * i64::from(a.days.clamp(1, 400)),
            ))
            .map_err(|e| ApiError::internal(e.to_string()))?;
        let l = self.reseal_link(l, expires)?;
        self.link_out(&l, true)
    }

    /// Send a link's manifest again, made afresh from the household's
    /// records, with a new version and the given expiry; record it only
    /// once the server has taken it. Used by Extend and by stickers
    /// (D-352).
    fn reseal_link(&mut self, mut l: ShareLink, expires: Timestamp) -> Result<ShareLink, ApiError> {
        let Some(signing) = l.signing_key.as_ref() else {
            return Err(ApiError::invalid(
                "this link was made by an earlier version of the app and no longer opens: stop it and make a new one"
                    .to_string(),
            ));
        };
        let signing = LinkSigningKey::from_b64(&signing.value)?;
        let secret = LinkSecret::from_token(&l.secret.value)?;
        let key = LinkKey::from_b64(&l.private_key.value)?;
        let now = self.store.now();
        let version = l.next_manifest_version(now);
        // The manifest is sent again, its job photos made again from the
        // household's copies (N3), still only those that may be shared.
        let task: Option<Task> = match l.task {
            Some(t) => self.store.get(&t.to_string())?,
            None => None,
        };
        let hidden_place = match task.as_ref().and_then(|t| t.item) {
            Some(i) => self
                .store
                .get::<Item>(&i.to_string())?
                .is_none_or(|i| i.sensitivity == Sensitivity::Sensitive || private_location(&i)),
            None => false,
        };
        let mut job_photos = Vec::new();
        for id in l
            .shares
            .job
            .as_ref()
            .map(|j| j.photos.clone())
            .unwrap_or_default()
        {
            if let Some(att) = self.store.get::<Attachment>(&id.to_string())?
                && let Some(t) = task.as_ref()
                && self.shareable_photo(&att, t)?
                && let Some(b) = self.link_photo_b64(&att)
            {
                job_photos.push(b);
            }
        }
        let things = self.manifest_things(&l, &secret)?;
        let manifest = Manifest {
            v: 1,
            kind: l.kind,
            title: l.shares.title.clone(),
            areas: l.shares.areas.clone(),
            emergency: l.shares.emergency.clone(),
            note: l.shares.note.clone(),
            pk: key.public().to_b64(),
            expires_ms: ms(expires),
            job: l.shares.job.as_ref().map(|j| ManifestJob {
                title: j.title.clone(),
                // Left out now if the thing, or where it is, has been
                // marked sensitive since the link was made.
                place: j.place.clone().filter(|_| !hidden_place),
                steps: j.steps.clone(),
                notes: j.notes.clone(),
                needs: j.needs.clone(),
                photos: job_photos.clone(),
            }),
            things,
        };
        let json = serde_json::to_vec(&manifest).map_err(|e| ApiError::internal(e.to_string()))?;
        let sealed = secret.seal_manifest(&signing, version, &json)?;
        if sealed.len() > ll::limits::MANIFEST_BYTES {
            return Err(ApiError::invalid(
                "that is too much to share in one link: include fewer photos".to_string(),
            ));
        }
        self.need_link_server()?;
        let store = &self.store;
        self.sync
            .as_mut()
            .expect("checked")
            .link_update(
                store,
                &l.server_id,
                &UpdateLink {
                    expires_ms: ms(expires),
                    manifest: b64(&sealed),
                },
            )
            .map_err(offline)?;
        l.expires = expires;
        l.manifest_version = version;
        self.store.put(&l)?;
        Ok(l)
    }

    /// What the page lists for a link's sticker things (D-352): only
    /// things that are still there and not marked sensitive, by the
    /// household's own name; the room only when it is one of the link's
    /// areas and the thing's place is not private.
    fn manifest_things(
        &self,
        l: &ShareLink,
        secret: &LinkSecret,
    ) -> Result<Vec<ll::ManifestThing>, ApiError> {
        if l.kind != LinkKind::Report {
            return Ok(vec![]);
        }
        let names = self.names()?;
        let rooms = self.sticker_rooms(l)?;
        let mut out = Vec::new();
        for id in &l.shares.things {
            let Some(i) = self.store.get::<Item>(&id.to_string())? else {
                continue;
            };
            if !sticker_eligible(&i, l, &rooms) {
                continue;
            }
            let area = if private_location(&i) {
                None
            } else {
                i.room
                    .and_then(|r| names.rooms.get(&r).cloned())
                    .filter(|r| l.shares.areas.iter().any(|a| a == r))
            };
            out.push(ll::ManifestThing {
                h: secret.thing_hint(&id.to_string()),
                name: ll::clean_text(&i.name, ll::limits::SHORT, false),
                area,
            });
        }
        Ok(out)
    }

    /// The thing a sticker hint points at on this link (D-352): one of the
    /// link's sticker things that is still on this device and may still
    /// have a sticker (L1: a thing marked private since is not named on
    /// the report, so it never reaches a task title).
    fn sticker_thing(
        &self,
        secret: &LinkSecret,
        l: &ShareLink,
        hint: &str,
    ) -> Result<Option<ItemId>, ApiError> {
        let Some(id) = l
            .shares
            .things
            .iter()
            .copied()
            .find(|i| secret.thing_hint(&i.to_string()) == hint)
        else {
            return Ok(None);
        };
        let rooms = self.sticker_rooms(l)?;
        Ok(match self.store.get::<Item>(&id.to_string())? {
            Some(i) => sticker_eligible(&i, l, &rooms).then_some(i.id),
            // Not on this device yet (review N-L3): keep it, so the report
            // names its thing once the record arrives.
            None => Some(id),
        })
    }

    /// The thing a report from a sticker is about, checked now against its
    /// link (review N3-L1): only while the thing is on this device, at the
    /// link's property, in the link's unit if it has one, and not marked
    /// private. Otherwise the report names no thing (the name of a private
    /// thing stays hidden, D-354).
    fn report_thing(
        &self,
        r: &LinkReport,
        l: Option<&ShareLink>,
    ) -> Result<Option<Item>, ApiError> {
        let (Some(id), Some(l)) = (r.item, l) else {
            return Ok(None);
        };
        let Some(i) = self.store.get::<Item>(&id.to_string())? else {
            return Ok(None);
        };
        let rooms = self.sticker_rooms(l)?;
        Ok(sticker_eligible(&i, l, &rooms).then_some(i))
    }

    /// For a unit's link, the rooms that are that unit's own (D-359): a
    /// sticker on that link may only be for a thing in one of them, so a
    /// unit's page never lists other units' or shared things, and a report
    /// through it is never filed under the wrong unit. `None` for a link
    /// for the whole property.
    fn sticker_rooms(&self, l: &ShareLink) -> Result<Option<Vec<RoomId>>, ApiError> {
        let Some(u) = l.unit.as_deref() else {
            return Ok(None);
        };
        let p: Option<Property> = self.store.get(&l.property.to_string())?;
        Ok(Some(
            p.as_ref()
                .and_then(|p| p.unit(u))
                .map(|u| u.rooms.clone())
                .unwrap_or_default(),
        ))
    }

    /// A report link that can carry stickers: a report link of this
    /// household, still working, made with a signing key.
    fn sticker_link(&self, id: &str) -> Result<ShareLink, ApiError> {
        self.need_writer()?;
        let l = self.link(id)?;
        if l.kind != LinkKind::Report {
            return Err(ApiError::invalid(
                "stickers use a report link, not a job link".to_string(),
            ));
        }
        if !l.usable() {
            return Err(ApiError::invalid(
                "this link was made by an earlier version of the app and no longer opens: stop it and make a new one"
                    .to_string(),
            ));
        }
        if !l.active(self.store.now()) {
            return Err(ApiError::invalid(
                "this link has stopped or run out, so stickers for it would not work: choose another link or make a new one"
                    .to_string(),
            ));
        }
        Ok(l)
    }

    /// The property's things as "Report a problem" stickers for one link
    /// (D-352). Nothing is sent anywhere.
    fn report_stickers(&self, link_id: &str) -> Result<ReportStickersOut, ApiError> {
        let l = self.sticker_link(link_id)?;
        let secret = LinkSecret::from_token(&l.secret.value)?;
        let names = self.names()?;
        let mut items: Vec<Item> = self.store.list_by("property", &l.property.to_string())?;
        items.sort_by_key(|i| i.name.to_lowercase());
        let private_left_out = items
            .iter()
            .filter(|i| i.sensitivity == Sensitivity::Sensitive)
            .count();
        let rooms = self.sticker_rooms(&l)?;
        let mut stickers = Vec::new();
        for i in items.iter().filter(|i| sticker_eligible(i, &l, &rooms)) {
            let Some(url) = sticker_url(&l, &secret, i.id) else {
                continue;
            };
            stickers.push(ReportStickerOut {
                sticker: StickerOut {
                    item_id: i.id.to_string(),
                    name: i.name.clone(),
                    room_name: i.room.and_then(|r| names.rooms.get(&r).cloned()),
                    code: REPORT_STICKER_HEADING.into(),
                    qr_svg: qr::svg(&url).map_err(|e| ApiError::internal(e.to_string()))?,
                    url,
                },
                on_link: l.shares.things.contains(&i.id),
            });
        }
        Ok(ReportStickersOut {
            link: self.link_out(&l, true)?,
            presets: sheet::presets()
                .into_iter()
                .map(|(k, lb, layout)| SheetPreset {
                    key: k.into(),
                    label: lb.into(),
                    layout,
                })
                .collect(),
            stickers,
            private_left_out,
        })
    }

    /// Add things to a link's stickers and send its manifest again, with
    /// the same expiry (D-352). Needs the sync server, and a page there
    /// new enough to read sticker links.
    fn prepare_report_stickers(
        &mut self,
        a: ReportStickersArgs,
    ) -> Result<ReportStickersOut, ApiError> {
        let mut l = self.sticker_link(&a.link_id)?;
        let server = self.need_link_server()?;
        if !same_server(&l.server, &server) {
            return Err(ApiError::invalid(
                "this link lives on a sync server this household no longer uses: make a new link for the stickers"
                    .to_string(),
            ));
        }
        let rooms = self.sticker_rooms(&l)?;
        let mut add = Vec::new();
        for id in &a.item_ids {
            let id: ItemId = parse_id(id, "thing")?;
            let i: Item = self.store.fetch(&id.to_string())?;
            if i.property != l.property {
                return Err(ApiError::invalid(
                    "a sticker can only be for a thing at the link's property".to_string(),
                ));
            }
            if i.sensitivity != Sensitivity::Sensitive && !sticker_eligible(&i, &l, &rooms) {
                return Err(ApiError::invalid(format!(
                    "\"{}\" is not in one of this unit's own rooms: use a link for the whole property for it",
                    i.name
                )));
            }
            if i.sensitivity == Sensitivity::Sensitive {
                return Err(ApiError::invalid(format!(
                    "\"{}\" is marked private, so it cannot have a sticker anyone can scan",
                    i.name
                )));
            }
            if !l.shares.things.contains(&id) && !add.contains(&id) {
                add.push(id);
            }
        }
        if add.is_empty() {
            return self.report_stickers(&a.link_id);
        }
        // A link not made for stickers (a tenant's own) shares its quota
        // and its Stop with everyone who sees a sticker (D-358).
        if !l.stickers && !a.confirm_shared {
            return Err(ApiError {
                code: "confirm_shared".into(),
                message: format!(
                    "\"{}\" was not made for stickers. Anyone who sees a sticker could use up its daily reports, and stopping it would stop the stickers too. Make a new link for the stickers instead, or confirm.",
                    l.label
                ),
            });
        }
        if l.shares.things.len() + add.len() > MAX_STICKER_THINGS {
            return Err(ApiError::invalid(format!(
                "one link can have stickers for at most {MAX_STICKER_THINGS} things"
            )));
        }
        // The page on the server must read sticker links, or every sticker
        // printed now would open an error (D-216, D-352).
        self.sticker_page_gate(&server)?;
        l.shares.things.extend(add);
        let expires = l.expires;
        self.reseal_link(l, expires)?;
        self.report_stickers(&a.link_id)
    }

    /// Stickers are printed only when the server's page is a genuine
    /// release that reads them (D-352): this app's own page, or a newer
    /// one signed by a trusted key; stricter than the link check on a
    /// self-hosted server, which only warns about a different page (D-216).
    fn sticker_page_gate(&mut self, server: &str) -> Result<(), ApiError> {
        match self.page_check_now(server) {
            Ok(c) if c.matches
                && c.served_release >= housewright_crypto::page::STICKER_PAGE_RELEASE =>
            {
                Ok(())
            }
            Ok(_) => Err(ApiError {
                code: "page_too_old".into(),
                message: "Your sync server's problem-report page is not the one this app knows, or is older, so a sticker could open an error. Update the sync server to the same version as the app, then try again.".into(),
            }),
            Err(_) => Err(ApiError {
                code: "page_unchecked".into(),
                message: "Couldn't check the problem-report page on your sync server just now. Try again when you're online.".into(),
            }),
        }
    }

    /// Keep each sticker link's page in step with the household's records
    /// (D-354, D-360). Runs only after a sync that finished (the caller
    /// says so), and skips a link while any of its things is not on this
    /// device yet, so a device that has not caught up never sends an older
    /// list (review N-L3). A thing confirmed removed (its record is
    /// deleted, N-L2), or here and now marked private, at another property
    /// or outside the link's unit, is taken off the link. Then the list the
    /// page would get is compared with the manifest the server actually
    /// serves, which is the only truth when two devices updated the link at
    /// once (N-L1), and sent again when they differ.
    fn tidy_sticker_things(&mut self) {
        let Ok(links) = self.store.list::<ShareLink>() else {
            return;
        };
        let current = SyncClient::link_server(&self.store).unwrap_or_default();
        let now = self.store.now();
        'links: for mut l in links.into_iter().filter(|l| {
            l.kind == LinkKind::Report
                && (!l.shares.things.is_empty() || l.stickers)
                && l.active(now)
                && l.usable()
                && same_server(&l.server, &current)
        }) {
            let Ok(rooms) = self.sticker_rooms(&l) else {
                continue;
            };
            let mut keep = Vec::new();
            // A thing not on this device yet, or whose record does not read.
            let mut missing = false;
            for id in &l.shares.things {
                match self.store.raw(EntityKind::Item, &id.to_string()) {
                    Ok(Some(r)) if r.deleted => continue,
                    Ok(Some(_)) => {}
                    _ => {
                        missing = true;
                        keep.push(*id);
                        continue;
                    }
                }
                match self.store.get::<Item>(&id.to_string()) {
                    Ok(Some(i)) if sticker_eligible(&i, &l, &rooms) => keep.push(*id),
                    Ok(Some(_)) => {}
                    _ => {
                        missing = true;
                        keep.push(*id);
                    }
                }
            }
            let dropped = keep.len() != l.shares.things.len();
            // While a thing is missing here, this device does not compare
            // lists (it would send an older one), but a thing that must
            // leave the page (marked private, moved) still does: the page
            // is sent again without it, the missing one kept on the link
            // and back on the page at the next sync (review N3-L2, D-354).
            if missing && !dropped {
                continue 'links;
            }
            l.shares.things = keep;
            let (Ok(secret), Some(Ok(sk))) = (
                LinkSecret::from_token(&l.secret.value),
                l.signing_key
                    .as_ref()
                    .map(|k| LinkSigningKey::from_b64(&k.value)),
            ) else {
                continue;
            };
            let Ok(things) = self.manifest_things(&l, &secret) else {
                continue;
            };
            if !dropped {
                let token = secret.server_token();
                let Some(c) = self.sync.as_mut() else {
                    return;
                };
                let served = match c.link_page_manifest(&l.server, &l.server_id, &token) {
                    Ok(Some(m)) => m,
                    // Gone from the server, or offline: nothing to do now.
                    _ => continue,
                };
                let same = unb64(&served)
                    .ok()
                    .and_then(|w| secret.open_manifest(&sk.public().fingerprint(), &w).ok())
                    .and_then(|(_, json)| serde_json::from_slice::<Manifest>(&json).ok())
                    .is_some_and(|m| m.things == things);
                if same {
                    continue;
                }
            }
            let expires = l.expires;
            let _ = self.reseal_link(l, expires);
        }
    }

    /// Take things off a link's stickers and send its manifest again
    /// (D-361). Their printed stickers then open the plain form.
    fn remove_report_stickers(
        &mut self,
        a: ReportStickersArgs,
    ) -> Result<ReportStickersOut, ApiError> {
        let mut l = self.sticker_link(&a.link_id)?;
        let ids: Vec<ItemId> = a
            .item_ids
            .iter()
            .map(|i| parse_id::<ItemId>(i, "thing"))
            .collect::<Result<_, _>>()?;
        let before = l.shares.things.len();
        l.shares.things.retain(|i| !ids.contains(i));
        if l.shares.things.len() != before {
            let server = self.need_link_server()?;
            if !same_server(&l.server, &server) {
                return Err(ApiError::invalid(
                    "this link lives on a sync server this household no longer uses: stop it and make a new link for the stickers"
                        .to_string(),
                ));
            }
            let expires = l.expires;
            self.reseal_link(l, expires)?;
        }
        self.report_stickers(&a.link_id)
    }

    /// Stickers for the PDF (D-352): only things already offered by the
    /// link's page, in the order given.
    pub(crate) fn report_sticker_sheet(
        &self,
        link_id: &str,
        item_ids: Option<Vec<String>>,
    ) -> Result<Vec<sheet::Sticker>, ApiError> {
        let l = self.sticker_link(link_id)?;
        let secret = LinkSecret::from_token(&l.secret.value)?;
        let rooms = self.sticker_rooms(&l)?;
        let ids: Vec<ItemId> = match item_ids {
            Some(ids) => ids
                .iter()
                .map(|i| parse_id::<ItemId>(i, "thing"))
                .collect::<Result<_, _>>()?,
            None => l.shares.things.clone(),
        };
        let mut out = Vec::new();
        for id in ids {
            if !l.shares.things.contains(&id) {
                return Err(ApiError::invalid(
                    "get the stickers ready first: a thing is not on this link yet".to_string(),
                ));
            }
            let i: Item = self.store.fetch(&id.to_string())?;
            if !sticker_eligible(&i, &l, &rooms) {
                return Err(ApiError::invalid(format!(
                    "\"{}\" cannot have a sticker on this link: it is marked private, or not in this unit's own rooms",
                    i.name
                )));
            }
            out.push(sheet::Sticker {
                url: sticker_url(&l, &secret, id)
                    .ok_or_else(|| ApiError::internal("the link's keys do not read".to_string()))?,
                code: REPORT_STICKER_HEADING.into(),
                name: i.name,
            });
        }
        Ok(out)
    }

    /// Fetch what arrived, send replies not yet sent, retry stopped links.
    /// Never fails: problems are reported in the answer and the status.
    pub(crate) fn links_check(&mut self) -> LinksCheckOut {
        // Whether a sync finished just before this check (review N-L3); it
        // counts for this check only.
        let caught_up = std::mem::take(&mut self.links_caught_up);
        let mut out = LinksCheckOut::default();
        if self.sync.is_none() || !SyncClient::is_set_up(&self.store).unwrap_or(false) {
            return out;
        }
        let Ok(me) = self.me() else {
            return out;
        };
        if !me.role.can_edit_plan() {
            return out;
        }
        let links: Vec<ShareLink> = self.store.list().unwrap_or_default();
        if links.is_empty() {
            return out;
        }
        self.tenancy_links();
        // Only after a sync that finished: a device that is behind would
        // otherwise send the page an older list (review N-L3).
        if caught_up {
            self.tidy_sticker_things();
        }
        // Renewals and sticker changes above may have changed the links:
        // what arrives is matched against the records as they are now (L1).
        let links: Vec<ShareLink> = self.store.list().unwrap_or(links);
        self.retry_revokes();
        out.replies_sent = self.post_replies();
        match self.fetch_inbox(&links) {
            Ok((n, refused, notice)) => {
                out.new_reports = n;
                out.refused = refused;
                let _ = self
                    .store
                    .set_meta(LINKS_ERROR, notice.as_deref().unwrap_or(""));
                out.error = notice;
            }
            Err(e) => {
                let msg = format!(
                    "Some reports could not be brought in on this device ({}). It tries again at the next check.",
                    e.message.trim_end_matches('.')
                );
                let _ = self.store.set_meta(LINKS_ERROR, &msg);
                out.error = Some(msg);
            }
        }
        out
    }

    /// "Lasts until move-out" report links (D-328). A move-out inspection
    /// of the link's property (or unit) dated after the link was made, once
    /// its day has come, stops the link exactly as "Stop this link" does
    /// (D-191 carries it to the server). Otherwise a link within
    /// [`ll::TENANCY_RENEW_WITHIN_DAYS`] of its end is renewed for another
    /// year, the same "Extend" any member can press: the server's limits
    /// (400 days a record, the per-link quotas) are unchanged. A renewal
    /// that fails is tried at the next check; if none succeeds the link
    /// runs out like any other (closed, not open, when nobody is looking).
    fn tenancy_links(&mut self) {
        let Ok(links) = self.store.list::<ShareLink>() else {
            return;
        };
        if !links.iter().any(|l| l.until_move_out) {
            return;
        }
        let inspections: Vec<Inspection> = self.store.list().unwrap_or_default();
        let current = SyncClient::link_server(&self.store).unwrap_or_default();
        let now = self.store.now();
        for l in links.into_iter().filter(|l| {
            l.until_move_out
                && l.kind == LinkKind::Report
                && l.revoked_at.is_none()
                && l.usable()
                && same_server(&l.server, &current)
        }) {
            let Ok(p) = self.store.fetch::<Property>(&l.property.to_string()) else {
                continue;
            };
            let tz = housewright_core::repo::zone_or_utc(&p.time_zone);
            let today = housewright_core::schedule::civil_date(now, &tz);
            let made_on = housewright_core::schedule::civil_date(l.created_at, &tz);
            if inspections
                .iter()
                .any(|i| ll::moved_out(&l, made_on, i, today))
            {
                let _ = self.revoke_link(&l.id.to_string());
                continue;
            }
            let renew_from = l.expires.checked_sub(jiff::SignedDuration::from_hours(
                24 * ll::TENANCY_RENEW_WITHIN_DAYS,
            ));
            if renew_from.is_ok_and(|r| now >= r) {
                let _ = self.extend_link(ExtendArgs {
                    id: l.id.to_string(),
                    days: ll::TENANCY_RENEW_DAYS,
                });
            }
        }
    }

    /// What came in, what was refused, and a notice when a link's reports
    /// cannot be opened on this device.
    fn fetch_inbox(
        &mut self,
        links: &[ShareLink],
    ) -> Result<(usize, usize, Option<String>), ApiError> {
        let mut after: u64 = self
            .store
            .meta(INBOX_AFTER)?
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let (mut new, mut refused) = (0, 0);
        let mut stopped_early: Option<ApiError> = None;
        let mut bad_links: Vec<String> = Vec::new();
        self.retry_acks();
        'pages: for _page in 0..20 {
            let store = &self.store;
            let inbox = self
                .sync
                .as_mut()
                .expect("checked")
                .link_inbox(store, after)?;
            for item in &inbox.items {
                // Counted before the work and cleared after it, so it counts
                // only imports that never finished (the app died, say on a
                // hostile photo). After two, this device skips the item
                // locally; it is not acknowledged, so another device may
                // still import it, and the server's purge removes it in the
                // end (M3, review P1).
                let attempt_key = format!("{ATTEMPTS}{}:{}", item.link_id, item.report_id);
                let tries: u32 = self
                    .store
                    .meta(&attempt_key)?
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                if tries >= MAX_ATTEMPTS {
                    refused += 1;
                    after = after.max(item.seq);
                    self.store.set_meta(INBOX_AFTER, &after.to_string())?;
                    continue;
                }
                self.store
                    .set_meta(&attempt_key, &(tries + 1).to_string())?;
                let outcome = match self.import_item(links, item) {
                    Ok(o) => o,
                    Err(e) => {
                        // A transient failure (storage, the disk): nothing
                        // is acknowledged and the cursor stays, so this
                        // device tries again at the next check (P1).
                        self.store.set_meta(&attempt_key, "")?;
                        stopped_early = Some(e);
                        break 'pages;
                    }
                };
                self.store.set_meta(&attempt_key, "")?;
                match outcome {
                    Outcome::Imported => new += 1,
                    Outcome::Refused => refused += 1,
                    _ => {}
                }
                // Acknowledged only when every device would reach the same
                // outcome (review P1): imported, already here, after a
                // synced stop, or refused for what it is (tag, decryption,
                // format, kind, size). A report for a link this device does
                // not know yet is left for another device.
                if outcome == Outcome::BadLink && !bad_links.contains(&item.link_id) {
                    bad_links.push(item.link_id.clone());
                }
                if outcome.acknowledge() {
                    // A failed acknowledgement is kept and sent again at
                    // the next check (review Q3).
                    self.ack_or_keep(&item.link_id, &item.report_id);
                }
                after = after.max(item.seq);
                self.store.set_meta(INBOX_AFTER, &after.to_string())?;
            }
            if !inbox.more || inbox.items.is_empty() {
                break;
            }
        }
        if refused > 0 {
            let before: usize = self
                .store
                .meta(LINKS_REFUSED)?
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            self.store
                .set_meta(LINKS_REFUSED, &(before + refused).to_string())?;
        }
        if let Some(e) = stopped_early {
            return Err(e);
        }
        let notice = (!bad_links.is_empty()).then(|| {
            let names: Vec<String> = links
                .iter()
                .filter(|l| bad_links.contains(&l.server_id))
                .map(|l| l.label.clone())
                .collect();
            format!(
                "Reports through {} cannot be opened on this device: the link's saved key is damaged. Other links still work. Stop that link and make a new one.",
                names.join(", ")
            )
        });
        Ok((new, refused, notice))
    }

    /// Acknowledge a report to the server, or keep it to send again.
    fn ack_or_keep(&mut self, link: &str, report: &str) {
        let store = &self.store;
        let sent = match self.sync.as_mut() {
            Some(_) if self.link_ack_fault => false,
            Some(c) => c.link_ack(store, link, report).is_ok(),
            None => false,
        };
        if !sent {
            let mut pending = self.pending_acks();
            let pair = (link.to_string(), report.to_string());
            if !pending.contains(&pair) {
                pending.push(pair);
            }
            self.save_pending_acks(&pending);
        }
    }

    fn pending_acks(&self) -> Vec<(String, String)> {
        self.store
            .meta(PENDING_ACKS)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save_pending_acks(&mut self, v: &[(String, String)]) {
        let _ = self.store.set_meta(
            PENDING_ACKS,
            &serde_json::to_string(v).unwrap_or_else(|_| "[]".into()),
        );
    }

    /// Send acknowledgements that failed before (review Q3).
    fn retry_acks(&mut self) {
        let pending = self.pending_acks();
        if pending.is_empty() {
            return;
        }
        let mut left = Vec::new();
        for (link, report) in pending {
            let store = &self.store;
            let ok = match self.sync.as_mut() {
                Some(c) => match c.link_ack(store, &link, &report) {
                    Ok(()) => true,
                    // The link is gone from the server: nothing to drop.
                    Err(housewright_sync::SyncError::Server { status: 404, .. }) => true,
                    Err(_) => false,
                },
                None => false,
            };
            if !ok {
                left.push((link, report));
            }
        }
        self.save_pending_acks(&left);
    }

    /// One inbox item. `Err` is a transient failure on this device
    /// (storage, the disk, the household's own records unreadable): the
    /// item is neither acknowledged nor passed, and is tried again.
    fn import_item(
        &mut self,
        links: &[ShareLink],
        item: &housewright_crypto::wire::InboxItem,
    ) -> Result<Outcome, ApiError> {
        let Some(l) = links.iter().find(|l| l.server_id == item.link_id) else {
            return Ok(Outcome::UnknownLink);
        };
        let Ok(received) = Timestamp::from_millisecond(item.received_ms as i64) else {
            return Ok(Outcome::Refused);
        };
        // A stop the household made wins over whatever the server says
        // (D-180).
        if l.revoked_at.is_some_and(|r| received > r) {
            return Ok(Outcome::AfterStop);
        }
        // Expiry is the server's to enforce, but a server that ignored it
        // (a bug, an old build) is caught here too. This device's copy may
        // predate an "Extend" that has not synced yet, so the item is only
        // passed over here, never acknowledged: a device with the newer
        // record imports it (review P1, Q4).
        if received > l.expires {
            return Ok(Outcome::Deferred);
        }
        let rid = ll::report_id_for(l.id, &item.report_id);
        if self
            .store
            .raw(EntityKind::LinkReport, &rid.to_string())?
            .is_some()
        {
            return Ok(Outcome::Present);
        }
        // A link record whose secret or key does not open is a problem
        // with that one link: its items are passed over (not acknowledged)
        // and the others still come in (review Q1).
        let (Ok(secret), Ok(key)) = (
            LinkSecret::from_token(&l.secret.value),
            LinkKey::from_b64(&l.private_key.value),
        ) else {
            return Ok(Outcome::BadLink);
        };
        // From here, a failure is about the item itself, and every device
        // would refuse it the same way.
        let checked = match open_item(&secret, &key, l, item) {
            Ok(c) => c,
            Err(_) => return Ok(Outcome::Refused),
        };
        if self.link_import_fault {
            return Err(ApiError::internal(
                "injected import failure (test)".to_string(),
            ));
        }
        // Photos are decoded and saved again here, so only pixels are
        // kept: no camera details, nothing a crafted file carried beyond
        // what the decoder took (D-181).
        let mut photos = Vec::new();
        for b in &checked.photos {
            // JPEG only, bounded from the header before decoding (M3).
            if let Ok(p) = photo::prepare_link_photo(b) {
                photos.push(p);
            }
        }
        let received_at = received;
        let me = self.store.author()?;
        let photo_ids: Vec<AttachmentId> = (0..photos.len())
            .map(|n| ll::report_photo_id(rid, n))
            .collect();
        let report = LinkReport {
            id: rid,
            link: l.id,
            kind: l.kind,
            property: l.property,
            unit: l.unit.clone(),
            server_report: item.report_id.clone(),
            received_at,
            by: me,
            area: checked.area,
            urgency: checked.urgency,
            text: checked.text,
            name: checked.name.map(Flagged::sensitive),
            contact: checked.contact.map(Flagged::sensitive),
            contact_pref: checked.contact_pref,
            photos: photo_ids.clone(),
            done: checked.done,
            reply_secret: Flagged::sensitive(checked.reply),
            status: ReportStatus::New,
            task: None,
            completion: None,
            item: match checked.thing.as_deref() {
                Some(h) => self.sticker_thing(&secret, l, h)?,
                None => None,
            },
        };
        let blobs = self.blobs.as_mut();
        self.store.batch(|s| {
            s.put(&report)?;
            for (n, p) in photos.iter().enumerate() {
                s.add_attachment_as(
                    blobs,
                    NewFile {
                        about: EntityRef {
                            kind: EntityKind::LinkReport,
                            id: rid.to_string(),
                        },
                        kind: AttachmentKind::Photo,
                        name: format!("report-photo-{}.jpg", n + 1),
                        media_type: "image/jpeg".into(),
                        bytes: &p.jpeg,
                        thumb: Some(&p.thumb),
                        width: Some(p.width),
                        height: Some(p.height),
                        sensitivity: Sensitivity::Normal,
                        source: None,
                    },
                    photo_ids[n],
                )?;
            }
            Ok(())
        })?;
        Ok(Outcome::Imported)
    }

    /// Send every reply the server may not have yet (the server keeps one
    /// copy per reply id, so a repeat is harmless).
    fn post_replies(&mut self) -> usize {
        let Ok(replies) = self.store.list::<LinkReply>() else {
            return 0;
        };
        let mut sent = 0;
        for r in replies {
            let key = format!("{POSTED}{}", r.id);
            if self.store.meta(&key).ok().flatten().is_some() {
                continue;
            }
            let Ok(Some(report)) = self.store.get::<LinkReport>(&r.report.to_string()) else {
                continue;
            };
            let Ok(Some(l)) = self.store.get::<ShareLink>(&r.link.to_string()) else {
                continue;
            };
            if l.revoked_at.is_some() {
                let _ = self.store.set_meta(&key, "stopped");
                continue;
            }
            let Ok(body) = seal_reply(&l, &report, &r) else {
                continue;
            };
            let req = PostReply {
                report_id: report.server_report.clone(),
                reply_id: reply_hex(r.id),
                body,
            };
            let store = &self.store;
            let Some(c) = self.sync.as_mut() else {
                return sent;
            };
            match c.link_reply(store, &l.server_id, &req) {
                Ok(()) => {
                    sent += 1;
                    let _ = self.store.set_meta(&key, "1");
                }
                Err(housewright_sync::SyncError::Offline(_)) => return sent,
                Err(_) => {}
            }
        }
        sent
    }

    // -- reports ---------------------------------------------------------

    fn report_row(
        &self,
        r: &LinkReport,
        links: &BTreeMap<ShareLinkId, ShareLink>,
    ) -> Result<ReportRow, ApiError> {
        let thing = self.report_thing(r, links.get(&r.link))?;
        let p: Option<Property> = self.store.get(&r.property.to_string())?;
        // A tenant's report carries its link's unit; a contractor's update
        // is about a task, which may be on a unit (D-326).
        let unit = match (r.unit.as_deref(), p.as_ref()) {
            (Some(u), Some(p)) => p.unit(u).cloned(),
            (None, Some(p)) if r.kind == LinkKind::Job && !p.units.is_empty() => {
                let task = links
                    .get(&r.link)
                    .and_then(|l| l.task)
                    .and_then(|t| self.store.get::<Task>(&t.to_string()).ok().flatten());
                match task {
                    Some(t) => {
                        let item_room = t
                            .item
                            .and_then(|i| self.store.get::<Item>(&i.to_string()).ok().flatten())
                            .and_then(|i| i.room);
                        ll::unit_of(p, &t, item_room).cloned()
                    }
                    None => None,
                }
            }
            _ => None,
        };
        Ok(ReportRow {
            id: r.id.to_string(),
            kind: r.kind,
            link_label: links
                .get(&r.link)
                .map(|l| l.label.clone())
                .unwrap_or_default(),
            property_name: p.as_ref().map(|p| p.name.clone()).unwrap_or_default(),
            unit_id: unit.as_ref().map(|u| u.id.clone()),
            unit_name: unit.map(|u| u.name),
            received_at: r.received_at,
            area: r.area.clone(),
            urgency: r.urgency,
            text: r.text.clone(),
            photos: r.photos.len(),
            done: r.done,
            status: r.status,
            status_label: r.status.label().into(),
            task_id: r.task.map(|t| t.to_string()),
            item_id: thing.as_ref().map(|i| i.id.to_string()),
            item_name: thing.map(|i| i.name),
        })
    }

    fn reports(&self, a: ReportsArgs) -> Result<Vec<ReportRow>, ApiError> {
        self.need_writer()?;
        let scope = self.scope()?;
        let links: BTreeMap<ShareLinkId, ShareLink> = self
            .store
            .list::<ShareLink>()?
            .into_iter()
            .map(|l| (l.id, l))
            .collect();
        let only_link = blank(a.link_id);
        let mut rs: Vec<LinkReport> = self
            .store
            .list::<LinkReport>()?
            .into_iter()
            .filter(|r| Self::in_scope(scope, r.property))
            .filter(|r| !a.open_only || r.status.open())
            .filter(|r| only_link.as_deref().is_none_or(|l| r.link.to_string() == l))
            .collect();
        // Urgent and new first, then newest.
        rs.sort_by(|a, b| {
            let rank =
                |r: &LinkReport| (!r.status.open(), r.urgency, r.status != ReportStatus::New);
            rank(a)
                .cmp(&rank(b))
                .then(b.received_at.cmp(&a.received_at))
        });
        rs.iter().map(|r| self.report_row(r, &links)).collect()
    }

    fn report_rec(&self, id: &str) -> Result<LinkReport, ApiError> {
        let id: LinkReportId = parse_id(id, "report")?;
        Ok(self.store.fetch(&id.to_string())?)
    }

    fn report_detail(&mut self, id: &str, mark_seen: bool) -> Result<ReportDetailOut, ApiError> {
        self.need_writer()?;
        let mut r = self.report_rec(id)?;
        if mark_seen && r.status == ReportStatus::New {
            // Looking at it says "Seen" back to the sender (a status with
            // no words), so they know it arrived and was read.
            r.status = ReportStatus::Seen;
            self.store.put(&r)?;
            self.add_reply(&r, Some(ReportStatus::Seen), "")?;
        }
        let links: BTreeMap<ShareLinkId, ShareLink> = self
            .store
            .list::<ShareLink>()?
            .into_iter()
            .map(|l| (l.id, l))
            .collect();
        let l = links.get(&r.link);
        let names = self.names()?;
        let mut replies: Vec<LinkReply> = self.store.list_by("report", &r.id.to_string())?;
        replies.sort_by_key(|x| (x.at, x.id));
        let task_title = match r.task {
            Some(t) => self.store.get::<Task>(&t.to_string())?.map(|t| t.title),
            None => None,
        };
        let contractor_name = match l.and_then(|l| l.contractor) {
            Some(c) => self
                .store
                .get::<Contractor>(&c.to_string())?
                .map(|c| c.name),
            None => None,
        };
        let now = self.store.now();
        Ok(ReportDetailOut {
            row: self.report_row(&r, &links)?,
            name: r.name.as_ref().map(|f| f.value.clone()),
            contact: r.contact.as_ref().map(|f| f.value.clone()),
            contact_pref: r.contact_pref,
            photo_ids: r.photos.iter().map(|p| p.to_string()).collect(),
            replies: replies
                .into_iter()
                .map(|x| ReplyOut {
                    at: x.at,
                    by_name: names
                        .members
                        .get(&x.by)
                        .cloned()
                        .unwrap_or_else(|| "someone".into()),
                    status_label: x.status.map(|s| s.label().to_string()),
                    text: x.text,
                })
                .collect(),
            task_title,
            completion_id: r.completion.map(|c| c.to_string()),
            job_task_id: l.and_then(|l| l.task).map(|t| t.to_string()),
            contractor_name,
            link_active: l.is_some_and(|l| l.active(now)),
        })
    }

    fn add_reply(
        &mut self,
        r: &LinkReport,
        status: Option<ReportStatus>,
        text: &str,
    ) -> Result<(), ApiError> {
        let text = ll::clean_text(text, ll::limits::REPLY_TEXT, true);
        if status.is_none() && text.is_empty() {
            return Ok(());
        }
        let reply = LinkReply {
            id: LinkReplyId::new(),
            report: r.id,
            link: r.link,
            by: self.store.author()?,
            at: self.store.now(),
            status,
            text,
        };
        self.store.append(&reply)?;
        Ok(())
    }

    fn report_status(&mut self, a: ReportStatusArgs) -> Result<ReportDetailOut, ApiError> {
        self.need_writer()?;
        let mut r = self.report_rec(&a.id)?;
        let changed = r.status != a.status;
        r.status = a.status;
        self.store.put(&r)?;
        self.add_reply(
            &r,
            changed.then_some(a.status),
            a.text.as_deref().unwrap_or(""),
        )?;
        self.post_replies();
        self.report_detail(&a.id, false)
    }

    fn report_to_task(&mut self, a: ReportTaskArgs) -> Result<ReportDetailOut, ApiError> {
        let me = self.need_writer()?;
        let mut r = self.report_rec(&a.id)?;
        if r.task.is_some() {
            return Err(ApiError::invalid(
                "this report already has a task".to_string(),
            ));
        }
        let owner = match blank(a.owner_id) {
            Some(o) => {
                let m: Member = self
                    .store
                    .fetch(&parse_id::<MemberId>(&o, "member")?.to_string())?;
                m.id
            }
            None => me.id,
        };
        let contractor = match blank(a.contractor_id) {
            Some(c) => {
                let k: Contractor = self
                    .store
                    .fetch(&parse_id::<ContractorId>(&c, "contractor")?.to_string())?;
                Some(k.id)
            }
            None => None,
        };
        let item = match blank(a.item_id) {
            Some(x) => Some(
                self.store
                    .fetch::<Item>(&parse_id::<ItemId>(&x, "thing")?.to_string())?
                    .id,
            ),
            // The thing the sticker named, if it still fits the link now
            // (D-352, review N3-L1).
            None => {
                let l: Option<ShareLink> = self.store.get(&r.link.to_string())?;
                self.report_thing(&r, l.as_ref())?.map(|i| i.id)
            }
        };
        let room = match blank(a.room_id) {
            Some(x) => Some(
                self.store
                    .fetch::<Room>(&parse_id::<RoomId>(&x, "room")?.to_string())?
                    .id,
            ),
            // The thing's own room (L2), whether the sticker or the person
            // chose the thing: the thing is surer than the room the sender
            // picked. Otherwise the sender's room, when it is one of this
            // property's.
            None => {
                let thing_room = item
                    .and_then(|i| self.store.get::<Item>(&i.to_string()).ok().flatten())
                    .and_then(|i| i.room);
                let rooms: Vec<Room> = self.store.list_by("property", &r.property.to_string())?;
                thing_room.or_else(|| {
                    r.area
                        .as_deref()
                        .and_then(|a| rooms.iter().find(|x| x.name.eq_ignore_ascii_case(a)))
                        .map(|x| x.id)
                })
            }
        };
        let p: Property = self.store.fetch(&r.property.to_string())?;
        let today = self.today_in(&p.time_zone)?;
        let title = blank(a.title).unwrap_or_else(|| {
            let first: String = r
                .text
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(60)
                .collect();
            // A thing marked private is never named in a title, which can
            // reach reminders and e-mail (L1).
            let thing_name = item
                .and_then(|i| self.store.get::<Item>(&i.to_string()).ok().flatten())
                .filter(|i| i.sensitivity != Sensitivity::Sensitive)
                .map(|i| i.name);
            let named_thing = thing_name.is_some();
            let about = thing_name.or_else(|| r.area.clone());
            match (&about, first.is_empty()) {
                (Some(ar), false) => format!("{ar}: {first}"),
                (Some(ar), true) if named_thing => format!("Look at the {}", ar.to_lowercase()),
                (Some(ar), true) => format!("Look at the problem in the {}", ar.to_lowercase()),
                (None, false) => first,
                (None, true) => "Look at the reported problem".into(),
            }
        });
        let t = ll::task_from_report(&r, &title, owner, room, item, contractor, today);
        self.store.put(&t)?;
        r.task = Some(t.id);
        r.status = ReportStatus::Scheduled;
        self.store.put(&r)?;
        self.add_reply(
            &r,
            Some(ReportStatus::Scheduled),
            a.message.as_deref().unwrap_or(""),
        )?;
        self.post_replies();
        self.report_detail(&a.id, false)
    }

    /// A contractor said the job is done: a household member confirms it,
    /// and only then is a completion recorded, marked "via the link"
    /// (D-184). Never automatic.
    fn confirm_job(&mut self, a: ConfirmJobArgs) -> Result<ReportDetailOut, ApiError> {
        let me = self.need_writer()?;
        let mut r = self.report_rec(&a.id)?;
        if r.kind != LinkKind::Job {
            return Err(ApiError::invalid(
                "only a job update can be confirmed".to_string(),
            ));
        }
        if r.completion.is_some() {
            return Err(ApiError::invalid(
                "this job update was already confirmed".to_string(),
            ));
        }
        if !r.done {
            return Err(ApiError::invalid(
                "this update does not say the job is done".to_string(),
            ));
        }
        // One completion per job unless someone says it was done again
        // (N11). Two devices confirming while both offline can still make
        // two; both are kept, attributed (SECURITY.md).
        if !a.again
            && self
                .store
                .list_by::<LinkReport>("link", &r.link.to_string())?
                .iter()
                .any(|x| x.id != r.id && x.completion.is_some())
        {
            return Err(ApiError {
                code: "already_confirmed".into(),
                message: "A completion through this link was already confirmed. Confirm again only if the job was done twice.".into(),
            });
        }
        let l: ShareLink = self.store.fetch(&r.link.to_string())?;
        let task = l
            .task
            .ok_or_else(|| ApiError::invalid("the link has no task".to_string()))?;
        let _: Task = self.store.fetch(&task.to_string())?;
        let c = Completion {
            id: CompletionId::new(),
            task,
            by: me.id,
            at: self.store.now(),
            notes: (!r.text.is_empty()).then(|| Flagged::normal(r.text.clone())),
            cost: None,
            values: Default::default(),
            contractor: l.contractor,
            attachments: r.photos.clone(),
            voids: None,
            done_by: None,
            via_link: Some(l.id),
        };
        self.store.append(&c)?;
        r.completion = Some(c.id);
        r.status = ReportStatus::Done;
        self.store.put(&r)?;
        let msg = blank(a.message).unwrap_or_else(|| "Confirmed. Thank you.".into());
        self.add_reply(&r, Some(ReportStatus::Done), &msg)?;
        self.post_replies();
        self.report_detail(&a.id, false)
    }

    // -- inspections ---------------------------------------------------------

    // -- one contractor's jobs (D-330) ---------------------------------------

    /// A contractor's open jobs, each with its working job link, and every
    /// link in one message to send. Each link still shows only its own
    /// task (D-184); nothing here reaches the server. A task on a thing
    /// marked private is named "A job" in the message, which travels as
    /// plain text, unlike the link's page (D-192, D-193).
    fn contractor_jobs(&self, id: &str) -> Result<ContractorJobsOut, ApiError> {
        self.need_writer()?;
        let cid: ContractorId = parse_id(id, "contractor")?;
        let c: Contractor = self.store.fetch(&cid.to_string())?;
        let now = self.store.now();
        let mut links: Vec<ShareLink> = self
            .store
            .list::<ShareLink>()?
            .into_iter()
            .filter(|l| l.kind == LinkKind::Job && l.contractor == Some(cid) && l.active(now))
            .collect();
        links.sort_by_key(|l| l.created_at);
        let mut jobs = Vec::new();
        let mut lines = Vec::new();
        for l in &links {
            let Some(t) = l
                .task
                .and_then(|t| self.store.get::<Task>(&t.to_string()).ok().flatten())
            else {
                continue;
            };
            if t.not_applicable {
                continue;
            }
            // Done since the link was made: no longer open.
            if self
                .store
                .effective_completions(t.id)?
                .iter()
                .any(|x| x.at > l.created_at)
            {
                continue;
            }
            let url = link_fragment(l).map(|f| link_url(&l.server, &f));
            let private = match t.item {
                Some(i) => self
                    .store
                    .get::<Item>(&i.to_string())?
                    .is_none_or(|i| i.sensitivity == Sensitivity::Sensitive),
                None => false,
            };
            let shown = l
                .shares
                .job
                .as_ref()
                .map(|j| j.title.clone())
                .unwrap_or_else(|| t.title.clone());
            if let Some(u) = &url {
                let n = lines.len() + 1;
                let name = if private {
                    "A job".to_string()
                } else {
                    shown.clone()
                };
                lines.push(format!("{n}. {name}\n{u}"));
            }
            jobs.push(ContractorJob {
                task_id: t.id.to_string(),
                task_title: t.title.clone(),
                link_id: l.id.to_string(),
                url,
                expires: l.expires,
            });
        }
        let message = (!lines.is_empty()).then(|| {
            format!(
                "Your open jobs with us:\n\n{}\n\nEach link opens one job. Send notes, photos or \"The job is done\" from it.",
                lines.join("\n\n")
            )
        });
        Ok(ContractorJobsOut {
            contractor_name: match &c.company {
                Some(co) if !co.trim().is_empty() => format!("{} ({co})", c.name),
                _ => c.name.clone(),
            },
            jobs,
            message,
        })
    }

    // -- the smoke and CO alarm log (D-329) ----------------------------------

    fn alarm_log(&self, a: &AlarmLogArgs) -> Result<AlarmLogOut, ApiError> {
        self.need_writer()?;
        let p: Property = match blank(a.property_id.clone()) {
            Some(id) => self
                .store
                .fetch(&parse_id::<PropertyId>(&id, "property")?.to_string())?,
            None => match self.scope()? {
                Some(pid) => self.store.fetch(&pid.to_string())?,
                None => self.first_property()?,
            },
        };
        let unit = match blank(a.unit_id.clone()) {
            Some(u) => Some(
                p.unit(&u)
                    .ok_or_else(|| ApiError::invalid("no such unit".to_string()))?
                    .clone(),
            ),
            None => None,
        };
        let items: Vec<Item> = self.store.list_by("property", &p.id.to_string())?;
        let tasks: Vec<Task> = self.store.list_by("property", &p.id.to_string())?;
        let mut completions = Vec::new();
        for t in &tasks {
            completions.extend(
                self.store
                    .list_by::<Completion>("task", &t.id.to_string())?,
            );
        }
        let details: Vec<CompletionDetail> = self.store.list()?;
        let lines = ll::alarm_log(
            &p,
            unit.as_ref().map(|u| u.id.as_str()),
            &items,
            &tasks,
            &completions,
            &details,
        );
        let names = self.names()?;
        let tz = housewright_core::repo::zone_or_utc(&p.time_zone);
        let contractors: BTreeMap<ContractorId, Contractor> = self
            .store
            .list::<Contractor>()?
            .into_iter()
            .map(|c| (c.id, c))
            .collect();
        let alarms = items
            .iter()
            .filter(|i| ll::AlarmKind::of(i).is_some())
            .filter(|i| match &unit {
                Some(u) => ll::unit_of_room(&p, i.room).is_some_and(|x| x.id == u.id),
                None => true,
            })
            .count();
        let rows = lines
            .into_iter()
            .map(|l| {
                let item = items.iter().find(|i| i.id == l.item);
                let task = tasks.iter().find(|t| t.id == l.task);
                let member = names
                    .members
                    .get(&l.who)
                    .cloned()
                    .unwrap_or_else(|| "someone".into());
                let who = match l.contractor.and_then(|c| contractors.get(&c)) {
                    Some(k) => {
                        let firm = match &k.company {
                            Some(co) if !co.trim().is_empty() => co.clone(),
                            _ => k.name.clone(),
                        };
                        if l.via_link {
                            format!("{firm}, confirmed by {member}")
                        } else {
                            format!("{firm} (recorded by {member})")
                        }
                    }
                    None => member,
                };
                AlarmLogRow {
                    completion_id: l.completion.to_string(),
                    date: housewright_core::schedule::civil_date(l.at, &tz),
                    kind: l.kind,
                    kind_label: l.kind.label().into(),
                    // A thing marked private is not named (D-41).
                    alarm: match item {
                        Some(i) if i.sensitivity != Sensitivity::Sensitive => i.name.clone(),
                        _ => l.kind.label().into(),
                    },
                    room: l.room.and_then(|r| names.rooms.get(&r).cloned()),
                    unit_name: l
                        .unit
                        .as_deref()
                        .and_then(|u| p.unit(u))
                        .map(|u| u.name.clone()),
                    task: task.map(|t| t.title.clone()).unwrap_or_default(),
                    result: l.result,
                    who,
                }
            })
            .collect();
        let slug: String = format!(
            "{}{}",
            p.name,
            unit.as_ref()
                .map(|u| format!(" {}", u.name))
                .unwrap_or_default()
        )
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join("-");
        Ok(AlarmLogOut {
            property_id: p.id.to_string(),
            property_name: p.name.clone(),
            unit_id: unit.as_ref().map(|u| u.id.clone()),
            unit_name: unit.as_ref().map(|u| u.name.clone()),
            units: p
                .units
                .iter()
                .map(|u| UnitOut {
                    id: u.id.clone(),
                    name: u.name.clone(),
                    room_ids: u.rooms.iter().map(|r| r.to_string()).collect(),
                })
                .collect(),
            alarms,
            lines: rows,
            filename: format!("alarm-log-{slug}.csv"),
        })
    }

    /// The alarm log as a spreadsheet (D-329), with cells that cannot start
    /// a formula.
    fn alarm_log_csv(&self, a: &AlarmLogArgs) -> Result<Vec<u8>, ApiError> {
        let log = self.alarm_log(a)?;
        let mut out = String::from("Date,Property,Unit,Room,Alarm,Kind,Task,Result,Done by\r\n");
        for l in &log.lines {
            let cells = [
                l.date.to_string(),
                log.property_name.clone(),
                l.unit_name.clone().unwrap_or_default(),
                l.room.clone().unwrap_or_default(),
                l.alarm.clone(),
                l.kind_label.clone(),
                l.task.clone(),
                l.result.clone().unwrap_or_default(),
                l.who.clone(),
            ];
            let row: Vec<String> = cells.iter().map(|c| costs::csv_cell(c)).collect();
            out.push_str(&row.join(","));
            out.push_str("\r\n");
        }
        Ok(out.into_bytes())
    }

    fn inspection_row(&self, i: &Inspection) -> Result<InspectionRow, ApiError> {
        let p: Option<Property> = self.store.get(&i.property.to_string())?;
        let lines = i.rooms.iter().map(|r| r.entries.len()).sum();
        let checked = i
            .rooms
            .iter()
            .flat_map(|r| &r.entries)
            .filter(|e| e.condition.is_some())
            .count();
        Ok(InspectionRow {
            id: i.id.to_string(),
            kind: i.kind,
            kind_label: i.kind.label().into(),
            property_name: p.as_ref().map(|p| p.name.clone()).unwrap_or_default(),
            unit_name: i
                .unit
                .as_deref()
                .and_then(|u| p.as_ref().and_then(|p| p.unit(u)).map(|u| u.name.clone())),
            date: i.date,
            tenant: i.tenant.clone(),
            signed: i.signatures.len(),
            lines,
            checked,
            compare_to: i.compare_to.map(|c| c.to_string()),
        })
    }

    fn inspections(&self) -> Result<Vec<InspectionRow>, ApiError> {
        self.need_writer()?;
        let scope = self.scope()?;
        let mut v: Vec<Inspection> = self
            .store
            .list::<Inspection>()?
            .into_iter()
            .filter(|i| Self::in_scope(scope, i.property))
            .collect();
        v.sort_by(|a, b| b.date.cmp(&a.date).then(b.id.cmp(&a.id)));
        v.iter().map(|i| self.inspection_row(i)).collect()
    }

    fn insp(&self, id: &str) -> Result<Inspection, ApiError> {
        let id: InspectionId = parse_id(id, "inspection")?;
        Ok(self.store.fetch(&id.to_string())?)
    }

    fn new_inspection(&mut self, a: NewInspectionArgs) -> Result<InspectionOut, ApiError> {
        let me = self.need_writer()?;
        let pid: PropertyId = parse_id(&a.property_id, "property")?;
        let p: Property = self.store.fetch(&pid.to_string())?;
        let unit = blank(a.unit_id);
        if let Some(u) = &unit
            && p.unit(u).is_none()
        {
            return Err(ApiError::invalid("no such unit".to_string()));
        }
        let before = match blank(a.compare_to) {
            Some(b) => Some(self.insp(&b)?),
            None => None,
        };
        let rooms = match &before {
            // The same rooms and lines, blank, so the two line up.
            Some(b) => b
                .rooms
                .iter()
                .map(|r| InspectionRoom {
                    name: r.name.clone(),
                    room: r.room,
                    entries: r
                        .entries
                        .iter()
                        .map(|e| ll::InspectionEntry {
                            label: e.label.clone(),
                            condition: None,
                            note: String::new(),
                            photos: vec![],
                        })
                        .collect(),
                })
                .collect(),
            None => {
                let rs: Vec<(Option<RoomId>, String)> = self
                    .rooms_for(&p, unit.as_deref())?
                    .into_iter()
                    .map(|r| (Some(r.id), r.name))
                    .collect();
                ll::starting_rooms(&rs)
            }
        };
        let today = self.today_in(&p.time_zone)?;
        let i = Inspection {
            id: InspectionId::new(),
            property: pid,
            unit,
            kind: a.kind,
            date: a.date.unwrap_or(today),
            tenant: blank(a.tenant).map(|t| ll::clean_text(&t, 120, false)),
            rooms,
            signatures: vec![],
            notes: None,
            compare_to: before.map(|b| b.id),
            by: me.id,
        };
        self.store.put(&i)?;
        self.inspection_out(&i.id.to_string())
    }

    fn inspection_out(&self, id: &str) -> Result<InspectionOut, ApiError> {
        self.need_writer()?;
        let i = self.insp(id)?;
        let before: Option<Inspection> = match i.compare_to {
            Some(b) => self.store.get(&b.to_string())?,
            None => None,
        };
        Ok(InspectionOut {
            row: self.inspection_row(&i)?,
            compare: before
                .as_ref()
                .map(|b| ll::compare(b, &i))
                .unwrap_or_default(),
            before_date: before.as_ref().map(|b| b.date),
            filename: format!(
                "{}-{}",
                match i.kind {
                    InspectionKind::MoveIn => "move-in",
                    InspectionKind::MoveOut => "move-out",
                    InspectionKind::Routine => "inspection",
                },
                i.date
            ),
            inspection: i,
        })
    }

    fn save_inspection(&mut self, a: SaveInspectionArgs) -> Result<InspectionOut, ApiError> {
        self.need_writer()?;
        let mut i = self.insp(&a.id)?;
        if let Some(d) = a.date {
            i.date = d;
        }
        if let Some(t) = a.tenant {
            i.tenant = blank(Some(t)).map(|t| ll::clean_text(&t, 120, false));
        }
        if let Some(n) = a.notes {
            i.notes = blank(Some(n)).map(|n| ll::clean_text(&n, 4000, true));
        }
        if let Some(rooms) = a.rooms {
            if rooms.len() > 60 || rooms.iter().any(|r| r.entries.len() > 60) {
                return Err(ApiError::invalid(
                    "that is more rooms or lines than an inspection holds".to_string(),
                ));
            }
            let mut clean = Vec::new();
            for r in rooms {
                let name = ll::clean_text(&r.name, 80, false);
                if name.is_empty() {
                    continue;
                }
                let mut entries = Vec::new();
                for e in r.entries {
                    let label = ll::clean_text(&e.label, 80, false);
                    if label.is_empty() {
                        continue;
                    }
                    for ph in &e.photos {
                        let _: Attachment = self.store.fetch(&ph.to_string())?;
                    }
                    entries.push(ll::InspectionEntry {
                        label,
                        condition: e.condition,
                        note: ll::clean_text(&e.note, 1000, true),
                        photos: e.photos.into_iter().take(8).collect(),
                    });
                }
                clean.push(InspectionRoom {
                    name,
                    room: r.room,
                    entries,
                });
            }
            i.rooms = clean;
        }
        self.store.put(&i)?;
        self.inspection_out(&a.id)
    }

    fn sign_inspection(&mut self, a: SignArgs) -> Result<InspectionOut, ApiError> {
        self.need_writer()?;
        let mut i = self.insp(&a.id)?;
        let name = ll::clean_text(&a.name, 120, false);
        if name.is_empty() {
            return Err(ApiError::invalid("a name is needed to sign".to_string()));
        }
        let p: Property = self.store.fetch(&i.property.to_string())?;
        i.signatures.push(Signature {
            name,
            role: ll::clean_text(&a.role, 40, false),
            date: a.date.unwrap_or(self.today_in(&p.time_zone)?),
        });
        self.store.put(&i)?;
        self.inspection_out(&a.id)
    }

    fn inspection_bundle(&self, a: &InspectionPdfArgs) -> Result<binder::bundle::Bundle, ApiError> {
        self.need_writer()?;
        let i = self.insp(&a.id)?;
        let p: Property = self.store.fetch(&i.property.to_string())?;
        let before: Option<Inspection> = match i.compare_to {
            Some(b) => self.store.get(&b.to_string())?,
            None => None,
        };
        let mut photos = BTreeMap::new();
        for e in i.rooms.iter().flat_map(|r| &r.entries) {
            for ph in &e.photos {
                if let Some(att) = self.store.get::<Attachment>(&ph.to_string())? {
                    photos.insert(*ph, att.sha256);
                }
            }
        }
        let unit = i
            .unit
            .as_deref()
            .and_then(|u| p.unit(u))
            .map(|u| u.name.clone());
        let doc = binder::inspection::document(
            &i,
            &binder::inspection::InspectionInfo {
                property_name: &p.name,
                unit_name: unit.as_deref(),
                photos: &photos,
                before: before.as_ref(),
            },
        );
        let images = self.print_images_at(&doc, 900)?;
        let paper = match a.paper {
            Some(x) => x,
            None => match self.store.meta("binder_paper")?.as_deref() {
                Some("a4") => Paper::A4,
                _ => Paper::Letter,
            },
        };
        let today = self.today_in(&p.time_zone)?;
        Ok(binder::prepare(&doc, p.id, today, paper, &images))
    }

    #[cfg(feature = "typeset")]
    fn inspection_pdf(&self, a: &InspectionPdfArgs) -> Result<Vec<u8>, ApiError> {
        let b = self.inspection_bundle(a)?;
        binder::render::render(&b.source, &b.files, b.receipt.printed_on)
            .map(|r| r.pdf)
            .map_err(|e| ApiError::internal(e.to_string()))
    }

    #[cfg(not(feature = "typeset"))]
    fn inspection_pdf(&self, _a: &InspectionPdfArgs) -> Result<Vec<u8>, ApiError> {
        Err(ApiError::invalid(
            "this build typesets in its separate module: use inspection_bundle".to_string(),
        ))
    }
}

/// What became of one inbox item on this device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Imported,
    /// Already here (imported earlier, or deleted as spam).
    Present,
    /// Sent after a stop the household made (synced).
    AfterStop,
    /// Refused for what it is: every device would refuse it.
    Refused,
    /// For a link this device does not know yet.
    UnknownLink,
    /// After this device's copy of the expiry (which may be out of date).
    Deferred,
    /// The household's own link record cannot be opened on this device.
    BadLink,
}

impl Outcome {
    fn acknowledge(self) -> bool {
        !matches!(
            self,
            Outcome::UnknownLink | Outcome::Deferred | Outcome::BadLink
        )
    }
}

/// Whether a thing may have a "Report a problem" sticker on a link
/// (D-352, D-359): one of the link's property's things, not marked
/// sensitive (D-41), and for a unit's link in one of that unit's own rooms
/// (`rooms`, from `sticker_rooms`). Its place is never part of the
/// sticker; its room is shown on the page only when the place is not
/// private and the room is one of the link's areas.
fn sticker_eligible(i: &Item, l: &ShareLink, rooms: &Option<Vec<RoomId>>) -> bool {
    i.property == l.property
        && i.sensitivity != Sensitivity::Sensitive
        && rooms
            .as_ref()
            .is_none_or(|rs| i.room.is_some_and(|r| rs.contains(&r)))
}

/// The address a "Report a problem" sticker holds: the link, then a dot
/// and the thing's opaque hint, all in the fragment (D-352).
fn sticker_url(l: &ShareLink, secret: &LinkSecret, item: ItemId) -> Option<String> {
    let f = link_fragment(l)?;
    Some(link_url(
        &l.server,
        &format!("{f}.{}", secret.thing_hint(&item.to_string())),
    ))
}

/// Check, open and parse an inbox item: every failure here is about the
/// item, the same on every device.
fn open_item(
    secret: &LinkSecret,
    key: &LinkKey,
    l: &ShareLink,
    item: &housewright_crypto::wire::InboxItem,
) -> Result<ll::CheckedSubmission, ApiError> {
    let report_bytes = id16(&item.report_id)?;
    let wire = unb64(&item.body)?;
    if wire.len() > ll::limits::SUBMISSION_BYTES {
        return Err(ApiError::invalid("too large".to_string()));
    }
    let plain = secret.open_submission(key, &report_bytes, &wire)?;
    let sub: Submission = serde_json::from_slice(&plain)
        .map_err(|_| ApiError::invalid("not a submission".to_string()))?;
    Ok(sub.check(l)?)
}

/// A reply as the sender's page reads it, encrypted to their reply secret.
fn seal_reply(l: &ShareLink, report: &LinkReport, r: &LinkReply) -> Result<String, ApiError> {
    let secret = LinkSecret::from_token(&l.secret.value)?;
    let rs = ReplySecret::from_b64(&report.reply_secret.value)?;
    let msg = ReplyMessage {
        v: 1,
        at_ms: ms(r.at),
        status: r.status,
        status_label: r.status.map(|s| s.label().to_string()),
        text: r.text.clone(),
    };
    let json = serde_json::to_vec(&msg).map_err(|e| ApiError::internal(e.to_string()))?;
    let ct = rs.seal_reply(
        &secret.id,
        &id16(&report.server_report)?,
        r.id.0.as_bytes(),
        &json,
    )?;
    Ok(b64(&ct))
}

/// A server address in one form, so the same server written differently
/// compares equal (review Q2): scheme and host lowercased, the default port
/// dropped, the path without a trailing slash.
/// Whether a thing's whereabouts are marked sensitive.
fn private_location(i: &Item) -> bool {
    i.location_note
        .as_ref()
        .is_some_and(|n| n.sensitivity == Sensitivity::Sensitive)
}

pub(crate) fn normal_server(url: &str) -> String {
    let u = url.trim();
    let (scheme, rest) = match u.split_once("://") {
        Some((s, r)) => (s.to_ascii_lowercase(), r),
        None => ("https".to_string(), u),
    };
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let authority = authority
        .rsplit('@')
        .next()
        .unwrap_or(authority)
        .to_ascii_lowercase();
    let default = if scheme == "https" {
        ":443"
    } else if scheme == "http" {
        ":80"
    } else {
        ""
    };
    let authority = match authority.strip_suffix(default) {
        Some(a) if !default.is_empty() => a.to_string(),
        _ => authority,
    };
    let mut path = path.trim_end_matches('/').to_string();
    while path.contains("//") {
        path = path.replace("//", "/");
    }
    format!("{scheme}://{authority}{path}")
}

pub(crate) fn same_server(a: &str, b: &str) -> bool {
    normal_server(a) == normal_server(b)
}

fn digits(s: &str) -> usize {
    s.chars().filter(|c| c.is_ascii_digit()).count()
}

fn uuid_string() -> String {
    // A fresh id for a unit (the same kind of id as everything else).
    PropertyId::new().to_string()
}

impl From<housewright_crypto::CryptoError> for ApiError {
    fn from(e: housewright_crypto::CryptoError) -> Self {
        ApiError::invalid(e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_addresses_compare_in_one_form() {
        assert!(same_server(
            "https://hw.example.org",
            "HTTPS://HW.Example.org:443/"
        ));
        assert!(same_server(
            "http://127.0.0.1:8787/",
            "http://127.0.0.1:8787"
        ));
        assert!(same_server(
            "https://example.org/housewright/",
            "https://example.org/housewright"
        ));
        assert!(same_server(
            "http://example.org:80//base//",
            "http://example.org/base"
        ));
        assert!(!same_server("https://example.org", "http://example.org"));
        assert!(!same_server(
            "https://example.org",
            "https://example.org:8443"
        ));
        assert!(!same_server(
            "https://example.org/a",
            "https://example.org/b"
        ));
        assert!(!same_server("https://old.example", "https://new.example"));
    }
}
