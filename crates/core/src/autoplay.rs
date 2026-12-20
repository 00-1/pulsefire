//! Autoplay (GAME_DESIGN §10 debug modes): a flawless run of a chart built
//! as a [`Replay`], so the host shows it through the replay watch path
//! (ghost blasters, no records). Every note is shot on its frame at its
//! lock point, mines are left alone, holds are tracked exactly and released
//! just after their end.
//!
//! Hands: coloured notes take their own hand; pulse notes the hand on their
//! side of the head, or the other one when that hand is holding; a pulse
//! hold goes to the hand no coloured note needs before its release. The pose
//! track (display only) swings each blaster from one shot to the next so
//! the ghosts look like a player rather than teleporting between targets.

use crate::chart::{Chart, Hand, NoteKind};
use crate::geom::{Ray, Vec3};
use crate::judge::{Arena, Input, InputKind, Judge, Role};
use crate::replay::{HandSample, PoseSample, Replay};

/// Aim samples per second while holding (a 90 Hz input sync).
const AIM_HZ: i64 = 90;
/// Pose samples per second (the live recorder's 20 ms).
const POSE_HZ: i64 = 50;
/// Hold release this long after the hold's end, ms.
const RELEASE_MS: i64 = 20;

/// Blaster position for `hand` relative to the head (the harness bots' hands).
fn hand_offset(hand: Hand) -> Vec3 {
    Vec3 { x: if hand == Hand::Left { -0.2 } else { 0.2 }, y: -0.3, z: -0.3 }
}

/// A flawless replay of `chart` judged in `arena` (its seat, speed, lean,
/// assist and rules). No-Fail is set; the result plays back to the chart's
/// maximum score.
pub fn replay(chart: &Chart, rate: u32, arena: Arena) -> Replay {
    let judge = Judge::new(chart, rate, arena);
    let inputs = inputs(&judge);
    let mut r = Replay::new(chart, rate, &arena, true);
    r.poses = poses(&judge, &inputs);
    r.record(&inputs);
    r
}

/// The flawless run's inputs, sorted by (frame, hand, kind).
pub fn inputs(judge: &Judge) -> Vec<Input> {
    let rate = i64::from(judge.rate());
    let head = judge.arena.head;
    let mut out = Vec::new();
    // Last occupied frame, including a press or hold release.
    let mut busy = [i64::MIN; 2];
    // Reserve fixed hands first within a chord, even if a Pulse comes
    // first in the file. A trigger can produce only one edge per frame.
    let ordered = judge.targets().chunk_by(|a, b| a.frame == b.frame).flat_map(|chord| {
        chord.iter().filter(|t| t.kind != NoteKind::Any).chain(chord.iter().filter(|t| t.kind == NoteKind::Any))
    });
    for t in ordered {
        if t.kind == NoteKind::Mine {
            continue;
        }
        let at = judge.position(t, t.frame);
        let free = |h: Hand| busy[h as usize] < t.frame;
        let hand = match t.kind {
            NoteKind::Left => Hand::Left,
            NoteKind::Right => Hand::Right,
            _ => {
                let side = if at.x < head.x { Hand::Left } else { Hand::Right };
                let other = if side == Hand::Left { Hand::Right } else { Hand::Left };
                // A pulse hold keeps its hand until the release: leave free
                // the hand a coloured note needs before then.
                let until = match t.role {
                    Role::HoldHead { hold } => judge.holds()[hold].end + RELEASE_MS * rate / 1000,
                    _ => t.frame,
                };
                let later = judge.targets().partition_point(|u| u.frame <= t.frame);
                let during = &judge.targets()[later..judge.targets().partition_point(|u| u.frame <= until)];
                let clear = |h: Hand| free(h) && !during.iter().any(|u| u.kind == if h == Hand::Left { NoteKind::Left } else { NoteKind::Right });
                [side, other].into_iter().find(|&h| clear(h)).or([side, other].into_iter().find(|&h| free(h))).unwrap_or(side)
            }
        };
        if !free(hand) {
            continue; // unplayable for two hands: `authored::check` refuses such a chart
        }
        busy[hand as usize] = t.frame;
        let origin = head + hand_offset(hand);
        out.push(Input { frame: t.frame, hand, kind: InputKind::Press, ray: Ray { origin, dir: at - origin } });
        if let Role::HoldHead { hold } = t.role {
            let h = &judge.holds()[hold];
            let step = (rate / AIM_HZ).max(1);
            let mut f = t.frame + step;
            while f < h.end {
                out.push(Input { frame: f, hand, kind: InputKind::Aim, ray: Ray { origin, dir: judge.hold_cursor(h, f) - origin } });
                f += step;
            }
            let release = h.end + RELEASE_MS * rate / 1000;
            out.push(Input { frame: release, hand, kind: InputKind::Release, ray: Ray { origin, dir: judge.hold_cursor(h, h.end) - origin } });
            busy[hand as usize] = release;
        }
    }
    out.sort_by_key(|s| (s.frame, s.hand, s.kind));
    out
}

/// Rotation (x, y, z, w) turning -Z (a blaster's forward) onto `dir`.
fn look(dir: Vec3) -> [f32; 4] {
    let d = dir.norm();
    let dot = -d.z;
    if dot < -0.9999 {
        return [0.0, 1.0, 0.0, 0.0];
    }
    // cross((0, 0, -1), d)
    let q = [d.y, -d.x, 0.0, 1.0 + dot];
    let l = q.iter().map(|c| c * c).sum::<f32>().sqrt();
    q.map(|c| c / l)
}

