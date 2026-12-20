//! Holding the frame rate (GAME_DESIGN §10): what gives way when the GPU
//! cannot keep up in a song.
//!
//! A missed frame costs a shot its feel, so the picture pays instead. Two
//! seconds out of three with missed frames *and* a full GPU shed one step:
//! first the sky's weather, then stronger foveation, then eye resolution.
//! Misses alone never do: a busy CPU gains nothing from a smaller picture.
//!
//! Steps come back one at a time where a song starts, never inside one. A
//! step that turns out to be needed after all stays for the session, or until
//! the display runs slower.
//!
//! Device-free, no allocation: `xr_app` feeds it frames and applies the step.

use crate::game::Scene;
use crate::mesh::MeshId;

/// The last step: 80% of the eye buffer's sides, 64% of its pixels.
pub const MAX_STEP: u8 = 4;
/// Missed frames that make a second bad.
const MISSES: u32 = 3;
/// A GPU frame this full of the display period leaves the compositor no room.
const FULL: f32 = 0.85;
/// Display intervals longer than this are a hitch or a pause, not a rate.
const GAP_PERIODS: i64 = 8;
/// Frames after a change that say nothing about it: the GPU's times are read
/// back a frame or two late, and the runtime's clocks settle.
const SETTLE_NS: i64 = 1_000_000_000;
const SECOND_NS: i64 = 1_000_000_000;
/// Five seconds at 90 Hz.
const TIMELESS: u32 = 450;
/// The weather clears over this long.
const CLEAR_SECS: f32 = 1.5;
/// Eye rectangles start and end on multiples of this many pixels, so that the
/// GPU draws no part tiles.
const TILE: u32 = 32;

#[derive(Clone, Debug)]
pub struct Quality {
    step: u8,
    /// Never below this again: a step given back was needed after all.
    floor: u8,
    /// The step the last song start gave back, until it has proved itself.
    trial: Option<u8>,
    /// A bad second since the last song start.
    strained: bool,
    /// `debug.pulsefire.quality` holds one step.
    fixed: bool,
    period_ns: i64,
    last_ns: Option<i64>,
    /// Song time left to ignore, and gathered in this second.
    settle_ns: i64,
    run_ns: i64,
    missed: u32,
    /// This second's GPU times, and those that filled the period.
    gpu: u32,
    full: u32,
    /// Song frames in a row whose GPU time read as nothing.
    timeless: u32,
    /// The last seconds, newest in bit 0: 1 is bad.
    history: u8,
    /// A second was judged since the last song began.
    judged: bool,
    weather: f32,
}

impl Default for Quality {
    fn default() -> Self {
        Quality {
            step: 0,
            floor: 0,
            trial: None,
            strained: false,
            fixed: false,
            period_ns: 0,
            last_ns: None,
            settle_ns: SETTLE_NS,
            run_ns: 0,
            missed: 0,
            gpu: 0,
            full: 0,
            timeless: 0,
            history: 0,
            judged: false,
            weather: 1.0,
        }
    }
}

impl Quality {
    /// `debug.pulsefire.quality`: `0` to `4` holds that step (`0` never sheds,
    /// for measuring); anything else lets the game choose.
    pub fn from_property(property: &[u8]) -> Self {
        let step = std::str::from_utf8(property).ok().and_then(|s| s.trim().parse().ok()).filter(|s| *s <= MAX_STEP);
        Quality { step: step.unwrap_or(0), fixed: step.is_some(), ..Quality::default() }
    }

    pub fn step(&self) -> u8 {
        self.step
    }

