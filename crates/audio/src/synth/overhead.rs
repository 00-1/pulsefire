//! A beam passing just over the head. A wall rushes by at the side; a beam
//! goes over and behind, so its air is darker, and the beam's own buzz
//! slides down as it leaves. The slide keeps no steady pitch, so it is no
//! note of the music, and it is all over within the SFX tail.

use super::{onepole, pulse, sine, Sfx, Voice};

/// Marks a [`Sfx::Whoosh`] variant for a beam passed overhead.
const OVERHEAD: u32 = 1 << 30;

/// The buzz falls from this to [`BUZZ_END`] Hz as the beam goes behind.
pub(super) const BUZZ_HZ: f32 = 150.0;
const BUZZ_END: f32 = 88.0;

impl Sfx {
    /// [`Sfx::Whoosh`] variant for an obstacle passed cleanly: `overhead`
    /// for a beam that was ducked, else a wall; `seed` varies the air.
    pub fn whoosh_variant(overhead: bool, seed: u32) -> u32 {
        (seed & !OVERHEAD) | if overhead { OVERHEAD } else { 0 }
    }

    /// The buzz a whoosh starts from: [`BUZZ_HZ`] overhead, 0 for a wall.
    pub fn whoosh_hz(variant: u32) -> f32 {
        if variant & OVERHEAD != 0 { BUZZ_HZ } else { 0.0 }
    }
}

impl Voice {
    /// One sample of a beam passing overhead (`self.freq` > 0).
    pub(super) fn overhead_whoosh(&mut self, t: f32, dt: f32) -> f32 {
        let x = (t / self.len).min(1.0);
        // Air: the wall's swell, an octave darker.
        let n = self.noise.next();
        let top = onepole(&mut self.lp, n, 1700.0 - 1200.0 * x, dt);
        let low = onepole(&mut self.ph[0], top, 220.0, dt);
        let air = (top - low) * (t / 0.025).min(1.0) * (1.0 - x);
        // Buzz: a narrow pulse, rounded off and flickering, that drops
        // about a ninth as it passes and fades a little after the air.
        let hz = self.freq * (BUZZ_END / BUZZ_HZ).powf(x);
        let p = super::adv(&mut self.ph[1], hz, dt);
        let raw = pulse(p, 0.3, hz * dt);
        let round = onepole(&mut self.lp2, raw, 700.0, dt);
        let flicker = 0.75 + 0.25 * sine(super::adv(&mut self.ph[2], 41.0, dt));
        let buzz = round * flicker * (t / 0.012).min(1.0) * (1.0 - x).powf(1.5);
        (air * 0.5 + buzz * 0.2) * self.vel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{Patch, SFX_TAIL_SECS};

    const RATE: f32 = 48_000.0;

    /// Mono render of a whoosh as the mixer starts it for `variant`.
    fn render(variant: u32) -> Vec<f32> {
        let mut v = Voice::default();
        v.start(Patch::Sfx(Sfx::Whoosh), Sfx::whoosh_hz(variant), 0.6, 0.0, 0.0, 0.37, 1);
        let mut buf = vec![0.0f32; 2 * 48_000 / 2];
        v.render_add(&mut buf, 1.0 / RATE);
        assert!(!v.active, "never ended");
        buf.chunks(2).map(|f| f[0]).collect()
    }

    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt()
    }

    /// Energy share below 400 Hz, from a two-pole low-pass of the signal.
    fn low_share(s: &[f32]) -> f32 {
        let (mut a, mut b) = (0.0, 0.0);
        let low: Vec<f32> = s.iter().map(|&x| onepole(&mut b, onepole(&mut a, x, 400.0, 1.0 / RATE), 400.0, 1.0 / RATE)).collect();
        (rms(&low) / rms(s)).powi(2)
    }

    #[test]
    fn the_flag_survives_any_seed_and_only_marks_overhead() {
        for seed in [0, 7, u32::MAX, 1 << 30, 0xBEEF] {
            assert_eq!(Sfx::whoosh_hz(Sfx::whoosh_variant(true, seed)), BUZZ_HZ);
            assert_eq!(Sfx::whoosh_hz(Sfx::whoosh_variant(false, seed)), 0.0);
        }
    }

    #[test]
    fn a_beam_overhead_is_darker_than_a_wall_and_as_loud() {
        let wall = render(Sfx::whoosh_variant(false, 99));
        let beam = render(Sfx::whoosh_variant(true, 99));
        let (w, b) = (low_share(&wall), low_share(&beam));
        assert!(b > 10.0 * w, "beam low share {b} vs wall {w}");
        // Equally easy to hear: within 4 dB of the wall.
        let db = 20.0 * (rms(&beam) / rms(&wall)).log10();
        assert!(db.abs() < 4.0, "beam {db:.1} dB against the wall");
        let peak = beam.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!(peak < 1.0, "peak {peak}");
    }

    #[test]
    fn it_starts_without_a_click_and_ends_inside_the_tail() {
        let beam = render(Sfx::whoosh_variant(true, 5));
        let ms = |m: f32| (m * RATE / 1000.0) as usize;
        let peak = beam.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!(beam[..ms(2.0)].iter().all(|s| s.abs() < 0.15 * peak), "click at the start");
        let end = (SFX_TAIL_SECS * RATE) as usize + 1;
        assert!(beam[end..].iter().all(|&s| s == 0.0), "rings past {SFX_TAIL_SECS} s");
    }

    #[test]
    fn the_buzz_falls_and_holds_no_steady_pitch() {
        // Zero crossings under the air's band, in the first and last
        // thirds, follow the buzz's pitch down.
        let beam = render(Sfx::whoosh_variant(true, 3));
        let (mut a, mut b) = (0.0, 0.0);
        let low: Vec<f32> = beam.iter().map(|&x| onepole(&mut b, onepole(&mut a, x, 180.0, 1.0 / RATE), 180.0, 1.0 / RATE)).collect();
        let n = (SFX_TAIL_SECS * RATE) as usize / 3;
        let rate = |s: &[f32]| s.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f32 / (s.len() as f32 / RATE);
        let (first, last) = (rate(&low[..n]), rate(&low[2 * n..3 * n]));
        assert!(first > last * 1.15, "buzz {first:.0} Hz then {last:.0} Hz");
    }
}
