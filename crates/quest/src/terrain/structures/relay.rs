//! Salt Radio's relay station, where the ruined keep stood on the left bank:
//! a lattice mast with beacons, a dish turned towards the way, and a snowed-in
//! equipment hut with a lit window and icicles under its eaves.
//!
//! Everything stands beyond [`FIELD_X`]. In a drop the beacons and the dish's
//! feed grow, and rings of light go out from the mast's top as if it sent.

use super::super::*;
use super::{SIDE_X, SIDE_Z};

/// Salt Radio.
pub(super) const THEME: usize = 9;
/// How tall the mast is over its plinth, and its collars.
const MAST_H: f32 = 22.0;
const COLLARS: usize = 7;
/// Half the mast's width, leg to leg.
const LEG: f32 = 0.9;
/// The hut, from the mast towards the way and along it.
const HUT: [f32; 2] = [2.6, 3.6];
const HUT_SIZE: [f32; 3] = [2.8, 2.4, 3.0];

fn ground(piece: usize, x: f32, z: f32) -> f32 {
    FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32
}

impl Faces {
    /// The station on `side` of `piece`.
    pub(super) fn relay(&mut self, piece: usize, side: f32) {
        let (x, z) = (side * SIDE_X, SIDE_Z);
        let y = ground(piece, x, z);
        // A plinth of packed snow and rock.
        self.block([x, y - 0.4, z], [3.6, 2.0, 3.6], Mat::Rock);
        self.block([x, y + 0.75, z], [3.0, 0.3, 3.0], Mat::Pale);
        let base = y + 0.9;
        let top = base + MAST_H;
        // Four legs, bound by collars; every other collar holds a lamp.
        for (dx, dz) in [(-LEG, -LEG), (-LEG, LEG), (LEG, -LEG), (LEG, LEG)] {
            self.block([x + dx, (base + top) / 2.0, z + dz], [0.25, MAST_H, 0.25], Mat::Dark);
        }
        for j in 1..=COLLARS {
            let up = base + MAST_H * j as f32 / (COLLARS + 1) as f32;
            self.block([x, up, z], [2.0 * LEG + 0.3, 0.2, 2.0 * LEG + 0.3], Mat::Dark);
            if self.drop || j % 3 == 0 {
                self.block([x - side * (LEG + 0.2), up + 0.3, z + LEG], [0.35, 0.35, 0.35], Mat::Glow);
            }
        }
        // The beacon on top, on a short spike.
        self.block([x, top + 0.8, z], [0.2, 1.6, 0.2], Mat::Dark);
        let beacon = if self.drop { 1.2 } else { 0.7 };
        self.block([x, top + 1.6 + beacon / 2.0, z], [beacon, beacon, beacon], Mat::Glow);
        // The dish, high on the side towards the way and facing the rider:
        // a stepped round of light panels on a dark frame, the feed before it.
        let (dx, dy, dz) = (x - side * (LEG + 0.6), base + MAST_H * 0.62, z + LEG + 0.6);
        self.block([dx, dy, dz - 0.25], [0.6, 0.6, 0.5], Mat::Dark);
        self.block([dx, dy, dz + 0.1], [3.2, 1.6, 0.3], Mat::Pale);
        self.block([dx, dy, dz + 0.1], [1.6, 3.2, 0.3], Mat::Pale);
        self.block([dx, dy, dz + 0.1], [2.6, 2.6, 0.25], Mat::Rock);
        let feed = if self.drop { 0.7 } else { 0.4 };
        self.block([dx, dy, dz + 1.3], [0.12, 0.12, 2.1], Mat::Dark);
        self.block([dx, dy, dz + 2.4], [feed, feed, feed], Mat::Glow);
        if self.drop {
            // Rings going out from the top, wider and thinner as they go.
            for (j, r) in [1.6f32, 2.8, 4.0].into_iter().enumerate() {
                let up = top - 1.0 - 1.4 * j as f32;
                let t = 0.25 - 0.05 * j as f32;
                for s in [-1.0f32, 1.0] {
                    self.block([x, up, z + s * r], [2.0 * r, t, t], Mat::Glow);
                    self.block([x + s * r, up, z], [t, t, 2.0 * r], Mat::Glow);
                }
            }
        }
        // The hut, nearer the way: dark walls, a snow roof with an overhang,
        // icicles under the eaves, a lit window and door towards the rider.
        let (hx, hz) = (x - side * HUT[0], z + HUT[1]);
        let [hw, hh, hd] = HUT_SIZE;
        let hy = ground(piece, hx, hz);
        let floor = hy.max(y);
        let foot = hy.min(y) - 0.5;
        self.block([hx, (foot + floor + hh) / 2.0, hz], [hw, floor + hh - foot, hd], Mat::Dark);
        self.block([hx, floor + hh + 0.3, hz], [hw + 0.6, 0.6, hd + 0.6], Mat::Pale);
        for (j, ix) in [-1.0f32, -0.3, 0.5, 1.1].into_iter().enumerate() {
            let long = 0.3 + 0.2 * (j % 2) as f32;
            self.block([hx + ix, floor + hh - long / 2.0, hz + hd / 2.0 + 0.2], [0.12, long, 0.12], Mat::Pale);
        }
        self.along(hx - side * (hw / 2.0 + 0.02), [floor + 1.0, floor + 1.7], [hz - 0.9, hz - 0.1], -side, Mat::Glow);
        self.across([hx - 0.4, hx + 0.4], [floor, floor + 1.8], hz + hd / 2.0 + 0.02, 1.0, if self.drop { Mat::Glow } else { Mat::Rock });
        // The cable from the hut up into the mast.
        let run = (hx - x).abs() - hw / 2.0 - LEG;
        self.block([x - side * (LEG + run / 2.0), floor + hh - 0.4, z + LEG], [run, 0.15, 0.15], Mat::Dark);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{side_of, Side, FIELD_SKY};

    fn only(drop: bool, piece: usize, side: f32) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        f.relay(piece, side);
        f
    }

