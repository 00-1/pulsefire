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
                let raw = tri(adv(&mut self.ph[0], f, dt)) + tri(adv(&mut self.ph[1], f * 1.07, dt));
                let air = self.noise.next() * 0.35;
                let dark = onepole(&mut self.lp, raw * 0.5 + air, 500.0 + 500.0 * x, dt);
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
                let raw = tri(adv(&mut self.ph[0], f, dt)) + tri(adv(&mut self.ph[1], f * 1.07, dt));
                let air = self.noise.next() * 0.35;
                let dark = onepole(&mut self.lp, raw * 0.5 + air, 1000.0 - 750.0 * x, dt);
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
                let rubble = onepole(&mut self.lp, n, 250.0 + 1400.0 * decay(t, 0.06), dt) * decay(t, 0.14);
                (thud * 0.6 + rubble * 1.1) * (t / 0.004).min(1.0) * self.vel * 0.5
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(what: Gunship) -> Vec<f32> {
        let mut v = Voice::default();
        v.start(Patch::Sfx(Sfx::Gunship(what)), 0.0, 1.0, 0.0, 0.0, 0.0, 1);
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
}
