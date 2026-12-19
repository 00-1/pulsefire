//! A hold held to its end: the beam the player traced comes apart joint by
//! joint. The end breaks first into a few pale bits, and the break runs back
//! down the last stretch of the path, each joint hanging a moment longer
//! than the one before it and then kicking out to alternate sides, so the
//! body unzips from the end to the tail. Same voxels, drag and dither as a
//! hit's debris; nothing flies at the player.

use super::Voxel;
use crate::game::hash01;
use crate::math;

/// Joints laid along the end of the traced path.
pub const JOINTS: usize = 9;
/// Pale bits the end itself breaks into.
const BITS: usize = 3;
/// Every voxel a finished hold throws: the same as the plain break it replaces.
pub const VOXELS: usize = JOINTS + BITS;
/// Share of the path, back from its end, that the joints cover.
const SPAN: f32 = 0.4;
/// Seconds the break takes to run from the end to the last joint.
const RIPPLE: f32 = 0.12;
/// Flight of a joint after it lets go, at most.
const FLY: f32 = 0.3;
/// Life of the end's bits.
const BIT_SECS: f32 = 0.24;
/// Metres per second to the side for the joint at the end; the tail kicks half as hard.
const KICK: f32 = 2.2;
/// Metres per second outwards for the end's bits.
const BURST: f32 = 2.6;
/// Metres per second away from the player, so nothing flies at the eye.
const AWAY: f32 = 1.2;
/// Upward speed, so the joints rise a little before they fall.
const LIFT: f32 = 0.9;

/// Where joint `k` (0 at the end) sits on the path, as the hold's `u`.
pub fn joint_u(k: usize) -> f32 {
    1.0 - SPAN * k as f32 / (JOINTS - 1) as f32
}

/// Width of the beam's body at `u`, as `game.rs` draws its joints.
pub fn width(radius: f32, u: f32) -> f32 {
    radius * (0.62 - 0.3 * u)
}

