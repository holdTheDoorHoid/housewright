//! Landlord depth (Phase 12): report links for tenants, job links for
//! contractors, what arrives through them, the household's replies, and
//! move-in / move-out inspections.
//!
//! A link is a capability the household hands to someone without the app
//! (D-23). Its secret travels only in the link's URL fragment and inside
//! the household's own end-to-end encrypted data (D-16); the sync server
//! keeps only ciphertext (`docs/SECURITY.md`, "Report and job links").
//!
//! Everything a tenant or contractor sends is **untrusted**: it is kept as
//! plain text (control and direction-changing characters removed, lengths
//! capped), shown as text only, and never changes the plan by itself. A
//! report becomes a task, and a contractor's "done" becomes a completion,
//! only when a household member says so.

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::entity;
use crate::error::{Error, Result};
use crate::ids::*;
use crate::model::{Completion, Flagged, Item, Property, Task, Unit};

// -- the records ------------------------------------------------------------

/// Which kind of link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    /// A tenant's problem report form for one property (or one unit).
    Report,
    /// One task for one contractor.
    Job,
}

/// What a link shows. The household chooses each part when making it; the
/// same values are what the link's page receives (encrypted, D-180).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LinkShares {
    /// The name shown at the top of the page ("12 Oak Street, apartment 2").
    pub title: String,
    /// Rooms and areas the tenant can pick from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<String>,
    /// Who to call in an emergency, chosen from the home facts and
    /// contractors (label, number).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emergency: Vec<(String, String)>,
    /// A line from the household ("We answer within a day").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// For a job link: what the contractor sees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<JobShare>,
    /// Things with a "Report a problem" sticker for this report link
    /// (D-352): the page lists them (name and room) so a sticker's opaque
    /// hint can choose one. Never a thing marked sensitive; one that
    /// becomes sensitive or is removed is dropped at the next check.
    /// Left out of files when empty (older devices read the link as
    /// before).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub things: Vec<ItemId>,
}

/// The parts of a task a contractor's job link shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct JobShare {
    pub title: String,
    /// Where: the room, the thing, and a plan pin's floor if chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// What the job needs (from the task's template, D-166).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    /// Photos the household chose to include.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub photos: Vec<AttachmentId>,
}

/// A report link or a job link (D-179). Edited in place (revoked, expiry
/// extended). The three secrets are sensitive: never printed, never in a
/// reminder, never sent to Home Assistant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShareLink {
    pub id: ShareLinkId,
    pub kind: LinkKind,
    pub property: PropertyId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// For a job link: the task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<TaskId>,
    /// For a job link: who it was made for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contractor: Option<ContractorId>,
    /// The household's own name for it ("Apartment 2", "Rivera Plumbing").
    pub label: String,
    /// The sync server the link lives on (its base URL).
    pub server: String,
    /// The link's id on the server (32 hex characters, derived from the
    /// secret, D-180).
    pub server_id: String,
    /// The link secret (base64url, 32 bytes): the whole capability.
    pub secret: Flagged<String>,
    /// The link's private key (P-256, base64url) that opens what arrives.
    pub private_key: Flagged<String>,
    /// The key that signs the link's manifest (ECDSA P-256, base64url).
    /// The link itself carries its fingerprint, so the page shows only what
    /// the household signed (review CR-2). Missing on links made by test
    /// builds before manifests were signed: those links no longer open and
    /// are shown as needing to be made again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signing_key: Option<Flagged<String>>,
    /// The version of the manifest last sent. Every update sends a higher
    /// one; the page refuses a manifest older than one it has seen (CR-3).
    #[serde(default)]
    pub manifest_version: u64,
    pub shares: LinkShares,
    pub created_by: MemberId,
    pub created_at: Timestamp,
    pub expires: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_at: Option<Timestamp>,
    /// A report link that lasts while the tenant lives there (D-328):
    /// household devices renew it before it runs out (each renewal still
    /// at most a year on the server), and it stops by itself once a
    /// move-out inspection of its property (or unit) dated after the link
    /// was made has come. Left out of files when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub until_move_out: bool,
    /// Made on the sticker screen, for "Report a problem" stickers only
    /// (D-358): putting stickers on any other report link (a tenant's own)
    /// needs a confirmation. Left out of files when false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stickers: bool,
    /// A digest of the sticker things this link's page last received
    /// (D-360): any difference (a rename, a room, a place marked private)
    /// sends the manifest again. Left out of files when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub things_digest: Option<String>,
}
entity!(ShareLink, ShareLink);

