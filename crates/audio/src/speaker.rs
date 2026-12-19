//! Optional bass stage for the headset's built-in speakers.
//!
//! Small speakers barely play a 50 Hz kick, but the ear infers the missing
//! fundamental from its harmonics. The kick and the bass each get harmonics
//! two to four of their own low end (separately, so they never intermodulate),
//! and what lies below [`TRIM_HZ`] is turned down.
//!
//! Nothing here delays the signal. Off, the mixer output is bit-identical to a
//! mixer without the stage.

use crate::mixer::Biquad2;

/// The music bus is high-passed (12 dB/oct) here while the stage is on.
pub const TRIM_HZ: f32 = 80.0;
/// What feeds the harmonics: the sources' fundamentals only.
const SOURCE_HZ: f32 = 150.0;
/// The harmonics are kept between these.
const HARMONIC_LOW_HZ: f32 = 130.0;
const HARMONIC_HIGH_HZ: f32 = 900.0;
/// Level of the added harmonics, kick and bass: tuned on `pulsefire-sim speaker`
/// so that the kick comes back on small speakers, but is no louder on headphones.
const KICK_GAIN: f32 = 0.6;
const BASS_GAIN: f32 = 0.5;
/// Level of harmonics 2, 3 and 4 for a full-scale sine.
const H: [f32; 3] = [0.8, 0.6, 0.35];
/// Release of the level follower: longer than half a period at 40 Hz.
const RELEASE_SECS: f32 = 0.05;
/// Time constant of the on/off crossfade.
const RAMP_SECS: f32 = 0.01;

/// Harmonics of one mono source, proportional to its level.
struct Harmonics {
    source: Biquad2,
    low: Biquad2,
    high: Biquad2,
    env: f32,
    release: f32,
}

impl Harmonics {
    fn new(rate: u32) -> Self {
        Harmonics {
            source: Biquad2::lowpass(SOURCE_HZ, rate),
            low: Biquad2::highpass(HARMONIC_LOW_HZ, rate),
            high: Biquad2::lowpass(HARMONIC_HIGH_HZ, rate),
            env: 0.0,
            release: (-1.0 / (RELEASE_SECS * rate as f32)).exp(),
        }
    }

    fn reset(&mut self) {
        self.source.reset();
        self.low.reset();
        self.high.reset();
        self.env = 0.0;
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let s = self.source.run(0, x);
        self.env = (self.env * self.release).max(s.abs());
        if self.env < 1e-5 {
            self.env = 0.0;
        }
        // Chebyshev polynomials of the levelled source, without constant terms:
        // a sine in gives exactly harmonics 2, 3 and 4 (and a DC the filter removes).
        let u = if self.env > 0.0 { s / self.env } else { 0.0 };
        let u2 = u * u;
        let y = H[0] * 2.0 * u2 + H[1] * (4.0 * u2 - 3.0) * u + H[2] * 8.0 * u2 * (u2 - 1.0);
        self.high.run(0, self.low.run(0, y * self.env))
    }
}

pub(crate) struct SpeakerStage {
    on: bool,
    /// 0 = bypassed, 1 = fully on.
    mix: f32,
    ramp: f32,
    kick: Harmonics,
    bass: Harmonics,
    trim: Biquad2,
}

impl SpeakerStage {
    pub fn new(rate: u32) -> Self {
        SpeakerStage {
            on: false,
            mix: 0.0,
            ramp: 1.0 - (-1.0 / (RAMP_SECS * rate as f32)).exp(),
            kick: Harmonics::new(rate),
            bass: Harmonics::new(rate),
            trim: Biquad2::highpass(TRIM_HZ, rate),
        }
    }

    pub fn set(&mut self, on: bool) {
        self.on = on;
    }

    /// Whether the stage has anything to do (on, or still fading out).
    pub fn active(&self) -> bool {
        self.on || self.mix > 0.0
    }

    pub fn reset(&mut self) {
        self.kick.reset();
        self.bass.reset();
        self.trim.reset();
    }

