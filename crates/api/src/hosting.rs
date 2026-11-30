//! Housewright hosting and its extras, as commands (Phase 11, D-195 to
//! D-220).
//!
//! The session token of the person who pays is kept in this device's own
//! sync state (never exported, never synced), under `hosting:session`.
//! The household's devices all see the plan through device-signed
//! requests; only the payer's device can change billing.
//!
//! The extras' disclosure screens are written here, once, so the web app
//! and the Android app show the same words, and the version the server
//! checks (`EXTRAS_DISCLOSURE_VERSION`) moves with them (D-214).

use housewright_crypto::page::PageCheck;
use housewright_crypto::wire::{
    AccountView, HostingInfo, LabelDraft, NewDestination, PlanView, PushSubscription,
    ReminderSchedule, SharedReminder,
};
use housewright_sync::SyncClient;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::*;

/// Commands under `hosting_` and `extras_`.
pub const HOSTING_COMMANDS: &[&str] = &[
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
];

/// The disclosure screens' version (the server refuses another).
pub const EXTRAS_DISCLOSURE_VERSION: u32 = housewright_crypto::wire::EXTRAS_DISCLOSURE_VERSION;

const SESSION: &str = "hosting:session";
const PENDING: &str = "hosting:pending";
const PLAN: &str = "hosting:plan";
const PAGE: &str = "hosting:page_check";
const HOSTED: &str = "hosting:hosted:";
const UPLOADED: &str = "hosting:uploaded:";
/// The newest tenant page release accepted, per server address (review
/// N5; pass 2, P6: kept per server, and resettable).
const PAGE_MIN: &str = "hosting:page_min_release:";
/// What the person chose on this device for a reminder destination this
/// device created: its channel and whether to include titles (review
/// SY-2, D-214). The server's list says which destinations exist; only
/// this record says the person agreed to share with one, and how.
const CONSENT_DEST: &str = "hosting:consent:dest:";
/// A reminder extra as this device last set it: present while it is on
/// here (switched on here, or a destination for it was added here).
const CONSENT_EXTRA: &str = "hosting:consent:extra:";
/// The app's own hosting address (D-220), set at build time from the one
/// setting `HW_HOSTING_URL` / `VITE_HOSTING_URL` (see `build.rs`).
const HOSTING_URL: &str = env!("HOUSEWRIGHT_HOSTING_URL");
/// How far ahead reminders are shared.
const HORIZON_DAYS: i64 = 60;
const DAY_MS: u64 = 86_400_000;

#[derive(Clone, Serialize, Deserialize)]
struct Session {
    server: String,
    session: String,
    email: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Pending {
    server: String,
    email: String,
    signin: String,
    poll_secret: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct CachedPlan {
    at_ms: u64,
    plan: PlanView,
}

/// This device's own record of a destination it added (review SY-2).
#[derive(Clone, Serialize, Deserialize)]
struct DestConsent {
    channel: String,
    include_title: bool,
}

/// The extra a reminder channel belongs to (the server's own mapping).
fn extra_of_channel(channel: &str) -> Option<&'static str> {
    match channel {
        "email" => Some("email_reminders"),
        "push" => Some("push_reminders"),
        "sms" => Some("text_reminders"),
        _ => None,
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct CachedPage {
    at_ms: u64,
    server: String,
    check: PageCheck,
}

/// One extra's disclosure screen (D-214).
#[derive(Clone, Serialize)]
pub struct Disclosure {
    pub extra: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    /// Exactly what is sent to Housewright's server.
    pub shared: &'static [&'static str],
    /// What is never sent.
    pub not_shared: &'static [&'static str],
    /// Who else handles it.
    pub processors: &'static [&'static str],
    pub off: &'static str,
    pub allowance: Option<&'static str>,
}

