//! Reminder planning (P5, D-18, D-59).
//!
//! Pure: given the ranked task statuses, one person's reminder preferences,
//! "now" and the time zone, work out which local notifications to schedule.
//! Every device runs this and hands the result to its platform scheduler
//! (Android alarms, the browser's Notifications API while the page is open).
//!
//! The plan is *stateless*: it lists reminders strictly in the future, so
//! recomputing it after any change (a completion, a snooze, a reboot) never
//! repeats a reminder that has already fired.
//!
//! Rules:
//! - one reminder on the day a task becomes due, and at most one follow-up a
//!   few days later while it is still inside its grace period (P5: "one
//!   reminder at the due time, at most one follow-up");
//! - a task snoozed to a date is reminded once on that date;
//! - reminders land in the person's maintenance window when they have one
//!   (the first allowed day on or after the date, at the window's start),
//!   otherwise at [`DEFAULT_REMINDER_TIME`];
//! - nothing fires inside quiet hours: a time that falls in them moves to the
//!   end of the quiet period.

use jiff::civil::{Date, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};
use serde::{Deserialize, Serialize};

use crate::ids::TaskId;
use crate::priority::TaskStatus;
use crate::schedule::{TaskState, WeekdayName};

/// Time of day used when a person has no maintenance window.
pub const DEFAULT_REMINDER_TIME: Time = Time::constant(9, 0, 0, 0);
/// How far ahead the plan looks.
pub const DEFAULT_HORIZON_DAYS: i64 = 60;
/// Most reminders one plan holds (platform schedulers have limits; Android
/// allows a few hundred alarms per app).
pub const MAX_PLANNED: usize = 64;

/// A daily span of clock time. If `end` is earlier than `start` the span
/// crosses midnight (22:00 to 07:00).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeRange {
    pub start: Time,
    pub end: Time,
}

impl TimeRange {
    /// Whether a clock time falls inside the span (start inclusive, end exclusive).
    pub fn contains(&self, t: Time) -> bool {
        if self.start <= self.end {
            t >= self.start && t < self.end
        } else {
            t >= self.start || t < self.end
        }
    }
}

/// A preferred time for doing maintenance ("Saturday mornings").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaintenanceWindow {
    /// Allowed days; empty means every day.
    #[serde(default)]
    pub days: Vec<WeekdayName>,
    pub start: Time,
    pub end: Time,
}

/// One person's reminder preferences, stored on their [`crate::model::Member`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReminderPrefs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet_hours: Option<TimeRange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maintenance_window: Option<MaintenanceWindow>,
    /// The weekly digest (P5): on unless set to `Some(false)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekly_digest: Option<bool>,
    /// Home Assistant sends this person's task reminders (D-317): the app
    /// plans none of its own, and no digest. Notices (warranties, recalls)
    /// still come from the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_home_assistant: Option<bool>,
}

impl ReminderPrefs {
    pub fn digest_on(&self) -> bool {
        self.weekly_digest != Some(false) && !self.ha_reminds()
    }

    pub fn ha_reminds(&self) -> bool {
        self.via_home_assistant == Some(true)
    }
}

/// Why a reminder is scheduled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReminderKind {
    /// The day the task becomes due.
    Due,
    /// The single follow-up.
    FollowUp,
    /// The date the person rescheduled it to.
    Rescheduled,
    /// A dated notice that is not a task (a warranty ending, a
    /// contractor's licence lapsing; see [`crate::alerts`]). It has no
    /// Done button; tapping it opens what it is about.
    Notice,
}

/// The words of a reminder, supplied by the caller for each task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReminderText {
    pub task: TaskId,
    /// Item name, if the task is about an item.
    pub item: Option<String>,
    /// Where the item is (room name).
    pub place: Option<String>,
    pub why: Option<String>,
    pub minutes: Option<u32>,
    /// One short clause about missing tools or supplies ("You'll need
    /// silicone lubricant (you're out).", D-175).
    pub needs: Option<String>,
}

/// One planned local notification.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedReminder {
    pub task: TaskId,
    pub kind: ReminderKind,
    pub at: Timestamp,
    pub title: String,
    pub body: String,
}

/// Inputs to [`plan`].
pub struct PlanInput<'a> {
    pub statuses: &'a [TaskStatus],
    pub texts: &'a [ReminderText],
    pub prefs: &'a ReminderPrefs,
    pub now: Timestamp,
    pub tz: &'a TimeZone,
    pub horizon_days: i64,
}

