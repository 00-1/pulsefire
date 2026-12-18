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

/// Which buttons fire (SETTINGS > FIRE, GAME_DESIGN §7 Input).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FireMode {
    #[default]
    Trigger,
    Grip,
    /// Either button: the hand is down while either is down.
    Both,
}

impl FireMode {
    /// From the `Key::FireButton` setting value (0 trigger, 1 grip, 2 both).
    pub fn from_setting(v: i32) -> FireMode {
        match v {
            1 => FireMode::Grip,
            2 => FireMode::Both,
            _ => FireMode::Trigger,
        }
    }

    /// The sample one hand's gate sees, from the trigger and grip actions
    /// (None = inactive). `was_down` is the gate's last synced state
    /// ([`Trigger::down`]).
    ///
    /// BOTH ORs the buttons. The OR changes when it differs from the gate's
    /// last state, so pressing the second button while the first is held
    /// fires nothing, and the hand releases only when both are up. A press
    /// takes the earliest press time among the buttons that went down this
    /// sync, and a release takes the latest release time.
    pub fn sample(self, trigger: Option<Sample>, grip: Option<Sample>, was_down: bool) -> Option<Sample> {
        match self {
            FireMode::Trigger => trigger,
            // A controller profile with no squeeze (khr/simple_controller)
            // fires with its select button rather than not at all: menus
            // click only through shots, so GRIP could not be switched back.
            FireMode::Grip => grip.or(trigger),
            FireMode::Both => {
                if trigger.is_none() && grip.is_none() {
                    return None;
                }
                let parts = [trigger, grip];
                let parts = parts.iter().flatten();
                let down = parts.clone().any(|s| s.down);
                // Activity changes can flip the OR without a timed edge.
                // Keep the held state, but never borrow a stale timestamp.
                let moved = parts.filter(|s| s.changed && s.down == down).map(|s| s.last_change_time);
                let edge = if down { moved.min() } else { moved.max() };
                Some(Sample { down, changed: down != was_down && edge.is_some(), last_change_time: edge.unwrap_or(0) })
            }
        }
    }
}

/// How far before the previous sync an edge may be stamped (XrTime ns).
/// A press reaches the runtime some ms after it happened, so its estimated
/// time can fall before a sync that did not see it yet; OpenXR keeps at
/// least 50 ms of pose history, which bounds what the aim lookup can use.
pub const EDGE_SLACK_NS: i64 = 50_000_000;

/// Keep an edge time inside the interval this sync covers:
/// `[prev_sync - EDGE_SLACK_NS, sync]` (`sync - 2 * EDGE_SLACK_NS` on the
/// first sync). OpenXR does not promise `lastChangeTime` precision, and a
/// runtime that leaves it unset (0) or stale would otherwise produce a shot
/// that is judged far too early or dropped as older than the arming time.
/// Returns the time and whether it was moved.
pub fn sane_time(t: i64, prev_sync: Option<i64>, sync: i64) -> (i64, bool) {
    let lo = match prev_sync {
        Some(p) if p <= sync => p - EDGE_SLACK_NS,
        _ => sync - 2 * EDGE_SLACK_NS,
    };
    // Poll time is the observation we actually have. Backdating an
    // unknown edge to lo would add a systematic early bias.
    let c = if t == 0 || t < lo || t > sync { sync } else { t };
    (c, c != t)
}

impl Edges {
    /// [`sane_time`] on both edges; also returns how many were moved.
    pub fn sane(self, prev_sync: Option<i64>, sync: i64) -> (Edges, u32) {
        let mut moved = 0;
        let mut fix = |t: Option<i64>| {
            t.map(|t| {
                let (c, m) = sane_time(t, prev_sync, sync);
                moved += u32::from(m);
                c
            })
        };
        let e = Edges { press: fix(self.press), release: fix(self.release) };
        (e, moved)
    }
}

impl Trigger {
    /// Last synced state was down.
    pub fn down(&self) -> bool {
        self.down
    }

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
    #[test]
    fn edge_times_stay_inside_the_sync_interval() {
        const MS: i64 = 1_000_000;
        let (prev, now) = (Some(1_000 * MS), 1_011 * MS);
        // A normal edge between the syncs, and one stamped a little before
        // the previous sync (input transport delay), are kept.
        assert_eq!(sane_time(1_005 * MS, prev, now), (1_005 * MS, false));
        assert_eq!(sane_time(980 * MS, prev, now), (980 * MS, false));
        // Unset (0), stale or future times are pulled into the interval.
        assert_eq!(sane_time(0, prev, now), (now, true));
        assert_eq!(sane_time(2_000 * MS, prev, now), (now, true));
        assert_eq!(sane_time(949 * MS, prev, now), (now, true));
        assert_eq!(sane_time(950 * MS, prev, now), (950 * MS, false));
        assert_eq!(sane_time(0, None, 10 * MS), (10 * MS, true));
        // First sync, or a previous sync after this one: a 100 ms window.
        assert_eq!(sane_time(0, None, now), (now, true));
        assert_eq!(sane_time(0, Some(now + 1), now), (now, true));
        let (e, n) = Edges { press: Some(0), release: Some(1_005 * MS) }.sane(prev, now);
        assert_eq!((e.press, e.release, n), (Some(now), Some(1_005 * MS), 1));
        assert_eq!(Edges::default().sane(prev, now), (Edges::default(), 0));
    }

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