/// The finished hold.
#[derive(Clone, Copy, Debug)]
pub struct Beam {
    /// The path at `joint_u(k)` for each joint, the end first.
    pub joints: [[f32; 3]; JOINTS],
    /// Unit direction from the player through the end.
    pub along: [f32; 3],
    /// The judge's target radius: joints take the beam's drawn width.
    pub radius: f32,
    /// The holding hand's colour.
    pub colour: [f32; 3],
    pub seed: u32,
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn finite(v: [f32; 3]) -> bool {
    v.iter().all(|x| x.is_finite())
}

/// Across the path at joint `k`, square to the line of sight: the side its
/// joints kick to. A hold that stood still has no path: then it is across
/// the view, to the right.
fn across(b: &Beam, k: usize) -> [f32; 3] {
    let run = if k == 0 { sub(b.joints[0], b.joints[1]) } else { sub(b.joints[k - 1], b.joints[k]) };
    let d: f32 = (0..3).map(|i| run[i] * b.along[i]).sum();
    let flat = [0, 1, 2].map(|i| run[i] - d * b.along[i]);
    let side = math::normalize(math::cross(flat, b.along));
    if finite(side) && flat.iter().map(|x| x * x).sum::<f32>() > 1e-8 {
        side
    } else {
        math::normalize(math::cross(b.along, [0.0, 1.0, 0.0]))
    }
}

/// The beam coming apart, at most `cap` voxels in `out`.
pub fn unravel(out: &mut Vec<Voxel>, cap: usize, b: &Beam, t: f64) {
    let r = |k: usize, salt: u32| hash01(b.seed.wrapping_mul(173).wrapping_add(k as u32 * 7477) ^ salt);
    let end = b.joints[0];
    // The end: bits a third of a turn apart across the view.
    let right = math::normalize(math::cross(b.along, [0.0, 1.0, 0.0]));
    let up = math::cross(right, b.along);
    let pale = b.colour.map(|c| 0.5 + 0.5 * c);
    let spin = r(0, 0x33) * std::f32::consts::TAU;
    for k in 0..BITS {
        if out.len() >= cap {
            return;
        }
        let a = spin + k as f32 * std::f32::consts::TAU / BITS as f32;
        let dir = [0, 1, 2].map(|i| right[i] * a.cos() + up[i] * a.sin());
        let vel = [0, 1, 2].map(|i| BURST * dir[i] + AWAY * b.along[i]);
        let threshold = (k as f32 + 0.5) / BITS as f32;
        out.push(Voxel::thrown(end, vel, t, BIT_SECS, threshold, 4.0, width(b.radius, 1.0) * 0.6, pale));
    }
    // The joints, from the end back to the tail.
    for k in 0..JOINTS {
        if out.len() >= cap {
            return;
        }
        let f = k as f32 / (JOINTS - 1) as f32;
        let side = across(b, k);
        let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
        let kick = sign * KICK * (1.0 - 0.5 * f) * (0.85 + 0.3 * r(k, 0x11));
        let away = AWAY * (0.8 + 0.4 * r(k, 0x55));
        let vel = [0, 1, 2].map(|i| kick * side[i] + away * b.along[i] + if i == 1 { LIFT } else { 0.0 });
        // The tail is drawn darker, as the beam was (see `hold_tone`).
        let shade = crate::hold_tone::shade(1 + k * 11 / (JOINTS - 1), 12);
        let threshold = (((k * 4) % JOINTS) as f32 + 0.5) / JOINTS as f32;
        let wait = RIPPLE * f;
        let secs = wait + FLY * (0.8 + 0.2 * threshold);
        let v = Voxel::thrown(b.joints[k], vel, t, secs, threshold, 2.5, width(b.radius, joint_u(k)), b.colour.map(|c| c * shade));
        out.push(v.waiting(wait));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Instance, Scene};
    use crate::mesh::MeshId;

    /// A hold that climbed up the view, a little to the right, and ended at the top.
    fn beam() -> Beam {
        let along = math::normalize([0.5, 0.0, -6.0]);
        let joints = std::array::from_fn(|k| {
            let u = joint_u(k);
            [0.3 + 0.2 * u, 0.6 + 2.0 * u, -6.0]
        });
        Beam { joints, along, radius: 0.3, colour: [0.1, 0.8, 1.0], seed: 5 }
    }

    fn drawn(v: &Voxel, t: f64) -> Option<Instance> {
        let mut s = Scene::default();
        v.draw(t, &mut s);
        s.lists[MeshId::Cube as usize].first().copied()
    }

    fn at(v: &Voxel, t: f64) -> [f32; 3] {
        let p = drawn(v, t).expect("still there").pos;
        [p[0], p[1], p[2]]
    }

    fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
        (0..3).map(|i| a[i] * b[i]).sum()
    }

    #[test]
    fn the_joints_start_on_the_path_and_the_end_breaks_first() {
        let b = beam();
        let mut v = Vec::new();
        unravel(&mut v, 512, &b, 1.0);
        assert_eq!(v.len(), VOXELS);
        // Every joint starts where the beam was, and the bits on its end.
        for (k, x) in v[BITS..].iter().enumerate() {
            assert_eq!(at(x, 1.0), b.joints[k]);
        }
        for x in &v[..BITS] {
            assert_eq!(at(x, 1.0), b.joints[0]);
        }
        // The break runs back down the body: each joint still hangs when
        // the one before it already flies.
        for k in 1..JOINTS {
            let t = 1.0 + f64::from(RIPPLE) * k as f64 / (JOINTS - 1) as f64 - 0.005;
            let moved = |j: usize| sub(at(&v[BITS + j], t), b.joints[j]);
            assert!(moved(k - 1).iter().any(|d| d.abs() > 1e-3), "joint {} lets go before {k}", k - 1);
            assert_eq!(moved(k), [0.0; 3], "joint {k} still hangs at {t}");
        }
    }