    fn all(f: &Faces) -> impl Iterator<Item = &crate::mesh::Vertex> {
        f.front.iter().chain(&f.back)
    }

    /// The material a vertex was drawn in.
    fn mat(v: &crate::mesh::Vertex) -> u8 {
        (v.nrm.iter().map(|c| c * c).sum::<f32>().sqrt() - 1.0).round() as u8
    }

    fn glow(f: &Faces) -> usize {
        all(f).filter(|v| mat(v) == Mat::Glow as u8).count()
    }

    fn station() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Relay, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn the_station_stands_once_and_only_in_salt_radio() {
        let n = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Relay, _)))).count();
        assert_eq!(n, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Relay, _)))));
        }
    }

    #[test]
    fn the_station_keeps_out_of_the_targets_space() {
        let (piece, side) = station();
        for drop in [false, true] {
            let f = only(drop, piece, side);
            assert!(!f.front.is_empty());
            for v in all(&f) {
                assert!(v.pos[0] * side > FIELD_X + 2.0, "{:?}", v.pos);
                assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "{:?}", v.pos);
                assert!(v.pos.iter().chain(&v.nrm).all(|c| c.is_finite()));
            }
        }
    }

    #[test]
    fn the_mast_rises_over_the_gates_and_sends_in_a_drop() {
        let (piece, side) = station();
        let (plain, lit) = (only(false, piece, side), only(true, piece, side));
        let peak = all(&plain).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(peak > FIELD_SKY + 5.0, "{peak}");
        // The dish faces the rider: light panels seen from the player's side.
        let dish = plain
            .front
            .iter()
            .filter(|v| v.nrm[2] > 0.0 && mat(v) == Mat::Pale as u8 && v.pos[1] > FIELD_SKY - 5.0)
            .count();
        assert!(dish >= 12, "{dish}");
        assert!(glow(&plain) > 0 && glow(&lit) > 3 * glow(&plain), "{} {}", glow(&plain), glow(&lit));
    }

    #[test]
    fn the_station_keeps_trees_off_its_ground() {
        let (piece, side) = station();
        let taken = super::super::taken;
        assert!(taken(THEME, piece, side * SIDE_X, SIDE_Z));
        assert!(taken(THEME, piece, side * (SIDE_X - HUT[0]), SIDE_Z + HUT[1]));
        // The hut's corners, too.
        for (a, b) in [(-1.0, -1.0), (1.0, 1.0)] {
            let (x, z) = (side * (SIDE_X - HUT[0] + a * HUT_SIZE[0] / 2.0), SIDE_Z + HUT[1] + b * HUT_SIZE[2] / 2.0);
            assert!(taken(THEME, piece, x, z), "{x} {z}");
        }
    }
}
