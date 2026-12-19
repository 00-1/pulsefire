//! Night Courier's clock tower: a brick tower on the left bank where the
//! viaduct ran, with a lit clock face towards the way and another towards the
//! player, an open belfry with its bell, and a stepped spire with a vane.
//! The hands are the song's signature (`GAME_DESIGN` §5, "stop time"): at
//! rest they stand at ten to twelve; in a drop time stops at midnight, both
//! hands straight up, and the belfry and the slit windows light.
//!
//! All of it stands beyond [`FIELD_X`].

use super::super::*;
use super::{SIDE_X, SIDE_Z};

/// Night Courier.
const THEME: usize = super::city::THEME;
/// The tower's middle across the way, the shaft's width and the clock
/// stage's, square.
const OUT: f32 = SIDE_X + 0.5;
const SHAFT: f32 = 4.2;
const STAGE: f32 = 5.0;
/// Heights over the ground at the tower's middle: the clock stage, the belfry
/// and the spire's foot.
const CLOCK: [f32; 2] = [15.0, 19.6];
const BELFRY: f32 = 23.0;
/// A dial's radius, and the hands: length and steps.
const DIAL: f32 = 1.7;
const MINUTE: f32 = 1.4;
const HOUR: f32 = 0.95;
const STEPS: usize = 4;
/// The hands at rest, in degrees clockwise from twelve: ten to twelve.
const REST: [f32; 2] = [300.0, 355.0];

/// Whether the tower stands at (`x`, `z`) of a piece seen from `side`.
pub(super) fn taken(x: f32, z: f32, side: f32) -> bool {
    x * side > OUT - STAGE / 2.0 - 1.0 && (z - SIDE_Z).abs() < STAGE / 2.0 + 1.0
}

/// The blocks of a hand at `deg` clockwise from twelve, `len` long: their
/// middles' rise over the dial's centre and their offset to the viewer's right.
fn hand(deg: f32, len: f32) -> [[f32; 2]; STEPS] {
    let (s, c) = deg.to_radians().sin_cos();
    std::array::from_fn(|k| {
        let r = len * (k as f32 + 0.5) / STEPS as f32;
        [r * c, r * s]
    })
}

/// Where the hands point: minute, then hour.
fn time(drop: bool) -> [f32; 2] {
    if drop { [0.0; 2] } else { REST }
}

/// A block on a face: `at` is the dial's centre on the wall, `way` the side
/// when the face looks over the way (else it looks at the player); `p` is
/// (up, right, out) from `at`, `s` the size (right, up, out).
fn on_face(at: [f32; 3], way: Option<f32>, [up, right, out]: [f32; 3], [w, h, d]: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    match way {
        // Seen from the way the viewer looks out along `side`: right is z * side.
        Some(side) => ([at[0] - side * out, at[1] + up, at[2] + side * right], [d, h, w]),
        None => ([at[0] + right, at[1] + up, at[2] + out], [w, h, d]),
    }
}

