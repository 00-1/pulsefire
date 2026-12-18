//! One gate per hand. Call reset on gameplay suspension even if sync stops.
#[derive(Default)]
pub struct Trigger {
    armed: bool,
    /// Last synced state was down (release detection).
    down: bool,
}

/// Edges seen by one sync, in raw XrTime.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edges {
    pub press: Option<i64>,
    pub release: Option<i64>,
}

/// An active Boolean action queried with a single hand's subaction path.
#[derive(Clone, Copy)]
pub struct Sample {
    pub down: bool,
    pub changed: bool,
    pub last_change_time: i64, // raw XrTime
}

impl Trigger {
    pub fn reset(&mut self) {
        self.armed = false;
        self.down = false;
    }

    /// Pass None for an inactive hand. Returns the press time in XrTime.
    pub fn sync(&mut self, sample: Option<Sample>) -> Option<i64> {
        self.sync_edges(sample).press
    }

    /// Press (armed rising edge) and release (falling edge after a synced
    /// down state) times. A press and release inside one sync shows only
    /// the release, as OpenXR reports the final state.
    pub fn sync_edges(&mut self, sample: Option<Sample>) -> Edges {
        let Some(state) = sample else {
            self.reset();
            return Edges::default();
        };
        let fire = self.armed && state.changed && state.down;
        let release = self.down && state.changed && !state.down;
        self.armed = !state.down;
        self.down = state.down;
        Edges { press: fire.then_some(state.last_change_time), release: release.then_some(state.last_change_time) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: Sample = Sample { down: false, changed: false, last_change_time: 0 };
    const PRESS: Sample = Sample { down: true, changed: true, last_change_time: 123 };
    const RELEASE: Sample = Sample { changed: true, last_change_time: 150, ..UP };

    #[test]
    fn independent_hands_and_repeated_reads() {
        let mut hands = [Trigger::default(), Trigger::default()];
        for hand in &mut hands {
            hand.sync(Some(UP));
            assert_eq!(hand.sync(Some(PRESS)), Some(123));
            assert_eq!(hand.sync(Some(PRESS)), None);
        }
        hands[1].sync(Some(RELEASE));
        assert_eq!(hands[1].sync(Some(Sample { last_change_time: 180, ..PRESS })), Some(180));
    }

    #[test]
    fn pause_without_sync_and_inactivity_both_require_release() {
        let mut hand = Trigger::default();
        hand.sync(Some(UP));
        hand.reset();
        assert_eq!(hand.sync(Some(PRESS)), None);
        hand.sync(Some(RELEASE));
        hand.sync(None);
        assert_eq!(hand.sync(Some(Sample { changed: false, ..PRESS })), None);
        assert_eq!(hand.sync(Some(RELEASE)), None);
        assert_eq!(hand.sync(Some(Sample { last_change_time: 200, ..PRESS })), Some(200));
    }

    #[test]
    fn releases_follow_a_synced_press_only() {
        let mut hand = Trigger::default();
        hand.sync(Some(UP));
        assert_eq!(hand.sync_edges(Some(PRESS)), Edges { press: Some(123), release: None });
        assert_eq!(hand.sync_edges(Some(Sample { changed: false, ..PRESS })), Edges::default());
        assert_eq!(hand.sync_edges(Some(RELEASE)), Edges { press: None, release: Some(150) });
        // A repeated read of the same release is not a second release.
        assert_eq!(hand.sync_edges(Some(RELEASE)), Edges::default());
        // Held across a pause: no release reported after the reset.
        hand.sync(Some(PRESS));
        hand.reset();
        assert_eq!(hand.sync_edges(Some(RELEASE)), Edges::default());
    }

    #[test]
    fn newer_timestamp_without_rising_edge_is_silent() {
        let mut hand = Trigger::default();
        hand.sync(Some(UP));
        assert_eq!(hand.sync(Some(Sample { last_change_time: 100, ..UP })), None);
    }
}
