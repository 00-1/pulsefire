//! The early/late readout on the HUD (SHOW MS) goes out in low-fi tone
//! steps (docs/LOOK.md), like the words and the raced run's shots.
//!
//! After a shot its milliseconds dimmed smoothly from full to 0.3 over
//! 0.6 s, then went. Now the readout holds flat tones: 1.0, 0.825, 0.65,
//! 0.475 and 0.3, one share of the way down at a time (`ghost_tone`'s
//! steps). The sign steps a dither ahead of the digits, so for half of each
//! step the readout shows two neighbouring tones, never a gradient.
//!
//! The tone depends only on the time since the shot on the audio clock, so
//! both eyes see the same at 72, 90 and 120 Hz. It is never more than 0.175
//! off the old fade, so the number is as readable as before.

/// Level the readout keeps at the end of its life.
pub const FLOOR: f32 = 0.3;

/// Level of the readout's `sign` (or its digits) at `fade`, 1 at the shot
/// and 0 when it goes. NaN counts as the shot; out-of-range input clamps.
pub fn level(sign: bool, fade: f32) -> f32 {
    let fade = if fade.is_nan() { 1.0 } else { fade.clamp(0.0, 1.0) };
    FLOOR + (1.0 - FLOOR) * crate::ghost_tone::shot(sign, 1.0 - fade)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TONES: [f32; 5] = [1.0, 0.825, 0.65, 0.475, FLOOR];

    #[test]
    fn it_steps_through_five_flat_tones_and_never_brightens() {
        for sign in [false, true] {
            let mut seen: Vec<f32> = Vec::new();
            for i in (0..=1000).rev() {
                let f = i as f32 / 1000.0;
                let l = level(sign, f);
                assert!(TONES.iter().any(|t| (t - l).abs() < 1e-6), "{l} is a flat tone");
                assert!((l - (FLOOR + (1.0 - FLOOR) * f)).abs() <= 0.175 + 1e-5, "near the old fade at {f}");
                assert!(seen.last().is_none_or(|&p| l <= p), "never brighter later");
                if seen.last().is_none_or(|&p| (p - l).abs() > 1e-6) {
                    seen.push(l);
                }
            }
            assert_eq!(seen.len(), 5, "{seen:?}");
        }
    }

    #[test]
    fn the_sign_steps_a_dither_ahead_of_the_digits() {
        let mut apart = 0;
        for i in 0..=1000 {
            let f = i as f32 / 1000.0;
            let (s, d) = (level(true, f), level(false, f));
            assert!(s <= d + 1e-6, "the sign is never brighter, at {f}");
            assert!(d - s <= 0.175 + 1e-5, "at most one tone apart, at {f}");
            if d - s > 1e-6 {
                apart += 1;
            }
        }
        assert!(apart > 400, "two tones side by side in {apart} of 1000");
    }

    #[test]
    fn odd_input_does_not_panic() {
        for sign in [false, true] {
            assert_eq!(level(sign, f32::NAN), 1.0);
            assert_eq!(level(sign, 7.0), 1.0);
            assert_eq!(level(sign, -1.0), FLOOR);
        }
    }
}
