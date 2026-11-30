//! Phase 9 commands: warranties and dated notices in the reminder plan.
//! Product recall checks are in `recalls.rs`.

use std::collections::{BTreeMap, BTreeSet};

use housewright_core::alerts::{self as notices, NoticeTarget};
use housewright_core::ids::*;
use housewright_core::model::*;
use housewright_core::reminders::{self, ReminderKind, ReminderPrefs};
use housewright_core::warranty::{self, WarrantyState};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::*;

/// A warranty as typed on a thing's edit form.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct WarrantyIn {
    /// Remove the warranty.
    #[serde(default)]
    pub remove: bool,
    /// Its length in months ("5 years" = 60), counted from the earlier of
    /// install and purchase.
    #[serde(default)]
    pub months: Option<u32>,
    /// Or the end date itself.
    #[serde(default)]
    pub ends: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub register_url: Option<String>,
    #[serde(default)]
    pub transferable: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
pub struct WarrantyOut {
    pub ends: Date,
    pub months: Option<u32>,
    pub state: WarrantyState,
    pub days_left: i64,
    pub provider: Option<String>,
    pub transferable: bool,
    pub register_url: Option<String>,
    /// Whether a reference is stored (it may be sensitive; not sent).
    pub has_reference: bool,
}

pub(crate) fn warranty_out(i: &Item, today: Date) -> Option<WarrantyOut> {
    let w = i.warranty.as_ref()?;
    let ends = warranty::end(i).unwrap_or(w.expires);
    Some(WarrantyOut {
        ends,
        months: w.months,
        state: warranty::state(ends, today),
        days_left: warranty::days_left(ends, today),
        provider: w.provider.clone(),
        transferable: w.transferable,
        register_url: w.register_url.clone(),
        has_reference: w.reference.is_some(),
    })
}

#[derive(Serialize)]
pub struct WarrantyRow {
    pub item_id: String,
    pub name: String,
    pub room_name: Option<String>,
    #[serde(flatten)]
    pub warranty: WarrantyOut,
}

#[derive(Serialize)]
pub struct WarrantiesOut {
    pub today: Date,
    pub ending_soon: Vec<WarrantyRow>,
    pub active: Vec<WarrantyRow>,
    pub ended: Vec<WarrantyRow>,
    /// Things with no warranty recorded.
    pub without: usize,
}

impl Api {
    pub(crate) fn alerts_call(&mut self, cmd: &str, a: Value) -> Option<Result<Value, ApiError>> {
        Some(match cmd {
            "warranties" => self.warranties().and_then(ok),
            "insurance" => self.insurance_summary().and_then(ok),
            _ => return self.recall_call(cmd, a),
        })
    }

    pub(crate) fn room_names(&self) -> Result<BTreeMap<RoomId, String>, ApiError> {
        Ok(self
            .store
            .list::<Room>()?
            .into_iter()
            .map(|r| (r.id, r.name))
            .collect())
    }

    fn warranties(&self) -> Result<WarrantiesOut, ApiError> {
        let rooms = self.room_names()?;
        let see = self.me()?.role.can_see_sensitive();
        let p = self.first_property()?;
        let today = self.today_in(&p.time_zone)?;
        let mut out = WarrantiesOut {
            today,
            ending_soon: vec![],
            active: vec![],
            ended: vec![],
            without: 0,
        };
        let scope = self.scope()?;
        for i in self.store.list::<Item>()? {
            if (i.sensitivity == Sensitivity::Sensitive && !see)
                || !Self::in_scope(scope, i.property)
            {
                continue;
            }
            let Some(w) = warranty_out(&i, self.item_today(&i)?) else {
                out.without += 1;
                continue;
            };
            let row = WarrantyRow {
                item_id: i.id.to_string(),
                name: i.name.clone(),
                room_name: i.room.and_then(|r| rooms.get(&r).cloned()),
                warranty: w,
            };
            match row.warranty.state {
                WarrantyState::EndingSoon => out.ending_soon.push(row),
                WarrantyState::Active => out.active.push(row),
                WarrantyState::Ended => out.ended.push(row),
            }
        }
        out.ending_soon.sort_by_key(|r| r.warranty.ends);
        out.active.sort_by_key(|r| r.warranty.ends);
        out.ended
            .sort_by_key(|r| std::cmp::Reverse(r.warranty.ends));
        Ok(out)
    }