/// How long a "lasts until move-out" link is renewed for each time, and how
/// close to its end a household device renews it (D-328).
pub const TENANCY_RENEW_DAYS: u32 = 365;
pub const TENANCY_RENEW_WITHIN_DAYS: i64 = 60;

/// Whether a move-out inspection ends a "lasts until move-out" link
/// (D-328): same property, same unit (or both for the whole property),
/// dated after the day the link was made, and that day has come.
pub fn moved_out(l: &ShareLink, made_on: Date, i: &Inspection, today: Date) -> bool {
    l.until_move_out
        && i.kind == InspectionKind::MoveOut
        && i.property == l.property
        && i.unit == l.unit
        && i.date > made_on
        && i.date <= today
}

impl ShareLink {
    /// Whether the link still accepts reports at `now`.
    pub fn active(&self, now: Timestamp) -> bool {
        self.revoked_at.is_none() && now < self.expires
    }

    /// Whether this link can still be opened: links made before manifests
    /// were signed cannot, and must be made again.
    pub fn usable(&self) -> bool {
        self.signing_key.is_some()
    }

    /// The version for the next manifest: above the last one, and at least
    /// `now` in milliseconds, so two devices updating the same link without
    /// having synced still move forward.
    pub fn next_manifest_version(&self, now: Timestamp) -> u64 {
        let now_ms = u64::try_from(now.as_millisecond()).unwrap_or(0);
        self.manifest_version.saturating_add(1).max(now_ms)
    }
}

/// How urgent the sender said it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Urgency {
    /// "It's an emergency" (after the page's emergency guidance).
    Emergency,
    /// "Soon, in the next few days".
    Soon,
    /// "Whenever is convenient".
    #[default]
    Whenever,
}

/// Where a report stands, as the household and the sender see it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportStatus {
    /// Arrived; nobody has looked yet.
    #[default]
    New,
    /// Someone in the household has seen it.
    Seen,
    /// Booked or on the plan (a task exists).
    Scheduled,
    /// Fixed.
    Done,
    /// Closed without work (a duplicate, not a problem, spam).
    Closed,
}

impl ReportStatus {
    pub fn label(self) -> &'static str {
        match self {
            ReportStatus::New => "Received",
            ReportStatus::Seen => "Seen",
            ReportStatus::Scheduled => "Scheduled",
            ReportStatus::Done => "Fixed",
            ReportStatus::Closed => "Closed",
        }
    }
    pub fn open(self) -> bool {
        matches!(
            self,
            ReportStatus::New | ReportStatus::Seen | ReportStatus::Scheduled
        )
    }
}

/// Something that arrived through a link: a problem report or a job
/// update (D-181). The sent fields are untrusted text; the household's
/// fields (`status`, `task`, `completion`) are its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkReport {
    /// Worked out from the link and the server's report id
    /// ([`report_id_for`]), so two devices importing it make one record.
    pub id: LinkReportId,
    pub link: ShareLinkId,
    pub kind: LinkKind,
    pub property: PropertyId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// The report's id on the server (32 hex).
    pub server_report: String,
    /// When the server says it arrived.
    pub received_at: Timestamp,
    /// The household device's member that imported it.
    pub by: MemberId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<String>,
    #[serde(default)]
    pub urgency: Urgency,
    pub text: String,
    /// The sender's name and how to reach them: personal, so sensitive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<Flagged<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<Flagged<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_pref: Option<ContactPref>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub photos: Vec<AttachmentId>,
    /// A job update that says the work is done.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub done: bool,
    /// The sender's reply secret (base64url): replies are encrypted to it.
    pub reply_secret: Flagged<String>,
    #[serde(default)]
    pub status: ReportStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<TaskId>,
    /// The completion a household member confirmed from this job update.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion: Option<CompletionId>,
    /// The thing the report is about, when it was sent from a "Report a
    /// problem" sticker (D-352) and the sender kept that thing chosen.
    /// Left out of files when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemId>,
}
entity!(LinkReport, LinkReport);

