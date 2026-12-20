//! A wall or beam that hits the player breaks on them. The mine's crunch says
//! "hit" at once, as it does for a mine. Under it, and after it, this says
//! what hit: a wall comes apart as a low slab knocked over with its rubble
//! tumbling off to the side it blocked; a beam's buzz, the one its rush
//! climbed, shorts out and falls in a crackle. So the rush that came gets its
//! answer in the same voice whether the player got past or not.
//!
//! It glides down, so it holds no note of the music, and it stays under the
//! crunch's peak, so the judgement is still the crunch. It takes the biome's
//! tone, as the rush and the whoosh do: darker and softer over sea and snow,
//! harder and grainier over furnaces and steel, at about the same level.

use super::overhead::BUZZ_HZ;
use super::{adv, decay, onepole, pulse, tri, Sfx, Voice};

/// Long enough to be heard after the crunch (150 ms), short of a beat at the
/// fastest song (174 BPM, 0.345 s).
pub(super) const SMASH_SECS: f32 = 0.3;
/// A beam's [`Sfx::Smash`] variant carries this bit; the low bits are the
/// tone, -1 to 1, as 0 to 2000.
const BEAM_BIT: u32 = 1 << 16;

impl Sfx {
    /// The variant of a [`Sfx::Smash`]: a wall's or a beam's, in a biome of
    /// `tone` (-1 airy, 0 as designed, +1 gritty).
    pub fn smash_variant(beam: bool, tone: f32) -> u32 {
        let tone = ((tone.clamp(-1.0, 1.0) + 1.0) * 1000.0).round() as u32;
        tone | if beam { BEAM_BIT } else { 0 }
    }

    /// The voice's `var` for a [`Sfx::smash_variant`]: as a rush's
    /// ([`Sfx::rush_var`]), so the two read the same way.
    pub(crate) fn smash_var(variant: u32) -> f32 {
        let tone = (variant & (BEAM_BIT - 1)).min(2000) as f32 / 1000.0 - 1.0;
        Sfx::rush_var(variant & BEAM_BIT != 0, tone)
    }
}

/// A shorted beam's buzz `t` seconds in: from where its rush ended, falling
/// more than an octave, fast at first.
fn short_hz(t: f32) -> f32 {
    BUZZ_HZ * (0.4 + 0.6 * decay(t, 0.05))
}

impl Voice {
    /// One sample of an obstacle breaking on the player ([`Sfx::smash_variant`]).
    pub(super) fn smash(&mut self, t: f32, dt: f32) -> f32 {
        let x = (t / self.len).min(1.0);
        let (beam, tone) = Sfx::rush_parts(self.var);
        // Corners move an octave from end to end, as the rush's do; the level
        // makes up for the band it gains or loses.
        let bright = (0.5 * tone).exp2();
        let level = bright.sqrt().recip();
        let grit = tone.max(0.0);
        // A 3 ms start under the crunch's transient, then a straight fade to its end.
        let shape = (t / 0.003).min(1.0) * (1.0 - x);
        let n = self.noise.next();
        if beam {
            // The buzz shorts out: it drops more than an octave at once, and
            // breaks up into crackle as it goes, harder where gritty.
            let hz = short_hz(t);
            let p = adv(&mut self.ph[0], hz, dt);
            let raw = pulse(p, 0.3, hz * dt);
            let round = onepole(&mut self.lp2, raw, 900.0 * bright, dt);
            let buzz = round + (raw - round) * 0.3 * grit;
            let crackle = self.grain(60.0 + 40.0 * (1.0 - x), dt) - 0.4;
            let spark = onepole(&mut self.lp, n, 2400.0 * bright, dt) * decay(t, 0.05);
            return (buzz * (0.5 + 0.5 * crackle) * 0.22 + spark * 0.25) * level * shape * self.vel;
        }
        // A slab knocked over: a dull knock that falls, with its overtones
        // over the bus's high-pass, and its rubble slowing as it settles.
        let hz = 90.0 + 150.0 * decay(t, 0.04);
        let knock = tri(adv(&mut self.ph[0], hz, dt)) * decay(t, 0.09);
        let knock = onepole(&mut self.lp2, knock, 1100.0 * bright, dt);
        let top = onepole(&mut self.lp, n, (500.0 + 1800.0 * decay(t, 0.08)) * bright, dt);
        let low = onepole(&mut self.ph[1], top, 200.0 * bright, dt);
        let mut rubble = top - low;
        rubble *= 1.0 + (0.4 + 0.6 * grit) * (self.grain(70.0 - 40.0 * x, dt) - 1.0);
        (knock * 0.2 + rubble * 0.55) * level * shape * self.vel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{Patch, Sfx};

    const RATE: f32 = 48_000.0;

    fn render(sfx: Sfx, var: f32) -> Vec<f32> {
        let mut v = Voice::default();
        v.start(Patch::Sfx(sfx), 0.0, 1.0, 0.0, 0.0, var, 1);
        let mut buf = vec![0.0f32; 2 * 48_000 / 2];
        v.render_add(&mut buf, 1.0 / RATE);
        assert!(!v.active, "never ended");
        buf.chunks(2).map(|f| f[0]).collect()
    }

    fn smash(beam: bool, tone: f32) -> Vec<f32> {
        render(Sfx::Smash, Sfx::smash_var(Sfx::smash_variant(beam, tone)))
    }

    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt()
    }

