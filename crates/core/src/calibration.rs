//! Calibration maths (GAME_DESIGN §7 "Calibration flow").
//!
//! 1. Audio/input tap-along: 24 clicks at 100 BPM, first 4 discarded.
//!    Input offset = median signed error; retry if MAD > 25 ms.
//! 2. Visual flash: 16 flashes every 600 ms with audio muted. Visual offset =
//!    median(visual taps) - input offset; it applies to rendering only.
//! 3. Verify: 8 Pulse targets with both offsets; fine-tune in 2 ms steps.
//!
//! All tap times are song frames on the audio clock, exactly like shots.

use crate::chart::{Chart, Difficulty, Note, NoteKind};
use crate::tempo::{TempoMap, PPQ};

pub const TAP_CLICKS: usize = 24;
pub const TAP_DISCARD: usize = 4;
pub const TAP_BPM: u32 = 100;
pub const FLASHES: usize = 16;
pub const FLASH_DISCARD: usize = 2;
pub const FLASH_PERIOD_MS: u32 = 600;
pub const MAX_MAD_MS: f64 = 25.0;
pub const FINE_STEP_MS: f32 = 2.0;
/// Offsets beyond this are treated as input errors.
pub const MAX_OFFSET_MS: f32 = 250.0;
/// Histogram: 13 bins of 10 ms around [`TapResult::centre_ms`] (65 ms each
/// way; outer bins clamp).
pub const HIST_BINS: usize = 13;

pub fn ms_to_frames(ms: f32, rate: u32) -> i64 {
    (f64::from(ms) * f64::from(rate) / 1000.0).round() as i64
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stimulus {
    /// Audible click (step 1).
    Click,
    /// Silent flash (step 2).
    Flash,
}

#[derive(Clone, Debug)]
pub struct TapSession {
    pub stimulus: Stimulus,
    rate: u32,
    first: i64,
    period: i64,
    count: usize,
    discard: usize,
    /// Signed error per stimulus index (frames), first tap only.
    taps: Vec<Option<i64>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TapResult {
    pub median_ms: f32,
    pub mad_ms: f32,
    pub taps: usize,
    pub histogram: [u16; HIST_BINS],
    /// Middle of the histogram: 0, or the median to the nearest 10 ms once it
    /// is over 35 ms off (a late output would otherwise pile up in one bar).
    pub centre_ms: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TapError {
    TooFewTaps { got: usize, need: usize },
    Unsteady { mad_ms: f32 },
    OutOfRange { median_ms: f32 },
}

impl TapSession {
    /// Click track starting at song frame `first`.
    pub fn audio(rate: u32, first: i64) -> Self {
        let period = i64::from(rate) * 60 / i64::from(TAP_BPM);
        Self::new(Stimulus::Click, rate, first, period, TAP_CLICKS, TAP_DISCARD)
    }

    /// Silent flashes starting at song frame `first`.
    pub fn visual(rate: u32, first: i64) -> Self {
        let period = i64::from(rate) * i64::from(FLASH_PERIOD_MS) / 1000;
        Self::new(Stimulus::Flash, rate, first, period, FLASHES, FLASH_DISCARD)
    }

    fn new(stimulus: Stimulus, rate: u32, first: i64, period: i64, count: usize, discard: usize) -> Self {
        TapSession { stimulus, rate, first, period, count, discard, taps: vec![None; count] }
    }

    /// Song frames of every stimulus (schedule clicks or flashes on these).
    pub fn stimuli(&self) -> impl Iterator<Item = i64> + '_ {
        (0..self.count as i64).map(move |i| self.first.saturating_add(i * self.period))
    }

    pub fn period_frames(&self) -> i64 {
        self.period
    }

    /// Record a tap (trigger edge) at song frame `frame`. Returns the
    /// stimulus index it was assigned to, if any. Only the first tap per
    /// stimulus counts; taps more than half a period away are ignored.
    ///
    /// Worked out in `i128`: the clock saturates a garbage stamp to either
    /// end of `i64`, and such a tap must simply not count. A rate too low
    /// for a whole frame per stimulus (period 0) counts nothing.
    pub fn tap(&mut self, frame: i64) -> Option<usize> {
        let period = i128::from(self.period);
        if period <= 0 {
            return None;
        }
        let rel = i128::from(frame) - i128::from(self.first);
        let idx = (rel + period / 2).div_euclid(period);
        if idx < 0 || idx >= self.count as i128 {
            return None;
        }
        let err = rel - idx * period;
        if err.abs() * 2 >= period || self.taps[idx as usize].is_some() {
            return None;
        }
        // |err| < period / 2, so it fits.
        self.taps[idx as usize] = Some(err as i64);
        Some(idx as usize)
    }

    /// True once the last stimulus's tap window has passed.
    pub fn finished(&self, now: i64) -> bool {
        let period = i128::from(self.period);
        i128::from(now) > i128::from(self.first) + (self.count as i128 - 1) * period + period / 2
    }

    pub fn result(&self) -> Result<TapResult, TapError> {
        let mut errs: Vec<i64> = self.taps[self.discard..].iter().flatten().copied().collect();
        let need = (self.count - self.discard) * 3 / 4;
        if errs.len() < need {
            return Err(TapError::TooFewTaps { got: errs.len(), need });
        }
        // Scaling first keeps exact limits like 11025 frames at 44.1 kHz inclusive.
        let ms = |frames: i64| (frames as f64 * 1000.0 / f64::from(self.rate)) as f32;
        let med = median(&mut errs);
        let mut dev: Vec<i64> = errs.iter().map(|e| (e - med).abs()).collect();
        let mad = median(&mut dev);
        let median_ms = ms(med);
        let centre_ms = if median_ms.abs() > 35.0 { (median_ms / 10.0).round() as i32 * 10 } else { 0 };
        let mut histogram = [0u16; HIST_BINS];
        for &e in &errs {
            let ms = ms(e);
            let bin = ((ms - centre_ms as f32 + 65.0) / 10.0).floor().clamp(0.0, (HIST_BINS - 1) as f32) as usize;
            histogram[bin] += 1;
        }
        let r = TapResult { median_ms, mad_ms: ms(mad), taps: errs.len(), histogram, centre_ms };
        if r.median_ms.abs() > MAX_OFFSET_MS {
            return Err(TapError::OutOfRange { median_ms: r.median_ms });
        }
        if self.stimulus == Stimulus::Click && f64::from(r.mad_ms) > MAX_MAD_MS {
            return Err(TapError::Unsteady { mad_ms: r.mad_ms });
        }
        Ok(r)
    }
}

/// Median of integer samples (lower median for even counts keeps it integral).
fn median(v: &mut [i64]) -> i64 {
    v.sort_unstable();
    let n = v.len();
    if n == 0 {
        0
    } else if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]).div_euclid(2)
    }
}

