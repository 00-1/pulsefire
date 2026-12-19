//! Glasswork. A split crown, one high peak and a seam climbing from the
//! bridge. The long pale edges are opaque facets in the terrain palette.

use super::{Faces, Mat, FLOOR};

impl Faces {
    pub(super) fn crystals(&mut self, piece: usize, side: f32) {
        // Distance from the ride, position along the bank, height of the
        // point and steps to reach it. Short splinters grow on the inside.
        let mut prism = |x, z, top, steps| self.prism(side, x, z, top, steps);
        match piece {
            2 => {
                prism(24.25, 6.0, 19.5, 3);
                prism(25.25, 17.5, 16.5, 3);
                prism(25.25, 11.75, 11.5, 2);
                prism(20.5, 20.5, 8.0, 2);
                prism(25.75, 2.0, 13.0, 1);
                prism(20.0, 7.0, 7.0, 1);
                prism(20.5, 10.0, 4.5, 1);
                prism(21.5, 13.5, 9.0, 1);
                prism(20.25, 16.0, 6.0, 1);
            }
            0 => {
                prism(24.75, 11.0, 22.0, 4);
                prism(24.0, 4.75, 11.0, 2);
                prism(25.0, 18.5, 14.5, 2);
                prism(20.0, 10.0, 8.0, 1);
                prism(21.0, 16.0, 5.5, 1);
            }
            _ => {
                prism(23.0, 3.0, 5.25, 1);
                prism(23.0, 6.25, 8.0, 2);
                prism(23.5, 10.5, 10.75, 2);
                prism(24.25, 15.0, 13.5, 2);
                prism(25.25, 20.25, 16.25, 3);
                prism(20.0, 13.0, 5.0, 1);
                prism(20.5, 16.25, 6.5, 1);
            }
        }

        // The seam continues in two low ledges at the foot of the cliff.
        let z = match piece {
            2 => 13.0,
            0 => 12.0,
            _ => 15.0,
        };
        self.block([side * 19.0, -4.0, z], [1.5, 8.0, 5.5], Mat::Rock);
        self.block([side * 18.0, -5.0, z + 1.5], [1.0, 6.0, 2.5], Mat::Turf);
    }

    fn prism(&mut self, side: f32, x: f32, z: f32, top: f32, steps: usize) {
        // Stair-step the near corner of the shaft. The same notch on
        // each tier makes a vertical highlight visible on the approach.
        // The retreating tiers have no exposed undersides. All shoulders
        // are above eye level, so only the upright faces can be seen.
        const UNIT: f32 = 0.75;
        let span = |a: f32, b: f32| if side > 0.0 { [a, b] } else { [-b, -a] };
        let mut foot = FLOOR;
        for i in (0..=steps).rev() {
            let half = (i as f32 + 0.5) * UNIT;
            let (inner, outer) = (x - half, x + half);
            let (far, near) = (z - half, z + half);
            let y = [foot, top - 1.25 * i as f32];
            let cut = if i == 0 { 0.0 } else { UNIT };
            self.along(side * inner, y, [far, near - cut], -side, Mat::Leaf);
            self.across(span(inner + cut, outer), y, near, 1.0, Mat::Turf);
            self.across(span(inner, outer), y, far, -1.0, Mat::Turf);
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
    use crate::terrain::{column, land, FIELD_X, HALF, PIECE_M, TOP_SEEN};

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
}