/// How the sender would like to hear back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactPref {
    Text,
    Call,
    Email,
    /// Only through the link's status page.
    LinkOnly,
}

/// A status message the household sends back through the link (D-182).
/// Append-only: what was sent stays sent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkReply {
    pub id: LinkReplyId,
    pub report: LinkReportId,
    pub link: ShareLinkId,
    pub by: MemberId,
    pub at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ReportStatus>,
    #[serde(default)]
    pub text: String,
}
entity!(LinkReply, LinkReply);

/// The one id for a report, from its link and its server id.
pub fn report_id_for(link: ShareLinkId, server_report: &str) -> LinkReportId {
    LinkReportId(derived_uuid(
        b"housewright link report\0",
        &[link.0.as_bytes(), server_report.as_bytes()],
    ))
}

/// The one id for the `n`th photo of a report.
pub fn report_photo_id(report: LinkReportId, n: usize) -> AttachmentId {
    AttachmentId(derived_uuid(
        b"housewright link photo\0",
        &[report.0.as_bytes(), &(n as u32).to_be_bytes()],
    ))
}

fn derived_uuid(label: &[u8], parts: &[&[u8]]) -> uuid::Uuid {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(label);
    for p in parts {
        h.update((p.len() as u32).to_be_bytes());
        h.update(p);
    }
    let d = h.finalize();
    let mut b = [0u8; 16];
    b.copy_from_slice(&d[..16]);
    b[6] = (b[6] & 0x0f) | 0x80;
    b[8] = (b[8] & 0x3f) | 0x80;
    uuid::Uuid::from_bytes(b)
}

// -- what travels inside the encryption (D-180) ----------------------------

/// Limits on what a link's page may send, checked by every household
/// device after decrypting (the server cannot see inside).
pub mod limits {
    pub const TEXT: usize = 4000;
    pub const SHORT: usize = 120;
    pub const CONTACT: usize = 200;
    pub const PHOTOS: usize = 4;
    /// One photo, as sent (the page shrinks photos to 1600 px first).
    pub const PHOTO_BYTES: usize = 1_500_000;
    /// A whole submission's ciphertext. The same number as the server's
    /// limit and the page's (D-190): anything the server takes, the
    /// household takes.
    pub const SUBMISSION_BYTES: usize = 3_300_000;
    /// A manifest's ciphertext (job photos included), as the server's.
    pub const MANIFEST_BYTES: usize = 2_500_000;
    /// The longest side of a link photo (the page sends at most 1600 px).
    pub const PHOTO_EDGE: u32 = 2048;
    /// One reply's ciphertext.
    pub const REPLY_BYTES: usize = 16 * 1024;
    pub const REPLY_TEXT: usize = 1000;
}

/// What a link's page shows (encrypted under the link's content key).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub v: u32,
    pub kind: LinkKind,
    pub title: String,
    #[serde(default)]
    pub areas: Vec<String>,
    #[serde(default)]
    pub emergency: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The link's public key (P-256, uncompressed, base64url).
    pub pk: String,
    pub expires_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<ManifestJob>,
    /// Things with a sticker (D-352). Left out when empty, so a link with
    /// no stickers has the same manifest as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub things: Vec<ManifestThing>,
}

/// One thing a sticker can choose on the page (D-352): the opaque hint
/// the sticker carries after the link, the household's name for the
/// thing, and its room when that room is one of the link's areas.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ManifestThing {
    pub h: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ManifestJob {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    #[serde(default)]
    pub steps: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default)]
    pub needs: Vec<String>,
    /// JPEG photos, base64 (standard alphabet, as `data:` URLs need).
    #[serde(default)]
    pub photos: Vec<String>,
}

