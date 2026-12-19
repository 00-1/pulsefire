//! Night Courier's block of flats: a dark tenement on the left bank where the
//! ruined temple stood, rows of windows towards the way and the player, a
//! fire escape zigzagging up the face over the way, a water tank on legs on
//! the roof, and a neon sign of four chevrons, one over another, facing the
//! player. The sign is the song's signature (`GAME_DESIGN` §5, "stop time:
//! three blows, only the riser, one more"): at rest only the lowest chevron
//! burns and the other tubes stand pale; in a drop the riser has climbed, all
//! four burn, and every window is lit.
//!
//! All of it stands beyond [`FIELD_X`].

use super::super::*;
use super::{SIDE_X, SIDE_Z};

/// Night Courier.
const THEME: usize = super::city::THEME;
/// The block's middle across the way, its width (across) and depth (along
/// the way), and the roof's height over the ground at its middle.
const OUT: f32 = SIDE_X + 1.0;
const WIDE: f32 = 6.0;
const DEEP: f32 = 8.0;
const ROOF: f32 = 15.0;
/// The floors with windows: the first one's sill over the ground, and the
/// rise from one to the next.
const FLOORS: usize = 4;
const SILL: f32 = 2.2;
const STOREY: f32 = 3.1;
/// How far the fire escape stands out from the wall.
const ESCAPE: f32 = 1.0;
/// The sign: its chevrons, the rise between them, the first one's apex over
/// the roof, and the blocks in each arm.
const CHEVRONS: usize = 4;
const RISE: f32 = 1.5;
const FIRST: f32 = 2.4;
const ARM: usize = 3;
/// Houses are up to 5 m wide and placed by their middle.
const HOUSE: f32 = 2.5;

/// Whether the block, or the room a house needs beside it, is at (`x`, `z`)
/// of a piece seen from `side`.
pub(super) fn taken(x: f32, z: f32, side: f32) -> bool {
    x * side > OUT - WIDE / 2.0 - ESCAPE - HOUSE && (z - SIDE_Z).abs() < DEEP / 2.0 + HOUSE
}

/// Whether window `col` of floor `floor` on a face is lit at rest: about a
/// third of them, the same every time.
fn lit_at(floor: usize, col: usize, face: i32) -> bool {
    rnd(floor as i32, col as i32 + 8 * face, 2300) < 0.4
}

/// The sign's blocks, as (rise over the roof, across from the middle), and
/// the chevron each belongs to: an apex and two arms falling away from it.
fn chevrons() -> impl Iterator<Item = (usize, [f32; 2])> {
    (0..CHEVRONS).flat_map(|k| {
        let apex = FIRST + RISE * k as f32;
        (0..=2 * ARM).map(move |i| {
            let j = i as f32 - ARM as f32;
            (k, [apex - 0.45 * j.abs(), 0.55 * j])
        })
    })
}

/// Whether chevron `k` burns: the lowest always, all of them in a drop.
fn burns(k: usize, drop: bool) -> bool {
    drop || k == 0
}

