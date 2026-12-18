//! Per-hand OpenXR trigger edge gate (from docs/research/trigger.rs).
//! One gate per hand. Call reset on gameplay suspension even if sync stops.
#[derive(Default)]
pub struct Trigger {
    armed: bool,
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
    }

    /// Pass None for an inactive hand. Returns the press time in XrTime.
    pub fn sync(&mut self, sample: Option<Sample>) -> Option<i64> {
        let Some(state) = sample else {
            self.reset();
            return None;
        };
        let fire = self.armed && state.changed && state.down;
        self.armed = !state.down;
        fire.then_some(state.last_change_time)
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
    fn newer_timestamp_without_rising_edge_is_silent() {
        let mut hand = Trigger::default();
        hand.sync(Some(UP));
        assert_eq!(hand.sync(Some(Sample { last_change_time: 100, ..UP })), None);
    }
}
