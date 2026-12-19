//! The drifting air in low-fi tone steps (docs/LOOK.md, GAME_DESIGN §9).
//!
//! Motes used to take any brightness from 0.6 to 1.2 at random, at every
//! distance. Now distance sets the tone: the air is cut into four depth bands
//! that use the hold ramp ([`crate::hold_tone::TONES`]), full near the player
//! and darkest far out, where the targets come from, so far motes compete
//! less with what is arriving. A two-tap ordered dither on the mote's number
//! mixes neighbouring bands at each boundary. Each mote keeps one of two
//! ranks, so a band is not one flat shade.
//!
//! Wisps are brightest at the heart and step darker towards their edge in the
//! same ramp, with the hold's dither between steps.
//!
//! Everything is a pure function of the mote's place and number, never of the
//! frame, so both eyes see the same tone and 72, 90 and 120 Hz agree.

use crate::hold_tone::{self, TONES};

/// The two ranks a mote can have, darker and lighter. The old random range
/// was 0.6 to 1.2; the light rank keeps its top.
pub const RANKS: [f32; 2] = [0.9, 1.2];

/// Share of motes in the light rank.
const LIGHT: f32 = 0.5;

/// The two-tap ordered dither: odd motes round low, even ones round high.
fn threshold(k: usize) -> f32 {
    if k % 2 == 1 { 0.25 } else { 0.75 }
}

/// Depth band (index into [`TONES`]) of mote `k` at `along`, 0 at the far end
/// of the air and 1 at the near end.
pub fn band(along: f32, k: usize) -> usize {
    let last = TONES.len() - 1;
    let far = if along.is_finite() { 1.0 - along.clamp(0.0, 1.0) } else { 1.0 };
    ((far * last as f32 + threshold(k) - 0.5).round() as usize).min(last)
}

/// Brightness factor of mote `k` at `along`, with `rank` its own random
/// number in 0..1 (what used to set its brightness directly).
pub fn mote(along: f32, k: usize, rank: f32) -> f32 {
    let r = if rank >= 1.0 - LIGHT { RANKS[1] } else { RANKS[0] };
    TONES[band(along, k)] * r
}

/// Brightness factor of point `i` of a wisp of `points`, counted from its heart.
pub fn wisp(i: usize, points: usize) -> f32 {
    hold_tone::shade(i + 1, points)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BANDS: usize = TONES.len();

    #[test]
    fn the_near_air_is_full_and_the_far_air_darkest() {
        for k in 0..8 {
            assert_eq!(band(1.0, k), 0, "{k}");
            assert_eq!(band(0.0, k), BANDS - 1, "{k}");
        }
        for k in 0..2 {
            assert_eq!(mote(1.0, k, 0.99), RANKS[1]);
            assert!((mote(0.0, k, 0.0) - TONES[BANDS - 1] * RANKS[0]).abs() < 1e-6);
        }
    }

    #[test]
    fn bands_only_brighten_towards_the_player_and_use_every_tone() {
        for k in 0..4 {
            let mut last = BANDS - 1;
            let mut seen = [false; BANDS];
            for s in 0..=400 {
                let b = band(s as f32 / 400.0, k);
                assert!(b <= last, "mote {k} got darker coming closer at {s}");
                assert!(last - b <= 1, "mote {k} skipped a tone at {s}");
                last = b;
                seen[b] = true;
            }
            assert!(seen.iter().all(|s| *s), "{k}: {seen:?}");
        }
    }

    #[test]
    fn neighbouring_motes_dither_across_each_boundary() {
        // Between two band centres, odd and even motes disagree for a while.
        let mixed = (0..=100).map(|s| s as f32 / 100.0).filter(|&a| band(a, 0) != band(a, 1)).count();
        assert!(mixed > 20 && mixed < 60, "{mixed}");
        // Never more than one step apart.
        for s in 0..=100 {
            let a = s as f32 / 100.0;
            assert!(band(a, 0).abs_diff(band(a, 1)) <= 1);
        }
    }

    #[test]
    fn ranks_split_the_motes_and_stay_in_the_old_range() {
        let light = (0..1000).filter(|i| mote(1.0, 0, *i as f32 / 1000.0) == RANKS[1]).count();
        assert!((450..=550).contains(&light), "{light}");
        for along in [-1.0, 0.0, 0.3, 1.0, 2.0, f32::NAN, f32::INFINITY] {
            for rank in [0.0, 0.49, 0.5, 1.0] {
                let m = mote(along, 3, rank);
                assert!(m.is_finite() && (0.45..=1.2).contains(&m), "{along} {rank}: {m}");
            }
        }
    }

    #[test]
    fn a_wisp_is_brightest_at_its_heart_and_steps_darker_out() {
        for points in [2, 8, 14] {
            assert_eq!(wisp(0, points), 1.0);
            assert_eq!(wisp(points - 1, points), TONES[BANDS - 1]);
            let s: Vec<f32> = (0..points).map(|i| wisp(i, points)).collect();
            assert!(s.iter().all(|v| TONES.contains(v)), "{s:?}");
        }
    }
}
