//! A held button's fill (QUIT on pause, a player's bin) in low-fi tone steps
//! (docs/LOOK.md): a row of `BLOCKS` blocks across the button instead of a
//! smooth bar. Full blocks are lit; the block at the front steps up through
//! `STEPS` flat tones and is lit too once it is full. So the 1.5 s hold
//! reads as six beats of a quarter second, and a let-go fill drains back
//! down the same steps.
//!
//! The shape depends only on how full the button is: no shimmer, and both
//! eyes see the same. At most `BLOCKS` quads, from an iterator: nothing is
//! allocated.

/// Blocks across a full button.
pub(super) const BLOCKS: usize = 6;
/// Flat tones the front block steps through before it is full.
pub(super) const STEPS: usize = 4;
/// Share of a block left dark after it, so the blocks read apart.
pub(super) const GAP: f32 = 0.12;

/// The blocks for a fill `k` (0..=1) of a button `width` wide:
/// `(left, right, tone)` from the button's left edge, left to right. `tone`
/// is a flat share of the fill colour, `1/STEPS` to 1. Nothing for an empty
/// fill; the first block shows at its lowest tone as soon as a hold starts.
pub(super) fn blocks(k: f32, width: f32) -> impl Iterator<Item = (f32, f32, f32)> {
    let k = if k.is_nan() { 0.0 } else { k.clamp(0.0, 1.0) };
    let cell = width / BLOCKS as f32;
    let at = k * BLOCKS as f32;
    let full = at.floor() as usize;
    // The front block's tone: the next flat step up from where it is, so a
    // hold just begun already shows, and a fill exactly on a block's end
    // adds no empty front.
    let front = ((at - full as f32) * STEPS as f32).ceil() as usize;
    let shown = if front > 0 { full + 1 } else { full }.min(BLOCKS);
    (0..shown).map(move |i| {
        let tone = if i < full { 1.0 } else { front as f32 / STEPS as f32 };
        let left = i as f32 * cell;
        (left, left + cell * (1.0 - GAP), tone)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks(k: f32) -> Vec<(f32, f32, f32)> {
        super::blocks(k, 1.2).collect()
    }

    /// Light shown: width times tone, summed.
    fn light(b: &[(f32, f32, f32)]) -> f32 {
        b.iter().map(|&(l, r, t)| (r - l) * t).sum()
    }

    #[test]
    fn empty_shows_nothing_and_full_lights_every_block() {
        assert!(blocks(0.0).is_empty());
        assert!(blocks(-1.0).is_empty());
        assert!(blocks(f32::NAN).is_empty());
        let full = blocks(1.0);
        assert_eq!(full.len(), BLOCKS);
        assert!(full.iter().all(|b| b.2 == 1.0));
        assert_eq!(blocks(3.0), full);
        assert!(full[0].0.abs() < 1e-6 && full[BLOCKS - 1].1 <= 1.2);
        for w in full.windows(2) {
            assert!(w[0].1 < w[1].0, "a gap between blocks: {w:?}");
        }
    }

    #[test]
    fn a_hold_just_begun_shows_one_dim_block() {
        let b = blocks(0.001);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].2, 1.0 / STEPS as f32);
    }

    #[test]
    fn the_fill_rises_in_flat_steps_one_tone_at_a_time() {
        let tones: Vec<f32> = (1..=STEPS).map(|s| s as f32 / STEPS as f32).collect();
        let mut seen = Vec::new();
        let mut last = 0.0;
        for n in 0..=3000 {
            let b = blocks(n as f32 / 3000.0);
            // Only the front block may be dim; every tone is a flat step.
            for (i, x) in b.iter().enumerate() {
                assert!(tones.contains(&x.2), "{n}: {x:?}");
                assert!(i + 1 == b.len() || x.2 == 1.0, "{n}: {b:?}");
            }
            let now = light(&b);
            assert!(now >= last - 1e-6, "{n}: never darker as it fills");
            last = now;
            if seen.last() != Some(&(b.len(), now)) {
                seen.push((b.len(), now));
            }
        }
        // One look per block and tone, plus empty: each a visible step.
        assert_eq!(seen.len(), BLOCKS * STEPS + 1, "{seen:?}");
    }

    #[test]
    fn it_stays_close_to_the_true_fill() {
        // Never ahead of or behind the smooth bar by more than one block.
        for n in 0..=500 {
            let k = n as f32 / 500.0;
            let lit = light(&blocks(k)) / (1.2 * (1.0 - GAP));
            assert!((lit - k).abs() <= 1.0 / BLOCKS as f32 + 1e-5, "{k}: {lit}");
        }
    }
}
