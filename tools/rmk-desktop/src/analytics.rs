//! Local, session-only summaries derived from status the selected owner
//! already reports. This module never observes keypresses or matrix state.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const MAX_SAMPLE_GAP: Duration = Duration::from_millis(600);

#[derive(Default)]
pub(crate) struct LayerUsage {
    session: Option<String>,
    last_sample: Option<Instant>,
    last_layer: Option<usize>,
    observed: Duration,
    by_layer: BTreeMap<usize, Duration>,
    missed_intervals: u64,
}

impl LayerUsage {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    /// Attribute only short gaps between foreground observations to the last
    /// reported layer. Long gaps are dropped so sleep or stalls never become
    /// invented keyboard use.
    pub(crate) fn observe(&mut self, session: Option<&str>, layer: Option<usize>, now: Instant) {
        let Some(session) = session else {
            self.last_sample = None;
            self.last_layer = None;
            self.session = None;
            return;
        };

        if self.session.as_deref() != Some(session) {
            self.reset();
            self.session = Some(session.to_owned());
            self.last_sample = Some(now);
            self.last_layer = layer;
            return;
        }

        if let Some(previous) = self.last_sample {
            let elapsed = now.saturating_duration_since(previous);
            if elapsed <= MAX_SAMPLE_GAP {
                if let Some(previous_layer) = self.last_layer {
                    *self.by_layer.entry(previous_layer).or_default() += elapsed;
                    self.observed += elapsed;
                }
            } else {
                self.missed_intervals += 1;
            }
        }
        self.last_sample = Some(now);
        self.last_layer = layer;
    }

    pub(crate) fn observed(&self) -> Duration {
        self.observed
    }

    pub(crate) fn layer(&self, index: usize) -> Duration {
        self.by_layer.get(&index).copied().unwrap_or_default()
    }

    pub(crate) fn missed_intervals(&self) -> u64 {
        self.missed_intervals
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates_only_short_intervals_for_the_previously_reported_layer() {
        let start = Instant::now();
        let mut usage = LayerUsage::default();
        usage.observe(Some("owner-a:1"), Some(0), start);
        usage.observe(Some("owner-a:1"), Some(0), start + Duration::from_millis(150));
        usage.observe(Some("owner-a:1"), Some(1), start + Duration::from_millis(300));
        usage.observe(Some("owner-a:1"), Some(1), start + Duration::from_millis(450));
        usage.observe(Some("owner-a:1"), Some(1), start + Duration::from_millis(600));

        assert_eq!(usage.layer(0), Duration::from_millis(300));
        assert_eq!(usage.layer(1), Duration::from_millis(300));
        assert_eq!(usage.observed(), Duration::from_millis(600));
    }

    #[test]
    fn long_stalls_and_session_changes_do_not_inflate_the_summary() {
        let start = Instant::now();
        let mut usage = LayerUsage::default();
        usage.observe(Some("owner-a:1"), Some(0), start);
        usage.observe(Some("owner-a:1"), Some(0), start + Duration::from_secs(5));
        assert_eq!(usage.observed(), Duration::ZERO);
        assert_eq!(usage.missed_intervals(), 1);

        usage.observe(Some("owner-b:2"), Some(3), start + Duration::from_secs(5));
        assert_eq!(usage.missed_intervals(), 0);
        assert_eq!(usage.layer(0), Duration::ZERO);
        usage.observe(Some("owner-b:2"), Some(3), start + Duration::from_secs(5) + Duration::from_millis(200));
        assert_eq!(usage.layer(3), Duration::from_millis(200));
    }

    #[test]
    fn missing_layer_and_disconnect_are_not_counted() {
        let start = Instant::now();
        let mut usage = LayerUsage::default();
        usage.observe(Some("owner-a:1"), Some(2), start);
        usage.observe(Some("owner-a:1"), None, start + Duration::from_millis(200));
        usage.observe(None, None, start + Duration::from_millis(400));
        assert_eq!(usage.layer(2), Duration::from_millis(200));
        assert_eq!(usage.observed(), Duration::from_millis(200));
    }
}
