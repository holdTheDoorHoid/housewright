//! When a device checks for recalls, and from where (D-154).
//!
//! A device whose household syncs asks its sync server's recall feed, as
//! often as is cheap (about hourly while the app runs). A device without
//! sync, or whose server has no feed, or whose server's copy has not been
//! refreshed for [`FEED_STALE_DAYS`], downloads from the CPSC itself, about
//! once a day. Pure: "now" is a parameter.

use serde::{Deserialize, Serialize};

const HOUR_MS: u64 = 60 * 60 * 1000;
const DAY_MS: u64 = 24 * HOUR_MS;

/// Ask the server's feed at most this often.
pub const FEED_EVERY_MS: u64 = HOUR_MS;
/// Download from the CPSC directly at most this often ("about daily"; a
/// little under a day, so a check at the same time each day is not
/// skipped).
pub const DIRECT_EVERY_MS: u64 = 20 * HOUR_MS;
/// A server that says it has no feed is asked again after this long.
pub const FEED_OFF_RETRY_MS: u64 = DAY_MS;
/// After this many days without fresh data from the feed, the device
/// fetches from the CPSC itself (and keeps asking the feed too).
pub const FEED_STALE_DAYS: u64 = 3;

/// What this device remembers about its checks (a device setting, never
/// synced).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckState {
    /// The feed's position.
    #[serde(default)]
    pub cursor: u64,
    /// When this device first asked the feed.
    #[serde(default)]
    pub feed_since_ms: Option<u64>,
    /// When the server last downloaded the list, as its last good page said.
    #[serde(default)]
    pub feed_fetched_ms: Option<u64>,
    /// The last time a feed page arrived and passed every check.
    #[serde(default)]
    pub feed_ok_ms: Option<u64>,
    /// The last time the feed was asked, whatever happened.
    #[serde(default)]
    pub feed_tried_ms: Option<u64>,
    /// The server said it does not serve a recall feed.
    #[serde(default)]
    pub feed_off: bool,
    /// The last problem with the feed, in plain words.
    #[serde(default)]
    pub feed_error: Option<String>,
    /// The last time a direct download from the CPSC finished.
    #[serde(default)]
    pub direct_ms: Option<u64>,
}

/// Why the device fetches from the CPSC itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectReason {
    /// This household does not sync.
    NoSync,
    /// The sync server does not serve a recall feed.
    FeedOff,
    /// The feed has not had fresh data for [`FEED_STALE_DAYS`].
    FeedStale,
}

/// What to do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckPlan {
    /// Ask the sync server's feed now.
    pub feed: bool,
    /// Download from the CPSC is needed (the reason), whether or not it is
    /// due now.
    pub direct_reason: Option<DirectReason>,
    /// Download from the CPSC now.
    pub direct: bool,
}

fn older(now: u64, then: Option<u64>, by: u64) -> bool {
    then.is_none_or(|t| now.saturating_sub(t) >= by)
}

/// Whether the feed's data is stale: the server's last download (or, before
/// any, this device's first question) is more than [`FEED_STALE_DAYS`] old.
pub fn feed_stale(now_ms: u64, s: &CheckState) -> bool {
    match s.feed_fetched_ms.or(s.feed_since_ms) {
        Some(t) => now_ms.saturating_sub(t) > FEED_STALE_DAYS * DAY_MS,
        None => false,
    }
}