impl Faces {
    /// The block of flats.
    pub(super) fn flats(&mut self, piece: usize, side: f32) {
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let (x, z) = (side * OUT, SIDE_Z);
        let (hw, hd) = (WIDE / 2.0, DEEP / 2.0);
        let foot = [-1.0f32, 1.0].iter().flat_map(|a| [-1.0f32, 1.0].map(|b| ground(x + a * hw, z + b * hd))).fold(f32::MAX, f32::min);
        let y = ground(x, z);
        let roof = y + ROOF;
        // A footing sunk into the street, the walls on it, a pale cornice.
        self.block([x, (foot - 1.0 + y + 0.6) / 2.0, z], [WIDE + 0.4, y + 1.6 - foot, DEEP + 0.4], Mat::Rock);
        self.block([x, (y + 0.6 + roof) / 2.0, z], [WIDE, roof - y - 0.6, DEEP], Mat::Dark);
        self.block([x, roof + 0.3, z], [WIDE + 0.5, 0.6, DEEP + 0.5], Mat::Pale);
        // Windows: four to a floor over the way, three towards the player,
        // and a lit door under them.
        let (wall, front) = (x - side * (hw + 0.02), z + hd + 0.02);
        for f in 0..FLOORS {
            let sill = y + SILL + STOREY * f as f32;
            let drop = self.drop;
            let m = |c: usize, face: i32| if drop || lit_at(f, c, face) { Mat::Glow } else { Mat::Deep };
            for c in 0..4 {
                let at = z - hd + 1.0 + 2.0 * c as f32;
                self.along(wall, [sill, sill + 1.5], [at - 0.45, at + 0.45], -side, m(c, 0));
            }
            for c in 0..3 {
                let at = x + 1.8 * (c as f32 - 1.0);
                self.across([at - 0.45, at + 0.45], [sill, sill + 1.5], front, 1.0, m(c, 1));
            }
        }
        self.across([x - 0.7, x + 0.7], [y + 0.6, y + 2.4], front, 1.0, Mat::Glow);
        // The fire escape: a landing under each floor's windows towards the
        // player end, a pale rail along it, and a stair up to the next one
        // that turns back and forth.
        let out = x - side * (hw + ESCAPE / 2.0);
        let (z0, z1) = (z + 0.2, z + hd - 0.4);
        for f in 0..FLOORS {
            let deck = y + SILL - 0.3 + STOREY * f as f32;
            self.block([out, deck, (z0 + z1) / 2.0], [ESCAPE, 0.2, z1 - z0], Mat::Dark);
            self.along(out - side * ESCAPE / 2.0, [deck + 0.8, deck + 0.95], [z0, z1], -side, Mat::Pale);
            if f + 1 < FLOORS {
                for s in 0..5 {
                    let t = (s as f32 + 0.5) / 5.0;
                    let along = if f % 2 == 0 { z0 + 0.4 + t * (z1 - z0 - 0.8) } else { z1 - 0.4 - t * (z1 - z0 - 0.8) };
                    self.block([out, deck + t * STOREY, along], [ESCAPE * 0.7, 0.2, 0.5], Mat::Dark);
                }
            }
        }
        // The water tank on four legs at the back of the roof: hoops, and a
        // stepped cap with a finial.
        let (tz, base) = (z - 1.6, roof + 0.6);
        for (a, b) in [(-1.0f32, -1.0f32), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            self.block([x + a * 0.9, base + 0.9, tz + b * 0.9], [0.25, 1.8, 0.25], Mat::Dark);
        }
        let tank = base + 1.8;
        self.block([x, tank + 1.3, tz], [2.6, 2.6, 2.6], Mat::Dark);
        for up in [0.5, 2.1] {
            self.block([x, tank + up, tz], [2.8, 0.25, 2.8], Mat::Pale);
        }
        self.block([x, tank + 2.9, tz], [2.0, 0.6, 2.0], Mat::Dark);
        self.block([x, tank + 3.45, tz], [1.0, 0.5, 1.0], Mat::Dark);
        self.block([x, tank + 4.0, tz], [0.15, 0.6, 0.15], Mat::Pale);
        // The sign at the front of the roof: two posts, a dark board, and the
        // chevrons on it towards the player. Only the player sees them face
        // on, so each block is one face.
        let board = z + hd - 0.8;
        let top = FIRST + RISE * (CHEVRONS - 1) as f32 + 0.6;
        for a in [-1.0f32, 1.0] {
            self.block([x + a * 1.6, roof + 0.6 + top / 2.0, board - 0.25], [0.3, top, 0.3], Mat::Dark);
        }
        let reach = 0.55 * ARM as f32 + 0.6;
        self.across([x - reach, x + reach], [roof + FIRST - 0.45 * ARM as f32 - 0.4, roof + top + 0.6], board, 1.0, Mat::Dark);
        for (k, [up, across]) in chevrons() {
            let m = if burns(k, self.drop) { Mat::Glow } else { Mat::Pale };
            self.across([x + across - 0.25, x + across + 0.25], [roof + up - 0.25, roof + up + 0.25], board + 0.1, 1.0, m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{side_of, Side, FIELD_SKY};
    use crate::terrain::{count as count_of, spot};

    fn only(drop: bool, piece: usize, side: f32) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        f.flats(piece, side);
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

    fn flats() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Flats, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    fn at(piece: usize, x: f32, z: f32) -> f32 {
        FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32
    }

    #[test]
    fn one_block_of_flats_in_night_courier_only() {
        let n = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Flats, _)))).count();
        assert_eq!(n, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Flats, _)))));
        }
        // On the bank across from the railway, like the clock tower, but on
        // another piece.
        let (piece, side) = flats();
        assert!(side < 0.0);
        assert!(!matches!(side_of(THEME, piece), Some((Side::Clock, _))));
    }

    #[test]
    fn the_flats_stay_beyond_the_field_in_their_piece_and_keep_houses_off() {
        let (piece, side) = flats();
        for drop in [false, true] {
            let f = only(drop, piece, side);
            assert!(!f.front.is_empty());
            for v in all(&f) {
                assert!(v.pos[0] * side > FIELD_X + 4.0, "{:?}", v.pos);
                assert!(v.pos[0].abs() < HALF as f32 + 1.0, "{:?}", v.pos);
                assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "{:?}", v.pos);
                assert!(taken(v.pos[0], v.pos[2], side), "{:?}", v.pos);
            }
        }
        assert!(super::super::taken(THEME, piece, side * OUT, SIDE_Z));
        assert!(!super::super::taken(THEME, piece, -side * OUT, SIDE_Z + 12.0));
        assert!(!super::super::taken(THEME, piece, side * OUT, SIDE_Z + DEEP / 2.0 + HOUSE + 1.0));
        // No house stands on the block.
        for k in 0..count_of(THEME).0 + count_of(THEME).1 {
            if let Some(([hx, _, hz], _)) = spot(THEME, piece, k) {
                let near_x = hx * side > OUT - WIDE / 2.0 - ESCAPE - HOUSE;
                let near_z = (hz - SIDE_Z).abs() < DEEP / 2.0 + HOUSE;
                assert!(!(near_x && near_z), "house at {hx}, {hz}");
            }
        }
    }

    #[test]
    fn the_block_stands_in_the_street_and_its_sign_over_the_gates() {
        let (piece, side) = flats();
        let (x, z) = (side * OUT, SIDE_Z);
        let f = only(false, piece, side);
        let low = all(&f).map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        for (a, b) in [(-1.0f32, -1.0f32), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            assert!(low < at(piece, x + a * WIDE / 2.0, z + b * DEEP / 2.0), "{low}");
        }
        let roof = at(piece, x, z) + ROOF;
        assert!(roof > FIELD_SKY - 4.0, "{roof}");
        // The sign clears the cornice, and its top and the tank stand well
        // over the gates.
        let lowest = chevrons().map(|(_, [up, _])| up).fold(f32::MAX, f32::min);
        assert!(lowest - 0.25 > 0.6, "{lowest}");
        let peak = all(&f).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(peak > FIELD_SKY + 4.0, "{peak}");
        // The top floor's windows sit under the cornice, and every stair
        // ends at the next landing.
        assert!(SILL + STOREY * (FLOORS - 1) as f32 + 1.5 < ROOF - 0.3);
        assert!(STOREY > 1.5 + 0.3);
    }

    #[test]
    fn the_chevrons_rise_over_one_another_and_burn_one_at_rest_all_in_a_drop() {
        let blocks: Vec<_> = chevrons().collect();
        assert_eq!(blocks.len(), CHEVRONS * (2 * ARM + 1));
        for k in 0..CHEVRONS {
            let c: Vec<[f32; 2]> = blocks.iter().filter(|b| b.0 == k).map(|b| b.1).collect();
            // An apex in the middle, highest, with arms falling evenly away.
            let apex = c.iter().copied().max_by(|a, b| a[0].total_cmp(&b[0])).unwrap();
            assert!(apex[1].abs() < 1e-5);
            assert!(c.iter().all(|b| (b[1] + apex[1]).abs() < 1e-5 || c.iter().any(|o| (o[1] + b[1]).abs() < 1e-5 && (o[0] - b[0]).abs() < 1e-5)));
            // Blocks of one chevron never touch the next one's.
            for o in blocks.iter().filter(|b| b.0 == k + 1) {
                assert!(c.iter().all(|b| (o.1[0] - b[0]).abs() >= 0.5 - 1e-4 || (o.1[1] - b[1]).abs() >= 0.5 - 1e-4));
            }
        }
        assert!((0..CHEVRONS).all(|k| burns(k, true)));
        assert_eq!((0..CHEVRONS).filter(|&k| burns(k, false)).collect::<Vec<_>>(), [0]);
        // In a drop the sign and every window burn: more light, no dark panes.
        let (piece, side) = flats();
        let (plain, lit) = (only(false, piece, side), only(true, piece, side));
        assert!(count(&lit, Mat::Glow) > count(&plain, Mat::Glow));
        assert_eq!(count(&lit, Mat::Deep), 0);
        assert!(count(&plain, Mat::Deep) > 0);
        // Some windows are lit at rest, but not most.
        let lit_rest = (0..FLOORS).flat_map(|f| (0..4).map(move |c| (f, c, 0)).chain((0..3).map(move |c| (f, c, 1)))).filter(|&(f, c, w)| lit_at(f, c, w)).count();
        assert!((3..FLOORS * 7 / 2).contains(&lit_rest), "{lit_rest}");
    }

    #[test]
    fn windows_face_the_way_and_the_player_and_the_sign_faces_the_player() {
        let (piece, side) = flats();
        let f = only(true, piece, side);
        let roof = at(piece, side * OUT, SIDE_Z) + ROOF;
        let lit = |v: &&crate::mesh::Vertex| is(v, Mat::Glow);
        assert!(all(&f).filter(lit).any(|v| v.nrm[0] * side < 0.0 && v.pos[1] < roof));
        assert!(all(&f).filter(lit).any(|v| v.nrm[2] > 0.0 && v.pos[1] < roof));
        let sign: Vec<_> = all(&f).filter(lit).filter(|v| v.pos[1] > roof + 0.7).collect();
        assert_eq!(sign.len(), 6 * CHEVRONS * (2 * ARM + 1));
        assert!(sign.iter().all(|v| v.nrm[2] > 0.0));
    }
}
