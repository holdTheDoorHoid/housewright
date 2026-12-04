//! The repository layer: household-level operations built on [`Store`]. This
//! is what front ends (the CLI now, the app later) call.

use std::collections::BTreeSet;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::error::{Error, Result};
use crate::ids::*;
use crate::model::*;
use crate::priority::{self, TaskStatus};
use crate::schedule::{self, ReadingInput, ScheduleInput, SnoozeInput};
use crate::store::Store;
use crate::template::Template;

impl Store {
    /// Set up a new household in an empty database, with its first member as
    /// owner. That member becomes this device's author.
    pub fn init_household(
        &mut self,
        name: &str,
        owner_name: &str,
        time_zone: &str,
    ) -> Result<(Household, Member)> {
        if self.meta("household_id")?.is_some() {
            return Err(Error::Invalid(
                "this database already has a household".into(),
            ));
        }
        TimeZone::get(time_zone)
            .map_err(|e| Error::Invalid(format!("time zone '{time_zone}': {e}")))?;
        let owner = Member {
            id: MemberId::new(),
            name: owner_name.to_string(),
            role: Role::Owner,
            kind: MemberKind::Person,
            contact: None,
            reminders: None,
            helper: false,
            can_send: Vec::new(),
        };
        let household = Household {
            id: HouseholdId::new(),
            name: name.to_string(),
            time_zone: time_zone.to_string(),
            currency: None,
            units: None,
            limited_see_opinions: false,
            shopping_days: None,
            intensity: None,
        };
        self.set_author(owner.id)?;
        self.set_meta("household_id", &household.id.to_string())?;
        self.put(&household)?;
        self.put(&owner)?;
        Ok((household, owner))
    }

    /// On a device that joined through sync: take the household that
    /// arrived from the other devices as this database's own, acting as
    /// `member`. Needs an empty database apart from synced operations.
    ///
    /// There should be one household record, but any device can write a
    /// second (review finding CO-1), so this never insists on exactly one:
    /// it takes `prefer` when given (the household the invitation named)
    /// and present, otherwise the household whose record was written
    /// first (in merge order), then the lowest id. The same operations give
    /// the same choice on every device.
    pub fn adopt_household(&mut self, member: MemberId) -> Result<Household> {
        self.adopt_household_preferring(member, None)
    }

    /// [`Store::adopt_household`], preferring the household with id
    /// `prefer` when it has arrived.
    pub fn adopt_household_preferring(
        &mut self,
        member: MemberId,
        prefer: Option<HouseholdId>,
    ) -> Result<Household> {
        if self.meta("household_id")?.is_some() {
            return Err(Error::Invalid(
                "this database already has a household".into(),
            ));
        }
        let all = self.list::<Household>()?;
        let chosen = match prefer.and_then(|p| all.iter().find(|h| h.id == p)) {
            Some(h) => h.clone(),
            None => {
                let mut best: Option<(String, Household)> = None;
                for h in all {
                    let first = self
                        .first_op_key(EntityKind::Household, &h.id.to_string())?
                        .unwrap_or_default();
                    if best
                        .as_ref()
                        .is_none_or(|(k, b)| (&first, h.id) < (k, b.id))
                    {
                        best = Some((first, h));
                    }
                }
                best.map(|(_, h)| h).ok_or_else(|| {
                    Error::NotFound("the household's data has not arrived yet".into())
                })?
            }
        };
        self.set_meta("household_id", &chosen.id.to_string())?;
        self.set_author(member)?;
        Ok(chosen)
    }

    pub fn household(&self) -> Result<Household> {
        let id = self
            .meta("household_id")?
            .ok_or_else(|| Error::NotFound("household (run init first)".into()))?;
        self.fetch(&id)
    }

    /// Display name of a member, or a short id if unknown.
    pub fn member_name(&self, id: MemberId) -> String {
        match self.get::<Member>(&id.to_string()) {
            Ok(Some(m)) => m.name,
            _ => format!("member {}", &id.to_string()[..8]),
        }
    }

