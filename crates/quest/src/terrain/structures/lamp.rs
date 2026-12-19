//! Moth Parade's great lamp: an iron lamp standard taller than the trees, on
//! the left bank where the boulders stood, with ivy up its post, a
//! lamplighter's ladder against it, two lanterns hung from a cross arm and a
//! lit cage at the top. Moths settle on the lamp in pairs, the song's
//! signature (`GAME_DESIGN` §5): wings spread on the glass and the cross arm.
//!
//! All of it stands beyond [`FIELD_X`]. In a drop the lights grow and a second
//! ring of moths gathers round the top lantern, and light pools on the plinth.

use super::super::*;
use super::{SIDE_X, SIDE_Z};

/// Moth Parade.
pub(super) const THEME: usize = 8;
/// The post's height over its plinth, and where the cross arm is on it.
const POST_H: f32 = 22.0;
const ARM_UP: f32 = 18.5;
/// The cross arm reaches this far each way along the bank, its lanterns at
/// the ends.
const ARM: f32 = 2.4;
/// The top lantern's cage: width and height.
const CAGE: [f32; 2] = [2.0, 2.2];
/// Pairs of moths on the lamp, and the extra pairs that gather in a drop.
const PAIRS: usize = 4;
const DROP_PAIRS: usize = 3;
/// How far from the post's centre the lamp keeps trees off.
const REACH: f32 = 3.6;

/// Whether the lamp stands at (`x`, `z`) of a piece seen from `side`.
pub(super) fn taken(x: f32, z: f32, side: f32) -> bool {
    (x * side - SIDE_X).abs() < REACH && (z - SIDE_Z).abs() < REACH
}

/// Where moth pair `k` of `n` rests on the top lantern: on the face towards
/// the way (0) or the one towards the player (1), how far along that face
/// from its middle, and how far up the cage.
fn perch(k: usize, n: usize, ring: usize) -> (usize, f32, f32) {
    let face = (k + ring) % 2;
    let along = 0.2 * (((k * 3 + ring) % n) as f32 / (n - 1).max(1) as f32 - 0.5);
    let up = 0.3 + 1.5 * ((k * 7 + ring * 3) % 5) as f32 / 4.0;
    (face, along, up)
}

