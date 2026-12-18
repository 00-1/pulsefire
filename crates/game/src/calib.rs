//! Calibration screens (GAME_DESIGN §7 "Calibration flow"), driving the
//! maths in `pulsefire_core::calibration`:
//!
//! 1. audio tap-along (24 clicks at 100 BPM) -> input offset;
//! 2. silent flashes (16 at 600 ms) -> visual offset;
//! 3. check: eight Pulse targets (`calibration::verify_chart`) over a click
//!    track, judged by the host's real gameplay with the new offsets; the
//!    mean error can be applied and the input offset nudged in 2 ms steps.
//!
//! The host plays the stimuli on a fresh stream whose song frame 0 is the
//! stream start (`CalCommand::Start`), reports the audio-clock song frame and
//! the display frame every frame, and forwards trigger edges as song frames
//! (converted exactly like shots, but without the input offset).

use pulsefire_core::calibration::{TapError, TapResult, TapSession};
pub use pulsefire_core::calibration::{Stimulus, HIST_BINS};

/// Seconds between the stream starting and the first stimulus.
pub const LEAD_SECS: f64 = 1.5;
/// How long a visual flash stays lit.
pub const FLASH_SECS: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalCommand {
    /// Start a stream: song frame 0 at stream start; stimuli at
    /// `first + i * period` for `i < count`. Clicks are audible (accent
    /// every 4th); flashes need only the clock (play silence).
    Start { stimulus: Stimulus, first: i64, period: i64, count: usize },
    /// Step 3: play `calibration::verify_chart()` from song frame 0 with
    /// clicks at `i * period` for `i < count` (accent every 4th), judged like
    /// a song with the current offsets; report with `verify_finished`.
    Verify { period: i64, count: usize },
    /// Stop the calibration stream (and a step 3 run).
    Stop,
}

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
    Intro(Stimulus),
    Running(TapSession),
    Review(Stimulus, Result<TapResult, TapError>),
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
        Calibration { step: Step::Intro(Stimulus::Click), rate, now: None, display: None, taps: 0, last_tap_t: f64::MIN }
    }

    pub fn first_frame(&self) -> i64 {
        (LEAD_SECS * f64::from(self.rate)) as i64
    }

    /// Begins a step; returns the host command.
    pub fn start(&mut self, stimulus: Stimulus) -> CalCommand {
        let first = self.first_frame();
        let session = match stimulus {
            Stimulus::Click => TapSession::audio(self.rate, first),
            Stimulus::Flash => TapSession::visual(self.rate, first),
        };
        let cmd = CalCommand::Start { stimulus, first, period: session.period_frames(), count: session.stimuli().count() };
        self.step = Step::Running(session);
        self.now = None;
        self.display = None;
        self.taps = 0;
        cmd
    }

    /// Begins step 3; returns the host command.
    pub fn start_verify(&mut self) -> CalCommand {
        self.step = Step::Verifying;
        self.now = None;
        self.display = None;
        CalCommand::Verify { period: i64::from(self.rate) * 60 / i64::from(pulsefire_core::calibration::TAP_BPM), count: VERIFY_CLICKS }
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
        self.step = Step::Review(s.stimulus, r);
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

    /// True while a visual flash should be lit at the current display frame.
    pub fn flash_lit(&self) -> bool {
        let Step::Running(s) = &self.step else { return false };
        if s.stimulus != Stimulus::Flash {
            return false;
        }
        let Some(d) = self.display else { return false };
        let lit = (FLASH_SECS * f64::from(self.rate)) as i64;
        s.stimuli().any(|f| d >= f && d < f + lit)
    }
}

pub fn error_text(e: &TapError) -> (String, String) {
    match e {
        TapError::TooFewTaps { got, need } => ("NOT ENOUGH TAPS".into(), format!("GOT {got}, NEED {need}")),
        TapError::Unsteady { mad_ms } => ("TAPS TOO UNEVEN".into(), format!("SPREAD {mad_ms:.0} MS, MAX 25")),
        TapError::OutOfRange { median_ms } => ("OFFSET OUT OF RANGE".into(), format!("{median_ms:+.0} MS")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    #[test]
    fn audio_step_runs_to_a_review_with_the_tapped_offset() {
        let mut c = Calibration::new(RATE);
        let CalCommand::Start { first, period, count, stimulus } = c.start(Stimulus::Click) else { panic!() };
        assert_eq!((stimulus, count, first), (Stimulus::Click, 24, 72_000));
        let late = 20 * 48;
        for i in 0..count as i64 {
            let jitter = [0, 96, -96, 48][(i % 4) as usize];
            assert!(c.tap(first + i * period + late + jitter, 0.0));
            assert!(!c.frame(Some(first + i * period + late + jitter), None));
        }
        assert_eq!(c.progress(), Some((24, 24)));
        assert!(c.frame(Some(first + count as i64 * period), None));
        let Step::Review(Stimulus::Click, Ok(r)) = &c.step else { panic!("{:?}", c.step) };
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
    fn flashes_light_on_schedule_only() {
        let mut c = Calibration::new(RATE);
        let CalCommand::Start { first, period, .. } = c.start(Stimulus::Flash) else { panic!() };
        c.frame(Some(0), Some(first + 10));
        assert!(c.flash_lit());
        c.frame(Some(0), Some(first + period / 2));
        assert!(!c.flash_lit());
        c.frame(Some(0), Some(first - 1));
        assert!(!c.flash_lit());
    }
}
