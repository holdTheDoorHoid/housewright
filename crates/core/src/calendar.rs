//! Calendar files (R12, P6): tasks as iCalendar events (RFC 5545) that any
//! calendar app can open, Google, Apple or Outlook alike.
//!
//! A file is a copy, not a link: it does not change when the plan does. The
//! same task on the same day always gets the same event id, so adding a
//! newer file updates those events instead of doubling them.
//!
//! Events are all-day on the due date unless the person picked a time when
//! rescheduling (P6). They carry no alarms: the app already reminds (P5),
//! and a second set of alerts from the calendar would be nagging.

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};

use crate::Result;
use crate::model::{Property, Task};
use crate::schedule::{Schedule, ScheduleInput, civil_date, evaluate};
use crate::store::Store;

/// Due dates over the next `days`: evaluate, pretend it was done on the due
/// date, evaluate again. Uses the real schedule engine, so every kind of
/// schedule is projected exactly as the app would remind about it.
pub fn upcoming(
    store: &Store,
    task: &Task,
    now: Timestamp,
    tz: &TimeZone,
    days: i64,
) -> Result<Vec<Date>> {
    let today = civil_date(now, tz);
    let horizon = today.checked_add(Span::new().days(days)).unwrap_or(today);
    let status = store.task_status(task, now)?;
    let mut out = Vec::new();
    let Some(w) = status.eval.window else {
        return Ok(out);
    };
    if !status.eval.state.is_live() {
        return Ok(out);
    }
    let mut due = w.due;
    let climate = store.fetch::<Property>(&task.property.to_string())?.climate;
    // Later occurrences: add pretend completions on each due date.
    let mut pretend: Vec<Timestamp> = store
        .effective_completions(task.id)?
        .iter()
        .map(|c| c.at)
        .collect();
    for _ in 0..60 {
        if due >= horizon {
            break;
        }
        out.push(due);
        if matches!(task.schedule, Schedule::OneOff { .. }) {
            break;
        }
        // Done at noon on the due date (or today, if it is overdue).
        let done_on = due.max(today);
        let Ok(at) = tz.to_timestamp(done_on.at(12, 0, 0, 0)) else {
            break;
        };
        pretend.push(at);
        let input = ScheduleInput {
            schedule: &task.schedule,
            window: task.window,
            start: task.start,
            assumed_last_done: None,
            completions: &pretend,
            snoozes: &[],
            readings: &[],
            climate: &climate,
            paused: false,
            not_applicable: false,
        };
        let e = evaluate(&input, at, tz);
        match e.window {
            Some(w) if w.due > due => due = w.due,
            _ => break,
        }
    }
    Ok(out)
}

/// One event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalEvent {
    /// Stable per task and day, so a newer file replaces rather than doubles.
    pub uid: String,
    pub date: Date,
    /// A picked time (P6); otherwise the event is all-day.
    pub time: Option<Time>,
    /// How long, for a timed event (at least 15 minutes).
    pub minutes: Option<u32>,
    pub summary: String,
    pub description: Option<String>,
    pub location: Option<String>,
}

impl CalEvent {
    pub fn uid_for(task: &str, date: Date) -> String {
        format!("{task}-{}@housewright", date.strftime("%Y%m%d"))
    }
}

