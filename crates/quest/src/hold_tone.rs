//! The body of a hold in low-fi tone steps (docs/LOOK.md): a few shades of
//! the hold's colour, falling from the cursor end to the tail, with an
//! ordered two-tap dither between neighbouring steps. The joints still
//! alternate light and dark, so the tube reads as a chain of blocks, but the
//! chain now also shows which way it runs and how much of it is left.
//!
//! The shade depends only on the joint's place in the drawn tube, never on
//! time, so it cannot shimmer and both eyes see the same pattern.

/// Shades of the hold colour, cursor end first. Each is more than 10% darker
/// than the one before; the last stays close to the old dark joint (0.6) so
/// the tail never fades into the scenery.
pub const TONES: [f32; 4] = [1.0, 0.82, 0.68, 0.56];

/// The two-tap ordered dither: odd joints round low, even joints round high.
fn threshold(k: usize) -> f32 {
    if k % 2 == 1 { 0.25 } else { 0.75 }
}

/// Tone step (index into [`TONES`]) of joint `k` of `steps` (1-based, as the
/// tube is drawn from its cursor end).
pub fn step(k: usize, steps: usize) -> usize {
    let last = TONES.len() - 1;
    if steps <= 1 {
        return 0;
    }
    let v = (k.clamp(1, steps) - 1) as f32 / (steps - 1) as f32 * last as f32;
    ((v + threshold(k)).floor() as usize).min(last)
}

/// Brightness factor of joint `k` of `steps`.
pub fn shade(k: usize, steps: usize) -> f32 {
    TONES[step(k, steps)]
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEPS: usize = 12;

    #[test]
    fn tones_fall_in_clear_steps_and_the_tail_stays_visible() {
        for w in TONES.windows(2) {
            assert!(w[1] < w[0] * 0.9, "{TONES:?}");
        }
        assert_eq!(TONES[0], 1.0);
        assert!(TONES[TONES.len() - 1] >= 0.55);
    }

    #[test]
    fn the_cursor_end_is_brightest_and_the_tail_darkest() {
        for steps in [2, 5, 8, STEPS, 24] {
            assert_eq!(step(1, steps), 0, "{steps}");
            assert_eq!(step(steps, steps), TONES.len() - 1, "{steps}");
        }
        assert_eq!(step(1, 1), 0);
    }

    #[test]
    fn the_tube_uses_every_tone_and_neighbours_differ_by_one_step_at_most() {
        for steps in [8, STEPS, 24] {
            let s: Vec<usize> = (1..=steps).map(|k| step(k, steps)).collect();
            for t in 0..TONES.len() {
                assert!(s.contains(&t), "{steps}: {s:?}");
            }
            assert!(s.windows(2).all(|w| w[0].abs_diff(w[1]) <= 1), "{s:?}");
        }
    }

    #[test]
    fn joints_still_alternate_and_darken_on_average() {
        let s: Vec<f32> = (1..=STEPS).map(|k| shade(k, STEPS)).collect();
        // A chain of blocks: no long run of one shade in the middle.
        assert!(s.windows(3).all(|w| !(w[0] == w[1] && w[1] == w[2])), "{s:?}");
        // Pairs of joints get darker towards the tail.
        let pairs: Vec<f32> = s.chunks(2).map(|c| c.iter().sum::<f32>()).collect();
        assert!(pairs.windows(2).all(|w| w[1] <= w[0]), "{pairs:?}");
        assert!(pairs[0] > pairs[pairs.len() - 1]);
    }

    #[test]
    fn shades_are_only_ramp_tones() {
        for steps in 1..=32 {
            for k in 1..=steps {
                assert!(TONES.contains(&shade(k, steps)));
            }
        }
    }
}
