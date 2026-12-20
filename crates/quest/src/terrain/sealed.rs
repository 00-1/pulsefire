//! Faces nobody can see: those sealed inside another block (a trunk's top in
//! its crown, a tent's layers, a mast's joints) and those buried in the
//! ground (the foot of a prop on a slope). They cost vertices and fill and
//! never show, so a piece leaves them out once, when it is meshed.
//!
//! A face is sealed when every corner lies inside one block, or on its
//! surface facing into it. A face on a surface facing out is coplanar with
//! the block's own face and stays. Blocks leave out the same faces they
//! always have (above [`TOP_SEEN`], the far sides), so a sealed face is only
//! ever seen through a face the player cannot see either.

use super::*;

/// Side of the squares blocks are filed under, metres.
const CELL: f32 = 1.0;

/// An axis-aligned block: its extent in x, y and z.
pub(super) type Solid = [[f32; 2]; 3];

/// A quad's six corners (two triangles, as `Faces::quad` lays them).
const CORNERS: usize = 6;

/// The axis a face looks along and which way (+1 or -1).
fn facing(q: &[Vertex]) -> (usize, f32) {
    let n = q[0].nrm;
    let axis = (0..3).find(|&k| n[k] != 0.0).unwrap_or(1);
    (axis, n[axis].signum())
}

/// The least and greatest corner of a face, per axis.
fn bounds(q: &[Vertex]) -> Solid {
    // Corners 0, 1, 2 and 5 are the quad's four.
    let [a, b, c, d] = [0, 1, 2, 5].map(|i| q[i].pos);
    std::array::from_fn(|k| [a[k].min(b[k]).min(c[k].min(d[k])), a[k].max(b[k]).max(c[k].max(d[k]))])
}

/// Whether a face looking along `axis` that way (`out`) at `p` on that axis
/// lies in `b` on that axis: inside it, or on its surface facing in.
fn level_in(p: f32, (axis, out): (usize, f32), b: &Solid) -> bool {
    let [lo, hi] = b[axis];
    (p > lo && p < hi) || (p == lo && out > 0.0) || (p == hi && out < 0.0)
}

/// Whether a face of extent `e` lies in `b`, or on its surface facing into it.
fn inside(e: &Solid, f: (usize, f32), b: &Solid) -> bool {
    level_in(e[f.0][0], f, b) && (0..3).filter(|&k| k != f.0).all(|k| b[k][0] <= e[k][0] && e[k][1] <= b[k][1])
}

/// Whether the ground could bury a face from its first corner `p`: a column
/// it touches, or looks into, rises over it. A cheap test before [`buried`].
fn under(g: &Grid, p: [f32; 3], (axis, out): (usize, f32)) -> bool {
    // A corner on an edge between columns may lie in either; on the axis
    // the face looks along, only in the one it looks into.
    let cells = |k: usize, v: f32, n: usize| {
        let c = v.floor() as i32;
        let (first, last) = if k != axis { (c - 1, c) } else if c as f32 == v && out < 0.0 { (c - 1, c - 1) } else { (c, c) };
        first.max(0)..=last.min(n as i32 - 1)
    };
    let (xs, zs) = (cells(0, p[0] + HALF as f32, W), cells(2, p[2], D));
    // A face looking down may lie on the ground, one looking up must be under it.
    let over = |ground: f32| ground > p[1] || (ground == p[1] && axis == 1 && out < 0.0);
    zs.into_iter().any(|j| xs.clone().any(|i| over(FLOOR + g[j as usize + 1][i as usize].0 as f32)))
}

/// Whether a face of extent `e` is under the ground of the piece's own columns.
fn buried(e: &Solid, (axis, out): (usize, f32), g: &Grid) -> bool {
    // Cells across one axis: those the face spans, or for the axis it
    // looks along, the one it looks into.
    let cells = |k: usize, origin: f32, n: usize| -> Option<std::ops::Range<usize>> {
        let (a, b) = (e[k][0] - origin, e[k][1] - origin);
        let (first, end) = if k == axis {
            let c = if a == a.floor() && out < 0.0 { a - 1.0 } else { a.floor() };
            (c, c + 1.0)
        } else {
            (a.floor(), b.ceil())
        };
        (first >= 0.0 && end <= n as f32 && first < end).then_some(first as usize..end as usize)
    };
    let (Some(xs), Some(zs)) = (cells(0, -(HALF as f32), W), cells(2, 0.0, D)) else { return false };
    let top = e[1][1];
    // Row j + 1 of the grid is row j of the piece.
    g[zs.start + 1..zs.end + 1].iter().all(|row| {
        row[xs.clone()].iter().all(|c| {
            let ground = FLOOR + c.0 as f32;
            ground > top || (ground == top && (axis != 1 || out < 0.0))
        })
    })
}

