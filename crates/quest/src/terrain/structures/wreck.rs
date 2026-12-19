//! Undertow's wreck: a ship sunk on the left bank where the temple stood,
//! lying along the way. The sea dragged its bow down into the sand bank and
//! its stern rides up towards the player on a rock, the song's signature
//! (`GAME_DESIGN` §5, "a beam drags one hand down, then the swell"). A broken
//! mast leans out from the way with a lantern in its crow's nest and a torn
//! sail on its yard; kelp grows from the deck, a lit cabin and stern windows
//! face the player, and the anchor chain runs from the bow to the sand.
//!
//! All of it stands beyond [`FIELD_X`]. In a drop every porthole lights and
//! grows, the lantern grows, and bubbles rise from a breach amidships.

use super::super::*;

/// Undertow.
pub(super) const THEME: usize = 6;
/// The hull: how far out from the way its middle is, its beam, and its
/// height from keel to deck.
const HULL_OUT: f32 = 23.6;
const BEAM: f32 = 4.2;
const DEPTH: f32 = 4.0;
/// Its bow and stern along the piece, and the lengths it is built in.
const BOW: f32 = 2.5;
const STERN: f32 = 19.5;
const SEGS: usize = 8;
/// How far the bow is sunk under the sand, and how far the stern's keel
/// rides above it.
const DIP: f32 = 3.0;
const LIFT: f32 = 1.2;
/// The mast's foot along the hull, its lengths, and how far each leans out.
const MAST_SEG: usize = 3;
const MAST_LENGTHS: usize = 5;
const MAST_STEP: f32 = 3.0;
const LEAN: f32 = 0.7;
/// Bubbles over the breach in a drop.
const BUBBLES: usize = 6;

/// Whether the wreck lies at (`x`, `z`) of a piece seen from `side`.
pub(super) fn taken(x: f32, z: f32, side: f32) -> bool {
    x * side > HULL_OUT - BEAM / 2.0 - 1.5 && (0.0..STERN + 2.0).contains(&z)
}

/// The keel's height over the sand line from bow (`u` 0) to stern (1), given
/// the ground at both ends: the bow sunk, the stern lifted.
fn keel(u: f32, bow: f32, stern: f32) -> f32 {
    (bow - DIP) * (1.0 - u) + (stern + LIFT) * u
}