/// What a tenant or contractor sends (encrypted to the link's key).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Submission {
    pub v: u32,
    /// `report` or `job`; must match the link.
    pub kind: Option<LinkKind>,
    #[serde(default)]
    pub area: Option<String>,
    #[serde(default)]
    pub urgency: Option<Urgency>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub contact: Option<String>,
    #[serde(default)]
    pub contact_pref: Option<ContactPref>,
    /// JPEG photos, base64 (standard alphabet).
    #[serde(default)]
    pub photos: Vec<String>,
    #[serde(default)]
    pub done: bool,
    /// The sender's reply secret (base64url, 32 bytes).
    pub reply: String,
    /// The sticker hint of the thing the report is about (D-352), when
    /// the page was opened from a sticker and the sender kept it.
    #[serde(default)]
    pub thing: Option<String>,
}

/// A status message as the sender receives it (encrypted to their reply
/// secret).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReplyMessage {
    pub v: u32,
    pub at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ReportStatus>,
    /// What the status means, in words, so the page needs no table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_label: Option<String>,
    #[serde(default)]
    pub text: String,
}

/// Untrusted text from outside the household, made safe to keep and show
/// as text: control characters (except line breaks and tabs) and the
/// characters that reverse or isolate text direction are removed, runs of
/// blank lines are shortened, and the length is capped (in characters).
/// HTML and Typst markup are left as the literal characters they are: every
/// screen shows them as text and the binder prints them as strings.
pub fn clean_text(s: &str, max: usize, multiline: bool) -> String {
    let mut out = String::new();
    let mut newlines = 0;
    for ch in s.chars() {
        let bidi = matches!(ch, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}');
        let invisible = matches!(ch, '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}');
        if bidi || invisible {
            continue;
        }
        // Line and paragraph separators count as line breaks.
        let ch = if matches!(ch, '\u{2028}' | '\u{2029}') {
            '\n'
        } else {
            ch
        };
        if ch == '\n' && multiline {
            newlines += 1;
            if newlines <= 2 {
                out.push('\n');
            }
            continue;
        }
        if ch == '\r' {
            continue;
        }
        let ch = if ch == '\t' || (ch == '\n' && !multiline) {
            ' '
        } else {
            ch
        };
        if ch.is_control() {
            continue;
        }
        newlines = 0;
        out.push(ch);
    }
    let t = out.trim();
    t.chars().take(max).collect()
}

fn opt_clean(s: &Option<String>, max: usize) -> Option<String> {
    s.as_deref()
        .map(|x| clean_text(x, max, false))
        .filter(|x| !x.is_empty())
}

/// A submission after its checks: text cleaned, photos still as bytes for
/// the caller to re-encode (D-181: photos are decoded and re-encoded on a
/// household device before anyone sees them).
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedSubmission {
    pub kind: LinkKind,
    pub area: Option<String>,
    pub urgency: Urgency,
    pub text: String,
    pub name: Option<String>,
    pub contact: Option<String>,
    pub contact_pref: Option<ContactPref>,
    pub photos: Vec<Vec<u8>>,
    pub done: bool,
    pub reply: String,
    /// A well-formed sticker hint (D-352); the caller resolves it against
    /// the link's things, which needs the link secret.
    pub thing: Option<String>,
}

