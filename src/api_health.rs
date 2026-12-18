//! Tracks whether NVIDIA's API route works, so the tray can show when restores fall
//! back to the hotkey. Pure: time is passed in.
//!
//! Every real attempt updates the health. Besides that, a harmless probe (fetching the
//! Instant Replay session handle) runs once at startup and every few minutes while the
//! API is broken, but only while Instant Replay is on: then the probe just returns the
//! existing session and changes nothing.

use std::time::{Duration, Instant};

/// How often to re-check a broken API, so the tray recovers once NVIDIA works again.
pub const REPROBE_INTERVAL: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiHealth {
    /// Not tried yet.
    Unknown,
    Working,
    /// The last call failed: restores use the hotkey.
    Broken,
}

#[derive(Debug)]
pub struct HealthTracker {
    health: ApiHealth,
    last_probe: Option<Instant>,
}

impl Default for HealthTracker {
    fn default() -> Self {
        Self {
            health: ApiHealth::Unknown,
            last_probe: None,
        }
    }
}

impl HealthTracker {
    pub fn health(&self) -> ApiHealth {
        self.health
    }

    /// Records the outcome of any API call; returns the new health if it changed.
    pub fn record(&mut self, succeeded: bool) -> Option<ApiHealth> {
        let new = if succeeded { ApiHealth::Working } else { ApiHealth::Broken };
        (new != std::mem::replace(&mut self.health, new)).then_some(new)
    }

    /// Whether to run a probe now. Starts the probe's interval when it returns true.
    pub fn take_probe_slot(&mut self, now: Instant, replay_is_on: bool) -> bool {
        let due = match self.health {
            ApiHealth::Unknown => self.last_probe.is_none(),
            ApiHealth::Broken => self.last_probe.is_none_or(|t| now >= t + REPROBE_INTERVAL),
            ApiHealth::Working => false,
        };
        if due && replay_is_on {
            self.last_probe = Some(now);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probes_once_at_startup_but_only_while_replay_is_on() {
        let t0 = Instant::now();
        let mut tracker = HealthTracker::default();
        assert!(!tracker.take_probe_slot(t0, false));
        assert!(tracker.take_probe_slot(t0, true));
        assert!(!tracker.take_probe_slot(t0 + REPROBE_INTERVAL * 2, true), "unknown probes only once");
    }

    #[test]
    fn never_probes_a_working_api() {
        let t0 = Instant::now();
        let mut tracker = HealthTracker::default();
        tracker.record(true);
        assert!(!tracker.take_probe_slot(t0, true));
        assert!(!tracker.take_probe_slot(t0 + REPROBE_INTERVAL * 5, true));
    }

    #[test]
    fn reprobes_a_broken_api_on_an_interval() {
        let t0 = Instant::now();
        let mut tracker = HealthTracker::default();
        assert!(tracker.take_probe_slot(t0, true));
        assert_eq!(tracker.record(false), Some(ApiHealth::Broken));
        assert!(!tracker.take_probe_slot(t0 + REPROBE_INTERVAL / 2, true));
        assert!(tracker.take_probe_slot(t0 + REPROBE_INTERVAL, true));
    }

    #[test]
    fn record_reports_only_changes() {
        let mut tracker = HealthTracker::default();
        assert_eq!(tracker.record(true), Some(ApiHealth::Working));
        assert_eq!(tracker.record(true), None);
        assert_eq!(tracker.record(false), Some(ApiHealth::Broken));
        assert_eq!(tracker.health(), ApiHealth::Broken);
    }
}
