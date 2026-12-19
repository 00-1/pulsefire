//! Feedback for events that used to borrow another event's sound: a good
//! one never sounds like a penalty, and no change of state passes unheard.

use super::*;

/// What the Overdrive charge just did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Charge {
    /// It is full: root and fifth.
    Full,
    /// It is spent: the same an octave up, and held.
    Spent,
    /// The double points are over: the fifth falls back to the root.
    Over,
    /// Pressed with nothing to spend: a soft tick.
    Refused,
}

impl Charge {
    /// Between the two notes, seconds.
    const STEP: f32 = 0.06;

    pub(super) fn length_secs(self) -> f32 {
        match self {
            Self::Full | Self::Over => 0.2,
            Self::Spent => 0.3,
            Self::Refused => 0.04,
        }
    }

    pub(super) fn sample(self, root: f32, t: f32) -> f32 {
        const FIFTH: f32 = 1.498_307_1;
        let note = |from: f32, ratio: f32, ring: f32| {
            let age = t - from;
            if age < 0.0 {
                return 0.0;
            }
            let p = age * root * ratio;
            (age / 0.002).min(1.0) * decay(age, ring) * (sine(p) + 0.2 * sine(2.0 * p))
        };
        match self {
            Self::Full => (note(0.0, 1.0, 0.07) + note(Self::STEP, FIFTH, 0.09)) * 0.2,
            Self::Spent => (note(0.0, 1.0, 0.16) + note(Self::STEP, FIFTH, 0.16)) * 0.2,
            Self::Over => (note(0.0, FIFTH, 0.05) + note(Self::STEP, 1.0, 0.07)) * 0.18,
            Self::Refused => sine(t * 310.0) * (t / 0.002).min(1.0) * decay(t, 0.012) * 0.3,
        }
    }
}

impl Voice {
    /// A slug bursts: a puff of noise whose band jumps from 1 to 3 kHz. No
    /// pitch, as it falls on no beat.
    pub(super) fn slug_pop(&mut self, t: f32, dt: f32) -> f32 {
        let hz = 1000.0 + 2000.0 * (t / 0.04).min(1.0);
        let n = self.noise.next();
        let top = onepole(&mut self.lp, n, hz * 1.4, dt);
        let low = onepole(&mut self.lp2, top, hz * 0.7, dt);
        (top - low) * (t / 0.001).min(1.0) * decay(t, 0.025) * self.vel * 1.1
    }

    /// A target comes apart in two: two short plucks of its note, a few
    /// cents apart, one to each side.
    pub(super) fn split(&mut self, t: f32, dt: f32) -> f32 {
        let f = if self.freq > 0.0 { self.freq } else { 660.0 } * 2.0;
        let env = (t / 0.001).min(1.0) * decay(t, 0.03) * self.vel * 0.16;
        let a = tri(adv(&mut self.ph[0], f * 0.994, dt)) * env;
        let b = tri(adv(&mut self.ph[1], f * 1.006, dt)) * env;
        self.side = 0.4 * (a - b) * ((self.len - t) / SFX_FADE_SECS).clamp(0.0, 1.0);
        a + b
    }

    /// Metal turns a shot away: partials in no simple ratio. `var` sets its
    /// size; the boss's armour is the largest.
    pub(super) fn clang(&mut self, t: f32, dt: f32) -> f32 {
        let f = 520.0 * (1.0 - 0.5 * self.var);
        let mut ring = 0.0;
        for (ph, (ratio, level, tau)) in self.ph.iter_mut().zip([(1.0, 0.6, 0.05), (2.76, 1.0, 0.035), (5.4, 0.5, 0.015)]) {
            ring += sine(adv(ph, f * ratio, dt)) * level * decay(t, tau);
        }
        ring * (t / 0.0005).min(1.0) * self.vel * 0.2
    }

    /// The boss gets away: its growl backwards, falling a fifth as it sinks.
    pub(super) fn boss_sink(&mut self, t: f32, dt: f32) -> f32 {
        let x = (t / self.len).min(1.0);
        let f = 110.0 * (0.585 * (1.0 - x) * (1.0 - x)).exp2();
        let saw = |p: f32| 2.0 * p - 1.0;
        let raw = saw(adv(&mut self.ph[0], f, dt)) + saw(adv(&mut self.ph[1], f * 1.012, dt));
        let dark = onepole(&mut self.lp, raw * 0.5, 500.0 - 240.0 * x, dt);
        let dark = onepole(&mut self.lp2, dark, 600.0, dt);
        let flutter = 0.8 + 0.2 * sine(adv(&mut self.ph[2], 19.0 - 6.0 * x, dt));
        dark * flutter * (t / 0.06).min(1.0) * (1.0 - x).powi(2) * self.vel * 0.8
    }
}