    /// Completions of a task that still count: voided ones and the voiding
    /// records themselves are left out.
    pub fn effective_completions(&self, task: TaskId) -> Result<Vec<Completion>> {
        let all: Vec<Completion> = self.list_by("task", &task.to_string())?;
        let voided: BTreeSet<CompletionId> = all.iter().filter_map(|c| c.voids).collect();
        let mut out: Vec<Completion> = all
            .into_iter()
            .filter(|c| c.voids.is_none() && !voided.contains(&c.id))
            .collect();
        out.sort_by_key(|c| c.at);
        Ok(out)
    }

    pub fn snoozes(&self, task: TaskId) -> Result<Vec<Snooze>> {
        self.list_by("task", &task.to_string())
    }

    /// The meter a usage task reads: the one with the schedule's key on the
    /// task's item.
    pub fn meter_for(&self, task: &Task) -> Result<Option<Meter>> {
        let meter = match &task.schedule {
            schedule::Schedule::Usage { meter, .. } => meter,
            schedule::Schedule::Triggered { event } => event,
            _ => return Ok(None),
        };
        let Some(item) = task.item else {
            return Ok(None);
        };
        let meters: Vec<Meter> = self.list_by("item", &item.to_string())?;
        Ok(meters.into_iter().find(|m| &m.key == meter))
    }

    pub fn readings(&self, meter: MeterId) -> Result<Vec<MeterReading>> {
        self.list_by("meter", &meter.to_string())
    }

    /// Run the schedule engine for one task.
    ///
    /// A task whose property is missing (pointed elsewhere by another
    /// device) uses the household's time zone and an unknown climate; a
    /// time zone that is not a real one counts as UTC (review finding
    /// CO-1), so one bad record never stops the Today list.
    pub fn task_status(&self, task: &Task, now: Timestamp) -> Result<TaskStatus> {
        let property: Option<Property> = self.get(&task.property.to_string())?;
        let tz = match &property {
            Some(p) => zone_or_utc(&p.time_zone),
            None => zone_or_utc(&self.household().map(|h| h.time_zone).unwrap_or_default()),
        };
        let climate = property.map(|p| p.climate).unwrap_or_default();
        let completions: Vec<Timestamp> = self
            .effective_completions(task.id)?
            .iter()
            .map(|c| c.at)
            .collect();
        let snoozes = fold_store_trips(self.snoozes(task.id)?);
        let readings: Vec<ReadingInput> = match self.meter_for(task)? {
            Some(m) => self
                .readings(m.id)?
                .iter()
                .map(|r| ReadingInput {
                    at: r.at,
                    value: r.value,
                })
                .collect(),
            None => vec![],
        };
        let assumed_last_done = match task.item {
            Some(i) => self
                .get::<Item>(&i.to_string())?
                .and_then(|it| it.installed.or(it.purchased)),
            None => None,
        };
        let input = ScheduleInput {
            schedule: &task.schedule,
            window: task.window,
            start: task.start,
            assumed_last_done,
            completions: &completions,
            snoozes: &snoozes,
            readings: &readings,
            climate: &climate,
            paused: task.paused,
            not_applicable: task.not_applicable,
        };
        Ok(TaskStatus {
            task: task.id,
            title: task.title.clone(),
            priority: task.priority,
            eval: schedule::evaluate(&input, now, &tz),
        })
    }

    /// Ranked statuses of the tasks `viewer` may see. Inactive (suggested)
    /// tasks are included only when asked.
    pub fn ranked_tasks(
        &self,
        viewer: MemberId,
        now: Timestamp,
        include_inactive: bool,
    ) -> Result<Vec<(Task, TaskStatus)>> {
        Ok(self.ranked_tasks_counted(viewer, now, include_inactive)?.0)
    }

