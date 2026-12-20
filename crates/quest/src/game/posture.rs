//! How a waiting creature turns from what goes on around it: it flinches
//! from a neighbour's hit (`startle.rs`), cowers from the gun that can break
//! it (`cower.rs`), leans towards its twin (`twin_lean.rs`) and surges along
//! its burst's line (`surge.rs`). Each is small alone, but they add up, so
//! together they are held to [`MOST`]. A new one belongs in [`Play::posture`].
//! They are all gone by its own beat, when the player shoots it and its
//! limbs leave from where they were drawn (`torn.rs`). Drawing only.

use super::*;

/// The most it turns from facing the player, all reasons together (rad).
pub(super) const MOST: f32 = 0.5;

/// What is left of a turn `to_hit` seconds before the creature's beat when
/// it straightens over the last `secs`: 1 before that, 0 from the beat on.
pub(super) fn left(to_hit: f32, secs: f32) -> f32 {
    let k = (to_hit / secs).clamp(0.0, 1.0);
    k * k
}

/// `face`, at most [`MOST`] away from `upright`, along the same turn.
fn held(upright: Quat, face: Quat) -> Quat {
    let turn = math::quat_mul(math::quat_conj(upright), face);
    // q and -q are the same turn: take the short way round.
    let turn = if turn[3] < 0.0 { turn.map(|x| -x) } else { turn };
    let axis = [turn[0], turn[1], turn[2]];
    let angle = 2.0 * dot3(axis, axis).sqrt().atan2(turn[3]);
    if angle <= MOST {
        return face;
    }
    math::quat_mul(upright, math::quat_axis_angle(axis, MOST))
}

impl Play {
    /// Target `i` standing as `st` at song frame `frame`, `to_hit` seconds
    /// before its beat at display time `t`, as it turns from its
    /// surroundings. `partner` is where the other half of a twin stands.
    /// Reduce Motion (no beat) holds it still.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn posture(&self, i: usize, frame: i64, st: Stance, hands: &[HandPose; 2], partner: Option<[f32; 3]>, to_hit: f32, t: f64) -> Stance {
        if st.beat.is_none() || to_hit <= 0.0 {
            return st;
        }
        let tg = &self.judge.targets()[i];
        let turned = startle::flinch(&self.startles, st, a(self.judge.arena.head), to_hit, t);
        let turned = cower::cower(turned, hands, cower::feared(tg.kind), to_hit, t);
        let turned = partner.map_or(turned, |q| twin_lean::lean(turned, q, to_hit));
        let turned = self.burst_line(i, frame).map_or(turned, |d| surge::surge(turned, d, tg.sub, to_hit));
        Stance { face: held(st.face, turned.face), ..turned }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::BASE_MESHES;

    const RATE: u32 = 48_000;
    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

    fn chart(notes: &str) -> Play {
        let src = format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\n{notes}");
        Play::new(&Chart::parse(&src).unwrap(), RATE, HEAD)
    }

    fn angle(x: Quat, y: Quat) -> f32 {
        let d = math::quat_mul(math::quat_conj(x), y);
        2.0 * dot3([d[0], d[1], d[2]], [d[0], d[1], d[2]]).sqrt().atan2(d[3].abs())
    }

    /// Both guns aimed at `at`.
    fn aimed(at: [f32; 3]) -> [HandPose; 2] {
        [-0.25f32, 0.25].map(|x| {
            let pos = [x, 1.3, -0.3];
            HandPose { pos, rot: math::quat_look([0, 1, 2].map(|k| at[k] - pos[k])), valid: true }
        })
    }

    fn stance(p: &Play, i: usize, frame: i64) -> Stance {
        let tg = p.judge.targets()[i];
        let pos = p.seen_at(&tg, frame);
        let beat = p.tempo.beat_at_seconds(frame as f64 / f64::from(RATE));
        Stance { pos, face: p.face_head(pos), size: 0.3, body: [1.0; 3], trim: [0.5; 3], glow: 0.5, beat: Some(beat), id: tg.id }
    }