    #[test]
    fn the_joints_kick_to_alternate_sides_and_the_end_hardest() {
        let b = beam();
        let mut v = Vec::new();
        unravel(&mut v, 512, &b, 0.0);
        // A step after each lets go, measured across the path.
        let kick = |k: usize| {
            let t0 = f64::from(RIPPLE) * k as f64 / (JOINTS - 1) as f64;
            dot(sub(at(&v[BITS + k], t0 + 0.06), b.joints[k]), across(&b, k))
        };
        for k in 0..JOINTS {
            let s = kick(k);
            assert!(s.abs() > 0.04, "joint {k} kicks out: {s}");
            if k > 0 {
                assert!(s * kick(k - 1) < 0.0, "joints {} and {k} go to opposite sides", k - 1);
            }
        }
        assert!(kick(0).abs() > kick(JOINTS - 1).abs() * 1.3, "the end kicks hardest");
        // The path climbed the view, so the joints kick out to its sides.
        assert!(across(&b, 4)[0].abs() > 0.9, "{:?}", across(&b, 4));
    }

    #[test]
    fn nothing_flies_at_the_eye_and_all_is_gone_within_a_hits_life() {
        let b = beam();
        let mut v = Vec::new();
        unravel(&mut v, 512, &b, 3.0);
        for i in 0..=50 {
            let t = 3.0 + f64::from(i) * 0.01;
            for x in v.iter().filter(|x| x.live(t)) {
                let start = at(x, 3.0);
                assert!(dot(sub(at(x, t), start), b.along) >= -1e-4, "towards the eye at {t}");
            }
        }
        assert!(RIPPLE + FLY <= super::super::MAX_SECS && BIT_SECS <= super::super::MAX_SECS);
        assert!(v.iter().all(|x| x.live(3.0) && !x.live(3.0 + f64::from(super::super::MAX_SECS))));
        // The end's bits go out first.
        assert!(v[..BITS].iter().all(|x| !x.live(3.0 + f64::from(BIT_SECS))));
        assert!(v[BITS..].iter().all(|x| x.live(3.0 + f64::from(BIT_SECS))));
    }

    #[test]
    fn colours_widths_a_still_hold_and_the_cap() {
        let b = beam();
        let mut v = Vec::new();
        unravel(&mut v, 512, &b, 0.0);
        let c = |x: &Voxel| drawn(x, 0.0).expect("drawn").color;
        // The end's bits are paler than the beam, the tail darker than its end.
        assert!(c(&v[0])[0] > b.colour[0] + 0.3);
        let (head, tail) = (c(&v[BITS]), c(&v[VOXELS - 1]));
        assert_eq!(head[..3], b.colour[..]);
        assert!(tail[1] < head[1] * 0.7, "{tail:?} {head:?}");
        // Joints are the beam's own width there: thicker towards the tail.
        let w = |x: &Voxel| drawn(x, 0.0).expect("drawn").scale[0];
        assert!(w(&v[VOXELS - 1]) > w(&v[BITS]));
        assert!((w(&v[BITS]) - width(b.radius, 1.0)).abs() < 1e-5, "the end lets go at once");
        assert!((w(&v[BITS + 1]) - width(b.radius, joint_u(1)) * 1.15).abs() < 1e-5, "a hanging joint swells like a hit-stop");
        // A hold that never moved still comes apart across the view.
        let still = Beam { joints: [b.joints[0]; JOINTS], ..b };
        let mut v = Vec::new();
        unravel(&mut v, 512, &still, 0.0);
        assert_eq!(v.len(), VOXELS);
        assert!((0..JOINTS).all(|k| finite(across(&still, k)) && across(&still, k)[1].abs() < 1e-3));
        // The cap holds.
        let mut full = vec![v[0]; 505];
        unravel(&mut full, 512, &b, 0.0);
        assert_eq!(full.len(), 512);
    }
}
