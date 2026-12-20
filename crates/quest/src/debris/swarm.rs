//! The last mite of a burst breaking: the swarm it closed scatters. Small
//! fliers fan out on the line the burst was running, each a body voxel with
//! a glint of the grade's colour trailing it, and keep their height instead
//! of dropping like shot debris. A better grade frees more of them. Same
//! voxels, drag and dither as a hit's debris; nothing flies at the player.

use super::Voxel;
use crate::game::hash01;
use crate::math;

/// Fliers freed by a Perfect; a Great or a Good frees fewer.
pub const FLIERS: u32 = 6;
/// Fewest fliers any graded last mite frees.
const LEAST: u32 = 2;
/// Voxels each flier is drawn with: a body and a trailing glint.
const PER_FLIER: usize = 2;
/// Every voxel a Perfect's swarm throws: a plain Perfect pip's at heat 0.
pub const VOXELS: usize = FLIERS as usize * PER_FLIER;
/// Metres per second outwards along the fan.
const SPEED: f32 = 3.2;
/// Half the fan's angle either side of the run, radians.
const FAN: f32 = 1.1;
/// Least speed away from the player, so nothing flies at the eye.
const AWAY: f32 = 1.0;
/// Upward speed against the fall (drag limits it to 9.8 / 4 m/s): fliers
/// rise a few centimetres, are back at their height by 0.25 s and only sag
/// as they fade, where shot debris has dropped 0.3 m by 0.3 s.
const LIFT: f32 = 1.5;
/// Life of a body; its glint goes out sooner.
const BODY_SECS: f32 = 0.45;
const GLINT_SECS: f32 = 0.28;

/// The burst whose last mite broke.
#[derive(Clone, Copy, Debug)]
pub struct Swarm {
    pub pos: [f32; 3],
    /// Unit direction the burst's mites ran in, from the part before to the last.
    pub run: [f32; 3],
    /// Unit direction from the player through the mite.
    pub along: [f32; 3],
    /// Drawn radius of the mite.
    pub size: f32,
    pub body: [f32; 3],
    /// The grade's colour.
    pub glint: [f32; 3],
    /// How many fly off (see [`fliers`]).
    pub fliers: u32,
    /// Seconds they hang before they fly, out of the same life.
    pub hold: f32,
    pub seed: u32,
}

/// Fliers freed at `force`, the grade's share of a Perfect's debris (0..=1).
pub fn fliers(force: f32) -> u32 {
    ((FLIERS as f32 * force).round() as u32).clamp(LEAST, FLIERS)
}

/// `vel` with at least `AWAY` of it away from the player.
fn away(vel: [f32; 3], along: [f32; 3]) -> [f32; 3] {
    let d: f32 = (0..3).map(|i| vel[i] * along[i]).sum();
    let add = (AWAY - d).max(0.0);
    [0, 1, 2].map(|i| vel[i] + add * along[i])
}

/// The run across the line of sight, and the direction square to it there.
fn fan_axes(s: &Swarm) -> ([f32; 3], [f32; 3]) {
    let d: f32 = (0..3).map(|i| s.run[i] * s.along[i]).sum();
    let flat = [0, 1, 2].map(|i| s.run[i] - d * s.along[i]);
    let len = flat.iter().map(|x| x * x).sum::<f32>().sqrt();
    // A run straight down the line of sight has no side: fan to the right.
    let ahead = if len > 1e-3 { flat.map(|x| x / len) } else { math::normalize(math::cross(s.along, [0.0, 1.0, 0.0])) };
    (ahead, math::cross(s.along, ahead))
}

