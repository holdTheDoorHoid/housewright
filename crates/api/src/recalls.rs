//! Product recall checks (D-27, D-141, D-153, D-154, D-158).
//!
//! Nothing about the household is ever sent anywhere. A device whose
//! household syncs reads its sync server's recall feed (`recall_check`;
//! the request carries a cursor only); otherwise, or when the feed is off
//! or stale, the device downloads the public CPSC list by date range (the
//! front end fetches `recalls().next` and hands each answer to
//! `recall_import`; on Android a background check does the same here,
//! `recall_check_background`). Matching happens here, and the owner's
//! tiers decide what reaches the household:
//! - the recall names the thing's model (or its series): one notification,
//!   once, in the person's maintenance window, and a card;
//! - the thing's model is recorded and not named: nothing;
//! - the thing has no model and the recall is about the same brand and
//!   kind of thing: one quiet card per thing, with a prompt to add the
//!   model.

use std::collections::{BTreeMap, BTreeSet};

use housewright_core::ids::*;
use housewright_core::model::*;
use housewright_core::recalls::check::{self, CheckState, DirectReason};
use housewright_core::recalls::{self, MatchLevel, Recall, Tier, Window};
use housewright_core::reminders::{self, ReminderKind, ReminderPrefs};
use housewright_sync::{SyncClient, SyncError};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::*;

const RECALLS_ON: &str = "recalls_on";
/// The last day the direct CPSC download covers.
const RECALLS_SYNCED_TO: &str = "recalls_synced_to";
const RECALLS_CHECKED_AT: &str = "recalls_checked_at";
const RECALLS_ALERTS: &str = "recalls_alerts";
const RECALLS_QUIET: &str = "recalls_quiet";
/// [`CheckState`] as JSON.
const RECALLS_CHECK: &str = "recalls_check";
/// The strong matches as last worked out: `[[item, number], ...]`.
const RECALLS_ALERT_LIST: &str = "recalls_alert_list";
/// When each strong match's one notification is (or was) due:
/// `{"<item>|<number>": at_ms}`.
const RECALLS_PUSHES: &str = "recalls_pushes";
/// At most this many feed pages in one check.
const MAX_FEED_PAGES: usize = 50;

#[derive(Serialize)]
pub struct WindowOut {
    pub start: Date,
    pub end: Date,
    /// The whole request: dates and format only.
    pub url: String,
}

#[derive(Serialize)]
pub struct RecallOut {
    pub number: String,
    pub date: Date,
    pub title: String,
    pub url: String,
    pub hazard: String,
    pub remedy: String,
    pub products: Vec<String>,
}

#[derive(Serialize)]
pub struct RecallMatchOut {
    pub item_id: String,
    pub item_name: String,
    pub room_name: Option<String>,
    pub level: MatchLevel,
    pub tier: Tier,
    pub evidence: Vec<String>,
    pub recall: RecallOut,
    /// Set for a "not mine" answer, to undo it.
    pub dismissal_id: Option<String>,
}

/// The quiet card for one thing with no model recorded (D-153).
#[derive(Serialize)]
pub struct QuietOut {
    pub item_id: String,
    pub item_name: String,
    pub room_name: Option<String>,
    pub make: String,
    pub recalls: Vec<RecallMatchOut>,
}

/// Where this device's recall list comes from.
#[derive(Serialize)]
pub struct SourceOut {
    /// The household syncs, so the server's feed is asked first.
    pub sync: bool,
    pub feed_ok_at: Option<Timestamp>,
    /// When the server last downloaded the list.
    pub server_fetched_at: Option<Timestamp>,
    pub feed_error: Option<String>,
    /// Why this device downloads from the CPSC itself, if it does.
    pub direct_reason: Option<DirectReason>,
    /// An automatic check would download from the CPSC now.
    pub direct_due: bool,
    /// An automatic check would ask the feed now.
    pub feed_due: bool,
}

