//! Night Courier's gasholder: behind the railway on the right bank, where
//! the ruined keep stood, a round guide frame of eight steel columns with
//! three girder rings, and inside it a bell of two telescoping lifts on a
//! low water tank, a stepped crown on top. The lifts are the song's
//! signature (`GAME_DESIGN` §5, "only the riser"): at rest the bell sits down
//! in its tank, its cups pale and two warning lamps lit; in a drop it has
//! risen to the top of the frame, the cups burn and every column's lamp is
//! lit.
//!
//! Each round part is a voxel disc of slabs along the way. All of it stands
//! beyond [`FIELD_X`].

use super::super::*;
use super::SIDE_Z;

/// Night Courier.
const THEME: usize = super::city::THEME;
/// The holder's middle across the way and along the piece.
const OUT: f32 = 27.8;
const ALONG: f32 = SIDE_Z + 2.0;
/// The guide frame: radius of its columns, how many, their height over the
/// ground, and the heights of its girder rings and the segments in each.
const GUIDE: f32 = 4.4;
const COLUMNS: usize = 8;
const FRAME_H: f32 = 17.5;
const TIERS: [f32; 3] = [6.5, 12.0, FRAME_H];
const RING: usize = 16;
/// The water tank: radius and height over the ground.
const TANK: [f32; 2] = [3.3, 1.6];
/// The lifts, outer then inner: radius and height.
const LIFTS: [[f32; 2]; 2] = [[3.0, 9.6], [2.4, 6.0]];
/// The tops of the lifts over the ground, outer then inner: at rest, and
/// risen in a drop.
const REST: [f32; 2] = [6.0, 6.6];
const RISEN: [f32; 2] = [10.8, 16.0];
/// Slabs in a disc.
const SLABS: usize = 5;
/// The columns whose lamps burn at rest.
const WARNING: [usize; 2] = [1, 3];
/// Houses are up to 5 m wide and placed by their middle.
const HOUSE: f32 = 2.5;

/// Whether the holder, or the room a house needs beside it, is at (`x`, `z`)
/// of a piece seen from `side`.
pub(super) fn taken(x: f32, z: f32, side: f32) -> bool {
    x * side > OUT - GUIDE - 0.5 - HOUSE && (z - ALONG).abs() < GUIDE + 0.5 + HOUSE
}

/// A voxel disc of radius `r`: each slab's middle along the way from the
/// disc's middle, its width across and its depth along.
fn disc(r: f32) -> impl Iterator<Item = [f32; 3]> {
    let d = 2.0 * r / SLABS as f32;
    (0..SLABS).map(move |j| {
        let along = -r + d * (j as f32 + 0.5);
        [along, 2.0 * (r * r - along * along).sqrt(), d]
    })
}

/// The tops of the lifts over the ground, outer then inner.
fn tops(drop: bool) -> [f32; 2] {
    if drop { RISEN } else { REST }
}

/// Where column `k` stands, as (across, along) from the holder's middle.
fn column_at(k: usize) -> [f32; 2] {
    let a = std::f32::consts::TAU * (k as f32 + 0.5) / COLUMNS as f32;
    [GUIDE * a.cos(), GUIDE * a.sin()]
}

/// The girder segments of a ring: middle (across, along) and size (across,
/// along), stepping round the columns.
fn girders() -> impl Iterator<Item = ([f32; 2], [f32; 2])> {
    let chord = 2.0 * GUIDE * (std::f32::consts::PI / RING as f32).sin();
    (0..RING).map(move |i| {
        let (s, c) = (std::f32::consts::TAU * (i as f32 + 0.5) / RING as f32).sin_cos();
        ([GUIDE * c, GUIDE * s], [(chord * s).abs() + 0.25, (chord * c).abs() + 0.25])
    })
}

/// Whether column `k`'s lamp burns.
fn lamp_lit(k: usize, drop: bool) -> bool {
    drop || WARNING.contains(&k)
}