    /// One drawn frame of a running song, after one that kept the game busy
    /// for `busy_ns` without waiting for the GPU. Returns the new step when it
    /// sheds.
    pub fn frame(&mut self, display_ns: i64, period_ns: i64, busy_ns: i64) -> Option<u8> {
        // The runtime's period may wobble by a few nanoseconds.
        if (period_ns - self.period_ns).abs() * 50 > self.period_ns {
            if period_ns > self.period_ns {
                // Longer frames: what was too much may fit now.
                (self.floor, self.trial) = (0, None);
            }
            self.period_ns = period_ns;
            self.unsettle();
        }
        let dt = display_ns - self.last_ns.replace(display_ns)?;
        if period_ns <= 0 || dt <= 0 || dt > GAP_PERIODS * period_ns {
            return None;
        }
        if self.settle_ns > 0 {
            self.settle_ns -= dt;
            return None;
        }
        self.run_ns += dt;
        // A smaller picture would not have saved a frame the game held up.
        self.missed += u32::from(dt * 2 > period_ns * 3 && busy_ns * 10 <= period_ns * 9);
        if self.run_ns < SECOND_NS {
            return None;
        }
        let bad = self.missed >= MISSES && self.gpu > 0 && self.full * 2 >= self.gpu;
        self.history = (self.history << 1 | u8::from(bad)) & 0b111;
        self.strained |= bad;
        self.judged = true;
        (self.run_ns, self.missed, self.gpu, self.full) = (0, 0, 0, 0);
        if !bad || self.history.count_ones() < 2 || self.fixed || self.step == MAX_STEP {
            return None;
        }
        self.step += 1;
        if self.trial.is_some_and(|given| given < self.step) {
            (self.floor, self.trial) = (self.step, None);
        }
        self.unsettle();
        Some(self.step)
    }

    /// GPU time of a frame of a running song. True once, when the timer has
    /// read nothing for so long that steps can never be shed by it.
    pub fn gpu(&mut self, ns: i64) -> bool {
        self.timeless = if ns > 0 { 0 } else { self.timeless.saturating_add(1) };
        if self.settle_ns <= 0 {
            self.gpu += 1;
            self.full += u32::from(ns as f32 >= FULL * self.period_ns as f32);
        }
        self.timeless == TIMELESS
    }

    /// Not a running song, or a frame that was not drawn: the next interval
    /// spans something else.
    pub fn gap(&mut self) {
        self.last_ns = None;
        self.unsettle();
    }

    /// A song starts. Returns the new step when one is given back.
    pub fn song(&mut self) -> Option<u8> {
        self.unsettle();
        // Left before a second was judged: that song proves nothing.
        if !std::mem::take(&mut self.judged) {
            return None;
        }
        let strained = std::mem::take(&mut self.strained);
        // A song has passed since: that step has proved itself.
        self.trial = None;
        if self.fixed || strained || self.step <= self.floor {
            return None;
        }
        self.step -= 1;
        self.trial = Some(self.step);
        Some(self.step)
    }

    fn unsettle(&mut self) {
        (self.settle_ns, self.run_ns, self.missed, self.gpu, self.full, self.history) = (SETTLE_NS, 0, 0, 0, 0, 0);
    }

    /// Dims the weather of a built scene (`scenery::sky`).
    pub fn dim(&mut self, scene: &mut Scene, dt: f32) {
        let level = self.weather(dt);
        for sky in &mut scene.lists[MeshId::Sky as usize] {
            sky.rot[3] *= level;
        }
    }

    /// Brightness of the sky's weather after another `dt` seconds. At 0 the
    /// shader skips its work.
    fn weather(&mut self, dt: f32) -> f32 {
        let (to, by) = (if self.step > 0 { 0.0 } else { 1.0 }, dt.clamp(0.0, 0.1) / CLEAR_SECS);
        self.weather += (to - self.weather).clamp(-by, by);
        self.weather
    }

    /// The strongest fixed foveation, in songs only.
    pub fn strong_foveation(&self) -> bool {
        self.step >= 2
    }

    /// Percent of the eye buffer's sides to draw.
    pub fn percent(&self) -> u32 {
        [100, 100, 100, 90, 80][usize::from(self.step.min(MAX_STEP))]
    }
}

