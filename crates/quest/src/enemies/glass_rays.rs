//! Glasswork's rays. Each half includes the centre column. Bright, stepped
//! edges echo the spires, leaving the biggest patch for the hand colour.

use crate::math::{self, Quat};
use std::f32::consts::PI;

// Diamond back, bright keel and a forked tail.
pub(super) const SKATE: &[&str] = &[
    "....t", "...bb", "..bbh", ".bdhb", "tbddb", ".bbbb", "..bbt", "...bb", "...t.", "..tt.",
];

// Raised tips, a single band across the eyes and one trailing barb.
pub(super) const STINGRAY: &[&str] = &[
    "t....", "tb.bb", "tbbbb", "bdddd", "bdhbd", ".bbbb", "..sss", "....t", "....t", "....h",
];

// The two open horns point ahead of the eyes.
pub(super) const MANTA: &[&str] = &["..t..", "..b..", ".bbbb", "bdhbb", "bddbb", ".bbbt", "..bbb", "...ss", "....t"];

// The heavy ray's eyes sit above its first plate. Three crystal spires
// make the same silhouette recognisable on the giant in the last drop.
pub(super) const CROWN: &[&str] = &[
    "....h", ".t..t", ".tbbt", "bdhbb", "bddbt", "bbbbb", ".bbbb", "..sss", "..t.t", "..t.t",
];

pub(super) const SAIL: &[&str] = &["tttth", "bbbb.", "bbs..", "ss..."];

/// The tips bottom out together on the beat. On the way up they sweep
/// back in depth, then spread for the next downstroke. The mirrored
/// rotation keeps both fins behind the ring even on the return stroke.
pub(super) fn glide(beat: Option<f64>, rate: f64, side: f32) -> Quat {
    let (lift, sweep) = beat.map_or((0.0, 0.0), |b| {
        let (s, c) = super::turn(b * rate).sin_cos();
        (-0.55 * c, 0.34 * (1.0 + s))
    });
    let yaw = if side > 0.0 { sweep } else { PI - sweep };
    math::quat_mul(
        math::quat_axis_angle([0.0, 0.0, 1.0], side * lift),
        math::quat_axis_angle([0.0, 1.0, 0.0], yaw),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enemies::{self, Species, Stance};
    use crate::game::Scene;
    use crate::mesh::BASE_MESHES;

    #[test]
    fn fins_clear_the_timing_ring_and_side_marks_through_the_stroke() {
        let meshes = enemies::meshes();
        let fin = enemies::SPECIES + enemies::SAIL;
        let mut scene = Scene::default();
        for species in [Species::Manta, Species::CrownRay] {
            // Also cover the resting pose used by Reduce Motion.
            for beat in (0..128).map(|k| Some(f64::from(k) / 64.0)).chain([None]) {
                scene.clear();
                enemies::draw(
                    &mut scene,
                    species,
                    &Stance {
                        pos: [0.0; 3],
                        face: math::QUAT_ID,
                        size: 1.0,
                        body: [1.0; 3],
                        trim: [0.0; 3],
                        glow: 1.0,
                        beat,
                        id: 3,
                    },
                );
                assert_eq!(scene.len(), 3);
                let fins = &scene.lists[BASE_MESHES + fin];
                assert_eq!(fins.len(), 2);
                for f in fins {
                    for v in &meshes[fin] {
                        let p = math::quat_rotate(f.rot, v.pos);
                        assert!(p[2] + f.pos[2] < 0.0, "ring in front");
                        // The bar's inner edge is at 1.55 - 0.13 radii.
                        assert!((p[0] + f.pos[0]).abs() < 1.4, "{species:?} at {beat:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn fins_mirror_and_recover_in_depth_on_the_upstroke() {
        for period in [1.0, 2.0] {
            let tip = |side, phase| math::quat_rotate(glide(Some(phase * period), 1.0 / period, side), [5.0, 0.0, 0.0]);
            let [down, rise, up, fall] = [0.0, 0.25, 0.5, 0.75].map(|phase| tip(1.0, phase));
            assert!(down[1] < -2.0 && up[1] > 2.0 && rise[2] < fall[2] - 2.0);
            assert_eq!(down, tip(1.0, 1.0));
            for phase in [0.0, 0.25, 0.5, 0.75] {
                let [x, y, z] = tip(-1.0, phase);
                let other = tip(1.0, phase);
                assert!((x + other[0]).abs() + (y - other[1]).abs() + (z - other[2]).abs() < 1e-5);
            }
        }
    }
}
