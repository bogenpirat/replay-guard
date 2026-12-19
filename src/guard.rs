//! Decides when to turn Instant Replay back on. Pure: time is passed in.
//!
//! Attempts only happen while the last known state is "off" (the shortcut they press is a
//! toggle, so acting on an unknown or "on" state could switch recording off). Automatic
//! attempts additionally require that NVIDIA itself switched recording off for
//! protected content; a user's own "off" is left alone.

use std::time::{Duration, Instant};

use crate::log_parse::{OffReason, ReplayState};

/// Quiet time after a window or title change before retrying, so switching
/// around inside the bank site does not trigger a burst of attempts.
pub const SETTLE_DELAY: Duration = Duration::from_secs(3);
/// Retry interval when no window changes are seen at all.
pub const FALLBACK_INTERVAL: Duration = Duration::from_secs(60);
/// Minimum time between two automatic attempts.
pub const MIN_ATTEMPT_GAP: Duration = Duration::from_secs(10);
/// How long to wait for NVIDIA to log the result of an attempt.
pub const CONFIRM_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Nothing,
    TurnOn,
}

/// What the tray shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Unknown,
    On,
    OffByUser,
    WaitingToRestore,
    Paused,
}

#[derive(Debug, Default)]
pub struct Guard {
    state: Option<ReplayState>,
    paused: bool,
    off_since: Option<Instant>,
    last_attempt: Option<Instant>,
    awaiting_until: Option<Instant>,
    window_changed_at: Option<Instant>,
}

impl Guard {
    pub fn observe(&mut self, state: ReplayState, now: Instant) {
        self.state = Some(state);
        self.awaiting_until = None;
        self.window_changed_at = None;
        self.off_since = match state {
            ReplayState::On => None,
            ReplayState::Off(_) => Some(now),
        };
    }

    /// Reconciles with NVIDIA's saved Instant Replay switch, which also covers what the log
    /// never mentions (the service restores the switch silently when it starts). The log stays
    /// the only source of *why* it is off, so an agreeing switch keeps the logged reason, and a
    /// disagreeing one yields `On` or an off with unknown reason: never a reason to restore.
    /// Returns the new state if it changed.
    pub fn sync_switch(&mut self, switch_on: bool, now: Instant) -> Option<ReplayState> {
        let agrees = match self.state {
            Some(ReplayState::On) => switch_on,
            Some(ReplayState::Off(_)) => !switch_on,
            None => false,
        };
        if agrees {
            return None;
        }
        let state = if switch_on {
            ReplayState::On
        } else {
            ReplayState::Off(OffReason::Unknown)
        };
        self.observe(state, now);
        Some(state)
    }