/// Whether text has the shape of a sticker hint (D-352): 1 to 32
/// base64url characters.
pub fn is_hint(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl Submission {
    /// Check a decrypted submission against the link it came through.
    /// Fails (and the household never sees it) when it does not fit.
    pub fn check(&self, link: &ShareLink) -> Result<CheckedSubmission> {
        use base64::Engine;
        let bad = |m: &str| Err(Error::Invalid(format!("link submission: {m}")));
        if self.v != 1 {
            return bad("unknown version");
        }
        if self.kind != Some(link.kind) {
            return bad("kind does not match the link");
        }
        if self.photos.len() > limits::PHOTOS {
            return bad("too many photos");
        }
        let mut photos = Vec::new();
        for p in &self.photos {
            let b = base64::engine::general_purpose::STANDARD
                .decode(p.trim())
                .map_err(|_| Error::Invalid("link submission: a photo is not base64".into()))?;
            if b.len() > limits::PHOTO_BYTES {
                return bad("a photo is too large");
            }
            photos.push(b);
        }
        let reply = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(self.reply.trim())
            .map_err(|_| Error::Invalid("link submission: bad reply secret".into()))?;
        if reply.len() != 32 {
            return bad("bad reply secret");
        }
        let text = clean_text(&self.text, limits::TEXT, true);
        if text.is_empty() && photos.is_empty() && !self.done {
            return bad("nothing was sent");
        }
        // The area must be one the link offered (or none).
        let area = opt_clean(&self.area, limits::SHORT)
            .filter(|a| link.shares.areas.iter().any(|x| x == a) || a == "Other");
        Ok(CheckedSubmission {
            kind: link.kind,
            area,
            urgency: if link.kind == LinkKind::Job {
                Urgency::Whenever
            } else {
                self.urgency.unwrap_or_default()
            },
            text,
            name: opt_clean(&self.name, limits::SHORT),
            contact: opt_clean(&self.contact, limits::CONTACT),
            contact_pref: self.contact_pref,
            photos,
            done: link.kind == LinkKind::Job && self.done,
            reply: self.reply.trim().to_string(),
            thing: self
                .thing
                .as_deref()
                .map(str::trim)
                .filter(|h| link.kind == LinkKind::Report && is_hint(h))
                .map(str::to_string),
        })
    }
}

// -- inspections -------------------------------------------------------------

/// Which inspection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectionKind {
    MoveIn,
    MoveOut,
    /// Any other walk-through (a yearly check).
    Routine,
}

impl InspectionKind {
    pub fn label(self) -> &'static str {
        match self {
            InspectionKind::MoveIn => "Move-in inspection",
            InspectionKind::MoveOut => "Move-out inspection",
            InspectionKind::Routine => "Inspection",
        }
    }
}

/// The condition of one thing on the checklist.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Condition {
    Good,
    Fair,
    Poor,
    Damaged,
    /// Not there or not applicable.
    None,
}

