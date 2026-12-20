//! The gunship that fires a slug (GAME_DESIGN, Volleys): it is heard coming
//! in on its side, and breaking a moment after its slug.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gunship {
    /// Its engine climbs as it swoops in and is gone before the slug is
    /// fired, so it never covers the bark.
    Swoop,
    /// Its eye charges: a thin whine that climbs two octaves and flutters
    /// faster, and ends on the frame its slug is fired, so the bark lands
    /// where it peaks. Starts after the engine has faded.
    Gather,
    /// It turns away with its slug still in the air: the engine falls and
    /// darkens as it goes, and is gone before the slug lands.
    Leave,
    /// It breaks, far off: low, and after the crunch of its slug.
    Boom,
}

/// The shot needs this long to get from the slug to the gunship: as its
/// pieces hang before they fly (`quest/src/obstacles/gunner.rs`).
const BOOM_AFTER: f32 = 0.07;
/// About as long as its eye takes to light (`gunner.rs`), and short enough
/// to start after the engine (0.4 s before the shot) is almost gone.
const GATHER_SECS: f32 = 0.42;
/// Shorter than its turn (`OUT_SECS` in `gunner.rs`, 0.5 s), so the slug's
/// own sound as it passes or strikes has the air to itself.
const LEAVE_SECS: f32 = 0.4;

impl Gunship {
    /// A feedback command's variant carrying a biome's `tone` for the
    /// engine and the break: -1 airy and soft (sea, snow, open downs),
    /// 0 as designed, +1 gritty and hard (furnace, steel). The scheduled
    /// engine carries it in its event's `var` instead.
    pub fn tone_variant(tone: f32) -> u32 {
        (tone.clamp(-1.0, 1.0) * 1000.0).round() as i32 as u32
    }

    /// The tone back from [`Self::tone_variant`]; 0 is the designed sound.
    pub(crate) fn tone_of(variant: u32) -> f32 {
        (variant as i32 as f32 / 1000.0).clamp(-1.0, 1.0)
    }

    pub(super) fn length_secs(self) -> f32 {
        match self {
            Self::Swoop => 0.9,
            Self::Gather => GATHER_SECS,
            Self::Leave => LEAVE_SECS,
            Self::Boom => 0.5,
        }
    }
}

impl Voice {
    pub(super) fn gunship(&mut self, what: Gunship, t: f32, dt: f32) -> f32 {
        match what {
            Gunship::Swoop => {
                // Two rotors a little apart beat against each other, under
                // a low-pass that stays below the hits, with air around them.
                let x = (t / self.len).min(1.0);
                let f = 150.0 * (1.3 * (x / 0.7).min(1.0)).exp2();
                let raw = self.rotors(f, dt);
                let air = self.noise.next() * 0.35;
                let corner = (500.0 + 500.0 * x) * self.bright();
                let dark = onepole(&mut self.lp, raw + air, corner, dt);
                let swell = (x / 0.65).min(1.0).powi(2) * ((1.0 - x) / 0.35).min(1.0);
                dark * swell * self.vel * 0.5
            }
            Gunship::Gather => {
                // Gliding, so it holds no note of the music; quieter than the
                // engine, and thin, so it sits above the hits' body.
                let x = (t / self.len).min(1.0);
                let f = 700.0 * (2.0 * x * x).exp2();
                let p = adv(&mut self.ph[0], f, dt);
                let buzz = tri(adv(&mut self.ph[1], f * 0.5, dt));
                let flutter = 0.65 + 0.35 * sine(adv(&mut self.ph[2], 8.0 + 28.0 * x, dt));
                let swell = (t / 0.01).min(1.0) * x * x;
                (sine(p) + 0.25 * buzz) * flutter * swell * self.vel * 0.3
            }
            Gunship::Leave => {
                // The swoop's rotors from where they ended, falling more than
                // an octave as it goes, under a low-pass that closes.
                let x = (t / self.len).min(1.0);
                let f = 370.0 * (-1.6 * x).exp2();
                let raw = self.rotors(f, dt);
                let air = self.noise.next() * 0.35;
                let corner = (1000.0 - 750.0 * x) * self.bright();
                let dark = onepole(&mut self.lp, raw + air, corner, dt);
                let fade = (t / 0.015).min(1.0) * (1.0 - x).powi(2);
                dark * fade * self.vel * 0.5
            }
            Gunship::Boom => {
                // Audible on the headset's small speakers, so not all bass.
                let n = self.noise.next();
                let t = t - BOOM_AFTER;
                if t < 0.0 {
                    return 0.0;
                }
                let thud = sine(adv(&mut self.ph[0], 70.0 + 110.0 * decay(t, 0.05), dt)) * decay(t, 0.12);
                let corner = (250.0 + 1400.0 * decay(t, 0.06)) * self.bright();
                let rubble = onepole(&mut self.lp, n, corner, dt) * decay(t, 0.14);
                (thud * 0.6 + rubble * 1.1) * (t / 0.004).min(1.0) * self.vel * 0.5
            }
        }
    }