    /// [`Store::ranked_tasks`], plus how many tasks were left out because
    /// their status could not be worked out. One broken task never hides
    /// the rest (review finding CO-1).
    pub fn ranked_tasks_counted(
        &self,
        viewer: MemberId,
        now: Timestamp,
        include_inactive: bool,
    ) -> Result<(Vec<(Task, TaskStatus)>, usize)> {
        let tasks = self.visible_tasks(viewer)?;
        let mut out = Vec::new();
        let mut skipped = 0;
        for t in tasks {
            if t.active || include_inactive {
                match self.task_status(&t, now) {
                    Ok(s) => out.push((t, s)),
                    Err(_) => skipped += 1,
                }
            }
        }
        let mut statuses: Vec<TaskStatus> = out.iter().map(|(_, s)| s.clone()).collect();
        priority::rank(&mut statuses);
        let mut ranked = Vec::new();
        for s in statuses {
            if let Some(pos) = out.iter().position(|(t, _)| t.id == s.task) {
                ranked.push(out.swap_remove(pos));
            }
        }
        Ok((ranked, skipped))
    }

    /// Tasks a member may see (D-23): owners and members see everything;
    /// limited members see only tasks they own.
    pub fn visible_tasks(&self, viewer: MemberId) -> Result<Vec<Task>> {
        let member: Member = self.fetch(&viewer.to_string())?;
        let tasks: Vec<Task> = self.list()?;
        Ok(match member.role {
            Role::Owner | Role::Member => tasks,
            Role::Limited => tasks.into_iter().filter(|t| t.owner == viewer).collect(),
        })
    }

    /// One-tap completion (P1): only the task is needed; notes are optional.
    pub fn complete_task(
        &mut self,
        task: TaskId,
        at: Option<Timestamp>,
        notes: Option<&str>,
    ) -> Result<Completion> {
        self.complete_task_for(task, at, notes, None)
    }

    /// Record a completion on someone's behalf (Home Assistant, D-117):
    /// `by` is this device's member, `done_by` the person named.
    pub fn complete_task_for(
        &mut self,
        task: TaskId,
        at: Option<Timestamp>,
        notes: Option<&str>,
        done_by: Option<MemberId>,
    ) -> Result<Completion> {
        let _: Task = self.fetch(&task.to_string())?;
        if let Some(m) = done_by {
            let _: Member = self.fetch(&m.to_string())?;
        }
        let c = Completion {
            id: CompletionId::new(),
            task,
            by: self.author()?,
            at: at.unwrap_or_else(|| self.now()),
            notes: notes.map(|n| Flagged::normal(n.to_string())),
            cost: None,
            values: Default::default(),
            contractor: None,
            attachments: vec![],
            voids: None,
            done_by: done_by.filter(|m| Some(*m) != self.author().ok()),
            via_link: None,
        };
        self.append(&c)?;
        // Taking turns (D-350): the next person on the list owns it now.
        let did_it = c.done_by.unwrap_or(c.by);
        self.pass_turn(task, |rotation, owner| {
            crate::turns::next_turn(rotation, owner, did_it)
        })?;
        Ok(c)
    }

    /// Set a task's owner from its turn list, keeping only people still in
    /// the household. Nothing happens for a task without turns.
    fn pass_turn(
        &mut self,
        task: TaskId,
        pick: impl FnOnce(&[MemberId], MemberId) -> Option<MemberId>,
    ) -> Result<()> {
        let mut t: Task = self.fetch(&task.to_string())?;
        if t.rotation.is_empty() {
            return Ok(());
        }
        let people: Vec<MemberId> = t
            .rotation
            .iter()
            .copied()
            .filter(
                |m| matches!(self.get::<Member>(&m.to_string()), Ok(Some(p)) if p.kind.is_person()),
            )
            .collect();
        if let Some(next) = pick(&people, t.owner)
            && next != t.owner
        {
            t.owner = next;
            self.put(&t)?;
        }
        Ok(())
    }

    /// Cancel a completion logged by mistake, by appending a voiding record.
    pub fn void_completion(
        &mut self,
        completion: CompletionId,
        reason: Option<&str>,
    ) -> Result<Completion> {
        let original: Completion = self.fetch(&completion.to_string())?;
        if original.voids.is_some() {
            return Err(Error::Invalid("cannot void a voiding record".into()));
        }
        let c = Completion {
            id: CompletionId::new(),
            task: original.task,
            by: self.author()?,
            at: self.now(),
            notes: reason.map(|n| Flagged::normal(n.to_string())),
            cost: None,
            values: Default::default(),
            contractor: None,
            attachments: vec![],
            voids: Some(completion),
            done_by: None,
            via_link: None,
        };
        self.append(&c)?;
        // Undo puts the turns back (D-350): counted from the latest job that
        // still counts, or, with none left, back to whoever did this one.
        let undone_by = original.done_by.unwrap_or(original.by);
        let latest = self.effective_completions(original.task)?.pop();
        self.pass_turn(original.task, |rotation, owner| match latest {
            Some(l) => crate::turns::next_turn(rotation, owner, l.done_by.unwrap_or(l.by)),
            None => rotation.contains(&undone_by).then_some(undone_by),
        })?;
        Ok(c)
    }

