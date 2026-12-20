//! A slug dodged flies on past the head (GAME_DESIGN, Volleys). A wall's
//! whoosh is a broad, slow rush; a slug is small and fast, so its sound is a
//! thin zip: a whistle that drops most of an octave in the first few
//! hundredths of a second, as anything does that has just gone by, over a
//! hiss of bright air. Heard from the side it came from, and over within the
//! SFX tail. Its air takes the biome's tone, as the gunship's engine did;
//! its whistle is the slug's own everywhere, as the eye's whine is.

use super::super::{adv, decay, onepole, sine, Voice};
use super::{shade, tone_of};

/// The whistle starts here, as the slug is at the head, well above a beam's
/// buzz and the engine, and under where the eye's whine ends (2.8 kHz).
pub(crate) const ZIP_HZ: f32 = 1300.0;
/// Octaves it falls as the slug goes away, most of them at once.
const FALL: f32 = 0.9;
/// Seconds over which the fall is mostly done.
const FALL_SECS: f32 = 0.03;

impl Voice {
    /// One sample of a slug flying on past.
    pub(in crate::synth) fn slug_zip(&mut self, t: f32, dt: f32) -> f32 {
        let (bright, level, _) = shade(tone_of(self.var));
        let x = (t / self.len).min(1.0);
        let hz = self.freq * (-FALL * (1.0 - decay(t, FALL_SECS))).exp2();
        let whistle = sine(adv(&mut self.ph[1], hz, dt));
        let n = self.noise.next();
        let top = onepole(&mut self.lp, n, (5200.0 - 3000.0 * x) * bright, dt);
        let low = onepole(&mut self.ph[0], top, 1000.0 * bright, dt);
        let air = (top - low) * level;
        let env = (t / 0.003).min(1.0) * (1.0 - x).powi(2);
        (air * 0.4 + whistle * 0.14) * env * self.vel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::{Patch, Sfx, SFX_TAIL_SECS};

    const RATE: f32 = 48_000.0;

    fn render(variant: u32) -> Vec<f32> {
        let mut v = Voice::default();
        v.start(Patch::Sfx(Sfx::Whoosh), Sfx::whoosh_hz(variant), 0.6, 0.0, 0.0, Sfx::whoosh_var(variant), 1);
        let mut buf = vec![0.0f32; 2 * 48_000 / 2];
        v.render_add(&mut buf, 1.0 / RATE);
        assert!(!v.active, "never ended");
        buf.chunks(2).map(|f| f[0]).collect()
    }

    fn ms(m: f32) -> usize {
        (m * RATE / 1000.0) as usize
    }

    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt()
    }

    /// Level of one frequency in a stretch (Goertzel), per sample.
    fn at(s: &[f32], hz: f32) -> f32 {
        let w = 2.0 * std::f32::consts::PI * hz / RATE;
        let (mut a, mut b) = (0.0f32, 0.0f32);
        for &x in s {
            let c = x + 2.0 * w.cos() * a - b;
            b = a;
            a = c;
        }
        (a * a + b * b - 2.0 * w.cos() * a * b).sqrt() / s.len() as f32
    }

    /// Energy share below 400 Hz, as `overhead.rs` measures it.
    fn low_share(s: &[f32]) -> f32 {
        let (mut a, mut b) = (0.0, 0.0);
        let low: Vec<f32> = s.iter().map(|&x| onepole(&mut b, onepole(&mut a, x, 400.0, 1.0 / RATE), 400.0, 1.0 / RATE)).collect();
        (rms(&low) / rms(s)).powi(2)
    }

    fn edge(s: &[f32]) -> f32 {
        let d: Vec<f32> = s.windows(3).map(|w| w[2] - 2.0 * w[1] + w[0]).collect();
        rms(&d) / rms(s)
    }

    #[test]
    fn a_slug_zips_past_falling_in_pitch_and_is_gone_within_the_tail() {
        let end = ZIP_HZ * (-FALL).exp2();
        for seed in [1, 9, 0xBEEF] {
            let zip = render(Sfx::slug_variant(seed));
            // As it passes, the whistle is high; as it goes away, low.
            let (near, far) = (&zip[..ms(8.0)], &zip[ms(60.0)..ms(100.0)]);
            assert!(at(near, ZIP_HZ) > 2.0 * at(near, end), "{seed}: {} vs {}", at(near, ZIP_HZ), at(near, end));
            assert!(at(far, end * 1.05) > 2.0 * at(far, ZIP_HZ), "{seed}: {} vs {}", at(far, end), at(far, ZIP_HZ));
            let peak = zip.iter().fold(0f32, |m, s| m.max(s.abs()));
            assert!(peak > 0.05 && peak < 1.0, "peak {peak}");
            assert!(zip[..ms(1.0)].iter().all(|s| s.abs() < 0.3 * peak), "click at the start");
            assert!(zip[(SFX_TAIL_SECS * RATE) as usize + 1..].iter().all(|&s| s == 0.0));
            // Most of it while the slug is still close.
            let energy = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>();
            assert!(energy(&zip[..ms(50.0)]) > 0.6 * energy(&zip));
        }
    }

    #[test]
    fn a_slug_is_thinner_than_a_wall_and_as_easy_to_hear() {
        let zip = render(Sfx::slug_variant(99));
        let wall = render(Sfx::whoosh_variant(false, 99));
        let beam = render(Sfx::whoosh_variant(true, 99));
        // Brighter than anything else that goes by: it is no wall.
        assert!(edge(&zip[..ms(80.0)]) > 1.1 * edge(&wall[..ms(80.0)]));
        assert!(low_share(&zip) < low_share(&wall) && low_share(&wall) < low_share(&beam), "{}", low_share(&zip));
        // Within 4 dB of the wall's whoosh at the same gain.
        let db = 20.0 * (rms(&zip) / rms(&wall)).log10();
        assert!(db.abs() < 4.0, "slug {db:.1} dB against the wall");
    }

    #[test]
    fn its_air_takes_the_biomes_tone_and_its_whistle_does_not() {
        let tones = [-1.0, -0.5, 0.0, 0.5, 1.0];
        let v = Sfx::slug_variant(41);
        let all = tones.map(|t| render(Sfx::toned_whoosh(v, t)));
        let span = ms(0.0)..ms(60.0);
        let edges = all.each_ref().map(|s| edge(&s[span.clone()]));
        assert!(edges.windows(2).all(|w| w[1] > 1.02 * w[0]), "{edges:?}");
        let neutral = rms(&all[2][span.clone()]);
        for (t, s) in tones.iter().zip(&all) {
            let k = rms(&s[span.clone()]) / neutral;
            assert!((0.8..1.25).contains(&k), "at tone {t}: {k}");
        }
        assert_eq!(all[2], render(v), "tone 0 is the sound as designed");
    }
}
