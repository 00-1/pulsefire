//! The waves of light over the floor go out in low-fi tone steps
//! (docs/LOOK.md, GAME_DESIGN §9).
//!
//! Two rings of light run out over the floor from the platform: the one that
//! opens a drop (`show::draw`) and the gold one that opens an Overdrive
//! (`show::floor_wave`). Both used to dim smoothly as they grew, the drop's
//! as (1 - u)² and the Overdrive's as (1 - u). Now each of the ring's strips
//! holds one of the flat shares of [`crate::torn_tone`] (1, 0.75, 0.5, 0.25,
//! then dark) and steps down one share at a time. Odd strips step a dither
//! ahead of even ones, so for about half of the wave the ring shows a
//! checker of two neighbouring tones instead of a gradient.
//!
//! The ring still grows smoothly; only its light steps. The share is a pure
//! function of the strip's number and the wave's progress on the song's
//! clock, so a pause holds it and both eyes see the same at 72, 90 and
//! 120 Hz. It is never more than 0.19 off the old fade, and dark at the end
//! as before.

use crate::torn_tone;

/// Share of its light strip `seg` of the drop's wave shows at `u`, 0 as the
/// drop opens and 1 at the end of the wave. Follows the old (1 - u)².
pub fn drop(seg: u32, u: f32) -> f32 {
    let u = if u.is_nan() { 0.0 } else { u.clamp(0.0, 1.0) };
    torn_tone::glow(seg as usize, 1.0 - (1.0 - u) * (1.0 - u))
}

/// Share of its light strip `seg` of the Overdrive's wave shows at `u`.
/// Follows the old (1 - u).
pub fn overdrive(seg: u32, u: f32) -> f32 {
    torn_tone::glow(seg as usize, u)
}

#[cfg(test)]
mod tests {
    use super::*;

    type Share = fn(u32, f32) -> f32;
    const WAVES: [(Share, fn(f32) -> f32); 2] = [(drop, |u| (1.0 - u) * (1.0 - u)), (overdrive, |u| 1.0 - u)];

    #[test]
    fn each_strip_starts_full_and_steps_down_through_every_tone_to_dark() {
        for (share, _) in WAVES {
            for seg in 0..4 {
                assert_eq!(share(seg, 0.0), 1.0);
                assert_eq!(share(seg, f32::NAN), 1.0, "NaN is the start");
                let mut seen = Vec::new();
                for s in 0..=1000 {
                    let l = share(seg, s as f32 / 1000.0);
                    assert!(seen.last().is_none_or(|&p| l <= p), "never brightens");
                    if seen.last() != Some(&l) {
                        seen.push(l);
                    }
                }
                assert_eq!(seen, [1.0, 0.75, 0.5, 0.25, 0.0], "strip {seg}");
                assert_eq!(share(seg, 2.0), 0.0);
            }
        }
    }

    #[test]
    fn neighbouring_strips_show_a_checker_of_two_tones_for_half_the_wave() {
        for (share, _) in WAVES {
            let mut split = 0;
            for s in 0..1000 {
                let u = s as f32 / 1000.0;
                let (odd, even) = (share(1, u), share(0, u));
                assert!(odd <= even && even - odd <= 0.25 + 1e-6, "{u}: odd steps first, one tone apart");
                assert_eq!((share(3, u), share(2, u)), (odd, even), "{u}: only odd or even matters");
                if odd != even {
                    split += 1;
                }
            }
            assert!((300..700).contains(&split), "{split}");
        }
    }

    #[test]
    fn steps_stay_close_to_the_old_smooth_fade() {
        for (share, old) in WAVES {
            for seg in 0..2 {
                for s in 0..=1000 {
                    let u = s as f32 / 1000.0;
                    let d = share(seg, u) - old(u);
                    assert!(d.abs() <= 0.19, "strip {seg} at {u}: {d}");
                }
            }
        }
    }
}
