//! Glasswork. A split crown, one high peak and a seam climbing from the
//! bridge. The long pale edges are opaque facets in the terrain palette.

use super::{Faces, Mat, FLOOR};

impl Faces {
    pub(super) fn crystals(&mut self, piece: usize, side: f32) {
        // Draw inwards-facing ledges and short splinters before the
        // taller shafts they hide. Within a row, start at the near end.
        let z = match piece {
            2 => 13.0,
            0 => 12.0,
            _ => 15.0,
        };
        self.block([side * 18.5, -5.5, z + 1.5], [1.0, 5.0, 2.5], Mat::Turf);
        self.block([side * 19.5, -4.5, z], [1.5, 7.0, 5.5], Mat::Rock);

        // Distance from the ride, position along the bank, height of the
        // point and steps to reach it.
        let mut prism = |x, z, top, steps| self.prism(side, x, z, top, steps);
        match piece {
            2 => {
                prism(21.5, 20.5, 6.0, 2);
                prism(21.0, 16.0, 4.5, 1);
                prism(22.0, 13.5, 7.0, 1);
                prism(21.5, 10.0, 4.0, 1);
                prism(21.0, 7.0, 6.0, 1);
                prism(25.5, 17.5, 16.5, 3);
                prism(25.5, 11.5, 10.0, 2);
                prism(24.5, 6.0, 19.5, 3);
                prism(26.0, 2.0, 12.0, 1);
            }
            0 => {
                prism(21.5, 16.0, 4.5, 1);
                prism(21.0, 10.0, 6.0, 1);
                prism(25.0, 18.5, 13.0, 2);
                prism(25.0, 11.0, 22.0, 4);
                prism(24.0, 4.5, 10.5, 2);
            }
            _ => {
                prism(21.5, 16.5, 5.5, 1);
                prism(21.0, 13.0, 4.0, 1);
                prism(25.5, 20.0, 16.25, 3);
                prism(24.5, 15.0, 13.5, 2);
                prism(23.5, 10.5, 10.75, 2);
                prism(23.0, 6.5, 8.0, 2);
                prism(23.0, 3.0, 5.25, 1);
            }
        }
    }

    fn prism(&mut self, side: f32, x: f32, z: f32, top: f32, steps: usize) {
        // Stair-step the near corner of the shaft. The same notch on
        // each tier makes a vertical highlight visible on the approach.
        // The retreating tiers have no exposed undersides. All shoulders
        // are above eye level, so only the upright faces can be seen.
        const UNIT: f32 = 0.5;
        let span = |a: f32, b: f32| if side > 0.0 { [a, b] } else { [-b, -a] };
        let mut foot = FLOOR;
        for i in (0..=steps).rev() {
            let half = (i as f32 + 0.5) * UNIT;
            let (inner, outer) = (x - half, x + half);
            let (far, near) = (z - half, z + half);
            let y = [foot, top - 1.25 * i as f32];
            let cut = if i == 0 { 0.0 } else { UNIT };
            self.along(side * inner, y, [far, near - cut], -side, Mat::Leaf);
            // Paler facets on the cut point than on the blue shaft.
            let end = if i == steps { Mat::Turf } else { Mat::Pale };
            self.across(span(inner + cut, outer), y, near, 1.0, end);
            self.across(span(inner, outer), y, far, -1.0, end);
            if cut > 0.0 {
                self.across(span(inner, inner + cut), y, near - cut, 1.0, Mat::Leaf);
                self.along(side * (inner + cut), y, [near - cut, near], -side, Mat::Pale);
            }
            foot = y[1];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::structures::{side_of, taken, Side};
    use crate::terrain::{column, laid, land, FIELD_X, HALF, PIECES, PIECE_M, TOP_SEEN};

    const GLASS: usize = 1;

    #[test]
    fn each_bank_fits_the_landmarks_it_replaces() {
        // Front and total quads for the stack, temple and keep, including
        // the four, seven and four ordinary spires on their respective banks.
        for (piece, front, all) in [(0, 57, 76), (2, 96, 128), (3, 71, 94)] {
            let (kind, side) = side_of(GLASS, piece).unwrap();
            assert!(kind == Side::Crystal);
            let mut f = Faces::default();
            f.crystals(piece, side);
            assert!(!f.back.is_empty() && f.front.len() <= 6 * front);
            assert!(f.front.len() + f.back.len() <= 6 * all);
        }
        assert!(side_of(GLASS, 1).is_none());
    }

    #[test]
    fn the_vein_meets_dry_ground_and_keeps_clear_of_targets_and_lamps() {
        let canyon = land(GLASS);
        for (piece, side) in [(0, -1.0), (2, 1.0), (3, -1.0)] {
            let mut f = Faces::default();
            f.crystals(piece, side);
            for v in f.front.iter().chain(&f.back) {
                let [x, y, z] = v.pos;
                assert!(x * side > FIELD_X && x.abs() < HALF as f32);
                assert!((0.0..PIECE_M as f32).contains(&z) && taken(GLASS, piece, x, z));
                assert!(v.nrm.iter().all(|c| c.abs() < 1.0 + Mat::Glow as u8 as f32));
                if y == FLOOR {
                    let (h, m) = column(GLASS, &canyon, (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32);
                    assert!(h >= 0 && m != Mat::Flow);
                } else if y > 0.0 {
                    // No missing upward faces on the taper.
                    assert!(y > TOP_SEEN);
                }
            }
        }
    }

    // Project the top edge of each upright quad and sample the highest
    // one at horizontal tangent x. All these faces are ahead of the eye.
    fn skyline(f: &Faces, z: f32, eye: f32, height: f32, x: f32) -> f32 {
        let mut high = 0.0_f32;
        for q in f.front.chunks_exact(6).filter(|q| q[0].nrm[1] == 0.0) {
            let [l, r] = [0, 2].map(|i| {
                let depth = -z - q[i].pos[2];
                [(q[i].pos[0] - eye) / depth, (q[2].pos[1] - height) / depth]
            });
            let t = (x - l[0]) / (r[0] - l[0]);
            if (0.0..=1.0).contains(&t) {
                high = high.max(l[1] + t * (r[1] - l[1]));
            }
        }
        high
    }

    #[test]
    fn both_eyes_read_the_split_crown_single_peak_and_climbing_seam() {
        // Horizontal tangents on either side of each peak or notch.
        // At the gallery beats the same piece is also in view as at
        // beats 0 (the stopped ride), 16 and 24.
        for (piece, beat, bearings) in [
            (2, 0.0, [0.58, 0.70, 0.83]),
            (0, 16.0, [-0.56, -0.67, -0.82]),
            (3, 24.0, [-0.54, -0.68, -0.86]),
        ] {
            let bank = laid(GLASS as u8, beat)
                .find(|p| p.piece as usize == GLASS * PIECES + piece)
                .unwrap();
            for drop in [false, true] {
                let mut f = Faces {
                    drop,
                    ..Faces::default()
                };
                f.props(GLASS, piece);
                for eye in [-0.032, 0.032] {
                    for height in [1.1, 1.6] {
                        let [a, b, c] = bearings.map(|x| skyline(&f, bank.z, eye, height, x));
                        // 0.05 vertically is about 22 pixels per eye.
                        match piece {
                            2 => assert!(a.min(c) > b + 0.05 && b > 0.0),
                            0 => assert!(b > a.max(c) + 0.05),
                            _ => assert!(a > 0.0 && b > a + 0.05 && c > b + 0.05),
                        }
                    }
                }
            }
        }
    }
}
