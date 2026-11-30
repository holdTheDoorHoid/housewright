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
use housewright_core::model::{EntityKind, Flagged, Item, Member, Role, Sensitivity, Task};
use housewright_core::notify::{ChannelStatus, NotifyChannel, TestOutcome};
use housewright_core::reminders::ReminderKind;
use housewright_crypto::note::SealedNote;
use housewright_notify::{Failure, Message, MessageKind, Request, Service, Settings};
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
/// A test asked longer ago than this is not sent when the sender first
/// sees it (it was off): the person is told to ask again.
pub const TEST_FRESH_MS: i64 = 10 * 60 * 1000;
/// "Last sent" is written back at most this often (each write syncs).
pub const LAST_SENT_EVERY_MS: i64 = 12 * 60 * 60 * 1000;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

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
    pub this_device_sends: bool,
    /// The details are sealed (always, once saved).
    pub has_details: bool,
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
    /// Devices that can send: the household's always-on bridges.
    pub senders: Vec<SenderOut>,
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

fn context(id: &NotifyChannelId) -> Vec<u8> {
    format!("housewright/notify-channel/{id}").into_bytes()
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
    /// Assistant member (the always-on bridge, D-342).
    fn senders(&self) -> Result<Vec<SenderOut>, ApiError> {
        let devices = housewright_sync::notes::known_devices(&self.store)?;
        let mut out = Vec::new();
        for d in devices {
            let bridge = d
                .member
                .parse::<MemberId>()
                .ok()
                .and_then(|m| self.store.get::<Member>(&m.to_string()).ok().flatten())
                .is_some_and(|m| m.kind == MemberKind::HomeAssistant);
            if bridge {
                out.push(SenderOut {
                    id: d.id,
                    name: d.name,
                    this_device: d.this_device,
                });
            }
        }
        Ok(out)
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
        Ok(NotifyOverview {
            sync_on: housewright_sync::notes::this_device(&self.store)?.is_some(),
            senders: self.senders()?,
            channels,
            lock_screen_hidden: self.lock_screen_hidden()?,
        })
    }

    fn channel_out(&self, c: &NotifyChannel) -> Result<ChannelOut, ApiError> {
        let devices = housewright_sync::notes::known_devices(&self.store)?;
        let sender = devices.iter().find(|d| d.id == c.sender);
        let names = self.names()?;
        let status = c.status.as_ref().filter(|s| s.device == c.sender);
        let test = status.and_then(|s| s.test.as_ref());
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
            this_device_sends: sender.is_some_and(|d| d.this_device),
            has_details: c.sealed.is_some(),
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

    fn notify_save(&mut self, a: SaveArgs) -> Result<SavedChannel, ApiError> {
        let me = self.me()?;
        let label = a.label.trim().to_string();
        if label.is_empty() || label.chars().count() > 60 {
            return Err(ApiError::invalid(
                "give it a short name (up to 60 characters), like \"Family Discord\"".to_string(),
            ));
        }
        if !self.senders()?.iter().any(|s| s.id == a.sender) {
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
            let plain = zeroize::Zeroizing::new(
                serde_json::to_vec(&s).map_err(|e| ApiError::internal(e.to_string()))?,
            );
            let note = housewright_sync::notes::seal_for_device(
                &self.store,
                &c.sender,
                &context(&c.id),
                &plain,
            )?;
            c.service = service_key(s.service());
            c.sealed = Some(Flagged::sensitive(
                serde_json::to_value(&note).map_err(|e| ApiError::internal(e.to_string()))?,
            ));
        }
        c.label = label;
        c.no_details = a.no_details;
        c.paused = a.paused;
        self.store.put(&c)?;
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
    /// Channels whose reminders were looked at (not in quiet hours).
    checked: Vec<String>,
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
    /// Message key to when it went (or was given up on).
    #[serde(default)]
    sent: BTreeMap<String, i64>,
    #[serde(default)]
    tries: BTreeMap<String, u32>,
    /// The last `test_asked` answered.
    #[serde(default)]
    test_done_ms: i64,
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

    fn private_items(&self) -> Result<std::collections::BTreeSet<String>, ApiError> {
        Ok(self
            .store
            .list::<Item>()?
            .into_iter()
            .filter(|i| i.sensitivity == Sensitivity::Sensitive)
            .map(|i| format!("item/{}", i.id))
            .collect())
    }

    fn load_state(&self, c: &NotifyChannel, now_ms: i64) -> Result<LocalState, ApiError> {
        let since = c.sender_since.as_millisecond();
        let st: Option<LocalState> = self
            .store
            .meta(&state_key(&c.id))?
            .and_then(|s| serde_json::from_str(&s).ok());
        Ok(match st {
            Some(s) if s.since_ms == since => s,
            // First seen here (or chosen again): nothing planned before
            // now is sent, and nothing before the choice.
            _ => LocalState {
                since_ms: since,
                cursor_ms: now_ms.max(since),
                // A test asked before this device took the channel on is
                // still answered (it is how people check a new channel).
                test_done_ms: 0,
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
        if c.status.as_ref() == Some(&s) {
            return Ok(false);
        }
        // Re-read: the app may have changed other fields meanwhile.
        let mut fresh: NotifyChannel = self.store.fetch(&c.id.to_string())?;
        fresh.status = Some(s);
        self.store.put(&fresh)?;
        Ok(true)
    }

    fn problem(&mut self, c: &NotifyChannel, words: String) -> Result<bool, ApiError> {
        let now = self.store.now();
        self.set_status(c, |s| {
            if s.problem.as_deref() != Some(&words) {
                s.problem = Some(words);
                s.problem_since = Some(now);
            }
        })
    }

    /// The channels this device sends, with their settings opened.
    fn my_channels(&mut self) -> Result<Vec<(NotifyChannel, Settings)>, ApiError> {
        let Some(me) = housewright_sync::notes::this_device(&self.store)? else {
            return Ok(vec![]);
        };
        let mut out = Vec::new();
        for c in self.store.list::<NotifyChannel>()? {
            if c.sender != me || c.paused {
                continue;
            }
            let opened = c
                .sealed
                .as_ref()
                .and_then(|f| serde_json::from_value::<SealedNote>(f.value.clone()).ok())
                .and_then(|n| {
                    housewright_sync::notes::open_for_this_device(&self.store, &context(&c.id), &n)
                        .ok()
                })
                .and_then(|plain| serde_json::from_slice::<Value>(&plain).ok())
                .and_then(|v| Settings::parse(v).ok());
            match opened {
                Some(s) => match s.channel().check() {
                    Ok(_) => out.push((c, s)),
                    Err(e) => {
                        self.problem(&c, format!("The details no longer check out: {e}"))?;
                    }
                },
                None => {
                    self.problem(
                        &c,
                        "This device cannot open the details (they were sealed for another device, or this device was set up again). Enter them again.".into(),
                    )?;
                }
            }
        }
        Ok(out)
    }

    /// The messages due now on the channels this device sends (D-344).
    /// Each is recorded as sent before it goes, so a crash between sending
    /// and [`Api::notify_finish`] never repeats one.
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
        let private_tasks = self.private_tasks()?;
        let private_items = self.private_items()?;
        for (c, settings) in self.my_channels()? {
            let mut st = self.load_state(&c, now_ms)?;
            let cid = c.id.to_string();
            // A test, at once (quiet hours are for reminders the person did
            // not just ask for).
            if let Some(asked) = c.test_asked {
                let asked_ms = asked.as_millisecond();
                let answered = c
                    .status
                    .as_ref()
                    .and_then(|s| s.test.as_ref())
                    .is_some_and(|t| t.asked == asked);
                if asked_ms > st.test_done_ms && !answered {
                    st.test_done_ms = asked_ms;
                    if now_ms - asked_ms <= TEST_FRESH_MS {
                        let m = Message {
                            kind: MessageKind::Test,
                            title: "Housewright".into(),
                            body: if c.no_details {
                                "Test message: Housewright reminders will arrive here.".into()
                            } else {
                                format!(
                                    "Test message: Housewright reminders for {} will arrive here.",
                                    self.names()?
                                        .members
                                        .get(&c.person)
                                        .cloned()
                                        .unwrap_or_default()
                                )
                            },
                            at: rfc3339(now_ms),
                            key: format!("{cid}:test:{asked_ms}"),
                        };
                        round.items.push(Outgoing {
                            channel: cid.clone(),
                            service: settings.service(),
                            key: m.key.clone(),
                            at_ms: now_ms,
                            test: true,
                            request: settings.channel().request(&m),
                        });
                    } else {
                        self.set_status(&c, |s| {
                            s.test = Some(TestOutcome {
                                asked,
                                at: now,
                                ok: false,
                                words: "Not sent: the sending device was off when you asked. Ask again now that it is on.".into(),
                            })
                        })?;
                    }
                }
            }
            let Some(person) = self.store.get::<Member>(&c.person.to_string())? else {
                self.save_state(&c.id, &st)?;
                continue;
            };
            let prefs = person.reminders.clone().unwrap_or_default();
            let tz = housewright_core::repo::zone_or_utc(&self.first_property()?.time_zone);
            let local = tz.to_datetime(now).time();
            if prefs.quiet_hours.is_some_and(|q| q.contains(local)) {
                // Held: nothing is looked at, so it goes when they end.
                self.save_state(&c.id, &st)?;
                continue;
            }
            round.checked.push(cid.clone());
            let from_ms = st.cursor_ms.max(now_ms - MAX_LATE_MS);
            let from = Timestamp::from_millisecond(from_ms)
                .map_err(|e| ApiError::internal(e.to_string()))?;
            let mut room = MAX_PER_DAY
                .saturating_sub(st.sent.values().filter(|t| **t > now_ms - DAY_MS).count());
            for r in self.person_plan(&person, from, Some(2), PlanFor::Channel)? {
                if r.at_ms > now_ms {
                    break;
                }
                let key = format!("{cid}:{}:{:?}:{}", r.task_id, r.kind, r.at_ms);
                if st.sent.contains_key(&key) {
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
                    .is_ok_and(|t| private_tasks.contains(&t))
                    || r.open.as_ref().is_some_and(|o| private_items.contains(o));
                let (title, body) = if c.no_details || private {
                    plain_words(r.kind)
                } else {
                    (r.title.clone(), r.body.clone())
                };
                let m = Message {
                    kind: message_kind(r.kind),
                    title,
                    body,
                    at: rfc3339(r.at_ms),
                    key: key.clone(),
                };
                st.sent.insert(key.clone(), now_ms);
                round.items.push(Outgoing {
                    channel: cid.clone(),
                    service: settings.service(),
                    key,
                    at_ms: r.at_ms,
                    test: false,
                    request: settings.channel().request(&m),
                });
            }
            self.save_state(&c.id, &st)?;
        }
        Ok(round)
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
            let mut retry_from: Option<i64> = None;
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
                        let tries = st.tries.get(&o.key).copied().unwrap_or(0) + 1;
                        if f.passing() && tries < TRIES {
                            st.tries.insert(o.key.clone(), tries);
                            st.sent.remove(&o.key);
                            retry_from = Some(retry_from.map_or(o.at_ms, |r| r.min(o.at_ms)));
                        } else {
                            st.tries.remove(&o.key);
                            failed = Some(f.words(o.service));
                        }
                    }
                }
            }
            if round.checked.contains(&cid) {
                st.cursor_ms = match retry_from {
                    Some(at) => (at - 1).min(round.now_ms),
                    None => round.now_ms,
                };
            }
            // Forget what can no longer come round again.
            let oldest = round.now_ms - MAX_LATE_MS - DAY_MS;
            st.sent.retain(|_, t| *t > oldest);
            self.save_state(&c.id, &st)?;
            let now_ms = now.as_millisecond();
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
                    let cleared = s.problem.take().is_some();
                    s.problem_since = None;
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
    }
}
