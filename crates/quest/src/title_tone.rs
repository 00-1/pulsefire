//! The title's name (PULSEFIRE, `title.rs`) breaks and builds itself up again
//! in low-fi tone steps (docs/LOOK.md), like a missed target's crumble.
//!
//! A shot letter used to flash white and fade back smoothly over 0.12 s,
//! and its pieces kept their full colour while they shrank. Now the flash
//! holds three flat levels, and each piece falls through four flat tones as
//! it flies, with the two-tap ordered dither of the holds and the dropped
//! joints (`fall_tone`) laid on the font's pixel grid: neighbouring pixels
//! step at different moments, so each step shows briefly as a checker.
//!
//! When the letter builds up again, each block drops in dim and brightens a
//! tone at a time as it lands, in the same checker, so the word comes back
//! in steps rather than snapping in at full colour.
//!
//! Every tone is a pure function of the pixel's place and the time on the
//! display clock, so both eyes and 72, 90 and 120 Hz see the same thing.

/// Seconds the white flash on a hit lasts (as before).
pub const FLASH_SECS: f32 = 0.12;

/// White mixed into a piece in each third of the flash: full on the hit,
/// then close to the old linear fade at the middle of the other two thirds.
pub const FLASH: [f32; 3] = [1.0, 0.5, 0.17];

/// White mixed into a piece `age` seconds after its letter was hit. NaN
/// counts as the hit; at or past `FLASH_SECS` there is none.
pub fn flash(age: f32) -> f32 {
    if age.is_nan() {
        return FLASH[0];
    }
    if age >= FLASH_SECS {
        return 0.0;
    }
    let third = (age.max(0.0) / FLASH_SECS * FLASH.len() as f32) as usize;
    FLASH[third.min(FLASH.len() - 1)]
}

/// The checker on the font's grid: which tap of the ordered dither a pixel
/// takes.
fn tap(x: u32, y: u32) -> usize {
    (x + y) as usize
}

/// Share of its colour a flying piece shows at `k`, the share of its flight
/// gone. Steps down through 1, 0.75, 0.5 and 0.25; dark at the end.
pub fn piece(x: u32, y: u32, k: f32) -> f32 {
    crate::fall_tone::joint(tap(x, y), k)
}

/// Tones a block holds as it drops back into place.
const STEPS: f32 = 4.0;

/// Share of its colour a block shows at `fall`, 0 as it appears above its
/// place and 1 when it has landed: 0.25 up to 1, a tone at a time, odd
/// pixels of the checker a little ahead. NaN counts as landed.
pub fn build(x: u32, y: u32, fall: f32) -> f32 {
    if fall.is_nan() {
        return 1.0;
    }
    let threshold = if tap(x, y) % 2 == 1 { 0.75 } else { 0.25 };
    (STEPS * fall.clamp(0.0, 1.0) + threshold).floor().clamp(1.0, STEPS) / STEPS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flash_holds_three_levels_close_to_the_old_fade() {
        let mut seen = Vec::new();
        for s in 0..=1200 {
            let a = s as f32 / 10_000.0;
            let f = flash(a);
            if seen.last() != Some(&f) {
                seen.push(f);
            }
            if a < FLASH_SECS {
                let old = 1.0 - a / FLASH_SECS;
                assert!((f - old).abs() <= 0.34, "{a}: {f} against {old}");
            }
        }
        assert_eq!(seen, [1.0, 0.5, 0.17, 0.0]);
        assert_eq!(flash(-1.0), 1.0);
        assert_eq!(flash(f32::NAN), 1.0);
        assert_eq!(flash(f32::INFINITY), 0.0);
    }

    #[test]
    fn pieces_fall_through_four_tones_in_a_checker() {
        let mut split = 0;
        let mut seen = Vec::new();
        for s in 0..1000 {
            let k = s as f32 / 1000.0;
            let (a, b) = (piece(3, 2, k), piece(4, 2, k));
            assert!((a - b).abs() <= 0.25 + 1e-6, "{k}: neighbours one tone apart at most");
            assert_eq!(piece(3, 2, k), piece(2, 3, k), "{k}: same tap on the diagonal");
            if a != b {
                split += 1;
            }
            if seen.last() != Some(&a) {
                seen.push(a);
            }
        }
        assert_eq!(seen, [1.0, 0.75, 0.5, 0.25]);
        assert!((300..700).contains(&split), "{split}");
        assert_eq!(piece(0, 0, 1.0), 0.0);
    }

    #[test]
    fn blocks_brighten_a_tone_at_a_time_as_they_land() {
        for (x, y) in [(0, 0), (1, 0)] {
            let mut seen = Vec::new();
            for s in 0..=1000 {
                let l = build(x, y, s as f32 / 1000.0);
                assert!(seen.last().is_none_or(|&p| l >= p), "never dims while it lands");
                if seen.last() != Some(&l) {
                    seen.push(l);
                }
            }
            assert_eq!(seen, [0.25, 0.5, 0.75, 1.0], "({x}, {y})");
        }
        // Odd pixels of the checker are ahead, never by more than a tone.
        let mut split = 0;
        for s in 0..1000 {
            let f = s as f32 / 1000.0;
            let (odd, even) = (build(1, 0, f), build(0, 0, f));
            assert!(odd >= even && odd - even <= 0.25 + 1e-6, "{f}");
            split += usize::from(odd != even);
        }
        assert!((300..700).contains(&split), "{split}");
        assert_eq!(build(0, 0, f32::NAN), 1.0);
        assert_eq!(build(0, 0, 2.0), 1.0);
        assert_eq!(build(1, 0, -1.0), 0.25);
    }
}