    #[test]
    fn a_twins_second_half_stands_straight_when_the_first_is_shot_on_their_beat() {
        let mut p = chart("twin 1920 1 - c2,d2\n");
        let frame = p.judge.targets()[0].frame;
        let (st, other) = (stance(&p, 1, frame), stance(&p, 0, frame));
        p.startle(other.pos, startle::REACH, 2.0);
        // While the flinch from the first half is at its height.
        let turned = |to_hit: f32| angle(st.face, p.posture(1, frame, st, &aimed(st.pos), Some(other.pos), to_hit, 2.04).face);
        assert!(turned(1.0) > 0.1, "well before its beat it does flinch: {}", turned(1.0));
        assert!(turned(0.1) < turned(0.2) && turned(0.2) < turned(1.0), "it straightens as its beat comes");
        for to_hit in [0.0, -0.05] {
            assert_eq!(turned(to_hit), 0.0, "{to_hit}");
        }
    }

    #[test]
    fn every_reason_at_once_never_turns_it_past_the_limit() {
        let mut p = chart("tap 1920 1 any d2\n");
        let frame = p.judge.targets()[0].frame;
        let st = stance(&p, 0, frame);
        for (k, dx) in [0.2f32, 0.3, 0.4].into_iter().enumerate() {
            p.startle([st.pos[0] + dx, st.pos[1], st.pos[2]], startle::MINE_REACH, 2.0 + k as f64 * 0.02);
        }
        let mut most = 0.0f32;
        for k in 0..400 {
            let t = 2.0 + f64::from(k) * 0.001;
            let st = Stance { beat: Some(8.0 + f64::from(k) * 0.01), ..st };
            for dx in [-1.0f32, 1.0] {
                let partner = [st.pos[0] + dx, st.pos[1], st.pos[2]];
                let now = p.posture(0, frame, st, &aimed(st.pos), Some(partner), 1.0, t);
                assert_eq!((now.pos, now.size, now.glow, now.beat), (st.pos, st.size, st.glow, st.beat), "only its turn changes");
                most = most.max(angle(st.face, now.face));
            }
        }
        assert!(most <= MOST + 1e-3, "{most}");
        assert!(most > MOST - 0.02, "they do add up to the limit: {most}");
    }

    #[test]
    fn a_turn_within_the_limit_is_kept_and_a_longer_one_keeps_its_direction() {
        let up = math::quat_look([0.4, 0.1, -1.0]);
        let by = |x: f32| math::quat_mul(up, math::quat_axis_angle([0.2, 0.0, 1.0], x));
        assert_eq!(held(up, up), up);
        assert_eq!(held(up, by(0.3)), by(0.3));
        assert!(angle(held(up, by(0.9)), by(MOST)) < 1e-3);
        assert!(angle(held(up, by(-0.9).map(|x| -x)), by(-MOST)) < 1e-3, "either sign of the quaternion");
    }

    #[test]
    fn a_guards_weak_spot_and_owner_keep_their_places_as_it_cowers() {
        let p = chart("guard 1920 1 any d2 shield=L\n");
        let tg = p.judge.targets()[0];
        assert!(matches!(tg.form, Form::Guard { .. }));
        let frame = tg.frame - i64::from(RATE) / 2;
        let beat = p.tempo.beat_at_seconds(frame as f64 / f64::from(RATE));
        let at = p.seen_at(&tg, frame);
        let draw = |hands: &[HandPose; 2]| {
            let mut s = Scene::default();
            p.build_scene(frame, 1.0, beat, hands, &mut s);
            let bodies: Vec<Instance> = s.lists[BASE_MESHES..BASE_MESHES + enemies::SPECIES].iter().flatten().copied().collect();
            assert_eq!(bodies.len(), 1);
            // The weak spot: the one cube just in front of the judged point.
            let ahead = math::quat_rotate(p.face_head(at), [0.0, 0.0, 1.0]);
            let spots: Vec<[f32; 4]> = s.lists[MeshId::Cube as usize].iter().filter(|c| {
                let d = [0, 1, 2].map(|k| c.pos[k] - at[k]);
                let along = dot3(d, ahead);
                let across = [0, 1, 2].map(|k| d[k] - along * ahead[k]);
                along > 0.03 && along < 0.2 && dot3(across, across).sqrt() < 1e-3
            }).map(|c| c.pos).collect();
            (bodies[0], spots)
        };
        let (idle, spot) = draw(&aimed([4.0, 4.0, -6.0]));
        let (cowed, spot_cowed) = draw(&aimed(at));
        assert!(angle(idle.rot, cowed.rot) > 0.1, "it does cower");
        assert_eq!(idle.pos, cowed.pos, "its owner keeps its place");
        assert!(!spot.is_empty(), "the weak spot is found");
        assert_eq!(spot, spot_cowed, "and so does the weak spot");
    }
}
