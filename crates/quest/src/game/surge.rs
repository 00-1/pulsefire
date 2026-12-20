//! A waiting burst surges along its line on the beat (GAME_DESIGN §2,
//! Burst: "a creature trailing a line of mites"). Before, the head and its
//! mites each bobbed on their own, so the line read as loose dots and only
//! the pips' order told which way the sweep runs. Now on each beat a surge
//! leaves the head and runs down the line to the tail: each creature in
//! turn tips its top and turns its face along the line, towards the one
//! after it, then eases back. The ripple and the lean both point the way
//! the sweep goes. Each straightens as its own beat comes, so on its beat
//! it stands as it always did and a broken one's limbs leave from where
//! they were drawn (`torn.rs`). Only the turn changes: no creature leaves
//! its judged point, and size, glow and beat stay. Drawing only, worked out
//! each frame from the targets, nothing stored; Reduce Motion leaves it out.

use super::*;

/// At the height of the surge the top tips this far along the line, and
/// the face turns this far up or down it (rad).
pub(super) const SURGE: f32 = 0.3;
/// Beats the surge takes to go from one creature in the line to the next.
const RIPPLE_BEATS: f64 = 0.12;
/// It straightens over the last this many seconds before its beat.
const STRAIGHTEN_SECS: f32 = 0.3;
/// How far apart in the target list a burst's neighbours may be: other
/// notes on the same ticks can sit between them.
const SCAN: usize = 12;

/// `st`, creature `sub` in its burst's line (0 the head) and `to_hit`
/// seconds before its beat, surging along `along`, the way the line runs
/// from it. Unchanged when it holds still or its beat is here.
pub(super) fn surge(st: Stance, along: [f32; 3], sub: u8, to_hit: f32) -> Stance {
    let Some(beat) = st.beat else { return st };
    let late = (to_hit / STRAIGHTEN_SECS).clamp(0.0, 1.0);
    let w = twin_lean::tug(beat - f64::from(sub) * RIPPLE_BEATS) * late * late;
    if w <= 0.0 {
        return st;
    }
    // The line across the creature's own face: across, it tips its top
    // that way; up or down, it looks that way (its face is +Z).
    let d = math::quat_rotate(math::quat_conj(st.face), along);
    let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
    if len <= 1e-4 {
        return st;
    }
    // About +Z a positive turn takes the top to -X; about +X a negative
    // turn takes the face to +Y.
    let roll = math::quat_axis_angle([0.0, 0.0, 1.0], -SURGE * w * d[0] / len);
    let nod = math::quat_axis_angle([1.0, 0.0, 0.0], -SURGE * w * d[1] / len);
    Stance { face: math::quat_mul(st.face, math::quat_mul(roll, nod)), ..st }
}