    pub fn window_changed(&mut self, now: Instant) {
        if self.is_waiting_to_restore() {
            self.window_changed_at = Some(now);
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.window_changed_at = None;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn state(&self) -> Option<ReplayState> {
        self.state
    }

    pub fn status(&self) -> Status {
        match self.state {
            _ if self.paused => Status::Paused,
            None => Status::Unknown,
            Some(ReplayState::On) => Status::On,
            Some(ReplayState::Off(OffReason::ProtectedContent)) => Status::WaitingToRestore,
            Some(ReplayState::Off(_)) => Status::OffByUser,
        }
    }

    /// The user asked to turn it on now: allowed from any known "off" state, even when paused.
    pub fn retry_now(&mut self, now: Instant) -> Action {
        if matches!(self.state, Some(ReplayState::Off(_))) && !self.is_awaiting(now) {
            self.start_attempt(now)
        } else {
            Action::Nothing
        }
    }

    /// Called periodically (about once a second).
    pub fn tick(&mut self, now: Instant) -> Action {
        if self.awaiting_until.is_some_and(|until| now >= until) {
            self.awaiting_until = None;
        }
        if self.paused || !self.is_waiting_to_restore() || self.is_awaiting(now) {
            return Action::Nothing;
        }
        let gap_ok = self.last_attempt.is_none_or(|t| now >= t + MIN_ATTEMPT_GAP);
        let window_settled = self
            .window_changed_at
            .is_some_and(|t| now >= t + SETTLE_DELAY);
        let fallback_due = self
            .last_attempt
            .max(self.off_since)
            .is_some_and(|t| now >= t + FALLBACK_INTERVAL);
        if gap_ok && (window_settled || fallback_due) {
            self.start_attempt(now)
        } else {
            Action::Nothing
        }
    }

    fn start_attempt(&mut self, now: Instant) -> Action {
        self.last_attempt = Some(now);
        self.awaiting_until = Some(now + CONFIRM_TIMEOUT);
        self.window_changed_at = None;
        Action::TurnOn
    }

    fn is_awaiting(&self, now: Instant) -> bool {
        self.awaiting_until.is_some_and(|until| now < until)
    }

    fn is_waiting_to_restore(&self) -> bool {
        self.state == Some(ReplayState::Off(OffReason::ProtectedContent))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AUTO_OFF: ReplayState = ReplayState::Off(OffReason::ProtectedContent);
    const USER_OFF: ReplayState = ReplayState::Off(OffReason::User);

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    /// Ticks once a second from `from` to `to` (inclusive); returns the offsets that attempted.
    fn attempts(guard: &mut Guard, t0: Instant, from: u64, to: u64) -> Vec<u64> {
        (from..=to)
            .filter(|&s| guard.tick(t0 + secs(s)) == Action::TurnOn)
            .collect()
    }

    #[test]
    fn never_attempts_when_state_is_unknown_on_or_user_off() {
        let t0 = Instant::now();
        for state in [
            None,
            Some(ReplayState::On),
            Some(USER_OFF),
            Some(ReplayState::Off(OffReason::Unknown)),
        ] {
            let mut guard = Guard::default();
            if let Some(state) = state {
                guard.observe(state, t0);
            }
            guard.window_changed(t0);
            assert!(attempts(&mut guard, t0, 0, 300).is_empty(), "{state:?}");
        }
    }

    #[test]
    fn attempts_shortly_after_a_window_change() {
        let t0 = Instant::now();
        let mut guard = Guard::default();
        guard.observe(AUTO_OFF, t0);
        guard.window_changed(t0 + secs(20));
        assert_eq!(attempts(&mut guard, t0, 0, 25), [23]);
    }

    #[test]
    fn falls_back_to_a_slow_timer_without_window_changes() {
        let t0 = Instant::now();
        let mut guard = Guard::default();
        guard.observe(AUTO_OFF, t0);
        assert_eq!(attempts(&mut guard, t0, 0, 60), [60]);
        // Still on the bank page: NVIDIA turns it off again right after.
        guard.observe(ReplayState::On, t0 + secs(61));
        guard.observe(AUTO_OFF, t0 + secs(62));
        assert_eq!(attempts(&mut guard, t0, 61, 125), [122]);
    }

    #[test]
    fn waits_for_confirmation_and_respects_minimum_gap() {
        let t0 = Instant::now();
        let mut guard = Guard::default();
        guard.observe(AUTO_OFF, t0);
        guard.window_changed(t0);
        assert_eq!(attempts(&mut guard, t0, 0, 3), [3]);
        // No confirmation yet; more window changes must not cause another attempt too soon.
        guard.window_changed(t0 + secs(4));
        assert_eq!(attempts(&mut guard, t0, 4, 12), Vec::<u64>::new());
        assert_eq!(attempts(&mut guard, t0, 13, 13), [13]);
    }

    #[test]
    fn confirmation_ends_the_attempt() {
        let t0 = Instant::now();
        let mut guard = Guard::default();
        guard.observe(AUTO_OFF, t0);
        guard.window_changed(t0);
        assert_eq!(attempts(&mut guard, t0, 0, 3), [3]);
        guard.observe(ReplayState::On, t0 + secs(4));
        assert_eq!(guard.status(), Status::On);
        assert!(attempts(&mut guard, t0, 4, 300).is_empty());
    }

    #[test]
    fn user_turning_it_off_after_auto_off_stops_retries() {
        let t0 = Instant::now();
        let mut guard = Guard::default();
        guard.observe(AUTO_OFF, t0);
        guard.observe(USER_OFF, t0 + secs(1));
        guard.window_changed(t0 + secs(2));
        assert!(attempts(&mut guard, t0, 0, 300).is_empty());
        assert_eq!(guard.status(), Status::OffByUser);
    }

    #[test]
    fn pause_blocks_automatic_attempts_but_not_manual_ones() {
        let t0 = Instant::now();
        let mut guard = Guard::default();
        guard.observe(AUTO_OFF, t0);
        guard.set_paused(true);
        guard.window_changed(t0);
        assert!(attempts(&mut guard, t0, 0, 300).is_empty());
        assert_eq!(guard.status(), Status::Paused);
        assert_eq!(guard.retry_now(t0 + secs(301)), Action::TurnOn);
        assert_eq!(
            guard.retry_now(t0 + secs(302)),
            Action::Nothing,
            "still awaiting confirmation"
        );
    }

    #[test]
    fn manual_retry_never_attempts_when_on_or_unknown() {
        let t0 = Instant::now();
        let mut guard = Guard::default();
        assert_eq!(guard.retry_now(t0), Action::Nothing);
        guard.observe(ReplayState::On, t0);
        assert_eq!(guard.retry_now(t0), Action::Nothing);
        guard.observe(USER_OFF, t0);
        assert_eq!(guard.retry_now(t0), Action::TurnOn);
    }

    #[test]
    fn switch_settles_an_unknown_state() {
        let t0 = Instant::now();
        let mut guard = Guard::default();
        assert_eq!(guard.sync_switch(true, t0), Some(ReplayState::On));
        assert_eq!(guard.status(), Status::On);

        let mut guard = Guard::default();
        assert_eq!(
            guard.sync_switch(false, t0),
            Some(ReplayState::Off(OffReason::Unknown))
        );
        assert!(
            attempts(&mut guard, t0, 0, 300).is_empty(),
            "an unexplained off is left alone"
        );
    }

    #[test]
    fn agreeing_switch_keeps_the_logged_reason() {
        let t0 = Instant::now();
        let mut guard = Guard::default();
        guard.observe(AUTO_OFF, t0);
        assert_eq!(guard.sync_switch(false, t0 + secs(1)), None);
        assert_eq!(guard.status(), Status::WaitingToRestore);
        assert_eq!(
            attempts(&mut guard, t0, 0, 60),
            [60],
            "restore timing is not reset"
        );

        let mut guard = Guard::default();
        guard.observe(ReplayState::On, t0);
        assert_eq!(guard.sync_switch(true, t0), None);
    }

    #[test]
    fn disagreeing_switch_wins_without_inventing_a_reason() {
        let t0 = Instant::now();
        let mut guard = Guard::default();
        guard.observe(ReplayState::On, t0);
        assert_eq!(
            guard.sync_switch(false, t0),
            Some(ReplayState::Off(OffReason::Unknown))
        );
        assert!(attempts(&mut guard, t0, 0, 300).is_empty());

        // The switch saw the restore before its log line arrived: that confirms it.
        let mut guard = Guard::default();
        guard.observe(AUTO_OFF, t0);
        guard.window_changed(t0);
        assert_eq!(attempts(&mut guard, t0, 0, 3), [3]);
        assert_eq!(guard.sync_switch(true, t0 + secs(4)), Some(ReplayState::On));
        assert!(attempts(&mut guard, t0, 4, 300).is_empty());
    }

    #[test]
    fn status_reflects_state() {
        let t0 = Instant::now();
        let mut guard = Guard::default();
        assert_eq!(guard.status(), Status::Unknown);
        guard.observe(AUTO_OFF, t0);
        assert_eq!(guard.status(), Status::WaitingToRestore);
    }
}
