//! Local, session-only summaries derived from status the selected owner
//! already reports. This module never observes keypresses or matrix state.
use std::collections::{BTreeMap,BTreeSet};
use std::time::{Duration, Instant};

const MAX_SAMPLE_GAP: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ActivityTime {
    pub(crate) typing: Duration,
    pub(crate) idle: Duration,
    pub(crate) unclassified: Duration,
}

impl ActivityTime {
    fn add(&mut self, activity: Activity, duration: Duration) {
        match activity {
            Activity::Typing => self.typing += duration,
            Activity::Idle => self.idle += duration,
            Activity::Unclassified => self.unclassified += duration,
        }
    }

    pub(crate) fn total(self) -> Duration {
        self.typing + self.idle + self.unclassified
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Activity {
    Typing,
    Idle,
    Unclassified,
}

impl Activity {
    fn from_status(wpm: Option<u16>, sleeping: Option<bool>) -> Self {
        if sleeping == Some(true) || wpm == Some(0) {
            Self::Idle
        } else if wpm.is_some_and(|value| value > 0) {
            Self::Typing
        } else {
            Self::Unclassified
        }
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum LayerRarity {NotObserved,ReportedOnly,Insufficient, Rare,Observed}
impl LayerRarity{
    pub(crate) fn label(self)->&'static str{match self{
        Self::NotObserved=>"Not observed in this sampled window",
        Self::ReportedOnly=>"Reported, no timed sample",
        Self::Insufficient=>"Short sample · no rarity estimate",
        Self::Rare=>"Rarely active · ≤5% sampled time",
        Self::Observed=>"Observed active layer",
    }}
}
#[derive(Default)]
pub(crate) struct LayerUsage {
    session: Option<String>,
    last_sample: Option<Instant>,
    last_layer: Option<usize>,
    last_activity: Option<Activity>,
    by_layer: BTreeMap<usize, ActivityTime>,
    reported_layers:BTreeSet<usize>,
    total: ActivityTime,
    missed_intervals: u64,
}

impl LayerUsage {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    /// Attribute only short gaps between foreground observations to the last
    /// reported layer and its last activity class. Long gaps are dropped so
    /// sleep or stalls never become invented keyboard use.
    pub(crate) fn observe(
        &mut self,
        session: Option<&str>,
        layer: Option<usize>,
        wpm: Option<u16>,
        sleeping: Option<bool>,
        now: Instant,
    ) {
        let Some(session) = session else {
            self.last_sample = None;
            self.last_layer = None;
            self.last_activity = None;
            self.session = None;
            return;
        };

        if self.session.as_deref() != Some(session) {
            self.reset();
            self.session = Some(session.to_owned());
            self.last_sample = Some(now);
            self.last_layer = layer;
            if let Some(layer)=layer{self.reported_layers.insert(layer);}
            self.last_activity = Some(Activity::from_status(wpm, sleeping));
            return;
        }

        if let Some(previous) = self.last_sample {
            let elapsed = now.saturating_duration_since(previous);
            if elapsed <= MAX_SAMPLE_GAP {
                if let (Some(previous_layer), Some(previous_activity)) = (self.last_layer, self.last_activity) {
                    self.by_layer.entry(previous_layer).or_default().add(previous_activity, elapsed);
                    self.total.add(previous_activity, elapsed);
                }
            } else {
                self.missed_intervals += 1;
            }
        }
        self.last_sample = Some(now);
        self.last_layer = layer;
        if let Some(layer)=layer{self.reported_layers.insert(layer);}
        self.last_activity = Some(Activity::from_status(wpm, sleeping));
    }

    pub(crate) fn observed(&self) -> Duration {
        self.total.total()
    }

    pub(crate) fn layer(&self, index: usize) -> ActivityTime {
        self.by_layer.get(&index).copied().unwrap_or_default()
    }

    pub(crate) fn rarity(&self,index:usize)->LayerRarity{
        let elapsed=self.layer(index).total();
        if !self.reported_layers.contains(&index){return LayerRarity::NotObserved}
        if elapsed.is_zero(){return LayerRarity::ReportedOnly}
        let total=self.observed();
        // Rarity is active-layer time, not presses. Never infer a low-use
        // percentage from a very short sampled window.
        if total<Duration::from_secs(10){return LayerRarity::Insufficient}
        if elapsed.as_secs_f64()/total.as_secs_f64()<=0.05{LayerRarity::Rare}else{LayerRarity::Observed}
    }

    pub(crate) fn typing(&self) -> Duration {
        self.total.typing
    }

    pub(crate) fn idle(&self) -> Duration {
        self.total.idle
    }

    pub(crate) fn unclassified(&self) -> Duration {
        self.total.unclassified
    }

    pub(crate) fn missed_intervals(&self) -> u64 {
        self.missed_intervals
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_typing_and_idle_to_the_previous_layer_sample() {
        let start = Instant::now();
        let mut usage = LayerUsage::default();
        usage.observe(Some("owner-a:1"), Some(0), Some(12), Some(false), start);
        usage.observe(Some("owner-a:1"), Some(0), Some(0), Some(false), start + Duration::from_millis(150));
        usage.observe(Some("owner-a:1"), Some(1), Some(0), Some(false), start + Duration::from_millis(300));
        usage.observe(Some("owner-a:1"), Some(1), Some(6), Some(false), start + Duration::from_millis(450));
        usage.observe(Some("owner-a:1"), Some(1), Some(6), Some(false), start + Duration::from_millis(600));

        assert_eq!(usage.layer(0).typing, Duration::from_millis(150));
        assert_eq!(usage.layer(0).idle, Duration::from_millis(150));
        assert_eq!(usage.layer(1).idle, Duration::from_millis(150));
        assert_eq!(usage.layer(1).typing, Duration::from_millis(150));
        assert_eq!(usage.typing(), Duration::from_millis(300));
        assert_eq!(usage.idle(), Duration::from_millis(300));
        assert_eq!(usage.observed(), Duration::from_millis(600));
    }

    #[test]
    fn sleeping_status_counts_as_idle_and_missing_activity_is_unclassified() {
        let start = Instant::now();
        let mut usage = LayerUsage::default();
        usage.observe(Some("owner-a:1"), Some(0), None, Some(true), start);
        usage.observe(Some("owner-a:1"), Some(1), None, Some(true), start + Duration::from_millis(150));
        usage.observe(Some("owner-a:1"), Some(1), None, Some(false), start + Duration::from_millis(300));
        usage.observe(Some("owner-a:1"), Some(1), None, Some(false), start + Duration::from_millis(450));

        assert_eq!(usage.idle(), Duration::from_millis(300));
        assert_eq!(usage.unclassified(), Duration::from_millis(150));
        assert_eq!(usage.layer(1).unclassified, Duration::from_millis(150));
    }

    #[test]
    fn long_stalls_and_session_changes_do_not_inflate_the_summary() {
        let start = Instant::now();
        let mut usage = LayerUsage::default();
        usage.observe(Some("owner-a:1"), Some(0), Some(3), Some(false), start);
        usage.observe(Some("owner-a:1"), Some(0), Some(0), Some(false), start + Duration::from_secs(5));
        assert_eq!(usage.observed(), Duration::ZERO);
        assert_eq!(usage.missed_intervals(), 1);

        usage.observe(Some("owner-b:2"), Some(3), Some(1), Some(false), start + Duration::from_secs(5));
        assert_eq!(usage.missed_intervals(), 0);
        assert_eq!(usage.layer(0), ActivityTime::default());
        usage.observe(Some("owner-b:2"), Some(3), Some(1), Some(false), start + Duration::from_secs(5) + Duration::from_millis(200));
        assert_eq!(usage.layer(3).typing, Duration::from_millis(200));
    }

    #[test]
    fn rarity_distinguishes_absent_reports_short_samples_and_low_share(){
        let start=Instant::now();let mut usage=LayerUsage::default();
        usage.observe(Some("board:1"),Some(0),Some(3),Some(false),start);
        assert_eq!(usage.rarity(0),LayerRarity::ReportedOnly);
        assert_eq!(usage.rarity(1),LayerRarity::NotObserved);
        usage.observe(Some("board:1"),Some(0),Some(3),Some(false),start+Duration::from_millis(100));
        assert_eq!(usage.rarity(0),LayerRarity::Insufficient);
        for i in 1..=100{
            usage.observe(Some("board:1"),Some(if i==1{1}else{0}),Some(3),Some(false),start+Duration::from_millis(100+i*150));
        }
        assert_eq!(usage.rarity(1),LayerRarity::Rare);
        assert_eq!(usage.rarity(0),LayerRarity::Observed);
        assert_eq!(usage.rarity(2),LayerRarity::NotObserved);
        usage.observe(Some("board:1"),Some(2),None,None,start+Duration::from_secs(18));
        assert_eq!(usage.rarity(2),LayerRarity::ReportedOnly);
        usage.observe(Some("board:2"),Some(4),None,None,start+Duration::from_secs(20));
        assert_eq!(usage.rarity(0),LayerRarity::NotObserved);
    }
    #[test]
    fn missing_layer_and_disconnect_are_not_counted() {
        let start = Instant::now();
        let mut usage = LayerUsage::default();
        usage.observe(Some("owner-a:1"), Some(2), Some(0), Some(false), start);
        usage.observe(Some("owner-a:1"), None, Some(0), Some(false), start + Duration::from_millis(200));
        usage.observe(None, None, None, None, start + Duration::from_millis(400));
        assert_eq!(usage.layer(2).idle, Duration::from_millis(200));
        assert_eq!(usage.observed(), Duration::from_millis(200));
    }
}