fn add_days(d: Date, n: i64) -> Option<Date> {
    d.checked_add(Span::new().try_days(n).ok()?).ok()
}

fn weekday_name(w: Weekday) -> WeekdayName {
    match w {
        Weekday::Monday => WeekdayName::Monday,
        Weekday::Tuesday => WeekdayName::Tuesday,
        Weekday::Wednesday => WeekdayName::Wednesday,
        Weekday::Thursday => WeekdayName::Thursday,
        Weekday::Friday => WeekdayName::Friday,
        Weekday::Saturday => WeekdayName::Saturday,
        Weekday::Sunday => WeekdayName::Sunday,
    }
}

/// The instant a reminder for `date` should fire for this person: in their
/// maintenance window if they have one, never in quiet hours.
pub fn place(date: Date, prefs: &ReminderPrefs, tz: &TimeZone) -> Option<Timestamp> {
    let (mut day, mut time) = (date, DEFAULT_REMINDER_TIME);
    if let Some(w) = &prefs.maintenance_window {
        time = w.start;
        if !w.days.is_empty() {
            // The first allowed day on or after `date` (at most a week away).
            day = (0..7)
                .filter_map(|k| add_days(date, k))
                .find(|d| w.days.contains(&weekday_name(d.weekday())))?;
        }
    }
    if let Some(q) = &prefs.quiet_hours
        && q.contains(time)
    {
        // Move to the end of the quiet period; if the period crosses midnight
        // and we are before midnight, that is the next day.
        if q.start > q.end && time >= q.start {
            day = add_days(day, 1)?;
        }
        time = q.end;
    }
    day.to_datetime(time)
        .to_zoned_datetime(tz.clone())
        .ok()
        .map(|z| z.timestamp())
}

/// The first moment at or after `now` that is outside this person's quiet
/// hours (D-327). A new problem report is told at once, not held for the
/// maintenance window; inside quiet hours it waits for their end, unless
/// `urgent` (the sender said it is an emergency), which is told at once.
/// Pure: "now" is a parameter.
pub fn as_soon_as_allowed(
    now: Timestamp,
    prefs: &ReminderPrefs,
    tz: &TimeZone,
    urgent: bool,
) -> Timestamp {
    let Some(q) = &prefs.quiet_hours else {
        return now;
    };
    if urgent {
        return now;
    }
    let local = tz.to_datetime(now);
    let time = local.time();
    if !q.contains(time) {
        return now;
    }
    let mut day = local.date();
    if q.start > q.end && time >= q.start {
        match add_days(day, 1) {
            Some(d) => day = d,
            None => return now,
        }
    }
    day.to_datetime(q.end)
        .to_zoned_datetime(tz.clone())
        .map(|z| z.timestamp())
        .unwrap_or(now)
        .max(now)
}

/// Days after the due date for the single follow-up: half the grace period,
/// at least two days and at most a week.
fn follow_up_days(due: Date, overdue_after: Date) -> Option<i64> {
    let grace = due.duration_until(overdue_after).as_secs() / 86_400;
    let k = (grace / 2).clamp(2, 7);
    if k > grace { None } else { Some(k) }
}

fn compose(
    status: &TaskStatus,
    text: Option<&ReminderText>,
    kind: ReminderKind,
) -> (String, String) {
    let title = status.title.clone();
    let mut parts: Vec<String> = Vec::new();
    if let Some(t) = text {
        match (&t.item, &t.place) {
            (Some(i), Some(p)) => parts.push(format!("{i}, {p}.")),
            (Some(i), None) => parts.push(format!("{i}.")),
            _ => {}
        }
        if let Some(m) = t.minutes {
            parts.push(format!("About {m} min."));
        }
        if let Some(n) = &t.needs {
            parts.push(n.clone());
        }
        if let Some(w) = &t.why {
            parts.push(w.clone());
        }
    }
    // Vary the opening so repeated reminders do not read identically (P5).
    let lead = match kind {
        ReminderKind::Due => "Due now.",
        ReminderKind::FollowUp => "Still to do when you get a moment.",
        ReminderKind::Rescheduled => "You picked today for this.",
        ReminderKind::Notice => "",
    };
    parts.insert(0, lead.to_string());
    (title, parts.join(" "))
}

/// The last day a task gets a reminder of its own: the follow-up if it has
/// one, otherwise the due date.
fn last_own_reminder(due: Date, overdue_after: Date) -> Date {
    follow_up_days(due, overdue_after)
        .and_then(|k| add_days(due, k))
        .unwrap_or(due)
}

