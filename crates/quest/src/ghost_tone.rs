//! The raced run's shots (`game/rival.rs`) and the first launch's start ring
//! go out in low-fi tone steps (docs/LOOK.md), like the player's own tracers.
//!
//! A shot of the raced run used to dim smoothly (1 - age) over its 0.16 s.
//! Now it holds one of four flat shares of its level (1.0, 0.75, 0.5, 0.25)
//! and drops one share at a time, dark at the end. Left-hand and right-hand
//! shots switch at different moments (the two-tap ordered dither of the
//! holds, the air and the fallen joints), so a twin's pair shows two
//! neighbouring tones for a moment at each step, never a gradient.
//!
//! The share depends only on the hand's side and the shot's age on the audio
//! clock, so both eyes see the same tone at 72, 90 and 120 Hz. It is never
//! more than 0.19 above the old fade, so the line stays under the level of
//! the player's own halo as before.

/// Flat shares a shot holds.
pub const STEPS: f32 = 4.0;

/// The two-tap ordered dither: right-hand shots step down early, left late.
fn threshold(right: bool) -> f32 {
    if right { 0.25 } else { 0.75 }
}

/// Share of its level a shot from the `right` (or left) hand shows at `age`:
/// 0 at its beat, 1 at the end of its life. NaN counts as the beat; at or
/// past the end the shot is dark.
pub fn shot(right: bool, age: f32) -> f32 {
    if age >= 1.0 {
        return 0.0;
    }
    let age = if age.is_nan() { 0.0 } else { age.max(0.0) };
    ((STEPS * (1.0 - age) + threshold(right)).floor()).clamp(0.0, STEPS) / STEPS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn levels(right: bool) -> Vec<f32> {
        let mut seen: Vec<f32> = Vec::new();
        for s in 0..=1000 {
            let l = shot(right, s as f32 / 1000.0);
            assert!(seen.last().is_none_or(|&p| l <= p), "never brightens");
            if seen.last() != Some(&l) {
                seen.push(l);
            }
        }
        seen
    }

    #[test]
    fn a_shot_starts_full_and_steps_down_through_every_share_to_dark() {
        for right in [false, true] {
            assert_eq!(shot(right, 0.0), 1.0);
            assert_eq!(levels(right), [1.0, 0.75, 0.5, 0.25, 0.0], "right {right}");
            assert_eq!(shot(right, 1.0), 0.0);
            assert_eq!(shot(right, 7.0), 0.0);
            assert_eq!(shot(right, -1.0), 1.0);
            assert_eq!(shot(right, f32::NAN), 1.0);
        }
    }

    #[test]
    fn the_hands_dither_one_share_apart_and_stay_near_the_old_fade() {
        let mut apart = 0;
        for s in 0..1000 {
            let age = s as f32 / 1000.0;
            let (l, r) = (shot(false, age), shot(true, age));
            assert!((l - r).abs() <= 0.25 + 1e-6, "at {age}");
            apart += usize::from(l != r);
            for v in [l, r] {
                assert!(v - (1.0 - age) <= 0.1875 + 1e-6, "never much brighter than before, at {age}");
                assert!((1.0 - age) - v <= 0.1875 + 1e-6, "never much darker either, at {age}");
            }
        }
        // Half of every step shows the checker of two neighbouring shares.
        assert!((400..=600).contains(&apart), "{apart}");
    }
}