/// The part of a `width` by `height` eye buffer to draw at `percent`, as
/// (x, y, width, height). Centred, so that the sharp middle of the foveation
/// map stays in the middle of the view.
pub fn eye_rect(width: u32, height: u32, percent: u32) -> [u32; 4] {
    let side = |full: u32| {
        if percent >= 100 {
            return (0, full);
        }
        let margin = full * (100 - percent) / 200 / TILE * TILE;
        // The far edge lands on a tile's edge too.
        (margin, (full - 2 * margin) / TILE * TILE)
    };
    let ((x, w), (y, h)) = (side(width), side(height));
    [x, y, w, h]
}

#[cfg(test)]
mod tests {
    use super::*;

    const HZ90: i64 = 11_111_111;
    const HZ120: i64 = 8_333_333;

    /// A device whose GPU takes `cost[step]` ms: a frame that does not fit
    /// its period is shown one period late.
    struct Rig {
        q: Quality,
        t: i64,
        period: i64,
        cost: [f32; 5],
    }

    impl Rig {
        fn new(cost: [f32; 5]) -> Self {
            Rig { q: Quality::default(), t: 0, period: HZ90, cost }
        }

        /// Plays `secs` of a song and returns the steps it shed to.
        fn play(&mut self, secs: f32) -> Vec<u8> {
            let end = self.t + (secs * 1e9) as i64;
            let mut shed = Vec::new();
            while self.t < end {
                let gpu = (self.cost[self.q.step() as usize] * 1e6) as i64;
                self.t += self.period * (1 + i64::from(gpu > self.period));
                shed.extend(self.q.frame(self.t, self.period, 2_000_000));
                self.q.gpu(gpu);
            }
            self.q.gap();
            shed
        }
    }

    #[test]
    fn a_full_gpu_sheds_until_the_frames_fit_then_stops() {
        let mut rig = Rig::new([14.0, 13.0, 12.0, 10.0, 8.0]);
        assert_eq!(rig.play(12.0), [1, 2, 3]);
        assert_eq!(rig.play(120.0), [], "it fits now");
        // One step takes two bad seconds after a second to settle.
        assert_eq!(Rig::new([14.0; 5]).play(2.8), []);
        let mut rig = Rig::new([14.0; 5]);
        assert_eq!(rig.play(3.6), [1]);
        assert_eq!(rig.play(60.0), [2, 3, 4], "and never past the last");
    }

    #[test]
    fn misses_without_a_full_gpu_shed_nothing() {
        // The CPU or the compositor held the frames up.
        let mut q = Quality::default();
        let mut t = 0;
        for i in 0..2000 {
            t += HZ90 * if i % 4 == 0 { 2 } else { 1 };
            assert_eq!(q.frame(t, HZ90, 2_000_000), None);
            q.gpu(5_000_000);
        }
        // Not even a busy GPU is to blame for frames the game held up.
        let mut q = Quality::default();
        for i in 0..2000 {
            let late = i % 4 == 0;
            t += HZ90 * if late { 2 } else { 1 };
            assert_eq!(q.frame(t, HZ90, if late { 15_000_000 } else { 2_000_000 }), None);
            q.gpu(10_000_000);
        }
        // No GPU timer at all: nothing to go by.
        let mut q = Quality::default();
        for i in 0..2000 {
            assert_eq!(q.frame(i * 2 * HZ90, HZ90, 0), None);
        }
        // A full GPU that still makes every frame.
        let mut rig = Rig::new([10.8; 5]);
        assert_eq!(rig.play(60.0), []);
    }