pub const DISCLOSURES: &[Disclosure] = &[
    Disclosure {
        extra: "email_reminders",
        title: "E-mail reminders",
        summary: "Reminders by e-mail, for when this device is off or the app is closed. Your phone still reminds you as well.",
        shared: &[
            "The e-mail address you add (confirmed with a code first).",
            "For each upcoming reminder of yours: the time it is due.",
            "The task's title, only if you tick \"Include task titles\" for that address.",
        ],
        not_shared: &[
            "Where things are, steps, notes, photos, costs, contractors or anything else in your records.",
            "Other people's tasks: each person adds their own addresses.",
        ],
        processors: &["Postmark, which sends the e-mails."],
        off: "Turning this off deletes every address and every reminder shared for it, at once.",
        allowance: None,
    },
    Disclosure {
        extra: "push_reminders",
        title: "Push reminders in the browser",
        summary: "Reminders from the web app even when its tab is closed. Choose \"Without titles\" and the notification only says \"You have something due\": the push carries no words at all.",
        shared: &[
            "This browser's push address and keys (made by the browser for Housewright only).",
            "For each upcoming reminder of yours: the time it is due.",
            "The task's title, only if you choose \"With titles\". It is encrypted for this browser before it leaves our server.",
        ],
        not_shared: &[
            "Anything else in your records.",
            "Without titles: not even the title. The browser shows \"You have something due\".",
        ],
        processors: &[
            "Your browser's push service (for example Google's, Mozilla's or Apple's), which delivers it.",
        ],
        off: "Turning this off deletes the push address and every reminder shared for it, at once.",
        allowance: None,
    },
    Disclosure {
        extra: "text_reminders",
        title: "Text-message reminders",
        summary: "Reminders by text message to a US mobile number.",
        shared: &[
            "The phone number you add (confirmed with a code first).",
            "For each upcoming reminder of yours: the time it is due.",
            "The task's title, only if you tick \"Include task titles\".",
        ],
        not_shared: &["Anything else in your records."],
        processors: &[
            "Twilio, which sends the texts (phone companies see them too, as with any text).",
        ],
        off: "Turning this off deletes every number and every reminder shared for it, at once.",
        allowance: Some(
            "Comes with a paid plan (not the free trial). Plans include 50 texts a month. When they are used up, reminders go by e-mail or push instead if you set one up, until the 1st of the month. You are never charged for going over; top-ups are optional.",
        ),
    },
    Disclosure {
        extra: "ai_labels",
        title: "AI label reading",
        summary: "For labels this device cannot read well: an AI reads the brand, model and serial from one photo. You check and correct what it read before anything is saved.",
        shared: &[
            "Only the one photo you choose, each time you tap \"Read with AI\", after the app shows it to you.",
        ],
        not_shared: &[
            "Nothing else: not the thing's name, room, your other photos or records.",
            "The photo and what was read are not stored on our server, and not used to train AI.",
        ],
        processors: &[
            "Anthropic (the Claude API), which reads the photo. Under its commercial terms, API data is not used for training.",
        ],
        off: "Turning this off stops it. Nothing is stored to delete.",
        allowance: Some(
            "Comes with a paid plan (not the free trial). Plans include 30 label readings a month. When they are used up, type the details or use this device's own reader; never charged for going over.",
        ),
    },
];

#[derive(Deserialize)]
struct ServerArg {
    #[serde(default)]
    server: Option<String>,
}

#[derive(Deserialize)]
struct SigninArgs {
    server: String,
    email: String,
}

#[derive(Deserialize)]
struct PollArgs {
    #[serde(default)]
    code: Option<String>,
}

#[derive(Deserialize)]
struct StartArgs {
    device_name: String,
}

#[derive(Deserialize)]
struct PlanArgs {
    plan: String,
}

#[derive(Deserialize)]
struct BlocksArgs {
    blocks: u32,
}

#[derive(Deserialize)]
struct EmailArgs {
    email: String,
}

#[derive(Deserialize)]
struct ExtraArgs {
    extra: String,
    on: bool,
    #[serde(default)]
    disclosure: u32,
}

#[derive(Deserialize)]
struct DestArgs {
    channel: String,
    #[serde(default)]
    address: Option<String>,
    #[serde(default)]
    push: Option<PushSubscription>,
    include_title: bool,
}

#[derive(Deserialize)]
struct VerifyArgs {
    id: String,
    code: String,
}

#[derive(Deserialize)]
struct IdArgs {
    id: String,
}

#[derive(Deserialize)]
pub(crate) struct AiLabelArgs {
    #[serde(default)]
    media_type: Option<String>,
}

#[derive(Serialize)]
struct InfoOut {
    server: String,
    info: HostingInfo,
}

#[derive(Serialize)]
pub struct HostingStatusOut {
    /// This build can reach servers at all.
    pub available: bool,
    /// This household syncs with a Housewright hosting server.
    pub hosted: bool,
    pub server: Option<String>,
    /// This device is signed in as the payer.
    pub signed_in: bool,
    pub email: Option<String>,
    /// A sign-in is waiting for the e-mailed link or code.
    pub signin_pending: bool,
    /// The payer's view (when signed in and reachable).
    pub account: Option<AccountView>,
    /// The household's plan as this device last saw it.
    pub plan: Option<PlanView>,
    /// A calm line for the lapse banner, when there is one to show.
    pub banner: Option<String>,
    /// The tenant page check, on a hosted server (Q-42).
    pub page_check: Option<PageCheck>,
    pub error: Option<String>,
}

#[derive(Serialize)]
struct ExtrasOut {
    hosted: bool,
    owner: bool,
    on: Vec<String>,
    disclosure_version: u32,
    disclosures: &'static [Disclosure],
    destinations: Vec<housewright_crypto::wire::DestinationView>,
    usage: Option<housewright_crypto::wire::UsageView>,
    state: Option<String>,
    /// Texts and AI label reading need a paid plan (D-221).
    paid: bool,
    push_key: Option<String>,
}

#[derive(Serialize)]
struct UrlOut {
    url: String,
}

fn unavailable() -> ApiError {
    ApiError {
        code: "unavailable".into(),
        message: "This version of the app cannot reach Housewright hosting.".into(),
    }
}

