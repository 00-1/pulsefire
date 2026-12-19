//! Hit words and point labels fade in low-fi tone steps (docs/LOOK.md).
//!
//! A PERFECT, GREAT, MISS or "+300" used to dim smoothly (1 - k²) over its
//! short life. Now it holds each shade of the hold ramp
//! ([`crate::hold_tone::TONES`]) for a quarter of that life, full on the hit
//! and 0.56 at the end, then goes. The word still shrinks and rises smoothly,
//! so the motion reads as before; only its brightness steps.
//!
//! The tone is a pure function of the word's age on the audio clock, so both
//! eyes see the same shade at 72, 90 and 120 Hz.

use crate::hold_tone::TONES;

/// Tone step (index into [`TONES`]) at `k`, the share of the word's life
/// gone (0 on the hit, 1 at the end). NaN and out-of-range input clamp.
pub fn step(k: f32) -> usize {
    let last = TONES.len() - 1;
    let k = if k.is_nan() { 0.0 } else { k.clamp(0.0, 1.0) };
    ((k * TONES.len() as f32) as usize).min(last)
}

/// Brightness factor of a word at `k` of its life.
pub fn shade(k: f32) -> f32 {
    TONES[step(k)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_starts_full_and_steps_down_once_a_quarter() {
        assert_eq!(shade(0.0), 1.0);
        let mut last = 0;
        for s in 0..=1000 {
            let n = step(s as f32 / 1000.0);
            assert!(n >= last && n - last <= 1, "{s}: {last} to {n}");
            last = n;
        }
        assert_eq!(last, TONES.len() - 1);
        for (q, tone) in TONES.iter().enumerate() {
            let mid = (q as f32 + 0.5) / TONES.len() as f32;
            assert_eq!(shade(mid), *tone, "quarter {q}");
        }
    }

    #[test]
    fn steps_hold_still_within_a_quarter_and_follow_the_old_fade() {
        for q in 0..TONES.len() {
            let a = q as f32 / 4.0 + 0.001;
            let b = (q + 1) as f32 / 4.0 - 0.001;
            assert_eq!(shade(a), shade(b), "quarter {q}");
            // At the start of each quarter the shade is within one step of
            // the old smooth dim, and never brighter than full.
            let old = 1.0 - a * a;
            assert!((shade(a) - old).abs() < 0.2, "quarter {q}: {} vs {old}", shade(a));
        }
    }

    #[test]
    fn odd_input_does_not_panic_and_stays_visible() {
        for k in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -3.0, 7.0, 1.0] {
            let s = shade(k);
            assert!((TONES[TONES.len() - 1]..=1.0).contains(&s), "{k}: {s}");
        }
        assert_eq!(shade(f32::NAN), 1.0);
        assert_eq!(shade(f32::INFINITY), TONES[TONES.len() - 1]);
    }
}
