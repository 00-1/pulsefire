//! The finish moment (`finale.rs`) lights and fades in low-fi tone steps
//! (docs/LOOK.md), like the shock rings, the words and the debris.
//!
//! Its rings used to dim smoothly (1 - k) as they opened, the light columns
//! rose smoothly over 0.2 s, and the word and the columns faded out smoothly
//! over the last half second. Now each holds one of four flat shares of its
//! light (0.25, 0.5, 0.75, 1.0) and moves a share at a time. Neighbours
//! switch at different moments, the two-tap ordered dither of the holds and
//! the dropped joints: odd ring strips and columns step early, even ones
//! late. So each opening ring is a checker of two neighbouring tones for half
//! of every step, and goes out strip by strip instead of in one smooth wash.
//!
//! Only brightness steps. The rings still open smoothly and the word still
//! shrinks smoothly, so the motion is unchanged. Every share is a pure
//! function of a part's rank and its age on the display clock, so both eyes
//! see the same picture at 72, 90 and 120 Hz. A step is never more than a
//! quarter above the old smooth share, so nothing is held brighter than
//! before.

/// Flat shares a part can hold.
pub const STEPS: f32 = 4.0;

/// The two-tap ordered dither: odd ranks step early, even ones late.
fn threshold(rank: u32) -> f32 {
    if rank % 2 == 1 { 0.25 } else { 0.75 }
}

/// The share `lit` (0 dark, 1 full) as a flat step for a part of rank
/// `rank`. NaN counts as full; out-of-range input clamps.
pub fn step(lit: f32, rank: u32) -> f32 {
    let lit = if lit.is_nan() { 1.0 } else { lit.clamp(0.0, 1.0) };
    (STEPS * lit + threshold(rank)).floor().min(STEPS) / STEPS
}

/// Share of its light a ring strip of rank `strip` shows at `k`, the share
/// of the ring's life gone (0 as it opens, 1 at the end).
pub fn ring(strip: u32, k: f32) -> f32 {
    step(1.0 - k, strip)
}

/// Share of its light a column, or the word, shows: `rise` is how far it has
/// lit (0 to 1 over its rise) and `fade` how much of the closing fade is left
/// (1 until the last half second, then down to 0). Both step.
pub fn light(rank: u32, rise: f32, fade: f32) -> f32 {
    step(rise, rank) * step(fade, rank)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHARES: [f32; 4] = [1.0, 0.75, 0.5, 0.25];

    #[test]
    fn a_ring_strip_starts_full_and_steps_down_through_every_share_to_dark() {
        for strip in 0..2 {
            assert_eq!(ring(strip, 0.0), 1.0, "strip {strip}");
            let mut seen = Vec::new();
            for s in 0..=1000 {
                let l = ring(strip, s as f32 / 1000.0);
                assert!(seen.last().is_none_or(|&p| l <= p), "strip {strip} never brightens");
                if seen.last() != Some(&l) {
                    seen.push(l);
                }
            }
            assert_eq!(seen, [SHARES.as_slice(), &[0.0]].concat(), "strip {strip}: each share once, in order");
        }
    }

    #[test]
    fn neighbouring_strips_dither_for_half_of_each_step_and_never_differ_by_more_than_one() {
        let mut mixed = 0;
        let n = 1000;
        for s in 0..n {
            let k = s as f32 / n as f32;
            let (a, b) = (ring(0, k), ring(1, k));
            assert!((a - b).abs() <= 1.0 / STEPS + 1e-6, "k {k}: {a} vs {b}");
            assert!(a >= b, "even strips step late");
            mixed += usize::from(a != b);
        }
        let share = mixed as f32 / n as f32;
        assert!((0.4..0.6).contains(&share), "checkered {share} of the life");
    }

    #[test]
    fn steps_stay_close_to_the_old_smooth_share_and_never_far_above_it() {
        for rank in 0..4 {
            for s in 0..=1000 {
                let lit = s as f32 / 1000.0;
                let l = step(lit, rank);
                assert!(l <= lit + 0.25 + 1e-6, "rank {rank} at {lit}: {l} held too bright");
                assert!(l >= lit - 0.25 - 1e-6, "rank {rank} at {lit}: {l} too dark");
                assert!(SHARES.contains(&l) || l == 0.0, "flat shares only: {l}");
            }
        }
    }

    #[test]
    fn a_column_rises_and_fades_in_steps_and_is_full_between() {
        for rank in 1..5 {
            assert_eq!(light(rank, 1.0, 1.0), 1.0, "full once risen");
            assert_eq!(light(rank, 0.0, 1.0), 0.0, "dark before it rises");
            assert_eq!(light(rank, 1.0, 0.0), 0.0, "dark at the end");
            let mut last = 0.0;
            for s in 0..=100 {
                let l = light(rank, s as f32 / 100.0, 1.0);
                assert!(l >= last, "rank {rank}: the rise never dims");
                last = l;
            }
        }
    }

    #[test]
    fn nan_and_out_of_range_input_stays_finite() {
        assert_eq!(step(f32::NAN, 0), 1.0);
        assert_eq!(ring(3, f32::NAN), 1.0);
        assert_eq!(step(-3.0, 1), 0.0);
        assert_eq!(step(7.0, 2), 1.0);
        assert_eq!(ring(0, 2.0), 0.0);
        assert_eq!(ring(1, -1.0), 1.0);
    }
}
