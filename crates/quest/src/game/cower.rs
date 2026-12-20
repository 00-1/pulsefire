//! A creature in the sights of the gun that can break it cowers. Before, a
//! creature waiting in the field took no notice of a barrel aimed at it.
//! Now, while a hand's aim ray passes over it, it rears its top back from
//! the player and shivers, the nearer the ray to its middle the more. Only
//! the gun that may shoot it counts: a left creature takes no notice of the
//! right gun, so aiming the wrong hand shows as no reaction. It straightens
//! again as its beat comes, so on the beat it stands as it always did and a
//! broken creature's limbs leave from where they were drawn (`torn.rs`).
//! Only its turn changes: it never leaves its judged point, keeps its size,
//! glow and beat. Drawing only, worked out each frame from the hands, so
//! nothing is stored; Reduce Motion leaves it out.

use super::*;

/// The top rears back this far at full strength (rad).
const REAR: f32 = 0.26;
/// It shivers this far either way at full strength (rad), this often (Hz).
const SHIVER: f32 = 0.05;
const SHIVER_HZ: f64 = 11.0;
/// Full strength with the ray this near its middle, in shell radii; none
/// beyond [`FAR`].
const NEAR: f32 = 0.6;
const FAR: f32 = 2.2;
/// It straightens over the last this many seconds before its beat.
const STRAIGHTEN_SECS: f32 = 0.3;

/// Which guns `kind` fears, left and right: the ones it accepts.
pub(super) fn feared(kind: NoteKind) -> [bool; 2] {
    [kind.accepts(Hand::Left), kind.accepts(Hand::Right)]
}

/// How squarely 0..1 one of the `guns` among `hands` is aimed at something
/// of radius `size` at `pos`: 1 with its ray within [`NEAR`] radii of the
/// middle, none beyond [`FAR`] or behind the gun. Also read by `bristle.rs`.
pub(super) fn sighted(pos: [f32; 3], size: f32, hands: &[HandPose; 2], guns: [bool; 2]) -> f32 {
    let mut most = 0.0f32;
    for (hp, _) in hands.iter().zip(guns).filter(|(hp, g)| *g && hp.valid) {
        let d = math::normalize(hp.forward());
        let w = [0, 1, 2].map(|k| pos[k] - hp.pos[k]);
        let along = dot3(w, d);
        if along <= 0.0 {
            continue;
        }
        let off = [0, 1, 2].map(|k| w[k] - d[k] * along);
        let miss = dot3(off, off).sqrt() / size.max(1e-4);
        let k = ((FAR - miss) / (FAR - NEAR)).clamp(0.0, 1.0);
        most = most.max(k * k * (3.0 - 2.0 * k));
    }
    most
}

/// Strength 0..1 of the cower of a creature standing as `st`, `to_hit`
/// seconds before its beat, in the sights of the `hands` it `fears`.
fn strength(st: &Stance, hands: &[HandPose; 2], fears: [bool; 2], to_hit: f32) -> f32 {
    sighted(st.pos, st.size, hands, fears) * posture::left(to_hit, STRAIGHTEN_SECS)
}

