//! Conservative multiview culling before uploading ride instances.
use crate::{
    game::Ground,
    math::Mat4,
    mesh::{MeshSet, Vertex},
    terrain::Piece,
};

#[cfg_attr(test, derive(Clone))]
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
    enclose(vertices.iter().map(|v| v.pos))
}

fn enclose(points: impl Iterator<Item = [f32; 3]>) -> Bounds {
    // Include the optional back faces too. Roll in terrain.vert rotates
    // about local Z, so one swept XY bound covers every wheel angle.
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for point in points {
        for i in 0..3 {
            lo[i] = lo[i].min(point[i]);
            hi[i] = hi[i].max(point[i]);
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
#[derive(Clone, Copy)]
struct Face {
    lo: [i8; 3],
    hi: [i8; 3],
}

impl Face {
    // Round outwards to half metres. If a future asset exceeds the
    // signed byte range, keep that face unconditionally.
    fn pack(b: &Bounds) -> Self {
        if b.lo.iter().any(|&x| x < -64.) || b.hi.iter().any(|&x| x > 63.5) {
            return Self {
                lo: [1; 3],
                hi: [0; 3],
            };
        }
        Self {
            lo: b.lo.map(|x| (x * 2.).floor() as i8),
            hi: b.hi.map(|x| (x * 2.).ceil() as i8),
        }
    }

    fn unpack(self, radius: f32) -> Bounds {
        Bounds {
            lo: self.lo.map(|x| f32::from(x) * 0.5),
            hi: self.hi.map(|x| f32::from(x) * 0.5),
            radius,
        }
    }
}

// Eight adjacent blocks usually share a side of the frustum. Keep
// their bounds separate so a rejected group never touches face data.
const GROUP: usize = 8;

#[cfg(test)]
thread_local! {
    static PLANE_TESTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static BLOCK_TESTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub struct Partition {
    groups: Vec<Bounds>,
    blocks: Vec<Block>,
}

#[cfg_attr(test, derive(Clone))]
struct Block {
    bounds: Bounds,
    faces: [Face; BLOCK / FACE],
}

impl Partition {
    fn new(blocks: Vec<Block>) -> Self {
        // The two opposite corners carry every axis extremum. Reuse
        // those instead of streaming all the terrain vertices again.
        let groups = blocks
            .chunks(GROUP)
            .map(|chunk| enclose(chunk.iter().flat_map(|b| [b.bounds.lo, b.bounds.hi])))
            .collect();
        Self { groups, blocks }
    }
}

pub fn blocks(mesh: &MeshSet) -> Vec<Partition> {
    mesh.ground
        .iter()
        .take(2 * crate::terrain::THEMES * crate::terrain::PIECES)
        .map(|p| {
            let vertices = &mesh.vertices[p.first as usize..(p.first + p.all) as usize];
            Partition::new(
                vertices
                    .chunks(BLOCK)
                    .map(|v| {
                        let bounds = measure(v);
                        let mut faces = [Face::pack(&bounds); BLOCK / FACE];
                        for (slot, quad) in faces.iter_mut().zip(v.chunks(FACE)) {
                            *slot = Face::pack(&measure(quad));
                        }
                        Block { bounds, faces }
                    })
                    .collect(),
            )
        })
        .collect()
}

#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Draw {
    pub piece: u16,
    pub first: u32,
    pub count: u32,
    pub at: u32,
    pub instances: u32,
}

const ALL_PLANES: u32 = 0b11111;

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
        blocks: Option<&Partition>,
    ) -> bool {
        let count = if g.behind { p.all } else { p.ahead };
        let start = draws.len();
        if let Some(blocks) = blocks {
            let mut emit = |first, end| {
                if draws.len() > start {
                    let prev = draws.last_mut().unwrap();
                    // A shorter gap doesn't warrant a separate Vulkan draw.
                    if prev.first + prev.count + (BLOCK as u32) > first || *extra == 0 {
                        prev.count = end - prev.first;
                        return;
                    }
                    *extra -= 1;
                }
                draws.push(Draw {
                    piece: g.piece,
                    first,
                    count: end - first,
                    at,
                    instances: 1,
                });
            };
            for (group, (bounds, chunk)) in blocks
                .groups
                .iter()
                .zip(blocks.blocks.chunks(GROUP))
                .enumerate()
            {
                let base = (group * GROUP * BLOCK) as u32;
                if base >= count {
                    break;
                }
                let group_mask = self.edge_mask(bounds, g, ALL_PLANES);
                if group_mask == 0 {
                    emit(
                        p.first + base,
                        p.first + count.min(base + (GROUP * BLOCK) as u32),
                    );
                    continue;
                }
                if !self.intersects(bounds, g) {
                    continue;
                }
                for (i, b) in chunk.iter().enumerate() {
                    let offset = base + (i * BLOCK) as u32;
                    if offset >= count {
                        break;
                    }
                    #[cfg(test)]
                    BLOCK_TESTS.set(BLOCK_TESTS.get() + 1);
                    if !self.intersects(&b.bounds, g) {
                        continue;
                    }
                    let len = BLOCK.min((count - offset) as usize).div_ceil(FACE);
                    let faces = &b.faces[..len];
                    let mask = self.edge_mask(&b.bounds, g, group_mask);
                    if mask == 0 {
                        emit(p.first + offset, p.first + count.min(offset + BLOCK as u32));
                        continue;
                    }
                    let visible = |f: &Face| self.face_visible(f, &b.bounds, g, mask);
                    let Some(lo) = faces.iter().position(visible) else {
                        continue;
                    };
                    let hi = faces.iter().rposition(visible).unwrap();
                    let first = p.first + offset + (lo * FACE) as u32;
                    let end = p.first + (offset + ((hi + 1) * FACE) as u32).min(count);
                    emit(first, end);
                }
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
            piece: g.piece,
            first: p.first,
            count,
            at,
            instances: 1,
        });
        true
    }

    // Children inherit only the left-eye planes that might reject them.
    // This also holds for the packed faces: packing
    // rounds outwards, so even the packed support reaches at least the
    // block minimum. Zero accepts the whole range, including partial blocks.
    fn edge_mask(&self, b: &Bounds, g: &Ground, mut parent: u32) -> u32 {
        if g.inst.color[3] != 0. {
            return ALL_PLANES;
        }
        let mut mask = 0;
        while parent != 0 {
            let j = parent.trailing_zeros() as usize;
            parent &= parent - 1;
            let p = self.0[0][j];
            #[cfg(test)]
            PLANE_TESTS.set(PLANE_TESTS.get() + 1);
            let min = |i: usize| p[i] * (g.inst.pos[i] + if p[i] < 0. { b.hi[i] } else { b.lo[i] });
            mask |= u32::from(min(0) + min(1) + min(2) + p[3] < 0.) << j;
        }
        mask
    }

    fn face_visible(&self, f: &Face, b: &Bounds, g: &Ground, mut mask: u32) -> bool {
        if f.lo[0] > f.hi[0] {
            return true;
        }
        if g.inst.color[3] != 0. {
            return self.intersects(&f.unpack(b.radius), g);
        }
        let rejects = |p: &[f32; 4]| {
            #[cfg(test)]
            PLANE_TESTS.set(PLANE_TESTS.get() + 1);
            let max = |i: usize| {
                p[i] * (g.inst.pos[i] + 0.5 * f32::from(if p[i] < 0. { f.lo[i] } else { f.hi[i] }))
            };
            max(0) + max(1) + max(2) + p[3] < -0.01
        };
        while mask != 0 {
            let edge = mask.trailing_zeros() as usize;
            if rejects(&self.0[0][edge]) {
                // Try the matching edge first. Asymmetric frusta can
                // still reject on different planes near a corner.
                return !rejects(&self.0[1][edge]) && !self.0[1].iter().any(rejects);
            }
            mask &= mask - 1;
        }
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
                #[cfg(test)]
                PLANE_TESTS.set(PLANE_TESTS.get() + 1);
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
        let bytes: usize = blocks
            .iter()
            .map(|v| {
                std::mem::size_of_val(v.blocks.as_slice())
                    + std::mem::size_of_val(v.groups.as_slice())
            })
            .sum();
        assert!(bytes <= 1_500_000, "{bytes} bytes of ride blocks");
        PLANE_TESTS.set(0);
        BLOCK_TESTS.set(0);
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
                                    blocks.get(piece as usize),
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
        // Count all levels, including the cost of building plane masks.
        let planes = PLANE_TESTS.get();
        assert!(planes <= THEMES * 128 * 3500, "{planes} plane tests");
        let tested = BLOCK_TESTS.get();
        // 143 per view, down from at least 304 before grouping.
        assert!(
            tested <= THEMES * 128 * 165,
            "{tested} detailed block tests"
        );
        // With edge trimming: 77% submitted, 12.4 draws (formerly 87%, 12.9).
        assert!(total * 100 <= land[1] * 80, "{total} of {}", land[1]);
        assert!(calls <= THEMES * 128 * 14, "{calls}");
        assert!(land[1] * 100 <= land[0] * 90, "{land:?}");
        assert!(movers[1] * 100 <= movers[0] * 75, "{movers:?}");
    }

    #[test]
    fn groups_preserve_the_flat_stereo_draw_list() {
        let mesh = MeshSet::build();
        let partitions = blocks(&mesh);
        let mut fast = Vec::new();
        let mut flat = Vec::new();
        for (i, part) in partitions.iter().enumerate() {
            // A straddling parent always descends into the old block scan.
            let reference = Partition {
                blocks: part.blocks.clone(),
                groups: vec![
                    Bounds {
                        lo: [-1000.; 3],
                        hi: [1000.; 3],
                        radius: 2000.
                    };
                    part.groups.len()
                ],
            };
            for yaw in [0., -0.9, 0.55, 2.8] {
                let q = quat_axis_angle([0., 1., 0.], yaw);
                let stereo = Stereo::new(&[-1., 1.].map(|side| {
                    let shift = side * 0.09;
                    mul(
                        &projection(-0.82 + shift, 0.82 + shift, 0.77, -0.87),
                        &view(q, [0.4 + side * 0.032, 1.25, 0.1]),
                    )
                }));
                for z in [-72., -48., -27., -13., 0., 12.] {
                    let mut g = Ground {
                        piece: i as u16,
                        behind: z > -27.,
                        inst: Instance::default(),
                    };
                    g.inst.pos[2] = z;
                    // Compare inherited masks with the original full stereo
                    // test, even for faces the two end scans never visit.
                    for (group, chunk) in part.groups.iter().zip(part.blocks.chunks(GROUP)) {
                        let parent = stereo.edge_mask(group, &g, ALL_PLANES);
                        for b in chunk {
                            let mask = stereo.edge_mask(&b.bounds, &g, parent);
                            for f in &b.faces {
                                let full = f.lo[0] > f.hi[0]
                                    || stereo.intersects(&f.unpack(b.bounds.radius), &g);
                                assert_eq!(
                                    stereo.face_visible(f, &b.bounds, &g, mask),
                                    full,
                                    "piece {i}, yaw {yaw}, z {z}"
                                );
                            }
                        }
                    }
                    fast.clear();
                    flat.clear();
                    for (draws, tree) in [(&mut fast, part), (&mut flat, &reference)] {
                        let mut extra = EXTRA;
                        stereo.append(draws, &mut extra, 3, &g, mesh.ground[i], Some(tree));
                    }
                    assert_eq!(fast, flat, "piece {i}, yaw {yaw}, z {z}");
                }
            }
        }
    }

    #[test]
    fn trimmed_block_keeps_both_eye_edges_and_bridges_the_gap() {
        let eyes = [-0.04, 0.04].map(|x| {
            mul(
                &projection(-0.8, 0.8, 0.8, -0.8),
                &view(QUAT_ID, [x, 0., 0.]),
            )
        });
        let point = |x| Bounds {
            lo: [x, 0., -1.],
            hi: [x, 0., -1.],
            radius: 5.,
        };
        let mut faces = [Face::pack(&point(4.)); BLOCK / FACE];
        faces[1] = Face::pack(&point(-1.01));
        faces[4] = Face::pack(&point(1.01));
        faces[6] = Face::pack(&point(90.));
        let block = Block {
            bounds: Bounds {
                lo: point(-2.).lo,
                hi: point(90.).hi,
                radius: 90.,
            },
            faces,
        };
        let partition = Partition::new(vec![block]);
        let mut g = Ground {
            piece: 0,
            behind: false,
            inst: Instance::default(),
        };
        let p = Piece {
            first: 12,
            ahead: 36,
            all: 48,
        };
        let mut extra = EXTRA;
        for (behind, count) in [(false, 24), (true, 36)] {
            g.behind = behind;
            let mut draws = Vec::new();
            assert!(Stereo::new(&eyes).append(&mut draws, &mut extra, 0, &g, p, Some(&partition)));
            assert_eq!(draws.len(), 1);
            assert_eq!((draws[0].first, draws[0].count), (18, count));
        }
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
                    faces: [Face::pack(&bounds); BLOCK / FACE],
                    bounds,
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
        let blocks = Partition::new(blocks);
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
