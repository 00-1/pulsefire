//! Salt Radio's relay station: a lattice mast on the left of the frozen
//! valley, painted in light and dark bands, with panel aerials and a beacon
//! on its whip, and an equipment hut with a lit window at its foot.
//!
//! It stands where Salt Radio's ruined keep stood, beyond [`FIELD_X`]. Its
//! lamps face the way: the top one and one halfway up burn all the time, and
//! in a drop every band lights, its face towards the player glows and the
//! beacon grows.

use super::super::*;
use super::{SIDE_X, SIDE_Z};

/// Salt Radio.
pub(super) const THEME: usize = 9;
/// The mast's tiers, how tall each is, and how wide the lowest and the
/// narrowing per tier.
const TIERS: usize = 6;
const TIER_H: f32 = 4.4;
const FOOT_W: f32 = 3.4;
const NARROW: f32 = 0.4;
/// Legs and the whip on top.
const LEG: f32 = 0.3;
const WHIP: f32 = 4.0;

/// How wide tier `j` is.
fn width(j: usize) -> f32 {
    FOOT_W - NARROW * j as f32
}

/// Where the hut stands from the mast, towards the way and towards the
/// player.
const HUT: [f32; 2] = [1.6, 3.6];

impl Faces {
    /// The mast with its aerials, beacon and hut.
    pub(super) fn relay(&mut self, piece: usize, side: f32) {
        let (x, z) = (side * SIDE_X, SIDE_Z);
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let y = ground(x, z);
        // A concrete footing, set into the slope.
        self.block([x, y - 0.4, z], [FOOT_W + 1.4, 1.6, FOOT_W + 1.4], Mat::Rock);
        let base = y + 0.4;
        for j in 0..TIERS {
            let (w, y0) = (width(j), base + TIER_H * j as f32);
            let a = w / 2.0 - LEG / 2.0;
            // Legs painted in bands, like a mast near an airfield.
            let paint = if j % 2 == 0 { Mat::Pale } else { Mat::Rock };
            for (dx, dz) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                self.block([x + dx * a, y0 + TIER_H / 2.0, z + dz * a], [LEG, TIER_H, LEG], paint);
            }
            // The ring at the top of the tier, and its lamp towards the way.
            let top = y0 + TIER_H;
            self.block([x, top - 0.15, z], [w, 0.3, w], Mat::Dark);
            if self.drop {
                self.across([x - a, x + a], [top - 0.3, top], z + w / 2.0 + 0.02, 1.0, Mat::Glow);
            }
            if self.drop || j == TIERS / 2 || j == TIERS - 1 {
                self.block([x - side * (w / 2.0 + 0.2), top - 0.15, z], [0.4, 0.4, 0.4], Mat::Glow);
            }
        }
        // Panel aerials on the two upper tiers below the top, facing the
        // way and the player.
        for j in [TIERS - 3, TIERS - 2] {
            let (w, up) = (width(j), base + TIER_H * (j as f32 + 0.5));
            self.block([x - side * (w / 2.0 + 0.2), up, z - 0.4], [0.2, 1.8, 0.8], Mat::Pale);
            self.block([x + 0.3, up, z + w / 2.0 + 0.2], [0.8, 1.8, 0.2], Mat::Pale);
        }
        // The whip and its beacon.
        let peak = base + TIER_H * TIERS as f32;
        self.block([x, peak + WHIP / 2.0, z], [0.2, WHIP, 0.2], Mat::Dark);
        let beacon = if self.drop { 1.0 } else { 0.6 };
        self.block([x, peak + WHIP + beacon / 2.0, z], [beacon, beacon, beacon], Mat::Glow);
        // The hut: snow on its roof, a lit window towards the way, and a
        // cable run to the mast.
        let (hx, hz) = (x - side * HUT[0], z + HUT[1]);
        let low = ground(hx, hz).min(y);
        let floor = ground(hx, hz).max(y);
        self.block([hx, (low - 0.5 + floor + 2.4) / 2.0, hz], [3.6, floor + 2.9 - low, 2.8], Mat::Dark);
        self.block([hx, floor + 2.6, hz], [4.0, 0.4, 3.2], Mat::Pale);
        self.along(hx - side * 1.82, [floor + 1.0, floor + 1.8], [hz - 0.6, hz + 0.4], -side, Mat::Glow);
        self.block([x - side * 0.6, floor + 1.9, (z + hz) / 2.0 + 0.4], [0.3, 0.3, HUT[1] - 2.2], Mat::Rock);
    }
}

#[cfg(test)]
mod tests {
    use super::super::probe::{all, glow, only};
    use super::super::{side_of, Side, FIELD_SKY};
    use super::*;

    fn site() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Relay, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn the_relay_keeps_out_of_the_targets_space() {
        let (piece, side) = site();
        for drop in [false, true] {
            for v in all(&only(drop, |f| f.relay(piece, side))) {
                assert!(v.pos[0] * side > FIELD_X + 2.0, "relay: {:?}", v.pos);
                assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "relay: {:?}", v.pos);
            }
        }
        // One, in Salt Radio only.
        assert_eq!((0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Relay, _)))).count(), 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Relay, _)))));
        }
        // Its footing and its hut keep trees off.
        assert!(super::super::taken(THEME, piece, side * SIDE_X, SIDE_Z));
        assert!(super::super::taken(THEME, piece, side * (SIDE_X - HUT[0]), SIDE_Z + HUT[1]));
    }

    #[test]
    fn the_mast_narrows_as_it_rises_over_the_gates() {
        assert!((1..TIERS).all(|j| width(j) < width(j - 1)));
        assert!(width(TIERS - 1) > 2.0 * LEG + 0.2);
        let (piece, side) = site();
        let f = only(false, |f| f.relay(piece, side));
        let peak = all(&f).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(peak > FIELD_SKY + 4.0, "{peak}");
    }

    #[test]
    fn the_relay_lights_up_in_a_drop() {
        let (piece, side) = site();
        let (plain, lit) = (only(false, |f| f.relay(piece, side)), only(true, |f| f.relay(piece, side)));
        // Always a beacon and two lamps, so the mast reads at night.
        assert!(glow(&plain) > 1.0, "{}", glow(&plain));
        assert!(glow(&lit) > 3.0 * glow(&plain), "{} {}", glow(&plain), glow(&lit));
    }
}
