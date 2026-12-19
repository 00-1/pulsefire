//! Copper Circuit. Paired coils over the right mesa. On the left a
//! suspension bridge carries the lines into the transformer hall.

use super::{Faces, Mat, BRIDGE, FLOOR, MID, PIECE_M};

pub(super) const BANK: f32 = 20.0;
const DECK: [f32; 2] = [-23.25, -20.75];
const ROAD: f32 = 5.0;
const HALL: f32 = 3.25;
const LANDING: f32 = 2.5;

impl Faces {
    pub(super) fn substation(&mut self, piece: usize) {
        match piece {
            2 => self.spark_gap(),
            0 => self.power_house(),
            BRIDGE => self.cable_bridge(),
            _ => unreachable!("the truss crosses the other piece"),
        }
    }

    fn spark_gap(&mut self) {
        let x = 23.75;
        // A low plinth joins two stacks of rock. The ribs narrow as
        // they climb the dark cores. Only the opposing contacts flash.
        self.block([x, -3.0, MID], [3.5, 10.0, 8.0], Mat::Rock);
        for sign in [1.0, -1.0] {
            let z = MID + sign * 6.0;
            self.block([x, -2.5, z], [6.0, 11.0, 6.25], Mat::Rock);
            self.block([x, 3.5, z], [5.5, 1.0, 5.5], Mat::Leaf);
            self.block([x, 8.5, z], [2.5, 9.0, 2.5], Mat::Dark);
            for k in 0..4 {
                let w = 5.0 - 0.375 * k as f32;
                self.block([x, 5.75 + 2.0 * k as f32, z], [w, 0.875, w], Mat::Leaf);
            }
            self.block([x, 13.5, z], [3.25, 1.0, 3.25], Mat::Pale);
            self.block([x, 15.0, z], [1.25, 2.0, 1.25], Mat::Dark);
            self.block([x, 16.5, z - sign * 1.25], [1.25, 1.0, 4.0], Mat::Leaf);
            self.block([x, 16.5, z - sign * 3.75], [1.5, 1.5, 1.0], Mat::Glow);
        }
    }

    fn power_house(&mut self) {
        // A stepped bolt in pale relief on the end wall. Keep it
        // unlit: it fills much more of the view than a coil contact.
        let x = -24.0;
        for (row, (left, right)) in [
            (-1.5, -0.25),
            (-1.0, 0.75),
            (-0.25, 1.5),
            (-2.25, 2.25),
            (-1.5, 0.5),
            (-0.75, 1.25),
            (0.0, 2.0),
        ]
        .into_iter()
        .enumerate()
        {
            self.block(
                [x + (left + right) * 0.5, 5.0 + row as f32 * 1.125, 15.375],
                [right - left, 1.125, 0.25],
                Mat::Pale,
            );
        }
        // Deep cooling fins along the valley wall, then the two
        // corner strips and the cornice above the bolt.
        for z in [8.75, 10.25, 11.75, 13.25, 14.75] {
            self.block([-20.75, 7.75, z], [1.0, 9.5, 0.625], Mat::Leaf);
        }
        for dx in [-2.875, 2.875] {
            self.block([x + dx, 8.25, 15.5], [0.625, 9.5, 0.5], Mat::Leaf);
        }
        self.block([x, 2.5, 11.75], [6.5, 21.0, 7.0], Mat::Dark);
        self.block([x, 13.5, 11.75], [7.75, 1.0, 8.0], Mat::Leaf);
        self.block([x, 14.625, 11.75], [6.0, 1.25, 6.0], Mat::Dark);
        // Porcelain bushings around three terminals on the roof.
        for dx in [-2.0, 0.0, 2.0] {
            let h = if dx == 0.0 { 4.5 } else { 3.0 };
            self.block([x + dx, 15.25 + h / 2.0, MID], [0.75, h, 0.75], Mat::Dark);
            for y in [16.0, 17.0] {
                self.block([x + dx, y, MID], [1.375, 0.5, 1.375], Mat::Pale);
            }
        }
        // The feeder wing receives the bridge from the next piece.
        self.feeder([0.0, HALL]);
        self.block([-23.375, 0.0, 5.75], [5.5, 16.0, 5.0], Mat::Dark);
        self.block([-23.375, 8.5, 5.75], [6.25, 1.0, 5.0], Mat::Leaf);
        for y in [3.5, 5.0, 6.5] {
            self.block([-20.375, y, 5.75], [0.5, 0.625, 3.75], Mat::Pale);
        }
    }

