//! Night Courier's elevated railway: a deck on pillars along the right of the
//! streets the whole way round, a lamp mast on every bar line, and on one
//! piece a station with a train standing in it, its windows lit.
//!
//! In a drop the masts' lamps grow and the deck's light runs unbroken, so the
//! line takes the place of that side's avenue. Everything stands beyond
//! [`FIELD_X`] and the houses keep clear of it ([`taken`]).

use super::super::*;

/// Night Courier.
pub(super) const THEME: usize = 11;
/// The deck's middle across the way and its middle in height. The ground
/// below climbs to about 4 m, so the deck stands clear of every step.
pub(super) const RAIL_X: f32 = 20.6;
pub(super) const DECK: f32 = 6.0;
const DECK_W: f32 = 3.2;
/// The piece with the station and the train.
pub(super) const STATION: usize = 3;
/// Pillars stand this far into a piece; the masts on its two bar lines.
const PILLARS: [f32; 3] = [4.0, 12.0, 20.0];
pub(super) const MASTS: [f32; 2] = [0.7, 12.7];
/// The station reaches this far out; houses stand their width beyond it.
pub(super) const OUTER: f32 = 23.9;
const HOUSES_FROM: f32 = 26.5;

/// Whether the railway, or the room the houses leave it, is at `x`.
pub(super) fn taken(theme: usize, x: f32) -> bool {
    theme == THEME && (RAIL_X - DECK_W / 2.0 - 0.4..HOUSES_FROM).contains(&x)
}

/// The train's cars: the middle of each along the piece, and their length.
const CARS: [f32; 3] = [4.5, 11.5, 18.5];
const CAR_L: f32 = 6.6;

impl Faces {
    pub(super) fn railway(&mut self, piece: usize) {
        let (x0, x1) = (RAIL_X - DECK_W / 2.0, RAIL_X + DECK_W / 2.0);
        let (lo, hi) = (DECK - 0.5, DECK + 0.5);
        let len = PIECE_M as f32;
        // Only the underside and the face towards the way are ever seen.
        self.level([x0, x1], lo, [0.0, len], -1.0, Mat::Dark);
        self.along(x0, [lo, hi], [0.0, len], -1.0, Mat::Dark);
        self.along(x0, [hi, hi + 0.6], [0.0, len], -1.0, Mat::Pale);
        // A line of light under the parapet: in dashes, or unbroken in a drop.
        let dashes: &[[f32; 2]] = if self.drop { &[[0.0, len]] } else { &[[2.0, 5.0], [8.0, 11.0], [14.0, 17.0], [20.0, 23.0]] };
        for &z in dashes {
            self.along(x0 - 0.02, [lo + 0.2, lo + 0.45], z, -1.0, Mat::Glow);
        }
        for z in PILLARS {
            let foot = FLOOR + column(THEME, &land(THEME), (RAIL_X + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32 - 1.0;
            self.block([RAIL_X, (foot + lo) / 2.0, z], [1.2, lo - foot, 1.2], Mat::Dark);
            self.block([RAIL_X, lo - 0.3, z], [2.8, 0.6, 1.6], Mat::Dark);
        }
        // A mast at the deck's far edge, its arm over the track, a lamp at
        // the near end: one passes on every downbeat.
        for z in MASTS {
            self.block([x1 - 0.1, hi + 2.0, z], [0.3, 4.0, 0.3], Mat::Dark);
            self.block([RAIL_X, hi + 3.9, z], [DECK_W, 0.25, 0.25], Mat::Dark);
            let s = if self.drop { 0.8 } else { 0.45 };
            self.block([x0 + 0.3, hi + 3.6, z], [s, s, s], Mat::Glow);
        }
        if piece == STATION {
            self.station();
        }
    }

    /// A platform and a roof beyond the track, and a train of three cars.
    fn station(&mut self) {
        let hi = DECK + 0.5;
        let (x1, len) = (RAIL_X + DECK_W / 2.0, 18.0);
        let mid = PIECE_M as f32 / 2.0;
        self.block([(x1 + OUTER) / 2.0, hi - 0.1, mid], [OUTER - x1, 0.8, len], Mat::Pale);
        for j in 0..4 {
            self.block([OUTER - 0.3, hi + 2.4, mid + 6.0 * (j as f32 - 1.5)], [0.4, 4.8, 0.4], Mat::Dark);
        }
        let roof = hi + 5.0;
        self.block([(RAIL_X - 1.4 + OUTER) / 2.0, roof, mid], [OUTER - RAIL_X + 1.4, 0.4, len], Mat::Dark);
        // Its name, in light along the roof's edge.
        self.along(RAIL_X - 1.42, [roof + 0.2, roof + 1.0], [mid - 3.0, mid + 3.0], -1.0, Mat::Glow);
        self.block([RAIL_X - 1.1, roof + 0.6, mid], [0.6, 0.8, 6.6], Mat::Dark);
        for (c, z) in CARS.into_iter().enumerate() {
            let floor = hi + 0.6;
            self.block([RAIL_X, hi + 0.3, z], [2.0, 0.6, CAR_L - 0.8], Mat::Deep);
            self.block([RAIL_X, floor + 1.2, z], [2.6, 2.4, CAR_L], Mat::Dark);
            self.along(RAIL_X - 1.32, [floor + 2.2, floor + 2.4], [z - CAR_L / 2.0, z + CAR_L / 2.0], -1.0, Mat::Pale);
            for w in 0..4 {
                let lit = self.drop || rnd(c as i32, w, 2200) < 0.7;
                let at = z - CAR_L / 2.0 + 0.6 + 1.4 * w as f32;
                self.along(RAIL_X - 1.32, [floor + 1.1, floor + 1.9], [at, at + 1.0], -1.0, if lit { Mat::Glow } else { Mat::Pale });
            }
        }
        // Headlamps on the end that comes towards the player.
        let front = CARS[2] + CAR_L / 2.0 + 0.02;
        for dx in [-0.8, 0.8] {
            self.across([RAIL_X + dx - 0.25, RAIL_X + dx + 0.25], [hi + 1.0, hi + 1.4], front, 1.0, Mat::Glow);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{gate, side_of, Gate, SIDE_X};

    fn faces(piece: usize, drop: bool) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        f.railway(piece);
        f
    }

    fn all(f: &Faces) -> impl Iterator<Item = &crate::mesh::Vertex> {
        f.front.iter().chain(&f.back)
    }

    /// Square metres of lit faces: each quad is two triangles of six corners.
    fn glow(f: &Faces) -> f32 {
        let v: Vec<_> = all(f).collect();
        v.chunks(3)
            .filter(|t| (t[0].nrm.iter().map(|c| c * c).sum::<f32>().sqrt() - 1.0 - Mat::Glow as u8 as f32).abs() < 0.01)
            .map(|t| {
                let [a, b] = [1, 2].map(|i| [0, 1, 2].map(|k| t[i].pos[k] - t[0].pos[k]));
                let c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
                0.5 * c.iter().map(|x| x * x).sum::<f32>().sqrt()
            })
            .sum()
    }

    #[test]
    fn the_railway_stays_beside_the_field_and_clear_of_the_ground() {
        let l = land(THEME);
        for piece in 0..PIECES {
            for drop in [false, true] {
                for v in all(&faces(piece, drop)) {
                    assert!(v.pos[0] > FIELD_X + 1.0 && v.pos[0] <= OUTER + 0.01, "piece {piece}: {:?}", v.pos);
                    assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]));
                }
            }
            // The deck is above every step below it, all the way round.
            for z in 0..PIECE_M {
                for x in [RAIL_X - DECK_W / 2.0, RAIL_X + DECK_W / 2.0 - 0.01] {
                    let y = FLOOR + column(THEME, &l, (x + HALF as f32) as i32, piece as i32 * PIECE_M + z).0 as f32;
                    assert!(y < DECK - 1.0, "piece {piece} z {z}: ground at {y}");
                }
            }
        }
    }