#[derive(Serialize)]
pub struct RecallsOut {
    pub enabled: bool,
    /// The last day the list on this device covers.
    pub synced_to: Option<Date>,
    pub checked_at: Option<Timestamp>,
    /// How many recalls are kept on this device.
    pub stored: usize,
    /// Strong matches: the recall names the model (or its series).
    pub matches: Vec<RecallMatchOut>,
    /// Things with no model and a same-brand, same-kind recall: one card
    /// each.
    pub quiet: Vec<QuietOut>,
    pub dismissed: Vec<RecallMatchOut>,
    /// What to download from the CPSC (empty when this device need not,
    /// or is up to date today).
    pub next: Vec<WindowOut>,
    /// Wait this long between requests.
    pub pause_ms: u64,
    pub source: SourceOut,
}

#[derive(Deserialize)]
pub struct OnArgs {
    pub on: bool,
}

#[derive(Deserialize)]
pub struct ImportRecallsArgs {
    /// The response body, as downloaded.
    pub json: String,
    pub start: Date,
    pub end: Date,
}

#[derive(Serialize)]
pub struct ImportRecallsOut {
    pub received: usize,
    pub stored: usize,
}

#[derive(Deserialize)]
pub struct DismissArgs {
    pub item_id: String,
    /// One recall number, or several with `numbers` (a quiet card's "none
    /// of these are mine").
    #[serde(default)]
    pub number: Option<String>,
    #[serde(default)]
    pub numbers: Vec<String>,
}

#[derive(Deserialize, Default)]
pub struct CheckArgs {
    /// "Check now": run whatever applies, however recently it ran.
    #[serde(default)]
    pub force: bool,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Deserialize)]
pub struct BackgroundArgs {
    /// Stop starting new downloads after this long (a broadcast receiver
    /// has well under a minute).
    #[serde(default = "default_budget")]
    pub budget_ms: u64,
}

#[cfg(not(target_arch = "wasm32"))]
fn default_budget() -> u64 {
    25_000
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Serialize)]
pub struct BackgroundOut {
    pub ran: bool,
    pub alerts: usize,
    pub quiet: usize,
}

fn now_ms(t: Timestamp) -> u64 {
    t.as_millisecond().max(0) as u64
}

fn ts(ms: Option<u64>) -> Option<Timestamp> {
    ms.and_then(|m| Timestamp::from_millisecond(m as i64).ok())
}

pub(crate) fn cut(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(n).collect();
        t.push('…');
        t
    }
}