    /// Warranty and contractor notices for this person (P5: placed in their
    /// maintenance window, never in quiet hours). A thing's warranty notice
    /// goes to whoever looks after its switched-on tasks (P8), or to the
    /// household's owners when nobody does; contractor notices go to the
    /// owners.
    pub(crate) fn notice_plan(
        &self,
        me: &Member,
        prefs: &ReminderPrefs,
        horizon_days: Option<i64>,
        now: jiff::Timestamp,
        for_: crate::PlanFor,
    ) -> Result<Vec<ReminderOut>, ApiError> {
        if !me.kind.is_person() {
            return Ok(vec![]);
        }
        let channel = for_ == crate::PlanFor::Channel;
        let p = self.first_property()?;
        let tz = TimeZone::get(&p.time_zone)?;
        let today = housewright_core::schedule::civil_date(now, &tz);
        let horizon = add_days(
            today,
            horizon_days.unwrap_or(reminders::DEFAULT_HORIZON_DAYS),
        );
        let tasks: Vec<Task> = self.store.list()?;
        let owner = me.role == Role::Owner;
        let mine: Vec<Item> = self
            .store
            .list::<Item>()?
            .into_iter()
            .filter(|i| {
                let keepers: BTreeSet<MemberId> = tasks
                    .iter()
                    .filter(|t| t.item == Some(i.id) && t.active)
                    .map(|t| t.owner)
                    .collect();
                if keepers.is_empty() {
                    owner
                } else {
                    keepers.contains(&me.id)
                }
            })
            .collect();
        let rooms = self.room_names()?;
        let mut all = notices::warranty_notices(
            &mine,
            &|i: &Item| i.room.and_then(|r| rooms.get(&r).cloned()),
            today,
        );
        if owner {
            let ratings: Vec<ContractorRating> = self.store.list()?;
            all.extend(notices::contractor_notices(
                &self.store.list::<Contractor>()?,
                &|c: &Contractor| {
                    housewright_core::contractors::opinion(c, &ratings).would_hire_again()
                },
                today,
            ));
        }
        let mut out = Vec::new();
        for n in all {
            if n.date > horizon {
                continue;
            }
            let Some(at) = reminders::place(n.date, prefs, &tz) else {
                continue;
            };
            if at <= now {
                continue;
            }
            out.push(ReminderOut {
                task_id: n.key,
                kind: ReminderKind::Notice,
                at_ms: at.as_millisecond(),
                title: n.title,
                body: n.body,
                open: Some(match n.target {
                    NoticeTarget::Item(i) => format!("item/{i}"),
                    NoticeTarget::Contractor(c) => format!("contractor/{c}"),
                }),
                buttons: None,
            });
        }
        // Product recalls that name this person's things exactly (D-153).
        // Each device tells these once by itself, so not to a channel.
        if !channel {
            out.extend(self.recall_pushes(&mine, prefs, &tz, today, now)?);
        }
        // A new problem report or job update (D-327), to the people who
        // read them: owners and members. Also told once per device.
        if me.role.can_edit_plan() && !channel {
            out.extend(self.report_alerts(prefs, &tz, now)?);
        }
        // The weekly digest (P5): this person's tasks whose own reminders
        // have run out. Tapping it opens Today.
        let private = self.private_tasks()?;
        let statuses: Vec<_> = self
            .store
            .ranked_tasks(me.id, now, false)?
            .into_iter()
            .filter(|(t, _)| t.owner == me.id)
            .map(|(_, mut s)| {
                if channel && private.contains(&s.task) {
                    s.title = crate::notify::PRIVATE_JOB.into();
                }
                s
            })
            .collect();
        for d in reminders::plan_digest(&reminders::PlanInput {
            statuses: &statuses,
            texts: &[],
            prefs,
            now,
            tz: &tz,
            horizon_days: horizon_days.unwrap_or(reminders::DEFAULT_HORIZON_DAYS),
        }) {
            out.push(ReminderOut {
                task_id: format!("digest:{}", d.date),
                kind: ReminderKind::Notice,
                at_ms: d.at.as_millisecond(),
                title: d.title,
                body: d.body,
                open: Some("today".into()),
                buttons: None,
            });
        }
        // A helper (D-314) also hears, once a week, about other people's
        // tasks that have gone past their own reminders: who has which, so
        // a call can help. Never the tasks' details beyond their titles.
        if me.helper {
            let others: Vec<(Task, _)> = self
                .store
                .ranked_tasks(me.id, now, false)?
                .into_iter()
                .filter(|(t, _)| t.owner != me.id && t.active)
                .collect();
            let statuses: Vec<_> = others.iter().map(|(_, s)| s.clone()).collect();
            let names = self.names()?;
            let place = self.first_property()?.name;
            for d in reminders::plan_digest(&reminders::PlanInput {
                statuses: &statuses,
                texts: &[],
                prefs,
                now,
                tz: &tz,
                horizon_days: horizon_days.unwrap_or(reminders::DEFAULT_HORIZON_DAYS),
            }) {
                let named: Vec<String> = d
                    .waiting
                    .iter()
                    .filter_map(|id| others.iter().find(|(t, _)| t.id == *id))
                    .map(|(t, _)| {
                        let title = if channel && private.contains(&t.id) {
                            crate::notify::PRIVATE_JOB.to_string()
                        } else {
                            t.title.clone()
                        };
                        match names.members.get(&t.owner) {
                            Some(who) => format!("{title} ({who})"),
                            None => title,
                        }
                    })
                    .collect();
                let shown = named
                    .iter()
                    .take(reminders::DIGEST_NAMES)
                    .cloned()
                    .collect::<Vec<_>>();
                let rest = named.len().saturating_sub(shown.len());
                let list = match rest {
                    0 => shown.join(", "),
                    1 => format!("{}, and one more", shown.join(", ")),
                    n => format!("{}, and {n} more", shown.join(", ")),
                };
                out.push(ReminderOut {
                    task_id: format!("helper-digest:{}", d.date),
                    kind: ReminderKind::Notice,
                    at_ms: d.at.as_millisecond(),
                    title: format!("Still waiting at {place}"),
                    body: format!("Past their reminders: {list}. A call or a hand might help."),
                    open: Some("today".into()),
                    buttons: None,
                });
            }
        }
        Ok(out)
    }
}

