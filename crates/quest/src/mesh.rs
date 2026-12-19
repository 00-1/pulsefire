//! Procedural low-poly meshes (flat-shaded, CPU-generated once at start).
//! All meshes share one vertex buffer; `MeshId` indexes draw ranges.

#[cfg(any(test, target_os = "android", feature = "desktop"))]
pub(crate) mod upload;

use crate::enemies;
use crate::terrain::{self, Piece};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub nrm: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MeshId {
    /// Unit cube, side 1, centred.
    Cube = 0,
    /// Ball of voxels, radius about 1 (targets).
    Gem = 1,
    /// Flat ring in the XY plane facing +Z, outer radius 1, inner 0.86.
    Ring = 2,
    /// Octahedron of voxels, radius about 1 (mines, crystals).
    Spike = 3,
    /// Sky dome around both eyes at infinity; one instance, filled by
    /// `game::sky`. Drawn after the opaque meshes, where nothing covers it.
    Sky = 4,
    /// Additive soft disc in the XY plane, radius 1 (halos, flashes, stars).
    Glow = 5,
    /// Additive soft strip, x in -1..1 (fades to the sides and ends), z length 1.
    Beam = 6,
    /// Additive soft ring in the XY plane, outer radius 1, seen from both
    /// sides. For rings that fade: a solid [`MeshId::Ring`] only dims to black.
    Shock = 7,
    /// Unit square in the XY plane facing +Z: a pixel, where a cube's other
    /// five sides would not be seen (a sixth of the vertices).
    Tile = 8,
}

/// Meshes named by [`MeshId`]; the enemies' follow (`enemies::meshes`).
pub const BASE_MESHES: usize = 9;
pub const MESH_COUNT: usize = BASE_MESHES + enemies::ENEMY_MESHES;

/// Corners of the [`MeshId::Glow`] disc; the falloff ends inside its edges.
const GLOW_SIDES: usize = 12;

/// Whether mesh list `mesh` is drawn by the additive glow pass.
pub fn is_glow(mesh: usize) -> bool {
    mesh == MeshId::Glow as usize || mesh == MeshId::Beam as usize || mesh == MeshId::Shock as usize
}

/// [`MeshId::Beam`] z where its ends start to fade.
const STRIP_FADE: f32 = 0.44;

/// `MeshId::Ring` inner radius (outer radius 1).
pub const RING_INNER: f32 = 0.86;

/// [`MeshId::Shock`] inner radius; its soft edges make it look thinner.
const SHOCK_INNER: f32 = 0.78;

pub struct MeshSet {
    /// Three corners per triangle, as built; the GPU gets them through [`weld`].
    pub vertices: Vec<Vertex>,
    /// (first corner, corner count) per MeshId.
    pub ranges: [(u32, u32); MESH_COUNT],
    /// The biomes, after all meshes (`terrain::build`).
    pub ground: Vec<Piece>,
}

impl MeshSet {
    pub fn build() -> MeshSet {
        let mut vertices = Vec::new();
        let mut ranges = [(0, 0); MESH_COUNT];
        for (id, tris) in [
            (MeshId::Cube, cube()),
            // Five across: four made a plus sign, too near the X of a mine.
            (MeshId::Gem, gem()),
            (MeshId::Ring, ring(32, RING_INNER)),
            (MeshId::Spike, voxels(5, 0.4, |[x, y, z]| x.abs() + y.abs() + z.abs() <= 4)),
            (MeshId::Tile, quad([-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.5, 0.5, 0.0], [-0.5, 0.5, 0.0]).to_vec()),
        ] {
            let first = vertices.len() as u32;
            for t in tris {
                // Signed zero from the cross product would split identical
                // ring vertices in the bitwise weld. Keep both face directions.
                let n = face_normal(t).map(|x| if x == 0.0 { 0.0 } else { x });
                vertices.extend(t.iter().map(|&pos| Vertex { pos, nrm: n }));
            }
            ranges[id as usize] = (first, vertices.len() as u32 - first);
        }
        // The soft meshes carry their falloff coordinate in the normal.
        for (id, tris) in [(MeshId::Sky, dome()), (MeshId::Glow, disc(GLOW_SIDES)), (MeshId::Beam, strip()), (MeshId::Shock, soft_ring(32))] {
            let first = vertices.len() as u32;
            for p in tris.into_iter().flatten() {
                let end = if p[2].abs() > STRIP_FADE { 1.0 } else { 0.0 };
                let nrm = match id {
                    MeshId::Beam => [p[0], end, 0.0],
                    // -1 at the inner edge, 0 in the middle, 1 at the outer.
                    MeshId::Shock => [2.0 * (p[0].hypot(p[1]) - SHOCK_INNER) / (1.0 - SHOCK_INNER) - 1.0, 0.0, 0.0],
                    _ => p,
                };
                vertices.push(Vertex { pos: p, nrm });
            }
            ranges[id as usize] = (first, vertices.len() as u32 - first);
        }
        for (k, mesh) in enemies::meshes().iter().enumerate() {
            ranges[BASE_MESHES + k] = (vertices.len() as u32, mesh.len() as u32);
            vertices.extend_from_slice(mesh);
        }
        let ground = terrain::build(&mut vertices);
        MeshSet { vertices, ranges, ground }
    }
}