impl Faces {
    /// The clock tower.
    pub(super) fn clock(&mut self, piece: usize, side: f32) {
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let (x, z) = (side * OUT, SIDE_Z);
        let half = STAGE / 2.0;
        let foot = [-1.0f32, 1.0].iter().flat_map(|a| [-1.0f32, 1.0].map(|b| ground(x + a * half, z + b * half))).fold(f32::MAX, f32::min);
        let y = ground(x, z);
        // A plinth sunk into the street, the shaft on it with pale bands.
        self.block([x, (foot - 1.0 + y + 1.2) / 2.0, z], [STAGE, y + 2.2 - foot, STAGE], Mat::Rock);
        let top = y + CLOCK[0];
        self.block([x, (y + 1.2 + top) / 2.0, z], [SHAFT, top - y - 1.2, SHAFT], Mat::Dark);
        for up in [5.5, 10.5] {
            self.block([x, y + up, z], [SHAFT + 0.3, 0.4, SHAFT + 0.3], Mat::Pale);
        }
        // Slit windows up the face towards the way, a lit door to the player.
        let wall = x - side * (SHAFT / 2.0 + 0.02);
        let tall = if self.drop { 1.8 } else { 1.2 };
        for up in [3.0, 8.0, 12.8] {
            let lit = self.drop || up == 8.0;
            self.along(wall, [y + up, y + up + tall], [z - 0.25, z + 0.25], -side, if lit { Mat::Glow } else { Mat::Deep });
        }
        self.across([x - 0.6, x + 0.6], [y + 1.2, y + 3.4], z + SHAFT / 2.0 + 0.02, 1.0, Mat::Glow);
        // The clock stage: a pale course under and over it, a dial on the two
        // faces anyone sees.
        let (lo, hi) = (y + CLOCK[0], y + CLOCK[1]);
        self.block([x, lo + 0.25, z], [STAGE + 0.4, 0.5, STAGE + 0.4], Mat::Pale);
        self.block([x, (lo + hi) / 2.0 + 0.25, z], [STAGE, hi - lo - 0.5, STAGE], Mat::Dark);
        self.block([x, hi + 0.25, z], [STAGE + 0.5, 0.5, STAGE + 0.5], Mat::Pale);
        let mid = (lo + hi) / 2.0 + 0.25;
        self.dial([x - side * half, mid, z], Some(side));
        self.dial([x, mid, z + half], None);
        // The belfry: four posts round the bell, under a slab.
        let (bl, bh) = (hi + 0.5, y + BELFRY);
        for (a, b) in [(-1.0f32, -1.0f32), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            self.block([x + a * (SHAFT / 2.0 - 0.35), (bl + bh) / 2.0, z + b * (SHAFT / 2.0 - 0.35)], [0.7, bh - bl, 0.7], Mat::Dark);
        }
        for (j, w) in [0.8f32, 1.2, 1.6].into_iter().enumerate() {
            self.block([x, bh - 0.6 - 0.5 * j as f32, z], [w, 0.5, w], Mat::Pale);
        }
        if self.drop {
            self.block([x, bl + 0.6, z], [0.7, 0.7, 0.7], Mat::Glow);
        }
        self.block([x, bh + 0.25, z], [STAGE, 0.5, STAGE], Mat::Pale);
        // A stepped spire, a finial and a vane along the way.
        let mut up = bh + 0.5;
        for (w, h) in [(3.8f32, 1.2f32), (2.8, 1.4), (1.8, 1.6), (0.9, 2.0)] {
            self.block([x, up + h / 2.0, z], [w, h, w], Mat::Dark);
            up += h;
        }
        self.block([x, up + 0.6, z], [0.15, 1.2, 0.15], Mat::Dark);
        self.block([x, up + 1.0, z], [0.1, 0.2, 1.4], Mat::Pale);
    }

    /// A clock face: a pale rim, a lit round dial in strips, four dark marks
    /// and the two hands.
    fn dial(&mut self, at: [f32; 3], way: Option<f32>) {
        let [minute, hour] = time(self.drop);
        let mut put = |p: [f32; 3], s: [f32; 3], m: Mat| {
            let (c, s) = on_face(at, way, p, s);
            self.block(c, s, m);
        };
        put([0.0, 0.0, 0.05], [2.0 * DIAL + 0.5, 2.0 * DIAL + 0.5, 0.1], Mat::Pale);
        // A rounded dial: a full-height middle and two shorter sides.
        let a = 0.55 * DIAL;
        put([0.0, 0.0, 0.15], [2.0 * a, 2.0 * DIAL, 0.1], Mat::Glow);
        for r in [-1.0f32, 1.0] {
            put([0.0, r * (a + DIAL) / 2.0, 0.15], [DIAL - a, 1.4 * DIAL, 0.1], Mat::Glow);
        }
        for (u, r) in [(1.0f32, 0.0f32), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
            put([u * 0.8 * DIAL, r * 0.8 * DIAL, 0.25], [0.25, 0.25, 0.1], Mat::Dark);
        }
        for (deg, len, w) in [(minute, MINUTE, 0.26f32), (hour, HOUR, 0.34)] {
            for [u, r] in hand(deg, len) {
                put([u, r, 0.3], [w, w, 0.1], Mat::Dark);
            }
        }
        put([0.0, 0.0, 0.35], [0.3, 0.3, 0.1], Mat::Dark);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::FIELD_SKY;
    use super::super::{side_of, Side};

    fn only(drop: bool, piece: usize, side: f32) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        f.clock(piece, side);
        f
    }

    fn all(f: &Faces) -> impl Iterator<Item = &crate::mesh::Vertex> {
        f.front.iter().chain(&f.back)
    }

