//! A shot creature's torn limbs lose their glow in low-fi tone steps
//! (docs/LOOK.md), like a dropped hold's joints and a burst's shards.
//!
//! A limb's glow used to fall smoothly to nothing over its flight
//! (1 - k). Now it holds one of five flat shares of the glow it left with,
//! 1, 0.75, 0.5, 0.25 and 0, and steps down one at a time. The two limbs of
//! a pair switch at different moments (the two-tap ordered dither of the
//! holds and the air), so at each step the pair shows two neighbouring
//! tones, never a smooth gradient.
//!
//! The share is a pure function of the limb's side and its share of its
//! flight on the display clock, so both eyes see the same at 72, 90 and
//! 120 Hz. It is never more than 0.19 off the old fade, and is dark at the
//! end as before, so a torn limb pulls the eye from the next target no more
//! than it did.

/// Flat steps above dark.
pub const STEPS: f32 = 4.0;

/// The two-tap ordered dither: the limb on one side steps early, the other late.
fn threshold(tap: usize) -> f32 {
    if tap % 2 == 1 { 0.25 } else { 0.75 }
}

/// Share of its glow that limb `tap` (its side, 0 or 1) shows at `k`: 0 as it
/// comes off and 1 at the end of its flight. NaN and anything before count as
/// the start; at or past the end it is dark.
pub fn glow(tap: usize, k: f32) -> f32 {
    let k = if k.is_nan() { 0.0 } else { k.clamp(0.0, 1.0) };
    (STEPS * (1.0 - k) + threshold(tap)).floor().clamp(0.0, STEPS) / STEPS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limb_starts_full_and_steps_down_through_every_tone_to_dark() {
        for tap in 0..2 {
            assert_eq!(glow(tap, 0.0), 1.0, "tap {tap}");
            let mut seen = Vec::new();
            for s in 0..=1000 {
                let l = glow(tap, s as f32 / 1000.0);
                assert!(seen.last().is_none_or(|&p| l <= p), "tap {tap} never brightens");
                if seen.last() != Some(&l) {
                    seen.push(l);
                }
            }
            assert_eq!(seen, [1.0, 0.75, 0.5, 0.25, 0.0], "tap {tap}: each tone once, in order");
        }
    }

    #[test]
    fn the_pair_mixes_two_tones_at_each_step_and_never_more_than_one_apart() {
        let mut split = 0;
        for s in 0..1000 {
            let k = s as f32 / 1000.0;
            let (early, late) = (glow(1, k), glow(0, k));
            assert!((early - late).abs() <= 1.0 / STEPS + 1e-6, "{k}");
            assert!(early <= late, "the early side steps first");
            if early != late {
                split += 1;
            }
        }
        // Two tones side by side for about half the flight: mixed, not bands.
        assert!((300..700).contains(&split), "{split}");
    }

    #[test]
    fn steps_stay_close_to_the_old_smooth_fade() {
        for tap in 0..2 {
            for s in 0..=1000 {
                let k = s as f32 / 1000.0;
                let d = glow(tap, k) - (1.0 - k);
                assert!(d.abs() <= 0.19, "tap {tap} at {k}: {d}");
            }
        }
    }

    #[test]
    fn odd_input_does_not_panic_and_stays_on_a_tone() {
        for k in [f32::NAN, f32::NEG_INFINITY, -1.0, 2.0, f32::INFINITY] {
            for tap in [0, 1, usize::MAX] {
                let l = glow(tap, k);
                assert!((0.0..=1.0).contains(&l) && (l * STEPS).fract() == 0.0, "{tap} {k}: {l}");
            }
        }
        assert_eq!(glow(0, f32::NAN), 1.0);
        assert_eq!(glow(1, -1.0), 1.0);
        assert_eq!(glow(0, f32::INFINITY), 0.0);
    }
}