impl Condition {
    pub fn label(self) -> &'static str {
        match self {
            Condition::Good => "Good",
            Condition::Fair => "Fair",
            Condition::Poor => "Poor",
            Condition::Damaged => "Damaged",
            Condition::None => "Not applicable",
        }
    }
    /// Worse is higher.
    fn rank(self) -> u8 {
        match self {
            Condition::None => 0,
            Condition::Good => 1,
            Condition::Fair => 2,
            Condition::Poor => 3,
            Condition::Damaged => 4,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InspectionEntry {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<Condition>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub photos: Vec<AttachmentId>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InspectionRoom {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<RoomId>,
    pub entries: Vec<InspectionEntry>,
}

/// A name and a date written on the inspection by someone agreeing to it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Signature {
    pub name: String,
    /// "Owner", "Tenant", "Agent".
    pub role: String,
    pub date: Date,
}

/// A move-in or move-out inspection (D-186): a checklist by room, with a
/// condition, a note and photos per line, signed off by name and date.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Inspection {
    pub id: InspectionId,
    pub property: PropertyId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    pub kind: InspectionKind,
    pub date: Date,
    /// Who lives (or lived) there. A name is personal but not secret; it
    /// prints on the inspection, which is its purpose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tenant: Option<String>,
    pub rooms: Vec<InspectionRoom>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub signatures: Vec<Signature>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// The earlier inspection this one is compared with (a move-out with
    /// its move-in).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare_to: Option<InspectionId>,
    pub by: MemberId,
}
entity!(Inspection, Inspection);

/// The checklist lines a room starts with, from its name.
pub fn default_entries(room: &str) -> Vec<String> {
    let r = room.to_lowercase();
    let mut v: Vec<&str> = vec!["Walls", "Floor", "Ceiling", "Windows", "Doors"];
    if r.contains("kitchen") {
        v.extend([
            "Sink and taps",
            "Cabinets and counters",
            "Stove and oven",
            "Refrigerator",
            "Dishwasher",
        ]);
    } else if r.contains("bath") || r.contains("toilet") || r.contains("shower") {
        v.extend(["Toilet", "Sink and taps", "Tub or shower", "Fan"]);
    } else if r.contains("bed") {
        v.extend(["Closet"]);
    } else if r.contains("laundry") {
        v.extend(["Washer hookups", "Dryer vent"]);
    }
    v.extend(["Lights and outlets", "Smoke alarm"]);
    v.into_iter().map(String::from).collect()
}

/// Rooms with their starting checklists.
pub fn starting_rooms(rooms: &[(Option<RoomId>, String)]) -> Vec<InspectionRoom> {
    let mut list: Vec<(Option<RoomId>, String)> = rooms.to_vec();
    if list.is_empty() {
        list = ["Living room", "Kitchen", "Bathroom", "Bedroom"]
            .into_iter()
            .map(|n| (None, n.to_string()))
            .collect();
    }
    list.into_iter()
        .map(|(room, name)| InspectionRoom {
            entries: default_entries(&name)
                .into_iter()
                .map(|label| InspectionEntry {
                    label,
                    condition: None,
                    note: String::new(),
                    photos: vec![],
                })
                .collect(),
            name,
            room,
        })
        .collect()
}

/// One line of a side-by-side comparison.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CompareRow {
    pub room: String,
    pub label: String,
    pub before: Option<Condition>,
    pub before_note: String,
    pub after: Option<Condition>,
    pub after_note: String,
    /// The condition is worse now than before.
    pub worse: bool,
    /// The condition or the note differs.
    pub changed: bool,
}

/// Compare two inspections line by line, matched by room name and line.
/// Lines only one of them has are included with the other side empty.
pub fn compare(before: &Inspection, after: &Inspection) -> Vec<CompareRow> {
    let key = |r: &str, l: &str| (r.trim().to_lowercase(), l.trim().to_lowercase());
    let mut rows: Vec<CompareRow> = Vec::new();
    let mut index: BTreeMap<(String, String), usize> = BTreeMap::new();
    for r in &before.rooms {
        for e in &r.entries {
            index.insert(key(&r.name, &e.label), rows.len());
            rows.push(CompareRow {
                room: r.name.clone(),
                label: e.label.clone(),
                before: e.condition,
                before_note: e.note.clone(),
                after: None,
                after_note: String::new(),
                worse: false,
                changed: false,
            });
        }
    }
    for r in &after.rooms {
        for e in &r.entries {
            match index.get(&key(&r.name, &e.label)) {
                Some(&i) => {
                    rows[i].after = e.condition;
                    rows[i].after_note = e.note.clone();
                }
                None => rows.push(CompareRow {
                    room: r.name.clone(),
                    label: e.label.clone(),
                    before: None,
                    before_note: String::new(),
                    after: e.condition,
                    after_note: e.note.clone(),
                    worse: false,
                    changed: false,
                }),
            }
        }
    }
    for row in &mut rows {
        row.changed = row.before != row.after || row.before_note.trim() != row.after_note.trim();
        row.worse = match (row.before, row.after) {
            (Some(b), Some(a)) => a.rank() > b.rank() && b != Condition::None,
            _ => false,
        };
    }
    rows
}