/// Visual offset from the flash session's median and the accepted input offset.
///
/// With `a` and `d` the delays the audio and display clocks do not report and
/// `h` the player's own lag, clicks are tapped `a + h` late and flashes `d + h`
/// late, so this is `d - a`: how much later than the song a picture arrives.
/// Negative on Bluetooth, whose sound comes late. See [`drawn_frame`].
pub fn visual_offset_ms(visual_median_ms: f32, input_offset_ms: f32) -> f32 {
    visual_median_ms - input_offset_ms
}

/// Song frame to draw in a picture whose display time is at song frame
/// `display`: the picture is seen `d` late, when the song heard is `a` behind
/// the clock, so it must show `display + d - a`.
pub fn drawn_frame(display: i64, visual_offset: i64) -> i64 {
    display + visual_offset
}

/// Thumbstick fine adjustment in 2 ms steps, clamped.
pub fn nudge(offset_ms: f32, steps: i32) -> f32 {
    (offset_ms + FINE_STEP_MS * steps as f32).clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AudioRoute {
    BuiltIn,
    Wired,
    Bluetooth,
    Usb,
    Other,
}

impl AudioRoute {
    pub const ALL: [AudioRoute; 5] = [AudioRoute::BuiltIn, AudioRoute::Wired, AudioRoute::Bluetooth, AudioRoute::Usb, AudioRoute::Other];
    pub fn key(self) -> &'static str {
        match self {
            AudioRoute::BuiltIn => "builtin",
            AudioRoute::Wired => "wired",
            AudioRoute::Bluetooth => "bluetooth",
            AudioRoute::Usb => "usb",
            AudioRoute::Other => "other",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.key() == s)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Offsets {
    /// Subtracted from trigger-edge song frames before judging.
    pub input_ms: f32,
    /// Applied to the rendered song cursor only.
    pub visual_ms: f32,
}

impl Offsets {
    pub fn input_frames(&self, rate: u32) -> i64 {
        ms_to_frames(self.input_ms, rate)
    }
}

/// Offsets stored per audio route; a route without an entry needs calibration.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RouteOffsets {
    entries: Vec<(AudioRoute, Offsets)>,
}

impl RouteOffsets {
    pub fn get(&self, route: AudioRoute) -> Option<Offsets> {
        self.entries.iter().find(|e| e.0 == route).map(|e| e.1)
    }
    pub fn set(&mut self, route: AudioRoute, o: Offsets) {
        match self.entries.iter_mut().find(|e| e.0 == route) {
            Some(e) => e.1 = o,
            None => self.entries.push((route, o)),
        }
    }
    /// Prompt to (re)calibrate when the active route has no stored offsets.
    pub fn needs_calibration(&self, route: AudioRoute) -> bool {
        self.get(route).is_none()
    }
    /// Offsets to use now: the route's own, else defaults of zero.
    pub fn effective(&self, route: AudioRoute) -> Offsets {
        self.get(route).unwrap_or_default()
    }
    /// `route input_ms visual_ms` lines.
    pub fn to_text(&self) -> String {
        self.entries.iter().map(|(r, o)| format!("{} {} {}\n", r.key(), o.input_ms, o.visual_ms)).collect()
    }
    pub fn parse(text: &str) -> Option<Self> {
        let mut r = RouteOffsets::default();
        for l in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let mut f = l.split_whitespace();
            let route = AudioRoute::from_key(f.next()?)?;
            let input_ms: f32 = f.next()?.parse().ok()?;
            let visual_ms: f32 = f.next()?.parse().ok()?;
            if !input_ms.is_finite() || !visual_ms.is_finite() {
                return None;
            }
            r.set(route, Offsets { input_ms, visual_ms });
        }
        Some(r)
    }
}

