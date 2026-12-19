//! Static Bloom. A flowering trellis on the opening bank, then an open
//! garden tower. Follow its hedge to the lower arch beside the bridge.

use super::{Faces, Mat, BRIDGE, FLOOR, MID, PIECE_M};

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
                self.trellis(side, 3.5);
                self.hedge([20.75, PIECE_M as f32]);
            }
            _ => unreachable!("the overhead gate has its own bank"),
        }
    }

    // A meadow flower turned to face the ride. The petals are longer
    // along the bank to read as a cross on the oblique approach. Stagger
    // the two layers so they never share a face over the centre.
    fn blossom(&mut self, [x, y, z]: [f32; 3], petal: f32) {
        let at = |inset| [x - x.signum() * inset, y, z];
        let seed = 0.625 * petal;
        self.block(at(0.875), [0.25, seed, seed], Mat::Glow);
        self.block(at(0.375), [0.75, petal, 4.0 * petal], Mat::Pale);
        self.block(at(0.25), [0.5, 3.0 * petal, 1.5 * petal], Mat::Pale);
    }

    fn trellis(&mut self, side: f32, spring: f32) {
        let x = side * 22.5;
        self.blossom([side * 21.5, spring + 4.5, MID], 1.5);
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
        // A flower on the masonry, with two runners below the balcony.
        self.blossom([-21.5, 5.0, 10.5], 1.25);
        for (z, len) in [(13.25, 5.0), (7.75, 3.0)] {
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
        self.blossom([-21.0, 2.25, 16.0], 1.0);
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
            self.blossom([-19.75, top - 1.25, z], 1.0);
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
    use crate::terrain::{column, land, FIELD_X, HALF};

    #[test]
    fn each_garden_bank_fits_its_old_mesh_outside_the_target_field() {
        let theme = usize::from(pulsefire_game::catalogue::theme("static-bloom"));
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
}
