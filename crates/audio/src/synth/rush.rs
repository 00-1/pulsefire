//! A wall or beam coming at the player, in the last beat before it arrives:
//! air that swells and brightens like something closing in, from the side
//! it blocks, and stops as it reaches the head. A cleared wall then passes
//! with its whoosh, which starts as bright as the rush ends and falls. A beam
//! comes darker, centred, with its buzz climbing to the pitch its overhead
//! whoosh slides down from. The two together are the obstacle's doppler.
//!
//! It glides, so it holds no note of the music, and it says when to move, not
//! where: the two-beat warning chirp already gave the way out.
//!
//! It takes the biome's tone, as the gunship does (`Gunship::tone_variant`):
//! darker and smoother over sea and snow, brighter over furnaces and steel,
//! where a wall's air is grainy, like gravel in it, and a beam's buzz keeps a
//! raw edge. Its timing and level stay the same.

use super::overhead::BUZZ_HZ;
use super::{onepole, pulse, Sfx, Voice};

/// Under the shortest beat in the catalogue (174 BPM, 0.345 s), so it starts
/// after the two-beat warning chirp is over at any tempo or practice speed.
pub(super) const RUSH_SECS: f32 = 0.3;
/// A beam's buzz climbs from this to [`BUZZ_HZ`] as it comes.
const BUZZ_FROM: f32 = 112.0;

/// A beam's buzz `x` of the way in: it glides up, so it keeps no pitch.
fn buzz_hz(x: f32) -> f32 {
    BUZZ_FROM * ((BUZZ_HZ / BUZZ_FROM).log2() * x).exp2()
}

/// A beam's [`Sfx::Rush`] `var` sits this far above a wall's, which is the
/// tone itself (-1 to 1).
const BEAM: f32 = 3.0;

impl Sfx {
    /// The `var` of a scheduled [`Sfx::Rush`]: a wall's or a beam's, in a
    /// biome of `tone` (-1 airy, 0 as designed, +1 gritty).
    pub fn rush_var(beam: bool, tone: f32) -> f32 {
        tone.clamp(-1.0, 1.0) + if beam { BEAM } else { 0.0 }
    }

    /// Whether a rush's `var` is a beam's, and its tone.
    pub fn rush_parts(var: f32) -> (bool, f32) {
        let beam = var > BEAM / 2.0;
        (beam, (var - if beam { BEAM } else { 0.0 }).clamp(-1.0, 1.0))
    }
}

impl Voice {
    /// A grain's level, 0.4 to 1.6, drawn afresh `hz` times a second: gravel
    /// in the air. Keeps its state in `ph[2]` and `ph[3]`.
    pub(super) fn grain(&mut self, hz: f32, dt: f32) -> f32 {
        let was = self.ph[2];
        if super::adv(&mut self.ph[2], hz, dt) < was || self.ph[3] < 0.1 {
            self.ph[3] = 0.4 + 1.2 * self.noise.next().abs();
        }
        self.ph[3]
    }

