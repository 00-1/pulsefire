//! A wall or beam coming at the player, in the last beat before it arrives:
//! air that swells and brightens like something closing in, from the side
//! it blocks, and stops as it reaches the head. A cleared wall then passes
//! with its whoosh, which starts as bright as the rush ends and falls. A beam
//! comes darker, centred, with its buzz climbing to the pitch its overhead
//! whoosh slides down from. The two together are the obstacle's doppler.
//!
//! It glides, so it holds no note of the music, and it says when to move, not
//! where: the two-beat warning chirp already gave the way out.

use super::overhead::BUZZ_HZ;
use super::{onepole, pulse, Voice};

/// Under the shortest beat in the catalogue (174 BPM, 0.345 s), so it starts
/// after the two-beat warning chirp is over at any tempo or practice speed.
pub(super) const RUSH_SECS: f32 = 0.3;
/// A beam's buzz climbs from this to [`BUZZ_HZ`] as it comes.
const BUZZ_FROM: f32 = 112.0;

/// A beam's buzz `x` of the way in: it glides up, so it keeps no pitch.
fn buzz_hz(x: f32) -> f32 {
    BUZZ_FROM * ((BUZZ_HZ / BUZZ_FROM).log2() * x).exp2()
}

impl Voice {
    /// One sample of an obstacle coming in: a wall, or a beam when `var` is 1.
    pub(super) fn rush(&mut self, t: f32, dt: f32) -> f32 {
        let x = (t / self.len).min(1.0);
        let beam = self.var > 0.5;
        // Closer each moment, so it grows faster towards the end.
        let swell = (t / 0.02).min(1.0) * x * x * x;
        let n = self.noise.next();
        let (from, to, floor) = if beam { (350.0, 1500.0, 220.0) } else { (700.0, 3200.0, 420.0) };
        let top = onepole(&mut self.lp, n, from + (to - from) * x * x, dt);
        let low = onepole(&mut self.ph[0], top, floor, dt);
        let air = (top - low) * swell;
        if !beam {
            return air * self.vel * 0.4;
        }
        let hz = buzz_hz(x);
        let p = super::adv(&mut self.ph[1], hz, dt);
        let buzz = onepole(&mut self.lp2, pulse(p, 0.3, hz * dt), 700.0, dt) * swell;
        (air * 0.3 + buzz * 0.12) * self.vel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{Patch, Sfx};

    const RATE: f32 = 48_000.0;

    fn render(sfx: Sfx, var: f32, freq: f32) -> Vec<f32> {
        let mut v = Voice::default();
        v.start(Patch::Sfx(sfx), freq, 0.6, 0.0, 0.0, var, 1);
        let mut buf = vec![0.0f32; 2 * 48_000 / 2];
        v.render_add(&mut buf, 1.0 / RATE);
        assert!(!v.active, "never ended");
        buf.chunks(2).map(|f| f[0]).collect()
    }

    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt()
    }

    fn at(secs: f32) -> usize {
        (secs * RATE) as usize
    }

    /// Zero crossings per second: a rough brightness of noise, or a pitch.
    fn crossings(s: &[f32]) -> f32 {
        s.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count() as f32 / (s.len() as f32 / RATE)
    }

    #[test]
    fn a_rush_closes_in_and_stops_as_it_arrives() {
        assert_eq!(Sfx::Rush.length_secs(), RUSH_SECS);
        for var in [0.0, 1.0] {
            let s = render(Sfx::Rush, var, 0.0);
            let (early, late) = (&s[at(0.02)..at(0.1)], &s[at(0.22)..at(0.27)]);
            // Grows steeply, starts without a click, silent after its length.
            assert!(rms(late) > 8.0 * rms(early), "{var}: {} -> {}", rms(early), rms(late));
            assert!(s[..48].iter().all(|x| x.abs() < 0.002));
            assert!(s[at(RUSH_SECS) + 48..].iter().all(|&x| x == 0.0));
            // Brighter as it comes.
            assert!(crossings(late) > 1.2 * crossings(&s[at(0.1)..at(0.17)]), "{var}");
        }
    }

    #[test]
    fn a_beam_comes_darker_than_a_wall_and_neither_outshouts_its_whoosh() {
        let wall = render(Sfx::Rush, 0.0, 0.0);
        let beam = render(Sfx::Rush, 1.0, 0.0);
        let late = at(0.2)..at(0.27);
        assert!(crossings(&beam[late.clone()]) < 0.7 * crossings(&wall[late.clone()]));
        // A coming, not the passing itself: its peak stays under the whoosh
        // that follows it at the same gain.
        let whoosh = render(Sfx::Whoosh, 0.0, 0.0);
        let overhead = render(Sfx::Whoosh, 0.0, Sfx::whoosh_hz(Sfx::whoosh_variant(true, 0)));
        let peak = |s: &[f32]| s.chunks(480).map(rms).fold(0.0, f32::max);
        // Still plainly heard under it.
        for (rush, pass) in [(&wall, &whoosh), (&beam, &overhead)] {
            let (a, b) = (peak(rush), peak(pass));
            assert!(a < 0.8 * b && a > 0.4 * b, "{a} vs {b}");
        }
    }

    #[test]
    fn a_beams_buzz_climbs_to_where_its_overhead_whoosh_starts() {
        assert!((buzz_hz(0.0) - BUZZ_FROM).abs() < 0.01);
        assert!((buzz_hz(1.0) - BUZZ_HZ).abs() < 0.01);
        let steps: Vec<f32> = (0..=100).map(|i| buzz_hz(i as f32 / 100.0)).collect();
        assert!(steps.windows(2).all(|w| w[1] > w[0]), "only ever climbs, so holds no note");
        // The overhead whoosh starts its buzz from that same pitch.
        assert_eq!(Sfx::whoosh_hz(Sfx::whoosh_variant(true, 5)), BUZZ_HZ);
    }
}