fn signed_out() -> ApiError {
    ApiError {
        code: "signed_out".into(),
        message: "Sign in to Housewright hosting with your e-mail address first.".into(),
    }
}

fn not_hosted() -> ApiError {
    ApiError {
        code: "not_hosted".into(),
        message: "Extras need Housewright hosting. Set it up in Settings, Sync.".into(),
    }
}

fn date_words(ms: u64) -> String {
    jiff::Timestamp::from_millisecond(ms as i64)
        .map(|t| {
            t.to_zoned_datetime(jiff::tz::TimeZone::UTC)
                .strftime("%-d %B %Y")
                .to_string()
        })
        .unwrap_or_default()
}

/// The lapse banner (D-199): only in the states that need one, calm, and
/// with what to do.
pub(crate) fn banner(p: &PlanView, now: u64) -> Option<String> {
    match p.state.as_str() {
        "read_only" => Some(format!(
            "Housewright hosting is paused, so syncing has stopped. Everything is still on this device and keeps working. The server's encrypted copy stays read-only until {}, then it is deleted. Choose a plan to carry on syncing, or download a copy.",
            date_words(p.delete_at_ms.unwrap_or(now))
        )),
        "past_due" => Some(
            "The last payment for Housewright hosting didn't go through. Everything keeps working while the payment service tries again; check the card in \"Manage billing\".".into(),
        ),
        "trial" if p.trial_ends_ms.is_some_and(|e| e <= now + 3 * DAY_MS) => Some(format!(
            "The free trial of Housewright hosting ends on {}. Nothing is charged; choose a plan to keep syncing after that.",
            date_words(p.trial_ends_ms.unwrap_or(now))
        )),
        _ => None,
    }
}

impl Api {
    fn now_ms(&self) -> u64 {
        self.store.now().as_millisecond().max(0) as u64
    }

