//! Reminders to other apps (D-341 to D-352).
//!
//! In the app: `notify_channels`, `notify_save`, `notify_remove` and
//! `notify_test` set up channels. A channel's settings are sealed to the
//! device chosen to send (D-342, D-343) as they are saved; this device
//! never keeps them in the clear.
//!
//! On the sending device (the Home Assistant bridge): [`Api::notify_prepare`]
//! works out what is due on each channel this device sends, from the same
//! reminder plan the phones use, and builds the requests;
//! the caller sends them (without holding any lock), then hands the
//! results to [`Api::notify_finish`], which records them so nothing is
//! sent twice, retries what may pass, and tells the household how the
//! channel is doing.

use std::collections::BTreeMap;

use housewright_core::ids::{MemberId, NotifyChannelId};
use housewright_core::model::{
    EntityKind, Flagged, Item, Member, Property, Role, Sensitivity, Task,
};
use housewright_core::notify::{ChannelStatus, NotifyChannel, TestOutcome};
use housewright_core::reminders::ReminderKind;
use housewright_crypto::note::SealedNote;
use housewright_crypto::roster::DeviceRole;
use housewright_notify::{Failure, Message, MessageKind, Request, Service, Settings};
use housewright_sync::notes::KnownDevice;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::*;

/// How a private job is named where its title would show (D-346).
pub const PRIVATE_JOB: &str = "A job you marked private";
/// A reminder more than this late is not sent (the sender was off): it is
/// on the phones, and in the weekly list (D-344).
pub const MAX_LATE_MS: i64 = 6 * 60 * 60 * 1000;
/// At most this many messages on one channel in any 24 hours (D-344).
pub const MAX_PER_DAY: usize = 12;
/// Tries for a failure that may pass (no answer, 429, 5xx), a minute apart.
pub const TRIES: u32 = 3;
/// At most one test per channel this often (by the sender's clock).
pub const TEST_GAP_MS: i64 = 60 * 1000;
/// "Last sent" is written back at most this often (each write syncs).
pub const LAST_SENT_EVERY_MS: i64 = 12 * 60 * 60 * 1000;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// A channel whose "paused" was last set off by someone who may not
/// change it: the sender keeps it paused, and says so (D-343, D-363).
pub const PAUSED_UNTRUSTED: &str = "Treated as paused: it was last changed from a device that may not change this person's channel. Open it and save it again to resume.";
/// The same for "No details" set off: it is sent without details.
pub const DETAILS_UNTRUSTED: &str = "Sent without details: they were switched on from a device that may not change this person's channel. Open it and save it again to send details.";
/// A channel whose sender an owner said is not the household's bridge
/// (D-365): the sender stops, and the app says so.
pub const NOT_THE_BRIDGE: &str = "Not sent: an owner said this device is not the household's Home Assistant bridge. Choose the bridge and enter the details again.";
/// What the app says about a bridge too old to send (D-363).
pub const BRIDGE_TOO_OLD: &str =
    "Update the Home Assistant bridge to send reminders to other apps.";

/// What [`Api::person_plan`] is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanFor {
    /// This device's own notifications.
    ThisDevice,
    /// A channel to another app.
    Channel,
}

