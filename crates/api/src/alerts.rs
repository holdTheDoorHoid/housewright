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
    ) -> Result<Vec<ReminderOut>, ApiError> {
        if !me.kind.is_person() {
            return Ok(vec![]);
        }
        let now = self.store.now();
        let p = self.first_property()?;
        let tz = TimeZone::get(&p.time_zone)?;
        let today = self.today_in(&p.time_zone)?;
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
        out.extend(self.recall_pushes(&mine, prefs, &tz, today, now)?);
        // The weekly digest (P5): this person's tasks whose own reminders
        // have run out. Tapping it opens Today.
        let statuses: Vec<_> = self
            .store
            .ranked_tasks(me.id, now, false)?
            .into_iter()
            .filter(|(t, _)| t.owner == me.id)
            .map(|(_, s)| s)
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
                    .map(|(t, _)| match names.members.get(&t.owner) {
                        Some(who) => format!("{} ({who})", t.title),
                        None => t.title.clone(),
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
