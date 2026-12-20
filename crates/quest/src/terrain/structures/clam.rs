//! Undertow's giant clam: on the right bank where the shared boulder stack
//! stood, a clam as wide as a house on a reef rock, two corals beside it.
//! It answers the song's signature (`GAME_DESIGN` §5, "a beam drags one hand
//! down, then the swell"): at rest it lies shut, a thin line of light at its
//! lips; in a drop it gapes towards the player, its lid hinged at the back,
//! and shows a pearl as big as a person, while the corals' tips light.
//!
//! All of it stands beyond [`FIELD_X`].

use super::super::*;

/// Undertow.
const THEME: usize = super::wreck::THEME;
/// The clam's middle: how far out from the way and where along the piece.
const OUT: f32 = 24.5;
const ALONG: f32 = 10.0;
/// The reef rock it lies on: its height over the lowest ground under it.
const REEF: f32 = 2.2;
/// The shell in strips from the hinge (back) to the lips (towards the
/// player): each strip's width, the depth of all of them, and the heights of
/// the lower valve and the lid.
const WIDTHS: [f32; 4] = [3.6, 5.0, 5.8, 6.0];
const DEPTH: f32 = 4.8;
const LOW: f32 = 1.2;
const LID: f32 = 0.9;
/// How far the lips part in a drop, and the pearl's size.
const OPEN: f32 = 2.4;
const PEARL: f32 = 1.5;
/// The corals: where they stand from the clam's middle (out, along), how
/// tall they are over the reef.
const CORALS: [(f32, f32, f32); 2] = [(2.4, -3.2, 4.2), (3.0, 2.6, 3.0)];

/// Whether the clam stands at (`x`, `z`) of a piece seen from `side`.
pub(super) fn taken(x: f32, z: f32, side: f32) -> bool {
    x * side > OUT - 4.0 && (z - ALONG).abs() < 5.0
}

/// One strip of the shell, back (0) to front: its middle along the piece and
/// its depth.
fn strip(k: usize) -> (f32, f32) {
    let d = DEPTH / WIDTHS.len() as f32;
    (ALONG - DEPTH / 2.0 + d * (k as f32 + 0.5), d)
}

/// How far a strip of the lid is lifted: nothing at the hinge, `OPEN` at the
/// lips in a drop, shut at rest.
fn lift(k: usize, drop: bool) -> f32 {
    if drop { OPEN * k as f32 / (WIDTHS.len() - 1) as f32 } else { 0.0 }
}