/// `st` as it stands at display time `t`, `to_hit` seconds before its beat,
/// cowering from the guns among `hands` it `fears`. Unchanged when no such
/// gun is aimed at it or it holds still.
pub(super) fn cower(st: Stance, hands: &[HandPose; 2], fears: [bool; 2], to_hit: f32, t: f64) -> Stance {
    if st.beat.is_none() {
        return st;
    }
    let w = strength(&st, hands, fears, to_hit);
    if w <= 0.0 {
        return st;
    }
    // About its own +X a negative turn takes its top away from the player.
    let rear = math::quat_axis_angle([1.0, 0.0, 0.0], -REAR * w);
    let shiver = math::quat_axis_angle([0.0, 0.0, 1.0], SHIVER * w * (std::f64::consts::TAU * SHIVER_HZ * t).sin() as f32);
    Stance { face: math::quat_mul(st.face, math::quat_mul(rear, shiver)), ..st }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::BASE_MESHES;

    const RATE: u32 = 48_000;
    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];
    const LEFT: [f32; 3] = [-0.25, 1.3, -0.3];
    const RIGHT: [f32; 3] = [0.25, 1.3, -0.3];

    fn stance() -> Stance {
        Stance { pos: [0.0, 1.6, -6.0], face: QUAT_ID, size: 0.3, body: [1.0; 3], trim: [0.5; 3], glow: 0.5, beat: Some(2.0), id: 1 }
    }

    fn top(st: &Stance) -> [f32; 3] {
        let u = math::quat_rotate(st.face, [0.0, st.size, 0.0]);
        [0, 1, 2].map(|k| st.pos[k] + u[k])
    }

    fn gun(from: [f32; 3], at: [f32; 3]) -> HandPose {
        HandPose { pos: from, rot: math::quat_look([0, 1, 2].map(|k| at[k] - from[k])), valid: true }
    }

    /// Both hands: the left aimed at `left`, the right at `right`.
    fn aimed(left: [f32; 3], right: [f32; 3]) -> [HandPose; 2] {
        [gun(LEFT, left), gun(RIGHT, right)]
    }

    const AWAY: [f32; 3] = [4.0, 4.0, -6.0];
    /// A quarter of a shiver: at its widest.
    const T: f64 = 1.0 + 0.25 / SHIVER_HZ;

    #[test]
    fn a_creature_in_its_guns_sights_rears_back_and_shivers_on_its_point() {
        let st = stance();
        for hands in [aimed(st.pos, AWAY), aimed(AWAY, st.pos)] {
            let c = cower(st, &hands, [true; 2], 1.0, T);
            assert_eq!((c.pos, c.size, c.glow, c.beat, c.body), (st.pos, st.size, st.glow, st.beat, st.body), "only its turn changes");
            assert!(top(&c)[2] < top(&st)[2] - 0.05, "its top rears away from the player");
            assert!((top(&c)[0] - top(&st)[0]).abs() > 0.005, "and shivers");
        }
        // The shiver goes both ways.
        let hands = aimed(st.pos, AWAY);
        let rolls: Vec<f32> = (0..22).map(|k| math::quat_rotate(cower(st, &hands, [true; 2], 1.0, 1.0 + f64::from(k) * 0.01).face, [0.0, 1.0, 0.0])[0]).collect();
        assert!(rolls.iter().any(|&x| x > 0.003) && rolls.iter().any(|&x| x < -0.003), "{rolls:?}");
    }

    #[test]
    fn only_the_gun_that_can_break_it_counts_and_only_near_its_middle() {
        let st = stance();
        assert_eq!(feared(NoteKind::Left), [true, false]);
        assert_eq!(feared(NoteKind::Right), [false, true]);
        assert_eq!(feared(NoteKind::Any), [true, true]);
        // A left creature ignores the right gun, and the other way round.
        assert_eq!(cower(st, &aimed(AWAY, st.pos), feared(NoteKind::Left), 1.0, T).face, st.face);
        assert_eq!(cower(st, &aimed(st.pos, AWAY), feared(NoteKind::Right), 1.0, T).face, st.face);
        assert_ne!(cower(st, &aimed(st.pos, AWAY), feared(NoteKind::Left), 1.0, T).face, st.face);
        // Weaker as the ray passes further off, nothing beyond FAR radii.
        let rear = |dx: f32| top(&st)[2] - top(&cower(st, &aimed([st.pos[0] + dx, st.pos[1], st.pos[2]], AWAY), [true; 2], 1.0, T))[2];
        assert!(rear(0.0) > rear(0.45) && rear(0.45) > 0.0, "{} {}", rear(0.0), rear(0.45));
        assert_eq!(rear(0.3 * (FAR + 0.3)), 0.0);
        // A gun aimed away from it, lost, or pointing back through it, is no threat.
        let mut lost = aimed(st.pos, st.pos);
        lost.iter_mut().for_each(|h| h.valid = false);
        assert_eq!(cower(st, &lost, [true; 2], 1.0, T).face, st.face);
        let behind = Stance { pos: [-0.25, 1.3, 2.0], ..st };
        assert_eq!(cower(behind, &aimed(st.pos, st.pos), [true; 2], 1.0, T).face, behind.face);
        // Reduce Motion stands still.
        let calm = Stance { beat: None, ..st };
        assert_eq!(cower(calm, &aimed(st.pos, st.pos), [true; 2], 1.0, T).face, calm.face);
    }

    #[test]
    fn it_straightens_into_its_beat() {
        let st = stance();
        let hands = aimed(st.pos, st.pos);
        let rear = |to_hit: f32| top(&st)[2] - top(&cower(st, &hands, [true; 2], to_hit, T))[2];
        assert!(rear(1.0) > rear(0.2) && rear(0.2) > rear(0.1) && rear(0.1) > 0.0);
        assert_eq!(cower(st, &hands, [true; 2], 0.0, T).face, st.face, "on its beat it stands as ever");
        assert_eq!(cower(st, &hands, [true; 2], -0.05, T).face, st.face, "and in the late window");
    }

    fn chart(notes: &str) -> Play {
        let src = format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\n{notes}");
        Play::new(&Chart::parse(&src).unwrap(), RATE, HEAD)
    }

    fn bodies(scene: &Scene) -> Vec<Instance> {
        scene.lists[BASE_MESHES..BASE_MESHES + enemies::SPECIES].iter().flatten().copied().collect()
    }

    #[test]
    fn in_play_the_creature_aimed_at_by_its_own_gun_cowers_and_its_neighbour_does_not() {
        let mut p = chart("tap 1920 1 L c2\ntap 1920 2 R e2\n");
        let tg = p.judge.targets().to_vec();
        // Half a second before their beat, well before they straighten.
        let frame = tg[0].frame - i64::from(RATE) / 2;
        let beat = p.tempo.beat_at_seconds(frame as f64 / f64::from(RATE));
        let pos = [0, 1].map(|k| a(p.judge.position(&tg[k], frame)));
        let at = |k: usize| pos[k];
        let left = tg.iter().position(|g| g.kind == NoteKind::Left).unwrap();
        let right = 1 - left;
        let draw = |p: &Play, hands: [HandPose; 2]| {
            let mut s = Scene::default();
            p.build_scene(frame, T, beat, &hands, &mut s);
            let mut b = bodies(&s);
            assert_eq!(b.len(), 2);
            // Left of the field first.
            b.sort_by(|a, b| a.pos[0].total_cmp(&b.pos[0]));
            b
        };
        let idle = draw(&p, aimed(AWAY, AWAY));
        let order = |k: usize| usize::from(at(k)[0] > at(1 - k)[0]);
        // Each gun on its own creature: that one rears back, on its point.
        let own = draw(&p, aimed(at(left), at(right)));
        for k in [left, right] {
            let (o, i) = (own[order(k)], idle[order(k)]);
            assert_eq!((o.pos, o.color, o.scale), (i.pos, i.color, i.scale), "on its point, same glow and size");
            let up = |x: &Instance| math::quat_rotate(x.rot, [0.0, 1.0, 0.0])[2];
            assert!(up(&o) < up(&i) - 0.1, "{k}: rears back");
        }
        // Crossed, neither gun can break what it is aimed at: no one cowers.
        let crossed = draw(&p, aimed(at(right), at(left)));
        assert_eq!(crossed.iter().map(|b| b.rot).collect::<Vec<_>>(), idle.iter().map(|b| b.rot).collect::<Vec<_>>());
        // Reduce Motion: no one.
        p.view.reduce_motion = true;
        let calm = draw(&p, aimed(AWAY, AWAY));
        let calm_aimed = draw(&p, aimed(at(left), at(right)));
        assert_eq!(calm.iter().map(|b| b.rot).collect::<Vec<_>>(), calm_aimed.iter().map(|b| b.rot).collect::<Vec<_>>());
    }
}
