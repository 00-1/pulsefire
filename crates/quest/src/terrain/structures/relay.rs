//! Salt Radio's relay station on the right-hand snow hill: a lattice mast
//! taller than the gates, held by two guy lines, an equipment hut with a lit
//! window and a dish turned to the way, all frosted on top.
//!
//! It stands beyond [`FIELD_X`]. Its beacons light with the kick; in a drop
//! every ring of the mast shows one and the top lamp grows.

use super::super::*;
use super::MID;

/// Salt Radio.
pub(super) const THEME: usize = 9;
/// The mast's foot across the way, and the hut and dish nearer the way.
const MAST_X: f32 = 27.0;
const NEAR_X: f32 = 22.5;
/// How tall the lattice is, in sections narrowing to the top.
const MAST_H: f32 = 22.0;
const SECTIONS: usize = 4;
/// Half the lattice's width at the foot and at the top.
const FOOT_HALF: f32 = 1.4;
const TOP_HALF: f32 = 0.5;
/// Where the guy lines meet the ground, along the way from the mast.
const GUY_DZ: f32 = 10.0;
const GUY_STEPS: usize = 6;
/// The hut and the dish, along the way.
const HUT_DZ: f32 = -5.0;
const DISH_DZ: f32 = 5.0;
const DISH: f32 = 3.4;

fn ground(piece: usize, x: f32, z: f32) -> f32 {
    FLOOR + column(THEME, &land(THEME), (x + HALF as f32).floor() as i32, piece as i32 * PIECE_M + z.floor() as i32).0 as f32
}

/// Half the lattice's width `u` of the way up (0 foot, 1 top).
fn half(u: f32) -> f32 {
    FOOT_HALF + (TOP_HALF - FOOT_HALF) * u
}