/// How many vertices back [`weld`] looks: a quad needs four, strips and discs
/// a few more.
const WELD_BACK: usize = 8;

/// The distinct vertices of `corners` and, for each corner, the one it uses.
/// The GPU then shades a block's face with four vertices instead of six. Index
/// `i` stands for corner `i`, so draw ranges hold for both, and every triangle
/// keeps its first corner, which flat outputs are taken from.
pub fn weld(corners: &[Vertex]) -> (Vec<Vertex>, Vec<u32>) {
    let mut vertices = vertex_buffer(corners);
    let indices = append(&mut vertices, corners).map(|i| i as u32).collect();
    (vertices, indices)
}

fn vertex_buffer(corners: &[Vertex]) -> Vec<Vertex> {
    Vec::with_capacity(corners.len() * 2 / 3 + 8)
}

// Each call starts a new local index space in the same vertex buffer.
fn append<'a>(vertices: &'a mut Vec<Vertex>, corners: &'a [Vertex]) -> impl Iterator<Item = usize> + 'a {
    let bits = |v: &Vertex| [v.pos, v.nrm].map(|a| a.map(f32::to_bits));
    let base = vertices.len();
    corners.iter().map(move |c| {
        let from = vertices.len().saturating_sub(WELD_BACK).max(base);
        let at = vertices[from..].iter().position(|v| bits(v) == bits(c)).map_or(vertices.len(), |k| from + k);
        if at == vertices.len() {
            vertices.push(*c);
        }
        at - base
    })
}

type Tri = [[f32; 3]; 3];

