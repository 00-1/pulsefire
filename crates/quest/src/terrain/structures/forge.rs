//! Ember Relay. The two furnaces at the start face the ride. Four bars
//! later a third feeds a slag channel down the left bank to the bridge.

use super::{Faces, Mat, BRIDGE, FLOOR, MID, PIECE_M};

// The near end of the channel meets the far wall of the left furnace.
// Its other end turns in towards the valley, above a pool by the bridge.
const TAP: f32 = 10.5;
const LIP: f32 = 4.5;
const BED: f32 = 3.5;
const CHUTE: [f32; 2] = [-23.75, -22.25];

impl Faces {
    pub(super) fn forge(&mut self, piece: usize, side: f32) {
        // Shorter columns in front of the works. Heights are absolute,
        // so even on the steep bank the steps lead up to the fireboxes.
        let mut basalt = |x, z, top: f32, width, mat| {
            self.block([side * x, (top + FLOOR) * 0.5, z], [width, top - FLOOR, width], mat);
        };
        match piece {
            2 => {
                basalt(20.0, 20.5, -3.0, 1.25, Mat::Rock);
                basalt(21.0, 19.0, -1.0, 1.5, Mat::Deep);
                basalt(21.0, 14.5, 1.5, 1.25, Mat::Rock);
                basalt(21.5, 13.0, 3.25, 1.5, Mat::Dark);
                basalt(20.0, 6.5, -2.0, 1.25, Mat::Rock);
                basalt(21.0, 5.0, 0.5, 1.5, Mat::Deep);
                basalt(21.75, 3.25, 2.75, 1.5, Mat::Rock);

                self.furnace(side, 17.75, 5.0, 13.5);
                // A duct across the gap between the furnaces.
                self.block([24.0, 2.5, 12.25], [1.25, 1.0, 6.5], Mat::Rock);
                for z in [10.5, 14.0] {
                    self.block([24.0, 2.5, z], [1.75, 1.5, 0.5], Mat::Pale);
                }
                self.furnace(side, 6.75, 7.0, 18.0);
            }
            0 => {
                basalt(19.5, 19.0, -3.5, 1.5, Mat::Rock);
                basalt(21.0, 17.5, 0.0, 1.5, Mat::Deep);
                basalt(23.5, 18.5, 3.0, 2.25, Mat::Rock);
                basalt(24.0, 21.0, 5.5, 2.5, Mat::Dark);
                basalt(20.0, 11.0, 0.5, 1.75, Mat::Rock);
                basalt(19.5, 5.5, -3.5, 1.5, Mat::Deep);
                basalt(20.0, 3.75, -1.0, 1.5, Mat::Rock);

                // The return pipe steps down onto the high basalt shelf.
                self.block([-24.0, 7.0, 21.0], [1.0, 3.0, 1.0], Mat::Rock);
                self.block([-24.0, 9.0, 20.0], [1.5, 1.5, 3.0], Mat::Leaf);
                self.block([-24.0, 10.0, 19.0], [1.0, 1.0, 1.0], Mat::Rock);
                self.block([-24.0, 11.0, 16.625], [1.0, 1.0, 5.75], Mat::Rock);
                self.furnace(side, TAP + 2.25, 8.0, 16.0);
                self.channel([0.0, TAP]);
                self.trestle(4.0);
            }
            BRIDGE => {
                self.spill();
                self.channel([MID + 1.0, PIECE_M as f32]);
                self.trestle(20.0);
            }
            _ => unreachable!("no forge at the gate"),
        }
    }

