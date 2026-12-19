//! Static Bloom. A flowering trellis on the opening bank, then an open
//! garden tower. Follow its hedge to the lower arch beside the bridge.

use super::{Faces, Mat, BRIDGE, FLOOR, MID, PIECE_M};

enum Wall {
    Along,
    Across,
}

impl Faces {
    pub(super) fn garden(&mut self, piece: usize, side: f32) {
        match piece {
            2 => self.trellis(side, 7.5),
            0 => {
                self.garden_tower();
                self.hedge([0.0, 8.0]);
            }
            BRIDGE => {
                self.flowerbeds();
                self.trellis(side, 5.0);
                self.hedge([20.75, PIECE_M as f32]);
            }
            _ => unreachable!("the overhead gate has its own bank"),
        }
    }

    // A meadow flower turned to face the ride. The petals are longer
    // along the bank to read as a cross on the oblique approach. Stagger
    // the two layers so they never share a face over the centre.
    fn blossom(&mut self, wall: Wall, [x, y, z]: [f32; 3], petal: f32) {
        let mut layer = |offset, depth, width, height, mat| match wall {
            Wall::Along => self.block([x - x.signum() * offset, y, z], [depth, height, width], mat),
            Wall::Across => self.block([x, y, z + offset], [width, height, depth], mat),
        };
        let seed = 0.625 * petal;
        let span = match wall {
            Wall::Along => 4.0,
            Wall::Across => 3.0,
        };
        layer(0.875, 0.25, seed, seed, Mat::Glow);
        layer(0.375, 0.75, span * petal, petal, Mat::Pale);
        layer(0.25, 0.5, span * petal * 0.375, 3.0 * petal, Mat::Pale);
    }

    fn trellis(&mut self, side: f32, spring: f32) {
        let x = side * 22.5;
        self.blossom(Wall::Along, [side * 21.5, spring + 4.5, MID], 1.5);
        for end in [1.0, -1.0] {
            let z = MID + end * 8.0;
            // A pair of tendrils of unequal lengths under each shoulder.
            let long = 3.75 + end;
            for (dz, len) in [(2.75, long), (1.5, 2.0)] {
                self.block([side * 22.0, spring - len / 2.0, z - end * dz], [0.75, len, 0.75], Mat::Leaf);
            }
            self.block([x, -4.5, z], [2.5, 7.0, 2.5], Mat::Rock);
            self.block([x, (spring - 1.0) / 2.0, z], [1.5, spring + 1.0, 1.5], Mat::Dark);
            self.block([x, spring + 0.75, z - end], [2.0, 1.5, 5.0], Mat::Leaf);
            self.block([x, spring + 2.25, z - 3.75 * end], [1.5, 1.5, 4.5], Mat::Turf);
        }
        self.block([x, spring + 3.75, MID], [2.0, 1.5, 8.0], Mat::Leaf);
    }

    fn garden_tower(&mut self) {
        // Face the flower down the ride. On the inner wall it lined up
        // with the left hand mark of the twins on beat 48.
        self.blossom(Wall::Across, [-24.25, 5.25, 13.0], 1.25);
        for (z, len) in [(13.25, 5.0), (12.0, 3.25), (9.0, 1.5), (7.75, 3.0)] {
            self.block([-21.0, 7.5 - len / 2.0, z], [0.75, len, 0.75], Mat::Leaf);
        }
        // Four columns leave sky under a stepped canopy.
        for x in [-22.0, -26.0] {
            for z in [12.5, 8.5] {
                self.block([x, 10.25, z], [0.75, 4.0, 0.75], Mat::Pale);
            }
        }
        let mut tier = |y, width, height, mat| {
            self.block([-24.0, y, 10.5], [width, height, width], mat);
        };
        tier(-0.25, 5.0, 15.5, Mat::Dark);
        tier(7.875, 6.5, 0.75, Mat::Turf);
        tier(12.875, 7.5, 1.25, Mat::Leaf);
        tier(14.25, 5.0, 1.5, Mat::Turf);
        tier(15.75, 3.0, 1.5, Mat::Leaf);
        tier(17.5, 1.25, 2.0, Mat::Pale);

        // The near wall steps down into the meadow.
        self.blossom(Wall::Along, [-21.0, 2.25, 16.0], 1.0);
        for (z, length, top) in [(21.0, 4.0, -1.5), (16.0, 6.0, 2.0)] {
            self.block([-22.0, (FLOOR + top) / 2.0, z], [1.5, top - FLOOR, length], Mat::Dark);
            self.block([-22.0, top + 0.5, z], [2.0, 1.0, length], Mat::Leaf);
        }
    }