fn face_normal(t: Tri) -> [f32; 3] {
    let a = sub(t[1], t[0]);
    let b = sub(t[2], t[0]);
    crate::math::normalize(crate::math::cross(a, b))
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn quad(a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) -> [Tri; 2] {
    [[a, b, c], [a, c, d]]
}

fn cube() -> Vec<Tri> {
    let h = 0.5;
    let p = |x: f32, y: f32, z: f32| [x * h, y * h, z * h];
    let mut v = Vec::new();
    // Counter-clockwise when viewed from outside.
    v.extend(quad(p(1., -1., -1.), p(1., 1., -1.), p(1., 1., 1.), p(1., -1., 1.))); // +X
    v.extend(quad(p(-1., -1., 1.), p(-1., 1., 1.), p(-1., 1., -1.), p(-1., -1., -1.))); // -X
    v.extend(quad(p(-1., 1., -1.), p(-1., 1., 1.), p(1., 1., 1.), p(1., 1., -1.))); // +Y
    v.extend(quad(p(-1., -1., 1.), p(-1., -1., -1.), p(1., -1., -1.), p(1., -1., 1.))); // -Y
    v.extend(quad(p(-1., -1., 1.), p(1., -1., 1.), p(1., 1., 1.), p(-1., 1., 1.))); // +Z
    v.extend(quad(p(1., -1., -1.), p(-1., -1., -1.), p(-1., 1., -1.), p(1., 1., -1.))); // -Z
    v
}

/// Each view along an axis sees a raised 3x3 square and four 3x1
/// shoulders. The shader projects local position onto each flat face,
/// so the cell boundaries need no vertices. Coordinates in half cells.
fn gem() -> Vec<Tri> {
    let mut out = Vec::with_capacity(60);
    for axis in 0..3 {
        for sign in [-1., 1.] {
            let point = |x: f32, y: f32, z: f32| {
                let mut p = [sign * x, y, sign * z];
                p.rotate_left(axis);
                p.map(|v| v * (0.37 * 0.5))
            };
            let mut face = |l, r, b, t, z| out.extend(quad(point(l, b, z), point(r, b, z), point(r, t, z), point(l, t, z)));
            face(-3., 3., -3., 3., 5.);
            for (lo, hi) in [(-5., -3.), (3., 5.)] {
                face(lo, hi, -3., 3., 3.);
                face(-3., 3., lo, hi, 3.);
            }
        }
    }
    out
}

/// The visible faces of the cells of an n x n x n grid that `inside` accepts,
/// `edge` the side of a cell. `inside` gets a cell's centre in half cells, so
/// an even grid has odd coordinates.
fn voxels(n: i32, edge: f32, inside: impl Fn([i32; 3]) -> bool) -> Vec<Tri> {
    let solid = |c: [i32; 3]| c.iter().all(|v| v.abs() < n) && inside(c);
    let faces = cube();
    let mut out = Vec::new();
    for i in 0..n * n * n {
        let c = [i % n, i / n % n, i / (n * n)].map(|v| 2 * v + 1 - n);
        if !solid(c) {
            continue;
        }
        // cube() lists its sides as +X -X +Y -Y +Z -Z, two triangles each.
        for (side, pair) in faces.chunks(2).enumerate() {
            let mut next = c;
            next[side / 2] += if side % 2 == 0 { 2 } else { -2 };
            if !solid(next) {
                out.extend(pair.iter().map(|t| t.map(|p| [0, 1, 2].map(|k| (p[k] + 0.5 * c[k] as f32) * edge))));
            }
        }
    }
    out
}

/// Faceted sphere, radius 1 (subdivided icosahedron).
fn dome() -> Vec<Tri> {
    let t = (1.0 + 5f32.sqrt()) / 2.0;
    let raw = [
        [-1., t, 0.], [1., t, 0.], [-1., -t, 0.], [1., -t, 0.],
        [0., -1., t], [0., 1., t], [0., -1., -t], [0., 1., -t],
        [t, 0., -1.], [t, 0., 1.], [-t, 0., -1.], [-t, 0., 1.],
    ];
    let v: Vec<[f32; 3]> = raw.iter().map(|&p| crate::math::normalize(p)).collect();
    let f = [
        [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11],
        [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
        [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9],
        [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
    ];
    let mut out = Vec::with_capacity(80);
    let mid = |a: [f32; 3], b: [f32; 3]| crate::math::normalize([(a[0] + b[0]) / 2., (a[1] + b[1]) / 2., (a[2] + b[2]) / 2.]);
    for [a, b, c] in f {
        let (a, b, c) = (v[a], v[b], v[c]);
        let (ab, bc, ca) = (mid(a, b), mid(b, c), mid(c, a));
        out.extend([[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]);
    }
    out
}

fn ring(segments: usize, inner: f32) -> Vec<Tri> {
    let mut v = Vec::with_capacity(segments * 4);
    for i in 0..segments {
        let a0 = i as f32 / segments as f32 * std::f32::consts::TAU;
        let a1 = (i + 1) as f32 / segments as f32 * std::f32::consts::TAU;
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let o0 = [c0, s0, 0.0];
        let o1 = [c1, s1, 0.0];
        let i0 = [c0 * inner, s0 * inner, 0.0];
        let i1 = [c1 * inner, s1 * inner, 0.0];
        // Front (+Z) and back faces so it reads from either side.
        v.extend(quad(i0, o0, o1, i1));
        v.extend(quad(i1, o1, o0, i0));
    }
    v
}

/// One face is enough: the glow pass does not cull.
fn soft_ring(segments: usize) -> Vec<Tri> {
    ring(segments, SHOCK_INNER).chunks(4).flat_map(|c| [c[0], c[1]]).collect()
}

fn disc(sides: usize) -> Vec<Tri> {
    let at = |i: usize| {
        let (s, c) = (i as f32 / sides as f32 * std::f32::consts::TAU).sin_cos();
        [c, s, 0.0]
    };
    (0..sides).map(|i| [[0.0; 3], at(i), at(i + 1)]).collect()
}

fn strip() -> Vec<Tri> {
    // Three spans: the outer two fade the ends (see the falloff below).
    [0.5, STRIP_FADE, -STRIP_FADE, -0.5].windows(2).flat_map(|z| quad([-1.0, 0.0, z[0]], [1.0, 0.0, z[0]], [1.0, 0.0, z[1]], [-1.0, 0.0, z[1]])).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn welding_keeps_every_corner_and_drops_a_third() {
        let m = MeshSet::build();
        let (vertices, indices) = weld(&m.vertices);
        assert_eq!(indices.len(), m.vertices.len());
        assert!(indices.iter().zip(&m.vertices).all(|(&i, c)| vertices[i as usize] == *c));
        assert!(vertices.len() * 3 <= indices.len() * 2, "{} for {} corners", vertices.len(), indices.len());
        let of = |id: MeshId| {
            let (first, n) = m.ranges[id as usize];
            let mut used = indices[first as usize..(first + n) as usize].to_vec();
            used.sort_unstable();
            used.dedup();
            used.len()
        };
        assert_eq!((of(MeshId::Tile), of(MeshId::Cube)), (4, 24));
        assert!(of(MeshId::Gem) <= 120);
        assert!(of(MeshId::Ring) <= 2 * 33 * 2, "two rims per side, including the seam");
    }

    #[test]
    fn gem_preserves_every_exposed_cell() {
        let cells = voxels(5, 0.37, |[x, y, z]| x * x + y * y + z * z <= 24);
        assert_eq!(cells.len() * 3, 6 * 21 * 6, "21 cells seen from each side");
        let merged = gem();
        let mut covered = [false; 126];
        for pair in merged.chunks_exact(2) {
            let [a, b, c] = pair[0];
            let d = pair[1][2];
            assert_eq!(pair, quad(a, b, c, d));
            assert_eq!(d, [0, 1, 2].map(|k| if a[k] == b[k] { c[k] } else { a[k] }));
            let n = face_normal(pair[0]);
            let mut count = 0;
            for (i, cell) in cells.chunks_exact(2).enumerate() {
                if n == face_normal(cell[0]) && cell.iter().flatten().all(|p| {
                    (0..3).all(|k| (a[k].min(c[k])..=a[k].max(c[k])).contains(&p[k]))
                }) {
                    assert!(!covered[i]);
                    covered[i] = true;
                    count += 1;
                }
            }
            let area = crate::math::cross(sub(b, a), sub(d, a)).map(f32::abs).iter().sum::<f32>();
            assert!((area - count as f32 * 0.37 * 0.37).abs() < 1e-5);
        }
        assert!(covered.into_iter().all(|x| x));
    }

    /// What the culled passes draw winds the way it faces, the land included.
    #[test]
    fn solid_meshes_wind_outwards() {
        let m = MeshSet::build();
        let soft = |i: usize| is_glow(i) || i == MeshId::Sky as usize;
        let ranges = m.ranges.iter().enumerate().filter(|(i, _)| !soft(*i)).map(|(_, r)| *r);
        let land = m.ground.iter().map(|p| (p.first, p.all));
        for (first, n) in ranges.chain(land) {
            for t in m.vertices[first as usize..(first + n) as usize].chunks_exact(3) {
                let f = face_normal([t[0].pos, t[1].pos, t[2].pos]);
                for v in t {
                    assert!((0..3).map(|k| f[k] * v.nrm[k]).sum::<f32>() > 0.0, "{t:?}");
                }
            }
        }
    }

    #[test]
    fn meshes_have_outward_normals_and_ranges() {
        let m = MeshSet::build();
        assert_eq!(m.ranges[MeshId::Cube as usize].1, 36);
        assert_eq!(m.ranges[MeshId::Gem as usize].1, 6 * 5 * 6, "five rectangles per side");
        assert_eq!(m.ranges[MeshId::Spike as usize].1, 6 * 13 * 6);
        let total: u32 = m.ranges.iter().map(|r| r.1).sum();
        let biomes: u32 = m.ground.iter().map(|p| p.all).sum();
        assert_eq!((total + biomes) as usize, m.vertices.len());
        // Closed meshes around their centre: every face normal points away from the centre.
        for id in [MeshId::Cube, MeshId::Gem, MeshId::Spike] {
            let (first, n) = m.ranges[id as usize];
            for v in &m.vertices[first as usize..(first + n) as usize] {
                let d = v.pos[0] * v.nrm[0] + v.pos[1] * v.nrm[1] + v.pos[2] * v.nrm[2];
                assert!(d > 0.0, "{id:?} inward normal");
            }
        }
        assert_eq!(std::mem::size_of::<Vertex>(), 24);
        // glow.frag's falloff reaches 0 at r^2 = 0.93: inside the disc's flats.
        let flat = (std::f32::consts::PI / GLOW_SIDES as f32).cos();
        assert!(flat * flat > 0.93);
        let (first, n) = m.ranges[MeshId::Beam as usize];
        assert!(m.vertices[first as usize..(first + n) as usize].iter().all(|v| v.nrm[0].abs() == 1.0 && (v.nrm[1] == 1.0) == (v.pos[2].abs() == 0.5)));
        // The soft ring: one face, dark at both edges.
        let (first, n) = m.ranges[MeshId::Shock as usize];
        assert_eq!(n, 32 * 6);
        assert!(m.vertices[first as usize..(first + n) as usize].iter().all(|v| (v.nrm[0].abs() - 1.0).abs() < 1e-4));
    }
}
