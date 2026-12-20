//! A shot creature's neighbours flinch (GAME_DESIGN §8). Before, the
//! creatures still waiting in the field took no notice when one beside them
//! was broken. Now each one seen near a hit (by its angle from the head,
//! so ones still far back in their approach count too) leans its top away
//! from it and trembles, gone within [`STARTLE_SECS`]. A mine going off
//! reaches further. Only its turn changes: it never leaves its judged point,
//! keeps its size, and its glow (bright = shoot) and the beat its limbs keep
//! (some are timing cues) are left alone, and it straightens as its own beat
//! comes: the second half of a twin does not flinch from the first just as it
//! is to be shot. Drawing only: the judge and the
//! score do not change, and Reduce Motion leaves it out.

use super::*;

/// How long a flinch lasts.
pub(super) const STARTLE_SECS: f32 = 0.3;
/// Hits remembered at once: both hands, twice over.
pub(super) const MAX_STARTLES: usize = 8;
/// Creatures seen this far from a hit (rad from the head) flinch, the
/// nearest most: about two cells of the field.
pub(super) const REACH: f32 = 0.3;
/// A mine's blast reaches further.
pub(super) const MINE_REACH: f32 = 0.55;
/// The top leans away from the hit this far at full strength (rad).
const LEAN: f32 = 0.38;
/// It trembles this far either way at full strength (rad), this often (Hz).
const TREMBLE: f32 = 0.1;
const TREMBLE_HZ: f64 = 14.0;
/// Full strength this soon after the hit.
const ATTACK: f32 = 0.04;
/// It straightens over the last this many seconds before its beat.
const STRAIGHTEN_SECS: f32 = 0.3;

/// A hit at display time `t0` that the creatures around it flinch from.
#[derive(Clone, Copy, Debug)]
pub(super) struct Startle {
    pos: [f32; 3],
    reach: f32,
    t0: f64,
}

impl Startle {
    pub(super) fn live(&self, t: f64) -> bool {
        (0.0..f64::from(STARTLE_SECS)).contains(&(t - self.t0))
    }

    /// Strength 0..1 of the flinch at display time `t`.
    fn envelope(&self, t: f64) -> f32 {
        let age = (t - self.t0) as f32;
        if !(0.0..STARTLE_SECS).contains(&age) {
            return 0.0;
        }
        let fade = 1.0 - age / STARTLE_SECS;
        (age / ATTACK).min(1.0) * fade * fade
    }
}

/// `st` as it stands at display time `t`, `to_hit` seconds before its beat,
/// flinching from the hits in `startles` as seen from `head`. Unchanged when nothing is near or it
/// holds still.
pub(super) fn flinch(startles: &[Startle], st: Stance, head: [f32; 3], to_hit: f32, t: f64) -> Stance {
    let left = posture::left(to_hit, STRAIGHTEN_SECS);
    if st.beat.is_none() || left <= 0.0 {
        return st;
    }
    let right = math::quat_rotate(st.face, [1.0, 0.0, 0.0]);
    let seen = math::normalize([0, 1, 2].map(|k| st.pos[k] - head[k]));
    let (mut lean, mut most) = (0.0f32, 0.0f32);
    for s in startles {
        let hit = math::normalize([0, 1, 2].map(|k| s.pos[k] - head[k]));
        // Seen from the head: the angle between them, and which way it lies.
        let off = [0, 1, 2].map(|k| hit[k] - seen[k]);
        let d = off.iter().map(|v| v * v).sum::<f32>().sqrt();
        let angle = 2.0 * (0.5 * d).min(1.0).asin();
        let w = (1.0 - angle / s.reach).max(0.0) * s.envelope(t);
        if w <= 0.0 {
            continue;
        }
        most = most.max(w);
        // A roll about its own +Z tips its top towards -X: lean towards
        // the far side from the hit. Struck dead centre, it only trembles.
        if d > 1e-3 {
            lean += w * dot3(off, right) / d;
        }
    }
    if most <= 0.0 {
        return st;
    }
    let age = startles.iter().filter(|s| s.live(t)).map(|s| t - s.t0).fold(f64::MAX, f64::min);
    let tremble = TREMBLE * most * (std::f64::consts::TAU * TREMBLE_HZ * age).sin() as f32;
    let lean = left * (LEAN * lean.clamp(-1.0, 1.0) + tremble);
    Stance { face: math::quat_mul(st.face, math::quat_axis_angle([0.0, 0.0, 1.0], lean)), ..st }
}