// -- the app's side --------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
pub struct SenderOut {
    pub id: String,
    pub name: String,
    pub this_device: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChannelStatusOut {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_sent: Option<Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem_since: Option<Timestamp>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TestOut {
    pub at: Timestamp,
    pub ok: bool,
    pub words: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChannelOut {
    pub id: String,
    pub person: String,
    pub person_name: String,
    pub service: String,
    pub service_name: String,
    pub label: String,
    pub no_details: bool,
    pub paused: bool,
    pub sender: String,
    /// The sending device's name, or "a device no longer in the
    /// household".
    pub sender_name: String,
    /// The sender is still in the household.
    pub sender_known: bool,
    /// An owner took the sender's bridge mark away (D-365): not sent.
    pub sender_revoked: bool,
    pub this_device_sends: bool,
    /// The details are sealed (always, once saved).
    pub has_details: bool,
    /// Who sealed the details: "Ana (Ana's phone)", or "a device no longer
    /// in the household" (then the sender no longer sends it, D-343).
    pub set_up_by: String,
    /// What the sender last said; absent until it has.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ChannelStatusOut>,
    /// A test was asked for and the sender has not answered yet.
    pub test_waiting: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub test: Option<TestOut>,
}

#[derive(Clone, Debug, Serialize)]
pub struct NotifyOverview {
    /// Sync is set up here (channels need it: the sender is another
    /// device).
    pub sync_on: bool,
    /// Devices that can send: the household's always-on bridges that say
    /// they can (D-363).
    pub senders: Vec<SenderOut>,
    /// Bridges that do not say so (too old to send): not offered, and the
    /// app says why ([`BRIDGE_TOO_OLD`]).
    pub old_senders: Vec<SenderOut>,
    pub channels: Vec<ChannelOut>,
    /// The words to show when this phone hides reminder details on its
    /// lock screen (D-296 applies to this phone only).
    pub lock_screen_hidden: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct SavedChannel {
    pub channel: ChannelOut,
    /// Plain http, a guessable public topic.
    pub warnings: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveArgs {
    #[serde(default)]
    id: Option<String>,
    /// Whose reminders (default: this device's person).
    #[serde(default)]
    person: Option<String>,
    label: String,
    #[serde(default)]
    no_details: bool,
    #[serde(default)]
    paused: bool,
    sender: String,
    /// `{"service": "...", ...}`. Needed for a new channel and whenever
    /// the sender changes; otherwise left out to keep what is sealed.
    #[serde(default)]
    settings: Option<Value>,
}

#[derive(Deserialize)]
struct ChannelIdArgs {
    id: String,
}

fn service_name(key: &str) -> String {
    Service::ALL
        .iter()
        .find(|s| service_key(**s) == key)
        .map(|s| s.name().to_string())
        .unwrap_or_else(|| key.to_string())
}

fn service_key(s: Service) -> String {
    serde_json::to_value(s)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default()
}

/// What a channel's note is bound to: the channel, whose reminders, and
/// which service (D-343). Changing the record's person or service makes
/// the note unopenable.
fn context(c: &NotifyChannel) -> Vec<u8> {
    format!(
        "housewright/notify-channel/v2/{}/{}/{}",
        c.id, c.person, c.service
    )
    .into_bytes()
}

/// What is sealed: the service's settings and a per-channel secret that
/// keys the message ids sent out (D-347), so a receiver of "No details"
/// messages cannot tell which ones are about the same job.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SealedSettings {
    settings: Settings,
    key: String,
}

/// The stable name of a reminder kind, for message keys.
fn kind_key(k: ReminderKind) -> &'static str {
    match k {
        ReminderKind::Due => "due",
        ReminderKind::FollowUp => "follow_up",
        ReminderKind::Rescheduled => "rescheduled",
        ReminderKind::Notice => "notice",
    }
}

/// "Ana (Ana's phone)".
fn device_words(d: &KnownDevice, names: &Names) -> String {
    let who = d
        .member
        .parse::<MemberId>()
        .ok()
        .and_then(|m| names.members.get(&m).cloned());
    match who {
        Some(w) => format!("{w} ({})", d.name),
        None => d.name.clone(),
    }
}

impl Api {
    pub(crate) fn notify_call(&mut self, cmd: &str, a: Value) -> Result<Value, ApiError> {
        match cmd {
            "notify_channels" => ok(self.notify_overview()?),
            "notify_save" => {
                let a: SaveArgs = args(a)?;
                ok(self.notify_save(a)?)
            }
            "notify_remove" => {
                let a: ChannelIdArgs = args(a)?;
                let c = self.channel_i_may_edit(&a.id)?;
                self.store
                    .delete(EntityKind::NotifyChannel, &c.id.to_string())?;
                // This device's own record of what it sent, if it sent.
                self.store.set_meta(&state_key(&c.id), "")?;
                ok(())
            }
            "notify_test" => {
                let a: ChannelIdArgs = args(a)?;
                let mut c = self.channel_i_may_edit(&a.id)?;
                c.test_asked = Some(self.store.now());
                self.store.put(&c)?;
                ok(self.channel_out(&c)?)
            }
            other => Err(ApiError::invalid(format!("unknown command '{other}'"))),
        }
    }

    /// Devices that may send: household devices acting as a Home
    /// Assistant member (the always-on bridge, D-342) that say they can
    /// send (D-363: the bridge's own member lists the device in
    /// `can_send`, and wrote that itself). Then the bridges that do not.
    fn senders_and_old(&self) -> Result<(Vec<SenderOut>, Vec<SenderOut>), ApiError> {
        let devices = housewright_sync::notes::known_devices(&self.store)?;
        let (mut can, mut old) = (Vec::new(), Vec::new());
        for d in devices {
            // Only a device an owner marked as the bridge in the signed
            // roster (D-364): the member record's kind, the device's name
            // and `can_send` are all written by the member themselves.
            if !d.bridge {
                continue;
            }
            let Some(m) = d
                .member
                .parse::<MemberId>()
                .ok()
                .and_then(|m| self.store.get::<Member>(&m.to_string()).ok().flatten())
            else {
                continue;
            };
            let said_so = m.can_send.contains(&d.id)
                && self
                    .store
                    .field_author(EntityKind::Member, &m.id.to_string(), "can_send")?
                    == Some(m.id);
            let out = SenderOut {
                id: d.id,
                name: d.name,
                this_device: d.this_device,
            };
            if said_so {
                can.push(out);
            } else {
                old.push(out);
            }
        }
        Ok((can, old))
    }

    /// On a bridge: say, on its own member record, that this device can
    /// send reminders to other apps (D-363), so the app offers it. Writes
    /// (and syncs) only when it is not said yet. Returns whether it wrote.
    pub fn notify_advertise(&mut self) -> Result<bool, ApiError> {
        let Some(me) = housewright_sync::notes::this_device(&self.store)? else {
            return Ok(false);
        };
        let author = self.store.author()?;
        let Some(mut m) = self.store.get::<Member>(&author.to_string())? else {
            return Ok(false);
        };
        if m.kind != MemberKind::HomeAssistant {
            return Ok(false);
        }
        let by_me = self
            .store
            .field_author(EntityKind::Member, &m.id.to_string(), "can_send")?
            == Some(m.id);
        if m.can_send.contains(&me) && by_me {
            return Ok(false);
        }
        // Only this member's own devices still in the household.
        let mine: std::collections::BTreeSet<String> =
            housewright_sync::notes::known_devices(&self.store)?
                .into_iter()
                .filter(|d| d.member == m.id.to_string())
                .map(|d| d.id)
                .collect();
        m.can_send.retain(|d| mine.contains(d) && *d != me);
        m.can_send.push(me);
        self.store.put_rewriting(&m, &["can_send"])?;
        Ok(true)
    }

    /// On an owner's device: mark in the signed roster, as the household's
    /// Home Assistant bridge, each device paired as one before the roster
    /// could say so (D-364). A device counts only when its member is a
    /// Home Assistant member *and* that kind was written by a member with
    /// an owner's device (the owner who paired it): a member who makes
    /// their own record look like Home Assistant writes the kind
    /// themselves, so their phone is never marked. Returns whether a new
    /// roster version was sent.
    pub fn confirm_bridges(&mut self) -> Result<bool, ApiError> {
        let devices = housewright_sync::notes::known_devices(&self.store)?;
        if !devices
            .iter()
            .any(|d| d.this_device && d.role == DeviceRole::Owner)
        {
            return Ok(false);
        }
        let owners = self.owner_members()?;
        let mut todo = Vec::new();
        for d in &devices {
            // Never one an owner took the mark from (D-365): only an owner
            // saying "This is our bridge" marks it again.
            if d.bridge || d.bridge_revoked || d.role != DeviceRole::Member {
                continue;
            }
            let Some(m) = d
                .member
                .parse::<MemberId>()
                .ok()
                .and_then(|m| self.store.get::<Member>(&m.to_string()).ok().flatten())
            else {
                continue;
            };
            let by_owner = self
                .store
                .field_author(EntityKind::Member, &m.id.to_string(), "kind")?
                .is_some_and(|a| owners.contains(&a.to_string()));
            if m.kind == MemberKind::HomeAssistant
                && by_owner
                && let Ok(id) = d.id.parse()
            {
                todo.push(id);
            }
        }
        if todo.is_empty() {
            return Ok(false);
        }
        let Some(c) = self.sync.as_mut() else {
            return Ok(false);
        };
        Ok(c.mark_bridges(&mut self.store, &todo)?)
    }

    /// [`Api::confirm_bridges`] after a sync: a failure does not stop the
    /// sync, but it is said once (its kind only) in the log, not swallowed;
    /// it is tried again at the next sync.
    pub(crate) fn confirm_bridges_logged(&mut self) {
        const KEY: &str = "bridge_mark_error";
        match self.confirm_bridges() {
            Ok(_) => {
                if self
                    .store
                    .meta(KEY)
                    .ok()
                    .flatten()
                    .is_some_and(|v| !v.is_empty())
                {
                    let _ = self.store.set_meta(KEY, "");
                }
            }
            Err(e) => {
                let before = self.store.meta(KEY).ok().flatten().unwrap_or_default();
                if before != e.code {
                    eprintln!(
                        "housewright: could not mark the Home Assistant bridge in the household's device list ({}); trying again at the next sync",
                        e.code
                    );
                    let _ = self.store.set_meta(KEY, &e.code);
                }
            }
        }
    }

    /// Members with an owner's device in the latest roster.
    fn owner_members(&self) -> Result<std::collections::BTreeSet<String>, ApiError> {
        Ok(housewright_sync::notes::known_devices(&self.store)?
            .into_iter()
            .filter(|d| d.role == DeviceRole::Owner)
            .map(|d| d.member)
            .collect())
    }

    /// Whether `field` of `c` counts (D-343): its current value was written
    /// by the channel's person or by a member with an owner's device in the
    /// latest roster. A field never written has its default, set by
    /// whoever made the record.
    fn field_trusted(
        &self,
        c: &NotifyChannel,
        field: &str,
        owners: &std::collections::BTreeSet<String>,
    ) -> Result<bool, ApiError> {
        Ok(
            match self
                .store
                .field_author(EntityKind::NotifyChannel, &c.id.to_string(), field)?
            {
                None => true,
                Some(m) => m == c.person || owners.contains(&m.to_string()),
            },
        )
    }

    fn notify_overview(&self) -> Result<NotifyOverview, ApiError> {
        let me = self.me()?;
        let mut channels = Vec::new();
        for c in self.store.list::<NotifyChannel>()? {
            // Each person sees their own; owners see everyone's (to tidy
            // up after someone leaves).
            if c.person == me.id || me.role == Role::Owner {
                channels.push(self.channel_out(&c)?);
            }
        }
        channels.sort_by(|a, b| {
            a.person_name
                .cmp(&b.person_name)
                .then(a.label.cmp(&b.label))
        });
        let (senders, old_senders) = self.senders_and_old()?;
        Ok(NotifyOverview {
            sync_on: housewright_sync::notes::this_device(&self.store)?.is_some(),
            senders,
            old_senders,
            channels,
            lock_screen_hidden: self.lock_screen_hidden()?,
        })
    }

    fn channel_out(&self, c: &NotifyChannel) -> Result<ChannelOut, ApiError> {
        let devices = housewright_sync::notes::known_devices(&self.store)?;
        let sender = devices.iter().find(|d| d.id == c.sender);
        let names = self.names()?;
        // A status is believed only when the sender's own member wrote it
        // (sync checks every change's author against the device that sent
        // it), and it names the sender (review LOW 7).
        let status_author =
            self.store
                .field_author(EntityKind::NotifyChannel, &c.id.to_string(), "status")?;
        let status = c.status.as_ref().filter(|s| {
            s.device == c.sender
                && sender.is_some_and(|d| status_author.is_some_and(|a| a.to_string() == d.member))
        });
        let test = status.and_then(|s| s.test.as_ref());
        let sealer = c
            .sealed
            .as_ref()
            .and_then(|f| serde_json::from_value::<SealedNote>(f.value.clone()).ok())
            .map(|n| n.sealer.to_string());
        let set_up_by = sealer
            .and_then(|id| devices.iter().find(|d| d.id == id))
            .map(|d| device_words(d, &names))
            .unwrap_or_else(|| "a device no longer in the household".into());
        Ok(ChannelOut {
            id: c.id.to_string(),
            person: c.person.to_string(),
            person_name: names.members.get(&c.person).cloned().unwrap_or_default(),
            service: c.service.clone(),
            service_name: service_name(&c.service),
            label: c.label.clone(),
            no_details: c.no_details,
            paused: c.paused,
            sender: c.sender.clone(),
            sender_name: sender
                .map(|d| d.name.clone())
                .unwrap_or_else(|| "a device no longer in the household".into()),
            sender_known: sender.is_some(),
            sender_revoked: sender.is_some_and(|d| d.bridge_revoked),
            this_device_sends: sender.is_some_and(|d| d.this_device),
            has_details: c.sealed.is_some(),
            set_up_by,
            status: status.map(|s| ChannelStatusOut {
                last_sent: s.last_sent,
                problem: s.problem.clone(),
                problem_since: s.problem_since,
            }),
            test_waiting: c
                .test_asked
                .is_some_and(|asked| test.is_none_or(|t| t.asked != asked)),
            test: test.map(|t| TestOut {
                at: t.at,
                ok: t.ok,
                words: t.words.clone(),
            }),
        })
    }

    fn channel_i_may_edit(&self, id: &str) -> Result<NotifyChannel, ApiError> {
        let id: NotifyChannelId = parse_id(id, "channel")?;
        let c: NotifyChannel = self.store.fetch(&id.to_string())?;
        let me = self.me()?;
        if c.person != me.id && me.role != Role::Owner {
            return Err(ApiError::invalid(
                "only the person it sends for, or an owner, can change this".to_string(),
            ));
        }
        Ok(c)
    }

    /// Seal `settings` for `c`'s sender, from this device, with a new
    /// per-channel secret; sets `c.service` and `c.sealed`. The sender
    /// sends it only if this device belongs to `c.person` or to an owner
    /// (D-343): that rule is checked where it cannot be skipped, on the
    /// sender.
    pub fn seal_channel(&self, c: &mut NotifyChannel, settings: Settings) -> Result<(), ApiError> {
        // Details are sealed only to a device an owner marked as the
        // household's bridge in the signed roster (D-364), whatever the
        // records say.
        if !housewright_sync::notes::known_devices(&self.store)?
            .iter()
            .any(|d| d.id == c.sender && d.bridge)
        {
            return Err(ApiError::invalid(
                "choose a device that sends: the household's Home Assistant bridge".to_string(),
            ));
        }
        c.service = service_key(settings.service());
        let key = housewright_crypto::primitives::random::<32>()
            .map_err(|e| ApiError::internal(e.to_string()))?;
        let sealed = SealedSettings {
            settings,
            key: housewright_crypto::encoding::hex(&key),
        };
        let plain = zeroize::Zeroizing::new(
            serde_json::to_vec(&sealed).map_err(|e| ApiError::internal(e.to_string()))?,
        );
        let note =
            housewright_sync::notes::seal_for_device(&self.store, &c.sender, &context(c), &plain)?;
        c.sealed = Some(Flagged::sensitive(
            serde_json::to_value(&note).map_err(|e| ApiError::internal(e.to_string()))?,
        ));
        Ok(())
    }

    fn notify_save(&mut self, a: SaveArgs) -> Result<SavedChannel, ApiError> {
        let me = self.me()?;
        let label = a.label.trim().to_string();
        if label.is_empty() || label.chars().count() > 60 {
            return Err(ApiError::invalid(
                "give it a short name (up to 60 characters), like \"Family Discord\"".to_string(),
            ));
        }
        let (senders, old) = self.senders_and_old()?;
        if !senders.iter().any(|s| s.id == a.sender) {
            if old.iter().any(|s| s.id == a.sender) {
                return Err(ApiError::invalid(BRIDGE_TOO_OLD.to_string()));
            }
            return Err(ApiError::invalid(
                "choose a device that sends: the household's Home Assistant bridge".to_string(),
            ));
        }
        let now = self.store.now();
        let mut c = match &a.id {
            Some(id) => self.channel_i_may_edit(id)?,
            None => {
                let person: MemberId = match &a.person {
                    Some(p) => parse_id(p, "member")?,
                    None => me.id,
                };
                if person != me.id && me.role != Role::Owner {
                    return Err(ApiError::invalid(
                        "you can send your own reminders; an owner can set this up for others"
                            .to_string(),
                    ));
                }
                let m: Member = self.store.fetch(&person.to_string())?;
                if !m.kind.is_person() {
                    return Err(ApiError::invalid("that is not a person".to_string()));
                }
                if a.settings.is_none() {
                    return Err(ApiError::invalid("enter the service's details".to_string()));
                }
                NotifyChannel {
                    id: NotifyChannelId::new(),
                    person,
                    service: String::new(),
                    label: String::new(),
                    no_details: false,
                    sender: a.sender.clone(),
                    sender_since: now,
                    sealed: None,
                    paused: false,
                    created_by: me.id,
                    created_at: now,
                    test_asked: None,
                    status: None,
                }
            }
        };
        if c.sender != a.sender {
            if a.settings.is_none() {
                return Err(ApiError::invalid(
                    "the details are sealed for the device that sent before: enter them again for the new one"
                        .to_string(),
                ));
            }
            c.sender = a.sender.clone();
            c.sender_since = now;
        }
        let mut warnings = Vec::new();
        if let Some(v) = a.settings {
            let s = Settings::parse(v).map_err(ApiError::invalid)?;
            warnings = s.channel().check().map_err(ApiError::invalid)?;
            self.seal_channel(&mut c, s)?;
        }
        // Saving as the person (or an owner) makes "no details", "paused"
        // and when the sender was chosen theirs again, even when unchanged
        // (the sender believes only their writes, D-343, D-363). A start
        // someone else set is not kept: the sender starts again from now.
        let owners = self.owner_members()?;
        let mut rewrite = Vec::new();
        if a.id.is_some() {
            for f in ["no_details", "paused"] {
                if !self.field_trusted(&c, f, &owners)? {
                    rewrite.push(f);
                }
            }
            if !self.field_trusted(&c, "sender_since", &owners)? {
                c.sender_since = now;
                rewrite.push("sender_since");
            }
        }
        c.label = label;
        c.no_details = a.no_details;
        c.paused = a.paused;
        self.store.put_rewriting(&c, &rewrite)?;
        Ok(SavedChannel {
            channel: self.channel_out(&c)?,
            warnings,
        })
    }
}

// -- the sender's side -----------------------------------------------------

/// One message to send.
#[derive(Debug)]
pub struct Outgoing {
    pub channel: String,
    pub service: Service,
    pub key: String,
    pub at_ms: i64,
    pub test: bool,
    pub request: Request,
}

/// What [`Api::notify_prepare`] found; hand it back to
/// [`Api::notify_finish`] with one result per item.
#[derive(Debug, Default)]
pub struct NotifyRound {
    pub now_ms: i64,
    pub items: Vec<Outgoing>,
    /// Channels whose reminders were looked at.
    checked: Vec<String>,
    /// Per channel: the earliest reminder held for quiet hours.
    held: BTreeMap<String, i64>,
    /// Channels that could not be looked at, with the kind of error (for
    /// the sender's log; never a value).
    pub errors: Vec<String>,
    /// Per channel: a problem that lasts while it is sent (details were
    /// switched on by someone who may not), kept rather than cleared when
    /// a message goes.
    standing: BTreeMap<String, &'static str>,
}

/// An item of a round and what happened to it.
type Sent = (Outgoing, Result<(), Failure>);

/// This device's own record for one channel it sends (in `meta`: never
/// synced, never exported).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct LocalState {
    /// The channel's `sender_since` when this record began; a new choice
    /// of sender starts a new record.
    since_ms: i64,
    /// Reminders planned up to here have been looked at.
    cursor_ms: i64,
    /// Message key to when it was handled: sent, capped or given up on.
    /// Only used so nothing is handled twice.
    #[serde(default)]
    sent: BTreeMap<String, i64>,
    /// When each message really went (or is going), for the daily cap.
    #[serde(default)]
    delivered: Vec<i64>,
    #[serde(default)]
    tries: BTreeMap<String, u32>,
    /// The last `test_asked` answered, and when (by this device's clock)
    /// the last test went.
    #[serde(default)]
    test_done_ms: i64,
    #[serde(default)]
    last_test_ms: i64,
}

fn state_key(id: &NotifyChannelId) -> String {
    format!("notify_state:{id}")
}

/// The words of a message that names nothing (D-345, D-346).
fn plain_words(kind: ReminderKind) -> (String, String) {
    let body = match kind {
        ReminderKind::Due | ReminderKind::Rescheduled => {
            "A Housewright job is due. Open Housewright to see it."
        }
        ReminderKind::FollowUp => "A Housewright job is still waiting. Open Housewright to see it.",
        ReminderKind::Notice => "Housewright has a notice for you. Open Housewright to see it.",
    };
    ("Housewright".to_string(), body.to_string())
}

fn message_kind(k: ReminderKind) -> MessageKind {
    match k {
        ReminderKind::Due => MessageKind::Due,
        ReminderKind::FollowUp => MessageKind::FollowUp,
        ReminderKind::Rescheduled => MessageKind::Rescheduled,
        ReminderKind::Notice => MessageKind::Notice,
    }
}

fn rfc3339(ms: i64) -> String {
    Timestamp::from_millisecond(ms)
        .map(|t| t.to_string())
        .unwrap_or_default()
}

/// The id a message carries out: keyed with the channel's own secret, so
/// it is stable for a repeat but says nothing about which job (D-347).
fn outward_key(secret: &str, key: &str) -> String {
    housewright_crypto::encoding::hex(&housewright_crypto::primitives::hmac_sha256(
        secret.as_bytes(),
        key.as_bytes(),
    ))[..32]
        .to_string()
}

/// A channel this device sends, opened and allowed.
struct Ready {
    channel: NotifyChannel,
    /// "No details", as trusted (D-343): on unless the person or an owner
    /// set it off.
    no_details: bool,
    /// [`DETAILS_UNTRUSTED`] when "no details" is on only because whoever
    /// set it off may not.
    standing: Option<&'static str>,
    settings: Settings,
    secret: String,
}

/// What the plan's time zones and private things are, for one round.
struct RoundFacts {
    private_tasks: std::collections::BTreeSet<TaskId>,
    private_items: std::collections::BTreeSet<String>,
    /// Each task's property's zone; notices use the first property's.
    task_zone: BTreeMap<String, jiff::tz::TimeZone>,
    default_zone: jiff::tz::TimeZone,
}

impl Api {
    /// Tasks on things marked private (D-41): never named to a channel.
    pub(crate) fn private_tasks(&self) -> Result<std::collections::BTreeSet<TaskId>, ApiError> {
        let private: std::collections::BTreeSet<ItemId> = self
            .store
            .list::<Item>()?
            .into_iter()
            .filter(|i| i.sensitivity == Sensitivity::Sensitive)
            .map(|i| i.id)
            .collect();
        Ok(self
            .store
            .list::<Task>()?
            .into_iter()
            .filter(|t| t.item.is_some_and(|i| private.contains(&i)))
            .map(|t| t.id)
            .collect())
    }

    fn round_facts(&self) -> Result<RoundFacts, ApiError> {
        let private_items = self
            .store
            .list::<Item>()?
            .into_iter()
            .filter(|i| i.sensitivity == Sensitivity::Sensitive)
            .map(|i| format!("item/{}", i.id))
            .collect();
        let zones: BTreeMap<PropertyId, jiff::tz::TimeZone> = self
            .store
            .list::<Property>()?
            .into_iter()
            .map(|p| (p.id, housewright_core::repo::zone_or_utc(&p.time_zone)))
            .collect();
        let task_zone = self
            .store
            .list::<Task>()?
            .into_iter()
            .filter_map(|t| {
                zones
                    .get(&t.property)
                    .map(|z| (t.id.to_string(), z.clone()))
            })
            .collect();
        let default_zone = self
            .first_property()
            .map(|p| housewright_core::repo::zone_or_utc(&p.time_zone))
            .unwrap_or(jiff::tz::TimeZone::UTC);
        Ok(RoundFacts {
            private_tasks: self.private_tasks()?,
            private_items,
            task_zone,
            default_zone,
        })
    }

    fn load_state(&self, c: &NotifyChannel, now_ms: i64) -> Result<LocalState, ApiError> {
        let since = c.sender_since.as_millisecond();
        // `sender_since` sits outside the signed note too. A value someone
        // else wrote does not start a new record (that would reset the
        // daily cap and the retries each time it changed), and none moves
        // the start past now: a start in the future would silence the
        // channel until then (D-363).
        let trusted = self.field_trusted(c, "sender_since", &self.owner_members()?)?;
        let st: Option<LocalState> = self
            .store
            .meta(&state_key(&c.id))?
            .and_then(|s| serde_json::from_str(&s).ok());
        Ok(match st {
            Some(s) if s.since_ms == since || !trusted => s,
            // First seen here (or chosen again): nothing planned before
            // now is sent (and so nothing before the choice, which is no
            // later than now).
            _ => LocalState {
                since_ms: since,
                cursor_ms: now_ms,
                ..Default::default()
            },
        })
    }

    fn save_state(&self, id: &NotifyChannelId, st: &LocalState) -> Result<(), ApiError> {
        self.store.set_meta(
            &state_key(id),
            &serde_json::to_string(st).map_err(|e| ApiError::internal(e.to_string()))?,
        )?;
        Ok(())
    }

    /// A channel not sent this round (paused, or not usable): nothing
    /// planned until now is sent later, so unpausing or fixing it does not
    /// let old reminders out in a burst (review MEDIUM 2).
    fn pass_over(&self, c: &NotifyChannel, now_ms: i64) -> Result<(), ApiError> {
        let mut st = self.load_state(c, now_ms)?;
        st.cursor_ms = st.cursor_ms.max(now_ms);
        self.save_state(&c.id, &st)
    }

    /// Write the channel's status when it changed (each write syncs).
    fn set_status(
        &mut self,
        c: &NotifyChannel,
        change: impl FnOnce(&mut ChannelStatus),
    ) -> Result<bool, ApiError> {
        let me = housewright_sync::notes::this_device(&self.store)?.unwrap_or_default();
        let mut s = c
            .status
            .clone()
            .filter(|s| s.device == me)
            .unwrap_or(ChannelStatus {
                device: me,
                ..Default::default()
            });
        change(&mut s);
        // The app believes a status only when this device's member wrote
        // it, so one someone else wrote is written again even when it says
        // the same (D-363, review of PR #51).
        let mine =
            self.store
                .field_author(EntityKind::NotifyChannel, &c.id.to_string(), "status")?
                == Some(self.store.author()?);
        if c.status.as_ref() == Some(&s) && mine {
            return Ok(false);
        }
        // Re-read: the app may have changed other fields meanwhile.
        let mut fresh: NotifyChannel = self.store.fetch(&c.id.to_string())?;
        fresh.status = Some(s);
        self.store.put_rewriting(&fresh, &["status"])?;
        Ok(true)
    }

    /// The problem this device last wrote for `c`, if any.
    fn own_problem(&self, c: &NotifyChannel) -> Result<Option<String>, ApiError> {
        let me = housewright_sync::notes::this_device(&self.store)?.unwrap_or_default();
        Ok(c.status
            .as_ref()
            .filter(|s| s.device == me)
            .and_then(|s| s.problem.clone()))
    }

    /// Clear a problem about who changed the channel once it no longer
    /// applies.
    fn clear_trust_problem(&mut self, c: &NotifyChannel) -> Result<bool, ApiError> {
        let p = self.own_problem(c)?;
        if !matches!(p.as_deref(), Some(PAUSED_UNTRUSTED | DETAILS_UNTRUSTED)) {
            return Ok(false);
        }
        self.set_status(c, |s| {
            s.problem = None;
            s.problem_since = None;
        })
    }

    fn problem(&mut self, c: &NotifyChannel, words: &str) -> Result<bool, ApiError> {
        let now = self.store.now();
        self.set_status(c, |s| {
            if s.problem.as_deref() != Some(words) {
                s.problem = Some(words.to_string());
                s.problem_since = Some(now);
            }
        })
    }

    /// Open a channel's details and decide whether it may be sent
    /// (D-343): the details must be signed by a device still in the
    /// household that belongs to the channel's person or to an owner, and
    /// bound to this channel, person and service.
    fn open_channel(&self, c: &NotifyChannel) -> Result<(Settings, String), &'static str> {
        const CANNOT_OPEN: &str = "This device cannot open the details (they were sealed for another device, changed, or this device was set up again). Enter them again.";
        let note = c
            .sealed
            .as_ref()
            .and_then(|f| serde_json::from_value::<SealedNote>(f.value.clone()).ok())
            .ok_or(CANNOT_OPEN)?;
        let opened = match housewright_sync::notes::open_for_this_device(
            &self.store,
            &context(c),
            &note,
        ) {
            Ok(o) => o,
            Err(housewright_sync::SyncError::Invalid(_)) => {
                return Err(
                    "Set up on a device that is no longer in the household, so it is no longer sent. Set it up again from one of your devices.",
                );
            }
            Err(_) => return Err(CANNOT_OPEN),
        };
        if opened.sealer_member != c.person.to_string() && opened.sealer_role != DeviceRole::Owner {
            return Err(
                "Set up on a device that may not send this person's reminders (only their own devices or an owner's may), so it is not sent. Set it up again from one of their devices.",
            );
        }
        let sealed: SealedSettings =
            serde_json::from_slice(&opened.plain).map_err(|_| CANNOT_OPEN)?;
        if service_key(sealed.settings.service()) != c.service {
            return Err(CANNOT_OPEN);
        }
        Ok((sealed.settings, sealed.key))
    }

    /// The channels this device sends, opened and allowed. The others it
    /// sends are passed over, with a problem written for the household.
    fn my_channels(&mut self, now_ms: i64) -> Result<Vec<Ready>, ApiError> {
        let Some(me) = housewright_sync::notes::this_device(&self.store)? else {
            return Ok(vec![]);
        };
        let owners = self.owner_members()?;
        // An owner said this device is not the bridge (D-365): it sends
        // nothing, and says why on each channel it had.
        let revoked = housewright_sync::notes::known_devices(&self.store)?
            .iter()
            .any(|d| d.this_device && d.bridge_revoked);
        let mut out = Vec::new();
        for c in self.store.list::<NotifyChannel>()? {
            if c.sender != me {
                continue;
            }
            if revoked {
                self.pass_over(&c, now_ms)?;
                self.problem(&c, NOT_THE_BRIDGE)?;
                continue;
            }
            // `sealed`, `no_details` and `paused` sit outside the signed
            // note, and sync lets any member write them. Each counts only
            // if the person or an owner wrote its current value; otherwise
            // the safe reading: refused, no details, paused (D-343). A
            // field never written has its default, set by whoever made the
            // record (and a record made by anyone else has no note that
            // opens). Where the app would show something else (not paused,
            // with details), a problem says so (D-363).
            let paused_ok = self.field_trusted(&c, "paused", &owners)?;
            let details_ok = self.field_trusted(&c, "no_details", &owners)?;
            let sealed_ok = self.field_trusted(&c, "sealed", &owners)?;
            if c.paused {
                self.pass_over(&c, now_ms)?;
                self.clear_trust_problem(&c)?;
                continue;
            }
            if !paused_ok {
                self.pass_over(&c, now_ms)?;
                self.problem(&c, PAUSED_UNTRUSTED)?;
                continue;
            }
            let standing = (!c.no_details && !details_ok).then_some(DETAILS_UNTRUSTED);
            let no_details = c.no_details || standing.is_some();
            if !sealed_ok {
                self.pass_over(&c, now_ms)?;
                self.problem(
                    &c,
                    "The details were last changed from a device that may not change this person's channel, so it is not sent. Set it up again from one of their devices.",
                )?;
                continue;
            }
            match self.open_channel(&c) {
                Ok((settings, secret)) => match settings.channel().check() {
                    Ok(_) => {
                        match standing {
                            // Said once; a failure's words take its place
                            // until a message goes again.
                            Some(w) => {
                                let p = self.own_problem(&c)?;
                                if p.is_none() || p.as_deref() == Some(PAUSED_UNTRUSTED) {
                                    self.problem(&c, w)?;
                                }
                            }
                            None => {
                                self.clear_trust_problem(&c)?;
                            }
                        }
                        out.push(Ready {
                            channel: c,
                            no_details,
                            standing,
                            settings,
                            secret,
                        })
                    }
                    Err(e) => {
                        self.pass_over(&c, now_ms)?;
                        self.problem(&c, &format!("The details no longer check out: {e}"))?;
                    }
                },
                Err(words) => {
                    self.pass_over(&c, now_ms)?;
                    self.problem(&c, words)?;
                }
            }
        }
        Ok(out)
    }

    /// The messages due now on the channels this device sends (D-344).
    /// Each is recorded as handled before it goes, so a crash between
    /// sending and [`Api::notify_finish`] never repeats one. A channel that
    /// fails is noted in `errors` and the others go on.
    pub fn notify_prepare(&mut self) -> Result<NotifyRound, ApiError> {
        let now = self.store.now();
        let now_ms = now.as_millisecond();
        let mut round = NotifyRound {
            now_ms,
            ..Default::default()
        };
        if self.store.meta("household_id")?.is_none() {
            return Ok(round);
        }
        let facts = self.round_facts()?;
        // Say this device can send (D-363); a failure here never stops a
        // round.
        let _ = self.notify_advertise();
        for ready in self.my_channels(now_ms)? {
            let cid = ready.channel.id.to_string();
            if let Some(w) = ready.standing {
                round.standing.insert(cid.clone(), w);
            }
            if let Err(e) = self.prepare_channel(&ready, &facts, now, &mut round) {
                round.errors.push(e.code);
                // The round goes on without it; nothing was marked handled.
                round.items.retain(|o| o.channel != cid);
                round.checked.retain(|c| *c != cid);
                round.held.remove(&cid);
                round.standing.remove(&cid);
            }
        }
        Ok(round)
    }

    fn prepare_channel(
        &mut self,
        ready: &Ready,
        facts: &RoundFacts,
        now: Timestamp,
        round: &mut NotifyRound,
    ) -> Result<(), ApiError> {
        let c = &ready.channel;
        let now_ms = now.as_millisecond();
        let mut st = self.load_state(c, now_ms)?;
        let cid = c.id.to_string();
        let build = |m: &Message| {
            ready
                .settings
                .channel()
                .request(m)
                .map_err(|_| ApiError::invalid("the details do not check out".to_string()))
        };
        // A test, once for each request, whatever the clocks say (the
        // phone's clock may be wrong), and at most one a minute. Quiet
        // hours are for reminders the person did not just ask for.
        if let Some(asked) = c.test_asked {
            let asked_ms = asked.as_millisecond();
            let answered = c
                .status
                .as_ref()
                .and_then(|s| s.test.as_ref())
                .is_some_and(|t| t.asked == asked);
            if asked_ms != st.test_done_ms && !answered && now_ms - st.last_test_ms >= TEST_GAP_MS {
                st.test_done_ms = asked_ms;
                st.last_test_ms = now_ms;
                let body = if ready.no_details {
                    "Test message: Housewright reminders will arrive here.".to_string()
                } else {
                    let who = self.names()?.members.get(&c.person).cloned();
                    format!(
                        "Test message: Housewright reminders for {} will arrive here.",
                        who.unwrap_or_default()
                    )
                };
                let raw = format!("{cid}:test:{asked_ms}");
                let m = Message {
                    kind: MessageKind::Test,
                    title: "Housewright".into(),
                    body,
                    at: rfc3339(now_ms),
                    key: outward_key(&ready.secret, &raw),
                };
                round.items.push(Outgoing {
                    channel: cid.clone(),
                    service: ready.settings.service(),
                    key: raw,
                    at_ms: now_ms,
                    test: true,
                    request: build(&m)?,
                });
            }
        }
        let Some(person) = self.store.get::<Member>(&c.person.to_string())? else {
            st.cursor_ms = st.cursor_ms.max(now_ms);
            self.save_state(&c.id, &st)?;
            return Ok(());
        };
        let prefs = person.reminders.clone().unwrap_or_default();
        round.checked.push(cid.clone());
        let from_ms = st.cursor_ms.max(now_ms - MAX_LATE_MS);
        let from =
            Timestamp::from_millisecond(from_ms).map_err(|e| ApiError::internal(e.to_string()))?;
        st.delivered.retain(|t| *t > now_ms - DAY_MS);
        let mut room = MAX_PER_DAY.saturating_sub(st.delivered.len());
        for r in self.person_plan(&person, from, Some(2), PlanFor::Channel)? {
            if r.at_ms > now_ms {
                break;
            }
            let key = format!("{cid}:{}:{}:{}", r.task_id, kind_key(r.kind), r.at_ms);
            if st.sent.contains_key(&key) {
                continue;
            }
            // The plan never places a reminder in quiet hours; one sent late
            // (the sender was off) waits for them to end, in the zone of
            // its own property.
            let zone = facts
                .task_zone
                .get(&r.task_id)
                .unwrap_or(&facts.default_zone);
            if prefs
                .quiet_hours
                .is_some_and(|q| q.contains(zone.to_datetime(now).time()))
            {
                let h = round.held.entry(cid.clone()).or_insert(r.at_ms);
                *h = (*h).min(r.at_ms);
                continue;
            }
            if room == 0 {
                // Capped (P5): left for the phones and the weekly list.
                st.sent.insert(key, now_ms);
                continue;
            }
            room -= 1;
            let private = r
                .task_id
                .parse::<TaskId>()
                .is_ok_and(|t| facts.private_tasks.contains(&t))
                || r.open
                    .as_ref()
                    .is_some_and(|o| facts.private_items.contains(o));
            let (title, body) = if ready.no_details || private {
                plain_words(r.kind)
            } else {
                (r.title.clone(), r.body.clone())
            };
            let m = Message {
                kind: message_kind(r.kind),
                title,
                body,
                at: rfc3339(r.at_ms),
                key: outward_key(&ready.secret, &key),
            };
            let request = build(&m)?;
            st.sent.insert(key.clone(), now_ms);
            st.delivered.push(now_ms);
            round.items.push(Outgoing {
                channel: cid.clone(),
                service: ready.settings.service(),
                key,
                at_ms: r.at_ms,
                test: false,
                request,
            });
        }
        self.save_state(&c.id, &st)
    }

    /// Record what happened to each item of `round` (results in the same
    /// order). Returns whether any channel's status changed (it syncs).
    pub fn notify_finish(
        &mut self,
        round: NotifyRound,
        results: Vec<Result<(), Failure>>,
    ) -> Result<bool, ApiError> {
        let mut by_channel: BTreeMap<String, Vec<Sent>> = BTreeMap::new();
        for (o, r) in round.items.into_iter().zip(
            results
                .into_iter()
                .chain(std::iter::repeat(Err(Failure::Unreachable))),
        ) {
            by_channel
                .entry(o.channel.clone())
                .or_default()
                .push((o, r));
        }
        for id in &round.checked {
            by_channel.entry(id.clone()).or_default();
        }
        let now = self.store.now();
        let mut changed = false;
        for (cid, list) in by_channel {
            let id: NotifyChannelId = parse_id(&cid, "channel")?;
            let Some(c) = self.store.get::<NotifyChannel>(&id.to_string())? else {
                continue;
            };
            let mut st = self.load_state(&c, round.now_ms)?;
            let mut back_to: Option<i64> = round.held.get(&cid).copied();
            let mut sent_one = false;
            let mut failed: Option<String> = None;
            let mut test: Option<TestOutcome> = None;
            for (o, r) in list {
                if o.test {
                    let asked = c.test_asked.unwrap_or(now);
                    test = Some(TestOutcome {
                        asked,
                        at: now,
                        ok: r.is_ok(),
                        words: match &r {
                            Ok(()) => format!("Sent. Look for it in {}.", o.service.name()),
                            Err(f) => f.words(o.service),
                        },
                    });
                    continue;
                }
                match r {
                    Ok(()) => {
                        st.tries.remove(&o.key);
                        sent_one = true;
                    }
                    Err(f) => {
                        // It did not go: it does not count against the cap.
                        if let Some(i) = st.delivered.iter().rposition(|t| *t == round.now_ms) {
                            st.delivered.remove(i);
                        }
                        let tries = st.tries.get(&o.key).copied().unwrap_or(0) + 1;
                        if f.passing() && tries < TRIES {
                            st.tries.insert(o.key.clone(), tries);
                            st.sent.remove(&o.key);
                            back_to = Some(back_to.map_or(o.at_ms, |r| r.min(o.at_ms)));
                        } else {
                            st.tries.remove(&o.key);
                            failed = Some(f.words(o.service));
                        }
                    }
                }
            }
            if round.checked.contains(&cid) {
                st.cursor_ms = match back_to {
                    Some(at) => (at - 1).min(round.now_ms),
                    None => round.now_ms,
                };
            }
            // Forget what can no longer come round again.
            let oldest = round.now_ms - MAX_LATE_MS - DAY_MS;
            st.sent.retain(|_, t| *t > oldest);
            self.save_state(&c.id, &st)?;
            let now_ms = now.as_millisecond();
            let standing = round.standing.get(&cid).copied();
            changed |= self.set_status(&c, |s| {
                if let Some(t) = test {
                    s.test = Some(t);
                }
                if let Some(w) = failed {
                    if s.problem.as_deref() != Some(&w) {
                        s.problem = Some(w);
                        s.problem_since = Some(now);
                    }
                } else if sent_one {
                    let cleared = match standing {
                        Some(w) => {
                            if s.problem.as_deref() != Some(w) {
                                s.problem = Some(w.to_string());
                                s.problem_since = Some(now);
                            }
                            false
                        }
                        None => {
                            s.problem_since = None;
                            s.problem.take().is_some()
                        }
                    };
                    if cleared
                        || s.last_sent
                            .is_none_or(|t| now_ms - t.as_millisecond() >= LAST_SENT_EVERY_MS)
                    {
                        s.last_sent = Some(now);
                    }
                }
            })?;
        }
        Ok(changed)
    }

    /// Prepare, send each with `send`, finish (tests, and a sender with no
    /// lock to release).
    pub fn notify_once(
        &mut self,
        send: &mut dyn FnMut(&Outgoing) -> Result<(), Failure>,
    ) -> Result<usize, ApiError> {
        let round = self.notify_prepare()?;
        let results: Vec<_> = round.items.iter().map(&mut *send).collect();
        let n = results.iter().filter(|r| r.is_ok()).count();
        self.notify_finish(round, results)?;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_words_name_nothing() {
        for k in [
            ReminderKind::Due,
            ReminderKind::FollowUp,
            ReminderKind::Rescheduled,
            ReminderKind::Notice,
        ] {
            let (t, b) = plain_words(k);
            assert_eq!(t, "Housewright");
            assert!(b.contains("Open Housewright"));
        }
        assert_eq!(service_name("telegram"), "Telegram");
        assert_eq!(service_key(Service::Ntfy), "ntfy");
        assert_eq!(kind_key(ReminderKind::FollowUp), "follow_up");
    }

    #[test]
    fn outward_keys_are_stable_and_unlinkable() {
        let a = outward_key("secret-1", "c:task-1:due:1");
        assert_eq!(a, outward_key("secret-1", "c:task-1:due:1"));
        assert_eq!(a.len(), 32);
        assert!(!a.contains("task"));
        assert_ne!(a, outward_key("secret-2", "c:task-1:due:1"));
        assert_ne!(a, outward_key("secret-1", "c:task-1:follow_up:2"));
    }
}
