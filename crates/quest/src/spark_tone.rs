//! A results firework's shards go out in low-fi tone steps (docs/LOOK.md),
//! like the finish moment's rings and a dropped hold's joints.
//!
//! Each shard used to dim smoothly (1 - 0.6 k) over its life. Now it holds
//! one of four flat lights, 1.0, 0.8, 0.6 and 0.4, and steps down one at a
//! time, and neighbouring shards switch at different moments (the two-tap
//! ordered dither of the holds and the air), so each step shows for a moment
//! as two tones mixed in the ball, never as a smooth gradient. The shard
//! still shrinks smoothly to nothing at the end, as before.
//!
//! The light is a pure function of the shard's number and its share of its
//! life on the display clock, so both eyes see the same at 72, 90 and
//! 120 Hz. It never ends brighter than the old fade did (0.4), and is never
//! more than 0.2 off it, so the bursts behind the results panel compete with
//! the numbers no more than before.

/// Flat lights a shard can hold.
pub const STEPS: usize = 4;

/// The lights, newest first: the old fade's start and end, in even steps.
pub const LEVELS: [f32; STEPS] = [1.0, 0.8, 0.6, 0.4];

/// The two-tap ordered dither: odd shards step early, even ones late.
fn threshold(shard: u32) -> f32 {
    if shard % 2 == 1 { 0.75 } else { 0.25 }
}

/// Light of shard `shard` at `k`, 0 as it bursts and 1 at the end of its
/// life. NaN and anything before the burst count as its start; past the end
/// it holds the last level (the shard has shrunk to nothing by then).
pub fn shard(shard: u32, k: f32) -> f32 {
    let k = if k.is_nan() { 0.0 } else { k.clamp(0.0, 1.0) };
    let step = (STEPS as f32 * k + threshold(shard) - 0.5).floor().clamp(0.0, (STEPS - 1) as f32);
    LEVELS[step as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn old(k: f32) -> f32 {
        1.0 - 0.6 * k
    }

    #[test]
    fn a_shard_starts_full_and_steps_down_through_every_level_once() {
        for s in 0..2 {
            assert_eq!(shard(s, 0.0), 1.0, "shard {s}");
            let mut seen: Vec<f32> = Vec::new();
            for i in 0..1000 {
                let l = shard(s, i as f32 / 1000.0);
                assert!(seen.last().is_none_or(|&p| l <= p), "shard {s} never brightens");
                if seen.last() != Some(&l) {
                    seen.push(l);
                }
            }
            assert_eq!(seen, LEVELS, "shard {s}: each level once, in order");
        }
    }

    #[test]
    fn neighbours_mix_two_levels_at_each_step_and_never_differ_by_more_than_one() {
        let mut split = 0;
        for i in 0..1000 {
            let k = i as f32 / 1000.0;
            let (odd, even) = (shard(1, k), shard(2, k));
            assert!((odd - even).abs() <= 0.2 + 1e-6, "{k}");
            assert!(odd <= even, "odd shards step first");
            if odd != even {
                split += 1;
            }
        }
        // Two levels side by side for about half the life: mixed, not bands.
        assert!((300..700).contains(&split), "{split}");
    }

    #[test]
    fn steps_stay_close_to_the_old_smooth_fade_and_never_end_brighter() {
        for s in 0..2 {
            for i in 0..1000 {
                let k = i as f32 / 1000.0;
                let d = shard(s, k) - old(k);
                assert!(d.abs() <= 0.2, "shard {s} at {k}: {d}");
            }
            assert!(shard(s, 0.999) <= old(0.999) + 1e-6, "shard {s} ends no brighter");
        }
    }

    #[test]
    fn odd_input_does_not_panic_and_stays_on_a_level() {
        for k in [f32::NAN, f32::NEG_INFINITY, -1.0, 2.0, f32::INFINITY] {
            for s in [0, 1, u32::MAX] {
                assert!(LEVELS.contains(&shard(s, k)), "{s} {k}");
            }
        }
        assert_eq!(shard(0, f32::NAN), 1.0);
        assert_eq!(shard(1, -1.0), 1.0);
        assert_eq!(shard(3, f32::INFINITY), 0.4);
    }
}
