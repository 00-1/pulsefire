//! Conservative multiview culling before uploading ride instances.
use crate::{game::Ground, math::Mat4, mesh::MeshSet};

pub struct Bounds {
    lo: [f32; 3],
    hi: [f32; 3],
    radius: f32,
}

pub fn bounds(mesh: &MeshSet) -> Vec<Bounds> {
    mesh.ground
        .iter()
        .map(|p| {
            // Include the optional back faces too. Roll in terrain.vert rotates
            // about local Z, so one swept XY bound covers every wheel angle.
            let mut lo = [f32::INFINITY; 3];
            let mut hi = [f32::NEG_INFINITY; 3];
            for v in &mesh.vertices[p.first as usize..(p.first + p.all) as usize] {
                for i in 0..3 {
                    lo[i] = lo[i].min(v.pos[i]);
                    hi[i] = hi[i].max(v.pos[i]);
                }
            }
            let extent = |i: usize| lo[i].abs().max(hi[i].abs());
            Bounds {
                lo,
                hi,
                radius: extent(0).hypot(extent(1)),
            }
        })
        .collect()
}

pub struct Stereo([[[f32; 4]; 5]; 2]);

impl Stereo {
    pub fn new(eyes: &[Mat4; 2]) -> Self {
        // Vulkan clip inequalities w +/- x,y and w - z (reverse-Z near).
        // Infinite far. Each matrix is column-major.
        Self(eyes.map(|m| {
            [(0, 1.), (0, -1.), (1, 1.), (1, -1.), (2, -1.)]
                .map(|(row, s)| m.map(|c| c[3] + s * c[row]))
        }))
    }

    pub fn visible(&self, boxes: &[Bounds], g: &Ground) -> bool {
        let Some(b) = boxes.get(g.piece as usize) else {
            return false;
        };
        let (mut lo, mut hi) = (b.lo, b.hi);
        if g.inst.color[3] != 0.0 {
            lo[..2].fill(-b.radius);
            hi[..2].fill(b.radius);
        }
        for i in 0..3 {
            lo[i] += g.inst.pos[i];
            hi[i] += g.inst.pos[i];
        }
        // Only reject if each eye has a plane excluding the entire box.
        // Leave slack for GPU transform rounding at the edge.
        self.0.iter().any(|planes| {
            !planes.iter().any(|p| {
                let support = |i: usize| p[i] * if p[i] < 0. { lo[i] } else { hi[i] };
                support(0) + support(1) + support(2) + p[3] < -0.01
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{game::Instance, math::*, terrain::*};

    #[test]
    fn forward_ride_budget() {
        let mesh = MeshSet::build();
        let boxes = bounds(&mesh);
        let eyes = [-0.032, 0.032].map(|x| {
            mul(
                &projection(-0.95, 0.95, 0.95, -0.95),
                &view(QUAT_ID, [x, 1.6, 0.]),
            )
        });
        let stereo = Stereo::new(&eyes);
        let mut counts = [[0u64; 2]; 2];
        for theme in 0..THEMES as u8 {
            for step in 0..128 {
                let beat = step as f64 / 4.;
                let mut tally =
                    |kind: usize, piece: u16, behind: bool, pos: [f32; 3], roll: f32| {
                        let mut inst = Instance::default();
                        inst.pos[..3].copy_from_slice(&pos);
                        inst.color[3] = roll;
                        let p = mesh.ground[piece as usize];
                        let n = u64::from(if behind { p.all } else { p.ahead });
                        counts[kind][0] += n;
                        if stereo.visible(
                            &boxes,
                            &Ground {
                                piece,
                                behind,
                                inst,
                            },
                        ) {
                            counts[kind][1] += n;
                        }
                    };
                for l in laid(theme, beat) {
                    tally(0, l.for_drop(), l.behind, [0., 0., l.z], 0.);
                }
                movers(theme, beat, |m| tally(1, m.piece, true, m.pos, m.roll));
            }
        }
        let [land, movers] = counts;
        assert!(land[1] * 100 <= land[0] * 90, "{land:?}");
        assert!(movers[1] * 100 <= movers[0] * 75, "{movers:?}");
    }

    #[test]
    fn either_eye_and_swept_roll_keep_the_draw() {
        let boxes = [Bounds {
            lo: [-0.01; 3],
            hi: [0.01; 3],
            radius: 0.015,
        }];
        let eyes = [-0.04, 0.04].map(|x| {
            mul(
                &projection(-0.8, 0.8, 0.8, -0.8),
                &view(QUAT_ID, [x, 0., 0.]),
            )
        });
        let mut g = Ground {
            piece: 0,
            behind: true,
            inst: Instance::default(),
        };
        for side in [-1., 1.] {
            g.inst.pos = [side * 0.8f32.tan(), 0., -1., 0.];
            let seen = eyes.map(|eye| Stereo::new(&[eye; 2]).visible(&boxes, &g));
            assert_ne!(seen[0], seen[1]);
            assert!(Stereo::new(&eyes).visible(&boxes, &g));
        }
        let bar = [Bounds {
            lo: [-0.01, -2., 0.],
            hi: [0.01, 2., 0.],
            radius: 2.01,
        }];
        g.inst.pos = [2., 0., -1., 0.];
        assert!(!Stereo::new(&eyes).visible(&bar, &g));
        g.inst.color[3] = std::f32::consts::FRAC_PI_2;
        assert!(Stereo::new(&eyes).visible(&bar, &g));
    }
}