/// RFC 5545 text: backslash, semicolon, comma and newline escaped; other
/// control characters dropped.
fn text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            // Unicode's own line and paragraph separators count as a line
            // break too, so no reader can take one for the end of a field.
            '\n' | '\u{2028}' | '\u{2029}' => out.push_str("\\n"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Lines longer than 75 octets are folded: CRLF then a space (RFC 5545
/// 3.1), never inside a character.
fn fold(line: &str, out: &mut String) {
    let mut used = 0;
    for c in line.chars() {
        let n = c.len_utf8();
        if used + n > 75 {
            out.push_str("\r\n ");
            used = 1;
        }
        out.push(c);
        used += n;
    }
    out.push_str("\r\n");
}

fn utc(t: Timestamp) -> String {
    t.strftime("%Y%m%dT%H%M%SZ").to_string()
}

/// The whole file. `name` is the calendar's name in apps that show one;
/// `stamp` is when it was made.
pub fn ics(name: &str, events: &[CalEvent], tz: &TimeZone, stamp: Timestamp) -> String {
    let mut out = String::new();
    let mut line = |s: String| fold(&s, &mut out);
    line("BEGIN:VCALENDAR".into());
    line("VERSION:2.0".into());
    line("PRODID:-//Housewright//Housewright//EN".into());
    line("CALSCALE:GREGORIAN".into());
    line("METHOD:PUBLISH".into());
    line(format!("X-WR-CALNAME:{}", text(name)));
    for e in events {
        line("BEGIN:VEVENT".into());
        line(format!("UID:{}", text(&e.uid)));
        line(format!("DTSTAMP:{}", utc(stamp)));
        match e
            .time
            .and_then(|t| tz.to_timestamp(e.date.to_datetime(t)).ok())
        {
            Some(start) => {
                let mins = i64::from(e.minutes.unwrap_or(30).max(15));
                let end = start
                    .checked_add(Span::new().minutes(mins))
                    .unwrap_or(start);
                line(format!("DTSTART:{}", utc(start)));
                line(format!("DTEND:{}", utc(end)));
            }
            None => {
                let next = e.date.checked_add(Span::new().days(1)).unwrap_or(e.date);
                line(format!("DTSTART;VALUE=DATE:{}", e.date.strftime("%Y%m%d")));
                line(format!("DTEND;VALUE=DATE:{}", next.strftime("%Y%m%d")));
                // An all-day job should not block the day as busy.
                line("TRANSP:TRANSPARENT".into());
            }
        }
        line(format!("SUMMARY:{}", text(&e.summary)));
        if let Some(d) = &e.description {
            line(format!("DESCRIPTION:{}", text(d)));
        }
        if let Some(l) = &e.location {
            line(format!("LOCATION:{}", text(l)));
        }
        line("END:VEVENT".into());
    }
    line("END:VCALENDAR".into());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::{date, time};

    fn ev(summary: &str, t: Option<Time>) -> CalEvent {
        CalEvent {
            uid: CalEvent::uid_for("t1", date(2026, 12, 5)),
            date: date(2026, 12, 5),
            time: t,
            minutes: Some(20),
            summary: summary.into(),
            description: Some("Hallway, upstairs.\nAbout 5 min.".into()),
            location: None,
        }
    }

    fn ny() -> TimeZone {
        TimeZone::get("America/New_York").unwrap()
    }

    #[test]
    fn an_all_day_job_by_default() {
        let s = ics(
            "Housewright",
            &[ev("Test the smoke alarm", None)],
            &ny(),
            Timestamp::from_second(1_800_000_000).unwrap(),
        );
        assert!(s.starts_with("BEGIN:VCALENDAR\r\n"));
        assert!(s.ends_with("END:VCALENDAR\r\n"));
        assert!(s.contains("DTSTART;VALUE=DATE:20261205\r\n"));
        assert!(s.contains("DTEND;VALUE=DATE:20261206\r\n"));
        assert!(s.contains("UID:t1-20261205@housewright\r\n"));
        assert!(s.contains("DESCRIPTION:Hallway\\, upstairs.\\nAbout 5 min.\r\n"));
        assert!(
            !s.contains("VALARM"),
            "the app reminds; the calendar must not nag too"
        );
        assert!(!s.contains("\n\n") && s.split("\r\n").all(|l| !l.contains('\n')));
    }

    #[test]
    fn a_picked_time_becomes_a_timed_event_in_utc() {
        let s = ics(
            "Housewright",
            &[ev("Clean the gutters", Some(time(10, 0, 0, 0)))],
            &ny(),
            Timestamp::from_second(1_800_000_000).unwrap(),
        );
        // 10:00 in New York on Dec 5 is 15:00 UTC; 20 minutes long.
        assert!(s.contains("DTSTART:20261205T150000Z\r\n"), "{s}");
        assert!(s.contains("DTEND:20261205T152000Z\r\n"), "{s}");
    }

    #[test]
    fn long_lines_fold_without_splitting_a_character() {
        let long = "Überprüfen ".repeat(20);
        let s = ics(
            "Housewright",
            &[ev(&long, None)],
            &ny(),
            Timestamp::from_second(1_800_000_000).unwrap(),
        );
        for l in s.split("\r\n") {
            assert!(l.len() <= 75, "{} octets: {l}", l.len());
        }
        let unfolded = s.replace("\r\n ", "");
        assert!(unfolded.contains(&format!("SUMMARY:{long}")));
    }

    #[test]
    fn hostile_text_stays_text() {
        let s = ics(
            "Housewright",
            &[ev("A;B,C\\D\r\nBEGIN:VEVENT", None)],
            &ny(),
            Timestamp::from_second(1_800_000_000).unwrap(),
        );
        assert!(
            s.contains("SUMMARY:A\\;B\\,C\\\\D\\nBEGIN:VEVENT\r\n"),
            "{s}"
        );
        // Unicode's line and paragraph separators are line breaks too.
        let s = ics(
            "Housewright",
            &[ev("A\u{2028}B\u{2029}C", None)],
            &ny(),
            Timestamp::from_second(1_800_000_000).unwrap(),
        );
        assert!(s.contains("SUMMARY:A\\nB\\nC\r\n"), "{s}");
        assert_eq!(s.matches("\r\nBEGIN:VEVENT\r\n").count(), 1);
    }
}