/// A task made from a problem report (D-181): a one-off, due by urgency,
/// owned by the given member, counted as a repair (D-183).
pub fn task_from_report(
    r: &LinkReport,
    title: &str,
    owner: MemberId,
    room: Option<RoomId>,
    item: Option<ItemId>,
    contractor: Option<ContractorId>,
    today: Date,
) -> Task {
    use crate::priority::PriorityClass;
    use crate::schedule::Schedule;
    let days = match r.urgency {
        Urgency::Emergency => 0,
        Urgency::Soon => 3,
        Urgency::Whenever => 14,
    };
    let due = today
        .checked_add(jiff::Span::new().days(days))
        .unwrap_or(today);
    let mut steps = Vec::new();
    if !r.text.is_empty() {
        steps.push(format!("What was reported: {}", r.text));
    }
    Task {
        id: TaskId::new(),
        property: r.property,
        item,
        room,
        title: title.to_string(),
        owner,
        priority: if r.urgency == Urgency::Emergency {
            PriorityClass::LifeSafety
        } else {
            PriorityClass::PropertyLoss
        },
        schedule: Schedule::OneOff { due },
        window: None,
        start: today,
        steps,
        why: None,
        minutes: None,
        completion_fields: vec![],
        template: None,
        active: true,
        paused: false,
        not_applicable: false,
        guidance: None,
        contractor,
        cost_category: Some(crate::model::CostCategory::Repair),
        unit: r.unit.clone(),
    }
}

// -- units on tasks and costs (landlord basics, D-326) ---------------------

/// The unit whose rooms include `room`, if any (rooms in no unit are
/// shared, D-185).
pub fn unit_of_room(p: &Property, room: Option<RoomId>) -> Option<&Unit> {
    let room = room?;
    p.units.iter().find(|u| u.rooms.contains(&room))
}

/// Which unit of `p` a task is for (D-326): the task's own unit when it
/// names one of the property's units; otherwise the unit of the task's
/// room, or of its thing's room (`item_room`); otherwise none (the whole
/// property, or a shared room).
pub fn unit_of<'a>(p: &'a Property, task: &Task, item_room: Option<RoomId>) -> Option<&'a Unit> {
    if task.property != p.id {
        return None;
    }
    if let Some(u) = task.unit.as_deref().and_then(|u| p.unit(u)) {
        return Some(u);
    }
    unit_of_room(p, task.room.or(item_room))
}

// -- the smoke and CO alarm log (D-329) --------------------------------------

/// The templates whose tests belong in the alarm log.
pub const ALARM_TEMPLATES: [&str; 2] = ["smoke-alarm", "co-alarm"];

/// Which kind of alarm a thing is, from its template.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AlarmKind {
    Smoke,
    Co,
}

impl AlarmKind {
    pub fn of(item: &Item) -> Option<AlarmKind> {
        match item.template.as_deref()? {
            "smoke-alarm" => Some(AlarmKind::Smoke),
            "co-alarm" => Some(AlarmKind::Co),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            AlarmKind::Smoke => "Smoke alarm",
            AlarmKind::Co => "CO alarm",
        }
    }
}

/// One line of the alarm log: a life-safety task on a smoke or CO alarm,
/// done. Read from completions (which are append-only, never edited);
/// voided ones are left out.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AlarmLogLine {
    pub completion: CompletionId,
    pub at: Timestamp,
    pub item: ItemId,
    pub kind: AlarmKind,
    pub room: Option<RoomId>,
    /// The unit's id, or none for a shared room or a house.
    pub unit: Option<String>,
    pub task: TaskId,
    /// The "result" field (pass or fail) when it was given.
    pub result: Option<String>,
    /// Who did it: `done_by` when another device recorded it, else `by`.
    pub who: MemberId,
    pub contractor: Option<ContractorId>,
    pub via_link: bool,
}

