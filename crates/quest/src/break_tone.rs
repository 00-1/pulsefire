//! A broken combo's red flash on the HUD steps back in low-fi tones
//! (docs/LOOK.md), like the shock rings and the words.
//!
//! On a miss the combo count (now 0) turned red and faded smoothly over
//! 0.35 s towards a pale pink, then jumped to its tier colour in one frame.
//! Now it holds four flat mixes of red into the colour it rests at, one per
//! quarter of those 0.35 s (all red, then 0.75, 0.5 and 0.25 of it, the shock
//! ring's levels), and lands on that resting colour exactly, so the flash
//! ends without a jump.
//!
//! The mix is a pure function of the time since the miss on the audio clock,
//! so both eyes see the same shade at 72, 90 and 120 Hz. No instance, no
//! shader and no allocation is added: the digits only change colour.

use crate::shock_tone;

/// The combo's colour at the miss.
pub const RED: [f32; 4] = [1.0, 0.15, 0.15, 1.0];

/// Share of [`RED`] in the combo's colour, `broke` running from 1 at the
/// miss to 0 when the flash is over. One of the shock ring's flat levels
/// while it lasts, 0 after; NaN counts as no break.
pub fn share(broke: f32) -> f32 {
    if broke.is_nan() || broke <= 0.0 {
        return 0.0;
    }
    shock_tone::level(1.0 - broke.min(1.0))
}

/// The combo's colour: `rest` (its tier colour, as drawn without a break)
/// with the flash's flat share of red mixed in.
pub fn colour(rest: [f32; 4], broke: f32) -> [f32; 4] {
    let s = share(broke);
    std::array::from_fn(|i| rest[i] * (1.0 - s) + RED[i] * s)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REST: [f32; 4] = [0.4, 0.9, 1.0, 0.8];

    #[test]
    fn red_at_the_miss_then_four_flat_steps_back_to_the_rest_colour() {
        assert_eq!(colour(REST, 1.0), RED);
        assert_eq!(colour(REST, 0.0), REST);
        let mut seen: Vec<f32> = Vec::new();
        for i in (0..=1000).rev() {
            let s = share(i as f32 / 1000.0);
            assert!(seen.last().is_none_or(|&p| s <= p), "never redder later");
            if seen.last() != Some(&s) {
                seen.push(s);
            }
        }
        assert_eq!(seen, [1.0, 0.75, 0.5, 0.25, 0.0], "each level once, in order");
    }

    #[test]
    fn each_step_holds_a_quarter_of_the_flash() {
        for q in 0..4 {
            let (from, to) = (1.0 - q as f32 * 0.25, 1.0 - (q + 1) as f32 * 0.25);
            let lo = share(from - 0.01);
            assert_eq!(share(to + 0.01), lo, "quarter {q} is flat");
            assert_eq!(lo, shock_tone::LEVELS[q]);
        }
    }

    #[test]
    fn every_channel_lies_between_the_rest_colour_and_red() {
        for i in 0..=100 {
            let c = colour(REST, i as f32 / 100.0);
            for ch in 0..4 {
                let (a, b) = (REST[ch].min(RED[ch]), REST[ch].max(RED[ch]));
                assert!((a - 1e-6..=b + 1e-6).contains(&c[ch]), "{i} {ch}: {c:?}");
            }
        }
    }

    #[test]
    fn odd_input_does_not_panic() {
        assert_eq!(colour(REST, f32::NAN), REST);
        assert_eq!(colour(REST, -1.0), REST);
        assert_eq!(colour(REST, f32::NEG_INFINITY), REST);
        assert_eq!(colour(REST, 2.0), RED);
        assert_eq!(colour(REST, f32::INFINITY), RED);
    }
}
