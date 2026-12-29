//! Calibration screens (GAME_DESIGN §7 "Calibration flow"), driving the
//! maths in `pulsefire_core::calibration`:
//!
//! 1. audio tap-along (24 clicks at 100 BPM) -> input offset;
//! 2. a ring that closes on every click; the player moves the picture in
//!    2 ms steps until the two meet -> visual offset (`menu/sync.rs`);
//! 3. check: eight Pulse targets (`calibration::verify_chart`) over a click
//!    track, judged by the host's real gameplay with the new offsets; the
//!    mean error can be applied and the input offset nudged in 2 ms steps.
//!
//! The host plays the stimuli on a fresh stream whose song frame 0 is the
//! stream start (`CalCommand::Start`), reports the audio-clock song frame and
//! the display frame every frame, and forwards trigger edges as song frames
//! (converted exactly like shots, but without the input offset).

use pulsefire_core::calibration::{TapError, TapResult, TapSession};
pub use pulsefire_core::calibration::HIST_BINS;
use pulsefire_core::calibration::{click_period, drawn_frame, ms_to_frames};

/// Seconds between the stream starting and the first stimulus.
pub const LEAD_SECS: f64 = 1.5;
/// How long the square stays lit after a beat.
pub const FLASH_SECS: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalCommand {
    /// Start a stream: song frame 0 at stream start; stimuli at
    /// `first + i * period` for `i < count`, accent every 4th.
    Start { first: i64, period: i64, count: usize },
    /// Step 3: play `calibration::verify_chart()` from song frame 0 with
    /// clicks at `i * period` for `i < count` (accent every 4th), judged like
    /// a song with the current offsets; report with `verify_finished`.
    Verify { period: i64, count: usize },
    /// Stop the calibration stream (and a step 3 run).
    Stop,
}

/// Step 2 clicks, two minutes; the stream starts over after the last.
pub const SYNC_CLICKS: usize = 200;
/// Step 3 clicks: the two-bar count-in and one per target.
pub const VERIFY_CLICKS: usize = 16;
/// Step 3 is judged only with this many hits or more.
pub const VERIFY_MIN_HITS: usize = 4;

/// What the host measured in step 3.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VerifyResult {
    /// Hit errors in ms (positive = late), input offset already applied.
    pub errors_ms: Vec<f32>,
    pub misses: u32,
}

impl VerifyResult {
    pub fn mean_ms(&self) -> Option<f32> {
        (self.errors_ms.len() >= VERIFY_MIN_HITS).then(|| self.errors_ms.iter().sum::<f32>() / self.errors_ms.len() as f32)
    }
    /// Input-offset change that would centre the hits, in 2 ms steps
    /// (None when already within 1 ms or too few hits).
    pub fn shift_ms(&self) -> Option<i32> {
        let m = self.mean_ms()?;
        let step = pulsefire_core::calibration::FINE_STEP_MS;
        let s = ((m / step).round() * step) as i32;
        (s != 0).then_some(s)
    }
}

#[derive(Clone, Debug)]
pub enum Step {
    /// Step 1 waiting for START.
    Intro,
    Running(TapSession),
    Review(Result<TapResult, TapError>),
    /// Step 2: `visual` is the offset tried now, ms, and only ACCEPT puts it
    /// in the settings. Not `playing` after an interruption (START again).
    Sync { visual: i32, playing: bool },
    /// Step 3 waiting for START.
    VerifyIntro,
    /// Step 3 targets in flight (host gameplay; no panel drawn).
    Verifying,
    /// Step 3 result; `shifted` once its mean was applied.
    VerifyReview { result: VerifyResult, shifted: bool },
    Done,
}

#[derive(Clone, Debug)]
pub struct Calibration {
    pub step: Step,
    pub rate: u32,
    /// Audio-clock and display song frames, from the host.
    pub now: Option<i64>,
    pub display: Option<i64>,
    pub taps: usize,
    /// Display-clock seconds of the last counted tap (feedback blink).
    pub last_tap_t: f64,
}

impl Calibration {
    pub fn new(rate: u32) -> Self {
        Calibration { step: Step::Intro, rate, now: None, display: None, taps: 0, last_tap_t: f64::MIN }
    }

