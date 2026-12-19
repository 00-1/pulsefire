//! Salt Radio's relay station: a lattice mast on the left bank where the
//! ruined keep stood, with dishes turned to the way, red-capped lamps up its
//! height, and a snowed-in equipment hut at its foot whose strip of lamps
//! spells S O S, the song's signature: three short, three long, three short.
//!
//! All of it stands beyond [`FIELD_X`]. In a drop the lamps grow, the beacon
//! on top doubles and the hut's window and signal burn brighter.

use super::super::*;
use super::{SIDE_X, SIDE_Z};

/// Salt Radio.
pub(super) const THEME: usize = 9;
/// The mast's height over its footing, and its widths at the foot and top.
const MAST_H: f32 = 24.0;
const FOOT_W: f32 = 3.2;
const TOP_W: f32 = 1.4;
/// Storeys of the lattice, each with a band of bars.
const STOREYS: usize = 6;
/// The hut, nearer the player than the mast and a little further from the way.
const HUT: [f32; 2] = [1.0, 5.0];
const HUT_SIZE: [f32; 3] = [4.4, 2.6, 3.6];
/// The S O S strip: lamp lengths in metres, with gaps between.
const DOT: f32 = 0.2;
const DASH: f32 = 0.55;
const GAP: f32 = 0.12;

/// The signal, as lamp lengths: three short, three long, three short.
pub(super) fn sos() -> [f32; 9] {
    [DOT, DOT, DOT, DASH, DASH, DASH, DOT, DOT, DOT]
}

/// Whether the station stands at (`x`, `z`) of a piece seen from `side`.
pub(super) fn taken(x: f32, z: f32, side: f32) -> bool {
    x * side > SIDE_X - 3.0 && (SIDE_Z - 2.7..SIDE_Z + HUT[1] + HUT_SIZE[2] / 2.0 + 1.0).contains(&z)
}

/// The mast's width at `up` metres over its footing.
fn width(up: f32) -> f32 {
    FOOT_W + (TOP_W - FOOT_W) * (up / MAST_H).clamp(0.0, 1.0)
}