impl Play {
    /// The way burst target `i`'s line runs from it at `frame`: towards
    /// the next creature in it while that one is in view, else on from the
    /// one before. None for any target that is not part of a burst.
    pub(super) fn burst_line(&self, i: usize, frame: i64) -> Option<[f32; 3]> {
        let all = self.judge.targets();
        let tg = &all[i];
        let link = |a: &Target, b: &Target| a.id == b.id && b.sub == a.sub + 1 && a.form == Form::Plain && b.form == Form::Plain && matches!(b.role, Role::Pip(_));
        let from = self.seen_at(tg, frame);
        let end = self.judge.visible_range(frame).end.min(i + 1 + SCAN);
        let next = all.get(i + 1..end).and_then(|s| s.iter().find(|n| link(tg, n)));
        let (a, b) = match next {
            Some(n) => (from, self.seen_at(n, frame)),
            None => {
                let prev = all[i.saturating_sub(SCAN)..i].iter().rev().find(|p| link(p, tg))?;
                (self.seen_at(prev, frame), from)
            }
        };
        Some([0, 1, 2].map(|k| b[k] - a[k]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn stance(beat: Option<f64>) -> Stance {
        Stance { pos: [0.0, 1.6, -6.0], face: QUAT_ID, size: 0.3, body: [1.0; 3], trim: [0.5; 3], glow: 0.5, beat, id: 3 }
    }

    fn top(st: &Stance) -> [f32; 3] {
        math::quat_rotate(st.face, [0.0, 1.0, 0.0])
    }

    fn nose(st: &Stance) -> [f32; 3] {
        math::quat_rotate(st.face, [0.0, 0.0, 1.0])
    }

    /// The height of the surge for creature `sub`.
    fn peak(sub: u8) -> f64 {
        12.0 + 0.08 + f64::from(sub) * RIPPLE_BEATS
    }

    #[test]
    fn across_it_tips_its_top_along_the_line_and_only_its_turn_changes() {
        let st = stance(Some(peak(0)));
        for (along, sign) in [([1.0, 0.0, 0.0], 1.0), ([-0.6, 0.0, 0.0], -1.0)] {
            let now = surge(st, along, 0, 1.0);
            assert_eq!((now.pos, now.size, now.glow, now.beat, now.body, now.id), (st.pos, st.size, st.glow, st.beat, st.body, st.id), "only its turn changes");
            assert!((top(&now)[0] - sign * SURGE.sin()).abs() < 1e-3, "full tip at the height: {:?}", top(&now));
            assert!(nose(&now)[1].abs() < 1e-4, "an across line does not nod");
        }
    }

    #[test]
    fn up_or_down_it_looks_along_the_line() {
        let st = stance(Some(peak(0)));
        let up = surge(st, [0.0, 0.5, 0.0], 0, 1.0);
        let down = surge(st, [0.0, -0.5, 0.0], 0, 1.0);
        assert!((nose(&up)[1] - SURGE.sin()).abs() < 1e-3, "looks up: {:?}", nose(&up));
        assert!((nose(&down)[1] + SURGE.sin()).abs() < 1e-3, "looks down: {:?}", nose(&down));
        assert!(top(&up)[0].abs() < 1e-4, "an upright line does not tip sideways");
        // A diagonal does both.
        let slant = surge(st, [0.4, 0.3, 0.0], 0, 1.0);
        assert!(top(&slant)[0] > 0.1 && nose(&slant)[1] > 0.1, "{:?} {:?}", top(&slant), nose(&slant));
        // Straight towards or away from the player there is no line to show.
        assert_eq!(surge(st, [0.0, 0.0, 1.0], 0, 1.0).face, st.face);
    }

    #[test]
    fn the_surge_runs_from_the_head_to_the_tail() {
        let along = [1.0, 0.0, 0.0];
        let tip = |sub: u8, beat: f64| top(&surge(stance(Some(beat)), along, sub, 1.0))[0];
        for sub in 0..4u8 {
            let at = peak(sub);
            assert!((tip(sub, at) - SURGE.sin()).abs() < 1e-3, "creature {sub} at its height");
            if sub > 0 {
                assert!(tip(sub, peak(sub - 1)) < 0.5 * tip(sub - 1, peak(sub - 1)), "creature {sub} comes after the one before");
                assert!(tip(sub - 1, at) < tip(sub, at), "the one before is easing back");
            }
        }
        assert_eq!(tip(0, 12.0), 0.0, "the head starts on the beat");
    }

    #[test]
    fn it_straightens_for_its_beat_and_holds_still_in_reduce_motion() {
        let st = stance(Some(peak(1)));
        let along = [1.0, 0.0, 0.0];
        assert_eq!(surge(st, along, 1, 0.0).face, st.face, "straight on its beat");
        assert_eq!(surge(st, along, 1, -0.05).face, st.face, "and in its window after");
        let tip = |to_hit: f32| top(&surge(st, along, 1, to_hit))[0];
        assert!(tip(0.05) < tip(0.2) && tip(0.2) < tip(1.0));
        let calm = stance(None);
        assert_eq!(surge(calm, along, 1, 1.0).face, calm.face);
    }

    const BURST: &str = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\nburst 960 1 any c2 n=2 step=240 dir=+1,0\ntap 960 2 L f3\ntwin 3840 3 - b2,f2\n";

    #[test]
    fn a_bursts_line_runs_from_its_head_to_its_tail_and_nothing_else_has_one() {
        let chart = Chart::parse(BURST).unwrap();
        let p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        let all = p.judge.targets();
        let frame = all[0].frame - p.judge.approach_frames() / 3;
        let find = |id: u32, sub: u8| all.iter().position(|t| t.id == id && t.sub == sub).unwrap();
        let (head, one, two) = (find(1, 0), find(1, 1), find(1, 2));
        let x = |i: usize| p.seen_at(&all[i], frame)[0];
        assert!(x(head) < x(one) && x(one) < x(two), "the line runs to the right");
        for i in [head, one, two] {
            let d = p.burst_line(i, frame).expect("each creature in the burst has a line");
            assert!(d[0] > 0.0, "and every creature's points along it: {i} {d:?}");
        }
        // The tail's runs on from the one before it.
        let d = p.burst_line(two, frame).unwrap();
        let back = [0, 1, 2].map(|k| p.seen_at(&all[two], frame)[k] - p.seen_at(&all[one], frame)[k]);
        assert_eq!(d, back);
        for i in [find(2, 0), find(3, 0), find(3, 1)] {
            assert_eq!(p.burst_line(i, frame), None, "a tap or a twin has no line: {i}");
        }
    }
}