    fn kv<T: for<'de> Deserialize<'de>>(&self, key: &str) -> Option<T> {
        // The sign-in and a sign-in being finished are capabilities:
        // sealed with the device-local key (review SH-1). Sealed and not
        // openable now reads as signed out and changes nothing.
        if housewright_sync::SECRET_KEYS.contains(&key) {
            return housewright_sync::get_secret(&self.store, key)
                .ok()
                .flatten()
                .and_then(|v| serde_json::from_str(&v).ok());
        }
        self.store
            .sync_get(key)
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_str(&v).ok())
    }

    fn put_kv<T: Serialize>(&self, key: &str, v: &T) -> Result<(), ApiError> {
        let text = serde_json::to_string(v).map_err(|e| ApiError::internal(e.to_string()))?;
        if housewright_sync::SECRET_KEYS.contains(&key) {
            housewright_sync::put_secret(&self.store, key, &text)?;
        } else {
            self.store.sync_set(key, &text)?;
        }
        Ok(())
    }

    fn session(&self) -> Result<Session, ApiError> {
        self.kv(SESSION).ok_or_else(signed_out)
    }

    /// The hosting session (kept across "stop syncing", so the payer can
    /// still cancel or delete the account from here).
    pub(crate) fn hosting_session_raw(&self) -> Option<String> {
        self.store.sync_get(SESSION).ok().flatten()
    }

    pub(crate) fn restore_hosting_session(&self, raw: Option<String>) {
        if let Some(r) = raw {
            let _ = self.store.sync_set(SESSION, &r);
        }
    }

    /// Whether the household's sync server is a hosted one (asked once
    /// per server and remembered).
    pub(crate) fn is_hosted(&mut self) -> bool {
        self.hosted_state() == Some(true)
    }

    /// Whether the household's server is a hosted one: `Some(true)` once it
    /// has ever said so, or when it is the app's own hosting address (both
    /// sticky: a server cannot talk its way out of the page check, review
    /// L1); `Some(false)` when it answered that it is self-hosted; `None`
    /// when it could not be asked.
    fn hosted_state(&mut self) -> Option<bool> {
        let cfg = SyncClient::config(&self.store).ok().flatten()?;
        let key = format!("{HOSTED}{}", cfg.server);
        if cfg.server.trim_end_matches('/') == HOSTING_URL.trim_end_matches('/') {
            let _ = self.store.sync_set(&key, "1");
            return Some(true);
        }
        let known = self.store.sync_get(&key).ok().flatten();
        if known.as_deref() == Some("1") {
            return Some(true);
        }
        let store = &self.store;
        let c = self.sync.as_mut()?;
        match c.health(store, &cfg.server) {
            Ok(h) => {
                let hosted = h.hosting.is_some();
                let _ = self.store.sync_set(&key, if hosted { "1" } else { "0" });
                Some(hosted)
            }
            Err(_) => known.map(|k| k == "1"),
        }
    }

    /// Fetch and remember the household's plan.
    fn refresh_plan(&mut self) -> Result<PlanView, ApiError> {
        let store = &self.store;
        let c = self.sync.as_mut().ok_or_else(unavailable)?;
        let plan = c.hosting_plan(store)?;
        let now = self.now_ms();
        self.put_kv(
            PLAN,
            &CachedPlan {
                at_ms: now,
                plan: plan.clone(),
            },
        )?;
        Ok(plan)
    }

    /// The tenant page check, fresh (D-216); remembered for the warning.
    pub(crate) fn page_check_now(&mut self, server: &str) -> Result<PageCheck, ApiError> {
        let key = format!("{PAGE_MIN}{}", server.trim_end_matches('/'));
        let min: u64 = self
            .store
            .sync_get(&key)?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let c = self.sync.as_mut().ok_or_else(unavailable)?;
        let check = c.check_link_page(server, min)?;
        if check.matches && check.release > min {
            // Never accept an older signed page from this server again
            // (review N5), unless the person says so (P6).
            self.store.sync_set(&key, &check.release.to_string())?;
        }
        let now = self.now_ms();
        self.put_kv(
            PAGE,
            &CachedPage {
                at_ms: now,
                server: server.into(),
                check: check.clone(),
            },
        )?;
        Ok(check)
    }

    /// Before a link is made: the page it opens must be the published one
    /// (Owner, Q-42). The check runs on every server (review L1). On a
    /// hosted server, or one that could not say what it is, a page that
    /// differs or could not be fetched means "not verified" and no link is
    /// made. A self-hosted server is the household's own: a different page
    /// there (an older or modified version) is shown as a warning only.
    pub(crate) fn hosted_page_gate(&mut self, server: &str) -> Result<(), ApiError> {
        let hosted = self.hosted_state();
        let check = self.page_check_now(server);
        match (hosted, check) {
            (_, Ok(c)) if c.matches => Ok(()),
            (Some(false), _) => Ok(()),
            (_, Ok(c)) => Err(ApiError {
                code: "page_mismatch".into(),
                message: page_warning(&c),
            }),
            (_, Err(_)) => Err(ApiError {
                code: "page_unchecked".into(),
                message: "Couldn't check the tenant page on the sync server just now, so no link was made. Try again when you're online.".into(),
            }),
        }
    }

    /// The warning to show on the Links screen, if the last check failed.
    pub(crate) fn page_warning(&self) -> Option<String> {
        let c: CachedPage = self.kv(PAGE)?;
        (!c.check.matches).then(|| page_warning(&c.check))
    }

    /// An extra switched off on this device: forget that it was on, and
    /// every destination of its channel (the server deletes those too).
    fn forget_extra_consent(&self, extra: &str) -> Result<(), ApiError> {
        self.store.sync_remove(&format!("{CONSENT_EXTRA}{extra}"))?;
        for k in self.store.sync_keys(CONSENT_DEST)? {
            let id = &k[CONSENT_DEST.len()..];
            let channel = self.kv::<DestConsent>(&k).map(|c| c.channel);
            if channel.as_deref().and_then(extra_of_channel) == Some(extra) {
                self.store.sync_remove(&k)?;
                self.store.sync_remove(&format!("{UPLOADED}{id}"))?;
            }
        }
        Ok(())
    }

    /// During sync, on a hosted household: refresh the plan, share this
    /// device's upcoming reminders with its destinations, and check the
    /// tenant page about once a day. Errors stay quiet (the next sync
    /// tries again); nothing here can stop sync itself.
    pub(crate) fn hosting_after_sync(&mut self) {
        if self.sync.is_none()
            || !SyncClient::is_set_up(&self.store).unwrap_or(false)
            || !self.is_hosted()
        {
            return;
        }
        let plan = self.refresh_plan().ok();
        if plan
            .as_ref()
            .is_some_and(|p| matches!(p.state.as_str(), "trial" | "active" | "past_due"))
        {
            let _ = self.upload_reminders();
        }
        let now = self.now_ms();
        let due = self
            .kv::<CachedPage>(PAGE)
            .is_none_or(|c| c.at_ms + DAY_MS <= now);
        if due && let Ok(Some(cfg)) = SyncClient::config(&self.store) {
            let _ = self.page_check_now(&cfg.server);
        }
    }

    /// Share this device's person's upcoming reminders with each of this
    /// device's confirmed destinations, only when they changed. Exactly a
    /// due time per reminder, plus the title where the person chose
    /// titles for that destination (D-214).
    ///
    /// Consent lives on this device (review SY-2): only destinations this
    /// device added are sent anything, titles only where the person ticked
    /// "include titles" here, and only while the extra is on here. The
    /// server's list is used only to learn which of those are confirmed
    /// (it can withhold, never add or widen).
    pub(crate) fn upload_reminders(&mut self) -> Result<usize, ApiError> {
        let store = &self.store;
        let c = self.sync.as_mut().ok_or_else(unavailable)?;
        let dests = c.destinations(store)?;
        // A destination the server no longer lists was removed (here, on
        // another device, or by switching its extra off): forget it, so a
        // server cannot bring it back later.
        for k in self.store.sync_keys(CONSENT_DEST)? {
            let id = &k[CONSENT_DEST.len()..];
            if !dests.iter().any(|d| d.id == id) {
                self.store.sync_remove(&k)?;
                self.store.sync_remove(&format!("{UPLOADED}{id}"))?;
            }
        }
        let now = self.now_ms();
        let plan = self.reminder_plan(Some(HORIZON_DAYS))?;
        let mut sent = 0;
        for d in dests.iter().filter(|d| d.verified) {
            let Some(consent) = self.kv::<DestConsent>(&format!("{CONSENT_DEST}{}", d.id)) else {
                continue;
            };
            let on_here = extra_of_channel(&consent.channel).is_some_and(|e| {
                self.store
                    .sync_get(&format!("{CONSENT_EXTRA}{e}"))
                    .ok()
                    .flatten()
                    .is_some()
            });
            if consent.channel != d.channel || !on_here {
                continue;
            }
            let schedule = ReminderSchedule {
                reminders: plan
                    .iter()
                    .filter(|r| r.at_ms > now as i64)
                    .take(300)
                    .map(|r| SharedReminder {
                        due_ms: r.at_ms as u64,
                        title: consent.include_title.then(|| r.title.clone()),
                    })
                    .collect(),
            };
            let body =
                serde_json::to_string(&schedule).map_err(|e| ApiError::internal(e.to_string()))?;
            let hash = housewright_crypto::encoding::hex(&housewright_crypto::primitives::sha256(
                body.as_bytes(),
            ));
            let key = format!("{UPLOADED}{}", d.id);
            if self.store.sync_get(&key)?.as_deref() == Some(hash.as_str()) {
                continue;
            }
            let store = &self.store;
            let c = self.sync.as_mut().ok_or_else(unavailable)?;
            c.put_reminders(store, &d.id, &schedule)?;
            self.store.sync_set(&key, &hash)?;
            sent += 1;
        }
        Ok(sent)
    }

    fn hosting_status(&mut self) -> Result<HostingStatusOut, ApiError> {
        let available = self.sync.is_some();
        let cfg = SyncClient::config(&self.store)?;
        let hosted = available && cfg.is_some() && self.is_hosted();
        let session: Option<Session> = self.kv(SESSION);
        let pending = self.store.sync_get(PENDING)?.is_some();
        let mut error = None;
        let account = match (&session, self.sync.as_mut()) {
            (Some(s), Some(c)) => match c.account(&s.server, &s.session) {
                Ok(a) => Some(a),
                Err(e) => {
                    if e.code() == "signed_out" {
                        let _ = self.store.sync_remove(SESSION);
                    }
                    error = Some(e.plain());
                    None
                }
            },
            _ => None,
        };
        let plan = if hosted {
            match self.refresh_plan() {
                Ok(p) => Some(p),
                Err(_) => self.kv::<CachedPlan>(PLAN).map(|c| c.plan),
            }
        } else {
            account.as_ref().map(|a| a.plan.clone())
        };
        let now = self.now_ms();
        let session: Option<Session> = self.kv(SESSION);
        Ok(HostingStatusOut {
            available,
            hosted,
            server: if hosted {
                cfg.map(|c| c.server)
            } else {
                session.as_ref().map(|s| s.server.clone())
            },
            signed_in: session.is_some(),
            email: session.map(|s| s.email),
            signin_pending: pending,
            banner: plan.as_ref().and_then(|p| banner(p, now)),
            account,
            plan,
            page_check: if hosted {
                self.kv::<CachedPage>(PAGE).map(|c| c.check)
            } else {
                None
            },
            error,
        })
    }

    /// The plan as last seen, for the banner on Today (no network).
    pub(crate) fn hosting_banner(&self) -> Option<String> {
        let c: CachedPlan = self.kv(PLAN)?;
        banner(&c.plan, self.now_ms())
    }

    fn extras_status(&mut self) -> Result<ExtrasOut, ApiError> {
        let owner = self.me()?.role == Role::Owner;
        let hosted = self.sync.is_some() && SyncClient::is_set_up(&self.store)? && self.is_hosted();
        if !hosted {
            return Ok(ExtrasOut {
                hosted,
                owner,
                on: vec![],
                disclosure_version: EXTRAS_DISCLOSURE_VERSION,
                disclosures: DISCLOSURES,
                destinations: vec![],
                usage: None,
                state: None,
                paid: false,
                push_key: None,
            });
        }
        let plan = self.refresh_plan()?;
        let store = &self.store;
        let c = self.sync.as_mut().ok_or_else(unavailable)?;
        let destinations = c.destinations(store)?;
        let cfg = SyncClient::config(store)?.ok_or_else(not_hosted)?;
        let push_key = c
            .health(store, &cfg.server)
            .ok()
            .and_then(|h| h.hosting)
            .and_then(|h| h.push_key);
        Ok(ExtrasOut {
            hosted,
            owner,
            on: plan.extras.clone(),
            disclosure_version: EXTRAS_DISCLOSURE_VERSION,
            disclosures: DISCLOSURES,
            destinations,
            usage: Some(plan.usage.clone()),
            state: Some(plan.state.clone()),
            paid: matches!(plan.state.as_str(), "active" | "past_due"),
            push_key,
        })
    }

    /// AI label reading (D-211): the one photo, then the same draft the
    /// on-device reader gives, for the person to confirm.
    pub(crate) fn read_label_ai(
        &mut self,
        a: AiLabelArgs,
        bytes: &[u8],
    ) -> Result<LabelReadOut, ApiError> {
        let media = match housewright_media::photo::sniff_image(bytes) {
            Some(m) => m.to_string(),
            None => return Err(ApiError::invalid("use a photo of the label")),
        };
        let media = a.media_type.filter(|m| *m == media).unwrap_or(media);
        if !self.is_hosted() {
            return Err(not_hosted());
        }
        let store = &self.store;
        let c = self.sync.as_mut().ok_or_else(unavailable)?;
        let d: LabelDraft = c.read_label(store, &media, bytes)?;
        let lines: Vec<String> = [
            &d.brand,
            &d.model,
            &d.serial,
            &d.kind,
            &d.manufactured,
            &d.notes,
        ]
        .into_iter()
        .flatten()
        .cloned()
        .collect();
        let r = housewright_core::labels::read_plate(&lines);
        let template = r.template.as_ref().and_then(|t| {
            self.library.get(t).map(|t| TemplateRef {
                id: t.id.clone(),
                name: t.name.clone(),
            })
        });
        let family = self.match_out(
            d.brand.as_deref().unwrap_or(""),
            d.model.as_deref().unwrap_or(""),
            template.as_ref().map(|t| t.id.as_str()),
        );
        Ok(LabelReadOut {
            family,
            lines,
            brand: d.brand,
            model: d.model,
            serial: d.serial,
            model_alternatives: vec![],
            serial_alternatives: vec![],
            template,
            ai_confidence: d.confidence.or(Some("low".into())),
        })
    }

    pub(crate) fn hosting_call(&mut self, cmd: &str, a: Value) -> Result<Value, ApiError> {
        if cmd != "hosting_info" && self.store.meta("household_id")?.is_none() {
            return Err(ApiError {
                code: "not_initialized".into(),
                message: "set up a household first".into(),
            });
        }
        match cmd {
            "hosting_info" => {
                let a: ServerArg = args(a)?;
                let server = a.server.unwrap_or_default();
                let store = &self.store;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                let h = c.health(store, &server)?;
                let srv = housewright_sync::check_server_url(&server)?;
                let mut info = h.hosting.ok_or_else(|| {
                    ApiError::invalid(
                        "That server is a self-hosted Housewright server, not Housewright hosting.",
                    )
                })?;
                // Links the server gives are checked like any it hands over
                // (review H1); a bad one is dropped, not opened.
                info.privacy_url =
                    housewright_sync::hosting::check_open_url(&info.privacy_url, &srv)
                        .unwrap_or_default();
                info.terms_url = housewright_sync::hosting::check_open_url(&info.terms_url, &srv)
                    .unwrap_or_default();
                ok(InfoOut { server: srv, info })
            }
            "hosting_status" => ok(self.hosting_status()?),
            "hosting_banner" => {
                let c: Option<CachedPlan> = self.kv(PLAN);
                ok(serde_json::json!({
                    "banner": self.hosting_banner(),
                    "extras": c.map(|c| c.plan.extras).unwrap_or_default(),
                }))
            }
            "hosting_signin_start" => {
                let a: SigninArgs = args(a)?;
                let server = housewright_sync::check_server_url(&a.server)?;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                let s = c.signin_start(&server, a.email.trim())?;
                self.put_kv(
                    PENDING,
                    &Pending {
                        server,
                        email: a.email.trim().to_lowercase(),
                        signin: s.signin.clone(),
                        poll_secret: s.poll_secret.clone(),
                    },
                )?;
                ok(serde_json::json!({
                    "match_number": s.match_number,
                    "expires_ms": s.expires_ms,
                }))
            }
            "hosting_signin_poll" => {
                let a: PollArgs = args(a)?;
                let p: Pending = self.kv(PENDING).ok_or_else(signed_out)?;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                let st = c.signin_poll(&p.server, &p.signin, &p.poll_secret, a.code.as_deref())?;
                match (st.state.as_str(), st.session) {
                    ("done", Some(session)) => {
                        self.put_kv(
                            SESSION,
                            &Session {
                                server: p.server,
                                session,
                                email: p.email,
                            },
                        )?;
                        self.store.sync_remove(PENDING)?;
                    }
                    ("expired", _) => {
                        self.store.sync_remove(PENDING)?;
                    }
                    _ => {}
                }
                ok(serde_json::json!({ "state": st.state }))
            }
            "hosting_start" => {
                let a: StartArgs = args(a)?;
                if self.me()?.role != Role::Owner {
                    return Err(ApiError::invalid(
                        "Only the household's owner can set up hosting.",
                    ));
                }
                let s = self.session()?;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                let claim = c.household_claim(&s.server, &s.session)?;
                let key = c.setup(
                    &mut self.store,
                    &s.server,
                    a.device_name.trim(),
                    Some(&claim),
                )?;
                let _ = self.store.sync_set(&format!("{HOSTED}{}", s.server), "1");
                self.sync_quietly();
                ok(serde_json::json!({
                    "recovery_key": key.to_string(),
                    "status": self.sync_status()?,
                }))
            }
            "hosting_checkout" => {
                let a: PlanArgs = args(a)?;
                let s = self.session()?;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                ok(UrlOut {
                    url: c.checkout(&s.server, &s.session, &a.plan)?,
                })
            }
            "hosting_blocks" => {
                let a: BlocksArgs = args(a)?;
                let s = self.session()?;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                c.set_blocks(&s.server, &s.session, a.blocks)?;
                ok(self.hosting_status()?)
            }
            "hosting_portal" => {
                let s = self.session()?;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                ok(UrlOut {
                    url: c.billing_portal(&s.server, &s.session)?,
                })
            }
            "hosting_cancel" => {
                let s = self.session()?;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                c.cancel_plan(&s.server, &s.session)?;
                ok(self.hosting_status()?)
            }
            "hosting_resume" => {
                let s = self.session()?;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                c.resume_plan(&s.server, &s.session)?;
                ok(self.hosting_status()?)
            }
            "hosting_download" => {
                let store = &self.store;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                let t = c.archive_ticket(store)?;
                ok(UrlOut { url: t.url })
            }
            "hosting_delete_account" => {
                let a: EmailArgs = args(a)?;
                let s = self.session()?;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                c.delete_account(&s.server, &s.session, &a.email)?;
                // The server copy is gone: this device stops syncing with
                // it and keeps everything it has.
                if SyncClient::config(&self.store)?.is_some_and(|cfg| cfg.server == s.server) {
                    let store = &self.store;
                    let c = self.sync.as_mut().ok_or_else(unavailable)?;
                    c.forget(store)?;
                } else {
                    self.store.sync_remove(SESSION)?;
                    self.store.sync_remove(PLAN)?;
                }
                ok(self.hosting_status()?)
            }
            "hosting_signout" => {
                if let Ok(s) = self.session()
                    && let Some(c) = self.sync.as_mut()
                {
                    let _ = c.signout(&s.server, &s.session);
                }
                self.store.sync_remove(SESSION)?;
                self.store.sync_remove(PENDING)?;
                ok(self.hosting_status()?)
            }
            "hosting_page_check" => {
                let a: ServerArg = args(a)?;
                let server = match a.server {
                    Some(s) => s,
                    None => SyncClient::config(&self.store)?
                        .map(|c| c.server)
                        .ok_or_else(not_hosted)?,
                };
                ok(self.page_check_now(&server)?)
            }
            "hosting_page_trust_again" => {
                // "Trust this server's page again" (review pass 2, P6; pass
                // 3, Q4): only for a genuine release older than one seen
                // from this server, never below this app's own release, and
                // only down to the release being served (not "anything").
                let a: ServerArg = args(a)?;
                let server = match a.server {
                    Some(s) => s,
                    None => SyncClient::config(&self.store)?
                        .map(|c| c.server)
                        .ok_or_else(not_hosted)?,
                };
                let server = housewright_sync::check_server_url(&server)?;
                let current = self.page_check_now(&server)?;
                let min = trust_again_min(&current)?;
                self.store
                    .sync_set(&format!("{PAGE_MIN}{server}"), &min.to_string())?;
                ok(self.page_check_now(&server)?)
            }
            "extras_status" => ok(self.extras_status()?),
            "extras_set" => {
                let a: ExtraArgs = args(a)?;
                if !self.is_hosted() {
                    return Err(not_hosted());
                }
                if !DISCLOSURES.iter().any(|d| d.extra == a.extra) {
                    return Err(ApiError::invalid("unknown extra"));
                }
                let store = &self.store;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                if a.on {
                    if a.disclosure != EXTRAS_DISCLOSURE_VERSION {
                        return Err(ApiError::invalid("show the extra's description first"));
                    }
                    c.extra_on(store, &a.extra, a.disclosure)?;
                    self.store
                        .sync_set(&format!("{CONSENT_EXTRA}{}", a.extra), "1")?;
                } else {
                    c.extra_off(store, &a.extra)?;
                    self.forget_extra_consent(&a.extra)?;
                }
                ok(self.extras_status()?)
            }
            "extras_add_destination" => {
                let a: DestArgs = args(a)?;
                let store = &self.store;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                let consent = DestConsent {
                    channel: a.channel.clone(),
                    include_title: a.include_title,
                };
                let out = c.add_destination(
                    store,
                    &NewDestination {
                        channel: a.channel,
                        address: a.address,
                        push: a.push,
                        include_title: a.include_title,
                    },
                )?;
                // What the person chose, kept here (review SY-2). Adding a
                // destination is agreeing to its extra on this device.
                if let Some(extra) = extra_of_channel(&consent.channel) {
                    self.put_kv(&format!("{CONSENT_DEST}{}", out.id), &consent)?;
                    self.store
                        .sync_set(&format!("{CONSENT_EXTRA}{extra}"), "1")?;
                }
                if !out.needs_code {
                    let _ = self.upload_reminders();
                }
                ok(out)
            }
            "extras_verify" => {
                let a: VerifyArgs = args(a)?;
                let store = &self.store;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                c.verify_destination(store, &a.id, &a.code)?;
                let _ = self.upload_reminders();
                ok(self.extras_status()?)
            }
            "extras_remove" => {
                let a: IdArgs = args(a)?;
                let store = &self.store;
                let c = self.sync.as_mut().ok_or_else(unavailable)?;
                c.remove_destination(store, &a.id)?;
                self.store.sync_remove(&format!("{UPLOADED}{}", a.id))?;
                self.store.sync_remove(&format!("{CONSENT_DEST}{}", a.id))?;
                ok(self.extras_status()?)
            }
            "extras_upload_reminders" => ok(self.upload_reminders()?),
            other => Err(ApiError::invalid(format!("unknown command '{other}'"))),
        }
    }
}