    fn furnace(&mut self, side: f32, z: f32, shoulder: f32, top: f32) {
        let x = side * 24.0;
        // Barred fireboxes on both visible walls. Keep the slits
        // just clear of the brickwork.
        for gap in [-1.0, 0.0, 1.0] {
            let fire = [shoulder - 3.25, shoulder - if gap == 0.0 { 1.25 } else { 2.0 }];
            self.along(side * 22.2, fire, [z + gap - 0.25, z + gap + 0.25], -side, Mat::Glow);
            self.across([x + gap - 0.25, x + gap + 0.25], fire, z + 2.3, 1.0, Mat::Glow);
        }
        // Iron sills, stepped shoulders and the pale band below the rim.
        self.block([x, shoulder - 3.75, z], [4.0, 0.5, 5.0], Mat::Leaf);
        self.block([x, (FLOOR + shoulder) * 0.5, z], [3.5, shoulder - FLOOR, 4.5], Mat::Dark);
        self.block([x, shoulder + 0.5, z], [4.25, 1.0, 5.25], Mat::Pale);
        self.block([x, shoulder + 1.75, z], [3.0, 1.5, 3.5], Mat::Rock);
        let base = shoulder + 2.5;
        self.block([x, (base + top - 1.0) * 0.5, z], [2.0, top - 1.0 - base, 2.0], Mat::Dark);
        self.block([x, top - 2.5, z], [2.25, 1.0, 2.25], Mat::Pale);
        self.block([x, top - 0.5, z], [2.75, 1.0, 2.75], Mat::Leaf);
    }

    // Draw only the underside and the open side of the trough. Its two
    // runs meet on a piece boundary, with no end caps across the join.
    fn channel(&mut self, z: [f32; 2]) {
        self.level(CHUTE, BED, z, -1.0, Mat::Dark);
        self.along(CHUTE[1], [BED, LIP], z, 1.0, Mat::Rock);
        self.along(CHUTE[1], [LIP, LIP + 0.5], z, 1.0, Mat::Flow);
    }

    fn trestle(&mut self, z: f32) {
        self.block([-23.0, (BED - 1.0 + FLOOR) * 0.5, z], [1.25, BED - 1.0 - FLOOR, 1.5], Mat::Dark);
        self.block([-23.0, BED - 0.5, z], [1.5, 1.0, 3.5], Mat::Pale);
    }

