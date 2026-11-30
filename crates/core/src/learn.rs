//! Learn the interval (D-340): after Done, an optional "was it due?" and,
//! when two answers in a row point the same way, a suggested new interval
//! that the person accepts or turns down. Nothing changes by itself.
//!
//! - Only "every N" schedules (fixed or floating), never life safety (P9).
//! - Answers count only since the person last decided on a suggestion, so a
//!   turned-down suggestion is not offered again until two new answers agree.
//!
//! Pure functions; the store collects the answers.

use serde::{Deserialize, Serialize};

use crate::priority::PriorityClass;
use crate::schedule::{Interval, Schedule, Unit};

/// The answer to "was it due?".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WasDue {
    /// It could have waited.
    CouldWait,
    AboutRight,
    /// It should have been done sooner.
    Overdue,
}

/// How many answers in a row it takes.
pub const IN_A_ROW: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    pub every: Interval,
    /// Longer between jobs (`false`: sooner).
    pub longer: bool,
    /// How many answers in a row it rests on.
    pub answers: usize,
}

/// Whether a task is asked "was it due?" at all.
pub fn asks(schedule: &Schedule, priority: PriorityClass) -> bool {
    priority != PriorityClass::LifeSafety && interval_of(schedule).is_some()
}

pub fn interval_of(s: &Schedule) -> Option<Interval> {
    match s {
        Schedule::Fixed { every, .. } | Schedule::Floating { every } => Some(*every),
        _ => None,
    }
}

/// One step longer (1.25 times) or sooner (0.8 times), always by at least
/// one whole unit; years are stepped in months. `None` when it cannot get
/// any sooner.
pub fn step(i: Interval, longer: bool) -> Option<Interval> {
    let (n, unit) = match i.unit {
        Unit::Year => (i.n * 12, Unit::Month),
        u => (i.n, u),
    };
    let f = if longer { 1.25 } else { 0.8 };
    let mut m = (f64::from(n) * f).round() as u32;
    if longer {
        m = m.max(n + 1);
    } else {
        if n <= 1 {
            return None;
        }
        m = m.min(n - 1).max(1);
    }
    // Back to years when it comes out whole ("2 years", not "24 months").
    Some(if i.unit == Unit::Year && m.is_multiple_of(12) {
        Interval::new(m / 12, Unit::Year)
    } else {
        Interval::new(m, unit)
    })
}

/// The suggestion for a task, from its answers since the last decision
/// (oldest first).
pub fn suggest(
    schedule: &Schedule,
    priority: PriorityClass,
    answers: &[WasDue],
) -> Option<Suggestion> {
    if !asks(schedule, priority) || answers.len() < IN_A_ROW {
        return None;
    }
    let last = &answers[answers.len() - IN_A_ROW..];
    let longer = if last.iter().all(|a| *a == WasDue::CouldWait) {
        true
    } else if last.iter().all(|a| *a == WasDue::Overdue) {
        false
    } else {
        return None;
    };
    let every = step(interval_of(schedule)?, longer)?;
    Some(Suggestion {
        every,
        longer,
        answers: IN_A_ROW,
    })
}

/// The schedule with a new interval (same kind, same anchor).
pub fn with_interval(s: &Schedule, every: Interval) -> Option<Schedule> {
    match s {
        Schedule::Fixed { anchor, .. } => Some(Schedule::Fixed {
            every,
            anchor: *anchor,
        }),
        Schedule::Floating { .. } => Some(Schedule::Floating { every }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use WasDue::*;

    fn floating(i: Interval) -> Schedule {
        Schedule::Floating { every: i }
    }

    #[test]
    fn steps_are_whole_units_and_at_least_one() {
        assert_eq!(step(Interval::months(3), true), Some(Interval::months(4)));
        assert_eq!(step(Interval::months(3), false), Some(Interval::months(2)));
        assert_eq!(step(Interval::days(90), true), Some(Interval::days(113)));
        assert_eq!(step(Interval::days(90), false), Some(Interval::days(72)));
        assert_eq!(step(Interval::weeks(1), true), Some(Interval::weeks(2)));
        assert_eq!(step(Interval::days(1), false), None);
        assert_eq!(step(Interval::years(1), true), Some(Interval::months(15)));
        assert_eq!(step(Interval::years(1), false), Some(Interval::months(10)));
        assert_eq!(
            step(Interval::new(10, Unit::Year), false),
            Some(Interval::years(8))
        );
    }

    #[test]
    fn two_in_a_row_suggest_and_mixed_answers_do_not() {
        let s = floating(Interval::months(3));
        let e = PriorityClass::Efficiency;
        assert_eq!(suggest(&s, e, &[CouldWait]), None);
        assert_eq!(
            suggest(&s, e, &[Overdue, CouldWait, CouldWait]),
            Some(Suggestion {
                every: Interval::months(4),
                longer: true,
                answers: 2
            })
        );
        assert_eq!(
            suggest(&s, e, &[Overdue, Overdue]).map(|x| (x.every, x.longer)),
            Some((Interval::months(2), false))
        );
        assert_eq!(suggest(&s, e, &[CouldWait, AboutRight]), None);
        assert_eq!(suggest(&s, e, &[AboutRight, AboutRight]), None);
    }

    #[test]
    fn never_for_life_safety_or_seasonal() {
        let s = floating(Interval::months(3));
        assert_eq!(
            suggest(&s, PriorityClass::LifeSafety, &[CouldWait, CouldWait]),
            None
        );
        assert!(!asks(&s, PriorityClass::LifeSafety));
        let seasonal = Schedule::Seasonal {
            season: crate::schedule::Season::Autumn,
        };
        assert!(!asks(&seasonal, PriorityClass::Efficiency));
    }
}