impl Faces {
    /// Leave out the faces sealed in its blocks or, given its grid, buried
    /// in its ground.
    pub(super) fn seal(&mut self, ground: Option<&Grid>) {
        let filed = Filed::new(&self.solids);
        let sealed = |q: &[Vertex]| {
            // A block that holds the face holds its first corner, and the
            // ground under it is at least as high: cheap tests first.
            let (p, f) = (q[0].pos, facing(q));
            let holds = |b: &Solid| level_in(p[f.0], f, b) && (0..3).all(|k| (b[k][0]..=b[k][1]).contains(&p[k]));
            let mut near = filed.holding(p[0], p[2]).iter().map(|&n| &self.solids[n as usize]).filter(|b| holds(b)).peekable();
            let low = ground.is_some_and(|g| under(g, p, f));
            if near.peek().is_none() && !low {
                return false;
            }
            let e = bounds(q);
            (low && ground.is_some_and(|g| buried(&e, f, g))) || near.any(|b| inside(&e, f, b))
        };
        for list in [&mut self.front, &mut self.back] {
            let mut kept = 0;
            for k in 0..list.len() / CORNERS {
                let q = k * CORNERS..(k + 1) * CORNERS;
                if !sealed(&list[q.clone()]) {
                    list.copy_within(q, kept * CORNERS);
                    kept += 1;
                }
            }
            list.truncate(kept * CORNERS);
        }
    }
}

/// Blocks filed by the squares of a grid [`CELL`] wide that they cover, so
/// that a face is only held against those near it.
struct Filed {
    /// The first square, and how many across x and z.
    origin: [i32; 2],
    size: [usize; 2],
    /// Where each square's blocks start in `blocks`, and one past the last.
    starts: Vec<u32>,
    blocks: Vec<u32>,
}

impl Filed {
    fn new(solids: &[Solid]) -> Self {
        let cell = |v: f32| (v / CELL).floor() as i32;
        let (mut lo, mut hi) = ([i32::MAX; 2], [i32::MIN; 2]);
        for b in solids {
            for (a, k) in [0, 2].into_iter().enumerate() {
                lo[a] = lo[a].min(cell(b[k][0]));
                hi[a] = hi[a].max(cell(b[k][1]));
            }
        }
        if solids.is_empty() {
            return Filed { origin: [0; 2], size: [0; 2], starts: vec![0], blocks: Vec::new() };
        }
        let size = [0, 1].map(|a| (hi[a] - lo[a] + 1) as usize);
        let squares = |b: &Solid| {
            let [x0, x1, z0, z1] = [b[0][0], b[0][1], b[2][0], b[2][1]].map(cell);
            (z0..=z1).flat_map(move |j| (x0..=x1).map(move |i| (j - lo[1]) as usize * size[0] + (i - lo[0]) as usize))
        };
        // Count, then lay out, then fill.
        let mut starts = vec![0u32; size[0] * size[1] + 1];
        for b in solids {
            squares(b).for_each(|s| starts[s + 1] += 1);
        }
        for s in 1..starts.len() {
            starts[s] += starts[s - 1];
        }
        let mut next = starts.clone();
        let mut blocks = vec![0; *starts.last().unwrap_or(&0) as usize];
        for (n, b) in solids.iter().enumerate() {
            for s in squares(b) {
                blocks[next[s] as usize] = n as u32;
                next[s] += 1;
            }
        }
        Filed { origin: lo, size, starts, blocks }
    }