/// The new minimum for "trust this server's page again" (review pass 3,
/// Q4): the served release, which must be genuine, older than one seen,
/// and never older than this app's own release.
pub(crate) fn trust_again_min(c: &PageCheck) -> Result<u64, ApiError> {
    if !c.rolled_back {
        return Err(ApiError::invalid(
            "There is nothing to trust again: this server's tenant page is not an older release.",
        ));
    }
    if c.served_release < housewright_crypto::page::PAGE_RELEASE {
        return Err(ApiError::invalid(
            "This server's tenant page is older than the one this app was built with. A restore never needs that, so it cannot be trusted again.",
        ));
    }
    Ok(c.served_release)
}

fn page_warning(c: &PageCheck) -> String {
    if c.rolled_back {
        return "The tenant page on this server is a genuine release, but older than one this device has already seen from it. New report and job links are paused; links you already gave out keep working. If the server was restored or its releases were renumbered on purpose, choose \"Trust this server's page again\" in Settings, Sync.".into();
    }
    format!(
        "The tenant page on Housewright hosting does not match the published, checked release ({} differ{}). New report and job links are paused until it does; links you already gave out keep working, but tell tenants to contact you another way if anything looks odd. Please tell us at the support address.",
        if c.differing.is_empty() {
            "its files".to_string()
        } else {
            c.differing.join(", ")
        },
        if c.differing.len() == 1 { "s" } else { "" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banners_are_calm_and_only_when_needed() {
        let mut p = PlanView {
            state: "active".into(),
            period: None,
            trial_ends_ms: None,
            ends_ms: None,
            read_only_since_ms: None,
            delete_at_ms: None,
            used_bytes: 0,
            quota_bytes: 0,
            blocks: 0,
            usage: Default::default(),
            extras: vec![],
        };
        assert!(banner(&p, 0).is_none());
        p.state = "trial".into();
        p.trial_ends_ms = Some(10 * DAY_MS);
        assert!(banner(&p, 0).is_none(), "no nagging early in the trial");
        assert!(
            banner(&p, 8 * DAY_MS)
                .unwrap()
                .contains("Nothing is charged")
        );
        p.state = "read_only".into();
        p.delete_at_ms = Some(1_800_000_000_000);
        let b = banner(&p, 0).unwrap();
        assert!(b.contains("Everything is still on this device"));
        assert!(!b.to_lowercase().contains("overdue") && !b.contains('!'));
    }

    #[test]
    fn trusting_a_page_again_never_goes_below_the_apps_own_release() {
        use housewright_crypto::page::PAGE_RELEASE;
        let mut c = PageCheck {
            matches: false,
            how: "older_than_seen".into(),
            served_digest: String::new(),
            app_digest: String::new(),
            differing: vec![],
            release: 0,
            rolled_back: true,
            served_release: PAGE_RELEASE,
            seen_release: PAGE_RELEASE + 3,
        };
        assert_eq!(trust_again_min(&c).unwrap(), PAGE_RELEASE);
        c.served_release = PAGE_RELEASE + 1;
        assert_eq!(
            trust_again_min(&c).unwrap(),
            PAGE_RELEASE + 1,
            "only down to what is served"
        );
        c.served_release = PAGE_RELEASE - 1;
        assert!(
            trust_again_min(&c).is_err(),
            "never below the app's own release"
        );
        c.served_release = 0;
        assert!(trust_again_min(&c).is_err(), "not a genuine release");
        c.served_release = PAGE_RELEASE;
        c.rolled_back = false;
        assert!(trust_again_min(&c).is_err(), "nothing to trust again");
    }

    #[test]
    fn every_extra_has_a_disclosure() {
        for e in [
            "email_reminders",
            "push_reminders",
            "text_reminders",
            "ai_labels",
        ] {
            let d = DISCLOSURES.iter().find(|d| d.extra == e).unwrap();
            assert!(!d.shared.is_empty() && !d.not_shared.is_empty() && !d.off.is_empty());
        }
    }
}