impl Faces {
    /// The station: mast, guys, hut and dish.
    pub(super) fn relay(&mut self, piece: usize, side: f32) {
        let (x, z) = (side * MAST_X, MID);
        let y = ground(piece, x, z);
        // A footing, snow on it.
        self.block([x, y - 0.6, z], [4.0, 2.4, 4.0], Mat::Rock);
        self.block([x, y + 0.65, z], [4.2, 0.1, 4.2], Mat::Pale);
        let base = y + 0.6;
        let h = MAST_H / SECTIONS as f32;
        let lit = if self.drop { 0.9 } else { 0.6 };
        for j in 0..SECTIONS {
            let (u0, u1) = (j as f32 / SECTIONS as f32, (j + 1) as f32 / SECTIONS as f32);
            let w = half((u0 + u1) / 2.0);
            let mid = base + h * (j as f32 + 0.5);
            // Four legs, stepping in at each ring.
            for (dx, dz) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                self.block([x + dx * w, mid, z + dz * w], [0.3, h, 0.3], Mat::Dark);
            }
            // The ring at its top on the three faces in sight, frost on the
            // near bar; the platform caps the last one.
            let ring = base + h * (j + 1) as f32;
            let r = half(u1);
            if j < SECTIONS - 1 {
                for s in [-1.0f32, 1.0] {
                    self.block([x, ring, z + s * r], [2.0 * r + 0.3, 0.2, 0.2], Mat::Dark);
                }
                self.block([x - side * r, ring, z], [0.2, 0.2, 2.0 * r + 0.3], Mat::Dark);
                self.block([x, ring + 0.15, z + r], [2.0 * r + 0.3, 0.1, 0.22], Mat::Pale);
            }
            // A brace across the face towards the way.
            self.block([x - side * w, mid, z], [0.16, 0.16, 2.0 * w], Mat::Dark);
            // A beacon on the corner nearest the way: every other ring, every
            // ring in a drop.
            if j < SECTIONS - 1 && (self.drop || j % 2 == 1) {
                self.block([x - side * r, ring + 0.45, z + r], [lit * 0.7, lit * 0.7, lit * 0.7], Mat::Glow);
            }
        }
        let top = base + MAST_H;
        // The whip and the lamp at the top.
        self.block([x, top + 1.6, z], [0.14, 3.2, 0.14], Mat::Dark);
        self.block([x, top + 0.2, z], [1.4, 0.4, 1.4], Mat::Dark);
        self.block([x, top + 3.4, z], [lit, lit, lit], Mat::Glow);
        // Two guys, from two thirds up down to anchors along the way, as
        // short dashes of steel.
        let hold = base + MAST_H * 0.66;
        for s in [-1.0f32, 1.0] {
            let (az, ax) = (z + s * GUY_DZ, x + side * 1.0);
            let ay = ground(piece, ax, az);
            self.block([ax, ay, az], [1.0, 1.0, 1.0], Mat::Rock);
            let from = [x + side * 0.3, hold, z + s * half(0.66)];
            let to = [ax, ay + 0.5, az];
            let len = (to[2] - from[2]).abs() / GUY_STEPS as f32;
            for k in 0..GUY_STEPS {
                let t = (k as f32 + 0.5) / GUY_STEPS as f32;
                let p = [0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * t);
                self.block(p, [0.12, 0.12, len * 0.8], Mat::Dark);
            }
        }
        self.hut(piece, side);
        self.dish(piece, side);
    }

    /// The equipment hut: dark walls, a snowed roof, a window to the way and
    /// a cable tray up to the mast.
    fn hut(&mut self, piece: usize, side: f32) {
        let (x, z) = (side * NEAR_X, MID + HUT_DZ);
        let y = ground(piece, x, z);
        self.block([x, y + 0.6, z], [3.2, 3.2, 3.0], Mat::Dark);
        self.block([x, y + 2.35, z], [3.8, 0.3, 3.6], Mat::Rock);
        self.block([x, y + 2.6, z], [3.6, 0.2, 3.4], Mat::Pale);
        self.along(x - side * 1.62, [y + 0.8, y + 1.6], [z - 0.8, z + 0.2], -side, Mat::Glow);
        self.across([x - 0.4, x + 0.4], [y + 0.4, y + 1.8], z + 1.52, 1.0, Mat::Rock);
        // The tray, from the hut's back to the mast's foot.
        let foot = ground(piece, side * MAST_X, MID) + 2.0;
        let tray = y.max(foot - 1.0) + 1.8;
        let (z0, z1) = (z + 1.5, MID - FOOT_HALF);
        self.block([side * (NEAR_X + 1.0), tray, (z0 + z1) / 2.0], [0.4, 0.2, z1 - z0], Mat::Dark);
        self.block([side * (NEAR_X + 1.0), (tray + y) / 2.0, z0 + 0.2], [0.2, tray - y, 0.2], Mat::Dark);
    }

    /// The dish on its pedestal, turned to the way, its feed lit.
    fn dish(&mut self, piece: usize, side: f32) {
        let (x, z) = (side * NEAR_X, MID + DISH_DZ);
        let y = ground(piece, x, z);
        let c = y + 1.6 + DISH / 2.0;
        self.block([x + side * 0.6, y + 0.4, z], [1.6, 2.4, 1.6], Mat::Rock);
        self.block([x + side * 0.6, (y + c) / 2.0 + 0.5, z], [0.5, c - y - 1.0, 0.5], Mat::Dark);
        // The bowl behind a pale rim, frost on the top edge.
        self.block([x + side * 0.4, c, z], [0.4, DISH - 0.6, DISH - 0.6], Mat::Dark);
        for s in [-1.0f32, 1.0] {
            self.block([x, c + s * (DISH / 2.0 - 0.15), z], [0.3, 0.3, DISH], Mat::Pale);
            self.block([x, c, z + s * (DISH / 2.0 - 0.15)], [0.3, DISH - 0.6, 0.3], Mat::Pale);
        }
        // The feed on its arm.
        self.block([x - side * 0.9, c, z], [1.6, 0.14, 0.14], Mat::Dark);
        let f = if self.drop { 0.6 } else { 0.4 };
        self.block([x - side * 1.8, c, z], [f, f, f], Mat::Glow);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{side_of, taken, Side, FIELD_SKY};
    use super::*;

    fn only(drop: bool, piece: usize, side: f32) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        f.relay(piece, side);
        f
    }

    fn all(f: &Faces) -> impl Iterator<Item = &crate::mesh::Vertex> {
        f.front.iter().chain(&f.back)
    }

    fn glows(f: &Faces) -> usize {
        all(f).filter(|v| (v.nrm.iter().map(|c| c * c).sum::<f32>().sqrt() - 1.0 - Mat::Glow as u8 as f32).abs() < 0.01).count()
    }

    fn station() -> (usize, f32) {
        (0..PIECES).find_map(|p| match side_of(THEME, p) {
            Some((Side::Relay, s)) => Some((p, s)),
            _ => None,
        }).unwrap()
    }

    #[test]
    fn the_station_stands_beyond_the_field_in_salt_radio_only() {
        let (piece, side) = station();
        for drop in [false, true] {
            for v in all(&only(drop, piece, side)) {
                assert!(v.pos[0] * side > FIELD_X + 2.0, "{:?}", v.pos);
                assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "{:?}", v.pos);
            }
        }
        let stations = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Relay, _)))).count();
        assert_eq!(stations, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Relay, _)))));
        }
    }

    #[test]
    fn the_mast_rises_over_the_gates_and_its_beacons_multiply_in_a_drop() {
        let (piece, side) = station();
        let (plain, lit) = (only(false, piece, side), only(true, piece, side));
        let peak = all(&plain).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(peak > FIELD_SKY + 2.0, "{peak}");
        assert!(glows(&plain) > 0 && 2 * glows(&lit) > 3 * glows(&plain), "{} {}", glows(&plain), glows(&lit));
    }

    #[test]
    fn everything_stands_on_the_snow_and_keeps_trees_off() {
        let (piece, side) = station();
        // The footing, the hut and the dish reach into the ground below them.
        for (x, z, r, foot) in [(MAST_X, MID, 2.1, -1.8), (NEAR_X, MID + HUT_DZ, 1.7, -1.0), (NEAR_X + 0.6, MID + DISH_DZ, 0.9, -0.8)] {
            let g = ground(piece, side * x, z);
            let f = only(false, piece, side);
            let low = all(&f).filter(|v| (v.pos[0] - side * x).abs() < r && (v.pos[2] - z).abs() < r).map(|v| v.pos[1]).fold(f32::MAX, f32::min);
            assert!(low <= g + foot + 1e-3, "{x} {z}: {low} over {g}");
        }
        // The guys come down to their anchors.
        for s in [-1.0f32, 1.0] {
            let (ax, az) = (side * (MAST_X + 1.0), MID + s * GUY_DZ);
            assert!((0.0..PIECE_M as f32).contains(&az));
            assert!(ground(piece, ax, az) < FLOOR + 30.0);
        }
        for (x, z) in [(MAST_X, MID), (NEAR_X, MID + HUT_DZ), (NEAR_X, MID + DISH_DZ), (MAST_X + 1.0, MID - GUY_DZ)] {
            assert!(taken(THEME, piece, side * x, z), "{x} {z}");
        }
        // The near half of the way stays free.
        assert!(!taken(THEME, piece, -side * NEAR_X, MID));
    }
}
