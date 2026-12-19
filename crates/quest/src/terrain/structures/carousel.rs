//! Tin Carousel's carousel: a roundabout on the left bank where the ruined
//! keep stood, on a low drum with a dark centre column under a striped
//! canopy in three steps, a pennant on top, and a valance of stripes along
//! its eave. The horses on its near side are the song's signature
//! (`GAME_DESIGN` §5, "horses go round, rising and falling in threes"): at
//! rest the ride is stopped and they stand level on dark poles; in a drop it
//! runs, they rise and fall in threes, their poles gleam, the valance turns
//! to a row of bulbs and the finial lights.
//!
//! All of it stands beyond [`FIELD_X`].

use super::super::*;
use super::SIDE_Z;

/// Tin Carousel.
const THEME: usize = 12;
/// The middle: how far out from the way.
const OUT: f32 = 26.6;
/// The drum's radius, and where the horses ride inside its edge.
const R: f32 = 4.5;
const RIDE: f32 = R - 0.8;
/// The drum's top over the ground, and the eave over the drum.
const DECK: f32 = 0.8;
const EAVE: f32 = 5.2;
/// The canopy's steps over the eave: half width and height.
const CANOPY: [(f32, f32); 3] = [(R + 0.3, 1.0), (R * 0.7, 1.0), (R * 0.4, 1.0)];
/// The horses seen from the way: how many, and how far across either side
/// of the middle they reach, as a share of the ride's radius.
const HORSES: usize = 6;
const SPREAD: f32 = 0.92;
/// A horse's body over the deck at its lowest, and one step of a rise.
const SADDLE: f32 = 1.4;
const STEP: f32 = 0.8;
/// Stripes in the valance.
const VALANCE: usize = 6;
/// Room kept clear round the drum for a tent, a big wheel or a swing ship.
const ROOM: f32 = 7.5;

/// Whether the carousel, or the room a fairground ride needs beside it,
/// is at (`x`, `z`) of a piece seen from `side`.
pub(super) fn taken(x: f32, z: f32, side: f32) -> bool {
    x * side > OUT - R - ROOM && (z - SIDE_Z).abs() < R + ROOM
}

/// Where horse `i` rides: across and along from the middle.
fn horse(i: usize) -> [f32; 2] {
    let across = RIDE * SPREAD * (2.0 * i as f32 / (HORSES - 1) as f32 - 1.0);
    [across, (RIDE * RIDE - across * across).sqrt()]
}

/// How many steps horse `i` has risen: all level when the ride is stopped,
/// in threes, low, middle and high, while it runs.
fn rise(i: usize, drop: bool) -> usize {
    if drop {
        i % 3
    } else {
        1
    }
}