impl Api {
    pub(crate) fn recall_call(&mut self, cmd: &str, a: Value) -> Option<Result<Value, ApiError>> {
        Some(match cmd {
            "recalls" => self.recalls().and_then(ok),
            // Cheap, for Android's daily alarm: whether to keep it set.
            "recalls_enabled" => self.recalls_on().and_then(ok),
            "set_recalls" => args(a).and_then(|a: OnArgs| {
                if a.on {
                    self.store.set_meta(RECALLS_ON, "1")?;
                } else {
                    // Off: forget the downloaded list too, so turning it on
                    // again starts fresh and nothing lingers.
                    self.store.set_meta(RECALLS_ON, "0")?;
                    for k in [
                        RECALLS_SYNCED_TO,
                        RECALLS_CHECKED_AT,
                        RECALLS_CHECK,
                        RECALLS_ALERT_LIST,
                        RECALLS_PUSHES,
                    ] {
                        self.store.set_meta(k, "")?;
                    }
                    self.store.set_meta(RECALLS_ALERTS, "0")?;
                    self.store.set_meta(RECALLS_QUIET, "0")?;
                    self.store.recall_cache_clear()?;
                }
                ok(self.recalls()?)
            }),
            "recall_check" => {
                let a: CheckArgs = if a.is_null() {
                    CheckArgs::default()
                } else {
                    match args(a) {
                        Ok(a) => a,
                        Err(e) => return Some(Err(e)),
                    }
                };
                self.recall_check(a.force).and_then(|_| ok(self.recalls()?))
            }
            #[cfg(not(target_arch = "wasm32"))]
            "recall_check_background" => {
                let budget = if a.is_null() {
                    default_budget()
                } else {
                    match args::<BackgroundArgs>(a) {
                        Ok(a) => a.budget_ms,
                        Err(e) => return Some(Err(e)),
                    }
                };
                self.recall_check_background(budget).and_then(ok)
            }
            "recall_import" => args(a).and_then(|a: ImportRecallsArgs| ok(self.recall_import(a)?)),
            "dismiss_recall" => args(a).and_then(|a: DismissArgs| {
                let item: ItemId = parse_id(&a.item_id, "item")?;
                let _: Item = self.store.fetch(&item.to_string())?;
                let mut numbers = a.numbers;
                numbers.extend(a.number);
                if numbers.is_empty() || numbers.len() > 200 {
                    return Err(ApiError::invalid("not a recall number".to_string()));
                }
                let me = self.store.author()?;
                let now = self.store.now();
                let done: BTreeSet<String> = self
                    .store
                    .list::<RecallDismissal>()?
                    .into_iter()
                    .filter(|d| d.item == item)
                    .map(|d| d.recall)
                    .collect();
                for n in numbers {
                    let number = n.trim().to_string();
                    if number.is_empty() || number.len() > 20 {
                        return Err(ApiError::invalid("not a recall number".to_string()));
                    }
                    if done.contains(&number) {
                        continue;
                    }
                    self.store.append(&RecallDismissal {
                        id: RecallDismissalId::new(),
                        item,
                        recall: number,
                        by: me,
                        at: now,
                    })?;
                }
                ok(self.recalls()?)
            }),
            "undismiss_recall" => args(a).and_then(|a: IdArgs| {
                let id: RecallDismissalId = parse_id(&a.id, "answer")?;
                let _: RecallDismissal = self.store.fetch(&id.to_string())?;
                self.store
                    .delete(EntityKind::RecallDismissal, &id.to_string())?;
                ok(self.recalls()?)
            }),
            _ => return None,
        })
    }

    fn recalls_on(&self) -> Result<bool, ApiError> {
        Ok(self.store.meta(RECALLS_ON)?.as_deref() == Some("1"))
    }

    fn meta_date(&self, key: &str) -> Result<Option<Date>, ApiError> {
        Ok(self.store.meta(key)?.and_then(|s| s.parse().ok()))
    }

    fn check_state(&self) -> Result<CheckState, ApiError> {
        Ok(self
            .store
            .meta(RECALLS_CHECK)?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default())
    }

    fn save_check_state(&self, s: &CheckState) -> Result<(), ApiError> {
        self.store.set_meta(
            RECALLS_CHECK,
            &serde_json::to_string(s).map_err(|e| ApiError::internal(e.to_string()))?,
        )?;
        Ok(())
    }

    /// The household syncs on this device, so the feed applies.
    fn recall_sync_on(&self) -> bool {
        self.sync.is_some() && SyncClient::is_set_up(&self.store).unwrap_or(false)
    }

    fn cached_recalls(&self) -> Result<Vec<Recall>, ApiError> {
        Ok(self
            .store
            .recall_cache_all()?
            .into_iter()
            .filter_map(|(_, _, data)| serde_json::from_str(&data).ok())
            .collect())
    }

    fn keep_recalls(&mut self, list: &[Recall]) -> Result<(), ApiError> {
        let rows: Vec<(String, String, String)> = list
            .iter()
            .filter_map(|r| {
                serde_json::to_string(r)
                    .ok()
                    .map(|j| (r.number.clone(), r.date.to_string(), j))
            })
            .collect();
        self.store.recall_cache_put(&rows)?;
        Ok(())
    }

