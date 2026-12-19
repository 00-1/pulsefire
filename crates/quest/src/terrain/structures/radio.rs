//! Salt Radio's relay station: a banded lattice mast on the left bank with
//! drum antennas, a beacon on top and an equipment hut at its foot.
//!
//! It takes the place of the ruined keep and stands beyond [`FIELD_X`], its
//! top well over the field's sky. In a drop the beacon grows, a lamp lights on
//! every platform, and two square halos of light ring the top: the signal
//! going out.

use super::super::*;
use super::{SIDE_X, SIDE_Z};

/// Salt Radio.
pub(super) const THEME: usize = 9;
/// The mast's height over its plinth, and the stages it is built in.
const MAST_H: f32 = 24.0;
const STAGES: usize = 6;
/// How far in from the mast the hut stands, and how far towards the player.
const HUT_IN: f32 = 3.6;
const HUT_Z: f32 = 4.2;

fn ground(piece: usize, x: f32, z: f32) -> f32 {
    FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32
}

/// Half the mast's width in stage `j`: it narrows as it goes up.
fn half(j: usize) -> f32 {
    1.3 - 0.16 * j as f32
}

impl Faces {
    /// The mast, its antennas and lights, and the hut.
    pub(super) fn radio(&mut self, piece: usize, side: f32) {
        let (x, z) = (side * SIDE_X, SIDE_Z);
        let y = ground(piece, x, z);
        // A concrete plinth half sunk in the snow.
        self.block([x, y - 0.4, z], [4.4, 1.8, 4.4], Mat::Rock);
        let base = y + 0.5;
        let h = MAST_H / STAGES as f32;
        for j in 0..STAGES {
            let (w, at) = (half(j), base + h * j as f32);
            // Four legs, banded dark and light like a warning mast.
            let leg = if j % 2 == 0 { Mat::Dark } else { Mat::Pale };
            for (dx, dz) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                self.block([x + dx * w, at + h / 2.0, z + dz * w], [0.3, h, 0.3], leg);
            }
            // A rung half way and a platform on top of each stage.
            self.block([x, at + h / 2.0, z], [2.0 * w, 0.15, 2.0 * w], Mat::Dark);
            self.block([x, at + h, z], [2.0 * w + 0.5, 0.25, 2.0 * w + 0.5], Mat::Dark);
            // A lamp on the corner towards the way: every other platform, all in a drop.
            if self.drop || j % 2 == 1 {
                self.block([x - side * (w + 0.3), at + h + 0.3, z + w], [0.4, 0.4, 0.4], Mat::Glow);
            }
        }
        let top = base + MAST_H;
        // Drum antennas: one faces the player, one the way.
        let w = half(3);
        self.block([x, base + 3.5 * h, z + w + 0.45], [1.5, 1.5, 0.6], Mat::Pale);
        self.block([x, base + 3.5 * h, z + w + 0.8], [0.9, 0.9, 0.1], Mat::Rock);
        let w = half(4);
        self.block([x - side * (w + 0.45), base + 4.4 * h, z - 0.3], [0.6, 1.3, 1.3], Mat::Pale);
        // A whip and a cross of dipoles, then the beacon.
        self.block([x, top + 1.6, z], [0.2, 3.2, 0.2], Mat::Dark);
        self.block([x, top + 0.9, z], [3.4, 0.15, 0.15], Mat::Dark);
        self.block([x, top + 0.9, z], [0.15, 0.15, 3.4], Mat::Dark);
        let lamp = if self.drop { 1.6 } else { 0.8 };
        self.block([x, top + 3.2 + lamp / 2.0, z], [lamp, lamp, lamp], Mat::Glow);
        if self.drop {
            // Two square halos round the top, the wider one higher.
            for (r, up) in [(2.6f32, 1.2f32), (4.4, 2.6)] {
                let at = top + up;
                for s in [-1.0, 1.0] {
                    self.block([x, at, z + s * r], [2.0 * r, 0.25, 0.25], Mat::Glow);
                    self.block([x + s * r, at, z], [0.25, 0.25, 2.0 * r], Mat::Glow);
                }
            }
        }
        // The equipment hut, roofed in snow, a lit window towards the way.
        let (hx, hz) = (x - side * HUT_IN, z + HUT_Z);
        let hy = ground(piece, hx, hz);
        let floor = hy.max(y);
        let foot = hy.min(y) - 0.5;
        self.block([hx, (foot + floor + 2.4) / 2.0, hz], [2.6, floor + 2.4 - foot, 2.6], Mat::Rock);
        self.block([hx, floor + 2.6, hz], [3.0, 0.4, 3.0], Mat::Pale);
        self.along(hx - side * 1.32, [floor + 1.0, floor + 1.7], [hz - 0.6, hz + 0.2], -side, Mat::Glow);
        self.across([hx - 0.4, hx + 0.4], [floor, floor + 1.8], hz + 1.32, 1.0, Mat::Dark);
        self.block([hx + side * 0.4, floor + 3.3, hz - 0.4], [0.2, 1.0, 0.2], Mat::Dark);
        self.block([hx + side * 0.4, floor + 3.9, hz - 0.2], [0.9, 0.9, 0.2], Mat::Pale);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{side_of, taken, Side, FIELD_SKY};

    fn only(drop: bool, build: impl Fn(&mut Faces)) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        build(&mut f);
        f
    }

    fn all(f: &Faces) -> impl Iterator<Item = &crate::mesh::Vertex> {
        f.front.iter().chain(&f.back)
    }

    fn mast() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Radio, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    /// Faces of lit material.
    fn lit(f: &Faces) -> usize {
        all(f).filter(|v| (v.nrm.iter().map(|c| c * c).sum::<f32>().sqrt() - 1.0 - Mat::Glow as u8 as f32).abs() < 0.01).count()
    }

    #[test]
    fn the_mast_stands_clear_of_the_targets_and_rises_over_them() {
        let (piece, side) = mast();
        for drop in [false, true] {
            let f = only(drop, |f| f.radio(piece, side));
            for v in all(&f) {
                assert!(v.pos[0] * side > FIELD_X + 2.0, "{:?}", v.pos);
                assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "{:?}", v.pos);
                assert!(v.pos.iter().chain(&v.nrm).all(|c| c.is_finite()));
            }
            let peak = all(&f).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
            assert!(peak > FIELD_SKY + 5.0, "{peak}");
        }
        // Its plinth and its hut keep trees and rocks off.
        assert!(taken(THEME, piece, side * SIDE_X, SIDE_Z));
        assert!(taken(THEME, piece, side * (SIDE_X - HUT_IN), SIDE_Z + HUT_Z));
    }

    #[test]
    fn there_is_one_mast_and_only_in_salt_radio() {
        let masts = |theme| (0..PIECES).filter(|&p| matches!(side_of(theme, p), Some((Side::Radio, _)))).count();
        assert_eq!(masts(THEME), 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert_eq!(masts(theme), 0, "theme {theme}");
        }
    }

    #[test]
    fn the_mast_narrows_upwards_and_sends_in_a_drop() {
        assert!((1..STAGES).all(|j| half(j) < half(j - 1)) && half(STAGES - 1) > 0.3);
        let (piece, side) = mast();
        let (plain, drop) = (only(false, |f| f.radio(piece, side)), only(true, |f| f.radio(piece, side)));
        assert!(lit(&plain) > 0 && lit(&drop) > 3 * lit(&plain), "{} {}", lit(&plain), lit(&drop));
        // Static: no more than a few hundred blocks' worth of corners.
        assert!(all(&drop).count() < 2_000, "{}", all(&drop).count());
    }
}
