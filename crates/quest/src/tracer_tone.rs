//! The tracer in low-fi tone steps (docs/LOOK.md): one unbroken voxel bolt
//! of [`LINKS`] links, brightest where the shot lands and a clear step darker
//! each link back towards the hand. Over its short life the links drop away
//! from the hand end and the bolt thins, both in steps, so the shot pulls
//! into the target instead of fading out evenly.
//!
//! The links always touch: the tutorial's wrong-hand ghost shot is the
//! dashed one, and a live shot must never look like it. A link's shade
//! depends only on its place and the tracer's age, so both eyes see the
//! same picture.

/// Links in a fresh tracer.
pub const LINKS: usize = 5;

/// Brightness of a link by how many links it is from the target end. Each is
/// more than 10% darker than the one before; the hand end stays near half so
/// the bolt still reads against the darkest arenas.
pub const TONES: [f32; LINKS] = [1.0, 0.84, 0.7, 0.58, 0.48];

/// Steps the bolt thins in over its life.
const THIN_STEPS: f32 = 3.0;

/// Width factor at `age` (0 fresh .. 1 gone): full, two thirds, one third.
pub fn thickness(age: f32) -> f32 {
    ((1.0 - age.clamp(0.0, 1.0)) * THIN_STEPS).ceil().max(1.0) / THIN_STEPS
}

/// Index of the first link still drawn at `age`, counted from the hand end.
/// One drops away every fifth of the tracer's life; the target link stays.
fn first(age: f32) -> usize {
    ((age.clamp(0.0, 1.0) * LINKS as f32) as usize).min(LINKS - 1)
}

/// Where along the shot (0 hand .. 1 target) the drawn bolt starts at `age`.
pub fn tail(age: f32) -> f32 {
    first(age) as f32 / LINKS as f32
}

/// The links drawn at `age`, hand end first: (start, end) along the shot as
/// 0..1, and brightness from [`TONES`].
pub fn links(age: f32) -> impl Iterator<Item = (f32, f32, f32)> {
    (first(age)..LINKS).map(|i| (i as f32 / LINKS as f32, (i + 1) as f32 / LINKS as f32, TONES[LINKS - 1 - i]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{tracer_scene, Scene};
    use crate::mesh::MeshId;

    const AGES: [f32; 12] = [0.0, 0.05, 0.19, 0.2, 0.33, 0.4, 0.5, 0.66, 0.67, 0.8, 0.95, 0.999];

    #[test]
    fn tones_fall_in_clear_steps_from_the_target_end() {
        assert_eq!(TONES[0], 1.0);
        for w in TONES.windows(2) {
            assert!(w[1] < w[0] * 0.9, "{TONES:?}");
        }
        assert!(TONES[LINKS - 1] >= 0.45, "the hand end stays visible");
    }

    #[test]
    fn a_fresh_bolt_is_unbroken_from_hand_to_target_and_brightest_at_the_target() {
        let l: Vec<_> = links(0.0).collect();
        assert_eq!(l.len(), LINKS);
        assert_eq!(l[0].0, 0.0);
        assert_eq!(l[LINKS - 1].1, 1.0);
        // Touching links, never dashes: the dashed line is the wrong-hand demo.
        assert!(l.windows(2).all(|w| w[0].1 == w[1].0), "{l:?}");
        assert!(l.windows(2).all(|w| w[1].2 > w[0].2), "brighter towards the target: {l:?}");
        assert_eq!(l[LINKS - 1].2, 1.0);
    }

    #[test]
    fn links_drop_away_from_the_hand_in_steps_and_the_target_link_stays() {
        let mut last = LINKS;
        for age in AGES {
            let l: Vec<_> = links(age).collect();
            assert!(!l.is_empty() && l.len() <= last, "{age}: {l:?}");
            last = l.len();
            assert_eq!(l[0].0, tail(age));
            assert!(l.windows(2).all(|w| w[0].1 == w[1].0), "{age}: {l:?}");
            assert_eq!(*l.last().unwrap(), (0.8, 1.0, 1.0), "{age}");
        }
        assert_eq!(links(0.19).count(), LINKS);
        assert_eq!(links(0.9).count(), 1);
        // Out-of-range ages never panic or draw nothing.
        assert_eq!(links(-1.0).count(), LINKS);
        assert_eq!(links(3.0).count(), 1);
    }

    #[test]
    fn the_bolt_thins_in_three_steps() {
        let mut seen: Vec<f32> = Vec::new();
        let mut prev = f32::MAX;
        for age in AGES {
            let w = thickness(age);
            assert!(w <= prev && w >= 1.0 / 3.0 - 1e-6, "{age}: {w}");
            prev = w;
            if !seen.contains(&w) {
                seen.push(w);
            }
        }
        assert_eq!(seen.len(), 3, "{seen:?}");
        assert_eq!(thickness(0.0), 1.0);
    }

    #[test]
    fn the_drawn_tracer_keeps_its_colour_and_stays_on_the_shot() {
        let (head, from, to, c) = ([0.0, 1.6, 0.0], [0.2, 1.3, -0.3], [0.5, 1.8, -7.0], [0.3, 0.9, 1.0]);
        let len = [0, 1, 2].map(|i| to[i] - from[i]).iter().map(|d| d * d).sum::<f32>().sqrt();
        for age in AGES {
            let mut sc = Scene::default();
            tracer_scene(&mut sc, head, from, to, age, c);
            let cubes = &sc.lists[MeshId::Cube as usize];
            assert_eq!(cubes.len(), links(age).count(), "one cube per link, never more than {LINKS}");
            let mut along = 0.0;
            for (cube, (s, e, tone)) in cubes.iter().zip(links(age)) {
                // The unlocked tracer colour is kept exactly; only the light steps.
                assert_eq!(cube.color, [c[0], c[1], c[2], tone]);
                assert!((cube.scale[2] - len * (e - s)).abs() < 1e-4);
                assert!((cube.scale[0] - 0.012 * thickness(age)).abs() < 1e-6);
                let m = (s + e) / 2.0;
                for i in 0..3 {
                    assert!((cube.pos[i] - (from[i] + (to[i] - from[i]) * m)).abs() < 1e-4, "{age}: link {m}");
                }
                along += cube.scale[2];
            }
            assert!((along - len * (1.0 - tail(age))).abs() < 1e-3);
            // The halo starts no nearer the hand than the drawn bolt.
            let beam = &sc.lists[MeshId::Beam as usize];
            assert_eq!(beam.len(), 1);
            assert!(beam[0].scale[2] <= along + 1e-4, "{age}");
        }
    }
}