impl Faces {
    /// The carousel.
    pub(super) fn carousel(&mut self, piece: usize, side: f32) {
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let (x, z) = (side * OUT, SIDE_Z);
        let drop = self.drop;
        let foot = [-1.0f32, 0.0, 1.0].iter().flat_map(|a| [-1.0f32, 0.0, 1.0].map(|b| ground(x + a * R, z + b * R))).fold(f32::MAX, f32::min);
        let y = ground(x, z);
        let deck = y + DECK;
        // The drum: two slabs crossed, for a round look, sunk into the field.
        let (low, h) = ((foot - 1.0 + deck) / 2.0, deck - foot + 1.0);
        self.block([x, low, z], [2.0 * R, h, 1.2 * R], Mat::Dark);
        self.block([x, low, z], [1.2 * R, h, 2.0 * R], Mat::Dark);
        self.across([x - 0.6 * R, x + 0.6 * R], [deck - 0.25, deck - 0.1], z + R + 0.02, 1.0, Mat::Pale);
        // The centre column.
        self.block([x, deck + EAVE / 2.0, z], [1.2, EAVE, 1.2], Mat::Dark);
        // The canopy in striped steps, and its finial and pennant.
        let mut up = deck + EAVE;
        for (k, (w, h)) in CANOPY.into_iter().enumerate() {
            let m = if k % 2 == 0 { Mat::Leaf } else { Mat::Pale };
            self.block([x, up + h / 2.0, z], [2.0 * w, h, 2.0 * w], m);
            up += h;
        }
        self.block([x, up + 0.6, z], [0.35, 1.2, 0.35], if drop { Mat::Glow } else { Mat::Pale });
        self.across([x, x - side * 1.1], [up + 0.6, up + 1.2], z + 0.2, 1.0, Mat::Leaf);
        // The valance under the eave towards the player: stripes, bulbs in a
        // drop.
        let (w, eave) = (CANOPY[0].0, deck + EAVE);
        for k in 0..VALANCE {
            let a = x - w + 2.0 * w * k as f32 / VALANCE as f32;
            let m = match (drop, k % 2 == 0) {
                (true, true) => Mat::Glow,
                (_, true) => Mat::Pale,
                _ => Mat::Leaf,
            };
            self.across([a, a + 2.0 * w / VALANCE as f32], [eave - 0.5, eave], z + w + 0.02, 1.0, m);
        }
        // The horses on the near side, each a pole, a body and a head, all
        // facing the way round. Only the player sees them face on, so each
        // part is one face.
        let pole = if drop { Mat::Glow } else { Mat::Dark };
        for i in 0..HORSES {
            let [hx, hz] = horse(i);
            let (hx, hz) = (x + hx, z + hz);
            self.across([hx - 0.08, hx + 0.08], [deck, eave - 0.5], hz, 1.0, pole);
            let body = deck + SADDLE + STEP * rise(i, drop) as f32;
            self.across([hx - 0.55, hx + 0.55], [body, body + 0.5], hz + 0.02, 1.0, Mat::Pale);
            self.across([hx - 0.6, hx - 0.3], [body + 0.3, body + 1.0], hz + 0.03, 1.0, Mat::Pale);
            // Legs folded under, front and back.
            self.across([hx - 0.45, hx + 0.45], [body - 0.35, body], hz + 0.02, 1.0, Mat::Leaf);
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
        f.carousel(piece, side);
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

    fn carousel() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Carousel, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    fn at(piece: usize, x: f32, z: f32) -> f32 {
        FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32
    }

    #[test]
    fn one_carousel_in_tin_carousel_only() {
        let n = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Carousel, _)))).count();
        assert_eq!(n, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Carousel, _)))));
        }
        assert_eq!(THEME, THEMES - 1);
        // Not on the gate's piece, whose legs stand on the banks.
        assert_ne!(carousel().0, super::super::GATE);
    }

    #[test]
    fn the_carousel_stays_beyond_the_field_in_its_piece_and_keeps_rides_off() {
        let (piece, side) = carousel();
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
        assert!(!super::super::taken(THEME, piece, -side * OUT, SIDE_Z));
        // No tent, wheel or swing ship reaches into the drum or the canopy:
        // the swing ship reaches furthest, 7 m from its axle.
        for k in 0..count_of(THEME).0 + count_of(THEME).1 {
            if let Some(([hx, _, hz], _)) = spot(THEME, piece, k) {
                let gap = ((hx - side * OUT).abs() - R - 0.3).max((hz - SIDE_Z).abs() - R - 0.3);
                assert!(k < count_of(THEME).0 || gap > 7.0, "ride {k} at {hx}, {hz}");
            }
        }
    }

    #[test]
    fn the_drum_is_sunk_and_the_canopy_tops_the_tents() {
        let (piece, side) = carousel();
        let (x, z) = (side * OUT, SIDE_Z);
        let y = at(piece, x, z);
        let f = only(false, piece, side);
        let low = all(&f).map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        for (a, b) in [(-1.0f32, -1.0f32), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0), (0.0, 1.0), (1.0, 0.0)] {
            assert!(low < at(piece, x + a * R, z + b * R), "{low}");
        }
        // The canopy narrows as it goes up, and its crown is over the
        // fairground's tents, at most 7 m tall.
        assert!(CANOPY.windows(2).all(|w| w[1].0 < w[0].0));
        let peak = all(&f).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(peak > y + 7.0 + 3.0, "{peak}");
        // Every horse, high or low, rides between the deck and the valance,
        // inside the drum.
        for drop in [false, true] {
            for i in 0..HORSES {
                let body = DECK + SADDLE + STEP * rise(i, drop) as f32;
                assert!(body - 0.35 > DECK + 0.3 && body + 1.0 < DECK + EAVE - 0.5, "{i}: {body}");
                let [hx, hz] = horse(i);
                assert!(hx.hypot(hz) + 0.6 < R + 0.1);
                assert!(hz > 1.0, "horse {i} is on the near side");
            }
        }
    }

    #[test]
    fn the_horses_stand_level_and_rise_and_fall_in_threes_in_a_drop() {
        assert!((0..HORSES).all(|i| rise(i, false) == 1));
        let running: Vec<usize> = (0..HORSES).map(|i| rise(i, true)).collect();
        assert_eq!(HORSES % 3, 0);
        for three in running.chunks(3) {
            assert_eq!(three, [0, 1, 2]);
        }
        // The horses go round from one side to the other, with room between them.
        let xs: Vec<f32> = (0..HORSES).map(|i| horse(i)[0]).collect();
        assert!(xs.windows(2).all(|w| w[1] - w[0] > 1.2), "{xs:?}");
        // In a drop the poles, the bulbs and the finial light up.
        let (piece, side) = carousel();
        let (plain, lit) = (only(false, piece, side), only(true, piece, side));
        assert_eq!(count(&plain, Mat::Glow), 0);
        assert!(count(&lit, Mat::Glow) >= 6 * (HORSES + VALANCE / 2));
        // The same parts, so the drop costs no more to draw.
        assert_eq!(plain.front.len(), lit.front.len());
        assert_eq!(plain.back.len(), lit.back.len());
    }
}
