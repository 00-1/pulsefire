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

    /// How far the hand's fire button is pulled, from the trigger's and the
    /// grip's depth (None = inactive), by the same rules as [`FireMode::sample`].
    pub fn depth(self, trigger: Option<f32>, grip: Option<f32>) -> f32 {
        match self {
            FireMode::Trigger => trigger,
            FireMode::Grip => grip.or(trigger),
            FireMode::Both => trigger.into_iter().chain(grip).reduce(f32::max),
        }
        .unwrap_or(0.0)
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

/// A face button's press on the monotonic clock. Unlike a shot
/// ([`sane_time`]) a doubtful time leans early: the caller ignores presses
/// from before a panel was seen, and one it cannot place must not count as
/// the newest. A late report keeps to the start of this sync's interval, an
/// unset time (0) to the previous sync, or the start of the interval on the
/// first.
pub fn press_ns(edge: i64, xr_to_mono: Option<i64>, prev_sync: Option<i64>, synced_ns: i64) -> i64 {
    let Some(o) = xr_to_mono else { return synced_ns };
    let sync = synced_ns - o;
    let prev = prev_sync.filter(|&p| p <= sync);
    let lo = prev.map_or(sync - 2 * EDGE_SLACK_NS, |p| p - EDGE_SLACK_NS);
    o + if edge == 0 { prev.unwrap_or(lo) } else { edge.clamp(lo, sync) }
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

/// Fraction of the fire point the pull must fall back to before it counts as
/// released: a finger easing off during a hold does not drop it.
const RELEASE_AT: f32 = 0.6;
/// The fire point compared with the runtime's while PULL is AUTO.
const SHADOW_POINT: f32 = 0.20;
/// Longest time the movement between two syncs is spread over, so a late
/// sync cannot backdate a press by more than a 90 Hz frame or so.
const MAX_SPREAD_NS: i64 = 12_000_000;
/// Presses per line of [`Lead`] statistics.
const LEAD_PRESSES: u32 = 16;

/// One hand's analog button after a sync: how far it is pulled (0-1) and
/// when that last changed (raw XrTime).
#[derive(Clone, Copy, Debug)]
pub struct Analog {
    pub value: f32,
    pub last_change_time: i64,
}

/// Turns an analog pull into press and release edges at our own fire point.
///
/// OpenXR leaves the point where a boolean action flips to the runtime. Here
/// the crossing time is interpolated between the last sync's value and this
/// one, since `lastChangeTime` of a moving analog value is only the time of
/// its newest reading.
#[derive(Default)]
struct Pull {
    // None until the first active reading. A pull can be active even
    // without the XR clock mapping needed for interpolation.
    down: Option<bool>,
    /// Last sync (XrTime) and the value it read.
    last: Option<(i64, Analog)>,
    /// Last distinct reading moved toward the next edge (up while
    /// released, down while held). Duplicate polls preserve this evidence.
    approaching: bool,
}

impl Pull {
    fn observe(&mut self, a: Analog, point: f32) -> Sample {
        let down = if self.down == Some(true) { a.value > point * RELEASE_AT } else { a.value >= point };
        // A returning action may already be held. The digital fallback
        // or the other button in BOTH may have kept the gate armed.
        let changed = self.down.replace(down).is_some_and(|was| down != was);
        Sample { down, changed, last_change_time: a.last_change_time }
    }

    fn sync(&mut self, a: Analog, sync: i64, point: f32) -> Sample {
        let Sample { down, changed, .. } = self.observe(a, point);
        let (t, corrected) = sane_time(a.last_change_time, self.last.map(|l| l.0), sync);
        // On a moving pull the previous value predates the poll that saw it.
        // Even both readings can predate that poll. Only trust a short,
        // advancing pair inside the edge history. A resting value has no
        // known start of motion, so keep the last-sync estimate there.
        let mut time = t;
        if let Some((prev, last)) = self.last {
            let at = last.last_change_time;
            let advancing = !corrected && sync >= prev && t > at;
            if changed && !corrected && last.value != a.value {
                let moving = self.approaching && advancing && t.saturating_sub(at) <= MAX_SPREAD_NS
                    && !sane_time(at, Some(prev), sync).1;
                let start = if moving { at } else { prev };
                if t > start {
                    let level = if down { point } else { point * RELEASE_AT };
                    let after = ((a.value - level) / (a.value - last.value)).clamp(0.0, 1.0);
                    time -= ((t - start).min(MAX_SPREAD_NS) as f64 * f64::from(after)) as i64;
                }
            }
            self.approaching = if a.value == last.value && t == at {
                self.approaching && !corrected && sync >= prev
            } else {
                advancing && if down { a.value < last.value } else { a.value > last.value }
            };
        }
        self.last = Some((sync, a));
        Sample { down, changed, last_change_time: time }
    }
}

/// How much sooner our fire point is crossed than the runtime's.
#[derive(Default)]
struct Lead {
    waiting_for_release: bool,
    ours: Option<i64>,
    runtimes: Option<i64>,
    presses: u32,
    sum_ns: i64,
    /// Smallest pull read when the runtime had just called it a press.
    at: Option<f32>,
}

impl Lead {
    fn interrupt(&mut self) {
        self.ours = None;
        self.runtimes = None;
        self.waiting_for_release = true;
    }

    /// Returns a log line every [`LEAD_PRESSES`] presses, once the trigger is
    /// let go: the caller still has to fire the press, and the log can wait.
    fn sync(&mut self, ours: Sample, runtimes: Sample, value: f32, point: f32) -> Option<String> {
        if self.waiting_for_release {
            self.waiting_for_release = ours.down || runtimes.down;
            return None;
        }
        if ours.changed && ours.down {
            self.ours = Some(ours.last_change_time);
        }
        if runtimes.changed && runtimes.down {
            self.runtimes = Some(runtimes.last_change_time);
            self.at = Some(self.at.map_or(value, |v| v.min(value)));
        }
        if let (Some(o), Some(r)) = (self.ours, self.runtimes) {
            (self.ours, self.runtimes) = (None, None);
            self.presses += 1;
            self.sum_ns += r - o;
        }
        if !ours.down && !runtimes.down {
            // A pull that only one of the two called a press.
            (self.ours, self.runtimes) = (None, None);
        }
        if self.presses < LEAD_PRESSES || ours.down || runtimes.down {
            return None;
        }
        let ms = self.sum_ns as f64 / f64::from(self.presses) / 1e6;
        let line = format!("fire point {:.0}%: {:.1} ms before the runtime's, which is at {:.0}% or less", point * 100.0, ms, self.at.unwrap_or(0.0) * 100.0);
        *self = Lead::default();
        Some(line)
    }
}

/// One hand's fire buttons, trigger then grip, with our own fire point.
#[derive(Default)]
pub struct FireReader {
    pulls: [Pull; 2],
    lead: Lead,
}

impl FireReader {
    /// The samples for [`FireMode::sample`]. `point` None, or a profile with
    /// no analog value, leaves the runtime's buttons as they are. Also
    /// returns a line for the log now and then.
    pub fn read(&mut self, point: Option<f32>, buttons: [Option<Sample>; 2], analog: [Option<Analog>; 2], sync: Option<i64>) -> ([Option<Sample>; 2], Option<String>) {
        let (mut out, mut line) = (buttons, None);
        for i in 0..2 {
            let (Some(a), Some(sync)) = (analog[i], sync) else {
                if i == 0 {
                    self.lead.interrupt();
                }
                let pull = &mut self.pulls[i];
                if let (Some(a), Some(p)) = (analog[i], point) {
                    // No XR time conversion. Keep the threshold, hysteresis
                    // and raw pose time. The host judges at this poll.
                    pull.last = None;
                    pull.approaching = false;
                    out[i] = Some(pull.observe(a, p));
                } else {
                    *pull = Pull::default();
                }
                continue;
            };
            let p = point.unwrap_or(SHADOW_POINT);
            let prev = self.pulls[i].last.map(|l| l.0);
            let ours = self.pulls[i].sync(a, sync, p);
            if i == 0 {
                // A corrected time is useful for gameplay but would bias
                // the comparison. Skip this pull on either bad timestamp.
                let bad = |s: Sample, t| s.changed && s.down && sane_time(t, prev, sync).1;
                match buttons[i] {
                    Some(b) if prev.is_some() && !bad(ours, a.last_change_time) && !bad(b, b.last_change_time) => {
                        line = self.lead.sync(ours, b, a.value, p);
                    }
                    Some(b) if !ours.down && !b.down => self.lead.waiting_for_release = false,
                    _ => self.lead.interrupt(),
                }
            }
            if point.is_some() {
                out[i] = Some(ours);
            }
        }
        (out, line)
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
    fn a_button_press_it_cannot_place_leans_early() {
        const MS: i64 = 1_000_000;
        // XR runs 500 ms behind; synced at 1000 (XR 500), before that at XR 489.
        let at = |edge, prev| press_ns(edge, Some(500 * MS), prev, 1000 * MS);
        let prev = Some(489 * MS);
        assert_eq!(at(495 * MS, prev), 995 * MS);
        assert_eq!(at(0, prev), 989 * MS, "unset: not newer than the previous sync");
        assert_eq!(at(400 * MS, prev), 939 * MS, "late: the start of the interval");
        assert_eq!(at(520 * MS, prev), 1000 * MS, "never in the future");
        assert_eq!(at(0, None), 900 * MS, "unset on the first sync: the start of the interval");
        assert_eq!(at(0, Some(600 * MS)), 900 * MS, "a previous sync after this one says nothing");
        assert_eq!(press_ns(495 * MS, None, prev, 1000 * MS), 1000 * MS);
    }

    #[test]
    fn depth_follows_the_buttons_that_fire() {
        use super::FireMode::{Both, Grip, Trigger};
        assert_eq!([Trigger, Grip, Both].map(|m| m.depth(Some(0.2), Some(0.7))), [0.2, 0.7, 0.7]);
        assert_eq!([Trigger, Grip, Both].map(|m| m.depth(Some(0.2), None)), [0.2; 3]);
        assert_eq!(Both.depth(None, None), 0.0);
    }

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

    const MS: i64 = 1_000_000;

    fn analog(value: f32, ms: i64) -> Analog {
        Analog { value, last_change_time: ms * MS }
    }

    #[test]
    fn pull_fires_at_its_point_with_the_crossing_time() {
        let mut p = Pull::default();
        assert!(!p.sync(analog(0.0, 0), 1000 * MS, 0.2).down);
        // 0 to 0.5 between 1000 and 1010 ms: 0.2 is crossed at 1004.
        let s = p.sync(analog(0.5, 1010), 1011 * MS, 0.2);
        assert!(s.down && s.changed);
        assert!((s.last_change_time - 1004 * MS).abs() < MS / 100, "{}", s.last_change_time);
        assert!(!p.sync(analog(1.0, 1020), 1022 * MS, 0.2).changed);
        // Easing off above the release point (0.12) keeps it down.
        assert!(p.sync(analog(0.15, 1030), 1033 * MS, 0.2).down);
        let s = p.sync(analog(0.0, 1041), 1044 * MS, 0.2);
        assert!(!s.down && s.changed);
        // Falling from 0.15 at 1030 to zero at 1041 crosses 0.12 at 1032.2.
        assert!((s.last_change_time - 1032_200_000).abs() < 10);

        // Same interval from rest still uses the last observation.
        let mut resting = Pull::default();
        resting.sync(analog(1.0, 1020), 1022 * MS, 0.2);
        resting.sync(analog(0.15, 1030), 1031 * MS, 0.2);
        resting.sync(analog(0.15, 1032), 1033 * MS, 0.2);
        let s = resting.sync(analog(0.0, 1041), 1044 * MS, 0.2);
        assert!(!s.down && s.changed);
        assert!((1033 * MS..1041 * MS).contains(&s.last_change_time));
        // Chatter around the point: no second press until it was released.
        assert!(p.sync(analog(0.21, 1050), 1055 * MS, 0.2).changed);
        for (i, v) in [0.19, 0.21, 0.18, 0.22].into_iter().enumerate() {
            let t = 1060 + 11 * i as i64;
            assert!(!p.sync(analog(v, t), (t + 1) * MS, 0.2).changed);
        }
    }

    #[test]
    fn moving_pull_uses_sample_time_even_when_polls_repeat() {
        // A linear pull crosses 25% at 1004 ms. At 48 kHz the old
        // estimate was up to 192 frames late once the first poll hit 1008.
        for lag in 0_i64..=10 {
            for poll in [2, 4, 8] {
                let mut p = Pull::default();
                let mut read = |v, stamp, now: i64| p.sync(analog(v, stamp), (now + lag) * MS, 0.25);
                read(0.0, 992, 992);
                for dt in (0..8).step_by(poll) {
                    assert!(!read(0.125, 1000, 1000 + dt).changed);
                }
                let edge = read(0.375, 1008, 1008);
                assert!(edge.changed && edge.down);
                assert_eq!(edge.last_change_time, 1004 * MS);
            }
        }
    }

    #[test]
    fn release_phase_does_not_move_the_hold_boundary() {
        // 50% PULL releases at 30%. With a repeated poll as late as
        // 1008 the old estimate could add 4 ms (192 frames at 48 kHz).
        for lag in 0..=11 {
            for period in [2, 4, 8] {
                let mut p = Pull::default();
                p.sync(analog(0.8, 992), (992 + lag) * MS, 0.5);
                for dt in (0..8).step_by(period) {
                    assert!(p.sync(analog(0.4, 1000), (1000 + lag + dt) * MS, 0.5).down);
                }
                let edge = p.sync(analog(0.2, 1008), (1008 + lag) * MS, 0.5);
                assert!(edge.changed && !edge.down);
                assert!((edge.last_change_time - 1004 * MS).abs() < 10);
            }
        }
    }

    #[test]
    fn moving_pull_requires_a_recent_uninterrupted_rise() {
        for (v, stamp) in [(0.125, 0), (0.125, 1011), (0.125, 980), (0.25, 1000), (0.3, 1000)] {
            let mut p = Pull::default();
            p.sync(analog(v, 970), 1002 * MS, 0.375);
            p.sync(analog(0.25, stamp), 1004 * MS, 0.375);
            let edge = p.sync(analog(0.5, 1008), 1010 * MS, 0.375);
            assert_eq!(edge.last_change_time, 1006 * MS);
        }
    }

    #[test]
    fn undated_pull_edges_stay_at_the_observation_time() {
        for stamp in [0, 900, 1030] {
            let mut p = Pull::default();
            p.sync(analog(0.0, 1000), 1000 * MS, 0.2);
            let press = p.sync(analog(1.0, stamp), 1010 * MS, 0.2);
            let release = p.sync(analog(0.0, stamp), 1020 * MS, 0.2);
            assert!(press.down && press.changed && !release.down && release.changed);
            assert_eq!((press.last_change_time, release.last_change_time), (1010 * MS, 1020 * MS));
        }
    }

    #[test]
    fn pull_without_conversion_keeps_the_fire_point_across_clock_recovery() {
        let (mut reader, mut gate) = (FireReader::default(), Trigger::default());
        let mut read = |value, at, sync| {
            let a = Some(analog(value, at));
            let (b, line) = reader.read(Some(0.2), [Some(UP); 2], [None, a], sync);
            assert!(line.is_none());
            gate.sync_edges(FireMode::Grip.sample(b[0], b[1], gate.down()))
        };
        assert_eq!(read(0.5, 990, None), Edges::default(), "held on return");
        assert_eq!(read(0.0, 994, None).release, Some(994 * MS));
        assert_eq!(read(0.25, 998, None).press, Some(998 * MS));
        assert_eq!(read(0.15, 1002, None), Edges::default(), "above release");
        assert_eq!(read(0.1, 1006, Some(1007 * MS)).release, Some(1006 * MS));
    }

    #[test]
    fn pull_edge_times_stay_bounded() {
        // A late sync backdates by MAX_SPREAD_NS at most.
        let mut p = Pull::default();
        p.sync(analog(0.0, 0), 1000 * MS, 0.2);
        let s = p.sync(analog(1.0, 1200), 1200 * MS, 0.2);
        assert!((1188 * MS..1200 * MS).contains(&s.last_change_time));
        // No earlier sync, unset or stale time: the sync's own.
        assert_eq!(Pull::default().sync(analog(0.9, 0), 50 * MS, 0.2).last_change_time, 50 * MS);
        // Stamped before the last sync (transport delay): kept.
        let mut p = Pull::default();
        p.sync(analog(0.1, 990), 1000 * MS, 0.2);
        assert_eq!(p.sync(analog(0.9, 995), 1011 * MS, 0.2).last_change_time, 995 * MS);
    }

    #[test]
    fn reader_leaves_auto_and_digital_buttons_alone() {
        let up = Some(UP);
        let mut r = FireReader::default();
        let sync = Some(1000 * MS);
        // AUTO: 0.5 is past our shadow point, but the runtime says up.
        assert!(!r.read(None, [up, None], [Some(analog(0.5, 999)), None], sync).0[0].unwrap().down);
        let mut r = FireReader::default();
        let (s, _) = r.read(Some(0.35), [up, up], [Some(analog(0.5, 999)), Some(analog(0.1, 999))], sync);
        assert!(s[0].unwrap().down && !s[1].unwrap().down);
        // No analog value (select/click): the button still fires.
        assert!(r.read(Some(0.35), [Some(PRESS), None], [None, None], sync).0[0].unwrap().down);
    }

    #[test]
    fn a_pull_held_through_a_reset_does_not_fire() {
        let (mut r, mut gate) = (FireReader::default(), Trigger::default());
        let mut feed = |v: f32, ms: i64| {
            let (s, _) = r.read(Some(0.2), [Some(UP), None], [Some(analog(v, ms)), None], Some((ms + 1) * MS));
            gate.sync_edges(FireMode::Trigger.sample(s[0], s[1], gate.down()))
        };
        assert_eq!(feed(0.9, 1000).press, None, "held since before");
        assert_eq!(feed(0.0, 1010).press, None);
        assert!(feed(0.9, 1020).press.is_some());
    }

    #[test]
    fn analog_return_while_held_needs_a_release() {
        let (mut reader, mut gate) = (FireReader::default(), Trigger::default());
        let mut feed = |depth: Option<f32>, ms: i64| {
            let a = depth.map(|v| analog(v, ms));
            let (s, _) = reader.read(Some(0.2), [Some(UP), None], [a, None], Some(ms * MS));
            gate.sync(s[0])
        };
        assert_eq!(feed(Some(0.0), 1000), None);
        assert_eq!(feed(None, 1010), None);
        assert_eq!(feed(Some(0.3), 1020), None);
        assert_eq!(feed(Some(0.0), 1030), None);
        assert!(feed(Some(0.3), 1040).is_some());
    }

    #[test]
    fn lead_skips_bad_timestamps_and_interrupted_pulls() {
        let mut r = FireReader::default();
        for (ms, depth, button) in [
            (1000, Some(0.0), UP),
            (1010, Some(0.6), Sample { last_change_time: 0, ..PRESS }),
            (1020, Some(0.0), UP),
            (1030, Some(0.3), UP),
            (1040, None, UP),
            (1050, Some(0.6), Sample { last_change_time: 1050 * MS, ..PRESS }),
        ] {
            r.read(None, [Some(button), None], [depth.map(|v| analog(v, ms)), None], Some(ms * MS));
        }
        assert_eq!(r.lead.presses, 0);
        assert_eq!(r.lead.ours, None);
    }

    #[test]
    fn lead_compares_both_points_and_reports() {
        let mut r = FireReader::default();
        let mut lines = vec![];
        for i in 0..i64::from(LEAD_PRESSES) {
            let t = 1000 + 100 * i;
            // Steady pull, 0.1 per 10 ms; the runtime flips at 0.5.
            for k in 0..=10 {
                let (v, at) = (k as f32 * 0.1, t + 10 * k);
                let b = Sample { down: k >= 5, changed: k == 5 || k == 0, last_change_time: at * MS };
                lines.extend(r.read(None, [Some(b), None], [Some(analog(v, at)), None], Some(at * MS)).1);
            }
        }
        assert!(lines.is_empty(), "a line before its press has fired");
        let up = Sample { down: false, changed: true, last_change_time: 9_000 * MS };
        lines.extend(r.read(None, [Some(up), None], [Some(analog(0.0, 9_000)), None], Some(9_000 * MS)).1);
        assert_eq!(lines, ["fire point 20%: 30.0 ms before the runtime's, which is at 50% or less"]);
    }
}
