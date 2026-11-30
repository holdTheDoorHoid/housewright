//! How thorough the household's plan is (D-325; Tody's best-liked setting in
//! the feature review): one choice that stretches or tightens every
//! recurring interval that still follows the recommendation.
//!
//! - Relaxed: 1.5 times as long between jobs; Thorough: 0.75 times.
//! - Only "every N" schedules (fixed or floating) change. Seasonal, monthly-
//!   on-a-weekday and usage-based schedules follow the season or the meter.
//! - Life-safety tasks never change (P9: their intervals come from safety
//!   standards).
//! - An interval the person set themselves is never touched: a task is
//!   rescaled only while its schedule equals the recommendation at some
//!   level, so a hand-made "every 7 weeks" stays.
//!
//! Pure functions; the API applies them.

use serde::{Deserialize, Serialize};

use crate::priority::PriorityClass;
use crate::schedule::{Interval, Schedule, Unit};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Intensity {
    Relaxed,
    #[default]
    Standard,
    Thorough,
}

impl Intensity {
    pub const ALL: [Intensity; 3] = [Intensity::Relaxed, Intensity::Standard, Intensity::Thorough];

    /// How much longer (or shorter) the time between jobs is.
    pub fn factor(self) -> f64 {
        match self {
            Intensity::Relaxed => 1.5,
            Intensity::Standard => 1.0,
            Intensity::Thorough => 0.75,
        }
    }
}

/// One interval at a level: whole units, at least one; years are scaled in
/// months (18 months, not "2 years").
pub fn scale_interval(i: Interval, level: Intensity) -> Interval {
    if level == Intensity::Standard {
        return i;
    }
    let (n, unit) = match i.unit {
        Unit::Year => (i.n * 12, Unit::Month),
        u => (i.n, u),
    };
    let scaled = ((f64::from(n) * level.factor()).round() as u32).max(1);
    Interval::new(scaled, unit)
}

/// The schedule at a level, or `None` when this kind of schedule does not
/// scale.
pub fn scale(s: &Schedule, level: Intensity) -> Option<Schedule> {
    match s {
        Schedule::Fixed { every, anchor } => Some(Schedule::Fixed {
            every: scale_interval(*every, level),
            anchor: *anchor,
        }),
        Schedule::Floating { every } => Some(Schedule::Floating {
            every: scale_interval(*every, level),
        }),
        _ => None,
    }
}

/// What a task's schedule should become at `level`: `None` to leave it
/// alone (life safety, a schedule that does not scale, or one the person
/// set themselves).
pub fn rescale(
    current: &Schedule,
    recommended: &Schedule,
    priority: PriorityClass,
    level: Intensity,
) -> Option<Schedule> {
    if priority == PriorityClass::LifeSafety {
        return None;
    }
    let at_some_level = Intensity::ALL
        .iter()
        .any(|l| scale(recommended, *l).as_ref() == Some(current));
    if !at_some_level {
        return None;
    }
    let want = scale(recommended, level)?;
    (want != *current).then_some(want)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floating(n: u32, unit: Unit) -> Schedule {
        Schedule::Floating {
            every: Interval::new(n, unit),
        }
    }

    #[test]
    fn intervals_scale_in_whole_units_and_years_in_months() {
        assert_eq!(
            scale_interval(Interval::days(90), Intensity::Relaxed),
            Interval::days(135)
        );
        assert_eq!(
            scale_interval(Interval::days(90), Intensity::Thorough),
            Interval::new(68, Unit::Day)
        );
        assert_eq!(
            scale_interval(Interval::new(1, Unit::Year), Intensity::Relaxed),
            Interval::new(18, Unit::Month)
        );
        assert_eq!(
            scale_interval(Interval::new(1, Unit::Year), Intensity::Thorough),
            Interval::new(9, Unit::Month)
        );
        assert_eq!(
            scale_interval(Interval::new(1, Unit::Week), Intensity::Thorough),
            Interval::new(1, Unit::Week)
        );
        assert_eq!(
            scale_interval(Interval::new(6, Unit::Month), Intensity::Standard),
            Interval::new(6, Unit::Month)
        );
    }

    #[test]
    fn only_tasks_still_following_the_recommendation_change() {
        let rec = floating(90, Unit::Day);
        // At the recommendation: relaxed stretches it.
        assert_eq!(
            rescale(&rec, &rec, PriorityClass::Efficiency, Intensity::Relaxed),
            Some(floating(135, Unit::Day))
        );
        // From relaxed back to standard.
        assert_eq!(
            rescale(
                &floating(135, Unit::Day),
                &rec,
                PriorityClass::Efficiency,
                Intensity::Standard
            ),
            Some(rec.clone())
        );
        // A hand-made interval is never touched.
        assert_eq!(
            rescale(
                &floating(7, Unit::Week),
                &rec,
                PriorityClass::Efficiency,
                Intensity::Relaxed
            ),
            None
        );
        // Life safety never changes.
        assert_eq!(
            rescale(&rec, &rec, PriorityClass::LifeSafety, Intensity::Relaxed),
            None
        );
        // Already right: nothing to write.
        assert_eq!(
            rescale(&rec, &rec, PriorityClass::Efficiency, Intensity::Standard),
            None
        );
    }
}