    // The deck and a raised copper rail meet across the piece boundary.
    // Both ends run into masonry. Leave off the caps at the join.
    fn feeder(&mut self, z: [f32; 2]) {
        self.level(DECK, ROAD - 1.0, z, -1.0, Mat::Dark);
        self.along(DECK[1], [ROAD - 1.0, ROAD], z, 1.0, Mat::Dark);
        self.along(DECK[1], [ROAD, ROAD + 0.5], z, 1.0, Mat::Leaf);
    }

    fn cable_bridge(&mut self) {
        let x = -22.0;
        // The far abutment turns into the high rock shelf.
        self.feeder([LANDING, PIECE_M as f32]);
        self.block([-25.0, -1.25, LANDING - 1.0], [9.0, 13.5, 2.0], Mat::Rock);

        // Two pylons with insulators at the tips of their crossarms.
        for sign in [1.0, -1.0] {
            let z = MID + sign * 9.0;
            self.block([x, (FLOOR + 16.0) * 0.5, z], [2.0, 16.0 - FLOOR, 1.5], Mat::Dark);
            self.block([x, 3.5, z], [3.0, 1.0, 2.5], Mat::Leaf);
            self.block([x, 16.5, z], [4.0, 1.0, 2.0], Mat::Leaf);
            for dx in [-1.375, 1.375] {
                self.block([x + dx, 17.75, z], [0.875, 1.5, 0.875], Mat::Pale);
            }
        }
        // The main cable sags in steps between the pylons. Four thin
        // hangers pick up the deck, leaving open sky between them.
        self.block([x, 11.0, MID], [0.75, 0.75, 5.0], Mat::Leaf);
        for sign in [1.0, -1.0] {
            for (dz, y, height, depth) in [
                (2.875, 11.5, 1.75, 0.75),
                (4.25, 12.0, 0.75, 2.0),
                (5.625, 12.875, 2.5, 0.75),
                (6.75, 13.75, 0.75, 1.5),
                (7.875, 14.875, 3.0, 0.75),
            ] {
                self.block([x, y, MID + sign * dz], [0.75, height, depth], Mat::Leaf);
            }
            for (dz, top) in [(2.0, 10.625), (6.75, 13.375)] {
                self.block(
                    [x, (ROAD + top) / 2.0, MID + sign * dz],
                    [0.5, top - ROAD, 0.5],
                    Mat::Pale,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::structures::{side_of, taken, Side, GATE};
    use crate::terrain::{grid, FIELD_X, HALF};

    fn circuit() -> usize {
        usize::from(pulsefire_game::catalogue::theme("copper-circuit"))
    }

    #[test]
    fn the_works_stay_on_dry_banks_within_the_old_face_budget() {
        let theme = circuit();
        assert!(side_of(theme, GATE).is_none());
        for drop in [false, true] {
            let (mut front, mut all) = (0, 0);
            for (piece, side) in [(2, 1.0), (0, -1.0), (BRIDGE, -1.0)] {
                assert!(matches!(side_of(theme, piece), Some((Side::Substation, s)) if s == side));
                let mut f = Faces {
                    drop,
                    ..Faces::default()
                };
                f.beside(theme, piece, Side::Substation, side);
                front += f.front.len() / 6;
                all += (f.front.len() + f.back.len()) / 6;
                let g = grid(theme, piece);
                let mut grounded = false;
                for v in f.front.iter().chain(&f.back) {
                    let [x, y, z] = v.pos;
                    assert!(x * side > FIELD_X && x.abs() < HALF as f32);
                    assert!((0.0..=PIECE_M as f32).contains(&z) && taken(theme, piece, x, z));
                    if y == FLOOR {
                        let (h, mat) = g[z as usize + 1][(x + HALF as f32) as usize];
                        assert!(h >= 0 && mat != Mat::Flow);
                        grounded = true;
                    }
                }
                assert!(grounded);
            }
            // Viaduct, stack and keep with zero, six and seven old
            // coils. Spend some of the left bank's share on the pair.
            assert!(front <= 30 + 110 + 140 && all <= 41 + 147 + 186, "{front}/{all} quads");
        }
    }
}
