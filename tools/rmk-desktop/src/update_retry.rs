//! Pure monotonic policy for automatic update-check retries, not installation.
use std::time::{Duration, Instant};

const OFFLINE_RETRY: Duration = Duration::from_secs(300);
const OTHER_WINDOW_RETRY: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Complete,
    Unavailable,
    InProgress,
    Disabled,
}

/// Translate the read-only CLI result into the only automatic retry cases.
/// An explicit opt-out always wins, including after a manual check fails.
pub fn outcome(status: Option<&str>, failed: bool, opted_out: bool) -> Outcome {
    if opted_out || status == Some("disabled") {
        return Outcome::Disabled;
    }
    if failed || status == Some("unavailable") {
        return Outcome::Unavailable;
    }
    if status == Some("in_progress") {
        return Outcome::InProgress;
    }
    Outcome::Complete
}

#[derive(Default)]
pub struct Retry {
    deadline: Option<Instant>,
}

impl Retry {
    pub fn completed(&mut self, outcome: Outcome, now: Instant) {
        self.deadline = match outcome {
            Outcome::Unavailable => Some(now + OFFLINE_RETRY),
            Outcome::InProgress => Some(now + OTHER_WINDOW_RETRY),
            Outcome::Complete | Outcome::Disabled => None,
        };
    }

    pub fn clear(&mut self) {
        self.deadline = None;
    }

    /// Returns true at most once per completed check. A hidden/unfocused
    /// window keeps the pending deadline, but never launches a background
    /// retry. The caller also prevents overlapping worker processes.
    pub fn take_due(&mut self, now: Instant, focused: bool) -> bool {
        if focused && self.deadline.is_some_and(|deadline| now >= deadline) {
            self.clear();
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_cli_result_classification() {
        assert_eq!(outcome(Some("cached"), false, false), Outcome::Complete);
        assert_eq!(outcome(Some("fresh"), false, false), Outcome::Complete);
        assert_eq!(outcome(None, false, false), Outcome::Complete);
        assert_eq!(outcome(Some("unavailable"), false, false), Outcome::Unavailable);
        assert_eq!(outcome(None, true, false), Outcome::Unavailable);
        assert_eq!(outcome(Some("in_progress"), false, false), Outcome::InProgress);
        assert_eq!(outcome(Some("disabled"), false, false), Outcome::Disabled);
        assert_eq!(outcome(None, true, true), Outcome::Disabled);
    }

    #[test]
    fn offline_retry_is_bounded_and_waits_for_focus() {
        let now = Instant::now();
        let mut retry = Retry::default();
        retry.completed(Outcome::Unavailable, now);
        for ms in 0..1000 {
            assert!(!retry.take_due(now + Duration::from_millis(ms), true));
        }
        assert!(!retry.take_due(now + OFFLINE_RETRY - Duration::from_millis(1), true));
        assert!(!retry.take_due(now + OFFLINE_RETRY, false));
        assert!(retry.take_due(now + OFFLINE_RETRY + Duration::from_secs(1), true));
        assert!(!retry.take_due(now + OFFLINE_RETRY + Duration::from_secs(1), true));
    }

    #[test]
    fn another_window_retries_once_after_ten_seconds() {
        let now = Instant::now();
        let mut retry = Retry::default();
        retry.completed(Outcome::InProgress, now);
        assert!(!retry.take_due(now + OTHER_WINDOW_RETRY - Duration::from_millis(1), true));
        assert!(retry.take_due(now + OTHER_WINDOW_RETRY, true));
        assert!(!retry.take_due(now + OTHER_WINDOW_RETRY, true));
    }

    #[test]
    fn success_disabled_and_explicit_check_cancel_old_deadlines() {
        let now = Instant::now();
        for outcome in [Outcome::Complete, Outcome::Disabled] {
            let mut retry = Retry::default();
            retry.completed(Outcome::Unavailable, now);
            retry.completed(outcome, now + Duration::from_secs(1));
            assert!(!retry.take_due(now + OFFLINE_RETRY, true));
        }
        let mut retry = Retry::default();
        retry.completed(Outcome::Unavailable, now);
        retry.clear();
        assert!(!retry.take_due(now + OFFLINE_RETRY, true));
    }
}