    /// The blocks filed where (x, z) lies.
    fn holding(&self, x: f32, z: f32) -> &[u32] {
        let [i, j] = [x, z].map(|v| (v / CELL).floor() as i32);
        let (i, j) = (i - self.origin[0], j - self.origin[1]);
        if i < 0 || j < 0 || i as usize >= self.size[0] || j as usize >= self.size[1] {
            return &[];
        }
        let s = j as usize * self.size[0] + i as usize;
        &self.blocks[self.starts[s] as usize..self.starts[s + 1] as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn faces(drop: bool) -> Faces {
        Faces { drop, ..Faces::default() }
    }

    /// The same test as [`Faces::seal`], by brute force: every block and
    /// every column, with no filing and no cheap tests first.
    fn is_sealed(q: &[Vertex], solids: &[Solid], ground: &Grid) -> bool {
        let (e, f) = (bounds(q), facing(q));
        buried(&e, f, ground) || solids.iter().any(|b| inside(&e, f, b))
    }

    #[test]
    fn no_piece_keeps_a_face_sealed_in_a_block_or_buried_in_the_ground() {
        let mut v = Vec::new();
        let p = build(&mut v);
        for theme in 0..THEMES {
            for piece in 0..PIECES {
                let g = grid(theme, piece);
                for drop in [false, true] {
                    let mut f = faces(drop);
                    f.ground(theme, &g);
                    f.props(theme, piece);
                    detail::scatter(&mut f, theme, piece, &g);
                    let q = p[theme * PIECES + piece + if drop { usize::from(DROP) } else { 0 }];
                    let kept = &v[q.first as usize..(q.first + q.all) as usize];
                    assert!(kept.len() < f.front.len() + f.back.len(), "theme {theme} piece {piece}: nothing was sealed");
                    for quad in kept.chunks(CORNERS) {
                        assert!(!is_sealed(quad, &f.solids, &g), "theme {theme} piece {piece}: {quad:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_face_inside_another_block_is_left_out_and_one_on_its_surface_stays() {
        let mut f = faces(false);
        // A trunk whose top is inside its crown.
        f.block([0.0, -4.0, 5.0], [0.5, 2.0, 0.5], Mat::Dark);
        f.block([0.0, -2.75, 5.0], [2.0, 1.0, 2.0], Mat::Leaf);
        // A slab lying on another, flush at its sides.
        f.block([10.0, -6.0, 5.0], [2.0, 1.0, 2.0], Mat::Rock);
        f.block([10.0, -5.0, 5.0], [2.0, 1.0, 2.0], Mat::Rock);
        let before = f.front.len() + f.back.len();
        f.seal(None);
        let quads: Vec<&[Vertex]> = f.front.chunks(CORNERS).chain(f.back.chunks(CORNERS)).collect();
        let top_at = |cx: f32, y: f32| quads.iter().any(|q| q[0].nrm[1] > 0.0 && q.iter().all(|v| v.pos[1] == y && (v.pos[0] - cx).abs() <= 1.0));
        assert!(!top_at(0.0, -3.0), "the trunk's top is in the crown");
        assert!(top_at(0.0, -2.25), "the crown's top shows");
        assert!(!top_at(10.0, -5.5), "the lower slab's top is under the upper");
        assert!(top_at(10.0, -4.5));
        // The trunk's sides reach out of the crown; the slabs' sides are flush and stay.
        assert_eq!(before - f.front.len() - f.back.len(), 2 * CORNERS);
    }

    /// Faces of one post standing at `x` (its middle), `h` high, beside a
    /// hill four voxels high over x 0..2, z 4..6, left after culling.
    fn post_beside_a_hill(x: f32, h: f32) -> (usize, usize) {
        let mut g: Grid = [[(0, Mat::Turf); W]; D + 2];
        for row in &mut g[5..7] {
            for c in &mut row[HALF as usize..HALF as usize + 2] {
                *c = (4, Mat::Rock);
            }
        }
        let mut f = faces(false);
        f.block([x, FLOOR + h / 2.0, 5.0], [1.0, h, 1.0], Mat::Dark);
        let n = (f.front.len() + f.back.len()) / CORNERS;
        f.seal(Some(&g));
        (n, (f.front.len() + f.back.len()) / CORNERS)
    }

    #[test]
    fn a_face_in_a_hill_is_left_out_and_one_above_it_stays() {
        // Top, two ends and the side to the middle (from x = 3 out, the
        // other side looks away from the player and was never made).
        assert_eq!(post_beside_a_hill(3.5, 3.0), (4, 4), "a step away from the hill");
        assert_eq!(post_beside_a_hill(2.5, 6.0), (4, 4), "against it, but taller");
        assert_eq!(post_beside_a_hill(2.5, 3.0), (4, 3), "against it and lower: its side to the hill is buried");
        assert_eq!(post_beside_a_hill(1.5, 3.0), (5, 1), "sunk in it: only the side out of it shows");
    }
}