    /// How many strong matches are waiting, as last worked out (cheap, for
    /// Today), and how many things have a quiet card.
    pub(crate) fn recall_alert_count(&self) -> Result<(usize, usize), ApiError> {
        if !self.recalls_on()? {
            return Ok((0, 0));
        }
        let n = |k: &str| -> Result<usize, ApiError> {
            Ok(self
                .store
                .meta(k)?
                .and_then(|s| s.parse().ok())
                .unwrap_or(0))
        };
        Ok((n(RECALLS_ALERTS)?, n(RECALLS_QUIET)?))
    }

    /// Recall alerts (not quiet cards, not dismissed) per property, for
    /// the portfolio (Phase 12).
    pub(crate) fn recall_alerts_by_property(
        &self,
    ) -> Result<BTreeMap<PropertyId, usize>, ApiError> {
        let mut out = BTreeMap::new();
        if !self.recalls_on()? {
            return Ok(out);
        }
        let cached = self.cached_recalls()?;
        let items: Vec<Item> = self.store.list()?;
        let dismissals: Vec<RecallDismissal> = self.store.list()?;
        for m in recalls::matches(&items, &cached, &BTreeSet::new()) {
            let Some(i) = items.iter().find(|i| i.id == m.item) else {
                continue;
            };
            if recalls::tier(i, &m) != Some(Tier::Alert)
                || dismissals
                    .iter()
                    .any(|d| d.item == m.item && d.recall == m.number)
            {
                continue;
            }
            *out.entry(i.property).or_insert(0) += 1;
        }
        Ok(out)
    }