impl Faces {
    /// The gasholder.
    pub(super) fn gasholder(&mut self, piece: usize, side: f32) {
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let (x, z) = (side * OUT, ALONG);
        let drop = self.drop;
        let y = ground(x, z);
        let foot = column_spots().map(|[a, b]| ground(x + a, z + b)).fold(y, f32::min);
        // The tank, sunk into the street, with a pale rim.
        for [b, w, d] in disc(TANK[0]) {
            self.block([x, (foot - 1.0 + y + TANK[1]) / 2.0, z + b], [w, y + TANK[1] - foot + 1.0, d], Mat::Rock);
            self.block([x, y + TANK[1] + 0.1, z + b], [w + 0.2, 0.2, d], Mat::Pale);
        }
        // The lifts, each with a cup round its top: pale at rest, lit in a
        // drop. The crown steps up from the inner one.
        let cup = if drop { Mat::Glow } else { Mat::Pale };
        for ([r, h], top) in LIFTS.into_iter().zip(tops(drop)) {
            for [b, w, d] in disc(r) {
                self.block([x, y + top - h / 2.0, z + b], [w, h, d], Mat::Dark);
            }
            for [b, w, d] in disc(r + 0.15) {
                self.block([x, y + top - 0.25, z + b], [w, 0.35, d], cup);
            }
        }
        let crown = y + tops(drop)[1];
        for (j, r) in [1.9f32, 1.0].into_iter().enumerate() {
            for [b, w, d] in disc(r).skip(1).take(SLABS - 2) {
                self.block([x, crown + 0.3 + 0.55 * j as f32, z + b], [w, 0.55, d], Mat::Dark);
            }
        }
        // The guide frame: columns from below the street to the top ring,
        // a lamp on each, and the girder rings between them.
        let lamp = if drop { 0.6 } else { 0.45 };
        for (k, [a, b]) in column_spots().enumerate() {
            let base = ground(x + a, z + b) - 1.0;
            self.block([x + a, (base + y + FRAME_H) / 2.0, z + b], [0.4, y + FRAME_H - base, 0.4], Mat::Dark);
            let m = if lamp_lit(k, drop) { Mat::Glow } else { Mat::Dark };
            self.block([x + a, y + FRAME_H + 0.2 + lamp / 2.0, z + b], [lamp; 3], m);
        }
        for up in TIERS {
            for ([a, b], [w, d]) in girders() {
                self.block([x + a, y + up - 0.15, z + b], [w, 0.3, d], Mat::Dark);
            }
        }
    }
}