    /// Adds the harmonics of one frame of kick and bass to `out`, and trims
    /// the bottom of `out` (the whole music bus, kick and bass included).
    #[inline]
    pub fn run(&mut self, out: &mut [f32], kick: &[f32], bass: &[f32]) {
        self.mix += (self.on as u8 as f32 - self.mix) * self.ramp;
        if !self.on && self.mix < 1e-4 {
            self.mix = 0.0;
            self.reset();
            return;
        }
        let h = KICK_GAIN * self.kick.run((kick[0] + kick[1]) * 0.5) + BASS_GAIN * self.bass.run((bass[0] + bass[1]) * 0.5);
        for (c, x) in out.iter_mut().enumerate() {
            let wet = self.trim.run(c, *x) + h;
            *x += (wet - *x) * self.mix;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    /// Amplitude of `hz` in `x` (whole periods assumed).
    fn tone(x: &[f32], hz: f32) -> f32 {
        let w = core::f32::consts::TAU * hz / RATE as f32;
        let (s, c) = x.iter().enumerate().fold((0.0, 0.0), |(s, c), (i, v)| (s + v * (w * i as f32).sin(), c + v * (w * i as f32).cos()));
        2.0 * (s * s + c * c).sqrt() / x.len() as f32
    }

    fn harmonics_of(hz: f32, amp: f32) -> Vec<f32> {
        let mut h = Harmonics::new(RATE);
        let w = core::f32::consts::TAU * hz / RATE as f32;
        let all: Vec<f32> = (0..2 * RATE as usize).map(|i| h.run(amp * (w * i as f32).sin())).collect();
        all[RATE as usize..].to_vec()
    }

    #[test]
    fn a_low_tone_gets_harmonics_in_proportion_to_its_level() {
        let loud = harmonics_of(60.0, 0.5);
        let quiet = harmonics_of(60.0, 0.05);
        for k in [2.0, 3.0, 4.0] {
            let (a, b) = (tone(&loud, 60.0 * k), tone(&quiet, 60.0 * k));
            assert!(a > 0.05, "harmonic {k}: {a}");
            assert!((a / b - 10.0).abs() < 0.1, "harmonic {k}: {a} {b}");
        }
        assert!(loud.iter().sum::<f32>().abs() / (RATE as f32) < 1e-3, "no DC");
    }

    #[test]
    fn mids_and_silence_add_nothing() {
        let mids = harmonics_of(2_000.0, 0.5);
        assert!(mids.iter().all(|x| x.abs() < 0.01));
        assert!(harmonics_of(60.0, 0.0).iter().all(|x| *x == 0.0));
    }

    use crate::mixer::{FrameEvent, Mixer};
    use crate::queue::SfxQueue;
    use crate::synth::{Instr, Patch};
    use std::sync::Arc;

    /// One second of kick, bass and pad; `on` sets the stage per block (by its first frame).
    fn play(on: impl Fn(usize) -> bool) -> Vec<f32> {
        let ev = |frame, i, freq, gate| FrameEvent { frame, patch: Patch::Instr(i), freq, vel: 0.8, gate, pan: 0.0, var: 0.5, layer: 0 };
        let mut events = vec![ev(0, Instr::Pad, 220.0, 0.9), ev(0, Instr::Bass, 55.0, 0.9)];
        events.extend((0..4).map(|k| ev(k * 12_000 + 100, Instr::Kick, 0.0, 0.1)));
        events.sort_by_key(|e| e.frame);
        let mut m = Mixer::new(RATE, Arc::new(SfxQueue::new()));
        let c = m.controls();
        m.load(Arc::from(events), 0);
        m.set_playing(true);
        let mut out = vec![0.0; 2 * RATE as usize];
        for (i, b) in out.chunks_mut(2 * 192).enumerate() {
            c.set_speaker(on(i * 192));
            m.render(b);
        }
        out
    }

    #[test]
    fn switching_the_stage_is_smooth_and_off_leaves_no_trace() {
        let off = play(|_| false);
        let on = play(|_| true);
        let both = play(|f| (9_600..28_800).contains(&f));
        assert!(off[..2 * 9_600] == both[..2 * 9_600], "identical before");
        // The crossfade is over well within 200 ms. Only the order in which
        // voices are summed differed meanwhile. The music's high-pass
        // remembers that rounding for a while, far below hearing.
        let left = off.iter().zip(&both).skip(2 * 38_400).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(left < 1e-5, "differs after by {left}");
        let jump = |x: &[f32]| x.windows(3).map(|w| (w[2] - w[0]).abs()).fold(0.0, f32::max);
        assert!(jump(&both) <= 1.1 * jump(&off).max(jump(&on)), "{} {} {}", jump(&both), jump(&off), jump(&on));
        assert!(on.iter().all(|x| x.is_finite() && x.abs() <= 1.0));
    }
}