    pub(crate) fn recalls(&self) -> Result<RecallsOut, ApiError> {
        let enabled = self.recalls_on()?;
        let direct_to = self.meta_date(RECALLS_SYNCED_TO)?;
        let checked_at = self
            .store
            .meta(RECALLS_CHECKED_AT)?
            .and_then(|s| s.parse().ok());
        let cs = self.check_state()?;
        let sync = self.recall_sync_on();
        let now = self.store.now();
        let plan = check::plan(now_ms(now), sync, &cs, false);
        let p = self.first_property()?;
        let today = self.today_in(&p.time_zone)?;
        // The feed's own last day, as the server said on its last page.
        let feed_to: Option<Date> = self
            .store
            .meta("recalls_feed_covers_to")?
            .and_then(|s| s.parse().ok());
        let synced_to = direct_to.max(feed_to);
        let from = direct_to.max(feed_to);
        let next = if !enabled || plan.direct_reason.is_none() || from == Some(today) {
            vec![]
        } else {
            recalls::windows(from, today)
                .into_iter()
                .map(|w| WindowOut {
                    start: w.start,
                    end: w.end,
                    url: recalls::cpsc_url(w),
                })
                .collect()
        };
        let cached = if enabled {
            self.cached_recalls()?
        } else {
            vec![]
        };
        let see = self.me()?.role.can_see_sensitive();
        let scope = self.scope()?;
        let items: Vec<Item> = self
            .store
            .list::<Item>()?
            .into_iter()
            .filter(|i| see || i.sensitivity != Sensitivity::Sensitive)
            .filter(|i| Self::in_scope(scope, i.property))
            .collect();
        let dismissals: Vec<RecallDismissal> = self.store.list()?;
        let all = recalls::matches(&items, &cached, &BTreeSet::new());
        let by_number: BTreeMap<&str, &Recall> =
            cached.iter().map(|r| (r.number.as_str(), r)).collect();
        let rooms = self.room_names()?;
        let mut matches = Vec::new();
        let mut quiet: Vec<QuietOut> = Vec::new();
        let mut dismissed = Vec::new();
        let mut alert_list: Vec<(String, String)> = Vec::new();
        for m in all {
            let Some(r) = by_number.get(m.number.as_str()) else {
                continue;
            };
            let Some(i) = items.iter().find(|i| i.id == m.item) else {
                continue;
            };
            let Some(tier) = recalls::tier(i, &m) else {
                continue;
            };
            let d = dismissals
                .iter()
                .find(|d| d.item == m.item && d.recall == m.number);
            let out = RecallMatchOut {
                item_id: i.id.to_string(),
                item_name: i.name.clone(),
                room_name: i.room.and_then(|r| rooms.get(&r).cloned()),
                level: m.level,
                tier,
                evidence: m.evidence,
                recall: RecallOut {
                    number: r.number.clone(),
                    date: r.date,
                    title: r.title.clone(),
                    url: r.url.clone(),
                    hazard: r.hazard.clone(),
                    remedy: r.remedy.clone(),
                    products: r.products.clone(),
                },
                dismissal_id: d.map(|d| d.id.to_string()),
            };
            if d.is_some() {
                dismissed.push(out);
                continue;
            }
            match tier {
                Tier::Alert => {
                    alert_list.push((out.item_id.clone(), out.recall.number.clone()));
                    matches.push(out);
                }
                Tier::Quiet => match quiet.iter_mut().find(|q| q.item_id == out.item_id) {
                    Some(q) => q.recalls.push(out),
                    None => quiet.push(QuietOut {
                        item_id: out.item_id.clone(),
                        item_name: out.item_name.clone(),
                        room_name: out.room_name.clone(),
                        make: i.make.clone().unwrap_or_default().trim().to_string(),
                        recalls: vec![out],
                    }),
                },
            }
        }
        // Remember the counts and the strong matches (device settings,
        // never synced), for Today and for the one notification each.
        if enabled {
            let put = |k: &str, v: String| -> Result<(), ApiError> {
                if self.store.meta(k)?.as_deref() != Some(v.as_str()) {
                    self.store.set_meta(k, &v)?;
                }
                Ok(())
            };
            put(RECALLS_ALERTS, matches.len().to_string())?;
            put(RECALLS_QUIET, quiet.len().to_string())?;
            put(
                RECALLS_ALERT_LIST,
                serde_json::to_string(&alert_list).unwrap_or_default(),
            )?;
        }
        Ok(RecallsOut {
            enabled,
            synced_to,
            checked_at,
            stored: if enabled { cached.len() } else { 0 },
            matches,
            quiet,
            dismissed,
            next,
            pause_ms: recalls::PAUSE_MS,
            source: SourceOut {
                sync,
                feed_ok_at: ts(cs.feed_ok_ms),
                server_fetched_at: ts(cs.feed_fetched_ms),
                feed_error: cs.feed_error.clone(),
                direct_reason: plan.direct_reason,
                direct_due: enabled && plan.direct,
                feed_due: enabled && plan.feed,
            },
        })
    }