/// Every column's place, as (across, along) from the holder's middle.
fn column_spots() -> impl Iterator<Item = [f32; 2]> {
    (0..COLUMNS).map(column_at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{side_of, Side};
    use crate::terrain::{count as count_of, spot};

    fn only(drop: bool, piece: usize, side: f32) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        f.gasholder(piece, side);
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

    fn holder() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Gasholder, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    fn at(piece: usize, x: f32, z: f32) -> f32 {
        FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32
    }

    #[test]
    fn one_gasholder_in_night_courier_only_behind_the_railway() {
        let n = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Gasholder, _)))).count();
        assert_eq!(n, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Gasholder, _)))));
        }
        // On the railway's bank, not on the station's piece, and clear of
        // the deck and its masts.
        let (piece, side) = holder();
        assert!(side > 0.0);
        assert_ne!(piece, super::super::city::STATION);
        let f = only(true, piece, side);
        let near = all(&f).map(|v| v.pos[0] * side).fold(f32::MAX, f32::min);
        assert!(near > super::super::city::RAIL_X + 1.6 + 0.6, "{near}");
    }

    #[test]
    fn the_holder_stays_beyond_the_field_in_its_piece_and_keeps_houses_off() {
        let (piece, side) = holder();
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
        assert!(super::super::taken(THEME, piece, side * OUT, ALONG));
        assert!(!super::super::taken(THEME, piece, side * OUT, ALONG + GUIDE + HOUSE + 1.0));
        for k in 0..count_of(THEME).0 + count_of(THEME).1 {
            if let Some(([hx, _, hz], _)) = spot(THEME, piece, k) {
                assert!(!taken(hx, hz, side), "house at {hx}, {hz}");
            }
        }
    }

    #[test]
    fn the_frame_stands_in_the_street_and_holds_the_risen_bell() {
        let (piece, side) = holder();
        let (x, z) = (side * OUT, ALONG);
        let f = only(false, piece, side);
        let low = all(&f).map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        for [a, b] in column_spots() {
            assert!(low < at(piece, x + a, z + b), "{low}");
        }
        // The lifts nest inside the tank and the frame, and each cup clears
        // the columns.
        assert!(LIFTS[1][0] < LIFTS[0][0] && LIFTS[0][0] + 0.15 < TANK[0]);
        assert!(TANK[0] < GUIDE - 0.2 - 0.1);
        let edge = girders().map(|([a, b], [w, d])| (a.abs() - w / 2.0).max(0.0).hypot((b.abs() - d / 2.0).max(0.0))).fold(f32::MAX, f32::min);
        assert!(edge > LIFTS[0][0] + 0.15, "{edge}");
        // At rest the outer lift stands in its tank and the inner one inside
        // it; risen, each still reaches into the one below, and the crown
        // stays under the top ring.
        for drop in [false, true] {
            let [o, i] = tops(drop);
            assert!(o - LIFTS[0][1] < TANK[1] - 0.2, "drop {drop}");
            assert!(i - LIFTS[1][1] < o - 0.3 && i > o, "drop {drop}");
            assert!(i + 0.3 + 0.55 + 0.275 <= FRAME_H, "drop {drop}");
        }
        assert!(REST[1] < TIERS[0] + 0.5);
        // Its lamps top the street's houses, which are at most 15 m tall.
        let peak = all(&f).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(peak > at(piece, x, z) + 15.5, "{peak}");
    }

    #[test]
    fn the_bell_rises_in_a_drop_and_lights_cups_and_lamps() {
        let (piece, side) = holder();
        let crown = |drop: bool| {
            let f = only(drop, piece, side);
            all(&f).filter(|v| is(v, Mat::Dark) && (v.pos[0] - side * OUT).abs() < 1.3 && (v.pos[2] - ALONG).abs() < 1.3).map(|v| v.pos[1]).fold(f32::MIN, f32::max)
        };
        assert!(crown(true) > crown(false) + 8.0);
        assert!((0..2).all(|k| RISEN[k] > REST[k] + 4.0));
        // Two lamps warn at rest; a drop lights every lamp and both cups and
        // leaves nothing pale above the tank.
        assert_eq!((0..COLUMNS).filter(|&k| lamp_lit(k, false)).count(), WARNING.len());
        assert!((0..COLUMNS).all(|k| lamp_lit(k, true)));
        let (plain, lit) = (only(false, piece, side), only(true, piece, side));
        assert!(count(&plain, Mat::Glow) > 0);
        assert!(count(&lit, Mat::Glow) > count(&plain, Mat::Glow) + 2 * SLABS * 12);
        let tank = at(piece, side * OUT, ALONG) + TANK[1] + 0.3;
        let pale_high = |f: &Faces| all(f).filter(|v| is(v, Mat::Pale) && v.pos[1] > tank).count();
        assert!(pale_high(&plain) > 0);
        assert_eq!(pale_high(&lit), 0);
        // Lamps face the way and the player.
        let lamps: Vec<_> = all(&lit).filter(|v| is(v, Mat::Glow) && v.pos[1] > at(piece, side * OUT, ALONG) + FRAME_H).collect();
        assert!(lamps.iter().any(|v| v.nrm[0] * side < 0.0) && lamps.iter().any(|v| v.nrm[2] > 0.0));
    }

    #[test]
    fn the_discs_are_round_and_the_rings_close() {
        let r = 3.0;
        let s: Vec<_> = disc(r).collect();
        assert_eq!(s.len(), SLABS);
        // Slabs touch along the way, are widest in the middle, and stay
        // inside the circle.
        for w in s.windows(2) {
            assert!((w[1][0] - w[0][0] - w[0][2]).abs() < 1e-4);
        }
        assert!((s[SLABS / 2][1] - 2.0 * r).abs() < 1e-4);
        assert!(s.iter().all(|[b, w, _]| (w / 2.0).hypot(*b) <= r + 1e-4));
        assert!((s[0][0] - s[0][2] / 2.0 + r).abs() < 1e-4);
        // Each girder reaches the next, so a ring reads whole, and every
        // column stands on the rings.
        let g: Vec<_> = girders().collect();
        for (k, ([a, b], [w, d])) in g.iter().enumerate() {
            let ([a2, b2], [w2, d2]) = g[(k + 1) % RING];
            assert!((a2 - a).abs() <= (w + w2) / 2.0 + 1e-3 && (b2 - b).abs() <= (d + d2) / 2.0 + 1e-3, "{k}");
        }
        for [a, b] in column_spots() {
            assert!((a.hypot(b) - GUIDE).abs() < 1e-4);
        }
    }
}