    pub fn first_frame(&self) -> i64 {
        (LEAD_SECS * f64::from(self.rate)) as i64
    }

    /// Begins step 1; returns the host command.
    pub fn start(&mut self) -> CalCommand {
        let first = self.first_frame();
        let session = TapSession::audio(self.rate, first);
        let cmd = CalCommand::Start { first, period: session.period_frames(), count: session.stimuli().count() };
        self.step = Step::Running(session);
        self.now = None;
        self.display = None;
        self.taps = 0;
        cmd
    }

    /// Begins step 2 at this visual offset; returns the host command.
    pub fn start_sync(&mut self, visual: i32) -> CalCommand {
        self.step = Step::Sync { visual, playing: true };
        self.now = None;
        self.display = None;
        CalCommand::Start { first: self.first_frame(), period: click_period(self.rate), count: SYNC_CLICKS }
    }

    /// The last click of step 2 is over: start the stream again.
    pub fn sync_over(&self) -> bool {
        let end = self.first_frame() + SYNC_CLICKS as i64 * click_period(self.rate);
        matches!(self.step, Step::Sync { playing: true, .. }) && self.now.is_some_and(|n| n >= end)
    }

    /// Step 2's picture now, moved by the offset being tried: how far the
    /// ring has closed (1 = on the click) and whether the square is lit.
    pub fn ring(&self) -> Option<(f32, bool)> {
        let Step::Sync { visual, playing: true } = self.step else { return None };
        let period = click_period(self.rate);
        let since = drawn_frame(self.display?, ms_to_frames(visual as f32, self.rate)).saturating_sub(self.first_frame());
        // One ring before the first click, none after the last.
        if since < -period || since >= SYNC_CLICKS as i64 * period {
            return None;
        }
        let into = since.rem_euclid(period);
        let lit = since >= 0 && into < (FLASH_SECS * f64::from(self.rate)) as i64;
        Some((into as f32 / period as f32, lit))
    }

    /// Begins step 3; returns the host command.
    pub fn start_verify(&mut self) -> CalCommand {
        self.step = Step::Verifying;
        self.now = None;
        self.display = None;
        CalCommand::Verify { period: click_period(self.rate), count: VERIFY_CLICKS }
    }

    /// Returns true when the running step just finished.
    pub fn frame(&mut self, now: Option<i64>, display: Option<i64>) -> bool {
        self.now = now;
        self.display = display;
        let Step::Running(s) = &self.step else { return false };
        let Some(n) = now else { return false };
        if !s.finished(n) {
            return false;
        }
        let r = s.result();
        self.step = Step::Review(r);
        true
    }

    pub fn tap(&mut self, frame: i64, t: f64) -> bool {
        let Step::Running(s) = &mut self.step else { return false };
        let counted = s.tap(frame).is_some();
        if counted {
            self.taps += 1;
            self.last_tap_t = t;
        }
        counted
    }

    /// (stimulus index about to come or current, total) for the progress line.
    pub fn progress(&self) -> Option<(usize, usize)> {
        let Step::Running(s) = &self.step else { return None };
        let total = s.stimuli().count();
        let n = self.now?;
        let i = ((n - self.first_frame()) as f64 / s.period_frames() as f64).floor() + 1.0;
        Some((i.clamp(0.0, total as f64) as usize, total))
    }
}