    #[test]
    fn one_bad_second_and_pauses_shed_nothing() {
        let mut rig = Rig::new([8.0; 5]);
        for _ in 0..10 {
            rig.play(5.0);
            rig.cost = [14.0; 5];
            assert_eq!(rig.play(0.9), []);
            rig.cost = [8.0; 5];
            // Paused for ten seconds.
            rig.t += 10 * SECOND_NS;
        }
        assert_eq!(rig.q.step(), 0);
        // Nor one bad second on each side of a pause.
        let mut rig = Rig::new([14.0; 5]);
        for _ in 0..10 {
            assert_eq!(rig.play(2.3), []);
            rig.t += 10 * SECOND_NS;
        }
    }

    #[test]
    fn a_step_comes_back_between_songs_and_stays_if_it_was_needed() {
        let mut rig = Rig::new([14.0, 8.0, 8.0, 8.0, 8.0]);
        assert_eq!(rig.q.song(), None);
        assert_eq!(rig.play(60.0), [1]);
        assert_eq!(rig.q.song(), None, "that song was a struggle");
        assert_eq!(rig.play(60.0), []);
        assert_eq!(rig.q.song(), Some(0), "a clean one earns it back");
        assert_eq!(rig.play(60.0), [1], "but it was needed");
        for _ in 0..5 {
            assert_eq!(rig.q.song(), None, "so it is not tried again");
            assert_eq!(rig.play(60.0), []);
        }
    }

    #[test]
    fn a_song_left_at_once_proves_nothing_about_a_step() {
        let mut rig = Rig::new([14.0, 8.0, 8.0, 8.0, 8.0]);
        rig.q.song();
        assert_eq!(rig.play(60.0), [1]);
        // Straight out of the next one: the bad song still counts.
        assert_eq!(rig.q.song(), None);
        rig.play(0.5);
        assert_eq!(rig.q.song(), None);
        rig.play(60.0);
        assert_eq!(rig.q.song(), Some(0));
        // And out of the one that has the step back: still on trial.
        rig.play(0.5);
        assert_eq!(rig.q.song(), None);
        assert_eq!(rig.play(60.0), [1]);
        for _ in 0..3 {
            assert_eq!(rig.q.song(), None, "needed, so not tried again");
            assert_eq!(rig.play(60.0), []);
        }
    }

    #[test]
    fn a_slower_display_starts_over_one_song_at_a_time() {
        let mut rig = Rig::new([10.0, 10.0, 7.0, 7.0, 7.0]);
        rig.period = HZ120;
        rig.q.song();
        assert_eq!(rig.play(60.0), [1, 2]);
        rig.q.song();
        rig.play(30.0);
        assert_eq!(rig.q.song(), Some(1));
        assert_eq!(rig.play(30.0), [2], "needed at 120 Hz");
        rig.period = HZ90;
        rig.q.song();
        assert_eq!(rig.play(30.0), []);
        assert_eq!(rig.q.song(), Some(1));
        assert_eq!(rig.play(30.0), []);
        assert_eq!(rig.q.song(), Some(0));
        assert_eq!(rig.play(30.0), []);
    }

    #[test]
    fn a_step_that_proved_itself_may_come_back_again_later() {
        let mut rig = Rig::new([14.0, 8.0, 8.0, 8.0, 8.0]);
        rig.q.song();
        assert_eq!(rig.play(10.0), [1]);
        rig.q.song();
        rig.cost = [8.0; 5];
        rig.play(10.0);
        assert_eq!(rig.q.song(), Some(0));
        assert_eq!(rig.play(10.0), [], "it fits");
        assert_eq!(rig.q.song(), None);
        // Much later the headset runs hot for one song.
        rig.cost = [14.0, 8.0, 8.0, 8.0, 8.0];
        assert_eq!(rig.play(10.0), [1]);
        rig.q.song();
        rig.cost = [8.0; 5];
        rig.play(10.0);
        assert_eq!(rig.q.song(), Some(0), "and may try again once it has cooled");
    }

    #[test]
    fn a_gpu_timer_that_reads_nothing_is_told_once() {
        let mut q = Quality::default();
        let mut told = |ns, n| (0..n).filter(|_| q.gpu(ns)).count();
        assert_eq!(told(0, 400) + told(5_000_000, 1) + told(0, 400), 0);
        assert_eq!(told(0, 5000), 1);
    }

