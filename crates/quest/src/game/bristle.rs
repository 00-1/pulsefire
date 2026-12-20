//! A mine in a gun's sights bristles. Before, a mine took no notice of a
//! barrel aimed at it, so nothing but its colour said "not this one" at the
//! moment the player was about to fire. Now, while either gun's aim ray
//! passes over it, its X of thorns grows longer and scissors open and shut,
//! the nearer the ray to its middle the more: a warning, the opposite of a
//! creature cowering (`cower.rs`). Both guns count, as either can set it
//! off. It never brightens or glows more (bright means shoot), keeps its
//! shell, place and size, and its thorns stay clear of everything they
//! were clear of before by the room `grades.protect` is given. Drawing
//! only, worked out each frame from the hands, so nothing is stored.
//! Reduce Motion keeps the longer thorns, which do not move, and drops the
//! scissoring.

use super::*;

/// The thorns grow by up to this share of their length.
pub(super) const GROW: f32 = 0.35;
/// They scissor this far either way at full strength (rad), this often (Hz).
const SNAP: f32 = 0.12;
const SNAP_HZ: f64 = 9.0;

/// How a mine's X is drawn: its thorns `reach` times as long as at rest, each
/// bar turned `rattle` further from the other (rad).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Bristle {
    pub reach: f32,
    pub rattle: f32,
}

/// The X of a mine of radius `size` at `pos` at display time `t`, with the
/// player's `hands` as they are. `calm` is Reduce Motion.
pub(super) fn bristle(pos: [f32; 3], size: f32, hands: &[HandPose; 2], calm: bool, t: f64) -> Bristle {
    let w = cower::sighted(pos, size, hands, [true; 2]);
    let rattle = if calm { 0.0 } else { SNAP * w * (std::f64::consts::TAU * SNAP_HZ * t).sin() as f32 };
    Bristle { reach: 1.0 + GROW * w, rattle }
}

