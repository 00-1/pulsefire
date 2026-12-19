//! The HUD song progress line in low-fi tone steps (docs/LOOK.md): the fill
//! is a row of short blocks, one per sixteenth of the song, in the hold ramp
//! ([`crate::hold_tone::TONES`]). The block at "now" is at full brightness
//! and the tones fall back towards the start with the same two-tap ordered
//! dither as the life bar ([`crate::life_tone`]), so the line points at where
//! the song is.
//!
//! The front edge sits exactly at the fraction played; only full blocks leave
//! a gap after them. The shade depends only on how far the song is, never on
//! time: no shimmer, and both eyes see the same pattern.

use crate::life_tone;

/// Blocks in a full line: one per sixteenth of the song.
pub const BLOCKS: usize = 16;

/// Share of a block left dark after it, so the blocks read apart.
pub const GAP: f32 = 0.12;

/// A block first shows once it is this share of its cell wide.
pub const MIN_SHARE: f32 = 0.15;

/// The fill's blocks for `done` (0..=1) of the song, on a line `width` long:
/// `(left, right, colour)` from the line's left end, in play order. `colour`
/// is the fill colour; its tone is applied to red, green and blue. Drawn every
/// frame, so an iterator: a list would allocate.
pub fn blocks(done: f32, width: f32, colour: [f32; 4]) -> impl Iterator<Item = (f32, f32, [f32; 4])> {
    let done = if done.is_nan() { 0.0 } else { done.clamp(0.0, 1.0) };
    let cell = width / BLOCKS as f32;
    let front = done * width;
    let lit = life_tone::lit(done, BLOCKS);
    (0..lit).filter_map(move |i| {
        let left = i as f32 * cell;
        let full = left + cell * (1.0 - GAP);
        let right = if i + 1 < lit || done >= 1.0 { full } else { front.min(full) };
        // A sliver thinner than a pixel would flicker at the start of a block.
        (right - left > MIN_SHARE * cell).then(|| (left, right, life_tone::tint(colour, i, lit, BLOCKS)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hold_tone::TONES;

    const FILL: [f32; 4] = [0.75, 0.82, 0.95, 0.6];
    const TRACK: [f32; 4] = [0.2, 0.24, 0.34, 0.3];

    fn blocks(done: f32, width: f32, colour: [f32; 4]) -> Vec<(f32, f32, [f32; 4])> {
        super::blocks(done, width, colour).collect()
    }

    fn light(c: [f32; 4]) -> f32 {
        c[0] + c[1] + c[2]
    }

    #[test]
    fn nothing_before_the_song_and_sixteen_blocks_at_the_end() {
        assert!(blocks(0.0, 1.0, FILL).is_empty());
        assert!(blocks(-0.5, 1.0, FILL).is_empty());
        assert!(blocks(f32::NAN, 1.0, FILL).is_empty());
        assert_eq!(blocks(1.0, 1.0, FILL).len(), BLOCKS);
        assert_eq!(blocks(1.7, 1.0, FILL).len(), BLOCKS);
        assert_eq!(blocks(0.5, 1.0, FILL).len(), BLOCKS / 2);
        assert_eq!(blocks(0.51, 1.0, FILL).len(), BLOCKS / 2 + 1);
    }

    #[test]
    fn the_front_edge_is_where_the_song_is() {
        for n in 1..200 {
            let done = n as f32 / 200.0;
            let b = blocks(done, 2.0, FILL);
            let Some(last) = b.last() else {
                assert!(done * BLOCKS as f32 <= MIN_SHARE, "{done}: nothing lit");
                continue;
            };
            assert!(last.1 <= done * 2.0 + 1e-5, "{done}: {last:?}");
            // Never more than one gap and a sliver short of it.
            assert!(last.1 >= done * 2.0 - 2.0 / BLOCKS as f32 * (GAP + MIN_SHARE) - 1e-5, "{done}: {last:?}");
            assert!(b[0].0.abs() < 1e-6, "starts at the left end");
        }
    }

    #[test]
    fn blocks_run_left_to_right_with_a_gap_and_stay_on_the_line() {
        let b = blocks(1.0, 3.0, FILL);
        for w in b.windows(2) {
            assert!(w[0].1 < w[1].0, "{w:?}");
            assert!(w[1].0 - w[0].1 > 0.0);
        }
        assert!(b.iter().all(|&(l, r, _)| l >= 0.0 && r <= 3.0 && r > l));
    }

    #[test]
    fn now_is_brightest_and_a_full_line_uses_every_tone() {
        for n in 1..=64 {
            let b = blocks(n as f32 / 64.0, 1.0, FILL);
            let now = b.last().unwrap().2;
            assert_eq!(now, FILL, "{n}");
            assert!(b.iter().all(|x| light(x.2) <= light(now) + 1e-6));
        }
        let full = blocks(1.0, 1.0, FILL);
        for t in TONES {
            let c = [FILL[0] * t, FILL[1] * t, FILL[2] * t, FILL[3]];
            assert!(full.iter().any(|x| x.2 == c), "{t}");
        }
        assert!(light(full[0].2) < light(full[BLOCKS - 1].2), "darkest at the start");
        // Neighbours never jump more than one step.
        let step = |c: [f32; 4]| TONES.iter().position(|&t| (FILL[1] * t - c[1]).abs() < 1e-6).unwrap();
        for w in full.windows(2) {
            assert!(step(w[0].2).abs_diff(step(w[1].2)) <= 1);
        }
    }

    #[test]
    fn the_darkest_block_stands_clear_of_the_track() {
        let full = blocks(1.0, 1.0, FILL);
        let darkest = full.iter().map(|x| light(x.2)).fold(f32::MAX, f32::min);
        assert!(darkest > 1.5 * light(TRACK), "{darkest}");
        assert!(full.iter().all(|x| x.2[3] == FILL[3]), "alpha kept");
    }
}
