//! From x4 on, the combo count beats with the song in low-fi tone steps
//! (docs/LOOK.md), like its red break flash (`break_tone`) and the life bar.
//!
//! Its light used to follow the song's accent flash smoothly, 0.6 + 0.4 of
//! the pulse (or of a milestone's swell), so on every accent the digits
//! glided down from full through every shade. Now they hold one of four flat
//! lights, 1.0, 0.87, 0.73 and 0.6, and step down one at a time: the pulse
//! reads as a few flat tones, as the rest of the HUD does, and the beat
//! itself (the jump to full on the accent) is as sharp as before.
//!
//! The light is the nearest flat level to the old smooth one, so it is never
//! more than 0.07 off it, never darker than 0.6 (the digits stay as readable
//! between beats as before) and never brighter than 1.0. It is a pure
//! function of the pulse, which runs on the audio clock, so both eyes see the
//! same shade at 72, 90 and 120 Hz. No instance, no shader and no allocation
//! is added: the digits only change their light.

/// Flat lights the beating combo holds, darkest first: 0.6 to 1.0 in even
/// steps, the old smooth range.
pub const LEVELS: [f32; 4] = [0.6, 0.6 + 0.4 / 3.0, 0.6 + 0.8 / 3.0, 1.0];

/// Light of the beating combo at `pulse`, 0 between accents and 1 on one
/// (the larger of the song's accent flash and a milestone's swell). NaN and
/// anything below 0 count as no pulse; above 1 counts as a full one.
pub fn level(pulse: f32) -> f32 {
    let p = if pulse.is_nan() { 0.0 } else { pulse.clamp(0.0, 1.0) };
    LEVELS[((p * (LEVELS.len() - 1) as f32).round() as usize).min(LEVELS.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn old(p: f32) -> f32 {
        0.6 + 0.4 * p
    }

    #[test]
    fn full_on_the_accent_and_resting_light_between() {
        assert_eq!(level(1.0), 1.0);
        assert_eq!(level(0.0), 0.6);
        assert_eq!(level(f32::NAN), 0.6);
        assert_eq!(level(-3.0), 0.6);
        assert_eq!(level(7.0), 1.0);
    }

    /// An accent's exponential decay passes every level once, never back up.
    #[test]
    fn a_decaying_pulse_steps_down_through_every_level_once() {
        let mut seen: Vec<f32> = Vec::new();
        for i in 0..400 {
            let l = level((-(i as f32) * 0.02).exp());
            assert!(seen.last().is_none_or(|&p| l <= p), "never brightens as the pulse falls");
            if seen.last() != Some(&l) {
                seen.push(l);
            }
        }
        assert_eq!(seen, [LEVELS[3], LEVELS[2], LEVELS[1], LEVELS[0]]);
    }

    #[test]
    fn steps_stay_within_a_sixth_of_the_range_of_the_old_smooth_light() {
        for i in 0..=1000 {
            let p = i as f32 / 1000.0;
            let l = level(p);
            assert!((l - old(p)).abs() <= 0.4 / 6.0 + 1e-5, "{p}: {l} vs {}", old(p));
            assert!((0.6..=1.0).contains(&l), "{p}: {l}");
        }
    }

    #[test]
    fn only_four_flat_lights_ever_show() {
        for i in 0..=1000 {
            let l = level(i as f32 / 1000.0);
            assert!(LEVELS.contains(&l), "{l}");
        }
    }
}
