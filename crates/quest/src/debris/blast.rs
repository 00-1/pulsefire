//! A shot mine going off. Its X blows apart along its own four thorns, the
//! tips flying fastest; its dark shell breaks into heavy chunks that drop;
//! a few red sparks flash at the core and are gone. No hand colour and no
//! gold: a mine going off must never look like a reward (bright = shoot).
//! Same voxels, drag and dither as a hit's debris.

use super::Voxel;
use crate::game::hash01;
use crate::math::{self, Quat};

/// Voxels each thorn arm breaks into; the X has four arms.
const PER_ARM: usize = 3;
const ARMS: usize = 4;
/// Chunks of the dark shell.
const SHELL: usize = 8;
/// Red sparks at the core.
const SPARKS: usize = 4;
/// Every voxel a mine throws: no more than a plain hit's.
pub const VOXELS: usize = ARMS * PER_ARM + SHELL + SPARKS;
/// Metres per second outwards for a thorn's tip.
const BLOW: f32 = 4.0;
/// Least speed away from the player, so nothing flies at the eye.
const AWAY: f32 = 1.0;
/// Lives: the thorns, the shell, the sparks (a flash).
const THORN_SECS: f32 = 0.42;
const SHELL_SECS: f32 = 0.5;
const SPARK_SECS: f32 = 0.18;

/// The mine that went off, as it was drawn.
#[derive(Clone, Copy, Debug)]
pub struct Mine {
    pub pos: [f32; 3],
    /// Its facing: the thorns lie along local x turned 45 degrees each way.
    pub face: Quat,
    /// Drawn size of the shell.
    pub size: f32,
    /// Half length of a thorn arm, as last drawn (bristling included).
    pub reach: f32,
    /// How far each bar was turned past its 45 degrees when it went off
    /// (rad): the scissor of a mine bristling in a gun's sights.
    pub rattle: f32,
    /// Unit direction from the player through the mine.
    pub along: [f32; 3],
    pub thorn: [f32; 3],
    pub shell: [f32; 3],
    pub spark: [f32; 3],
    pub seed: u32,
}

/// Direction of arm `k` (0..4) of the X of a mine facing `face`, its bars
/// turned `rattle` past 45 degrees: the same axes the thorns are drawn along.
pub fn arm(face: Quat, k: usize, rattle: f32) -> [f32; 3] {
    let turn = (std::f32::consts::FRAC_PI_4 + rattle) * if k % 2 == 0 { 1.0 } else { -1.0 };
    let sign = if k < 2 { 1.0 } else { -1.0 };
    math::quat_rotate(face, [sign * turn.cos(), sign * turn.sin(), 0.0])
}

/// `vel` with at least `AWAY` of it away from the player.
fn away(vel: [f32; 3], along: [f32; 3]) -> [f32; 3] {
    let d: f32 = (0..3).map(|i| vel[i] * along[i]).sum();
    let add = (AWAY - d).max(0.0);
    [0, 1, 2].map(|i| vel[i] + add * along[i])
}

