//! First Light. Two bays of the abbey stand on the right at the start.
//! Four bars later the other bank has lost an arch to the moor.

use super::{Faces, Mat, FLOOR};

/// Inside face of the metre-thick wall, measured from the centre of the ride.
const WALL_X: f32 = 23.0;

// Elevations looking out from the ride, far end first. Each column is
// one metre along the wall. The bottom course extends into the hillside.
// # masonry, = dress stone, + grass, . open air.
type Course = &'static [u8; 22];
const NAVE: &[Course] = &[
    b".........##...........",
    b"....++...###..........",
    b"..###########.#####...",
    b"####====######====####",
    b"###==..==####==..==###",
    b"##==....==##==....==##",
    b"===......====......===",
    b"##........##........##",
];
const RUIN: &[Course] = &[
    b"...................++.",
    b"..............########",
    b".........#####====####",
    b"........#####==..==###",
    b"........####==....==##",
    b".........====......===",
    b"..........##........##",
];

/// Join adjacent exposed faces of the same material into one strip.
fn strips(n: usize, at: impl Fn(usize) -> Option<Mat>, mut draw: impl FnMut(usize, usize, Mat)) {
    let mut i = 0;
    while i < n {
        let start = i;
        let cover = at(i);
        i += 1;
        while i < n && at(i) == cover {
            i += 1;
        }
        if let Some(m) = cover {
            draw(start, i, m);
        }
    }
}

