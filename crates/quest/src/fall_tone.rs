//! What is left of a dropped hold falls apart in low-fi tone steps
//! (docs/LOOK.md), like a missed target's crumble and shot debris.
//!
//! Each grey joint used to dim smoothly (1 - 0.75 age) through its fall. Now
//! it holds one of four flat tones and steps down a tone at a time, and
//! neighbouring joints switch at different moments (the two-tap ordered
//! dither of the holds and the air), so for a moment at each step the chain
//! is a checker of two neighbouring greys, never a smooth gradient.
//!
//! The tone is a pure function of the joint's place and its age on the
//! display clock, so both eyes see the same shade at 72, 90 and 120 Hz. It
//! is never more than 0.19 off the old smooth fade, so the broken hold is no
//! brighter than before and still darker than any live target.

/// Tones a joint can hold, as shares of its full grey.
pub const STEPS: f32 = 4.0;

/// How much of its grey a joint loses over its fall (as before).
const DIMS: f32 = 0.75;

/// The two-tap ordered dither: odd joints step down early, even ones late.
fn threshold(joint: usize) -> f32 {
    if joint % 2 == 1 { 0.25 } else { 0.75 }
}

/// Share of its full grey that joint `joint` shows at `age`, 0 as it starts
/// to fall and 1 when it is gone. NaN counts as the start; at or past the end
/// the joint is dark.
pub fn joint(joint: usize, age: f32) -> f32 {
    if age >= 1.0 {
        return 0.0;
    }
    let age = if age.is_nan() { 0.0 } else { age.max(0.0) };
    let tones = STEPS * (1.0 - DIMS * age);
    (tones + threshold(joint)).floor().clamp(1.0, STEPS) / STEPS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_joint_starts_full_and_steps_down_through_every_tone() {
        for j in 0..2 {
            assert_eq!(joint(j, 0.0), 1.0, "joint {j}");
            let mut seen = Vec::new();
            for s in 0..1000 {
                let l = joint(j, s as f32 / 1000.0);
                assert!(seen.last().is_none_or(|&p| l <= p), "joint {j} never brightens");
                if seen.last() != Some(&l) {
                    seen.push(l);
                }
            }
            assert_eq!(seen, [1.0, 0.75, 0.5, 0.25], "joint {j}: each tone once, in order");
            assert_eq!(joint(j, 1.0), 0.0);
        }
    }

    #[test]
    fn neighbours_dither_at_each_step_and_are_never_more_than_one_tone_apart() {
        let mut split = 0;
        for s in 0..1000 {
            let age = s as f32 / 1000.0;
            let (odd, even) = (joint(1, age), joint(2, age));
            assert!((odd - even).abs() <= 1.0 / STEPS + 1e-6, "{age}");
            assert!(odd <= even, "odd joints step first");
            if odd != even {
                split += 1;
            }
        }
        // Two tones side by side for about half the fall: a checker, not bands.
        assert!((300..700).contains(&split), "{split}");
    }

    #[test]
    fn steps_stay_close_to_the_old_smooth_fade() {
        for j in 0..2 {
            for s in 0..1000 {
                let age = s as f32 / 1000.0;
                let d = joint(j, age) - (1.0 - DIMS * age);
                assert!(d.abs() <= 0.19, "joint {j} at {age}: {d}");
            }
        }
    }

    #[test]
    fn odd_input_does_not_panic_and_stays_in_range() {
        for age in [f32::NAN, f32::NEG_INFINITY, -1.0, 2.0, f32::INFINITY] {
            for j in [0, 1, usize::MAX] {
                let l = joint(j, age);
                assert!((0.0..=1.0).contains(&l), "{j} {age}: {l}");
            }
        }
        assert_eq!(joint(0, f32::NAN), 1.0);
        assert_eq!(joint(0, -1.0), 1.0);
        assert_eq!(joint(3, f32::INFINITY), 0.0);
    }
}
