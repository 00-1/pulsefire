//! A shot's tracer in low-fi tone steps (docs/LOOK.md): the core is drawn as
//! a few blocks of the tracer colour, dim at the hand and full at the target,
//! so the line points at what was shot. Over its short life the whole line
//! steps one shade darker each quarter instead of fading smoothly, the way
//! debris fades (`debris::stepped`).
//!
//! The core's dim hand end also crosses the score and life bar below the
//! target field more quietly than the old core of one brightness (TASKS, C5).
//! The soft halo stays one strip: its ends fade, so cut into blocks it would
//! show dark notches at every join.
//! A shade depends only on a block's place along the shot and on the shot's
//! age, so both eyes see the same steps.

/// Shades of the tracer colour, target end first. Each is more than 10%
/// darker than the one before.
pub const TONES: [f32; 4] = [1.0, 0.8, 0.64, 0.5];

/// Blocks the core is cut into, hand first.
pub const BLOCKS: usize = TONES.len();

/// Tone step (index into [`TONES`]) of block `k` (0 at the hand) at `age`
/// (0 at the shot, 1 at the end of its life).
pub fn step(k: usize, age: f32) -> usize {
    let last = TONES.len() - 1;
    let from_target = last - k.min(last);
    // Quarters of the life: 0, 1, 2, 3 steps darker.
    let fade = (age.clamp(0.0, 1.0) * TONES.len() as f32).floor() as usize;
    (from_target + fade).min(last)
}

/// Brightness factor of block `k` at `age`.
pub fn shade(k: usize, age: f32) -> f32 {
    TONES[step(k, age)]
}

/// Centre and length of block `k` of the line `from`..`to`. The blocks meet
/// end to end and together cover the whole line.
pub fn block(from: [f32; 3], to: [f32; 3], k: usize) -> ([f32; 3], f32) {
    let d = [0, 1, 2].map(|i| to[i] - from[i]);
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let t = (k as f32 + 0.5) / BLOCKS as f32;
    ([0, 1, 2].map(|i| from[i] + d[i] * t), len / BLOCKS as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tones_fall_in_clear_steps_and_stay_visible() {
        assert_eq!(TONES[0], 1.0, "the target end keeps the full tracer colour");
        for w in TONES.windows(2) {
            assert!(w[1] < w[0] * 0.9, "{TONES:?}");
        }
        assert!(TONES[TONES.len() - 1] >= 0.5, "the hand end never vanishes");
    }

    #[test]
    fn a_fresh_shot_is_brightest_at_the_target_and_dimmest_at_the_hand() {
        assert_eq!(shade(BLOCKS - 1, 0.0), 1.0);
        assert_eq!(step(0, 0.0), TONES.len() - 1);
        for k in 1..BLOCKS {
            assert!(shade(k, 0.0) > shade(k - 1, 0.0), "block {k}");
        }
        // Every tone is used along a fresh shot.
        let mut used = [false; TONES.len()];
        for k in 0..BLOCKS {
            used[step(k, 0.0)] = true;
        }
        assert!(used.iter().all(|u| *u));
    }

    #[test]
    fn the_line_fades_in_steps_and_never_brightens() {
        for k in 0..BLOCKS {
            let mut last = f32::INFINITY;
            let mut levels = Vec::new();
            for i in 0..=100 {
                let s = shade(k, i as f32 / 100.0);
                assert!(s <= last, "block {k} brightened at age {i}%");
                assert!(TONES.contains(&s));
                last = s;
                if levels.last() != Some(&s) {
                    levels.push(s);
                }
            }
            // At most one change per quarter of the life.
            assert!(levels.len() <= TONES.len(), "{levels:?}");
        }
        // Each quarter of the life darkens the target end by one step.
        for q in 0..TONES.len() {
            assert_eq!(step(BLOCKS - 1, (q as f32 + 0.5) / TONES.len() as f32), q);
        }
        // Out-of-range ages are clamped, not wrapped or panicking.
        assert_eq!(step(BLOCKS - 1, -1.0), 0);
        assert_eq!(step(BLOCKS - 1, 5.0), TONES.len() - 1);
        assert_eq!(step(99, 0.0), 0, "past the last block is still the target end");
    }

    #[test]
    fn blocks_meet_end_to_end_along_the_whole_line() {
        let (from, to): ([f32; 3], [f32; 3]) = ([0.2, -0.4, -0.1], [1.0, 1.6, -7.0]);
        let d = [0, 1, 2].map(|i| to[i] - from[i]);
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let mut total = 0.0f32;
        for k in 0..BLOCKS {
            let (mid, l) = block(from, to, k);
            total += l;
            // Where this block ends is where the next one starts.
            let end = (k as f32 + 1.0) / BLOCKS as f32;
            let reach = [0, 1, 2].map(|i| mid[i] + d[i] / len * l / 2.0);
            for i in 0..3 {
                assert!((reach[i] - (from[i] + d[i] * end)).abs() < 1e-4, "block {k}");
            }
        }
        assert!((total - len).abs() < 1e-4);
        let (first, _) = block(from, to, 0);
        let (last, _) = block(from, to, BLOCKS - 1);
        assert!(first[2] > last[2], "block 0 is the hand end");
    }
}
