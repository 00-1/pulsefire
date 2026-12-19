//! One index buffer. Static meshes share its first vertex window, then
//! each ride piece gets its own, including any optional back faces.
use super::{append, vertex_buffer, MeshSet, Vertex};

pub(crate) struct Upload {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u16>,
    pub bases: Vec<i32>,
}

pub(crate) fn build(mesh: &MeshSet) -> Upload {
    let mut vertices = vertex_buffer(&mesh.vertices);
    let mut indices = Vec::with_capacity(mesh.vertices.len());
    let mut add = |corners: &[Vertex]| {
        let base = vertices.len() as i32;
        indices.extend(
            append(&mut vertices, corners)
                .map(|i| u16::try_from(i).expect("mesh exceeds 16-bit window")),
        );
        base
    };
    add(&mesh.vertices[..mesh.ground[0].first as usize]);
    let bases = mesh
        .ground
        .iter()
        .map(|p| add(&mesh.vertices[p.first as usize..(p.first + p.all) as usize]))
        .collect();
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