/// Device-local: when this device told of each new report (report id to
/// milliseconds), so each is told once (D-327).
const REPORT_ALERTS: &str = "report_alerts";
/// Only reports that came in this recently are told: a phone that joins, or
/// syncs after a long time away, does not ring for old ones.
const REPORT_ALERT_RECENT_HOURS: i64 = 48;
/// More new reports than this at once are told in one notice.
const REPORT_ALERT_SINGLE: usize = 3;
/// How long after it is planned a "now" notice fires, so the phone's
/// scheduler has it before its moment.
const REPORT_ALERT_LEAD_MS: i64 = 10_000;

impl Api {
    /// A notice for each new problem report or job update (D-327): planned
    /// once per device, at once (outside quiet hours, unless the sender
    /// said it is an emergency), while the report is still "New" (opening
    /// it on any device ends it). Nothing the sender wrote is in it
    /// (D-181): only the household's own names for the unit, the property
    /// or the contractor.
    pub(crate) fn report_alerts(
        &self,
        prefs: &ReminderPrefs,
        tz: &TimeZone,
        now: jiff::Timestamp,
    ) -> Result<Vec<ReminderOut>, ApiError> {
        use housewright_core::landlord::{LinkKind, LinkReport, ReportStatus, ShareLink, Urgency};
        let recent = now
            .checked_sub(jiff::SignedDuration::from_hours(REPORT_ALERT_RECENT_HOURS))
            .unwrap_or(now);
        let mut fresh: Vec<LinkReport> = self
            .store
            .list::<LinkReport>()?
            .into_iter()
            .filter(|r| r.status == ReportStatus::New && r.received_at >= recent)
            .collect();
        let mut told: BTreeMap<String, i64> = self
            .store
            .meta(REPORT_ALERTS)?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        // Forget reports that are no longer new or recent.
        let before = told.len();
        told.retain(|id, _| fresh.iter().any(|r| r.id.to_string() == *id));
        let mut changed = told.len() != before;
        if fresh.is_empty() {
            if changed {
                self.store.set_meta(REPORT_ALERTS, "{}")?;
            }
            return Ok(vec![]);
        }
        fresh.sort_by_key(|r| r.received_at);
        let now_ms = now.as_millisecond();
        let untold: Vec<&LinkReport> = fresh
            .iter()
            .filter(|r| !told.contains_key(&r.id.to_string()))
            .collect();
        if !untold.is_empty() {
            let urgent = untold.iter().any(|r| r.urgency == Urgency::Emergency);
            let at = reminders::as_soon_as_allowed(now, prefs, tz, urgent).as_millisecond()
                + REPORT_ALERT_LEAD_MS;
            for r in untold {
                told.insert(r.id.to_string(), at);
            }
            changed = true;
        }
        if changed {
            self.store.set_meta(
                REPORT_ALERTS,
                &serde_json::to_string(&told).unwrap_or_default(),
            )?;
        }
        // Reports told together are one notice.
        let mut groups: BTreeMap<i64, Vec<&LinkReport>> = BTreeMap::new();
        for r in &fresh {
            if let Some(at) = told.get(&r.id.to_string())
                && *at > now_ms
            {
                groups.entry(*at).or_default().push(r);
            }
        }
        if groups.is_empty() {
            return Ok(vec![]);
        }
        let links: BTreeMap<ShareLinkId, ShareLink> = self
            .store
            .list::<ShareLink>()?
            .into_iter()
            .map(|l| (l.id, l))
            .collect();
        let props: BTreeMap<PropertyId, Property> = self
            .store
            .list::<Property>()?
            .into_iter()
            .map(|p| (p.id, p))
            .collect();
        let several = props.len() > 1;
        let mut out = Vec::new();
        for (at, list) in groups {
            if list.len() > REPORT_ALERT_SINGLE {
                let urgent = list.iter().any(|r| r.urgency == Urgency::Emergency);
                out.push(ReminderOut {
                    task_id: format!("reports:{at}"),
                    kind: ReminderKind::Notice,
                    at_ms: at,
                    title: format!("{} new problem reports", list.len()),
                    body: if urgent {
                        "One says it is an emergency. Tap to read them.".into()
                    } else {
                        "Tap to read them.".into()
                    },
                    open: Some("reports".into()),
                    buttons: None,
                });
                continue;
            }
            for r in list {
                let p = props.get(&r.property);
                let place = r
                    .unit
                    .as_deref()
                    .and_then(|u| p.and_then(|p| p.unit(u)))
                    .map(|u| match p {
                        Some(p) if several => format!("{}, {}", u.name, p.name),
                        _ => u.name.clone(),
                    })
                    .or_else(|| p.map(|p| p.name.clone()));
                let (title, body) = match r.kind {
                    LinkKind::Report => (
                        match place {
                            Some(pl) => format!("New report from {pl}"),
                            None => "New problem report".to_string(),
                        },
                        if r.urgency == Urgency::Emergency {
                            "They said it is an emergency. Tap to read it.".to_string()
                        } else {
                            "Tap to read it.".to_string()
                        },
                    ),
                    LinkKind::Job => {
                        let who = links
                            .get(&r.link)
                            .and_then(|l| l.contractor)
                            .and_then(|c| {
                                self.store.get::<Contractor>(&c.to_string()).ok().flatten()
                            })
                            .map(|c| match &c.company {
                                Some(co) if !co.trim().is_empty() => co.clone(),
                                _ => c.name,
                            })
                            .unwrap_or_else(|| "a contractor".to_string());
                        (
                            if r.done {
                                format!("Job done, says {who}")
                            } else {
                                format!("Job update from {who}")
                            },
                            "Tap to read it and confirm.".to_string(),
                        )
                    }
                };
                out.push(ReminderOut {
                    task_id: format!("report:{}", r.id),
                    kind: ReminderKind::Notice,
                    at_ms: at,
                    title: crate::recalls::cut(&title, 80),
                    body,
                    open: Some(format!("report/{}", r.id)),
                    buttons: None,
                });
            }
        }
        Ok(out)
    }
}