impl Faces {
    /// The mast, its dishes and lamps, and the hut with its signal.
    pub(super) fn relay(&mut self, piece: usize, side: f32) {
        let (x, z) = (side * SIDE_X, SIDE_Z);
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let y = ground(x, z);
        // A footing of rimed concrete, sunk into the snow.
        self.block([x, y - 0.3, z], [FOOT_W + 1.4, 1.6, FOOT_W + 1.4], Mat::Rock);
        let base = y + 0.5;
        // Four legs, leaning in storey by storey.
        let h = MAST_H / STOREYS as f32;
        for j in 0..STOREYS {
            let (lo, hi) = (h * j as f32, h * (j + 1) as f32);
            let w = width((lo + hi) / 2.0);
            for (dx, dz) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                self.block([x + dx * w / 2.0, base + (lo + hi) / 2.0, z + dz * w / 2.0], [0.24, h + 0.1, 0.24], Mat::Dark);
            }
            // A band at the top of each storey, rimed on its upper edge.
            let w = width(hi);
            let up = base + hi;
            self.block([x, up, z - w / 2.0], [w, 0.16, 0.14], Mat::Dark);
            self.block([x, up, z + w / 2.0], [w, 0.16, 0.14], Mat::Dark);
            self.block([x - side * w / 2.0, up, z], [0.14, 0.16, w], Mat::Pale);
            // A brace across the face the player sees, every other storey.
            if j % 2 == 0 {
                self.block([x, base + (lo + hi) / 2.0, z + width(lo) / 2.0], [0.12, h, 0.1], Mat::Dark);
            }
        }
        let top = base + MAST_H;
        // Dishes turned towards the way, a feed in front of each.
        for (k, up) in [0.42f32, 0.6, 0.78].into_iter().enumerate() {
            let at = base + MAST_H * up;
            let face = x - side * (width(MAST_H * up) / 2.0 + 0.35);
            let dz = [0.0, -0.6, 0.6][k];
            let d = 1.8 - 0.3 * k as f32;
            self.block([face, at, z + dz], [0.3, d, d], Mat::Pale);
            self.block([face - side * 0.35, at, z + dz], [0.4, 0.5, 0.5], Mat::Rock);
            self.block([face - side * 0.75, at, z + dz], [0.3, 0.14, 0.14], Mat::Dark);
        }
        // Lamps on the face towards the player, larger in a drop.
        let lamp = if self.drop { 0.55 } else { 0.35 };
        for j in (1..STOREYS).step_by(2) {
            let up = base + h * j as f32 + 0.35;
            let w = width(h * j as f32);
            for dx in [-1.0, 1.0] {
                self.block([x + dx * w / 2.0, up, z + w / 2.0 + 0.15], [lamp, lamp, lamp], Mat::Glow);
            }
        }
        // The aerial on top and its beacon.
        self.block([x, top + 1.5, z], [0.18, 3.0, 0.18], Mat::Dark);
        let beacon = if self.drop { 1.0 } else { 0.5 };
        self.block([x, top + 3.0 + beacon / 2.0, z], [beacon, beacon, beacon], Mat::Glow);
        if self.drop {
            self.block([x, top + 0.3, z], [0.7, 0.7, 0.7], Mat::Glow);
        }
        self.hut(ground, side);
    }

    /// The equipment hut, half in a drift, with its lit window and signal.
    fn hut(&mut self, ground: impl Fn(f32, f32) -> f32, side: f32) {
        let (x, z) = (side * (SIDE_X + HUT[0]), SIDE_Z + HUT[1]);
        let [w, hh, d] = HUT_SIZE;
        let foot = [-1.0f32, 1.0].iter().flat_map(|a| [-1.0f32, 1.0].map(|b| ground(x + a * w / 2.0, z + b * d / 2.0))).fold(f32::MAX, f32::min);
        let floor = ground(x, z);
        let lo = foot - 0.5;
        self.block([x, (lo + floor + hh) / 2.0, z], [w, floor + hh - lo, d], Mat::Rock);
        // A roof of snow, overhanging, and a drift against the near wall.
        self.block([x, floor + hh + 0.25, z], [w + 0.6, 0.5, d + 0.6], Mat::Pale);
        self.block([x, floor + 0.3, z + d / 2.0 + 0.4], [w + 0.4, 1.2, 0.8], Mat::Pale);
        // The window on the side towards the way.
        let wall = x - side * (w / 2.0 + 0.02);
        let pane = if self.drop { [floor + 1.0, floor + 2.0] } else { [floor + 1.2, floor + 1.8] };
        self.along(wall, pane, [z - 0.6, z + 0.6], -side, Mat::Glow);
        // S O S along the face the player sees, above the drift.
        let face = z + d / 2.0 + 0.02;
        let long: f32 = sos().iter().sum::<f32>() + GAP * 8.0;
        let mut at = x - long / 2.0;
        let band = if self.drop { [floor + 1.9, floor + 2.3] } else { [floor + 2.0, floor + 2.2] };
        for l in sos() {
            self.across([at, at + l], band, face, 1.0, Mat::Glow);
            at += l + GAP;
        }
        // A short stack with a cap of snow.
        self.block([x + side * 0.9, floor + hh + 1.0, z - 1.2], [0.4, 1.6, 0.4], Mat::Dark);
        self.block([x + side * 0.9, floor + hh + 1.9, z - 1.2], [0.6, 0.2, 0.6], Mat::Pale);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{side_of, Side, FIELD_SKY};

    fn only(drop: bool, build: impl Fn(&mut Faces)) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        build(&mut f);
        f
    }

    fn all(f: &Faces) -> impl Iterator<Item = &crate::mesh::Vertex> {
        f.front.iter().chain(&f.back)
    }

    fn glow(f: &Faces) -> usize {
        all(f).filter(|v| (v.nrm.iter().map(|c| c * c).sum::<f32>().sqrt() - 1.0 - Mat::Glow as u8 as f32).abs() < 0.01).count()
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
    fn one_station_in_salt_radio_only() {
        let n = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Relay, _)))).count();
        assert_eq!(n, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Relay, _)))));
        }
    }

    #[test]
    fn the_station_stays_beyond_the_field_and_in_its_piece() {
        let (piece, side) = station();
        for drop in [false, true] {
            let f = only(drop, |f| f.relay(piece, side));
            assert!(!f.front.is_empty());
            for v in all(&f) {
                assert!(v.pos[0] * side > FIELD_X + 2.0, "{:?}", v.pos);
                assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "{:?}", v.pos);
            }
        }
    }

    #[test]
    fn the_mast_towers_over_the_gate_and_stands_on_the_ground() {
        let (piece, side) = station();
        let f = only(false, |f| f.relay(piece, side));
        let peak = all(&f).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(peak > FIELD_SKY + 8.0, "{peak}");
        // Its footing and every hut corner go below the snow.
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let low = all(&f).map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        assert!(low < ground(side * SIDE_X, SIDE_Z));
        assert!(width(0.0) > width(MAST_H) && width(MAST_H) > 1.0);
        // Trees keep off the mast and the hut.
        assert!(super::super::taken(THEME, piece, side * SIDE_X, SIDE_Z));
        assert!(super::super::taken(THEME, piece, side * (SIDE_X + HUT[0]), SIDE_Z + HUT[1]));
        assert!(!super::super::taken(THEME, piece, -side * SIDE_X, SIDE_Z));
    }

    #[test]
    fn the_hut_signals_sos_and_the_station_brightens_in_a_drop() {
        let s = sos();
        assert!(s[..3].iter().chain(&s[6..]).all(|&l| l == DOT) && s[3..6].iter().all(|&l| l == DASH));
        assert!(DASH >= 2.5 * DOT);
        // The strip fits on the hut's face.
        assert!(s.iter().sum::<f32>() + GAP * 8.0 < HUT_SIZE[0]);
        let (piece, side) = station();
        let (plain, lit) = (only(false, |f| f.relay(piece, side)), only(true, |f| f.relay(piece, side)));
        // Nine signal lamps, a window, six on the mast and the beacon.
        assert!(glow(&plain) >= 6 * (9 + 1 + 6 + 1), "{}", glow(&plain));
        assert!(glow(&lit) > glow(&plain));
    }
}