/// The swarm scattering, at most `cap` voxels in `out`, whole fliers only.
pub fn scatter(out: &mut Vec<Voxel>, cap: usize, s: &Swarm, t: f64) {
    let r = |k: u32, salt: u32| hash01(s.seed.wrapping_mul(149).wrapping_add(k * 7919) ^ salt);
    let (ahead, side) = fan_axes(s);
    let n = s.fliers.min(FLIERS);
    for k in 0..n {
        if out.len() + PER_FLIER > cap {
            break;
        }
        // Evenly over the fan, a little uneven so it never reads as a pattern.
        let u = (k as f32 + 0.5) / n as f32 * 2.0 - 1.0;
        let turn = FAN * u + 0.2 * (r(k, 0x11) - 0.5);
        let dir = [0, 1, 2].map(|i| ahead[i] * turn.cos() + side[i] * turn.sin());
        let speed = SPEED * (0.85 + 0.3 * r(k, 0x55));
        let vel = away([0, 1, 2].map(|i| dir[i] * speed + if i == 1 { LIFT } else { 0.0 }), s.along);
        let pos = [0, 1, 2].map(|i| s.pos[i] + dir[i] * s.size * 0.5);
        let threshold = (k as f32 + 0.5) / n as f32;
        out.push(Voxel::thrown(pos, vel, t, BODY_SECS * (0.8 + 0.2 * threshold), threshold, 2.0, s.size * 0.42, s.body).waiting(s.hold));
        // The glint trails its body by a step, on the same course.
        let behind = [0, 1, 2].map(|i| pos[i] - dir[i] * s.size * 0.4);
        out.push(Voxel::thrown(behind, vel, t, GLINT_SECS, threshold, 4.0, s.size * 0.26, s.glint).waiting(s.hold));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Instance, Scene};
    use crate::mesh::MeshId;

    fn swarm() -> Swarm {
        Swarm {
            pos: [0.6, 1.5, -6.0],
            run: math::normalize([1.0, 0.2, 0.0]),
            along: math::normalize([0.6, -0.1, -6.0]),
            size: 0.16,
            body: [0.1, 0.8, 1.0],
            glint: [1.0, 0.95, 0.7],
            fliers: FLIERS,
            hold: 0.0,
            seed: 9,
        }
    }

    /// Each voxel as drawn at `t`, None once it is gone.
    fn drawn(v: &[Voxel], t: f64) -> Vec<Option<Instance>> {
        v.iter()
            .map(|x| {
                let mut s = Scene::default();
                x.draw(t, &mut s);
                s.lists[MeshId::Cube as usize].first().copied()
            })
            .collect()
    }

    fn at(i: &Option<Instance>) -> [f32; 3] {
        let p = i.expect("still there").pos;
        [p[0], p[1], p[2]]
    }

    fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
        (0..3).map(|i| a[i] * b[i]).sum()
    }

    #[test]
    fn the_fliers_fan_out_on_the_runs_line_to_both_sides() {
        let s = swarm();
        let mut v = Vec::new();
        scatter(&mut v, 512, &s, 1.0);
        assert_eq!(v.len(), VOXELS);
        let (ahead, side) = fan_axes(&s);
        let (start, later) = (drawn(&v, 1.0), drawn(&v, 1.12));
        let moved = |k: usize| [0, 1, 2].map(|i| at(&later[k])[i] - at(&start[k])[i]);
        // Across the run, about the swarm's middle (the lift moves them all).
        let middle = (0..v.len()).step_by(PER_FLIER).map(|k| dot(moved(k), side)).sum::<f32>() / FLIERS as f32;
        let (mut left, mut right) = (0, 0);
        for k in (0..v.len()).step_by(PER_FLIER) {
            let m = moved(k);
            assert!(dot(m, ahead) > 0.05, "flier {k} goes on with the run: {m:?}");
            let across = dot(m, side) - middle;
            if across > 0.05 {
                right += 1;
            } else if across < -0.05 {
                left += 1;
            }
            // The glint keeps its body's course.
            let g = moved(k + 1);
            assert!((0..3).all(|i| (g[i] - m[i]).abs() < 1e-4), "{g:?} {m:?}");
        }
        assert!(left >= 2 && right >= 2, "both sides: {left} {right}");
    }

    #[test]
    fn they_keep_their_height_never_fly_at_the_player_and_go_within_a_hits_life() {
        let s = swarm();
        let mut v = Vec::new();
        scatter(&mut v, 512, &s, 2.0);
        let start = drawn(&v, 2.0);
        let height = |d: &[Option<Instance>]| d.iter().step_by(PER_FLIER).map(|i| at(i)[1]).sum::<f32>() / FLIERS as f32;
        for i in 1..=45 {
            let t = 2.0 + f64::from(i) * 0.01;
            let now = drawn(&v, t);
            for (a, b) in start.iter().zip(&now).filter(|(_, b)| b.is_some()) {
                let towards = dot([0, 1, 2].map(|k| at(b)[k] - at(a)[k]), s.along);
                assert!(towards >= -1e-4, "towards the eye at {t}");
            }
            // Fliers, not falling chunks: shot debris has dropped 0.3 m by 0.3 s.
            if i <= 35 {
                let rise = height(&now) - height(&start);
                let most = if i <= 30 { 0.15 } else { 0.25 };
                assert!(rise.abs() < most, "{rise} m at {t}");
            }
        }
        // Glints go out first, everything within a hit's debris life.
        let glint_gone = 2.0 + f64::from(GLINT_SECS);
        assert!(v.iter().skip(1).step_by(PER_FLIER).all(|x| !x.live(glint_gone)));
        assert!(v.iter().step_by(PER_FLIER).all(|x| x.live(glint_gone)));
        assert!(BODY_SECS <= super::super::MAX_SECS);
        assert!(v.iter().all(|x| x.live(2.0) && !x.live(2.0 + f64::from(super::super::MAX_SECS))));
    }

    #[test]
    fn the_grade_sets_the_count_and_the_glint_and_the_cap_holds() {
        assert_eq!([fliers(1.0), fliers(2.0 / 3.0), fliers(1.0 / 3.0), fliers(0.0)], [6, 4, 2, 2]);
        let s = swarm();
        let mut v = Vec::new();
        scatter(&mut v, 512, &Swarm { fliers: fliers(2.0 / 3.0), ..s }, 0.0);
        assert_eq!(v.len(), 4 * PER_FLIER);
        for (k, i) in drawn(&v, 0.0).iter().enumerate() {
            let c = i.expect("drawn").color;
            let want = if k % PER_FLIER == 0 { s.body } else { s.glint };
            assert_eq!(c[..3], want[..], "full tone at first");
        }
        // Whole fliers only.
        let mut full = vec![v[0]; 507];
        scatter(&mut full, 512, &s, 0.0);
        assert_eq!(full.len(), 511);
        // A run straight at the player still fans across the view.
        let mut v = Vec::new();
        scatter(&mut v, 512, &Swarm { run: s.along, ..s }, 0.0);
        assert_eq!(v.len(), VOXELS);
    }
}