/// Every smoke and CO alarm task done at `p`, newest first: for one unit
/// (`Some(id)`, that unit's own alarms only), or for the whole property
/// (`None`). Only life-safety tasks count (tests, batteries, replacing an
/// alarm), not anything else filed on the alarm.
pub fn alarm_log(
    p: &Property,
    unit: Option<&str>,
    items: &[Item],
    tasks: &[Task],
    completions: &[Completion],
    details: &[crate::model::CompletionDetail],
) -> Vec<AlarmLogLine> {
    use crate::priority::PriorityClass;
    let voided: std::collections::BTreeSet<CompletionId> =
        completions.iter().filter_map(|c| c.voids).collect();
    let mut out = Vec::new();
    for t in tasks
        .iter()
        .filter(|t| t.property == p.id && t.priority == PriorityClass::LifeSafety)
    {
        let Some(item) = t.item.and_then(|i| items.iter().find(|x| x.id == i)) else {
            continue;
        };
        let Some(kind) = AlarmKind::of(item) else {
            continue;
        };
        let u = unit_of(p, t, item.room).map(|u| u.id.clone());
        if unit.is_some() && unit != u.as_deref() {
            continue;
        }
        for c in completions
            .iter()
            .filter(|c| c.task == t.id && c.voids.is_none() && !voided.contains(&c.id))
        {
            let values = crate::records::effective_values(c, details);
            let result = match values.get("result").map(|v| &v.value) {
                Some(crate::fields::FieldValue::Choice(x)) => Some(x.clone()),
                Some(crate::fields::FieldValue::YesNo(b)) => {
                    Some(if *b { "pass" } else { "fail" }.to_string())
                }
                _ => None,
            };
            out.push(AlarmLogLine {
                completion: c.id,
                at: c.at,
                item: item.id,
                kind,
                room: t.room.or(item.room),
                unit: u.clone(),
                task: t.id,
                result,
                who: c.done_by.unwrap_or(c.by),
                contractor: crate::contractors::effective_contractor(c, details),
                via_link: c.via_link.is_some(),
            });
        }
    }
    out.sort_by(|a, b| b.at.cmp(&a.at).then(a.completion.cmp(&b.completion)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_text_is_cleaned_not_interpreted() {
        let s = "<script>alert(1)</script>\u{202E}gnp.exe\u{0007}\r\n\n\n\nnext #set text(red)";
        let c = clean_text(s, 4000, true);
        assert!(c.contains("<script>alert(1)</script>"));
        assert!(!c.contains('\u{202E}'));
        assert!(!c.contains('\u{0007}'));
        assert!(!c.contains("\n\n\n"));
        assert!(c.ends_with("#set text(red)"));
        assert_eq!(clean_text("a\nb", 10, false), "a b");
        assert_eq!(
            clean_text(&"x".repeat(5000), 4000, true).chars().count(),
            4000
        );
    }

    #[test]
    fn ids_are_stable() {
        let l = ShareLinkId(uuid::Uuid::from_u128(7));
        assert_eq!(report_id_for(l, "ab"), report_id_for(l, "ab"));
        assert_ne!(report_id_for(l, "ab"), report_id_for(l, "ac"));
        let r = report_id_for(l, "ab");
        assert_ne!(report_photo_id(r, 0), report_photo_id(r, 1));
    }

    #[test]
    fn comparison_marks_worse_lines() {
        let mk = |c: Condition, note: &str| Inspection {
            id: InspectionId::new(),
            property: PropertyId::new(),
            unit: None,
            kind: InspectionKind::MoveIn,
            date: jiff::civil::date(2026, 1, 1),
            tenant: None,
            rooms: vec![InspectionRoom {
                name: "Kitchen".into(),
                room: None,
                entries: vec![InspectionEntry {
                    label: "Floor".into(),
                    condition: Some(c),
                    note: note.into(),
                    photos: vec![],
                }],
            }],
            signatures: vec![],
            notes: None,
            compare_to: None,
            by: MemberId::new(),
        };
        let rows = compare(&mk(Condition::Good, ""), &mk(Condition::Damaged, "scratch"));
        assert_eq!(rows.len(), 1);
        assert!(rows[0].worse && rows[0].changed);
        let rows = compare(&mk(Condition::Fair, ""), &mk(Condition::Good, ""));
        assert!(!rows[0].worse && rows[0].changed);
    }

    #[test]
    fn checklists_follow_the_room() {
        assert!(default_entries("Main bathroom").contains(&"Toilet".to_string()));
        assert!(default_entries("Kitchen").contains(&"Refrigerator".to_string()));
        assert_eq!(starting_rooms(&[]).len(), 4);
    }
}