/// Step 3: eight Pulse targets, one per beat at 100 BPM after a two-bar
/// count-in, sweeping across the centre of the grid.
pub fn verify_chart() -> Chart {
    let beat = u64::from(PPQ);
    let notes = (0..8u32)
        .map(|i| Note::tap(i + 1, 8 * beat + u64::from(i) * beat, NoteKind::Any, [2, 4, 3, 1, 5, 3, 2, 4][i as usize], 2.0 + (i % 2) as f32 * 0.5))
        .collect();
    Chart {
        song: "calibration".into(),
        title: "Calibration".into(),
        difficulty: Difficulty::Easy,
        seed: 0,
        tempo: TempoMap::constant(TAP_BPM * 1000),
        lead: None,
        windows_ms: None,
        radius: None,
        notes,
        obstacles: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    #[test]
    fn a_quarter_second_is_in_range_even_with_jitter() {
        let mut seed = 17u32;
        for rate in [44_100, 48_000, 88_200, 96_000] {
            for sign in [-1, 1] {
                for extra in [0, 1] {
                    for mut session in [TapSession::audio(rate, 0), TapSession::visual(rate, 0)] {
                        let offset = sign * (i64::from(rate) / 4 + extra);
                        // Symmetric pairs keep the median exact, including after warmup.
                        for i in (0..session.count).step_by(2) {
                            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                            let jitter = i64::from(seed % 400);
                            for (k, delta) in [(i, jitter), (i + 1, -jitter)] {
                                let f = k as i64 * session.period + offset + delta;
                                assert_eq!(session.tap(f), Some(k));
                                assert_eq!(session.tap(f + 1), None);
                            }
                        }
                        if extra == 0 {
                            assert_eq!(session.result().unwrap().median_ms, sign as f32 * 250.0);
                        } else {
                            assert!(matches!(session.result(), Err(TapError::OutOfRange { .. })));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn steady_player_gets_median_offset_and_discards_warmup() {
        let mut s = TapSession::audio(RATE, 10_000);
        let period = s.period_frames();
        assert_eq!(period, 28_800);
        let stim: Vec<i64> = s.stimuli().collect();
        for (i, &f) in stim.iter().enumerate() {
            // Warm-up taps are wildly late; steady taps 30 ms late +- 4 ms.
            let err_ms = if i < TAP_DISCARD { 200 } else { 30 + [-4, 0, 4][i % 3] };
            s.tap(f + i64::from(err_ms) * 48);
        }
        assert!(s.finished(stim[23] + period / 2 + 1));
        let r = s.result().unwrap();
        assert_eq!(r.taps, 20);
        assert!((r.median_ms - 30.0).abs() < 1e-3, "{r:?}");
        assert!((r.mad_ms - 4.0).abs() < 1e-3);
        assert_eq!(r.histogram.iter().map(|&c| c as usize).sum::<usize>(), 20);
        assert_eq!(r.histogram[9], 20); // 25..35 ms bin
    }

    #[test]
    fn a_late_output_keeps_its_spread_on_the_histogram() {
        let mut s = TapSession::audio(RATE, 0);
        let stim: Vec<i64> = s.stimuli().collect();
        for (i, &f) in stim.iter().enumerate() {
            s.tap(f + i64::from(200 + [-20, 0, 20][i % 3]) * 48);
        }
        let r = s.result().unwrap();
        assert_eq!(r.centre_ms, 200);
        let filled = r.histogram.iter().filter(|&&n| n > 0).count();
        assert!(filled == 3 && r.histogram[HIST_BINS / 2] > 0, "{r:?}");
    }

    #[test]
    fn unsteady_or_sparse_tapping_is_rejected() {
        let mut s = TapSession::audio(RATE, 0);
        let stim: Vec<i64> = s.stimuli().collect();
        for (i, &f) in stim.iter().enumerate() {
            s.tap(f + if i % 2 == 0 { -60 * 48 } else { 60 * 48 });
        }
        assert!(matches!(s.result(), Err(TapError::Unsteady { .. })));
        let mut sparse = TapSession::audio(RATE, 0);
        for &f in stim.iter().take(10) {
            sparse.tap(f);
        }
        assert_eq!(sparse.result(), Err(TapError::TooFewTaps { got: 6, need: 15 }));
    }

    #[test]
    fn taps_snap_to_nearest_stimulus_once() {
        let mut s = TapSession::visual(RATE, 0);
        let p = s.period_frames();
        assert_eq!(s.tap(p - 100), Some(1));
        assert_eq!(s.tap(p + 100), None, "second tap for the same flash");
        assert_eq!(s.tap(-p), None);
        assert_eq!(s.tap(100 * p), None);
        assert_eq!(s.tap(2 * p + p / 2), None, "exactly between stimuli");
    }

    /// Calibrates a player on an output with unreported delays, then checks
    /// that what they see matches what they hear, and that shooting along
    /// with either is judged exact.
    #[test]
    fn calibrated_offsets_line_up_sight_sound_and_shots() {
        let ms = |v: i64| v * i64::from(RATE) / 1000;
        // (audio delay, display delay, player lag): speakers, Bluetooth, a slow display.
        for (a, d, h) in [(0, 0, 20), (200, 10, 30), (5, 60, -10)] {
            let measure = |mut s: TapSession, late: i64| {
                for f in s.stimuli().collect::<Vec<_>>() {
                    s.tap(f + ms(late));
                }
                s.result().unwrap().median_ms
            };
            let input = measure(TapSession::audio(RATE, 72_000), a + h);
            let visual = visual_offset_ms(measure(TapSession::visual(RATE, 72_000), d + h), input);
            let (input, visual) = (ms_to_frames(input, RATE), ms_to_frames(visual, RATE));
            let display = 1_000_000;
            let drawn = drawn_frame(display, visual);
            let heard = display + ms(d) - ms(a);
            assert_eq!(drawn, heard, "audio {a} ms, display {d} ms late");
            // Pulling on the target as seen, or on the beat as heard.
            assert_eq!(display + ms(d + h) - input, drawn, "by eye");
            assert_eq!(heard + ms(a + h) - input, heard, "by ear");
        }
    }

    #[test]
    fn visual_offset_nudge_and_routes() {
        assert_eq!(visual_offset_ms(42.0, 30.0), 12.0);
        assert_eq!(nudge(10.0, -3), 4.0);
        assert_eq!(nudge(249.0, 5), MAX_OFFSET_MS);
        let mut r = RouteOffsets::default();
        assert!(r.needs_calibration(AudioRoute::Bluetooth));
        r.set(AudioRoute::BuiltIn, Offsets { input_ms: 12.5, visual_ms: -4.0 });
        r.set(AudioRoute::Bluetooth, Offsets { input_ms: 180.0, visual_ms: 0.0 });
        r.set(AudioRoute::BuiltIn, Offsets { input_ms: 14.0, visual_ms: -4.0 });
        assert_eq!(RouteOffsets::parse(&r.to_text()).unwrap(), r);
        assert_eq!(r.effective(AudioRoute::Wired), Offsets::default());
        assert_eq!(r.get(AudioRoute::BuiltIn).unwrap().input_frames(RATE), 672);
        assert!(RouteOffsets::parse("builtin NaN 0").is_none());
    }

    #[test]
    fn verify_chart_is_valid() {
        let c = verify_chart();
        c.validate().unwrap();
        assert_eq!(c.notes.len(), 8);
        assert_eq!(c.tempo.tick_to_frame(c.notes[0].tick, RATE), 8 * 28_800);
    }
}