/// The X of the mine of radius `size` at `pos` as it was last drawn when
/// the shot along `aim` set it off at display time `t`: the blast starts its
/// thorns from there, not from their resting length. At rest without a ray.
pub(super) fn at_shot(pos: [f32; 3], size: f32, aim: Option<Ray>, calm: bool, t: f64) -> Bristle {
    let gun = aim.filter(|r| r.dir.dot(r.dir) > 0.0).map_or(HandPose::default(), |r| HandPose { pos: a(r.origin), rot: math::quat_look(a(r.dir)), valid: true });
    bristle(pos, size, &[gun, HandPose::default()], calm, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const POS: [f32; 3] = [0.0, 1.6, -6.0];
    const SIZE: f32 = 0.3;
    const AWAY: [f32; 3] = [4.0, 4.0, -6.0];
    /// A quarter of a snap: at its widest.
    const T: f64 = 1.0 + 0.25 / SNAP_HZ;

    fn gun(from: [f32; 3], at: [f32; 3]) -> HandPose {
        HandPose { pos: from, rot: math::quat_look([0, 1, 2].map(|k| at[k] - from[k])), valid: true }
    }

    fn aimed(left: [f32; 3], right: [f32; 3]) -> [HandPose; 2] {
        [gun([-0.25, 1.3, -0.3], left), gun([0.25, 1.3, -0.3], right)]
    }

    const REST: Bristle = Bristle { reach: 1.0, rattle: 0.0 };

    #[test]
    fn either_gun_on_it_makes_it_bristle_and_snap() {
        for hands in [aimed(POS, AWAY), aimed(AWAY, POS)] {
            let b = bristle(POS, SIZE, &hands, false, T);
            assert!((b.reach - (1.0 + GROW)).abs() < 1e-4, "{b:?}");
            assert!(b.rattle > SNAP * 0.9, "{b:?}");
        }
        // The snap goes both ways.
        let hands = aimed(POS, AWAY);
        let snaps: Vec<f32> = (0..20).map(|k| bristle(POS, SIZE, &hands, false, 1.0 + f64::from(k) * 0.01).rattle).collect();
        assert!(snaps.iter().any(|&x| x > 0.05) && snaps.iter().any(|&x| x < -0.05), "{snaps:?}");
    }

    #[test]
    fn it_rests_unless_aimed_at_and_fades_with_the_miss() {
        assert_eq!(bristle(POS, SIZE, &aimed(AWAY, AWAY), false, T), REST);
        let mut lost = aimed(POS, POS);
        lost.iter_mut().for_each(|h| h.valid = false);
        assert_eq!(bristle(POS, SIZE, &lost, false, T), REST);
        assert_eq!(bristle(POS, SIZE, &[HandPose::default(); 2], false, T), REST);
        // Behind the guns is no threat.
        assert_eq!(bristle([0.0, 1.3, 2.0], SIZE, &aimed(POS, POS), false, T), REST);
        let reach = |dx: f32| bristle(POS, SIZE, &aimed([dx, POS[1], POS[2]], AWAY), false, T).reach;
        assert!(reach(0.0) > reach(0.45) && reach(0.45) > 1.0, "{} {}", reach(0.0), reach(0.45));
        assert_eq!(reach(SIZE * 2.5), 1.0);
    }

    #[test]
    fn reduce_motion_keeps_the_longer_thorns_still() {
        let hands = aimed(POS, POS);
        let b = bristle(POS, SIZE, &hands, true, T);
        assert_eq!(b.rattle, 0.0);
        assert!(b.reach > 1.3);
        assert_eq!(b, bristle(POS, SIZE, &hands, true, T + 0.37));
    }

    /// What the guns are doing in [`thorns`].
    #[derive(Clone, Copy)]
    enum Guns {
        Lost,
        Away,
        OnIt,
    }

    /// A mine's thorns as `build_scene` draws them a second before it
    /// arrives, with the left gun as `guns` says and the right aimed away:
    /// (half length, colour) of each bar.
    fn thorns(guns: Guns, calm: bool) -> Vec<(f32, [f32; 4])> {
        let src = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\nmine 1920 1 - d3\n";
        let mut p = Play::new(&Chart::parse(src).unwrap(), 48_000, [0.0, 1.6, 0.0]);
        p.view.reduce_motion = calm;
        let frame = p.judge.targets()[0].frame - 48_000;
        let at = a(p.judge.position(&p.judge.targets()[0], frame));
        let hands = match guns {
            Guns::Lost => [HandPose::default(); 2],
            Guns::Away => aimed(AWAY, AWAY),
            Guns::OnIt => aimed(at, AWAY),
        };
        let mut sc = Scene::default();
        p.build_scene(frame, 0.5 + 0.25 / SNAP_HZ, 0.0, &hands, &mut sc);
        let rim = scale3(MINE_RIM, p.view.brightness);
        sc.lists[MeshId::Cube as usize].iter().filter(|x| x.color[..3] == rim[..]).map(|x| (x.scale[0] * 0.5, x.color)).collect()
    }

    #[test]
    fn a_mine_in_play_bristles_at_the_gun_and_never_brightens() {
        for calm in [false, true] {
            let rest = thorns(Guns::Lost, calm);
            assert_eq!(rest.len(), 2, "the X");
            assert_eq!(rest, thorns(Guns::Away, calm), "a gun aimed elsewhere changes nothing");
            let on = thorns(Guns::OnIt, calm);
            assert_eq!(on.len(), 2);
            for ((r, c), (r0, c0)) in on.iter().zip(&rest) {
                assert!((r / r0 - (1.0 + GROW)).abs() < 0.02, "longer: {r} against {r0}");
                assert_eq!(c, c0, "same colour and glow");
            }
        }
    }

    #[test]
    fn a_shot_mine_blows_apart_from_its_x_as_it_was_last_drawn() {
        let src = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\nmine 1920 1 - d3\n";
        let rim_of = |p: &Play| scale3(MINE_RIM, p.view.brightness);
        // At the snap's widest and at a quarter of it, the other way.
        for t in [1.0 + 0.25 / SNAP_HZ, 1.0 + 0.6 / SNAP_HZ] {
            let mut p = Play::new(&Chart::parse(src).unwrap(), 48_000, [0.0, 1.6, 0.0]);
            let frame = p.judge.targets()[0].frame;
            let at = a(p.judge.position(&p.judge.targets()[0], frame));
            let gun = gun([-0.25, 1.3, -0.3], at);
            let hands = [gun, HandPose::default()];
            let mut sc = Scene::default();
            p.build_scene(frame, t, 0.0, &hands, &mut sc);
            let rim = rim_of(&p);
            let bars: Vec<Instance> = sc.lists[MeshId::Cube as usize].iter().filter(|x| x.color[..3] == rim[..]).copied().collect();
            assert_eq!(bars.len(), 2);
            let drawn = bars[0].scale[0] * 0.5;
            let centre = [bars[0].pos[0], bars[0].pos[1], bars[0].pos[2]];
            let axes: Vec<[f32; 3]> = bars.iter().map(|x| math::quat_rotate(x.rot, [1.0, 0.0, 0.0])).collect();
            p.shoot(frame, Hand::Left, gun, t, &mut Vec::new());
            p.update(frame + 1, t, &mut Vec::new());
            let mut after = Scene::default();
            p.particles.iter().for_each(|x| x.draw(t, &mut after));
            let thorns: Vec<[f32; 3]> = after.lists[MeshId::Cube as usize].iter().filter(|x| x.color[..3] == rim[..]).map(|x| [0, 1, 2].map(|k| x.pos[k] - centre[k])).collect();
            assert_eq!(thorns.len(), 12, "every thorn piece");
            let far = thorns.iter().map(|o| dot3(*o, *o).sqrt()).fold(0.0, f32::max);
            for o in &thorns {
                let len = dot3(*o, *o).sqrt();
                // On one of the bars as drawn, scissor and all, and inside it.
                assert!(axes.iter().any(|x| dot3(*o, *x).abs() > len * 0.9995), "off the drawn bars: {o:?} {axes:?}");
                assert!(len < drawn, "{len} past the drawn thorn {drawn}");
            }
            // The tips start out where the drawn thorns end, not a third short.
            assert!(far > drawn * 0.65, "tip {far} of drawn {drawn} at {t}");
        }
    }
}