    #[test]
    fn a_period_that_wobbles_still_sheds() {
        let mut q = Quality::default();
        let (mut t, mut shed) = (0, Vec::new());
        for i in 0..2000 {
            t += 2 * HZ90;
            shed.extend(q.frame(t, HZ90 + i % 2, 2_000_000));
            q.gpu(14_000_000);
        }
        assert_eq!(shed, [1, 2, 3, 4]);
    }

    #[test]
    fn the_property_holds_a_step() {
        for (text, step) in [(&b"0"[..], 0), (b"3\n", 3), (b"4", 4)] {
            let mut rig = Rig::new([14.0; 5]);
            rig.q = Quality::from_property(text);
            assert_eq!((rig.play(30.0), rig.q.song(), rig.q.step()), (vec![], None, step));
        }
        for text in [&b""[..], b"5", b"-1", b"auto"] {
            assert!(!Quality::from_property(text).fixed);
        }
    }

    #[test]
    fn weather_goes_first_and_the_picture_last() {
        let at = |step| Quality { step, ..Quality::default() };
        assert_eq!([0, 1, 2, 3, 4].map(|s| at(s).percent()), [100, 100, 100, 90, 80]);
        assert_eq!([0, 1, 2, 3, 4].map(|s| at(s).strong_foveation()), [false, false, true, true, true]);
        let mut q = at(1);
        let levels: Vec<f32> = (0..300).map(|_| q.weather(1.0 / 90.0)).collect();
        assert!(levels.windows(2).all(|w| w[0] >= w[1] && w[0] - w[1] < 0.01), "it fades, it does not pop");
        assert_eq!(levels[299], 0.0);
        assert_eq!(at(0).weather(1.0 / 90.0), 1.0);
        // It is the weather that dims, and nothing else of the sky.
        let sky = |q: &mut Quality| {
            let mut scene = Scene::default();
            crate::scenery::sky(&mut scene, [0.1; 3], [0.2; 3], 0.0, 1.0, crate::scenery::weather(2, 3.0));
            q.dim(&mut scene, 1.0 / 90.0);
            scene.lists[MeshId::Sky as usize][0]
        };
        let (full, clear) = (sky(&mut at(0)), sky(&mut q));
        assert_eq!((full.rot[3], clear.rot[3]), (crate::scenery::weather(2, 3.0)[3], 0.0));
        assert_eq!((full.pos, full.scale, full.color, &full.rot[..3]), (clear.pos, clear.scale, clear.color, &clear.rot[..3]));
    }

    #[test]
    fn eye_rectangles_are_centred_and_on_tiles() {
        // Quest 3's recommendation, the panel, and the emulator's odd sizes.
        for (w, h) in [(1680, 1760), (2064, 2208), (320, 336), (1683, 1001)] {
            assert_eq!(eye_rect(w, h, 100), [0, 0, w, h]);
            for percent in [90, 80] {
                let [x, y, rw, rh] = eye_rect(w, h, percent);
                assert!([x, y, rw, rh].iter().all(|v| v % TILE == 0));
                for (at, side, full) in [(x, rw, w), (y, rh, h)] {
                    assert!(at + side <= full && side > 0);
                    let off = (2 * at + side) as i32 - full as i32;
                    assert!(off.unsigned_abs() <= TILE, "centred: {off}");
                    let got = 100.0 * side as f32 / full as f32;
                    // A tenth of a very small buffer is less than a tile a side.
                    assert!(side < full || full < 20 * TILE, "{full}");
                    assert!((got - percent as f32).abs() <= 100.0 * 3.0 * TILE as f32 / full as f32, "{got}% of {full}");
                }
            }
        }
        assert_eq!(eye_rect(1680, 1760, 80), [160, 160, 1344, 1440]);
    }
}