    fn spill(&mut self) {
        // The upper fall hits a ledge, then spills over a wider lip
        // into the pool. The ledge and basin reach into the hillside.
        let z = [MID - 1.0, MID + 1.0];
        self.block([-19.5, -6.0, MID], [3.0, 4.0, 3.5], Mat::Rock);
        self.level([-20.5, -18.25], -3.95, [MID - 1.5, MID + 1.5], 1.0, Mat::Flow);
        self.block([-19.25, -1.75, MID], [0.5, 4.5, 2.5], Mat::Flow);
        self.block([-20.5, 0.25, MID], [2.0, 0.5, 2.5], Mat::Flow);
        self.block([-20.75, -4.0, MID], [2.5, 8.0, 3.0], Mat::Rock);
        self.block([-21.25, 2.75, MID], [0.5, 4.5, 2.0], Mat::Flow);
        self.block([-22.75, (BED + FLOOR) * 0.5, MID], [1.5, BED - FLOOR, 2.5], Mat::Dark);
        self.level([CHUTE[0], -21.5], BED, z, -1.0, Mat::Dark);
        for towards in [-1.0, 1.0] {
            let end = MID + towards;
            let from = if towards > 0.0 { CHUTE[1] } else { CHUTE[0] };
            self.across([from, -21.5], [BED, LIP], end, towards, Mat::Rock);
            self.across([from, -21.5], [LIP, LIP + 0.5], end, towards, Mat::Flow);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::structures::{side_of, taken, Side, GATE};
    use crate::terrain::{column, grid, laid, land, FIELD_X, HALF, PIECES};

    const EMBER: usize = 2;

    fn bank(piece: usize, drop: bool) -> Faces {
        let (kind, side) = side_of(EMBER, piece).unwrap();
        assert!(kind == Side::Forge);
        let mut f = Faces { drop, ..Faces::default() };
        f.beside(EMBER, piece, kind, side);
        f
    }

    #[test]
    fn each_bank_fits_the_old_mesh_and_keeps_clear_of_the_field() {
        // Approach and total quads for the keep, stack and viaduct plus
        // the four, six and zero clusters of basalt on their banks.
        assert!(side_of(EMBER, GATE).is_none());
        for (piece, side, front, all) in [(0, -1.0, 81, 108), (2, 1.0, 90, 121), (BRIDGE, -1.0, 32, 43)] {
            for drop in [false, true] {
                let f = bank(piece, drop);
                assert!(!f.back.is_empty() && f.front.len() <= 6 * front);
                assert!(f.front.len() + f.back.len() <= 6 * all);
                for v in f.front.iter().chain(&f.back) {
                    let [x, y, z] = v.pos;
                    assert!(x * side > FIELD_X && x.abs() < HALF as f32);
                    assert!((0.0..=PIECE_M as f32).contains(&z) && taken(EMBER, piece, x, z));
                    if y == FLOOR {
                        let (h, m) = column(EMBER, &land(EMBER), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32);
                        assert!(h >= 0 && m != Mat::Flow);
                    }
                }
            }
        }
    }

    #[test]
    fn channel_joins_without_a_gap_or_end_cap_even_across_a_drop() {
        // Compare both ends of every quad touching the boundary, including
        // their encoded material and shade. Only the z coordinate changes.
        let seam = |piece, drop, edge| {
            let f = bank(piece, drop);
            let mut strips = Vec::new();
            for q in f.front.chunks_exact(6).chain(f.back.chunks_exact(6)) {
                let mut corners: Vec<_> = [0, 1, 2, 5]
                    .into_iter()
                    .map(|i| &q[i])
                    .filter(|v| v.pos[2] == edge)
                    .map(|v| ([v.pos[0], v.pos[1]], v.nrm))
                    .collect();
                if !corners.is_empty() {
                    assert_eq!(corners.len(), 2);
                    // Which of two corners comes first depends on the winding.
                    corners.sort_by(|a, b| a.partial_cmp(b).unwrap());
                    strips.push(corners);
                }
            }
            assert_eq!(strips.len(), 3); // underside, stone, slag
            strips
        };
        for left in [false, true] {
            for right in [false, true] {
                assert_eq!(seam(0, left, 0.0), seam(BRIDGE, right, PIECE_M as f32));
            }
        }
    }

    // Check a sightline against the same approach faces as the renderer.
    // The ray reaches the specified surface at t = 1, in piece coordinates.
    fn visible(f: &Faces, eye: [f32; 3], point: [f32; 3], mat: Mat) -> bool {
        let d = [0, 1, 2].map(|i| point[i] - eye[i]);
        let mut found = false;
        for q in f.front.chunks_exact(6) {
            let [a, b] = [q[0].pos, q[2].pos];
            let axis = q[0].nrm.iter().position(|&n| n != 0.0).unwrap();
            let t = (a[axis] - eye[axis]) / d[axis];
            if !(0.0..=1.0001).contains(&t)
                || !(0..3)
                    .filter(|&i| i != axis)
                    .all(|i| (a[i].min(b[i])..=a[i].max(b[i])).contains(&(eye[i] + t * d[i])))
            {
                continue;
            }
            if t < 0.9999 {
                return false;
            }
            found |= q[0].nrm[axis].abs().floor() == 1.0 + mat as u8 as f32;
        }
        found
    }

    #[test]
    fn fireboxes_and_fall_show_between_the_columns_in_both_eyes() {
        // The gallery views, including the stopped ride at beat zero.
        for (piece, beat) in [(2, 0.0), (0, 16.0), (BRIDGE, 24.0)] {
            let bank = laid(EMBER as u8, beat).find(|p| p.piece as usize == EMBER * PIECES + piece).unwrap();
            for drop in [false, true] {
                let mut f = Faces { drop, ..Faces::default() };
                f.ground(EMBER, &grid(EMBER, piece));
                f.props(EMBER, piece);
                for eye in [-0.032, 0.032] {
                    for y in [1.1, 1.6] {
                        let sees = |p, mat| visible(&f, [eye, y, -bank.z], p, mat);
                        match piece {
                            2 => {
                                assert!(sees([22.2, 4.5, 6.75], Mat::Glow));
                                assert!(sees([22.2, 2.5, 17.75], Mat::Glow));
                            }
                            0 => assert!(sees([-22.2, 5.5, 12.75], Mat::Glow)),
                            _ => {
                                assert!(sees([-21.0, 3.0, MID], Mat::Flow));
                                assert!(sees([-19.0, -2.0, MID], Mat::Flow));
                            }
                        }
                    }
                }
            }
        }
    }
}