/// Display-only pose track: each hand's aim eases from one input's ray to
/// its next (smoothstep), so it arrives on the target as it fires.
fn poses(judge: &Judge, inputs: &[Input]) -> Vec<PoseSample> {
    let rate = i64::from(judge.rate());
    let head = judge.arena.head;
    let rest = Vec3 { x: 0.0, y: -0.25, z: -1.0 };
    let per_hand: [Vec<(i64, Vec3)>; 2] = [Hand::Left, Hand::Right].map(|h| inputs.iter().filter(|i| i.hand == h).map(|i| (i.frame, i.ray.dir)).collect());
    let first = inputs.first().map_or(0, |i| i.frame) - rate;
    let last = judge.last_frame() + rate;
    let step = (rate / POSE_HZ).max(1);
    let mut out = Vec::with_capacity(((last - first) / step + 1).max(0) as usize);
    let mut f = first;
    while f <= last {
        let hands = [Hand::Left, Hand::Right].map(|h| {
            let track = &per_hand[h as usize];
            let n = track.partition_point(|&(g, _)| g <= f);
            let dir = match (n.checked_sub(1).map(|i| track[i]), track.get(n)) {
                (Some((a, da)), Some(&(b, db))) => {
                    let u = (f - a) as f32 / (b - a).max(1) as f32;
                    let s = u * u * (3.0 - 2.0 * u);
                    da.norm() + (db.norm() - da.norm()) * s
                }
                (Some((_, d)), None) => d,
                (None, Some(&(b, db))) => {
                    // Before its first shot the hand rises from rest over a second.
                    let u = (1.0 - (b - f) as f32 / rate as f32).clamp(0.0, 1.0);
                    rest.norm() + (db.norm() - rest.norm()) * u
                }
                (None, None) => rest,
            };
            Some(HandSample { pos: head + hand_offset(h), rot: look(dir) }.quantised())
        });
        out.push(PoseSample { frame: f, hands, head: None });
        f += step;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Difficulty, Note, Shape, MAX_PATH};
    use crate::score::max_score_for;
    use crate::tempo::TempoMap;

    fn chart(d: Difficulty) -> Chart {
        let mut notes: Vec<Note> = (0..16u32).map(|i| Note::tap(i + 1, 480 * u64::from(i + 2), [NoteKind::Any, NoteKind::Left, NoteKind::Right, NoteKind::Any][i as usize % 4], (i % 7) as u8, 2.0)).collect();
        notes.push(Note::tap(40, 480 * 9 + 240, NoteKind::Mine, 3, 2.0));
        // A moving pulse hold, then a twin and a burst while it is held.
        let mut path = [(0.0, 0.0); MAX_PATH];
        path[0] = (5.0, 2.0);
        path[1] = (6.0, 3.0);
        notes.push(Note { shape: Shape::Hold { dur: 1920, path, len: 2 }, ..Note::tap(41, 480 * 20, NoteKind::Any, 5, 2.0) });
        notes.push(Note { shape: Shape::Twin { col2: 4, row2: 1.0 }, ..Note::tap(42, 480 * 26, NoteKind::Any, 1, 2.0) });
        notes.push(Note { shape: Shape::Burst { n: 3, step: 120, dir: (1.0, 0.0) }, ..Note::tap(43, 480 * 28, NoteKind::Any, 2, 2.0) });
        notes.sort_by_key(|n| n.tick);
        Chart { song: "t".into(), title: "t".into(), difficulty: d, seed: 1, tempo: TempoMap::constant(120_000), lead: None, windows_ms: None, radius: None, notes, obstacles: Vec::new() }
    }

    #[test]
    fn autoplay_is_flawless_and_skips_mines() {
        for d in Difficulty::ALL {
            for arena in [Arena::default(), Arena { seated: true, speed_pct: 130, lean: Some(Hand::Left), ..Arena::default() }] {
                let c = chart(d);
                let r = replay(&c, 48_000, arena);
                let (score, out) = r.play_back(&c).expect("same chart");
                assert!(score.perfect_run(), "{d:?} {score:?}");
                assert_eq!(score.stray, 0);
                assert_eq!(score.score, max_score_for(&Judge::new(&c, 48_000, arena), d), "{d:?}");
                assert!(out.iter().all(|o| o.judgement != crate::judge::Judgement::Miss));
                // Every hand present in every pose sample, frames ascending.
                assert!(r.poses.windows(2).all(|w| w[0].frame < w[1].frame));
                assert!(r.poses.iter().all(|p| p.hands.iter().all(Option::is_some)));
                // Encoding renormalises each already rounded quaternion, which
                // can move a component by one quantisation step.
                let loaded = Replay::from_bytes(&r.to_bytes()).expect("decodes");
                let mut expected = r;
                for pose in &mut expected.poses {
                    pose.hands = pose.hands.map(|h| h.map(HandSample::quantised));
                }
                assert_eq!(loaded, expected);
            }
        }
    }

    #[test]
    fn look_turns_forward_onto_the_direction() {
        for d in [Vec3 { x: 0.0, y: 0.0, z: -1.0 }, Vec3 { x: 1.0, y: 0.2, z: -0.5 }, Vec3 { x: -0.3, y: -0.8, z: 0.1 }] {
            let q = look(d);
            // Rotate (0, 0, -1) by q.
            let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
            let v = Vec3 { x: -(2.0 * (x * z + w * y)), y: -(2.0 * (y * z - w * x)), z: -(1.0 - 2.0 * (x * x + y * y)) };
            let n = d.norm();
            assert!((v - n).len() < 1e-4, "{d:?} -> {v:?}");
        }
    }
}