    // Only the inner face and top are visible. No end faces where the
    // two lengths meet across the repeat, even at a drop boundary.
    fn hedge(&mut self, z: [f32; 2]) {
        self.along(-22.25, [FLOOR, 0.25], z, 1.0, Mat::Dark);
        self.along(-22.0, [0.25, 1.25], z, 1.0, Mat::Leaf);
        self.level([-23.0, -22.0], 1.25, z, 1.0, Mat::Leaf);
    }

    fn flowerbeds(&mut self) {
        // Two terraced beds flank the path up from the bridge. Vines
        // spill down the retaining walls, with flowers at their ends.
        for end in [1.0, -1.0] {
            let z = MID + end * 6.5;
            let top = end * 1.5;
            self.blossom(Wall::Along, [-19.75, top - 0.75, z], 1.0);
            for (dz, len) in [(0.0, 1.75), (-2.5, 2.25)] {
                self.block([-20.125, top - len / 2.0, z + end * dz], [0.75, len, 0.75], Mat::Leaf);
            }
            self.block([-21.0, (FLOOR + top) / 2.0, z], [1.0, top - FLOOR, 7.0], Mat::Dark);
            self.block([-21.0, top + 0.5, z], [2.5, 1.0, 7.5], Mat::Leaf);
            self.block([-19.5, -6.0, z], [2.0, 4.0, 6.5], Mat::Rock);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::structures::{side_of, taken, Side, GATE};
    use crate::terrain::{column, grid, laid, land, FIELD_X, HALF, PIECES};

    fn bloom() -> usize {
        usize::from(pulsefire_game::catalogue::theme("static-bloom"))
    }

    #[test]
    fn each_garden_bank_fits_its_old_mesh_outside_the_target_field() {
        let theme = bloom();
        assert!(side_of(theme, GATE).is_none());
        // Approach and total quads of the temple, keep and stack with the
        // two, four and seven giant flowers on their respective banks.
        for (piece, side, ahead, all) in [(2, 1.0, 49, 68), (0, -1.0, 80, 107), (BRIDGE, -1.0, 100, 135)] {
            assert!(matches!(side_of(theme, piece), Some((Side::Garden, s)) if s == side));
            for drop in [false, true] {
                let mut f = Faces { drop, ..Faces::default() };
                f.beside(theme, piece, Side::Garden, side);
                let front = f.front.len() / 6;
                let total = front + f.back.len() / 6;
                assert!(front <= ahead && total <= all, "piece {piece}: {front}/{total} quads");
                for v in f.front.iter().chain(&f.back) {
                    let [x, y, z] = v.pos;
                    assert!(x * side > FIELD_X && x.abs() < HALF as f32);
                    assert!((0.0..=PIECE_M as f32).contains(&z) && taken(theme, piece, x, z));
                    if y == FLOOR {
                        let (h, mat) = column(theme, &land(theme), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32);
                        assert!(h >= 0 && mat != Mat::Flow);
                    }
                }
            }
        }
    }

    #[test]
    fn hedge_meets_across_the_repeat_without_a_cap_or_change_of_shade() {
        let edge = |piece, z, drop| {
            let mut f = Faces { drop, ..Faces::default() };
            f.garden(piece, -1.0);
            let mut ends = Vec::new();
            for q in f.front.chunks_exact(6).chain(f.back.chunks_exact(6)) {
                // The four distinct corners of the two triangles.
                for v in [0, 1, 2, 5].map(|i| &q[i]).into_iter().filter(|v| v.pos[2] == z) {
                    assert_eq!(v.nrm[2], 0.0);
                    ends.push(([v.pos[0], v.pos[1]], v.nrm));
                }
            }
            assert_eq!(ends.len(), 6);
            // Which of two corners comes first depends on the winding.
            ends.chunks_exact_mut(2).for_each(|c| c.sort_by(|a, b| a.partial_cmp(b).unwrap()));
            ends
        };
        for drop in [false, true] {
            assert_eq!(edge(0, 0.0, drop), edge(BRIDGE, PIECE_M as f32, !drop));
        }
    }

    // Sample the actual approach mesh, including the ground. A missing
    // intersection means this piece leaves the sightline open.
    fn cover(f: &Faces, eye: [f32; 3], point: [f32; 3]) -> Option<u8> {
        let d = [0, 1, 2].map(|i| point[i] - eye[i]);
        let mut nearest = f32::INFINITY;
        let mut material = None;
        for q in f.front.chunks_exact(6) {
            let [a, b] = [q[0].pos, q[2].pos];
            let n = q[0].nrm;
            let axis = n.iter().position(|&v| v != 0.0).unwrap();
            let t = (a[axis] - eye[axis]) / d[axis];
            if t > 0.0 && t < nearest && (0..3).all(|i| i == axis || (a[i].min(b[i])..=a[i].max(b[i])).contains(&(eye[i] + t * d[i]))) {
                nearest = t;
                material = Some(n[axis].abs() as u8 - 1);
            }
        }
        material
    }

    #[test]
    fn both_eyes_see_the_petals_and_through_the_openings() {
        let theme = bloom();
        // Gallery beats modulo the 32-beat repeat. Beat zero is also
        // the view when Reduce Motion holds the ride still.
        for (piece, beat, hole, blooms) in [
            (2, 0.0, [22.5, 6.0, MID], 1),
            (0, 16.0, [-24.0, 10.25, 10.5], 2),
            (BRIDGE, 24.0, [-22.5, 5.75, MID], 3),
        ] {
            let bank = laid(theme as u8, beat)
                .find(|p| p.piece as usize == theme * PIECES + piece)
                .unwrap();
            for drop in [false, true] {
                let mut f = Faces { drop, ..Faces::default() };
                f.ground(theme, &grid(theme, piece));
                f.props(theme, piece);
                // Use the square faces of the seeds, skipping their thin
                // edges. The petals must show on all four sides of each.
                let seeds: Vec<_> = f
                    .front
                    .chunks_exact(6)
                    .filter(|q| {
                        let [a, b] = [q[0].pos, q[2].pos];
                        a[0] * hole[0].signum() > FIELD_X
                            && q[0].nrm.iter().any(|v| v.abs() == 1.0 + Mat::Glow as u8 as f32)
                            && b[1] - a[1] == (b[0] - a[0]).abs() + (b[2] - a[2]).abs()
                    })
                    .collect();
                assert_eq!(seeds.len(), blooms, "piece {piece}");
                for eye in [-0.032, 0.032] {
                    for y in [1.1, 1.6] {
                        let see = |p| cover(&f, [eye, y, -bank.z], p);
                        assert_eq!(see(hole), None, "piece {piece} at {hole:?}");
                        for q in &seeds {
                            let [a, b] = [q[0].pos, q[2].pos];
                            let [x, y, z] = [0, 1, 2].map(|i| (a[i] + b[i]) * 0.5);
                            let petal = (b[1] - a[1]) / 0.625;
                            assert_eq!(see([x, y, z]), Some(Mat::Glow as u8));
                            if piece == 0 {
                                // The left hand mark at beat 48 reaches a
                                // horizontal tangent of about 0.55.
                                assert!((eye - x) / (-bank.z - z) > 0.60);
                            }
                            for sign in [-1.0, 1.0] {
                                let d = sign * petal;
                                let points = if q[0].nrm[2] > 0.0 {
                                    [[x, y + d, z - 0.5], [x + d, y, z - 0.25]]
                                } else {
                                    [[x + x.signum() * 0.5, y + d, z], [x + x.signum() * 0.25, y, z + 1.5 * d]]
                                };
                                for point in points {
                                    assert_eq!(see(point), Some(Mat::Pale as u8), "piece {piece} at {point:?}");
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
