//! Hit shock rings, their inner flash and the combo rim fade in low-fi tone
//! steps (docs/LOOK.md).
//!
//! The ring that opens round a hit, the flash inside it and the fine rim
//! around a combo milestone used to dim smoothly (1 - k) as they grew. Now
//! each holds one level for a quarter of its life: full on the hit, then
//! 0.75, 0.5 and 0.25, then gone. The glow shader already breaks each level
//! into rings of dots, so the fade reads as a few flat tones, like the rest
//! of the land. Unlike the words (`mark_tone`), the steps run down towards
//! black: the ring is at its widest in its last quarter, and a pale ring that
//! wide vanishing at once would pop.
//!
//! The ring still grows smoothly; only its brightness steps. The level is a
//! pure function of age on the audio clock, so both eyes see the same shade
//! at 72, 90 and 120 Hz, and each step is never more than a quarter above
//! the old smooth fade, so no ring is held noticeably brighter than before.

/// Levels a ring holds in turn, one per quarter of its life.
pub const LEVELS: [f32; 4] = [1.0, 0.75, 0.5, 0.25];

/// Level of a ring at `k`, the share of its life gone (0 on the hit, 1 at
/// the end). NaN counts as the hit; out-of-range input clamps, and at or past
/// the end the ring is dark.
pub fn level(k: f32) -> f32 {
    quarter(k).map_or(0.0, |q| LEVELS[q])
}

/// Quarter of the ring's life at `k`, or `None` once it is over.
fn quarter(k: f32) -> Option<usize> {
    if k.is_nan() {
        return Some(0);
    }
    if k >= 1.0 {
        return None;
    }
    Some(((k.max(0.0) * LEVELS.len() as f32) as usize).min(LEVELS.len() - 1))
}

/// Levels of the flash inside a ring, on the ring's quarters. Full on the
/// hit, then close to the old (1 - k)³ at the middle of each quarter, and
/// dark for the last one, so it is gone well before the ring.
pub const FLASH: [f32; 4] = [1.0, 0.24, 0.05, 0.0];

/// Level of the flash inside a ring at `k` of the ring's life.
pub fn flash(k: f32) -> f32 {
    quarter(k).map_or(0.0, |q| FLASH[q])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_starts_full_and_steps_down_once_a_quarter_to_dark() {
        assert_eq!(level(0.0), 1.0);
        let mut seen = Vec::new();
        for s in 0..1000 {
            let l = level(s as f32 / 1000.0);
            if seen.last() != Some(&l) {
                seen.push(l);
            }
        }
        assert_eq!(seen, LEVELS, "every level, in order, each once");
        assert_eq!(level(1.0), 0.0);
        // Steady within each quarter.
        for q in 0..4 {
            let a = q as f32 / 4.0 + 0.001;
            let b = (q + 1) as f32 / 4.0 - 0.001;
            assert_eq!(level(a), level(b), "quarter {q}");
        }
    }

    #[test]
    fn steps_stay_close_to_the_old_smooth_fade() {
        for s in 0..1000 {
            let k = s as f32 / 1000.0;
            let old = 1.0 - k;
            let d = level(k) - old;
            assert!((0.0..=0.25 + 1e-6).contains(&d), "{k}: {} vs {old}", level(k));
            // The flash only stays full a little longer (first quarter),
            // then sits within 0.2 of the old cube.
            let f = flash(k) - old * old * old;
            let bound = if k < 0.25 { 0.6 } else { 0.2 };
            assert!(f.abs() <= bound, "flash {k}: {} vs {}", flash(k), old * old * old);
        }
        // About as much light in all as before (the old cube integrates to 1/4).
        let total: f32 = FLASH.iter().sum::<f32>() / FLASH.len() as f32;
        assert!((0.2..0.35).contains(&total), "{total}");
    }

    #[test]
    fn the_flash_goes_before_the_ring_in_the_same_steps() {
        for s in 0..1000 {
            let k = s as f32 / 1000.0;
            assert!(flash(k) <= level(k));
        }
        assert_eq!(flash(0.0), 1.0);
        assert_eq!(flash(0.8), 0.0, "dark in the ring's last quarter");
        assert_eq!(flash(0.3), FLASH[1]);
        assert_eq!(flash(1.0), 0.0);
    }

    #[test]
    fn odd_input_does_not_panic() {
        assert_eq!(level(f32::NAN), 1.0);
        assert_eq!(level(f32::NEG_INFINITY), 1.0);
        assert_eq!(level(-2.0), 1.0);
        assert_eq!(level(f32::INFINITY), 0.0);
        assert_eq!(level(7.0), 0.0);
    }
}