/// The day of the week the digest goes out: the first day of the person's
/// maintenance window, or Sunday.
fn digest_weekday(prefs: &ReminderPrefs) -> Weekday {
    let days = prefs
        .maintenance_window
        .as_ref()
        .map(|w| w.days.clone())
        .unwrap_or_default();
    let order = [
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
        Weekday::Sunday,
    ];
    if days.is_empty() {
        return Weekday::Sunday;
    }
    // Weekend first: people do house jobs then.
    for w in [Weekday::Saturday, Weekday::Sunday] {
        if days.contains(&weekday_name(w)) {
            return w;
        }
    }
    order
        .into_iter()
        .find(|w| days.contains(&weekday_name(*w)))
        .unwrap_or(Weekday::Sunday)
}

/// One planned weekly digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedDigest {
    pub date: Date,
    pub at: Timestamp,
    pub title: String,
    pub body: String,
    /// The tasks it names, most important first.
    pub waiting: Vec<TaskId>,
}

/// Most task names one digest spells out.
pub const DIGEST_NAMES: usize = 3;

/// The weekly digest (P5): once a week, one calm message about the tasks
/// whose own reminders have run out and that are still waiting. It is the
/// safety valve that lets each task have only one reminder and one
/// follow-up: nothing goes quiet for good. No digest in a week when nothing
/// is waiting. Never a count of what is late (P10): it names up to three
/// things, most important first, "and 2 more".
///
/// `statuses` must be ranked (most important first), like [`plan`]'s.
pub fn plan_digest(input: &PlanInput<'_>) -> Vec<PlannedDigest> {
    if !input.prefs.digest_on() {
        return vec![];
    }
    let today = crate::schedule::civil_date(input.now, input.tz);
    let Some(horizon) = add_days(today, input.horizon_days) else {
        return vec![];
    };
    let wd = digest_weekday(input.prefs);
    let mut out = Vec::new();
    let mut day = today;
    for _ in 0..7 {
        if day.weekday() == wd {
            break;
        }
        let Some(next) = add_days(day, 1) else {
            return out;
        };
        day = next;
    }
    while day <= horizon {
        let waiting: Vec<&TaskStatus> = input
            .statuses
            .iter()
            .filter(|s| {
                s.eval.state.is_live()
                    && s.eval.state != TaskState::Snoozed
                    && s.eval.window.is_some_and(|w| {
                        w.due <= day && last_own_reminder(w.due, w.overdue_after) < day
                    })
            })
            .collect();
        if !waiting.is_empty()
            && let Some(at) = place(day, input.prefs, input.tz)
            && at > input.now
        {
            let names: Vec<String> = waiting
                .iter()
                .take(DIGEST_NAMES)
                .map(|s| s.title.clone())
                .collect();
            let rest = waiting.len().saturating_sub(DIGEST_NAMES);
            let list = match (names.as_slice(), rest) {
                ([one], 0) => one.clone(),
                ([a, b], 0) => format!("{a} and {b}"),
                (many, 0) => {
                    let (last, first) = many.split_last().expect("three names");
                    format!("{}, and {last}", first.join(", "))
                }
                (many, 1) => format!("{}, and one more", many.join(", ")),
                (many, n) => format!("{}, and {n} more", many.join(", ")),
            };
            out.push(PlannedDigest {
                date: day,
                at,
                title: "This week's house jobs".into(),
                body: format!(
                    "Still waiting when you have time: {list}. Open Housewright to pick one, move it, or let it go."
                ),
                waiting: waiting.iter().map(|s| s.task).collect(),
            });
        }
        let Some(next) = add_days(day, 7) else { break };
        day = next;
    }
    out
}