    /// One sample of an obstacle coming in ([`Sfx::rush_var`]).
    pub(super) fn rush(&mut self, t: f32, dt: f32) -> f32 {
        let x = (t / self.len).min(1.0);
        let (beam, tone) = Sfx::rush_parts(self.var);
        // Corners move an octave from end to end, as the gunship's do; the
        // level makes up for the band it gains or loses.
        let bright = (0.5 * tone).exp2();
        let level = bright.sqrt().recip();
        let grit = tone.max(0.0);
        // Closer each moment, so it grows faster towards the end.
        let swell = (t / 0.02).min(1.0) * x * x * x;
        let n = self.noise.next();
        let (from, to, floor) = if beam { (350.0, 1500.0, 220.0) } else { (700.0, 3200.0, 420.0) };
        let top = onepole(&mut self.lp, n, (from + (to - from) * x * x) * bright, dt);
        let low = onepole(&mut self.ph[0], top, floor * bright, dt);
        let mut air = (top - low) * swell * level;
        if grit > 0.0 && !beam {
            // Grains: a wall's air jumps in level at random, faster as it
            // comes. A beam's grit is in its buzz instead.
            air *= 1.0 + grit * (self.grain(90.0 + 160.0 * x, dt) - 1.0);
        }
        if !beam {
            return air * self.vel * 0.4;
        }
        // The buzz is rounded off brighter or darker with the air, and a
        // gritty one keeps some of its raw edge.
        let hz = buzz_hz(x);
        let p = super::adv(&mut self.ph[1], hz, dt);
        let raw = pulse(p, 0.3, hz * dt);
        let round = onepole(&mut self.lp2, raw, 700.0 * bright, dt);
        let buzz = (round + (raw - round) * 0.25 * grit) * swell * level;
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
        for var in [0.0, Sfx::rush_var(true, 0.0)] {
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
        let beam = render(Sfx::Rush, Sfx::rush_var(true, 0.0), 0.0);
        let late = at(0.2)..at(0.27);
        assert!(crossings(&beam[late.clone()]) < 0.7 * crossings(&wall[late.clone()]));
        // A coming, not the passing itself: its peak stays under the whoosh
        // that follows it, at the gains the game plays them (the whoosh's is
        // 0.6, the rushes' are in quest `obstacle_audio.rs`).
        let whoosh = render(Sfx::Whoosh, 0.0, 0.0);
        let overhead = render(Sfx::Whoosh, 0.0, Sfx::whoosh_hz(Sfx::whoosh_variant(true, 0)));
        let peak = |s: &[f32]| s.chunks(480).map(rms).fold(0.0, f32::max);
        // Still plainly heard under it.
        for (rush, gain, pass) in [(&wall, 0.7, &whoosh), (&beam, 0.8, &overhead)] {
            let (a, b) = (peak(rush) * gain / 0.6, peak(pass));
            assert!(a < 0.95 * b && a > 0.5 * b, "{a} vs {b}");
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

    /// How sharply the signal turns from one sample to the next, per level.
    fn edge(s: &[f32]) -> f32 {
        let d: Vec<f32> = s.windows(3).map(|w| w[2] - 2.0 * w[1] + w[0]).collect();
        rms(&d) / rms(s)
    }

    #[test]
    fn a_rush_takes_the_biomes_tone_at_about_the_same_level() {
        let tones = [-1.0, -0.5, 0.0, 0.5, 1.0];
        let span = at(0.12)..at(0.29);
        for beam in [false, true] {
            let neutral = render(Sfx::Rush, Sfx::rush_var(beam, 0.0), 0.0);
            let all = tones.map(|t| render(Sfx::Rush, Sfx::rush_var(beam, t), 0.0));
            // Brighter at every step from the sea to the furnace.
            for w in all.windows(2) {
                let (a, b) = (edge(&w[0][span.clone()]), edge(&w[1][span.clone()]));
                assert!(b > 1.05 * a, "beam={beam}: {a} -> {b}");
            }
            for (t, s) in tones.iter().zip(&all) {
                // The same warning in the mix in every biome.
                let k = rms(&s[span.clone()]) / rms(&neutral[span.clone()]);
                assert!((0.8..1.25).contains(&k), "beam={beam} at tone {t}: {k}");
                // Its timing is the biome's no matter.
                assert!(s[..48].iter().all(|x| x.abs() < 0.002), "beam={beam} at {t}");
                assert!(s[at(RUSH_SECS) + 48..].iter().all(|&x| x == 0.0));
                let (early, late) = (&s[at(0.02)..at(0.1)], &s[at(0.22)..at(0.27)]);
                assert!(rms(late) > 8.0 * rms(early), "beam={beam} at {t}");
            }
            assert_eq!(all[2], neutral, "0 is the rush as designed");
        }
        // Grit is grainy: its level jumps about from one 10 ms to the next,
        // where the airy rush only swells.
        let jumps = |t: f32| {
            let s = render(Sfx::Rush, Sfx::rush_var(false, t), 0.0);
            let l: Vec<f32> = s[at(0.2)..at(0.29)].chunks(at(0.004)).map(rms).collect();
            l.windows(2).map(|w| (w[1] / w[0]).ln().abs()).sum::<f32>() / (l.len() - 1) as f32
        };
        assert!(jumps(1.0) > 1.5 * jumps(-1.0), "{} vs {}", jumps(1.0), jumps(-1.0));
    }

    #[test]
    fn a_rush_var_carries_both_the_beam_and_the_tone() {
        for beam in [false, true] {
            for t in [-1.0, -0.3, 0.0, 0.7, 1.0] {
                let (b, tone) = Sfx::rush_parts(Sfx::rush_var(beam, t));
                assert_eq!(b, beam);
                assert!((tone - t).abs() < 1e-6);
            }
            assert_eq!(Sfx::rush_parts(Sfx::rush_var(beam, 9.0)), (beam, 1.0));
            assert_eq!(Sfx::rush_parts(Sfx::rush_var(beam, -9.0)), (beam, -1.0));
        }
        assert_eq!(Sfx::rush_parts(0.0), (false, 0.0), "an untoned wall sounds as designed");
    }
}