    /// Snooze = reschedule to a date (P7).
    pub fn snooze_task(
        &mut self,
        task: TaskId,
        until: Date,
        reason: Option<&str>,
    ) -> Result<Snooze> {
        let _: Task = self.fetch(&task.to_string())?;
        let s = Snooze {
            id: SnoozeId::new(),
            task,
            by: self.author()?,
            at: self.now(),
            until,
            reason: reason.map(str::to_string),
        };
        self.append(&s)?;
        Ok(s)
    }

    pub fn record_reading(
        &mut self,
        meter: MeterId,
        value: f64,
        at: Option<Timestamp>,
    ) -> Result<MeterReading> {
        if !value.is_finite() {
            return Err(Error::Invalid("reading must be a number".into()));
        }
        let _: Meter = self.fetch(&meter.to_string())?;
        let r = MeterReading {
            id: MeterReadingId::new(),
            meter,
            at: at.unwrap_or_else(|| self.now()),
            value,
            by: self.author()?,
        };
        self.append(&r)?;
        Ok(r)
    }

    /// Add an item and the suggested plan from a resolved template. Stores a
    /// copy of the template so the database stands alone. Tasks are owned by
    /// `owner` and start inactive (P3).
    pub fn add_item_from_template(
        &mut self,
        item: &Item,
        template: &Template,
        owner: MemberId,
        start: Date,
    ) -> Result<Vec<Task>> {
        let (meters, tasks) = template.plan_for_item(item, owner, start);
        self.put(template)?;
        self.put(item)?;
        for m in &meters {
            self.put(m)?;
        }
        for t in &tasks {
            self.put(t)?;
        }
        Ok(tasks)
    }

    /// P3: switch on the top `n` suggested tasks. Returns the ones switched on.
    pub fn start_small(&mut self, n: usize, now: Timestamp) -> Result<Vec<TaskId>> {
        let suggested: Vec<Task> = self
            .list::<Task>()?
            .into_iter()
            .filter(|t| !t.active)
            .collect();
        let mut statuses = Vec::new();
        for t in &suggested {
            statuses.push(self.task_status(t, now)?);
        }
        let picked = priority::start_small(&statuses, n);
        for id in &picked {
            let mut t: Task = self.fetch(&id.to_string())?;
            t.active = true;
            self.put(&t)?;
        }
        Ok(picked)
    }
}

/// The named IANA time zone, or UTC when the name is not one this device
/// knows (a faulty or hostile device can write any text there; review
/// finding CO-1).
pub fn zone_or_utc(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap_or(TimeZone::UTC)
}

/// The engine's view of a task's snoozes. A "store trip done" record
/// (D-174) ends the store-trip snooze before it early rather than
/// counting as another snooze (P7's "after about three snoozes").
pub fn fold_store_trips(mut snoozes: Vec<Snooze>) -> Vec<SnoozeInput> {
    use crate::supplies::{STORE_TRIP, STORE_TRIP_DONE};
    snoozes.sort_by_key(|s| s.at);
    let mut out: Vec<(SnoozeInput, bool)> = Vec::new();
    for s in snoozes {
        if s.reason.as_deref() == Some(STORE_TRIP_DONE) {
            if let Some(prev) = out.iter_mut().rev().find(|(_, trip)| *trip) {
                prev.0.until = prev.0.until.min(s.until);
                prev.1 = false;
            }
            continue;
        }
        out.push((
            SnoozeInput {
                at: s.at,
                until: s.until,
            },
            s.reason.as_deref() == Some(STORE_TRIP),
        ));
    }
    out.into_iter().map(|(s, _)| s).collect()
}