    fn is(v: &crate::mesh::Vertex, m: Mat) -> bool {
        let over = v.nrm.iter().map(|c| c * c).sum::<f32>().sqrt() - 1.0 - m as u8 as f32;
        over.abs() < 0.01 || (over - 0.375).abs() < 0.01
    }

    fn count(f: &Faces, m: Mat) -> usize {
        all(f).filter(|v| is(v, m)).count()
    }

    fn tower() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Clock, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    fn at(piece: usize, x: f32, z: f32) -> f32 {
        FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32
    }

    #[test]
    fn one_clock_tower_in_night_courier_only() {
        let n = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Clock, _)))).count();
        assert_eq!(n, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Clock, _)))));
        }
        // On the bank across from the railway.
        assert!(tower().1 < 0.0);
    }

    #[test]
    fn the_tower_stays_beyond_the_field_in_its_piece_and_keeps_houses_off() {
        let (piece, side) = tower();
        for drop in [false, true] {
            let f = only(drop, piece, side);
            assert!(!f.front.is_empty());
            for v in all(&f) {
                assert!(v.pos[0] * side > FIELD_X + 4.0, "{:?}", v.pos);
                assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "{:?}", v.pos);
                assert!(taken(v.pos[0], v.pos[2], side), "{:?}", v.pos);
            }
        }
        assert!(super::super::taken(THEME, piece, side * OUT, SIDE_Z));
        assert!(!super::super::taken(THEME, piece, side * OUT, SIDE_Z + 8.0));
    }

    #[test]
    fn the_tower_stands_in_the_street_and_its_spire_over_the_gates() {
        let (piece, side) = tower();
        let f = only(false, piece, side);
        let peak = all(&f).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(peak > FIELD_SKY + 8.0, "{peak}");
        let low = all(&f).map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        for (a, b) in [(-1.0f32, -1.0f32), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            assert!(low < at(piece, side * OUT + a * STAGE / 2.0, SIDE_Z + b * STAGE / 2.0), "{low}");
        }
        // The dial over the way reads above the targets.
        assert!(at(piece, side * OUT, SIDE_Z) + CLOCK[0] > FIELD_SKY - 4.0);
    }

    #[test]
    fn the_hands_stand_at_ten_to_twelve_and_stop_at_midnight_in_a_drop() {
        // Straight up from the centre, in order, and the minute hand longer.
        for deg in [0.0, 360.0] {
            let h = hand(deg, MINUTE);
            assert!(h.iter().all(|b| b[1].abs() < 1e-5));
            assert!(h.windows(2).all(|w| w[1][0] > w[0][0]));
        }
        assert!(hand(0.0, MINUTE)[STEPS - 1][0] > hand(0.0, HOUR)[STEPS - 1][0]);
        // Ten to twelve: the minute hand up and to the left, the hour hand near twelve.
        let [m, h] = REST.map(|d| hand(d, 1.0)[STEPS - 1]);
        assert!(m[0] > 0.0 && m[1] < -0.2, "{m:?}");
        assert!(h[0] > 0.8 && h[1] < 0.0 && h[1] > -0.2, "{h:?}");
        assert_eq!(time(true), [0.0; 2]);
        assert_eq!(time(false), REST);
        // Every block of a hand stays on the dial.
        for d in REST.into_iter().chain([0.0]) {
            assert!(hand(d, MINUTE).iter().all(|b| b[0].hypot(b[1]) + 0.2 < DIAL));
        }
        let (piece, side) = tower();
        let (plain, lit) = (only(false, piece, side), only(true, piece, side));
        assert!(count(&lit, Mat::Glow) > count(&plain, Mat::Glow));
    }

    #[test]
    fn the_dials_face_the_way_and_the_player() {
        let (piece, side) = tower();
        let f = only(false, piece, side);
        let y = at(piece, side * OUT, SIDE_Z);
        let lit = |v: &&crate::mesh::Vertex| v.pos[1] > y + CLOCK[0] && v.pos[1] < y + CLOCK[1] && is(v, Mat::Glow);
        // Lit faces looking over the way (normal towards the valley) and towards the player.
        assert!(all(&f).filter(lit).any(|v| v.nrm[0] * side < 0.0));
        assert!(all(&f).filter(lit).any(|v| v.nrm[2] > 0.0));
    }
}
