//! One index buffer. Static meshes share its first vertex window, then
//! each ride piece gets its own, including any optional back faces.
use super::{append, vertex_buffer, MeshSet, Vertex};

pub(crate) struct Upload {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u16>,
    pub bases: Vec<i32>,
}

pub(crate) fn build(mesh: &MeshSet) -> Upload {
    // The static meshes, then each ride piece: every one is welded alone, so
    // a few threads share them.
    let part = |i: usize| match i.checked_sub(1) {
        None => &mesh.vertices[..mesh.ground[0].first as usize],
        Some(i) => {
            let p = &mesh.ground[i];
            &mesh.vertices[p.first as usize..(p.first + p.all) as usize]
        }
    };
    let parts = crate::spread::map(1 + mesh.ground.len(), |i| {
        let corners = part(i);
        let mut vertices = vertex_buffer(corners);
        let indices: Vec<u16> = append(&mut vertices, corners)
            .map(|i| u16::try_from(i).expect("mesh exceeds 16-bit window"))
            .collect();
        (vertices, indices)
    });
    let mut vertices = Vec::with_capacity(parts.iter().map(|p| p.0.len()).sum());
    let mut indices = Vec::with_capacity(mesh.vertices.len());
    let mut bases = Vec::with_capacity(parts.len());
    for (v, i) in parts {
        bases.push(vertices.len() as i32);
        vertices.extend(v);
        indices.extend(i);
    }
    // The static meshes start at 0.
    bases.remove(0);
    Upload {
        vertices,
        indices,
        bases,
    }
}

#[test]
fn half_the_index_bytes_and_the_same_corners_even_after_splitting_draws() {
    let mesh = MeshSet::build();
    let Upload {
        vertices,
        indices,
        bases,
    } = build(&mesh);
    assert_eq!(
        std::mem::size_of_val(indices.as_slice()),
        mesh.vertices.len() * 2
    );
    let check = |first: u32, count: u32, base: i32| {
        for i in first as usize..(first + count) as usize {
            let v = vertices[base as usize + indices[i] as usize];
            let bits = |v: Vertex| [v.pos, v.nrm].map(|a| a.map(f32::to_bits));
            assert_eq!(bits(v), bits(mesh.vertices[i]));
        }
    };
    check(0, mesh.ground[0].first, 0);
    for (p, base) in mesh.ground.iter().zip(bases) {
        check(p.first, p.all, base);
    }
}

// Terrain has one nonzero component. Preserve its full float precision
// (including fractional shade) by biasing the magnitude bits from 1.0.
// Low bits are axis and sign. See terrain.vert and before-terrain.vert.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Land {
    pos: [f32; 3],
    face: u32,
}

impl From<Vertex> for Land {
    fn from(v: Vertex) -> Self {
        let axis = if v.nrm[0] != 0.0 {
            0
        } else if v.nrm[1] != 0.0 {
            1
        } else {
            2
        };
        let n = v.nrm[axis];
        debug_assert!((1.0..16.0).contains(&n.abs()));
        let magnitude = n.abs().to_bits() - 1f32.to_bits();
        let face = (magnitude << 3) | ((n.is_sign_negative() as u32) << 2) | axis as u32;
        Self { pos: v.pos, face }
    }
}

#[test]
fn ride_vertices_fit_sixteen_bytes_without_rounding() {
    assert_eq!(std::mem::size_of::<Land>(), 16);
    let mesh = MeshSet::build();
    for &v in &mesh.vertices[mesh.ground[0].first as usize..] {
        let Land { pos, face } = Land::from(v);
        let len = f32::from_bits((face >> 3) + 1f32.to_bits());
        let mut n = [0.; 3];
        n[(face & 3) as usize] = if face & 4 != 0 { -len } else { len };
        assert_eq!(v, Vertex { pos, nrm: n });
    }
}