    /// Ask the sync server's recall feed, when it applies (D-154).
    pub(crate) fn recall_check(&mut self, force: bool) -> Result<(), ApiError> {
        if !self.recalls_on()? {
            return Err(ApiError::invalid(
                "recall checks are switched off on this device".to_string(),
            ));
        }
        let mut cs = self.check_state()?;
        let now = now_ms(self.store.now());
        let plan = check::plan(now, self.recall_sync_on(), &cs, force);
        if !plan.feed {
            return Ok(());
        }
        cs.feed_tried_ms = Some(now);
        cs.feed_since_ms.get_or_insert(now);
        let mut reset = false;
        let mut got: Vec<Recall> = Vec::new();
        let mut covers_to = None;
        let mut pages = 0;
        let outcome = loop {
            let Some(client) = self.sync.as_mut() else {
                break Ok(());
            };
            match client.recall_feed(&self.store, cs.cursor) {
                Ok(page) => {
                    cs.cursor = page.cursor;
                    cs.feed_fetched_ms = page.fetched_ms.or(cs.feed_fetched_ms);
                    covers_to = page.covers_to.or(covers_to);
                    got.extend(page.recalls);
                    pages += 1;
                    if !page.more || pages >= MAX_FEED_PAGES {
                        break Ok(());
                    }
                }
                Err(SyncError::Server { code, .. }) if code == "recall_cursor_reset" && !reset => {
                    reset = true;
                    cs.cursor = 0;
                }
                Err(e) => break Err(e),
            }
        };
        if !got.is_empty() {
            self.keep_recalls(&got)?;
        }
        match outcome {
            Ok(()) => {
                cs.feed_ok_ms = Some(now);
                cs.feed_off = false;
                cs.feed_error = None;
                if let Some(d) = covers_to {
                    self.store
                        .set_meta("recalls_feed_covers_to", &d.to_string())?;
                }
                self.store
                    .set_meta(RECALLS_CHECKED_AT, &self.store.now().to_string())?;
            }
            Err(SyncError::Server { code, .. }) if code == "no_recall_feed" => {
                cs.feed_off = true;
                cs.feed_error = None;
            }
            Err(e) => cs.feed_error = Some(e.plain()),
        }
        self.save_check_state(&cs)?;
        // Refresh the counts and the strong matches.
        let _ = self.recalls()?;
        Ok(())
    }

    pub(crate) fn recall_import(
        &mut self,
        a: ImportRecallsArgs,
    ) -> Result<ImportRecallsOut, ApiError> {
        if !self.recalls_on()? {
            return Err(ApiError::invalid(
                "recall checks are switched off on this device".to_string(),
            ));
        }
        if a.end < a.start {
            return Err(ApiError::invalid(
                "the dates are the wrong way round".to_string(),
            ));
        }
        let list = recalls::parse_cpsc(&a.json).map_err(ApiError::invalid)?;
        self.keep_recalls(&list)?;
        let w = Window {
            start: a.start,
            end: a.end,
        };
        // Only move forward: an older window never rewinds the mark.
        if self.meta_date(RECALLS_SYNCED_TO)?.is_none_or(|d| w.end > d) {
            self.store.set_meta(RECALLS_SYNCED_TO, &w.end.to_string())?;
        }
        self.store
            .set_meta(RECALLS_CHECKED_AT, &self.store.now().to_string())?;
        let p = self.first_property()?;
        if w.end >= self.today_in(&p.time_zone)? {
            let mut cs = self.check_state()?;
            cs.direct_ms = Some(now_ms(self.store.now()));
            self.save_check_state(&cs)?;
        }
        // Refresh the counts for Today.
        let _ = self.recalls()?;
        Ok(ImportRecallsOut {
            received: list.len(),
            stored: self.store.recall_cache_all()?.len(),
        })
    }

