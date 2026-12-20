//! The two halves of a waiting Twin lean towards each other on the beat
//! (GAME_DESIGN §2, Twin: "two creatures joined by a chain"). Before, the
//! chain between them lit up while each half stood on its own, so the pair
//! read as two targets with a bar between. Now on each beat both tug their
//! tops towards each other along the chain and ease back, so the pair reads
//! as one creature that is shot as one. They straighten as their beat
//! comes, so on the beat they stand as they always did and a broken half's
//! limbs leave from where they were drawn (`torn.rs`). Only the turn
//! changes: neither leaves its judged point, the chain keeps its ends, and
//! a half whose partner is gone stands alone. Drawing only, worked out each
//! frame, nothing stored; Reduce Motion leaves it out.

use super::*;

/// The top leans this far towards the partner at the height of a tug (rad).
pub(super) const LEAN: f32 = 0.22;
/// Beats the tug takes to reach its height after the beat, then it eases
/// back at [`EASE`] per beat.
const RISE_BEATS: f64 = 0.08;
const EASE: f64 = 5.0;
/// It straightens over the last this many seconds before its beat.
const STRAIGHTEN_SECS: f32 = 0.35;

/// Height 0..1 of the tug `beat` beats into the song.
pub(super) fn tug(beat: f64) -> f32 {
    let x = beat.rem_euclid(1.0);
    let rise = (x / RISE_BEATS).min(1.0);
    let rise = rise * rise * (3.0 - 2.0 * rise);
    (rise * (-EASE * (x - RISE_BEATS).max(0.0)).exp()) as f32
}

/// `st`, `to_hit` seconds before its beat, leaning towards its partner
/// standing at `partner`. Unchanged when it holds still, the partner is
/// straight above or below it, or its beat is here.
pub(super) fn lean(st: Stance, partner: [f32; 3], to_hit: f32) -> Stance {
    let Some(beat) = st.beat else { return st };
    let late = (to_hit / STRAIGHTEN_SECS).clamp(0.0, 1.0);
    let w = tug(beat) * late * late;
    if w <= 0.0 {
        return st;
    }
    // Where the partner is, across the creature's own face: only the part
    // to its side can be leant towards.
    let d = math::quat_rotate(math::quat_conj(st.face), [0, 1, 2].map(|k| partner[k] - st.pos[k]));
    let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
    if len <= 1e-4 {
        return st;
    }
    // About +Z a positive turn takes the top to -X.
    let roll = math::quat_axis_angle([0.0, 0.0, 1.0], -LEAN * w * d[0] / len);
    Stance { face: math::quat_mul(st.face, roll), ..st }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stance(x: f32, beat: Option<f64>) -> Stance {
        Stance { pos: [x, 1.6, -6.0], face: QUAT_ID, size: 0.3, body: [1.0; 3], trim: [0.5; 3], glow: 0.5, beat, id: 3 }
    }

    fn top(st: &Stance) -> [f32; 3] {
        let u = math::quat_rotate(st.face, [0.0, st.size, 0.0]);
        [0, 1, 2].map(|k| st.pos[k] + u[k])
    }

    /// The height of a tug.
    const PEAK: f64 = 12.0 + RISE_BEATS;

    #[test]
    fn both_halves_lean_their_tops_towards_each_other_on_their_points() {
        let (l, r) = (stance(-0.6, Some(PEAK)), stance(0.6, Some(PEAK)));
        let (ll, rl) = (lean(l, r.pos, 1.0), lean(r, l.pos, 1.0));
        for (was, now) in [(l, ll), (r, rl)] {
            assert_eq!((now.pos, now.size, now.glow, now.beat, now.body), (was.pos, was.size, was.glow, was.beat, was.body), "only its turn changes");
        }
        assert!(top(&ll)[0] > top(&l)[0] + 0.05, "the left half leans right: {:?}", top(&ll));
        assert!(top(&rl)[0] < top(&r)[0] - 0.05, "the right half leans left: {:?}", top(&rl));
        // As far as each other, mirrored.
        assert!((top(&ll)[0] - l.pos[0] + top(&rl)[0] - r.pos[0]).abs() < 1e-5);
        assert!((top(&ll)[0] - l.pos[0] - LEAN.sin() * l.size).abs() < 1e-3, "full lean at the height");
    }

    #[test]
    fn the_tug_comes_on_the_beat_and_eases_back_before_the_next() {
        assert_eq!(tug(7.0), 0.0, "starts on the beat");
        assert!((tug(PEAK) - 1.0).abs() < 1e-5);
        let mut last = 1.0;
        for k in 1..=20 {
            let now = tug(PEAK + f64::from(k) * (1.0 - RISE_BEATS) / 20.0);
            assert!(now < last, "eases back steadily");
            last = now;
        }
        assert!(tug(8.0 - 1e-6) < 0.02, "all but gone before the next beat");
        for i in 0..200 {
            assert!((0.0..=1.0).contains(&tug(f64::from(i) / 50.0)));
        }
    }

    #[test]
    fn it_straightens_for_its_beat_and_holds_still_in_reduce_motion() {
        let (l, r) = (stance(-0.6, Some(PEAK)), stance(0.6, Some(PEAK)));
        let leant = |to_hit: f32| top(&lean(l, r.pos, to_hit))[0] - top(&l)[0];
        assert_eq!(lean(l, r.pos, 0.0).face, l.face, "straight on its beat");
        assert_eq!(lean(l, r.pos, -0.05).face, l.face, "and in its window after");
        assert!(leant(0.1) < leant(0.3) && leant(0.3) < leant(1.0));
        let calm = stance(-0.6, None);
        assert_eq!(lean(calm, r.pos, 1.0).face, calm.face);
    }

    #[test]
    fn a_pair_one_above_the_other_keeps_upright() {
        let low = stance(0.0, Some(PEAK));
        let high = [0.0, 2.4, -6.0];
        assert_eq!(lean(low, high, 1.0).face, low.face);
        assert_eq!(lean(low, low.pos, 1.0).face, low.face);
    }

    #[test]
    fn it_leans_across_its_own_face_wherever_it_stands() {
        // Turned to face a head off to its side, it still leans towards the partner.
        let face = math::quat_look([0.8, 0.0, 1.0]);
        let st = Stance { face, ..stance(-0.6, Some(PEAK)) };
        let partner = [0.6, 1.6, -6.0];
        let leant = lean(st, partner, 1.0);
        let towards = math::normalize([0, 1, 2].map(|k| partner[k] - st.pos[k]));
        let moved = [0, 1, 2].map(|k| top(&leant)[k] - top(&st)[k]);
        assert!(dot3(moved, towards) > 0.03, "{moved:?}");
    }
}