impl Faces {
    pub(super) fn abbey(&mut self, side: f32) {
        let wall = if side > 0.0 { NAVE } else { RUIN };
        let face = side * WALL_X;
        let x = if side > 0.0 { [face, face + 1.0] } else { [face - 1.0, face] };
        let z = |j: usize| 1.0 + j as f32;
        let y = |i: usize| if i == wall.len() { FLOOR } else { 4.0 + 1.25 * (wall.len() - 1 - i) as f32 };

        // The platform only sees the inner wall, the undersides of the
        // arches and the exposed ends. Even the lowest ledge is 4 m up.
        for (i, row) in wall.iter().enumerate() {
            strips(
                row.len(),
                |j| match row[j] {
                    b'#' => Some(Mat::Dark),
                    b'=' => Some(Mat::Pale),
                    b'+' => Some(Mat::Turf),
                    _ => None,
                },
                |a, b, m| self.along(face, [y(i + 1), y(i)], [z(a), z(b)], -side, m),
            );
            if let Some(below) = wall.get(i + 1) {
                strips(
                    row.len(),
                    |j| (row[j] != b'.' && below[j] == b'.').then_some(Mat::Rock),
                    |a, b, m| self.level(x, y(i + 1), [z(a), z(b)], -1.0, m),
                );
            }
        }
        for j in 0..=wall[0].len() {
            for towards in [-1.0, 1.0] {
                strips(
                    wall.len(),
                    |i| {
                        let left = j > 0 && wall[i][j - 1] != b'.';
                        let right = j < wall[i].len() && wall[i][j] != b'.';
                        (left != right && left == (towards > 0.0)).then_some(Mat::Rock)
                    },
                    |a, b, m| self.across(x, [y(b), y(a)], z(j), towards, m),
                );
            }
        }

        // Buttresses, with a second, shorter step at the central pier.
        // Their bases reach the lowest point of this dry bank.
        let mut stone = |distance, z, width, length, top: f32, mat| {
            self.block([side * distance, (top + FLOOR) * 0.5, z], [width, top - FLOOR, length], mat);
        };
        for z in [2.0, 12.0, 22.0] {
            stone(WALL_X - 0.5, z, 1.0, 2.5, if side < 0.0 && z == 2.0 { 0.25 } else { 1.25 }, Mat::Rock);
        }
        stone(WALL_X - 1.5, 12.0, 1.0, 1.5, -2.0, Mat::Dark);
        if side < 0.0 {
            // A stump, its fallen shaft and pieces of pale coping.
            stone(WALL_X + 0.5, 2.0, 1.0, 2.0, 1.5, Mat::Dark);
            stone(WALL_X - 1.5, 2.0, 1.0, 1.5, -1.0, Mat::Turf);
            stone(19.5, 6.0, 1.0, 5.0, -4.75, Mat::Rock);
            stone(18.25, 5.25, 1.5, 1.5, -5.5, Mat::Pale);
            stone(19.25, 9.5, 1.5, 1.5, -5.0, Mat::Pale);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{column, laid, land, structures::taken, FIELD_X, HALF, PIECE_M};

    #[test]
    fn each_wall_fits_the_building_and_stones_it_replaced() {
        // Quads for the temple (left) and keep (right) with the seven
        // standing stones each site gave up. Six corners per quad.
        for (side, ahead, all) in [(-1.0, 64, 89), (1.0, 83, 108)] {
            let mut f = Faces::default();
            f.abbey(side);
            assert!(f.front.len() <= 6 * ahead);
            assert!(f.front.len() + f.back.len() <= 6 * all);
        }
    }

    #[test]
    fn both_banks_are_dry_reserved_and_outside_the_field() {
        for (piece, side) in [(0, -1.0), (2, 1.0)] {
            let mut f = Faces::default();
            f.abbey(side);
            for v in f.front.iter().chain(&f.back) {
                let [x, y, z] = v.pos;
                assert!(x * side > FIELD_X && (0.0..=PIECE_M as f32).contains(&z));
                assert!(taken(0, piece, x, z));
                assert!(y >= FLOOR);
                // No reaction lights in the tutorial or MIDNIGHT.
                assert!(v.nrm.iter().all(|c| c.abs() < 1.0 + Mat::Glow as u8 as f32));
                if y == FLOOR {
                    let (h, cover) = column(0, &land(0), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32);
                    assert!(h >= 0 && cover != Mat::Flow);
                }
            }
        }
    }

    // Intersect a ray with the actual axis-aligned quads. Corners 0 and 2
    // are opposite ends of a diagonal. Work in the piece's local coordinates.
    fn blocked(f: &Faces, eye: [f32; 3], point: [f32; 3]) -> bool {
        let d = [0, 1, 2].map(|k| point[k] - eye[k]);
        f.front.chunks_exact(6).chain(f.back.chunks_exact(6)).any(|q| {
            let (a, b) = (q[0].pos, q[2].pos);
            let axis = q[0].nrm.iter().position(|&n| n != 0.0).unwrap();
            let t = (a[axis] - eye[axis]) / d[axis];
            t > 0.0
                && (0..3).filter(|&k| k != axis).all(|k| {
                    let v = eye[k] + t * d[k];
                    (a[k].min(b[k])..=a[k].max(b[k])).contains(&v)
                })
        })
    }

    #[test]
    fn both_eyes_see_through_the_archways_on_approach() {
        // Beat zero also covers the stopped ride. Look through the right
        // pair and then the surviving arch on the left, four bars later.
        for (beat, piece, side) in [(0.0, 2, 1.0), (16.0, 0, -1.0)] {
            let placed = laid(0, beat).find(|l| l.piece as usize == piece).unwrap();
            for drop in [false, true] {
                let mut f = Faces { drop, ..Faces::default() };
                f.props(0, piece);
                for x in [-0.032, 0.032] {
                    for height in [1.1, 1.6] {
                        let wall = |y, z| blocked(&f, [x, height, -placed.z], [side * (WALL_X + 0.5), y, z]);
                        assert!(wall(3.0, 12.0)); // Central pier.
                        for z in [7.0, 17.0] {
                            assert_eq!(wall(9.5, z), side > 0.0 || z == 17.0);
                            for dz in [-1.5, 0.0, 1.5] {
                                assert!(!wall(3.0, z + dz) && !wall(4.75, z + dz), "piece {piece}, z {}", z + dz);
                            }
                        }
                    }
                }
            }
        }
    }
}