    fn peak(s: &[f32]) -> f32 {
        s.iter().fold(0.0, |m, x| m.max(x.abs()))
    }

    fn at(secs: f32) -> usize {
        (secs * RATE) as usize
    }

    /// How sharply the signal turns from one sample to the next, per level.
    fn edge(s: &[f32]) -> f32 {
        let d: Vec<f32> = s.windows(3).map(|w| w[2] - 2.0 * w[1] + w[0]).collect();
        rms(&d) / rms(s)
    }

    /// Rising zero crossings per second of a signal low-passed at `hz`: its pitch.
    fn pitch(s: &[f32], hz: f32) -> f32 {
        let (mut a, mut b) = (0.0f32, 0.0f32);
        let f: Vec<f32> = s.iter().map(|&x| {
            let y = onepole(&mut a, x, hz, 1.0 / RATE);
            onepole(&mut b, y, hz, 1.0 / RATE)
        }).collect();
        f.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f32 / (s.len() as f32 / RATE)
    }

    #[test]
    fn a_smash_is_under_the_crunch_and_carries_on_after_it() {
        assert_eq!(Sfx::Smash.length_secs(), SMASH_SECS);
        let crunch = render(Sfx::MineHit, 0.5);
        for beam in [false, true] {
            let s = smash(beam, 0.0);
            // At once, but under the crunch's peak: the crunch says "hit".
            assert!(peak(&s[..at(0.01)]) > 0.1 * peak(&crunch), "beam={beam}");
            assert!(peak(&s) < 0.9 * peak(&crunch), "beam={beam}: {} vs {}", peak(&s), peak(&crunch));
            // Still heard once the crunch is over, then gone without a click.
            assert!(rms(&s[at(0.16)..at(0.22)]) > 0.1 * rms(&s[..at(0.06)]), "beam={beam}");
            assert!(rms(&s[at(0.16)..at(0.22)]) > 0.004, "beam={beam}");
            assert!(s[at(SMASH_SECS) + 48..].iter().all(|&x| x == 0.0));
            assert!(peak(&s[at(SMASH_SECS) - 96..at(SMASH_SECS)]) < 0.01, "beam={beam}");
        }
    }

    #[test]
    fn a_beams_buzz_falls_from_where_its_rush_ended() {
        // Starts at the pitch its rush climbed to, and only falls, more than
        // an octave: it holds no note.
        assert_eq!(short_hz(0.0), BUZZ_HZ);
        assert!(short_hz(SMASH_SECS) < 0.45 * BUZZ_HZ);
        let steps: Vec<f32> = (0..=100).map(|i| short_hz(SMASH_SECS * i as f32 / 100.0)).collect();
        assert!(steps.windows(2).all(|w| w[1] < w[0]));
        // And it is heard to fall.
        let s = smash(true, 0.0);
        let (early, late) = (pitch(&s[..at(0.05)], 300.0), pitch(&s[at(0.15)..at(0.28)], 300.0));
        assert!(late < 0.7 * early && early > 90.0, "{early} -> {late}");
    }

    #[test]
    fn a_smash_takes_the_biomes_tone_at_about_the_same_level() {
        let tones = [-1.0, -0.5, 0.0, 0.5, 1.0];
        let span = at(0.01)..at(0.25);
        for beam in [false, true] {
            let all = tones.map(|t| smash(beam, t));
            for w in all.windows(2) {
                let (a, b) = (edge(&w[0][span.clone()]), edge(&w[1][span.clone()]));
                assert!(b > 1.02 * a, "beam={beam}: {a} -> {b}");
            }
            let (a, b) = (edge(&all[0][span.clone()]), edge(&all[4][span.clone()]));
            assert!(b > 1.3 * a, "beam={beam}: {a} -> {b} end to end");
            for (t, s) in tones.iter().zip(&all) {
                let k = rms(&s[span.clone()]) / rms(&all[2][span.clone()]);
                assert!((0.8..1.25).contains(&k), "beam={beam} at tone {t}: {k}");
                assert!(s[at(SMASH_SECS) + 48..].iter().all(|&x| x == 0.0));
            }
        }
    }

    #[test]
    fn a_smash_variant_carries_the_beam_and_the_tone() {
        for beam in [false, true] {
            for t in [-1.0, -0.37, 0.0, 0.6, 1.0] {
                let (b, tone) = Sfx::rush_parts(Sfx::smash_var(Sfx::smash_variant(beam, t)));
                assert_eq!(b, beam);
                assert!((tone - t).abs() < 0.6e-3, "{t} -> {tone}");
            }
            assert_eq!(Sfx::smash_variant(beam, 9.0), Sfx::smash_variant(beam, 1.0));
            assert_eq!(Sfx::smash_variant(beam, -9.0), Sfx::smash_variant(beam, -1.0));
        }
    }
}