    #[test]
    fn houses_and_other_structures_keep_clear_of_the_line() {
        for piece in 0..PIECES {
            for k in 0..count(THEME).0 + count(THEME).1 {
                if let Some(([x, ..], _)) = spot(THEME, piece, k) {
                    // The widest house is 5 m.
                    assert!(x < 0.0 || x < RAIL_X - DECK_W / 2.0 - 0.4 || x - 2.5 >= OUTER, "piece {piece}: house at {x}");
                }
            }
            if let Some((_, side)) = side_of(THEME, piece) {
                let reach = if piece == STATION { OUTER } else { RAIL_X + DECK_W / 2.0 };
                assert!(side < 0.0 || SIDE_X - 2.7 > reach + 0.5, "piece {piece}");
            }
        }
        assert!(gate(THEME) == Gate::Truss && 18.4 + 0.5 < RAIL_X - DECK_W / 2.0);
        assert!(!taken(THEME - 1, RAIL_X) && taken(THEME, RAIL_X) && !taken(THEME, -RAIL_X));
    }

    #[test]
    fn the_masts_mark_the_bar_lines_and_light_up_in_a_drop() {
        // Bars are half a piece: the avenue's pairs stand at the same places.
        for z in MASTS {
            let bar = 4.0 * RIDE_M_PER_BEAT as f32;
            assert!((z - 0.7).rem_euclid(bar) < 1e-4, "{z}");
        }
        for piece in 0..PIECES {
            let (plain, lit) = (faces(piece, false), faces(piece, true));
            assert!(glow(&lit) > 1.5 * glow(&plain) && glow(&plain) > 2.0, "piece {piece}: {} {}", glow(&plain), glow(&lit));
            // The lit train stands on one piece only.
            assert_eq!(glow(&plain) > 10.0, piece == STATION, "piece {piece}: {}", glow(&plain));
        }
    }
}