impl Faces {
    /// The clam, its reef and its corals.
    pub(super) fn clam(&mut self, piece: usize, side: f32) {
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let (s, drop) = (side, self.drop);
        let (x, z) = (s * OUT, ALONG);
        let corners = [(-3.0f32, -2.6f32), (-3.0, 2.6), (3.0, -2.6), (3.0, 2.6)];
        let y = corners.iter().map(|&(a, b)| ground(x + a, z + b)).fold(f32::MAX, f32::min);
        // The reef: a broad rock and a darker shoulder further out.
        self.block([x, y + (REEF - 1.5) / 2.0, z], [6.4, REEF + 1.5, 5.6], Mat::Rock);
        self.block([x + s * 2.4, y + REEF / 2.0 - 0.5, z - 1.2], [2.6, REEF + 1.0, 3.2], Mat::Deep);
        let top = y + REEF;
        let lips = top + LOW;
        let n = WIDTHS.len();
        for (k, w) in WIDTHS.into_iter().enumerate() {
            let (sz, d) = strip(k);
            // The lower valve, and over it the lid, ribbed along its crown.
            self.block([x, top + LOW / 2.0, sz], [w, LOW, d + 0.02], Mat::Pale);
            let up = lips + lift(k, drop);
            self.block([x, up + LID / 2.0, sz], [w, LID, d + 0.02], Mat::Pale);
            self.block([x, up + LID + 0.2, sz], [w * 0.55, 0.4, d + 0.02], Mat::Rock);
        }
        let (front, d) = strip(n - 1);
        let face = front + d / 2.0 + 0.03;
        let half = WIDTHS[n - 1] * 0.35;
        if drop {
            // Gaping: a frill of mantle along the lower lip, the pearl on it.
            self.across([x - half, x + half], [lips - 0.35, lips], face, 1.0, Mat::Leaf);
            self.block([x, lips + PEARL / 2.0, front - 0.2], [PEARL; 3], Mat::Glow);
        } else {
            // Shut: light shows only where the lips meet.
            self.across([x - half, x + half], [lips - 0.12, lips + 0.12], face, 1.0, Mat::Glow);
        }
        // Two corals on the reef: a stem, a branch, and a tip that lights.
        for (out, along, h) in CORALS {
            let (cx, cz) = (x + s * out, z + along);
            self.block([cx, top + h / 2.0 - 0.5, cz], [0.6, h + 1.0, 0.6], Mat::Leaf);
            self.block([cx + s * 0.6, top + h * 0.65, cz], [0.5, h * 0.45, 0.5], Mat::Leaf);
            let tip = if drop { Mat::Glow } else { Mat::Pale };
            self.block([cx, top + h + 0.3, cz], [0.8, 0.6, 0.8], tip);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{side_of, Side};
    use crate::terrain::{count as count_of, spot};

    fn only(drop: bool, piece: usize, side: f32) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        f.clam(piece, side);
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

    fn clam() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Clam, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    fn at(piece: usize, x: f32, z: f32) -> f32 {
        FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32
    }

    #[test]
    fn one_clam_in_undertow_only_where_the_stack_stood() {
        let n = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Clam, _)))).count();
        assert_eq!(n, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Clam, _)))));
        }
        assert!((0..PIECES).all(|p| !matches!(side_of(THEME, p), Some((Side::Stack, _)))));
        // The wreck lies on the left bank; the clam has the right.
        let (_, side) = clam();
        assert!(side > 0.0);
    }

    #[test]
    fn the_clam_stays_beyond_the_field_in_its_piece_and_keeps_props_off() {
        let (piece, side) = clam();
        for drop in [false, true] {
            let f = only(drop, piece, side);
            assert!(!f.front.is_empty());
            for v in all(&f) {
                assert!(v.pos[0] * side > FIELD_X + 3.0, "{:?}", v.pos);
                assert!(v.pos[0].abs() < HALF as f32 + 1.0, "{:?}", v.pos);
                assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "{:?}", v.pos);
                assert!(v.pos.iter().all(|c| c.is_finite()));
                assert!(taken(v.pos[0], v.pos[2], side), "{:?}", v.pos);
            }
        }
        assert!(super::super::taken(THEME, piece, side * OUT, ALONG));
        assert!(!super::super::taken(THEME, piece, -side * OUT, ALONG));
        assert!(!super::super::taken(THEME, piece, side * OUT, PIECE_M as f32 - 1.0));
        for k in 0..count_of(THEME).0 + count_of(THEME).1 {
            if let Some(([x, _, z], _)) = spot(THEME, piece, k) {
                assert!(!taken(x, z, side), "prop at {x}, {z}");
            }
        }
    }

    #[test]
    fn it_lies_on_its_reef_sunk_into_the_sand() {
        let (piece, side) = clam();
        let f = only(false, piece, side);
        let low = all(&f).map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        for (a, b) in [(-3.0f32, -2.6f32), (-3.0, 2.6), (3.0, -2.6), (3.0, 2.6)] {
            assert!(low < at(piece, side * OUT + a, ALONG + b) - 0.5);
        }
        // The shell fans out from the hinge to the lips, its strips meet, and
        // the lid's front reaches past the pearl.
        assert!(WIDTHS.windows(2).all(|w| w[0] < w[1]));
        for k in 1..WIDTHS.len() {
            let ((a, da), (b, db)) = (strip(k - 1), strip(k));
            assert!((a + da / 2.0 - (b - db / 2.0)).abs() < 1e-4);
        }
        assert!(strip(0).0 - strip(0).1 / 2.0 > ALONG - DEPTH / 2.0 - 1e-4);
        assert!(OPEN > PEARL + 0.4);
        // Each step of the open lid overlaps the next, so it reads as one lid.
        assert!(lift(1, true) - lift(0, true) < LID);
        // The corals stand out over the shut shell.
        let peak = all(&f).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        let y = [(-3.0f32, -2.6f32), (-3.0, 2.6), (3.0, -2.6), (3.0, 2.6)].map(|(a, b)| at(piece, side * OUT + a, ALONG + b)).into_iter().fold(f32::MAX, f32::min);
        let shell = y + REEF + LOW + LID + 0.4;
        assert!(peak > shell, "{peak} {shell}");
    }

    #[test]
    fn in_a_drop_it_gapes_towards_the_player_and_shows_its_pearl() {
        let (piece, side) = clam();
        let (plain, lit) = (only(false, piece, side), only(true, piece, side));
        // The lid's highest point near the lips: shut at rest, high in a drop;
        // at the hinge it does not move.
        // Each strip's rib is told by its half width.
        let crown = |f: &Faces, k: usize| {
            all(f).filter(|v| is(v, Mat::Rock) && v.nrm[1] > 0.0 && ((v.pos[0] * side - OUT).abs() - WIDTHS[k] * 0.275).abs() < 1e-3).map(|v| v.pos[1]).fold(f32::MIN, f32::max)
        };
        let n = WIDTHS.len();
        assert!((crown(&lit, n - 1) - crown(&plain, n - 1) - OPEN).abs() < 1e-3);
        assert!((crown(&lit, 0) - crown(&plain, 0)).abs() < 1e-3);
        // On the shell: a pearl's worth of light in a drop, a line of it at rest.
        let pearl = |f: &Faces| all(f).filter(|v| is(v, Mat::Glow) && (v.pos[0] * side - OUT).abs() < WIDTHS[WIDTHS.len() - 1] / 2.0).count();
        assert_eq!(pearl(&plain), 6);
        assert!(pearl(&lit) >= 6 * 4);
        assert!(count(&lit, Mat::Glow) > count(&plain, Mat::Glow) + 24);
        // The corals' tips are pale at rest and lit in a drop.
        assert!(count(&lit, Mat::Pale) < count(&plain, Mat::Pale));
        assert!(count(&lit, Mat::Leaf) > count(&plain, Mat::Leaf));
    }
}