impl Play {
    /// The creatures seen around a hit at `pos` flinch from it.
    pub(super) fn startle(&mut self, pos: [f32; 3], reach: f32, t: f64) {
        if self.view.reduce_motion {
            return;
        }
        if self.startles.len() >= MAX_STARTLES {
            self.startles.remove(0);
        }
        self.startles.push(Startle { pos, reach, t0: t });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::BASE_MESHES;

    const RATE: u32 = 48_000;
    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

    fn stance() -> Stance {
        Stance { pos: [0.0, 1.6, -6.0], face: QUAT_ID, size: 0.3, body: [1.0; 3], trim: [0.5; 3], glow: 0.5, beat: Some(2.0), id: 1 }
    }

    fn top(st: &Stance) -> [f32; 3] {
        let u = math::quat_rotate(st.face, [0.0, st.size, 0.0]);
        [0, 1, 2].map(|k| st.pos[k] + u[k])
    }

    fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
        (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
    }

    #[test]
    fn a_creature_leans_away_from_a_hit_on_either_side_and_never_moves() {
        let st = stance();
        for dx in [-0.7f32, 0.7] {
            let hit = [st.pos[0] + dx, st.pos[1], st.pos[2]];
            let s = [Startle { pos: hit, reach: REACH, t0: 1.0 }];
            let f = flinch(&s, st, HEAD, 1.0, 1.0 + f64::from(ATTACK));
            assert_eq!(f.pos, st.pos, "stays on its judged point");
            assert_eq!(f.glow, st.glow, "its glow tells the timing alone");
            assert!(dx.signum() * (top(&f)[0] - top(&st)[0]) < -0.02, "{dx}: its top leans away");
            assert_eq!((f.size, f.beat, f.body), (st.size, st.beat, st.body), "only its turn changes");
        }
        // Struck dead centre (armour), it trembles on the spot.
        let s = [Startle { pos: st.pos, reach: REACH, t0: 1.0 }];
        let rolls: Vec<f32> = (1..20).map(|k| math::quat_rotate(flinch(&s, st, HEAD, 1.0, 1.0 + f64::from(k) * 0.01).face, [0.0, 1.0, 0.0])[0]).collect();
        assert!(rolls.iter().any(|&x| x > 0.005) && rolls.iter().any(|&x| x < -0.005), "both ways: {rolls:?}");
    }

    #[test]
    fn the_flinch_fades_with_distance_and_time_and_holding_still_ignores_it() {
        let st = stance();
        let at = |dx: f32| [Startle { pos: [st.pos[0] + dx, st.pos[1], st.pos[2]], reach: REACH, t0: 1.0 }];
        // How far its top has leant away (m), one whole tremble in.
        let lean = |dx: f32, t: f64| -top(&flinch(&at(dx), st, HEAD, 1.0, t))[0];
        let t = 1.0 + 1.0 / TREMBLE_HZ;
        assert!(lean(0.3, t) > lean(1.0, t) && lean(1.0, t) > 0.0, "nearer flinches more");
        assert_eq!(flinch(&at(6.0 * (REACH + 0.01).tan()), st, HEAD, 1.0, t).face, st.face, "out of reach");
        assert!(lean(0.3, t) > lean(0.3, 1.2), "fades");
        assert_eq!(flinch(&at(0.3), st, HEAD, 1.0, 1.0 + f64::from(STARTLE_SECS)).face, st.face, "over");
        // Reduce Motion stands still.
        let calm = Stance { beat: None, ..st };
        assert_eq!(flinch(&at(0.3), calm, HEAD, 1.0, 1.05).face, calm.face);
        assert!(STARTLE_SECS <= crate::debris::MAX_SECS);
    }

    fn chart(notes: &str) -> Play {
        let src = format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\n{notes}");
        Play::new(&Chart::parse(&src).unwrap(), RATE, HEAD)
    }

    /// Shoot target 0 dead on its beat from the head.
    fn shoot(p: &mut Play, t: f64) {
        let tg = p.judge.targets()[0];
        let at = a(p.judge.position(&tg, tg.frame));
        let mut cues = Vec::new();
        let aim = [at[0] - HEAD[0], at[1] - HEAD[1], at[2] - HEAD[2]];
        p.shoot(tg.frame, Hand::Left, HandPose { pos: HEAD, rot: math::quat_look(aim), valid: true }, t, &mut cues);
        p.update(tg.frame, t, &mut cues);
    }

    #[test]
    fn a_burst_of_hits_keeps_the_newest_and_never_grows_the_list() {
        let mut p = chart("tap 960 1 any c2\n");
        for i in 0..20 {
            p.startle([i as f32, 1.0, -6.0], REACH, f64::from(i) * 0.01);
        }
        assert_eq!((p.startles.len(), p.startles.capacity()), (MAX_STARTLES, MAX_STARTLES));
        assert_eq!(p.startles.last().unwrap().pos[0], 19.0);
    }

    fn bodies(scene: &Scene) -> Vec<Instance> {
        scene.lists[BASE_MESHES..BASE_MESHES + enemies::SPECIES].iter().flatten().copied().collect()
    }

    /// The waiting creature drawn at `t`, with and without the flinch.
    fn waiting(p: &mut Play, t: f64) -> (Instance, Instance) {
        let frame = p.judge.targets()[0].frame;
        let beat = p.tempo.beat_at_seconds(frame as f64 / f64::from(RATE));
        let mut s = Scene::default();
        p.build_scene(frame, t, beat, &[HandPose::default(); 2], &mut s);
        let kept = std::mem::take(&mut p.startles);
        let mut calm = Scene::default();
        p.build_scene(frame, t, beat, &[HandPose::default(); 2], &mut calm);
        p.startles = kept;
        let (b, c) = (bodies(&s), bodies(&calm));
        assert_eq!((b.len(), c.len()), (1, 1), "only the waiting one has a body");
        (b[0], c[0])
    }

    #[test]
    fn a_shot_creatures_neighbour_flinches_away_on_its_point_and_a_mine_reaches_further() {
        // Two cells apart, only a mine's blast reaches.
        for (first, cell, reached) in [("tap 960 1 any c2", "d2", true), ("tap 960 1 any d2", "c2", true), ("mine 960 1 - c2", "e2", true), ("tap 960 1 any c2", "e2", false)] {
            let mut p = chart(&format!("{first}\ntap 1440 2 any {cell}\n"));
            let hit = a(p.judge.position(&p.judge.targets()[0], p.judge.targets()[0].frame));
            let t = 2.0;
            shoot(&mut p, t);
            assert_eq!(p.startles.len(), 1, "{first}");
            let (flinched, still) = waiting(&mut p, t + 1.0 / TREMBLE_HZ);
            assert_eq!(flinched.pos, still.pos, "{cell}: on its point");
            assert_eq!(flinched.color, still.color, "{cell}: same glow");
            let up = |i: &Instance| {
                let u = math::quat_rotate(i.rot, [0.0, 1.0, 0.0]);
                [i.pos[0] + u[0], i.pos[1] + u[1], i.pos[2] + u[2]]
            };
            // As the player sees it: the waiting one is still far behind the hit.
            let across = |i: &Instance| [up(i)[0], up(i)[1], 0.0];
            let across_hit = [hit[0], hit[1], 0.0];
            if reached {
                assert!(dist(across(&flinched), across_hit) > dist(across(&still), across_hit) + 0.02, "{first} / {cell}: leans away");
            } else {
                assert_eq!(flinched.rot, still.rot, "{first} / {cell}: out of reach");
            }
            // Over, it stands as before.
            let (after, still) = waiting(&mut p, t + f64::from(STARTLE_SECS) + 0.01);
            assert_eq!(after.rot, still.rot);
            p.update(p.judge.targets()[0].frame, t + 1.0, &mut Vec::new());
            assert!(p.startles.is_empty(), "cleared");
        }
    }

    #[test]
    fn reduce_motion_startles_nothing_and_the_newest_hits_are_kept() {
        let mut calm = chart("tap 960 1 any c2\ntap 1200 2 any d2\n");
        calm.view.reduce_motion = true;
        shoot(&mut calm, 1.0);
        assert!(calm.startles.is_empty());

        let mut p = chart("tap 960 1 any c2\n");
        for k in 0..MAX_STARTLES + 3 {
            p.startle([k as f32, 0.0, 0.0], REACH, 1.0);
        }
        assert_eq!(p.startles.len(), MAX_STARTLES);
        assert_eq!(p.startles[0].pos[0], 3.0, "the oldest go first");
        assert!(p.startles.capacity() == MAX_STARTLES, "no growth");
    }
}
