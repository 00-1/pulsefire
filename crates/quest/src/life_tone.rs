//! The HUD life bar in low-fi tone steps (docs/LOOK.md): the blocks use the
//! hold ramp ([`crate::hold_tone::TONES`]), brightest at the bar's live edge
//! and falling back towards its start with the same two-tap ordered dither.
//!
//! The ramp spans a full bar and is measured back from the edge, so the edge
//! where life runs out is always at full brightness and a short bar at low
//! life stays bright. The shade depends only on how many blocks are lit, never
//! on time: no shimmer, and both eyes see the same pattern.

use crate::hold_tone;

/// Number of lit blocks (the last may be partly lit) for `life` 0..=1 of a
/// bar of `blocks`.
pub fn lit(life: f32, blocks: usize) -> usize {
    (life.clamp(0.0, 1.0) * blocks as f32).ceil() as usize
}

/// Tone step of block `i` (0 = start of the bar) when `lit` blocks of
/// `blocks` are lit: step 0 at the edge.
pub fn step(i: usize, lit: usize, blocks: usize) -> usize {
    let back = lit.saturating_sub(i + 1);
    hold_tone::step(back + 1, blocks.max(1))
}

/// `colour` with block `i`'s tone applied to red, green and blue; alpha kept.
pub fn tint(colour: [f32; 4], i: usize, lit: usize, blocks: usize) -> [f32; 4] {
    let s = hold_tone::TONES[step(i, lit, blocks)];
    [colour[0] * s, colour[1] * s, colour[2] * s, colour[3]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hold_tone::TONES;

    const BLOCKS: usize = 20;

    #[test]
    fn lit_counts_a_partly_lit_last_block() {
        assert_eq!(lit(1.0, BLOCKS), BLOCKS);
        assert_eq!(lit(0.0, BLOCKS), 0);
        assert_eq!(lit(0.51, BLOCKS), 11);
        assert_eq!(lit(0.01, BLOCKS), 1);
        assert_eq!(lit(2.0, BLOCKS), BLOCKS);
        assert_eq!(lit(-1.0, BLOCKS), 0);
    }

    #[test]
    fn the_live_edge_is_always_full_brightness() {
        for n in 1..=BLOCKS {
            assert_eq!(step(n - 1, n, BLOCKS), 0, "{n}");
            assert_eq!(tint([0.3, 1.0, 0.6, 0.8], n - 1, n, BLOCKS), [0.3, 1.0, 0.6, 0.8]);
        }
    }

    #[test]
    fn a_full_bar_uses_every_tone_and_darkens_towards_its_start() {
        let s: Vec<usize> = (0..BLOCKS).map(|i| step(i, BLOCKS, BLOCKS)).collect();
        for t in 0..TONES.len() {
            assert!(s.contains(&t), "{s:?}");
        }
        assert_eq!(s[0], TONES.len() - 1, "{s:?}");
        assert!(s.windows(2).all(|w| w[0].abs_diff(w[1]) <= 1), "{s:?}");
        // Pairs of blocks get brighter towards the edge.
        let pairs: Vec<usize> = s.chunks(2).map(|c| c.iter().sum()).collect();
        assert!(pairs.windows(2).all(|w| w[1] <= w[0]), "{pairs:?}");
    }

    #[test]
    fn low_life_stays_bright() {
        // A quarter bar or less never drops below the second tone.
        for n in 1..=BLOCKS / 4 {
            for i in 0..n {
                assert!(step(i, n, BLOCKS) <= 1, "{i} of {n}");
            }
        }
    }

    #[test]
    fn the_pattern_moves_with_the_edge() {
        // Losing a block shifts the shades with it, so each block's distance
        // from the edge decides its tone, not its place on the bar.
        for n in 2..=BLOCKS {
            for back in 0..n - 1 {
                assert_eq!(step(n - 1 - back, n, BLOCKS), step(n - 2 - back, n - 1, BLOCKS), "{n} {back}");
            }
        }
    }

    #[test]
    fn the_darkest_block_stays_readable_in_both_life_colours() {
        let dark = TONES[TONES.len() - 1];
        for c in [[0.3f32, 1.0, 0.6], [1.0, 0.2, 0.2]] {
            let peak = c.iter().cloned().fold(0.0, f32::max) * dark;
            assert!(peak >= 0.5, "{c:?}");
        }
    }
}
