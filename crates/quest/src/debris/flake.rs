//! A held hold's body is eaten joint by joint: on each tick the cursor has
//! held, the joint it just swallowed sheds a few flakes. They leave the path
//! backwards, over the stretch already traced, out to both sides and away
//! from the player, and are gone in a fifth of a second. Never forwards
//! along the path still to trace, so the course ahead stays clear. Same
//! voxels, drag and dither as a hit's debris.

use super::Voxel;
use crate::game::hash01;
use crate::math;

/// Flakes one joint sheds.
pub const FLAKES: usize = 3;
/// Life of a flake.
pub const SECS: f32 = 0.22;
/// A flake's size against the joint's width.
const SIZE: f32 = 0.4;
/// Metres per second back over the traced path.
const BACK: f32 = 1.4;
/// Metres per second to the side, alternating.
const SIDE: f32 = 1.1;
/// Metres per second away from the player, so nothing flies at the eye.
const AWAY: f32 = 1.2;
/// Upward speed, so a flake hangs a moment before it falls.
const LIFT: f32 = 0.8;

/// The joint the cursor just swallowed.
#[derive(Clone, Copy, Debug)]
pub struct Joint {
    /// The path at the tick.
    pub pos: [f32; 3],
    /// Where the path goes next, a little further on (equal to `pos` at the end).
    pub ahead: [f32; 3],
    /// Unit direction from the player through `pos`.
    pub along: [f32; 3],
    /// The joint's drawn width.
    pub width: f32,
    pub colour: [f32; 3],
    pub seed: u32,
}

/// Unit direction of the path still to go, square to the line of sight.
/// None when the path stands still or runs straight at the eye.
pub fn onward(j: &Joint) -> Option<[f32; 3]> {
    let run = [0, 1, 2].map(|i| j.ahead[i] - j.pos[i]);
    let d: f32 = (0..3).map(|i| run[i] * j.along[i]).sum();
    let flat = [0, 1, 2].map(|i| run[i] - d * j.along[i]);
    (flat.iter().map(|x| x * x).sum::<f32>() > 1e-8).then(|| math::normalize(flat))
}

/// The flakes, at most `cap` voxels in `out`.
pub fn flake(out: &mut Vec<Voxel>, cap: usize, j: &Joint, t: f64) {
    let r = |k: usize, salt: u32| hash01(j.seed.wrapping_mul(193).wrapping_add(k as u32 * 6581) ^ salt);
    // A hold that stands still has no way back: the flakes only part sideways.
    let (back, side) = match onward(j) {
        Some(on) => (on.map(|x| -x), math::normalize(math::cross(on, j.along))),
        None => ([0.0; 3], math::normalize(math::cross(j.along, [0.0, 1.0, 0.0]))),
    };
    for k in 0..FLAKES {
        if out.len() >= cap {
            return;
        }
        // The middle flake goes straight back, the first and last to either side.
        let sign = (k as i32 - (FLAKES / 2) as i32).signum() as f32;
        let s = sign * SIDE * (0.8 + 0.4 * r(k, 0x21));
        let b = BACK * (0.8 + 0.4 * r(k, 0x43));
        let away = AWAY * (0.85 + 0.3 * r(k, 0x65));
        let vel = [0, 1, 2].map(|i| b * back[i] + s * side[i] + away * j.along[i] + if i == 1 { LIFT } else { 0.0 });
        let threshold = (k as f32 + 0.5) / FLAKES as f32;
        out.push(Voxel::thrown(j.pos, vel, t, SECS * (0.85 + 0.15 * threshold), threshold, 4.0, j.width * SIZE, j.colour));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Scene;
    use crate::mesh::MeshId;

    fn joint(ahead: [f32; 3]) -> Joint {
        let pos = [0.4, 1.9, -6.0];
        let along = math::normalize([0.4, 0.3, -6.0]);
        Joint { pos, ahead: [0, 1, 2].map(|i| pos[i] + ahead[i]), along, width: 0.15, colour: [0.1, 0.8, 1.0], seed: 9 }
    }

    fn at(v: &Voxel, t: f64) -> Option<[f32; 3]> {
        let mut s = Scene::default();
        v.draw(t, &mut s);
        s.lists[MeshId::Cube as usize].first().map(|c| [c.pos[0], c.pos[1], c.pos[2]])
    }

    fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
        (0..3).map(|i| a[i] * b[i]).sum()
    }

    #[test]
    fn flakes_leave_backwards_and_away_never_over_the_path_ahead() {
        // Right, up, down and a diagonal: wherever the path goes on.
        for ahead in [[0.3, 0.0, 0.0], [0.0, 0.3, 0.0], [0.0, -0.3, 0.0], [-0.2, -0.2, 0.0]] {
            let j = joint(ahead);
            let on = onward(&j).unwrap();
            let mut v = Vec::new();
            flake(&mut v, 64, &j, 2.0);
            assert_eq!(v.len(), FLAKES);
            let eye = [0.0, 1.6, 0.0];
            let dist = |p: [f32; 3]| (0..3).map(|i| (p[i] - eye[i]).powi(2)).sum::<f32>().sqrt();
            let mut sides = [false; 2];
            for x in &v {
                assert_eq!(at(x, 2.0).unwrap(), j.pos, "starts on the swallowed joint");
                let mut last = dist(j.pos);
                for ms in (10..=220).step_by(10) {
                    let Some(p) = at(x, 2.0 + f64::from(ms) / 1000.0) else { continue };
                    let d = [0, 1, 2].map(|i| p[i] - j.pos[i]);
                    assert!(dot(d, on) <= 1e-4, "{ahead:?} {ms} ms: never onto the path ahead ({})", dot(d, on));
                    assert!(dist(p) >= last - 1e-4, "{ahead:?} {ms} ms: never nearer the eye");
                    last = dist(p);
                }
                let p = at(x, 2.1).unwrap();
                let side = math::cross(on, j.along);
                let s = dot([0, 1, 2].map(|i| p[i] - j.pos[i]), side);
                if s > 0.02 {
                    sides[0] = true;
                } else if s < -0.02 {
                    sides[1] = true;
                }
                assert!(!x.live(2.0 + f64::from(SECS) + 1e-3), "gone within its life");
            }
            assert_eq!(sides, [true, true], "{ahead:?}: flakes part to both sides");
        }
    }

    #[test]
    fn a_still_hold_only_parts_sideways_and_the_cap_holds() {
        let j = joint([0.0; 3]);
        assert!(onward(&j).is_none());
        let mut v = Vec::new();
        flake(&mut v, 64, &j, 0.0);
        for x in &v {
            let p = at(x, 0.1).unwrap();
            assert!(p.iter().all(|c| c.is_finite()));
        }
        let mut full = vec![v[0]; 63];
        flake(&mut full, 64, &j, 0.0);
        assert_eq!(full.len(), 64, "never past the cap");
    }
}