impl Faces {
    /// The wreck, its mast, its anchor and what grows on it.
    pub(super) fn wreck(&mut self, piece: usize, side: f32) {
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let x = side * HULL_OUT;
        let (gb, gs) = (ground(x, BOW), ground(x, STERN));
        let len = (STERN - BOW) / SEGS as f32;
        let mut deck = [0.0f32; SEGS];
        for k in 0..SEGS {
            let u = (k as f32 + 0.5) / SEGS as f32;
            let z = BOW + len * (k as f32 + 0.5);
            let lo = keel(u, gb, gs);
            // The bow narrows in two steps.
            let w = BEAM * [0.55, 0.8].get(k).copied().unwrap_or(1.0);
            deck[k] = lo + DEPTH;
            self.block([x, lo + DEPTH / 2.0, z], [w, DEPTH, len + 0.05], Mat::Dark);
            self.block([x, lo - 0.4, z], [w * 0.5, 0.8, len + 0.05], Mat::Rock);
            // A pale strake under the rail, portholes under it.
            let face = x - side * (w / 2.0 + 0.02);
            self.along(face, [deck[k] - 0.8, deck[k] - 0.45], [z - len / 2.0, z + len / 2.0], -side, Mat::Pale);
            if self.drop || k % 2 == 1 {
                let r = if self.drop { 0.45 } else { 0.3 };
                self.along(face, [deck[k] - 1.9 - r, deck[k] - 1.9 + r], [z - r, z + r], -side, Mat::Glow);
            }
        }
        // A rock under the stern holds it up off the sand.
        let rz = STERN - 2.5;
        let rock = ground(x, rz);
        let under = keel((rz - BOW) / (STERN - BOW), gb, gs) - 0.8;
        if under > rock - 0.5 {
            self.block([x, (rock - 1.0 + under) / 2.0, rz], [BEAM * 0.7, under - rock + 1.0, 3.0], Mat::Rock);
        }
        // The transom, with lit stern windows and a pale name board.
        let top = deck[SEGS - 1];
        self.across([x - BEAM / 2.0, x + BEAM / 2.0], [top - 1.2, top - 0.8], STERN + 0.03, 1.0, Mat::Pale);
        for dx in [-0.9f32, 0.9] {
            self.across([x + dx - 0.35, x + dx + 0.35], [top - 2.4, top - 1.6], STERN + 0.03, 1.0, Mat::Glow);
        }
        // A cabin on the deck near the stern, lit towards the player and the way.
        let (cz, ch) = (STERN - len * 1.2, 2.0);
        let cy = deck[SEGS - 2] + ch / 2.0;
        self.block([x + side * 0.3, cy, cz], [2.6, ch, 3.2], Mat::Dark);
        self.block([x + side * 0.3, cy + ch / 2.0 + 0.15, cz], [3.0, 0.3, 3.6], Mat::Pale);
        self.across([x - 0.5 + side * 0.3, x + 0.5 + side * 0.3], [cy - 0.2, cy + 0.6], cz + 1.62, 1.0, Mat::Glow);
        self.along(x + side * 0.3 - side * 1.32, [cy - 0.2, cy + 0.6], [cz - 0.8, cz + 0.8], -side, Mat::Glow);
        // The broken mast, leaning out from the way, its top snapped off.
        let mz = BOW + len * (MAST_SEG as f32 + 0.5);
        let mut up = deck[MAST_SEG];
        let mut mx = x;
        for _ in 0..MAST_LENGTHS {
            self.block([mx, up + MAST_STEP / 2.0, mz], [0.5, MAST_STEP + 0.1, 0.5], Mat::Dark);
            up += MAST_STEP;
            mx += side * LEAN;
        }
        // The yard and what is left of its sail, two lengths down.
        let yard = up - 2.0 * MAST_STEP + 0.3;
        let yx = mx - side * 2.0 * LEAN;
        self.block([yx, yard, mz], [0.3, 0.3, 6.0], Mat::Dark);
        for (j, (dz, hang)) in [(-2.2f32, 2.6f32), (-0.6, 3.6), (1.2, 1.8)].into_iter().enumerate() {
            let w = [1.4, 1.6, 1.2][j];
            self.along(yx - side * 0.2, [yard - hang, yard - 0.15], [mz + dz - w / 2.0, mz + dz + w / 2.0], -side, Mat::Pale);
        }
        // The crow's nest and its lantern, under the break.
        let nest = up - MAST_STEP + 0.6;
        let nx = mx - side * LEAN;
        self.block([nx, nest, mz], [1.4, 0.7, 1.4], Mat::Dark);
        let lamp = if self.drop { 1.0 } else { 0.6 };
        self.block([nx - side * 0.1, nest + 0.35 + lamp / 2.0, mz], [lamp, lamp, lamp], Mat::Glow);
        // Kelp from the deck, swaying in three lengths.
        for (j, kz) in [1usize, 5, 6].into_iter().enumerate() {
            let z = BOW + len * (kz as f32 + 0.2);
            let h = 1.6 + 0.5 * j as f32;
            for s in 0..3 {
                let dx = 0.3 * if s % 2 == 0 { -1.0 } else { 1.0 };
                self.block([x + side * (0.9 - 0.7 * j as f32) + dx, deck[kz] + h * (s as f32 + 0.5), z], [0.4, h, 0.3], Mat::Leaf);
            }
        }
        // The anchor chain from the bow down to the anchor in the sand.
        let (ax, az) = (x - side * 1.6, 0.9);
        let ay = ground(ax, az);
        let (hx, hy) = (x - side * 0.8, deck[0] - 0.6);
        for j in 0..4 {
            let t = (j as f32 + 0.5) / 4.0;
            let s = if j % 2 == 0 { [0.25, 0.45, 0.35] } else { [0.45, 0.25, 0.35] };
            self.block([hx + (ax - hx) * t, hy + (ay + 0.6 - hy) * t, BOW + (az - BOW) * t], s, Mat::Rock);
        }
        self.block([ax, ay + 0.6, az], [0.3, 1.6, 0.3], Mat::Rock);
        self.block([ax, ay, az], [1.6, 0.4, 0.4], Mat::Rock);
        // In a drop the swell: bubbles up from a breach amidships.
        if self.drop {
            let bz = BOW + len * 4.5;
            let by = deck[4];
            for j in 0..BUBBLES {
                let r = 0.2 + 0.06 * j as f32;
                let dx = 0.4 * if j % 2 == 0 { -1.0 } else { 1.0 };
                self.block([x + dx, by + 0.8 + 1.4 * j as f32, bz], [r, r, r], Mat::Pale);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{side_of, Side};

    fn only(drop: bool, piece: usize, side: f32) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        f.wreck(piece, side);
        f
    }

    fn all(f: &Faces) -> impl Iterator<Item = &crate::mesh::Vertex> {
        f.front.iter().chain(&f.back)
    }

    fn count(f: &Faces, m: Mat) -> usize {
        all(f)
            .filter(|v| {
                let over = v.nrm.iter().map(|c| c * c).sum::<f32>().sqrt() - 1.0 - m as u8 as f32;
                over.abs() < 0.01 || (over - 0.375).abs() < 0.01
            })
            .count()
    }

    fn wreck() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Wreck, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    fn ground(piece: usize, x: f32, z: f32) -> f32 {
        FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32
    }

    #[test]
    fn one_wreck_in_undertow_only() {
        let n = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Wreck, _)))).count();
        assert_eq!(n, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Wreck, _)))));
        }
    }

    #[test]
    fn the_wreck_stays_beyond_the_field_and_in_its_piece() {
        let (piece, side) = wreck();
        for drop in [false, true] {
            let f = only(drop, piece, side);
            assert!(!f.front.is_empty());
            for v in all(&f) {
                assert!(v.pos[0] * side > FIELD_X + 4.0, "{:?}", v.pos);
                assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "{:?}", v.pos);
                assert!(v.pos.iter().all(|c| c.is_finite()));
                // Near the ground it keeps trees off.
                if v.pos[1] < ground(piece, v.pos[0], v.pos[2]) + 3.0 {
                    assert!(taken(v.pos[0], v.pos[2], side), "{:?}", v.pos);
                }
            }
        }
        assert!(super::super::taken(THEME, piece, side * HULL_OUT, BOW));
        assert!(super::super::taken(THEME, piece, side * HULL_OUT, STERN));
        assert!(!super::super::taken(THEME, piece, -side * HULL_OUT, BOW));
    }

    #[test]
    fn the_bow_is_dragged_down_and_the_stern_rides_up() {
        let (piece, side) = wreck();
        let x = side * HULL_OUT;
        let (gb, gs) = (ground(piece, x, BOW), ground(piece, x, STERN));
        // Sunk into the sand at the bow, the keel clear of it at the stern.
        assert!(keel(0.0, gb, gs) < gb - 2.0);
        assert!(keel(1.0, gb, gs) > gs);
        assert!(keel(1.0, gb, gs) > keel(0.0, gb, gs) + 1.0);
        // The stern's rock reaches the sand and holds up the keel.
        let f = only(false, piece, side);
        let at = |z: f32| all(&f).filter(|v| (v.pos[2] - z).abs() <= 1.5 && (v.pos[0] - x).abs() <= BEAM * 0.35 + 0.01).map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        assert!(at(STERN - 2.5) < ground(piece, x, STERN - 2.5), "{}", at(STERN - 2.5));
        // The mast leans out from the way and stands over the trees.
        let peak = all(&f).max_by(|a, b| a.pos[1].total_cmp(&b.pos[1])).unwrap();
        assert!(peak.pos[1] > keel(0.4, gb, gs) + DEPTH + 12.0, "{:?}", peak.pos);
        assert!(peak.pos[0] * side > HULL_OUT + 2.0, "{:?}", peak.pos);
    }

    #[test]
    fn a_drop_lights_every_porthole_and_brings_bubbles() {
        let (piece, side) = wreck();
        let (plain, lit) = (only(false, piece, side), only(true, piece, side));
        // Half the portholes lit at rest, all of them in a drop, and larger.
        // Only glass faces the way this hard; the hull's face is nearest it.
        let holes = |f: &Faces| all(f).filter(|v| v.nrm[0] * side < -6.5 && v.pos[0] * side < HULL_OUT - BEAM * 0.25).count() / 6;
        assert!(count(&plain, Mat::Glow) > 0);
        assert!(count(&lit, Mat::Glow) > count(&plain, Mat::Glow));
        assert_eq!(holes(&plain), SEGS / 2);
        assert_eq!(holes(&lit), SEGS);
        // The bubbles rise over the deck.
        assert!(count(&lit, Mat::Pale) >= count(&plain, Mat::Pale) + BUBBLES * 12);
    }
}