pub fn error_text(e: &TapError) -> (String, String) {
    match e {
        TapError::TooFewTaps { got, need } => ("TAPS".into(), format!("{got} / {need}")),
        TapError::Unsteady { mad_ms } => ("UNEVEN".into(), format!("{mad_ms:.0} MS > 25")),
        TapError::Early { median_ms } => ("TOO EARLY".into(), format!("{median_ms:+.0} MS")),
        TapError::OutOfRange { median_ms } => ("OFFSET".into(), format!("{median_ms:+.0} MS")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    #[test]
    fn audio_step_runs_to_a_review_with_the_tapped_offset() {
        let mut c = Calibration::new(RATE);
        let CalCommand::Start { first, period, count } = c.start() else { panic!() };
        assert_eq!((count, first), (24, 72_000));
        let late = 20 * 48;
        for i in 0..count as i64 {
            let jitter = [0, 96, -96, 48][(i % 4) as usize];
            assert!(c.tap(first + i * period + late + jitter, 0.0));
            assert!(!c.frame(Some(first + i * period + late + jitter), None));
        }
        assert_eq!(c.progress(), Some((24, 24)));
        assert!(c.frame(Some(first + count as i64 * period), None));
        let Step::Review(Ok(r)) = &c.step else { panic!("{:?}", c.step) };
        assert!((r.median_ms - 20.0).abs() <= 1.0, "{}", r.median_ms);
        assert_eq!(r.histogram.iter().map(|&n| n as usize).sum::<usize>(), 20);
    }

    #[test]
    fn verify_shift_rounds_to_two_ms_and_needs_hits() {
        let r = |e: &[f32]| VerifyResult { errors_ms: e.to_vec(), misses: 0 };
        assert_eq!(r(&[5.0, 7.0, 6.0, 6.0]).shift_ms(), Some(6));
        assert_eq!(r(&[-3.2, -3.0, -3.1, -2.9]).shift_ms(), Some(-4));
        assert_eq!(r(&[0.9, -0.5, 0.2, 0.4]).shift_ms(), None);
        assert_eq!(r(&[20.0, 20.0, 20.0]).shift_ms(), None);
        let mut c = Calibration::new(RATE);
        let CalCommand::Verify { period, count } = c.start_verify() else { panic!() };
        assert_eq!((period, count), (28_800, 16));
        // The clicks cover every target of the verify chart.
        let chart = pulsefire_core::calibration::verify_chart();
        let last = chart.notes.iter().map(|n| chart.tempo.tick_to_frame(n.tick, RATE)).max().unwrap();
        assert_eq!(last, (count as i64 - 1) * period);
    }

    #[test]
    fn the_ring_meets_the_click_the_player_hears() {
        let ms = |v: i64| v * i64::from(RATE) / 1000;
        // Sound `a` and picture `d` later than the clocks say.
        for (a, d) in [(0, 0), (180, 12), (4, 60)] {
            let mut c = Calibration::new(RATE);
            let CalCommand::Start { first, period, count } = c.start_sync((d - a) as i32) else { panic!() };
            assert_eq!((period, count), (28_800, SYNC_CLICKS));
            // Seen at the moment click `i` is heard: the picture was shown
            // `d` earlier, the click was due `a` earlier.
            for i in [0, 1, 7, 199] {
                let mut at = |off: i64| {
                    c.frame(Some(0), Some(first + i * period + ms(a) - ms(d) + off));
                    c.ring()
                };
                assert_eq!(at(0), Some((0.0, true)), "audio {a}, display {d}");
                let (close, lit) = at(-48).expect("closing");
                assert!(close > 0.99 && !lit, "{close}");
                assert!(at(ms(101)).is_some_and(|r| !r.1), "the light goes out");
            }
            let mut at = |f: i64| {
                c.frame(Some(0), Some(f));
                c.ring()
            };
            assert_eq!(at(first - 2 * period), None);
            assert_eq!(at(first + 201 * period), None);
            c.frame(Some(first + 200 * period), None);
            assert!(c.sync_over() && c.ring().is_none());
        }
    }

    #[test]
    fn a_garbage_display_stamp_shows_no_ring() {
        // The clock pins a garbage stamp to an end of i64; with any offset
        // the ring is simply not drawn, and a good stamp brings it back.
        for visual in [-250, -1, 0, 1, 250] {
            let mut c = Calibration::new(RATE);
            let CalCommand::Start { first, .. } = c.start_sync(visual) else { panic!() };
            for wild in [i64::MIN, i64::MIN + 1, i64::MAX - 1, i64::MAX] {
                c.frame(Some(0), Some(wild));
                assert_eq!(c.ring(), None, "visual {visual}, display {wild}");
            }
            c.frame(Some(0), Some(first - ms_to_frames(visual as f32, RATE)));
            assert_eq!(c.ring(), Some((0.0, true)), "visual {visual}");
        }
    }
}
