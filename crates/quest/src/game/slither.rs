//! A waiting hold's jointed body breathes on the beat (GAME_DESIGN §2,
//! Sustain beam: "a creature with a long jointed body"). Before, its joints
//! sat still while the head creature in front of them leaned and crouched
//! on the beat, so the body read as a pipe. Now on each beat a swell starts
//! behind the head and runs down the body to the tail, the joints growing
//! across the path and back, so the whole hold reads as one living thing.
//!
//! Only the joints' width changes: the path, its thin line, the end node,
//! each joint's place, length and shade stay put, so the course the player
//! will trace never moves. A held beam keeps still (its ticks flash it), and
//! Reduce Motion leaves it out. Drawing only: nothing is judged differently.

/// A joint at the crest grows this much across the path.
pub(super) const SWELL: f32 = 0.22;
/// Beats the crest takes from the head to the tail.
const RUN_BEATS: f64 = 0.5;
/// How sharp the crest is along the body: a joint is wide for about
/// 1/SHARP of a beat.
const SHARP: f64 = 6.0;

/// Width factor of the joint at `u` along the hold (0 head, 1 tail) on
/// musical `beat`; `None` (Reduce Motion) holds it at 1.
pub(super) fn swell(beat: Option<f64>, u: f32) -> f32 {
    let Some(b) = beat else { return 1.0 };
    // Beats since the crest passed this joint, 0..1.
    let x = (b - RUN_BEATS * f64::from(u.clamp(0.0, 1.0))).rem_euclid(1.0);
    // Starts at full on the crest and is all but gone well before the next.
    1.0 + SWELL * (-SHARP * x).exp() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduce_motion_holds_every_joint_at_its_width() {
        for k in 0..=20 {
            assert_eq!(swell(None, k as f32 / 20.0), 1.0);
        }
    }

    #[test]
    fn the_crest_leaves_the_head_on_the_beat_and_reaches_the_tail_later() {
        for beat in [3.0, 17.0, 120.0] {
            assert!((swell(Some(beat), 0.0) - (1.0 + SWELL)).abs() < 1e-5, "head swells on the beat");
            assert!(swell(Some(beat), 1.0) < 1.0 + SWELL * 0.06, "tail still thin on the beat");
            let at_tail = beat + RUN_BEATS;
            assert!((swell(Some(at_tail), 1.0) - (1.0 + SWELL)).abs() < 1e-5, "crest reaches the tail");
            // In between, the widest joint moves steadily down the body.
            let mut last = 0.0;
            for s in 1..10 {
                let b = beat + RUN_BEATS * f64::from(s) / 10.0;
                let widest = (0..=100).map(|k| k as f32 / 100.0).max_by(|a, c| swell(Some(b), *a).total_cmp(&swell(Some(b), *c))).unwrap();
                assert!(widest > last, "crest runs head to tail: {widest} after {last}");
                last = widest;
            }
        }
    }

    #[test]
    fn a_joint_never_grows_past_the_crest_and_settles_before_the_next_beat() {
        for i in 0..400 {
            let b = 8.0 + f64::from(i) / 100.0;
            for k in 0..=12 {
                let w = swell(Some(b), k as f32 / 12.0);
                assert!((1.0..=1.0 + SWELL + 1e-6).contains(&w), "{w} at beat {b}");
            }
        }
        // Just before the crest comes round again the joint is back to rest,
        // so the restart on the beat is the only step.
        assert!(swell(Some(8.0 - 1e-6), 0.0) < 1.0 + SWELL * 0.01);
    }

    #[test]
    fn neighbouring_joints_differ_so_the_wave_is_seen_along_the_body() {
        let b = 5.0 + RUN_BEATS * 0.5;
        let mid = swell(Some(b), 0.5);
        assert!(mid > swell(Some(b), 0.25) + 0.05 && mid > 1.0 + SWELL * 0.9);
    }
}
