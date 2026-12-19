//! Conservative multiview culling before uploading ride instances.
use crate::{
    game::Ground,
    math::Mat4,
    mesh::{MeshSet, Vertex},
    terrain::Piece,
};

#[derive(Clone, Copy)]
pub struct Bounds {
    lo: [f32; 3],
    hi: [f32; 3],
    radius: f32,
}

pub fn bounds(mesh: &MeshSet) -> Vec<Bounds> {
    mesh.ground
        .iter()
        .map(|p| {
            let v = &mesh.vertices[p.first as usize..(p.first + p.all) as usize];
            measure(v)
        })
        .collect()
}

fn measure(vertices: &[Vertex]) -> Bounds {
    // Include the optional back faces too. Roll in terrain.vert rotates
    // about local Z, so one swept XY bound covers every wheel angle.
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for v in vertices {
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
}

// Keep contiguous triangle runs in their original depth-tie order.
const BLOCK: usize = 96;
pub const EXTRA: usize = 16;

// Terrain emits six consecutive corners per quad. Only probe the
// ends of surviving blocks, keeping depth ties in submission order.
const FACE: usize = 6;
pub struct Block {
    bounds: Bounds,
    faces: [Bounds; BLOCK / FACE],
}

pub fn blocks(mesh: &MeshSet) -> Vec<Vec<Block>> {
    mesh.ground
        .iter()
        .take(2 * crate::terrain::THEMES * crate::terrain::PIECES)
        .map(|p| {
            mesh.vertices[p.first as usize..(p.first + p.all) as usize]
                .chunks(BLOCK)
                .map(|v| {
                    let bounds = measure(v);
                    let mut faces = [bounds; BLOCK / FACE];
                    for (slot, quad) in faces.iter_mut().zip(v.chunks(FACE)) {
                        *slot = measure(quad);
                    }
                    Block { bounds, faces }
                })
                .collect()
        })
        .collect()
}

pub struct Draw {
    pub first: u32,
    pub count: u32,
    pub at: u32,
    pub instances: u32,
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
        self.intersects(b, g)
    }

    // One upload per surviving piece. Once the split budget runs out,
    // bridge any further invisible gaps with the original triangles.
    pub fn append(
        &self,
        draws: &mut Vec<Draw>,
        extra: &mut usize,
        at: u32,
        g: &Ground,
        p: Piece,
        blocks: Option<&[Block]>,
    ) -> bool {
        let count = if g.behind { p.all } else { p.ahead };
        let start = draws.len();
        if let Some(blocks) = blocks {
            for (i, b) in blocks.iter().enumerate() {
                let offset = (i * BLOCK) as u32;
                if offset >= count {
                    break;
                }
                if !self.intersects(&b.bounds, g) {
                    continue;
                }
                let len = BLOCK.min((count - offset) as usize).div_ceil(FACE);
                let faces = &b.faces[..len];
                let Some(lo) = faces.iter().position(|f| self.intersects(f, g)) else {
                    continue;
                };
                let hi = faces.iter().rposition(|f| self.intersects(f, g)).unwrap();
                let first = p.first + offset + (lo * FACE) as u32;
                let end = p.first + (offset + ((hi + 1) * FACE) as u32).min(count);
                if draws.len() > start {
                    let prev = draws.last_mut().unwrap();
                    // A shorter gap doesn't warrant a separate Vulkan draw.
                    if prev.first + prev.count + (BLOCK as u32) > first || *extra == 0 {
                        prev.count = end - prev.first;
                        continue;
                    }
                    *extra -= 1;
                }
                draws.push(Draw {
                    first,
                    count: end - first,
                    at,
                    instances: 1,
                });
            }
            return draws.len() > start;
        }
        // Moving pieces stay whole so consecutive copies still instance.
        if let Some(last) = draws.last_mut() {
            if last.first == p.first && last.count == count && last.at + last.instances == at {
                last.instances += 1;
                return true;
            }
        }
        draws.push(Draw {
            first: p.first,
            count,
            at,
            instances: 1,
        });
        true
    }

    fn intersects(&self, b: &Bounds, g: &Ground) -> bool {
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
        let blocks = blocks(&mesh);
        let mut total = 0u64;
        let mut calls = 0;
        let mut draws = Vec::new();
        let mut counts = [[0u64; 2]; 2];
        for theme in 0..THEMES as u8 {
            for step in 0..128 {
                draws.clear();
                let mut extra = EXTRA;
                let beat = step as f64 / 4.;
                let mut tally =
                    |kind: usize, piece: u16, behind: bool, pos: [f32; 3], roll: f32| {
                        let mut inst = Instance::default();
                        inst.pos[..3].copy_from_slice(&pos);
                        inst.color[3] = roll;
                        let p = mesh.ground[piece as usize];
                        let n = u64::from(if behind { p.all } else { p.ahead });
                        counts[kind][0] += n;
                        let g = Ground {
                            piece,
                            behind,
                            inst,
                        };
                        if stereo.visible(&boxes, &g) {
                            counts[kind][1] += n;
                            if kind == 0 {
                                stereo.append(
                                    &mut draws,
                                    &mut extra,
                                    0,
                                    &g,
                                    p,
                                    blocks.get(piece as usize).map(Vec::as_slice),
                                );
                            }
                        }
                    };
                for l in laid(theme, beat) {
                    tally(0, l.for_drop(), l.behind, [0., 0., l.z], 0.);
                }
                movers(theme, beat, |m| tally(1, m.piece, true, m.pos, m.roll));
                total += draws.iter().map(|d| u64::from(d.count)).sum::<u64>();
                calls += draws.len();
            }
        }
        let [land, movers] = counts;
        // With edge trimming: 77% submitted, 12.4 draws (formerly 87%, 12.9).
        assert!(total * 100 <= land[1] * 80, "{total} of {}", land[1]);
        assert!(calls <= THEMES * 128 * 14, "{calls}");
        assert!(land[1] * 100 <= land[0] * 90, "{land:?}");
        assert!(movers[1] * 100 <= movers[0] * 75, "{movers:?}");
    }

    #[test]
    fn split_ranges_keep_instance_and_clip_the_last_block() {
        let stereo = Stereo::new(&[projection(-0.8, 0.8, 0.8, -0.8); 2]);
        let blocks: Vec<_> = (0..7)
            .map(|i| {
                let v = [if i % 2 == 0 { 0. } else { 10. }, 0., -1.];
                let bounds = Bounds {
                    lo: v,
                    hi: v,
                    radius: 10.,
                };
                Block {
                    bounds,
                    faces: [bounds; BLOCK / FACE],
                }
            })
            .collect();
        let mut g = Ground {
            piece: 0,
            behind: false,
            inst: Instance::default(),
        };
        let b = BLOCK as u32;
        let p = Piece {
            first: 30,
            ahead: 4 * b + 6,
            all: 6 * b + 12,
        };
        let mut draws = Vec::new();
        let mut extra = 1;
        assert!(stereo.append(&mut draws, &mut extra, 7, &g, p, Some(&blocks)));
        let ranges = |ds: &[Draw]| {
            ds.iter()
                .map(|d| (d.first, d.count, d.at, d.instances))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ranges(&draws),
            [(30, b, 7, 1), (30 + 2 * b, 2 * b + 6, 7, 1)]
        );
        g.behind = true;
        draws.clear();
        assert!(stereo.append(&mut draws, &mut extra, 8, &g, p, Some(&blocks)));
        assert_eq!(ranges(&draws), [(30, p.all, 8, 1)]);
        draws.clear();
        for at in 9..12 {
            assert!(stereo.append(&mut draws, &mut extra, at, &g, p, None));
        }
        assert_eq!(ranges(&draws), [(30, p.all, 9, 3)]);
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