/// Decide. `force` is "Check now" (or the first check after switching on):
/// everything that applies runs, whatever the time since the last check.
pub fn plan(now_ms: u64, sync_set_up: bool, s: &CheckState, force: bool) -> CheckPlan {
    let feed = sync_set_up
        && if s.feed_off {
            force || older(now_ms, s.feed_tried_ms, FEED_OFF_RETRY_MS)
        } else {
            force || older(now_ms, s.feed_tried_ms, FEED_EVERY_MS)
        };
    let direct_reason = if !sync_set_up {
        Some(DirectReason::NoSync)
    } else if s.feed_off {
        Some(DirectReason::FeedOff)
    } else if feed_stale(now_ms, s) {
        Some(DirectReason::FeedStale)
    } else {
        None
    };
    let direct = direct_reason.is_some() && (force || older(now_ms, s.direct_ms, DIRECT_EVERY_MS));
    CheckPlan {
        feed,
        direct_reason,
        direct,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    #[test]
    fn without_sync_the_device_fetches_about_daily() {
        let s = CheckState::default();
        let p = plan(NOW, false, &s, false);
        assert!(!p.feed && p.direct);
        assert_eq!(p.direct_reason, Some(DirectReason::NoSync));
        let s = CheckState {
            direct_ms: Some(NOW - 2 * HOUR_MS),
            ..Default::default()
        };
        assert!(!plan(NOW, false, &s, false).direct);
        assert!(plan(NOW, false, &s, true).direct);
        let s = CheckState {
            direct_ms: Some(NOW - 21 * HOUR_MS),
            ..Default::default()
        };
        assert!(plan(NOW, false, &s, false).direct);
    }

    #[test]
    fn with_a_fresh_feed_only_the_feed_is_asked_hourly() {
        let s = CheckState {
            feed_since_ms: Some(NOW - 10 * DAY_MS),
            feed_fetched_ms: Some(NOW - 2 * HOUR_MS),
            feed_ok_ms: Some(NOW - 30 * 60 * 1000),
            feed_tried_ms: Some(NOW - 30 * 60 * 1000),
            ..Default::default()
        };
        let p = plan(NOW, true, &s, false);
        assert!(!p.feed && !p.direct && p.direct_reason.is_none());
        let s = CheckState {
            feed_tried_ms: Some(NOW - 61 * 60 * 1000),
            ..s
        };
        let p = plan(NOW, true, &s, false);
        assert!(p.feed && !p.direct);
    }

    #[test]
    fn a_stale_feed_falls_back_to_the_cpsc() {
        // The server's last download was four days ago (it is failing, or
        // the server is unreachable): fetch directly, keep asking the feed.
        let s = CheckState {
            feed_since_ms: Some(NOW - 30 * DAY_MS),
            feed_fetched_ms: Some(NOW - 4 * DAY_MS),
            feed_tried_ms: Some(NOW - 2 * HOUR_MS),
            ..Default::default()
        };
        let p = plan(NOW, true, &s, false);
        assert!(p.feed && p.direct);
        assert_eq!(p.direct_reason, Some(DirectReason::FeedStale));
        // Two days: still trusted.
        let s = CheckState {
            feed_fetched_ms: Some(NOW - 2 * DAY_MS),
            ..s
        };
        assert!(plan(NOW, true, &s, false).direct_reason.is_none());
        // Never answered, first asked four days ago.
        let s = CheckState {
            feed_since_ms: Some(NOW - 4 * DAY_MS),
            feed_tried_ms: Some(NOW - 2 * HOUR_MS),
            ..Default::default()
        };
        assert_eq!(
            plan(NOW, true, &s, false).direct_reason,
            Some(DirectReason::FeedStale)
        );
        // First question ever: ask the feed, do not fetch directly yet.
        let p = plan(NOW, true, &CheckState::default(), true);
        assert!(p.feed && !p.direct);
    }

    #[test]
    fn a_server_without_a_feed_means_direct_and_a_daily_retry() {
        let s = CheckState {
            feed_off: true,
            feed_tried_ms: Some(NOW - 2 * HOUR_MS),
            ..Default::default()
        };
        let p = plan(NOW, true, &s, false);
        assert!(!p.feed && p.direct);
        assert_eq!(p.direct_reason, Some(DirectReason::FeedOff));
        let s = CheckState {
            feed_tried_ms: Some(NOW - 25 * HOUR_MS),
            ..s
        };
        assert!(plan(NOW, true, &s, false).feed);
    }
}