    /// The biome's tone ([`Gunship::tone_variant`]), whichever way it came.
    fn tone(&self) -> f32 {
        self.var.clamp(-1.0, 1.0)
    }

    /// The engine's two rotors a little apart, at half level. In a gritty
    /// biome they sit further apart, so they beat rougher, and are pushed
    /// towards a squared-off edge; in an airy one closer, so they hum smoother.
    fn rotors(&mut self, f: f32, dt: f32) -> f32 {
        let (grit, airy) = (self.tone().max(0.0), (-self.tone()).max(0.0));
        let apart = 1.07 + 0.05 * grit - 0.04 * airy;
        let raw = tri(adv(&mut self.ph[0], f, dt)) + tri(adv(&mut self.ph[1], f * apart, dt));
        // Squared off by a hard clip, at about the level it had.
        let hard = (raw * 3.0).clamp(-2.0, 2.0) * 0.55;
        (raw + (hard - raw) * grit) * 0.5
    }

    /// Low-pass corners scale with the tone: darker where airy, harder where
    /// gritty, an octave apart from end to end.
    fn bright(&self) -> f32 {
        (0.5 * self.tone()).exp2()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(what: Gunship) -> Vec<f32> {
        render_toned(what, 0.0)
    }

    fn render_toned(what: Gunship, tone: f32) -> Vec<f32> {
        let mut v = Voice::default();
        v.start(Patch::Sfx(Sfx::Gunship(what)), 0.0, 1.0, 0.0, 0.0, tone, 1);
        let mut buf = vec![0.0f32; 2 * 48_000];
        v.render_add(&mut buf, 1.0 / 48_000.0);
        buf.chunks(2).map(|f| f[0]).collect()
    }

    #[test]
    fn the_engine_swells_and_fades_and_the_boom_comes_after_the_crunch() {
        let level = |x: &[f32], from: f32, to: f32| {
            let x = &x[(from * 48_000.0) as usize..(to * 48_000.0) as usize];
            (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
        };
        let swoop = render(Gunship::Swoop);
        assert!(level(&swoop, 0.5, 0.6) > 4.0 * level(&swoop, 0.0, 0.2));
        assert!(level(&swoop, 0.85, 0.9) < 0.3 * level(&swoop, 0.5, 0.6));
        let boom = render(Gunship::Boom);
        assert!(level(&boom, 0.0, BOOM_AFTER - 0.001) == 0.0);
        assert!(level(&boom, BOOM_AFTER, 0.15) > 3.0 * level(&boom, 0.35, 0.45));
    }

    /// Zero crossings per second over a stretch: a rough pitch.
    fn crossings(x: &[f32], from: f32, to: f32) -> f32 {
        let x = &x[(from * 48_000.0) as usize..(to * 48_000.0) as usize];
        x.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count() as f32 / (to - from)
    }

    #[test]
    fn the_gather_climbs_into_the_shot_and_stays_under_the_engine() {
        let level = |x: &[f32], from: f32, to: f32| {
            let x = &x[(from * 48_000.0) as usize..(to * 48_000.0) as usize];
            (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
        };
        let gather = render(Gunship::Gather);
        let end = GATHER_SECS;
        // It grows towards the shot and has gone silent by it, without a click.
        assert!(level(&gather, end - 0.1, end - 0.04) > 4.0 * level(&gather, 0.0, 0.1));
        assert!(gather[..48].iter().all(|s| s.abs() < 0.01));
        assert!(gather[(end * 48_000.0) as usize + 48..].iter().all(|&s| s == 0.0));
        // Higher than the engine ever gets, and rising by more than an octave.
        let (low, high) = (crossings(&gather, 0.05, 0.12), crossings(&gather, end - 0.1, end - 0.04));
        assert!(high > 2.0 * low, "{low} -> {high}");
        let swoop = render(Gunship::Swoop);
        assert!(low > crossings(&swoop, 0.5, 0.6));
        // A warning, not a feature: its peak sits below the engine's.
        assert!(level(&gather, end - 0.1, end - 0.04) < level(&swoop, 0.5, 0.6));
    }

    #[test]
    fn the_leave_falls_away_and_is_over_before_its_slug_lands() {
        let level = |x: &[f32], from: f32, to: f32| {
            let x = &x[(from * 48_000.0) as usize..(to * 48_000.0) as usize];
            (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
        };
        let leave = render(Gunship::Leave);
        // No click as it starts, fading from the first moment, and silent
        // after its length (the quest test keeps it inside the 0.5 s turn).
        assert!(leave[..24].iter().all(|s| s.abs() < 0.01));
        assert!(level(&leave, 0.02, 0.1) > 4.0 * level(&leave, 0.3, LEAVE_SECS));
        assert!(leave[(LEAVE_SECS * 48_000.0) as usize + 48..].iter().all(|&s| s == 0.0));
        // Darker as it goes, and never louder than the engine coming in.
        assert!(crossings(&leave, 0.02, 0.1) > 1.3 * crossings(&leave, 0.25, 0.35));
        let swoop = render(Gunship::Swoop);
        assert!(level(&leave, 0.0, 0.1) < level(&swoop, 0.5, 0.6));
    }

    #[test]
    fn the_biome_tone_goes_from_airy_to_gritty_at_about_the_same_level() {
        let level = |x: &[f32], (from, to): (f32, f32)| {
            let x = &x[(from * 48_000.0) as usize..(to * 48_000.0) as usize];
            (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
        };
        // Brightness: how sharply the signal turns from one sample to the next.
        let edge = |x: &[f32], (from, to): (f32, f32)| {
            let d: Vec<f32> = x[(from * 48_000.0) as usize..(to * 48_000.0) as usize].windows(3).map(|w| w[2] - 2.0 * w[1] + w[0]).collect();
            level(&d, (0.0, (d.len() - 1) as f32 / 48_000.0)) / level(x, (from, to))
        };
        for (what, span) in [(Gunship::Swoop, (0.4, 0.75)), (Gunship::Leave, (0.02, 0.3)), (Gunship::Boom, (BOOM_AFTER, 0.3))] {
            let neutral = render(what);
            let tones = [-1.0, -0.5, 0.0, 0.5, 1.0].map(|t| render_toned(what, t));
            // Brighter and harder at every step from the sea to the furnace.
            for w in tones.windows(2) {
                assert!(edge(&w[1], span) > 1.05 * edge(&w[0], span), "{what:?}: {} -> {}", edge(&w[0], span), edge(&w[1], span));
            }
            // Still the same warning in the mix: no biome makes it stand out
            // or vanish, and 0 is the sound as designed.
            for (t, x) in [-1.0, -0.5, 0.0, 0.5, 1.0].iter().zip(&tones) {
                let k = level(x, span) / level(&neutral, span);
                assert!((0.8..1.25).contains(&k), "{what:?} at tone {t}: {k}");
            }
            assert_eq!(tones[2], neutral);
        }
        // The engine's timing is the biome's no matter: still silent after its length.
        for t in [-1.0, 1.0] {
            let leave = render_toned(Gunship::Leave, t);
            assert!(leave[(LEAVE_SECS * 48_000.0) as usize + 48..].iter().all(|&s| s == 0.0));
            assert!(leave[..24].iter().all(|s| s.abs() < 0.01));
        }
    }

    #[test]
    fn a_tone_survives_its_trip_through_a_feedback_variant() {
        for t in [-1.0, -0.35, 0.0, 0.4, 1.0] {
            assert!((Gunship::tone_of(Gunship::tone_variant(t)) - t).abs() < 1e-3);
        }
        assert_eq!(Gunship::tone_of(0), 0.0, "an untoned command sounds as designed");
        assert_eq!(Gunship::tone_of(Gunship::tone_variant(7.0)), 1.0);
        assert_eq!(Gunship::tone_of(Gunship::tone_variant(-7.0)), -1.0);
    }
}
