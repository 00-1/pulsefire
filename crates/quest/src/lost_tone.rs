//! ENDLESS: the part of the life bar that is gone for good, in low-fi tone
//! steps (docs/LOOK.md). It used to be one flat dark red strip; it is now a
//! row of dark red cells on the life bar's own block grid, so a player can
//! count how many blocks each drop has taken for good.
//!
//! The cell at the cap (the newest loss, next to the live part of the bar) is
//! the brightest, and the tones of the hold ramp ([`crate::hold_tone::TONES`])
//! fall back towards the bar's far end with the same two-tap ordered dither as
//! the life bar ([`crate::life_tone`]). The ramp spans a full bar measured from
//! the cap, so the pattern moves with the cap and never with time: no shimmer,
//! and both eyes see the same pattern.

use crate::hold_tone;

/// Share of a block the cell covers, centred in it: the same footprint as a
/// lit life block, so lost cells sit exactly where the blocks were.
pub const FILL: f32 = 0.86;

/// Cells of the lost part for a cap of `cap` (0..=1 of full health) on a bar
/// `width` long split into `blocks`: `(left, right, colour)` measured from the
/// bar's left end, left to right. The block the cap falls in is cut at the
/// cap. `colour` is the strip's colour; its tone is applied to red, green and
/// blue. Drawn every frame, so an iterator: a list would allocate.
pub fn cells(cap: f32, width: f32, blocks: usize, colour: [f32; 4]) -> impl Iterator<Item = (f32, f32, [f32; 4])> {
    let cap = if cap.is_nan() { 1.0 } else { cap.clamp(0.0, 1.0) };
    let cell = width / blocks.max(1) as f32;
    let edge = cap * width;
    let first = ((cap * blocks as f32).floor() as usize).min(blocks);
    (first..blocks).filter_map(move |i| {
        let pad = cell * (1.0 - FILL) / 2.0;
        let left = (i as f32 * cell + pad).max(edge);
        let right = (i as f32 + 1.0) * cell - pad;
        (right - left > 1e-6 * width.max(1.0)).then(|| (left, right, tint(colour, i - first, blocks)))
    })
}

/// `colour` in the tone of the cell `back` blocks past the cap.
fn tint(colour: [f32; 4], back: usize, blocks: usize) -> [f32; 4] {
    let s = hold_tone::TONES[hold_tone::step(back + 1, blocks.max(1))];
    [colour[0] * s, colour[1] * s, colour[2] * s, colour[3]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hold_tone::TONES;

    const BLOCKS: usize = 20;
    const RED: [f32; 4] = [0.45, 0.08, 0.12, 0.35];

    fn cells(cap: f32, width: f32) -> Vec<(f32, f32, [f32; 4])> {
        super::cells(cap, width, BLOCKS, RED).collect()
    }

    fn step(c: [f32; 4]) -> usize {
        TONES.iter().position(|&t| (RED[0] * t - c[0]).abs() < 1e-6).expect("a ramp tone")
    }

    #[test]
    fn nothing_is_lost_at_a_full_cap_and_every_block_at_none() {
        assert!(cells(1.0, 1.0).is_empty());
        assert!(cells(1.5, 1.0).is_empty());
        assert!(cells(f32::NAN, 1.0).is_empty());
        assert_eq!(cells(0.0, 1.0).len(), BLOCKS);
        assert_eq!(cells(-1.0, 1.0).len(), BLOCKS);
        assert_eq!(cells(0.5, 1.0).len(), BLOCKS / 2);
        // A cap inside a block cuts that block too.
        assert_eq!(cells(0.52, 1.0).len(), BLOCKS / 2);
        assert_eq!(cells(0.48, 1.0).len(), BLOCKS / 2 + 1);
    }

    #[test]
    fn cells_start_at_the_cap_and_stay_on_the_bar() {
        for n in 0..=200 {
            let cap = n as f32 / 200.0;
            let c = cells(cap, 3.6);
            for &(l, r, _) in &c {
                assert!(l >= cap * 3.6 - 1e-5 && r <= 3.6 + 1e-5 && r > l, "{cap}: {l} {r}");
            }
            for w in c.windows(2) {
                assert!(w[0].1 < w[1].0, "a gap between cells: {w:?}");
            }
            // Never more than a block's gap away from the cap.
            if let Some(&(l, _, _)) = c.first() {
                assert!(l - cap * 3.6 <= 3.6 / BLOCKS as f32 * (1.0 - FILL) + 1e-5, "{cap}: {l}");
            }
        }
    }

    #[test]
    fn whole_lost_blocks_sit_where_the_life_blocks_were() {
        // `game::hud` draws block i over cell * (i + 0.07) .. cell * (i + 0.93).
        let cell = 3.6 / BLOCKS as f32;
        for (k, &(l, r, _)) in cells(0.25, 3.6).iter().enumerate() {
            let i = (BLOCKS / 4 + k) as f32;
            assert!((l - cell * (i + 0.07)).abs() < 1e-5, "{k}: {l}");
            assert!((r - cell * (i + 0.93)).abs() < 1e-5, "{k}: {r}");
        }
    }

    #[test]
    fn the_cap_is_brightest_and_the_far_end_darkest() {
        let all = cells(0.0, 1.0);
        let s: Vec<usize> = all.iter().map(|c| step(c.2)).collect();
        assert_eq!(s[0], 0, "{s:?}");
        assert_eq!(s[BLOCKS - 1], TONES.len() - 1, "{s:?}");
        for t in 0..TONES.len() {
            assert!(s.contains(&t), "every tone: {s:?}");
        }
        assert!(s.windows(2).all(|w| w[0].abs_diff(w[1]) <= 1), "{s:?}");
        // Pairs of cells get darker away from the cap.
        let pairs: Vec<usize> = s.chunks(2).map(|c| c.iter().sum()).collect();
        assert!(pairs.windows(2).all(|w| w[1] >= w[0]), "{pairs:?}");
        // The cell at the cap is always at full tone, alpha always kept.
        for n in 0..BLOCKS {
            let c = cells(n as f32 / BLOCKS as f32, 1.0);
            assert_eq!(c[0].2, RED, "{n}");
            assert!(c.iter().all(|x| x.2[3] == RED[3]));
        }
    }

    #[test]
    fn the_pattern_moves_with_the_cap() {
        // Losing two more blocks shifts the tones, it does not repaint them.
        let a: Vec<usize> = cells(0.5, 1.0).iter().map(|c| step(c.2)).collect();
        let b: Vec<usize> = cells(0.4, 1.0).iter().map(|c| step(c.2)).collect();
        assert_eq!(a[..], b[..a.len()]);
    }

    #[test]
    fn the_darkest_cell_stays_dim_red_and_never_reads_as_life() {
        let darkest = cells(0.0, 1.0).last().unwrap().2;
        assert!(darkest[0] >= 0.45 * TONES[TONES.len() - 1] - 1e-6);
        assert!(darkest[0] > 3.0 * darkest[1].max(darkest[2]), "still red: {darkest:?}");
    }
}
