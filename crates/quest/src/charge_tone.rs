//! A full Overdrive charge beats with the song in low-fi tone steps
//! (docs/LOOK.md), like the beating combo (`beat_tone`) and the life bar.
//!
//! Once the charge is full, the gold blocks on each gun and the button's
//! letter above it used to dim smoothly from 1.0 to 0.55 over every beat
//! (1 - 0.45 of the beat's phase), a sawtooth that glided through every
//! shade. Now they hold one of four flat lights, 1.0, 0.85, 0.7 and 0.55,
//! and step down one at a time. Odd blocks step a dither ahead of even ones
//! and the letter (the two-tap ordered dither of the holds, the air and the
//! fallen joints), so for half of every step the row of blocks shows two
//! neighbouring tones as a checker, never a gradient.
//!
//! The beat's jump back to full is as sharp as before, every light is within
//! 0.12 of the old one and never below 0.55, so the charge reads as well as
//! before. The light is a pure function of the block's place and the beat on
//! the audio clock, so both eyes see the same tone at 72, 90 and 120 Hz. No
//! instance, shader or allocation is added: only the light changes.

/// Flat lights a full charge holds, darkest first: the old 0.55 to 1.0 range
/// in even steps.
pub const LEVELS: [f32; 4] = [0.55, 0.7, 0.85, 1.0];

/// The two-tap ordered dither: odd blocks step down early, even ones and the
/// letter late.
fn threshold(tap: u32) -> f32 {
    if tap % 2 == 1 { 0.25 } else { 0.75 }
}

/// Light of block `tap` (the letter counts as 0) at `beat`, in beats on the
/// song clock: full on each beat, darkest just before the next. NaN counts as
/// on the beat.
pub fn level(tap: u32, beat: f64) -> f32 {
    let phase = if beat.is_nan() { 0.0 } else { beat.rem_euclid(1.0) as f32 };
    let top = (LEVELS.len() - 1) as f32;
    let step = (top * (1.0 - phase) + threshold(tap)).floor().clamp(0.0, top);
    LEVELS[step as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn old(beat: f64) -> f32 {
        1.0 - 0.45 * beat.rem_euclid(1.0) as f32
    }

    #[test]
    fn full_on_the_beat_and_darkest_just_before_the_next() {
        for tap in 0..2 {
            assert_eq!(level(tap, 0.0), 1.0, "tap {tap}");
            assert_eq!(level(tap, 3.0), 1.0, "tap {tap}");
            assert_eq!(level(tap, 2.999), 0.55, "tap {tap}");
            assert_eq!(level(tap, f64::NAN), 1.0, "tap {tap}");
            assert_eq!(level(tap, -0.001), 0.55, "tap {tap}: a count-in wraps like the beat");
        }
    }

    /// Over a beat each tap shows every light once, in order, and stays near
    /// the old sawtooth.
    #[test]
    fn a_beat_steps_down_through_every_light_once_near_the_old_fade() {
        for tap in 0..2 {
            let mut seen: Vec<f32> = Vec::new();
            for s in 0..1000 {
                let b = 7.0 + f64::from(s) / 1000.0;
                let l = level(tap, b);
                assert!((l - old(b)).abs() <= 0.12, "tap {tap} at {b}: {l} vs {}", old(b));
                assert!(seen.last().is_none_or(|&p| l <= p), "never brightens within a beat");
                if seen.last() != Some(&l) {
                    seen.push(l);
                }
            }
            assert_eq!(seen, [1.0, 0.85, 0.7, 0.55], "tap {tap}");
        }
    }

    #[test]
    fn odd_blocks_step_first_and_never_more_than_one_light_apart() {
        let mut split = 0;
        for s in 0..1000 {
            let b = f64::from(s) / 1000.0;
            let (early, late) = (level(1, b), level(0, b));
            assert!(early <= late, "odd first at {b}");
            assert!(late - early <= 0.15 + 1e-6, "one light apart at {b}");
            split += usize::from(early != late);
        }
        assert!((400..=600).contains(&split), "two lights side by side half the beat, not {split}/1000");
    }
}
