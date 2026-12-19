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
        // Set back from the middle so all eight windings fit in the
        // narrower eye. Only the opposing contacts catch the kick.
        let mid = MID - 2.0;
        for sign in [1.0, -1.0] {
            let z = mid + sign * 6.0;
            // Slotted vents just proud of the two visible walls.
            for y in [1.5, 2.0, 2.5] {
                self.across([x - 1.25, x + 1.25], [y, y + 0.25], z + 2.3125, 1.0, Mat::Pale);
                self.along(x - 2.3125, [y, y + 0.25], [z - 1.25, z + 1.25], -1.0, Mat::Pale);
            }
            self.course([x, z], [4.5; 2], [FLOOR, 3.0], Mat::Rock);
            self.course([x, z], [4.25; 2], [3.0, 4.0], Mat::Leaf);
            for k in 0..4 {
                let w = 4.25 - 0.25 * k as f32;
                let mat = if k % 2 == 0 { Mat::Leaf } else { Mat::Pale };
                self.block([x, 5.75 + 2.0 * k as f32, z], [w, 0.875, w], mat);
            }
            self.course([x, z], [2.0; 2], [4.0, 13.0], Mat::Dark);
            self.block([x, 13.5, z], [3.25, 1.0, 3.25], Mat::Pale);
            self.course([x, z], [1.25; 2], [14.0, 16.0], Mat::Dark);
            self.block([x, 16.5, z - sign * 1.25], [1.25, 1.0, 4.0], Mat::Leaf);
            self.block([x, 16.5, z - sign * 3.75], [1.5, 1.5, 1.0], Mat::Glow);
        }
        // The conduit between the bases has no exposed ends.
        let gap = [mid - 3.75, mid + 3.75];
        self.level([x - 0.75, x + 0.75], 0.75, gap, 1.0, Mat::Leaf);
        self.along(x - 0.75, [-0.25, 0.75], gap, -1.0, Mat::Dark);
    }

    fn power_house(&mut self) {
        // A stepped bolt in pale relief on the end wall. Keep it
        // unlit: it fills much more of the view than a coil contact.
        // Project the wall beyond the six-metre shelf at z = 16.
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
                [x + (left + right) * 0.5, 5.75 + row as f32, 16.375],
                [right - left, 1.0, 0.25],
                Mat::Pale,
            );
        }
        // Deep cooling fins along the valley wall, then the two
        // corner strips and the cornice above the bolt.
        for z in [9.0, 10.5, 12.0, 13.5, 15.0] {
            self.block([-20.75, 7.75, z], [1.0, 9.5, 0.625], Mat::Leaf);
        }
        for dx in [-2.875, 2.875] {
            self.block([x + dx, 8.25, 16.5], [0.625, 9.5, 0.5], Mat::Leaf);
        }
        self.block([x, 2.5, 12.25], [6.5, 21.0, 8.0], Mat::Dark);
        self.block([x, 13.5, 12.25], [7.75, 1.0, 9.0], Mat::Leaf);
        self.course([x, MID], [6.0; 2], [14.0, 15.25], Mat::Dark);
        // Porcelain bushings around three terminals on the roof.
        for dx in [-2.0, 0.0, 2.0] {
            let h = if dx == 0.0 { 4.5 } else { 3.0 };
            self.course([x + dx, MID], [0.75; 2], [15.25, 15.25 + h], Mat::Dark);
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
        self.along(DECK[1], [ROAD, ROAD + 0.5], z, 1.0, Mat::Pale);
    }

    fn cable_bridge(&mut self) {
        let x = -22.0;
        // The far abutment turns into the high rock shelf.
        self.feeder([LANDING, PIECE_M as f32]);
        self.block([-25.0, -1.25, LANDING - 1.0], [9.0, 13.5, 2.0], Mat::Rock);

        // Two pylons with insulators at the tips of their crossarms.
        for sign in [1.0, -1.0] {
            let z = MID + sign * 9.0;
            self.course([x, z], [2.0, 1.5], [FLOOR, 16.0], Mat::Dark);
            for y in [12.75, 14.25] {
                self.block([x, y, z], [2.5, 0.625, 1.875], Mat::Pale);
            }
            self.block([x, 3.5, z], [3.0, 1.0, 2.5], Mat::Leaf);
            self.block([x, 16.5, z], [4.0, 1.0, 2.0], Mat::Leaf);
            for dx in [-1.375, 1.375] {
                self.course([x + dx, z], [0.875; 2], [17.0, 18.5], Mat::Pale);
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
                self.course([x, MID + sign * dz], [0.5; 2], [ROAD, top], Mat::Pale);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::structures::{side_of, sightlines::check_view, taken, Side, GATE};
    use crate::terrain::{grid, laid, FIELD_X, HALF, PIECES};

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
                for q in f.front.chunks_exact(6).chain(f.back.chunks_exact(6)) {
                    let spans = (0..3).filter(|&i| q[0].pos[i] != q[2].pos[i]).count();
                    assert_eq!(spans, 2, "a face must have area");
                }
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

    #[test]
    fn the_deck_reaches_both_walls_and_joins_across_a_drop() {
        let ends = |piece, drop, seam, wall, facing| {
            let mut f = Faces {
                drop,
                ..Faces::default()
            };
            f.substation(piece);
            let faces = || f.front.chunks_exact(6).chain(f.back.chunks_exact(6));
            let mut join = Vec::new();
            for q in faces() {
                let [a, b] = [q[0].pos, q[2].pos];
                if a[2] != seam && b[2] != seam {
                    continue;
                }
                // Each strip runs all the way to an end wall. No caps
                // facing each other inside the join.
                assert_eq!(q[0].nrm[2], 0.0);
                assert_eq!(if a[2] == seam { b[2] } else { a[2] }, wall);
                assert!(faces().any(|end| {
                    let [lo, hi] = [end[0].pos, end[2].pos];
                    lo[2] == wall && end[0].nrm[2] * facing > 0.0 && (0..2).all(|i| lo[i] <= a[i] && b[i] <= hi[i])
                }));
                // Material and corner shading ride in the normals.
                for i in [0, 1, 2, 5] {
                    let [x, y, z] = q[i].pos;
                    if z == seam {
                        join.push(([x, y], q[i].nrm));
                    }
                }
            }
            assert_eq!(join.len(), 6); // underside, edge and rail
            // Which of two corners comes first depends on the winding.
            join.chunks_exact_mut(2).for_each(|c| c.sort_by(|a, b| a.partial_cmp(b).unwrap()));
            join
        };
        for hall in [false, true] {
            for bridge in [false, true] {
                let left = ends(0, hall, 0.0, HALL, -1.0);
                let right = ends(BRIDGE, bridge, PIECE_M as f32, LANDING, 1.0);
                assert_eq!(left, right);
            }
        }
    }

    #[test]
    fn both_eyes_see_the_contacts_and_the_spark_gap() {
        // Beat 32 is also the opening view with Reduce Motion. Check
        // the outermost edges against the left eye's 42° right limit
        // a quarter beat later, when the coils are closest in this test.
        let bank = laid(circuit() as u8, 32.25)
            .find(|l| l.piece as usize % PIECES == 2 && !l.behind)
            .unwrap();
        let mut f = Faces::default();
        f.spark_gap();
        for v in &f.front {
            let [x, _, z] = v.pos;
            assert!((x + 0.032) / (-bank.z - z) < 0.9, "right edge at {:?}", v.pos);
        }
        check_view(
            circuit(),
            2,
            32.0,
            &[
                ([23.75, 13.5, 5.625], Some(Mat::Pale)),
                ([23.0, 16.5, 7.75], Some(Mat::Glow)),
                ([23.75, 16.5, 10.0], None),
                ([23.0, 16.5, 12.25], Some(Mat::Glow)),
                ([23.75, 13.5, 17.625], Some(Mat::Pale)),
            ],
        );
    }

    #[test]
    fn both_eyes_see_the_bolt_and_separate_roof_terminals() {
        check_view(
            circuit(),
            0,
            48.0,
            &[
                ([-25.0, 5.75, 16.5], Some(Mat::Pale)),
                ([-24.0, 8.75, 16.5], Some(Mat::Pale)),
                ([-23.0, 11.75, 16.5], Some(Mat::Pale)),
                ([-26.0, 17.875, 12.375], Some(Mat::Dark)),
                ([-25.0, 17.875, MID], None),
                ([-24.0, 19.0, 12.375], Some(Mat::Dark)),
                ([-23.0, 17.875, MID], None),
                ([-22.0, 17.875, 12.375], Some(Mat::Dark)),
            ],
        );
    }

    #[test]
    fn the_cable_dips_over_open_bays_in_both_eyes() {
        check_view(
            circuit(),
            BRIDGE,
            56.0,
            &[
                ([-21.625, 13.75, 5.25], Some(Mat::Leaf)),
                ([-21.75, 9.0, 10.0], Some(Mat::Pale)),
                ([-22.0, 9.0, MID], None),
                ([-21.625, 11.0, MID], Some(Mat::Leaf)),
                ([-22.0, 13.75, MID], None),
                ([-21.75, 9.0, 14.0], Some(Mat::Pale)),
                ([-21.625, 13.75, 18.75], Some(Mat::Leaf)),
            ],
        );
    }
}
