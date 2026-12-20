//! The faces of a piece seen from ahead, nearest first: the land comes
//! towards the player, so the end of a piece nearest them is its +z end. A
//! face drawn after a nearer one is hidden by the depth test before its
//! shading, one drawn before is shaded and then covered. In mesh order
//! (ground, then props, then details) the land was shaded about 1.3 to 1.6
//! times per pixel it covers (`gpu_budget`).
//!
//! Faces go by bands across the way, nearest band first, and within a band by
//! cells along it from the middle out, so the ride's culling blocks
//! (`ride_cull`) stay small. Within a cell the mesh order stays. Faces lying
//! on one another in one plane keep their order wherever they are filed
//! (the later one wins the depth tie): the test below checks every pair.

use super::*;

/// Depth of a band, metres: six to a piece.
const BAND: f32 = 4.0;
/// Width of a cell across the way, metres.
const CELL: f32 = 8.0;
/// A quad's six corners (two triangles, as `Faces::quad` lays them).
const CORNERS: usize = 6;

/// A face's least and greatest corner per axis.
type Extent = [[f32; 2]; 3];

fn key(q: &[Vertex]) -> (i32, i32, bool) {
    let centre = |k: usize| q.iter().map(|v| v.pos[k]).sum::<f32>() / CORNERS as f32;
    let (x, z) = (centre(0), centre(2));
    ((-z / BAND).floor() as i32, (x.abs() / CELL).floor() as i32, x < 0.0)
}

/// One quad's plane (axis, which way it looks, place) and its extent.
fn plane(q: &[Vertex]) -> ((usize, bool, i32), Extent) {
    let n = q[0].nrm;
    let axis = (0..3).find(|&k| n[k] != 0.0).unwrap_or(1);
    let ext = std::array::from_fn(|k| {
        let it = q.iter().map(|v| v.pos[k]);
        [it.clone().fold(f32::MAX, f32::min), it.fold(f32::MIN, f32::max)]
    });
    ((axis, n[axis] > 0.0, (q[0].pos[axis] * 1024.0).round() as i32), ext)
}

/// Whether two faces in one plane cover some of the same area.
fn overlap(a: &Extent, b: &Extent, axis: usize) -> bool {
    (0..3).filter(|&k| k != axis).all(|k| a[k][0] < b[k][1] - 1e-4 && b[k][0] < a[k][1] - 1e-4)
}

fn root(group: &mut [usize], mut i: usize) -> usize {
    while group[i] != i {
        group[i] = group[group[i]];
        i = group[i];
    }
    i
}

/// Reorder `faces` (whole quads) nearest band first, stably. Faces that lie
/// on one another share the key of the nearest of them, so they stay in
/// their order.
pub(super) fn order(faces: &mut Vec<Vertex>) {
    debug_assert_eq!(faces.len() % CORNERS, 0);
    let quads: Vec<&[Vertex]> = faces.chunks_exact(CORNERS).collect();
    let mut group: Vec<usize> = (0..quads.len()).collect();
    let mut planes: std::collections::HashMap<_, Vec<(usize, Extent)>> = Default::default();
    for (i, q) in quads.iter().enumerate() {
        let (p, ext) = plane(q);
        planes.entry(p).or_default().push((i, ext));
    }
    for ((axis, _, _), mut list) in planes {
        // Sweep along the first axis in the plane.
        let u = if axis == 0 { 1 } else { 0 };
        list.sort_by(|a, b| a.1[u][0].total_cmp(&b.1[u][0]));
        for (j, (a, ea)) in list.iter().enumerate() {
            for (b, eb) in list[j + 1..].iter().take_while(|(_, eb)| eb[u][0] < ea[u][1] - 1e-4) {
                if overlap(ea, eb, axis) {
                    let (ra, rb) = (root(&mut group, *a), root(&mut group, *b));
                    group[ra.max(rb)] = ra.min(rb);
                }
            }
        }
    }
    let mut keys: Vec<_> = quads.iter().map(|q| key(q)).collect();
    for i in 0..quads.len() {
        let r = root(&mut group, i);
        keys[r] = keys[r].min(keys[i]);
    }
    let mut at: Vec<usize> = (0..quads.len()).collect();
    at.sort_by_key(|&i| keys[root(&mut group, i)]);
    *faces = at.iter().flat_map(|&i| quads[i].iter().copied()).collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_lying_on_one_another_keep_their_order() {
        for theme in 0..THEMES {
            for (piece, drop) in (0..PIECES).flat_map(|p| [(p, false), (p, true)]) {
                let g = grid(theme, piece);
                let mut f = Faces { drop, ..Faces::default() };
                f.ground(theme, &g);
                f.props(theme, piece);
                detail::scatter(&mut f, theme, piece, &g);
                f.seal(Some(&g));
                let before = f.front.clone();
                order(&mut f.front);
                // Where each quad went.
                let mut at = std::collections::HashMap::new();
                for (i, q) in f.front.chunks_exact(CORNERS).enumerate() {
                    at.entry(q.iter().flat_map(|v| v.pos).map(f32::to_bits).collect::<Vec<_>>()).or_insert_with(Vec::new).push(i);
                }
                let mut planes: std::collections::HashMap<_, Vec<(usize, Extent)>> = Default::default();
                for (i, q) in before.chunks_exact(CORNERS).enumerate() {
                    let (p, ext) = plane(q);
                    planes.entry(p).or_default().push((i, ext));
                }
                let new_place: Vec<usize> = {
                    let mut used = std::collections::HashMap::<Vec<u32>, usize>::new();
                    before
                        .chunks_exact(CORNERS)
                        .map(|q| {
                            let k: Vec<u32> = q.iter().flat_map(|v| v.pos).map(f32::to_bits).collect();
                            let n = used.entry(k.clone()).or_insert(0);
                            *n += 1;
                            at[&k][*n - 1]
                        })
                        .collect()
                };
                for ((axis, _, _), list) in &planes {
                    for (j, (a, ea)) in list.iter().enumerate() {
                        for (b, eb) in &list[j + 1..] {
                            if overlap(ea, eb, *axis) {
                                assert!(new_place[*a] < new_place[*b], "theme {theme} piece {piece} drop {drop}: faces {a} and {b} swapped");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn nearer_bands_come_first() {
        let quad = |x: f32, z: f32| {
            let mut f = Faces::default();
            f.level([x, x + 1.0], 0.0, [z, z + 1.0], 1.0, Mat::Rock);
            f.front
        };
        let mut faces = [quad(0.0, -20.0), quad(20.0, 2.0), quad(1.0, 2.0), quad(-9.0, 2.5)].concat();
        order(&mut faces);
        let xs: Vec<f32> = faces.chunks_exact(CORNERS).map(|q| q[0].pos[0]).collect();
        assert_eq!(xs, [1.0, -9.0, 20.0, 0.0]);
    }
}
