//! Calendar files (R12, P6; owner decision 2026-11-29: files now, an opt-in
//! live feed on hosting later).
//!
//! `task_ics`: one task, on its next due date or on the day (and time) the
//! person just picked when rescheduling. `calendar_ics`: every switched-on
//! task over the coming months, for importing once into Google or Apple
//! Calendar. A file leaves the app, so a thing marked private (D-41) is
//! never named in it, nor where it is; the same goes for a thing whose
//! location note is private. The many-month file leaves the tasks of
//! private things out altogether (a task's own title often says what the
//! thing is), as the Home Assistant bridge does; one task put in a calendar
//! on purpose keeps its title and loses the thing and the place.
//!
//! One record another device damaged must never stop the whole file
//! (security review 2026-11-29, CO-1): an unknown time zone falls back, and
//! a task whose dates cannot be worked out is left out.

use housewright_core::calendar::{self, CalEvent};
use housewright_core::model::*;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use serde::Deserialize;
use serde_json::Value;

use crate::*;

#[derive(Deserialize)]
pub struct TaskIcsArgs {
    pub id: String,
    /// The day picked when rescheduling ("2026-12-05"); else the next due date.
    #[serde(default)]
    pub date: Option<String>,
    /// And the time, if one was picked ("10:00").
    #[serde(default)]
    pub time: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct CalendarIcsArgs {
    /// How far ahead, 1 to 24 months; 12 if not given.
    #[serde(default)]
    pub months: Option<u32>,
    /// Only the tasks this person owns (P8).
    #[serde(default)]
    pub mine: bool,
}

impl Api {
    pub(crate) fn calendar_download(
        &mut self,
        cmd: &str,
        a: Value,
    ) -> Option<Result<Vec<u8>, ApiError>> {
        Some(match cmd {
            "task_ics" => args(a).and_then(|a: TaskIcsArgs| self.task_ics(a)),
            "calendar_ics" => args(a).and_then(|a: CalendarIcsArgs| self.calendar_ics(a)),
            _ => return None,
        })
    }

    fn cal_event(&self, t: &Task, date: Date, time: Option<Time>, names: &Names) -> CalEvent {
        let private = private_thing(t, names);
        let r = reminder_text(t, names);
        let mut lines: Vec<String> = Vec::new();
        if !private && let Some(i) = &r.item {
            lines.push(format!("{i}."));
        }
        if let Some(m) = r.minutes {
            lines.push(format!("About {m} min."));
        }
        if let Some(w) = &r.why {
            lines.push(w.clone());
        }
        lines.push("Mark it done in Housewright.".into());
        CalEvent {
            uid: CalEvent::uid_for(&t.id.to_string(), date),
            date,
            time,
            minutes: t.minutes,
            summary: t.title.clone(),
            description: Some(lines.join("\n")),
            location: if private { None } else { r.place },
        }
    }

    fn task_ics(&self, a: TaskIcsArgs) -> Result<Vec<u8>, ApiError> {
        let t = self.task(&a.id)?;
        let tz = self.zone_of(&t, &TimeZone::UTC);
        let now = self.store.now();
        let date = match a.date.as_deref().filter(|s| !s.is_empty()) {
            Some(d) => d
                .parse::<Date>()
                .map_err(|_| ApiError::invalid(format!("'{d}' is not a date")))?,
            None => self
                .store
                .task_status(&t, now)?
                .eval
                .window
                .map(|w| w.due)
                .ok_or_else(|| {
                    ApiError::invalid("this task has no next date to put in a calendar".to_string())
                })?,
        };
        let time = match a.time.as_deref().filter(|s| !s.is_empty()) {
            Some(s) => Some(
                s.parse::<Time>()
                    .map_err(|_| ApiError::invalid(format!("'{s}' is not a time")))?,
            ),
            None => None,
        };
        let names = self.names()?;
        let e = self.cal_event(&t, date, time, &names);
        Ok(calendar::ics("Housewright", &[e], &tz, now).into_bytes())
    }

    fn calendar_ics(&self, a: CalendarIcsArgs) -> Result<Vec<u8>, ApiError> {
        let months = a.months.unwrap_or(12).clamp(1, 24);
        let days = i64::from(months) * 31;
        let me = self.me()?;
        let now = self.store.now();
        let names = self.names()?;
        let tz = self
            .first_property()
            .ok()
            .and_then(|p| TimeZone::get(&p.time_zone).ok())
            .unwrap_or(TimeZone::UTC);
        let mut events = Vec::new();
        for (t, _) in self.store.ranked_tasks(me.id, now, false)? {
            if !t.active || (a.mine && t.owner != me.id) || private_thing(&t, &names) {
                continue;
            }
            let ttz = self.zone_of(&t, &tz);
            // A task whose dates cannot be worked out is left out; the
            // rest of the plan still goes in the file.
            let Ok(dates) = calendar::upcoming(&self.store, &t, now, &ttz, days) else {
                continue;
            };
            for d in dates {
                events.push(self.cal_event(&t, d, None, &names));
            }
        }
        events.sort_by(|x, y| x.date.cmp(&y.date).then(x.uid.cmp(&y.uid)));
        let name = match self.household()?.name.trim() {
            "" => "Housewright".to_string(),
            n => format!("{n} (Housewright)"),
        };
        Ok(calendar::ics(&name, &events, &tz, now).into_bytes())
    }
}

impl Api {
    /// The time zone of a task's property; `fallback` when the property
    /// cannot be read or names a zone nobody knows.
    fn zone_of(&self, t: &Task, fallback: &TimeZone) -> TimeZone {
        self.store
            .fetch::<Property>(&t.property.to_string())
            .ok()
            .and_then(|p| TimeZone::get(&p.time_zone).ok())
            .unwrap_or_else(|| fallback.clone())
    }
}

/// Private for a file that leaves the app: the thing is marked private, or
/// the note saying where it is kept is.
fn private_thing(t: &Task, names: &Names) -> bool {
    t.item.and_then(|i| names.items.get(&i)).is_some_and(|i| {
        i.sensitivity == Sensitivity::Sensitive
            || i.location_note
                .as_ref()
                .is_some_and(|n| n.sensitivity == Sensitivity::Sensitive)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_take_what_the_screen_sends() {
        let a: TaskIcsArgs = serde_json::from_value(
            serde_json::json!({"id": "t", "date": "2026-12-05", "time": "10:00"}),
        )
        .unwrap();
        assert_eq!(a.time.as_deref(), Some("10:00"));
        let c: CalendarIcsArgs = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(c.months, None);
        assert!(!c.mine);
    }
}
