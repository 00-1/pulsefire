//! The count-in ring and its digits in low-fi tone steps (docs/LOOK.md).
//!
//! The ring used to brighten smoothly as it closed and the digits to fade
//! smoothly after each click. Now both use the hold ramp
//! ([`crate::hold_tone::TONES`]): the ring goes up one tone on each click, so
//! its last beat, the one before play starts, is at full brightness, and the
//! digits drop one tone each quarter of a beat after their click. The ring's
//! size still closes smoothly, because that is the timing cue.
//!
//! Tones change only on the click clock, so both eyes see the same shade,
//! and Reduce Motion keeps both at full brightness.

use crate::hold_tone::TONES;

/// Ramp index (0 = full) of the ring on beat `i` of a count-in of `total`
/// beats: the darkest tone on the first beat, full on the last.
fn ring_step(i: u32, total: u32) -> usize {
    let last = TONES.len() - 1;
    if total <= 1 {
        return 0;
    }
    let left = (total - 1 - i.min(total - 1)) as usize;
    let span = (total - 1) as usize;
    (left * last).div_ceil(span).min(last)
}

/// Brightness of the ring `beats` into a count-in of `total` beats.
pub fn ring(beats: f64, total: u32, calm: bool) -> f32 {
    if calm || !(beats >= 0.0) {
        return TONES[0];
    }
    TONES[ring_step(beats.floor().min(f64::from(u32::MAX)) as u32, total)]
}

/// Brightness of the beats-left digits `beats` into the count-in: full on
/// the click, then one tone darker each quarter beat.
pub fn digits(beats: f64, calm: bool) -> f32 {
    if calm || !beats.is_finite() {
        return TONES[0];
    }
    let quarter = (beats.rem_euclid(1.0) * TONES.len() as f64).floor() as usize;
    TONES[quarter.min(TONES.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_goes_up_one_tone_a_click_and_is_full_before_play() {
        let shades: Vec<f32> = (0..4).map(|b| ring(f64::from(b) + 0.5, 4, false)).collect();
        assert_eq!(shades, [TONES[3], TONES[2], TONES[1], TONES[0]]);
        // Steady within a beat: it changes only on the click.
        assert_eq!(ring(1.0, 4, false), ring(1.999, 4, false));
        // Longer count-ins still start darkest, end full and never step down.
        for total in [1, 2, 3, 8, 16] {
            let s: Vec<f32> = (0..total).map(|b| ring(f64::from(b), total, false)).collect();
            assert_eq!(s[s.len() - 1], 1.0, "{total}");
            assert!(s.windows(2).all(|w| w[1] >= w[0]), "{total}: {s:?}");
            if total >= 4 {
                assert_eq!(s[0], TONES[TONES.len() - 1], "{total}");
            }
        }
    }

    #[test]
    fn digits_flash_on_the_click_and_step_down_each_quarter() {
        for click in [0.0, 1.0, 3.0] {
            let s: Vec<f32> = [0.0, 0.25, 0.5, 0.75, 0.999].iter().map(|f| digits(click + f, false)).collect();
            assert_eq!(s, [TONES[0], TONES[1], TONES[2], TONES[3], TONES[3]], "{click}");
        }
        // Close to the old smooth flash (0.55 + 0.45 (1 - f)^2) at each step.
        for (q, t) in TONES.iter().enumerate() {
            let f = q as f32 / 4.0;
            assert!((0.55 + 0.45 * (1.0 - f).powi(2) - t).abs() < 0.03, "{q}");
        }
    }

    #[test]
    fn reduce_motion_and_odd_times_stay_full_and_never_panic() {
        assert_eq!((ring(2.5, 4, true), digits(2.5, true)), (1.0, 1.0));
        for b in [-1.0, f64::NAN, f64::INFINITY, 1e12] {
            assert!(TONES.contains(&ring(b, 4, false)), "{b}");
            assert!(TONES.contains(&digits(b, false)), "{b}");
        }
        assert_eq!(ring(9.0, 4, false), 1.0, "past the end clamps to the last beat");
        assert_eq!(ring(0.0, 0, false), 1.0);
    }

    #[test]
    fn the_count_in_scene_draws_in_these_tones_and_keeps_its_colour() {
        use crate::game::{count_in_scene, Scene, COUNT_IN_COLOUR};
        use crate::mesh::MeshId;
        use pulsefire_core::judge::Arena;
        let draw = |beats: f64| {
            let mut sc = Scene::default();
            count_in_scene(&mut sc, &Arena::default(), beats, 4, false);
            let ring = sc.lists[MeshId::Ring as usize][0].color;
            let digit = sc.lists[MeshId::Tile as usize][0].color;
            (ring, digit)
        };
        let c = COUNT_IN_COLOUR;
        for (beats, rl, dl) in [(0.0, TONES[3], TONES[0]), (1.3, TONES[2], TONES[1]), (3.6, TONES[0], TONES[2])] {
            let (r, d) = draw(beats);
            for i in 0..3 {
                assert!((r[i] - c[i] * rl).abs() < 1e-6, "ring {beats}: {r:?}");
                assert!((d[i] - c[i] * dl).abs() < 1e-6, "digit {beats}: {d:?}");
            }
            assert_eq!((r[3], d[3]), (1.0, 1.0));
        }
    }
}