/// The mine blowing apart, at most `cap` voxels in `out`.
pub fn blast(out: &mut Vec<Voxel>, cap: usize, m: &Mine, t: f64) {
    let r = |k: usize, salt: u32| hash01(m.seed.wrapping_mul(193).wrapping_add(k as u32 * 7919) ^ salt);
    let mut push = |v: Voxel| {
        if out.len() < cap {
            out.push(v);
        }
    };
    // Thorns: each arm in three, the tip outermost and fastest.
    for a in 0..ARMS {
        let dir = arm(m.face, a, m.rattle);
        for j in 0..PER_ARM {
            let k = a * PER_ARM + j;
            let u = (j as f32 + 0.5) / PER_ARM as f32;
            let pos = [0, 1, 2].map(|i| m.pos[i] + dir[i] * m.reach * u);
            let speed = BLOW * (0.4 + 0.6 * u) * (0.85 + 0.3 * r(k, 0x11));
            let vel = away([0, 1, 2].map(|i| dir[i] * speed + if i == 1 { 0.6 * r(k, 0x55) } else { 0.0 }), m.along);
            // The tips outlast the roots by a step.
            let threshold = (j as f32 * ARMS as f32 + a as f32 + 0.5) / (ARMS * PER_ARM) as f32;
            push(Voxel::thrown(pos, vel, t, THORN_SECS * (0.6 + 0.4 * threshold), threshold, 3.0, m.reach * 0.32, m.thorn));
        }
    }
    // Shell: heavy, slow chunks around the core that drop.
    for c in 0..SHELL {
        let k = ARMS * PER_ARM + c;
        let side = |bit: usize| if (c >> bit) & 1 == 0 { -1.0 } else { 1.0 };
        let dir = math::normalize([side(0) + 0.5 * (r(k, 0x11) - 0.5), side(1) + 0.5 * (r(k, 0x55) - 0.5), side(2)]);
        let dir = math::quat_rotate(m.face, dir);
        let pos = [0, 1, 2].map(|i| m.pos[i] + dir[i] * m.size * 0.35);
        let speed = 1.2 + 0.8 * r(k, 0xAA);
        let vel = away(dir.map(|d| d * speed), m.along);
        let threshold = (c as f32 + 0.5) / SHELL as f32;
        push(Voxel::thrown(pos, vel, t, SHELL_SECS * (0.7 + 0.3 * threshold), threshold, 2.0, m.size * 0.45, m.shell));
    }
    // Sparks: a short red flash out of the core, between the thorns.
    for s in 0..SPARKS {
        let k = ARMS * PER_ARM + SHELL + s;
        let (x, y) = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)][s];
        let dir = math::quat_rotate(m.face, [x, y, 0.0]);
        let speed = BLOW * (1.1 + 0.3 * r(k, 0x11));
        let vel = away(dir.map(|d| d * speed), m.along);
        let threshold = (s as f32 + 0.5) / SPARKS as f32;
        push(Voxel::thrown(m.pos, vel, t, SPARK_SECS, threshold, 5.0, m.size * 0.22, m.spark));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Scene;
    use crate::mesh::MeshId;

    fn mine() -> Mine {
        // The mine faces the player at the origin, like `face_head` turns it.
        let face = math::quat_mul(math::quat_look([-0.4, 0.0, 6.0]), math::quat_axis_angle([0.0, 1.0, 0.0], std::f32::consts::PI));
        Mine {
            pos: [0.4, 1.5, -6.0],
            face,
            size: 0.2,
            reach: 0.38,
            rattle: 0.0,
            along: math::normalize([0.4, 0.0, -6.0]),
            thorn: [0.6, 0.18, 1.0],
            shell: [0.32, 0.24, 0.4],
            spark: [1.0, 0.12, 0.18],
            seed: 5,
        }
    }

    /// Each voxel as drawn at `t`, None once it is gone.
    fn drawn(v: &[Voxel], t: f64) -> Vec<Option<crate::game::Instance>> {
        v.iter()
            .map(|x| {
                let mut s = Scene::default();
                x.draw(t, &mut s);
                s.lists[MeshId::Cube as usize].first().copied()
            })
            .collect()
    }

    fn at(i: &Option<crate::game::Instance>) -> [f32; 3] {
        let p = i.expect("still there").pos;
        [p[0], p[1], p[2]]
    }

    #[test]
    fn the_x_breaks_along_its_drawn_thorns_tips_fastest() {
        let m = mine();
        let mut v = Vec::new();
        blast(&mut v, 512, &m, 1.0);
        assert_eq!(v.len(), VOXELS);
        assert!(VOXELS <= 24, "no more than a plain hit throws");
        let start = drawn(&v, 1.0);
        let later = drawn(&v, 1.06);
        for a in 0..ARMS {
            // Arms lie across the line of sight, at 45 degrees.
            let d = arm(m.face, a, m.rattle);
            assert!(d[2].abs() < 0.1 && (d[0].abs() - d[1].abs()).abs() < 0.01, "{d:?}");
            let mut last = 0.0;
            for j in 0..PER_ARM {
                let k = a * PER_ARM + j;
                let p = at(&start[k]);
                let off = [0, 1, 2].map(|i| p[i] - m.pos[i]);
                // On the arm, inside its reach.
                let on: f32 = (0..3).map(|i| off[i] * d[i]).sum();
                assert!(on > 0.0 && on < m.reach, "arm {a} voxel {j}: {on}");
                // Outwards along it, the tip faster than the root.
                let moved: f32 = (0..3).map(|i| (at(&later[k])[i] - p[i]) * d[i]).sum();
                assert!(moved > last, "arm {a} voxel {j}: {moved} after {last}");
                last = moved;
            }
        }
    }

    #[test]
    fn a_bristling_x_blows_apart_from_its_longer_scissored_thorns() {
        let rest = mine();
        let bristling = Mine { reach: rest.reach * 1.3, rattle: 0.1, ..rest };
        let (mut a, mut b) = (Vec::new(), Vec::new());
        blast(&mut a, 512, &rest, 1.0);
        blast(&mut b, 512, &bristling, 1.0);
        let (a, b) = (drawn(&a, 1.0), drawn(&b, 1.0));
        for arm_k in 0..ARMS {
            // Each bar turned the rattle further from the other.
            let (d0, d1) = (arm(rest.face, arm_k, 0.0), arm(rest.face, arm_k, 0.1));
            let cos: f32 = (0..3).map(|i| d0[i] * d1[i]).sum();
            assert!((cos - 0.1f32.cos()).abs() < 1e-4, "arm {arm_k}: {cos}");
            for j in 0..PER_ARM {
                let k = arm_k * PER_ARM + j;
                let off = |v: &[Option<crate::game::Instance>]| {
                    let p = at(&v[k]);
                    [0, 1, 2].map(|i| p[i] - rest.pos[i])
                };
                let (o0, o1) = (off(&a), off(&b));
                let len = |o: [f32; 3]| (0..3).map(|i| o[i] * o[i]).sum::<f32>().sqrt();
                // Further out by the longer reach, along the turned arm.
                assert!((len(o1) / len(o0) - 1.3).abs() < 1e-3, "arm {arm_k} voxel {j}");
                let along: f32 = (0..3).map(|i| o1[i] * d1[i]).sum();
                assert!((along - len(o1)).abs() < 1e-4, "arm {arm_k} voxel {j} off its arm");
            }
        }
        // The shell and sparks do not change.
        assert_eq!(a[ARMS * PER_ARM..], b[ARMS * PER_ARM..]);
    }

    #[test]
    fn nothing_flies_at_the_player_and_the_sparks_are_a_flash() {
        let m = mine();
        let mut v = Vec::new();
        blast(&mut v, 512, &m, 2.0);
        let start = drawn(&v, 2.0);
        for i in 0..=50 {
            let t = 2.0 + f64::from(i) * 0.01;
            for (a, b) in start.iter().zip(drawn(&v, t)).filter(|(_, b)| b.is_some()) {
                let towards: f32 = (0..3).map(|k| (at(&b)[k] - at(a)[k]) * m.along[k]).sum();
                assert!(towards >= -1e-4, "towards the eye at {t}");
            }
        }
        // Sparks gone before the thorns, all gone within a hit's debris life.
        let sparks = ARMS * PER_ARM + SHELL;
        assert!(v[sparks..].iter().all(|x| !x.live(2.0 + f64::from(SPARK_SECS))));
        assert!(v[..sparks].iter().any(|x| x.live(2.0 + f64::from(SPARK_SECS))));
        assert!(SHELL_SECS.max(THORN_SECS) <= super::super::MAX_SECS);
        assert!(v.iter().all(|x| x.live(2.0) && !x.live(2.0 + f64::from(super::super::MAX_SECS))));
    }

    #[test]
    fn the_shell_is_dark_and_drops_and_the_cap_holds() {
        let m = mine();
        let mut v = Vec::new();
        blast(&mut v, 512, &m, 0.0);
        let shell = ARMS * PER_ARM..ARMS * PER_ARM + SHELL;
        let start = drawn(&v, 0.0);
        let later = drawn(&v, 0.3);
        let mean = |s: &[Option<crate::game::Instance>]| s[shell.clone()].iter().map(|i| at(i)[1]).sum::<f32>() / SHELL as f32;
        assert!(mean(&later) < mean(&start) - 0.1, "the chunks fall");
        for i in &start[shell.clone()] {
            let c = i.expect("drawn").color;
            assert!(c[..3].iter().all(|&c| c <= 0.45), "dark: {c:?}");
        }
        let mut full = v[..20].to_vec();
        blast(&mut full, 22, &m, 0.0);
        assert_eq!(full.len(), 22, "capped");
    }
}