/// Work out the reminders to schedule, soonest first.
pub fn plan(input: &PlanInput<'_>) -> Vec<PlannedReminder> {
    if input.prefs.ha_reminds() {
        return vec![];
    }
    let today = crate::schedule::civil_date(input.now, input.tz);
    let Some(horizon) = add_days(today, input.horizon_days) else {
        return vec![];
    };
    let mut out = Vec::new();
    for s in input.statuses {
        if !s.eval.state.is_live() {
            continue;
        }
        let Some(w) = s.eval.window else { continue };
        let text = input.texts.iter().find(|t| t.task == s.task);
        let mut candidates: Vec<(Date, ReminderKind)> = Vec::new();
        if s.eval.state == TaskState::Snoozed || (s.eval.snooze_count > 0 && w.earliest == w.due) {
            candidates.push((w.due, ReminderKind::Rescheduled));
        } else {
            candidates.push((w.due, ReminderKind::Due));
            if let Some(k) = follow_up_days(w.due, w.overdue_after)
                && let Some(d) = add_days(w.due, k)
            {
                candidates.push((d, ReminderKind::FollowUp));
            }
        }
        for (date, kind) in candidates {
            if date > horizon {
                continue;
            }
            let Some(at) = place(date, input.prefs, input.tz) else {
                continue;
            };
            if at <= input.now {
                continue;
            }
            let (title, body) = compose(s, text, kind);
            out.push(PlannedReminder {
                task: s.task,
                kind,
                at,
                title,
                body,
            });
        }
    }
    out.sort_by(|a, b| a.at.cmp(&b.at).then(a.task.cmp(&b.task)));
    out.truncate(MAX_PLANNED);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::priority::PriorityClass;
    use crate::schedule::{DueWindow, Evaluation};
    use jiff::civil::{date, time};

    fn ny() -> TimeZone {
        TimeZone::get("America/New_York").unwrap()
    }

    fn local(d: Date, t: Time) -> Timestamp {
        d.to_datetime(t)
            .to_zoned_datetime(ny())
            .unwrap()
            .timestamp()
    }

    fn status(state: TaskState, due: Date, grace: i64, snoozes: u32) -> TaskStatus {
        TaskStatus {
            task: TaskId::new(),
            title: "Test the smoke alarm".into(),
            priority: PriorityClass::LifeSafety,
            eval: Evaluation {
                state,
                window: Some(DueWindow {
                    earliest: if snoozes > 0 {
                        due
                    } else {
                        add_days(due, -5).unwrap()
                    },
                    due,
                    overdue_after: add_days(due, grace).unwrap(),
                }),
                last_done: None,
                snooze_count: snoozes,
                needs_review: false,
                usage: None,
            },
        }
    }

    #[test]
    fn a_new_report_is_told_at_once_but_not_in_quiet_hours_unless_urgent() {
        let prefs = ReminderPrefs {
            quiet_hours: Some(TimeRange {
                start: time(22, 0, 0, 0),
                end: time(7, 0, 0, 0),
            }),
            ..Default::default()
        };
        let d = date(2026, 11, 29);
        let noon = local(d, time(12, 0, 0, 0));
        assert_eq!(as_soon_as_allowed(noon, &prefs, &ny(), false), noon);
        // 23:30: held until 07:00 the next morning.
        let late = local(d, time(23, 30, 0, 0));
        assert_eq!(
            as_soon_as_allowed(late, &prefs, &ny(), false),
            local(date(2026, 11, 30), time(7, 0, 0, 0))
        );
        // 03:00: until 07:00 the same morning.
        let night = local(d, time(3, 0, 0, 0));
        assert_eq!(
            as_soon_as_allowed(night, &prefs, &ny(), false),
            local(d, time(7, 0, 0, 0))
        );
        // An emergency is told at once.
        assert_eq!(as_soon_as_allowed(late, &prefs, &ny(), true), late);
        // No quiet hours: at once.
        assert_eq!(
            as_soon_as_allowed(late, &ReminderPrefs::default(), &ny(), false),
            late
        );
    }

    fn run(statuses: &[TaskStatus], prefs: &ReminderPrefs, now: Timestamp) -> Vec<PlannedReminder> {
        let tz = ny();
        plan(&PlanInput {
            statuses,
            texts: &[],
            prefs,
            now,
            tz: &tz,
            horizon_days: DEFAULT_HORIZON_DAYS,
        })
    }

    fn digest(
        statuses: &[TaskStatus],
        prefs: &ReminderPrefs,
        now: Timestamp,
    ) -> Vec<PlannedDigest> {
        let tz = ny();
        plan_digest(&PlanInput {
            statuses,
            texts: &[],
            prefs,
            now,
            tz: &tz,
            horizon_days: DEFAULT_HORIZON_DAYS,
        })
    }

    fn titled(t: &str, state: TaskState, due: Date) -> TaskStatus {
        let mut s = status(state, due, 30, 0);
        s.title = t.into();
        s
    }

    #[test]
    fn digest_picks_up_tasks_whose_own_reminders_have_run_out() {
        // Friday 2026-11-27. Due Nov 1, follow-up Nov 8: both past.
        let now = local(date(2026, 11, 27), time(12, 0, 0, 0));
        let late = titled("Clean the gutters", TaskState::Overdue, date(2026, 11, 1));
        // Due Dec 10: gets its own reminders, so not in a digest until after Dec 17.
        let soon = titled(
            "Test the sump pump",
            TaskState::Scheduled,
            date(2026, 12, 10),
        );
        let d = digest(
            &[late.clone(), soon.clone()],
            &ReminderPrefs::default(),
            now,
        );
        // First digest: Sunday Nov 29, at 9:00, naming only the gutters.
        assert_eq!(d[0].date, date(2026, 11, 29));
        assert_eq!(d[0].at, local(date(2026, 11, 29), time(9, 0, 0, 0)));
        assert_eq!(d[0].waiting, vec![late.task]);
        assert!(d[0].body.contains("Clean the gutters."), "{}", d[0].body);
        assert!(!d[0].body.to_lowercase().contains("overdue"));
        // Weekly; the sump pump joins after its own follow-up (Dec 17).
        assert_eq!(d[1].date, date(2026, 12, 6));
        let dec20 = d.iter().find(|x| x.date == date(2026, 12, 20)).unwrap();
        assert_eq!(dec20.waiting, vec![late.task, soon.task]);
        assert!(
            dec20
                .body
                .contains("Clean the gutters and Test the sump pump")
        );
    }

    #[test]
    fn digest_names_three_then_counts_calmly() {
        let now = local(date(2026, 11, 27), time(12, 0, 0, 0));
        let s: Vec<TaskStatus> = ["A", "B", "C", "D", "E"]
            .iter()
            .map(|t| titled(t, TaskState::Overdue, date(2026, 11, 1)))
            .collect();
        let d = digest(&s, &ReminderPrefs::default(), now);
        assert!(d[0].body.contains("A, B, C, and 2 more."), "{}", d[0].body);
        let d = digest(&s[..4], &ReminderPrefs::default(), now);
        assert!(
            d[0].body.contains("A, B, C, and one more."),
            "{}",
            d[0].body
        );
        let d = digest(&s[..3], &ReminderPrefs::default(), now);
        assert!(d[0].body.contains("A, B, and C."), "{}", d[0].body);
    }

    #[test]
    fn no_digest_when_nothing_waits_snoozed_tasks_wait_quietly_and_it_can_be_off() {
        let now = local(date(2026, 11, 27), time(12, 0, 0, 0));
        let soon = titled("Test the sump pump", TaskState::Scheduled, date(2027, 3, 1));
        assert!(digest(&[soon], &ReminderPrefs::default(), now).is_empty());
        let snoozed = status(TaskState::Snoozed, date(2026, 11, 1), 30, 1);
        assert!(digest(&[snoozed], &ReminderPrefs::default(), now).is_empty());
        let late = titled("Clean the gutters", TaskState::Overdue, date(2026, 11, 1));
        let off = ReminderPrefs {
            weekly_digest: Some(false),
            ..Default::default()
        };
        assert!(digest(&[late], &off, now).is_empty());
    }

    #[test]
    fn digest_comes_on_the_persons_maintenance_day() {
        let now = local(date(2026, 11, 27), time(12, 0, 0, 0));
        let late = titled("Clean the gutters", TaskState::Overdue, date(2026, 11, 1));
        let prefs = ReminderPrefs {
            maintenance_window: Some(MaintenanceWindow {
                days: vec![WeekdayName::Wednesday, WeekdayName::Saturday],
                start: time(10, 0, 0, 0),
                end: time(12, 0, 0, 0),
            }),
            ..Default::default()
        };
        let d = digest(&[late], &prefs, now);
        // Saturday Nov 28, at the window's start.
        assert_eq!(d[0].at, local(date(2026, 11, 28), time(10, 0, 0, 0)));
    }

    #[test]
    fn when_home_assistant_reminds_the_app_plans_no_task_reminders_or_digest() {
        let now = local(date(2026, 11, 27), time(12, 0, 0, 0));
        let soon = status(TaskState::Scheduled, date(2026, 12, 10), 30, 0);
        let late = titled("Clean the gutters", TaskState::Overdue, date(2026, 11, 1));
        let ha = ReminderPrefs {
            via_home_assistant: Some(true),
            ..Default::default()
        };
        assert!(run(std::slice::from_ref(&soon), &ha, now).is_empty());
        assert!(digest(&[late], &ha, now).is_empty());
        assert!(!run(&[soon], &ReminderPrefs::default(), now).is_empty());
    }

    #[test]
    fn due_and_one_follow_up_at_nine() {
        let s = status(TaskState::Scheduled, date(2026, 12, 10), 30, 0);
        let now = local(date(2026, 11, 27), time(12, 0, 0, 0));
        let r = run(&[s], &ReminderPrefs::default(), now);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].kind, ReminderKind::Due);
        assert_eq!(r[0].at, local(date(2026, 12, 10), time(9, 0, 0, 0)));
        assert_eq!(r[1].kind, ReminderKind::FollowUp);
        assert_eq!(r[1].at, local(date(2026, 12, 17), time(9, 0, 0, 0)));
    }

    #[test]
    fn past_reminders_are_never_repeated() {
        let s = status(TaskState::Due, date(2026, 11, 20), 30, 0);
        let now = local(date(2026, 11, 27), time(12, 0, 0, 0));
        // Due reminder (Nov 20) and follow-up (Nov 27 09:00) are both past.
        assert!(run(&[s], &ReminderPrefs::default(), now).is_empty());
    }

    #[test]
    fn short_grace_has_no_follow_up() {
        let s = status(TaskState::Scheduled, date(2026, 12, 10), 1, 0);
        let now = local(date(2026, 11, 27), time(12, 0, 0, 0));
        assert_eq!(run(&[s], &ReminderPrefs::default(), now).len(), 1);
    }

    #[test]
    fn snoozed_task_is_reminded_once_on_its_date() {
        let s = status(TaskState::Snoozed, date(2026, 12, 5), 30, 1);
        let now = local(date(2026, 11, 27), time(12, 0, 0, 0));
        let r = run(&[s], &ReminderPrefs::default(), now);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].kind, ReminderKind::Rescheduled);
    }

    #[test]
    fn maintenance_window_moves_to_allowed_day() {
        let prefs = ReminderPrefs {
            quiet_hours: None,
            maintenance_window: Some(MaintenanceWindow {
                days: vec![WeekdayName::Saturday],
                start: time(10, 30, 0, 0),
                end: time(12, 0, 0, 0),
            }),
            weekly_digest: None,
            via_home_assistant: None,
        };
        // 2026-12-10 is a Thursday; the next Saturday is the 12th.
        let at = place(date(2026, 12, 10), &prefs, &ny()).unwrap();
        assert_eq!(at, local(date(2026, 12, 12), time(10, 30, 0, 0)));
    }

    #[test]
    fn quiet_hours_push_to_their_end() {
        let prefs = ReminderPrefs {
            quiet_hours: Some(TimeRange {
                start: time(22, 0, 0, 0),
                end: time(9, 30, 0, 0),
            }),
            maintenance_window: None,
            weekly_digest: None,
            via_home_assistant: None,
        };
        let at = place(date(2026, 12, 10), &prefs, &ny()).unwrap();
        assert_eq!(at, local(date(2026, 12, 10), time(9, 30, 0, 0)));

        // A window starting inside late-evening quiet hours moves to the next morning.
        let prefs = ReminderPrefs {
            quiet_hours: Some(TimeRange {
                start: time(21, 0, 0, 0),
                end: time(7, 0, 0, 0),
            }),
            maintenance_window: Some(MaintenanceWindow {
                days: vec![],
                start: time(22, 0, 0, 0),
                end: time(23, 0, 0, 0),
            }),
            weekly_digest: None,
            via_home_assistant: None,
        };
        let at = place(date(2026, 12, 10), &prefs, &ny()).unwrap();
        assert_eq!(at, local(date(2026, 12, 11), time(7, 0, 0, 0)));
    }

    #[test]
    fn time_range_contains() {
        let night = TimeRange {
            start: time(22, 0, 0, 0),
            end: time(7, 0, 0, 0),
        };
        assert!(night.contains(time(23, 0, 0, 0)));
        assert!(night.contains(time(3, 0, 0, 0)));
        assert!(!night.contains(time(7, 0, 0, 0)));
        assert!(!night.contains(time(12, 0, 0, 0)));
    }

    #[test]
    fn paused_and_completed_are_not_reminded() {
        let now = local(date(2026, 11, 27), time(12, 0, 0, 0));
        for st in [
            TaskState::Paused,
            TaskState::NotApplicable,
            TaskState::Completed,
        ] {
            let s = status(st, date(2026, 12, 10), 30, 0);
            assert!(run(&[s], &ReminderPrefs::default(), now).is_empty());
        }
    }
}