    /// An automatic check with no screen open (Android, about daily): the
    /// feed when it applies, then the CPSC directly when that is due,
    /// within `budget_ms`.
    #[cfg(not(target_arch = "wasm32"))]
    fn recall_check_background(&mut self, budget_ms: u64) -> Result<BackgroundOut, ApiError> {
        if !self.recalls_on()? {
            return Ok(BackgroundOut {
                ran: false,
                alerts: 0,
                quiet: 0,
            });
        }
        let started = std::time::Instant::now();
        self.recall_check(false)?;
        let r = self.recalls()?;
        if r.source.direct_due {
            for (i, w) in r.next.iter().enumerate() {
                if started.elapsed().as_millis() as u64 >= budget_ms {
                    break;
                }
                if i > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(r.pause_ms));
                }
                let Some(c) = self.sync.as_mut() else { break };
                let res = c.get_public(&w.url).map_err(ApiError::internal)?;
                if res.status != 200 {
                    return Err(ApiError::internal(format!(
                        "the recall service answered {}",
                        res.status
                    )));
                }
                let json = String::from_utf8(res.body)
                    .map_err(|_| ApiError::internal("the recall list was not text"))?;
                self.recall_import(ImportRecallsArgs {
                    json,
                    start: w.start,
                    end: w.end,
                })?;
            }
        }
        let (alerts, quiet) = self.recall_alert_count()?;
        Ok(BackgroundOut {
            ran: true,
            alerts,
            quiet,
        })
    }

    /// The one notification for each strong match on this person's things
    /// (D-153): placed in their maintenance window (never in quiet hours)
    /// the first time the match is seen, and planned until that moment
    /// passes; never again for the same recall and thing.
    pub(crate) fn recall_pushes(
        &self,
        mine: &[Item],
        prefs: &ReminderPrefs,
        tz: &TimeZone,
        today: Date,
        now: Timestamp,
    ) -> Result<Vec<ReminderOut>, ApiError> {
        if !self.recalls_on()? {
            return Ok(vec![]);
        }
        let list: Vec<(String, String)> = self
            .store
            .meta(RECALLS_ALERT_LIST)?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if list.is_empty() {
            return Ok(vec![]);
        }
        let mut pushes: BTreeMap<String, i64> = self
            .store
            .meta(RECALLS_PUSHES)?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let wanted: BTreeSet<&str> = list.iter().map(|(_, n)| n.as_str()).collect();
        let details: BTreeMap<String, Recall> = self
            .store
            .recall_cache_all()?
            .into_iter()
            .filter(|(n, _, _)| wanted.contains(n.as_str()))
            .filter_map(|(n, _, d)| serde_json::from_str(&d).ok().map(|r| (n, r)))
            .collect();
        let dismissed: BTreeSet<(String, String)> = self
            .store
            .list::<RecallDismissal>()?
            .into_iter()
            .map(|d| (d.item.to_string(), d.recall))
            .collect();
        let mut changed = false;
        let mut out = Vec::new();
        for (item_id, number) in &list {
            let Some(i) = mine.iter().find(|i| i.id.to_string() == *item_id) else {
                continue;
            };
            if dismissed.contains(&(item_id.clone(), number.clone())) {
                continue;
            }
            let Some(r) = details.get(number) else {
                continue;
            };
            let key = format!("{item_id}|{number}");
            let at = match pushes.get(&key) {
                Some(at) => *at,
                None => {
                    let mut slot = None;
                    for d in 0..14 {
                        let day = add_days(today, d);
                        if let Some(t) = reminders::place(day, prefs, tz)
                            && t > now
                        {
                            slot = Some(t.as_millisecond());
                            break;
                        }
                    }
                    let Some(at) = slot else { continue };
                    pushes.insert(key.clone(), at);
                    changed = true;
                    at
                }
            };
            if at <= now.as_millisecond() {
                // Already shown once.
                continue;
            }
            let private = i.sensitivity == Sensitivity::Sensitive;
            let title = if private {
                "A product recall may apply to something you marked private".to_string()
            } else {
                cut(&format!("Recall: your {}", i.name), 80)
            };
            let mut body = if private {
                "Open Housewright to see which thing and what to do.".to_string()
            } else {
                cut(&r.title, 140)
            };
            if !private {
                if !r.hazard.is_empty() {
                    body.push_str(&format!(" Hazard: {}", cut(&r.hazard, 120)));
                }
                if !r.remedy.is_empty() {
                    body.push_str(&format!(" What to do: {}", cut(&r.remedy, 140)));
                }
                body.push_str(" Tap for the official notice.");
            }
            out.push(ReminderOut {
                task_id: format!("recall:{item_id}:{number}"),
                kind: ReminderKind::Notice,
                at_ms: at,
                title,
                body,
                open: Some(format!("recall/{item_id}")),
                buttons: None,
            });
        }
        if changed {
            self.store.set_meta(
                RECALLS_PUSHES,
                &serde_json::to_string(&pushes).unwrap_or_default(),
            )?;
        }
        Ok(out)
    }
}