impl Faces {
    /// The lamp standard, its lanterns and the moths on them.
    pub(super) fn lamp(&mut self, piece: usize, side: f32) {
        let (x, z) = (side * SIDE_X, SIDE_Z);
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let foot = [-1.0f32, 1.0].iter().flat_map(|a| [-1.0f32, 1.0].map(|b| ground(x + a * 1.6, z + b * 1.6))).fold(f32::MAX, f32::min);
        let y = ground(x, z);
        // A stepped plinth of mossy stone, sunk into the wood's floor.
        let lo = foot - 0.8;
        self.block([x, (lo + y + 0.6) / 2.0, z], [3.2, y + 0.6 - lo, 3.2], Mat::Rock);
        self.block([x, y + 0.9, z], [2.4, 0.6, 2.4], Mat::Rock);
        self.block([x, y + 1.25, z], [2.6, 0.1, 2.6], Mat::Turf);
        let base = y + 1.2;
        // In a drop the lamp throws a pool of light on its plinth.
        if self.drop {
            self.block([x, y + 1.33, z], [2.2, 0.06, 2.2], Mat::Glow);
        }
        // The post, fluted in three lengths, a collar at each join.
        for (j, w) in [0.7f32, 0.55, 0.45].into_iter().enumerate() {
            let (a, b) = (POST_H * j as f32 / 3.0, POST_H * (j + 1) as f32 / 3.0);
            self.block([x, base + (a + b) / 2.0, z], [w, b - a, w], Mat::Dark);
            self.block([x, base + b, z], [w + 0.35, 0.3, w + 0.35], Mat::Dark);
        }
        // Ivy up the side the player sees, thinning as it climbs.
        for j in 0..5 {
            let up = base + 0.8 + 2.4 * j as f32;
            let dx = if j % 2 == 0 { -0.2 } else { 0.25 };
            let s = 0.6 - 0.05 * j as f32;
            self.block([x + dx, up, z + 0.36], [s, s * 1.4, 0.16], Mat::Leaf);
        }
        // The lamplighter's ladder, leaning on the post from the way's side.
        let (lx, top_l) = (x - side * 0.45, base + 9.0);
        for dz in [-0.35, 0.35] {
            self.block([lx - side * 0.6, (y + top_l) / 2.0, z + dz], [0.12, top_l - y, 0.12], Mat::Turf);
        }
        for j in 0..4 {
            self.block([lx - side * 0.6, y + 2.0 * (j + 1) as f32, z], [0.1, 0.1, 0.7], Mat::Turf);
        }
        // The cross arm along the bank, a lantern hung from each end.
        let arm = base + ARM_UP;
        self.block([x, arm, z], [0.3, 0.3, 2.0 * ARM + 0.3], Mat::Dark);
        let hang = if self.drop { 0.8 } else { 0.55 };
        for dz in [-ARM, ARM] {
            self.block([x, arm - 0.5, z + dz], [0.08, 0.7, 0.08], Mat::Dark);
            self.block([x, arm - 0.85 - hang / 2.0, z + dz], [hang, hang, hang], Mat::Glow);
            self.block([x, arm - 0.85, z + dz], [hang + 0.2, 0.12, hang + 0.2], Mat::Dark);
        }
        // The top lantern: a lit cage between iron corners, under a cap and
        // a finial.
        let cage = base + POST_H + 0.3;
        let [cw, ch] = CAGE;
        let glow = if self.drop { cw } else { cw - 0.5 };
        self.block([x, cage + ch / 2.0, z], [glow, ch - 0.3, glow], Mat::Glow);
        for (dx, dz) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            self.block([x + dx * cw / 2.0, cage + ch / 2.0, z + dz * cw / 2.0], [0.14, ch, 0.14], Mat::Dark);
        }
        self.block([x, cage, z], [cw + 0.3, 0.2, cw + 0.3], Mat::Dark);
        self.block([x, cage + ch + 0.2, z], [cw + 0.5, 0.4, cw + 0.5], Mat::Dark);
        self.block([x, cage + ch + 0.65, z], [cw * 0.5, 0.5, cw * 0.5], Mat::Dark);
        self.block([x, cage + ch + 1.2, z], [0.16, 0.7, 0.16], Mat::Dark);
        // Moths in pairs on the glass, wings spread. A drop draws more.
        let rings = if self.drop { 2 } else { 1 };
        for ring in 0..rings {
            let n = if ring == 0 { PAIRS } else { DROP_PAIRS };
            for k in 0..n {
                let (face, along, up) = perch(k, n, ring);
                for mate in [-0.42f32, 0.42] {
                    let y = cage + up + 0.2 * mate;
                    // The second ring sits a little proud of the first.
                    let out = cw / 2.0 + 0.08 + 0.06 * ring as f32;
                    if face == 0 {
                        self.moth([x - side * out, y, z + along + mate], [0.0, 1.0], -side);
                    } else {
                        self.moth([x + side * (along + mate), y, z + out], [1.0, 0.0], 1.0);
                    }
                }
            }
        }
        // And one pair on the cross arm, facing the way.
        for dz in [-0.6 * ARM, 0.6 * ARM + 0.4] {
            self.moth([x - side * 0.2, arm + 0.35, z + dz], [0.0, 1.0], -side);
        }
    }

    /// A moth at rest, flat on what it sits on: pale wings spread across
    /// `dir` (along x or z), a dark body over them, facing `to`.
    fn moth(&mut self, [x, y, z]: [f32; 3], dir: [f32; 2], to: f32) {
        let span = |w: f32| [[x - dir[0] * w, x + dir[0] * w], [z - dir[1] * w, z + dir[1] * w]];
        let lift = 0.02 * to;
        let [xs, zs] = span(0.34);
        let [bx, bz] = span(0.06);
        if dir[1] != 0.0 {
            self.along(x, [y - 0.16, y + 0.16], zs, to, Mat::Pale);
            self.along(x + lift, [y - 0.22, y + 0.2], bz, to, Mat::Dark);
        } else {
            self.across(xs, [y - 0.16, y + 0.16], z, to, Mat::Pale);
            self.across(bx, [y - 0.22, y + 0.2], z + lift, to, Mat::Dark);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{side_of, Side, FIELD_SKY};

    fn only(drop: bool, piece: usize, side: f32) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        f.lamp(piece, side);
        f
    }

    fn all(f: &Faces) -> impl Iterator<Item = &crate::mesh::Vertex> {
        f.front.iter().chain(&f.back)
    }

    /// Whether a vertex is of `m`, lit or in the shade at a wall's foot.
    fn is(v: &crate::mesh::Vertex, m: Mat) -> bool {
        let over = v.nrm.iter().map(|c| c * c).sum::<f32>().sqrt() - 1.0 - m as u8 as f32;
        over.abs() < 0.01 || (over - 0.375).abs() < 0.01
    }

    fn count(f: &Faces, m: Mat) -> usize {
        all(f).filter(|v| is(v, m)).count()
    }

    fn lamp() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Lamp, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn one_lamp_in_moth_parade_only() {
        let n = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Lamp, _)))).count();
        assert_eq!(n, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Lamp, _)))));
        }
    }

    #[test]
    fn the_lamp_stays_beyond_the_field_and_in_its_piece() {
        let (piece, side) = lamp();
        for drop in [false, true] {
            let f = only(drop, piece, side);
            assert!(!f.front.is_empty());
            for v in all(&f) {
                assert!(v.pos[0] * side > FIELD_X + 4.0, "{:?}", v.pos);
                assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "{:?}", v.pos);
                // Inside the ground it keeps trees off, so nothing grows through it.
                assert!((v.pos[0] * side - SIDE_X).abs() <= REACH && (v.pos[2] - SIDE_Z).abs() <= REACH, "{:?}", v.pos);
            }
        }
    }

    #[test]
    fn the_lamp_rises_over_the_gates_and_stands_in_the_ground() {
        let (piece, side) = lamp();
        let f = only(false, piece, side);
        let peak = all(&f).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(peak > FIELD_SKY + 4.0, "{peak}");
        let ground = FLOOR + column(THEME, &land(THEME), (side * SIDE_X + HALF as f32) as i32, piece as i32 * PIECE_M + SIDE_Z as i32).0 as f32;
        let low = all(&f).map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        assert!(low < ground, "{low} over {ground}");
        // Trees keep off the plinth, but not off the far bank.
        assert!(super::super::taken(THEME, piece, side * SIDE_X, SIDE_Z));
        assert!(super::super::taken(THEME, piece, side * (SIDE_X + 2.0), SIDE_Z - 2.0));
        assert!(!super::super::taken(THEME, piece, -side * SIDE_X, SIDE_Z));
    }

    #[test]
    fn moths_settle_in_pairs_and_more_gather_in_a_drop() {
        let (piece, side) = lamp();
        let (plain, lit) = (only(false, piece, side), only(true, piece, side));
        // Only moths are pale, one face each.
        let moths = |f: &Faces| count(f, Mat::Pale) / 6;
        assert_eq!(moths(&plain), 2 * (PAIRS + 1));
        assert_eq!(moths(&lit), 2 * (PAIRS + DROP_PAIRS + 1));
        assert!(count(&lit, Mat::Glow) > count(&plain, Mat::Glow));
        // The perches spread round the lantern and up it.
        for (n, ring) in [(PAIRS, 0), (DROP_PAIRS, 1)] {
            let p: Vec<_> = (0..n).map(|k| perch(k, n, ring)).collect();
            assert!(p.iter().all(|&(_, a, u)| a.abs() + 0.42 + 0.34 <= CAGE[0] / 2.0 && (0.0..CAGE[1]).contains(&u)), "{p:?}");
            assert!(p.iter().any(|q| q.0 != p[0].0) && p.iter().any(|q| q.2 != p[0].2), "{p:?}");
        }
    }
}