    fn sample(down: bool, changed: bool, t: i64) -> Option<Sample> {
        Some(Sample { down, changed, last_change_time: t })
    }

    #[test]
    fn single_button_modes_pass_their_button_through() {
        let (t, g) = (sample(true, true, 10), sample(false, false, 5));
        assert_eq!(FireMode::Trigger.sample(t, g, false).map(|s| s.last_change_time), Some(10));
        assert_eq!(FireMode::Grip.sample(t, g, false).map(|s| s.down), Some(false));
        assert_eq!(FireMode::Grip.sample(t, None, false).map(|s| s.last_change_time), Some(10), "no squeeze on the profile: the trigger fires");
        assert!(FireMode::Grip.sample(None, None, false).is_none(), "both inactive: an inactive hand");
        assert_eq!(FireMode::from_setting(0), FireMode::Trigger);
        assert_eq!(FireMode::from_setting(1), FireMode::Grip);
        assert_eq!(FireMode::from_setting(2), FireMode::Both);
        assert_eq!(FireMode::from_setting(9), FireMode::Trigger);
    }

    /// Drives one gate in BOTH mode through (trigger, grip) samples.
    fn both(gate: &mut Trigger, t: Option<Sample>, g: Option<Sample>) -> Edges {
        let s = FireMode::Both.sample(t, g, gate.down());
        gate.sync_edges(s)
    }

    #[test]
    fn both_fires_on_either_button_once_per_hold() {
        let mut gate = Trigger::default();
        let up = sample(false, false, 0);
        both(&mut gate, up, up);
        // Grip press fires with the grip's time.
        assert_eq!(both(&mut gate, up, sample(true, true, 100)), Edges { press: Some(100), release: None });
        // Trigger joins while grip is held: no second shot.
        assert_eq!(both(&mut gate, sample(true, true, 120), sample(true, false, 100)), Edges::default());
        // Grip lets go, trigger still held: no release.
        assert_eq!(both(&mut gate, sample(true, false, 120), sample(false, true, 140)), Edges::default());
        // Trigger lets go: release at the trigger's time.
        assert_eq!(both(&mut gate, sample(false, true, 160), sample(false, false, 140)), Edges { press: None, release: Some(160) });
        // Both pressed in one sync: the earlier press time.
        assert_eq!(both(&mut gate, sample(true, true, 210), sample(true, true, 200)), Edges { press: Some(200), release: None });
        // Both released in one sync: the later release time.
        assert_eq!(both(&mut gate, sample(false, true, 250), sample(false, true, 260)), Edges { press: None, release: Some(260) });
    }

    #[test]
    fn both_after_a_reset_needs_every_button_up() {
        let mut gate = Trigger::default();
        let up = sample(false, false, 0);
        both(&mut gate, up, up);
        both(&mut gate, sample(true, true, 100), up);
        gate.reset();
        // Trigger still held from before the pause, grip pressed: nothing.
        assert_eq!(both(&mut gate, sample(true, false, 100), sample(true, true, 300)), Edges::default());
        assert_eq!(both(&mut gate, sample(false, true, 320), sample(true, false, 300)), Edges::default());
        assert_eq!(both(&mut gate, up, sample(false, true, 340)), Edges { press: None, release: Some(340) });
        assert_eq!(both(&mut gate, sample(true, true, 400), up), Edges { press: Some(400), release: None });
        // A missing grip counts as up.
        assert_eq!(both(&mut gate, sample(false, true, 420), None), Edges { press: None, release: Some(420) });
        assert!(FireMode::Both.sample(None, None, false).is_none());
    }

    #[test]
    fn both_activity_changes_do_not_replay_old_edges() {
        let mut gate = Trigger::default();
        let up = sample(false, false, 10);
        both(&mut gate, up, up);
        assert_eq!(both(&mut gate, up, sample(true, true, 100)).press, Some(100));
        assert_eq!(both(&mut gate, up, None), Edges::default());
        assert!(!gate.down());
        assert_eq!(both(&mut gate, up, sample(true, false, 100)), Edges::default());
        assert!(gate.down());
        assert_eq!(both(&mut gate, up, sample(false, true, 600)).release, Some(600));
        assert_eq!(both(&mut gate, up, sample(true, true, 700)).press, Some(700));
    }

    #[test]
    fn newer_timestamp_without_rising_edge_is_silent() {
        let mut hand = Trigger::default();
        hand.sync(Some(UP));
        assert_eq!(hand.sync(Some(Sample { last_change_time: 100, ..UP })), None);
    }
}
