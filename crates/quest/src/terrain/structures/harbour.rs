//! Second Wind's harbour: a banded lighthouse on the right-hand headland, and
//! a stone jetty out into the inlet with fishing boats moored along it.
//!
//! The jetty crosses the way on a bar line, so the player passes over it on
//! a downbeat. It and the boats stay under [`FIELD_TOP`], like the bridge;
//! the lighthouse stands beyond [`FIELD_X`]. In a drop the lamp grows and
//! throws a beam both ways along the coast, the jetty's edge lights up and
//! every boat shows its lamp.

use super::super::*;
use super::{MID, SIDE_X, SIDE_Z};

/// Second Wind.
pub(super) const THEME: usize = 10;
/// The piece with the jetty: one with neither gate nor bridge.
pub(super) const JETTY: usize = 0;
/// The jetty runs from the left bank to the middle of the water.
const JETTY_FROM: f32 = -16.5;
const JETTY_W: f32 = 2.4;
/// Top of the deck, a bollard's height under the field.
const DECK_TOP: f32 = FIELD_TOP - 0.25;
/// Water stands here: the inlet's columns are a voxel under the floor.
const WATER: f32 = FLOOR - 1.0;
/// A boat's length (across the way, as it lies along the jetty) and beam.
const BOAT_L: f32 = 3.2;
const BOAT_W: f32 = 1.3;
/// Where the lighthouse's tower goes up from, how tall it is, and its bands.
const TOWER_H: f32 = 15.6;
const BANDS: usize = 6;

/// Where the jetty ends: over the middle of the inlet.
fn jetty_to() -> f32 {
    bend(JETTY as f32 * PIECE_M as f32 + MID)
}

/// Whether the jetty, or the water beside it where the boats lie, is at
/// (`x`, `z`) of `piece`.
pub(super) fn taken(theme: usize, piece: usize, x: f32, z: f32) -> bool {
    theme == THEME && piece == JETTY && (JETTY_FROM - 0.5..jetty_to() + 0.5).contains(&x) && (z - MID).abs() < JETTY_W / 2.0 + BOAT_W + 1.0
}

fn ground(x: f32, z: f32) -> (f32, Mat) {
    let (h, m) = column(THEME, &land(THEME), (x + HALF as f32).floor() as i32, JETTY as i32 * PIECE_M + z.floor() as i32);
    (FLOOR + h as f32, m)
}

/// The boats beside the jetty, (`x`, `z`) of each middle: only where all of
/// a hull lies on water.
pub(super) fn boats() -> Vec<[f32; 2]> {
    let off = JETTY_W / 2.0 + 0.3 + BOAT_W / 2.0;
    let to = jetty_to();
    [(to - 2.4, off), (to - 6.4, off), (to - 3.6, -off), (to - 8.4, -off)]
        .into_iter()
        .map(|(x, dz)| [x, MID + dz])
        .filter(|&[x, z]| {
            let mut corners = [-0.5f32, 0.5].iter().flat_map(|a| [-0.5f32, 0.0, 0.5].map(|b| (a * BOAT_W, b * BOAT_L)));
            corners.all(|(dz, dx)| ground(x + dx, z + dz).1 == Mat::Flow)
        })
        .collect()
}

impl Faces {
    /// The jetty and its boats.
    pub(super) fn harbour(&mut self, piece: usize) {
        if piece != JETTY {
            return;
        }
        let (x0, x1) = (JETTY_FROM, jetty_to());
        let z = MID;
        let deck = DECK_TOP - 0.2;
        self.block([(x0 + x1) / 2.0, deck, z], [x1 - x0, 0.4, JETTY_W], Mat::Pale);
        // A kerb on the far edge and piles down to the ground or the water.
        self.block([(x0 + x1) / 2.0, DECK_TOP - 0.1, z - JETTY_W / 2.0 + 0.15], [x1 - x0, 0.2, 0.3], Mat::Rock);
        let piles = ((x1 - x0) / 3.0).floor() as i32;
        for j in 0..=piles {
            let x = x1 - 0.4 - 3.0 * j as f32;
            for s in [-1.0f32, 1.0] {
                let pz = z + s * (JETTY_W / 2.0 - 0.3);
                let foot = ground(x, pz).0.min(WATER) - 0.5;
                let top = deck - 0.2;
                self.block([x, (foot + top) / 2.0, pz], [0.6, top - foot, 0.6], Mat::Dark);
                // A bollard on every other pile, on the near side.
                if s > 0.0 && j % 2 == 0 {
                    self.block([x, DECK_TOP - 0.1, pz], [0.4, 0.2, 0.4], Mat::Dark);
                }
            }
        }
        // A lamp at the end; in a drop a line of light along the near edge.
        self.block([x1 - 0.4, DECK_TOP - 0.1, z - 0.4], [0.5, 0.2, 0.5], Mat::Glow);
        if self.drop {
            self.across([x0, x1], [deck - 0.15, deck + 0.1], z + JETTY_W / 2.0 + 0.02, 1.0, Mat::Glow);
        }
        for (b, [x, bz]) in boats().into_iter().enumerate() {
            self.boat(x, bz, b);
        }
    }

    /// A fishing boat: a dark hull with a light gunwale, a cabin and a lamp
    /// on a short mast, all under the field.
    fn boat(&mut self, x: f32, z: f32, b: usize) {
        let keel = WATER - 0.3;
        self.block([x, keel + 0.4, z], [BOAT_L, 0.8, BOAT_W], Mat::Dark);
        self.block([x + 0.2, keel + 0.25, z], [BOAT_L + 0.4, 0.5, BOAT_W - 0.4], Mat::Dark);
        self.block([x, keel + 0.85, z], [BOAT_L, 0.1, BOAT_W + 0.1], Mat::Pale);
        let cabin = x - 0.5 + 0.3 * (b % 2) as f32;
        self.block([cabin, keel + 1.25, z], [1.0, 0.7, 0.9], Mat::Pale);
        self.block([cabin, keel + 1.65, z], [1.2, 0.1, 1.0], Mat::Rock);
        let mast = cabin + 0.9;
        let top = FIELD_TOP - 0.5;
        self.block([mast, (keel + 0.9 + top) / 2.0, z], [0.12, top - keel - 0.9, 0.12], Mat::Dark);
        let lit = self.drop || b % 2 == 0;
        self.block([mast, top + 0.15, z], [0.3, 0.3, 0.3], if lit { Mat::Glow } else { Mat::Pale });
    }

    /// The lighthouse on its headland, with the keeper's cottage.
    pub(super) fn lighthouse(&mut self, piece: usize, side: f32) {
        let (x, z) = (side * SIDE_X, SIDE_Z);
        let y = FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        // The rock it stands on.
        self.block([x, y - 0.5, z], [6.4, 3.0, 6.0], Mat::Rock);
        self.block([x + side * 0.8, y + 1.2, z - 0.4], [4.6, 1.4, 4.4], Mat::Rock);
        let base = y + 1.9;
        // Tapering, in light and dark bands.
        let h = TOWER_H / BANDS as f32;
        for j in 0..BANDS {
            let w = 3.6 - 0.18 * j as f32;
            let m = if j % 2 == 0 { Mat::Pale } else { Mat::Rock };
            self.block([x, base + h * (j as f32 + 0.5), z], [w, h, w], m);
        }
        // A window on the side facing the player, every other band.
        for j in (1..BANDS).step_by(2) {
            let up = base + h * j as f32 + 0.6;
            let face = z + (3.6 - 0.18 * j as f32) / 2.0 + 0.02;
            self.across([x - 0.25, x + 0.25], [up, up + 0.8], face, 1.0, Mat::Glow);
        }
        let top = base + TOWER_H;
        // The gallery, the lamp room in its frame, the cap.
        self.block([x, top + 0.2, z], [3.6, 0.4, 3.6], Mat::Dark);
        let lamp = if self.drop { 2.2 } else { 1.5 };
        self.block([x, top + 0.4 + lamp / 2.0, z], [lamp, lamp, lamp], Mat::Glow);
        for (dx, dz) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            self.block([x + dx * 0.9, top + 1.4, z + dz * 0.9], [0.2, 2.0, 0.2], Mat::Dark);
        }
        self.block([x, top + 2.6, z], [2.4, 0.5, 2.4], Mat::Dark);
        self.block([x, top + 3.1, z], [0.8, 0.6, 0.8], Mat::Dark);
        if self.drop {
            // The beam, both ways along the coast and thinning as it goes.
            let at = top + 0.4 + lamp / 2.0;
            for dir in [-1.0f32, 1.0] {
                let reach = if dir > 0.0 { PIECE_M as f32 - 0.5 - z } else { z - 0.5 };
                self.block([x, at, z + dir * (1.1 + reach * 0.25)], [0.8, 0.8, reach * 0.5 - 1.0], Mat::Glow);
                self.block([x, at, z + dir * (reach * 0.75 + 0.2)], [0.4, 0.4, reach * 0.5 - 0.4], Mat::Glow);
            }
        }
        // The keeper's cottage, a lit window towards the way.
        let (cx, cz) = (x - side * 2.6, z + 4.0);
        let cy = FLOOR + column(THEME, &land(THEME), (cx + HALF as f32) as i32, piece as i32 * PIECE_M + cz as i32).0 as f32;
        let floor = cy.max(y);
        self.block([cx, (cy.min(y) - 0.5 + floor + 2.4) / 2.0, cz], [2.6, floor + 2.4 - cy.min(y) + 0.5, 2.4], Mat::Pale);
        self.block([cx, floor + 2.7, cz], [3.0, 0.6, 2.8], Mat::Dark);
        self.along(cx - side * 1.32, [floor + 0.9, floor + 1.7], [cz - 0.4, cz + 0.4], -side, Mat::Glow);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{side_of, Side};

    fn faces(piece: usize, drop: bool) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        f.structures(THEME, piece);
        f
    }

    fn only(drop: bool, build: impl Fn(&mut Faces)) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        build(&mut f);
        f
    }

    fn all(f: &Faces) -> impl Iterator<Item = &crate::mesh::Vertex> {
        f.front.iter().chain(&f.back)
    }

    /// Square metres of lit faces.
    fn glow(f: &Faces) -> f32 {
        let v: Vec<_> = all(f).collect();
        v.chunks(3)
            .filter(|t| (t[0].nrm.iter().map(|c| c * c).sum::<f32>().sqrt() - 1.0 - Mat::Glow as u8 as f32).abs() < 0.01)
            .map(|t| {
                let [a, b] = [1, 2].map(|i| [0, 1, 2].map(|k| t[i].pos[k] - t[0].pos[k]));
                let c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
                0.5 * c.iter().map(|x| x * x).sum::<f32>().sqrt()
            })
            .sum()
    }

    #[test]
    fn the_harbour_keeps_out_of_the_targets_space() {
        for drop in [false, true] {
            for v in all(&only(drop, |f| f.harbour(JETTY))) {
                assert!(v.pos[1] <= FIELD_TOP + 1e-4, "jetty: {:?}", v.pos);
                assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "jetty: {:?}", v.pos);
            }
            for piece in 0..PIECES {
                let Some((Side::Lighthouse, side)) = side_of(THEME, piece) else { continue };
                for v in all(&only(drop, |f| f.lighthouse(piece, side))) {
                    assert!(v.pos[0] * side > FIELD_X + 2.0, "lighthouse: {:?}", v.pos);
                    assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "lighthouse: {:?}", v.pos);
                }
            }
        }
        // Nowhere else, and only one of each.
        assert!(only(false, |f| f.harbour(JETTY + 1)).front.is_empty());
        let lights = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Lighthouse, _)))).count();
        assert_eq!(lights, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Lighthouse, _)))));
            assert!(!taken(theme, JETTY, -8.0, MID));
        }
    }

    #[test]
    fn the_jetty_reaches_the_water_and_its_boats_float() {
        let to = jetty_to();
        assert!(to.abs() < FIELD_X - 4.0);
        // It starts on the bank and ends over water.
        assert_ne!(ground(JETTY_FROM, MID).1, Mat::Flow);
        assert_eq!(ground(to - 0.5, MID).1, Mat::Flow);
        // Under the deck the ground is lower all the way.
        let mut x = JETTY_FROM;
        while x < to {
            for dz in [-1.0, 0.0, 1.0] {
                assert!(ground(x, MID + dz).0 < DECK_TOP - 0.4, "x {x}: {:?}", ground(x, MID + dz));
            }
            x += 0.5;
        }
        let b = boats();
        assert!(b.len() >= 2 && b.iter().any(|p| p[1] > MID) && b.iter().any(|p| p[1] < MID), "{b:?}");
        for [x, z] in b {
            assert!(taken(THEME, JETTY, x, z) && x - BOAT_L / 2.0 > JETTY_FROM && x + BOAT_L / 2.0 < to + 2.0);
        }
        // Nothing else grows on the jetty.
        for k in 0..count(THEME).0 + count(THEME).1 {
            if let Some(([x, _, z], _)) = spot(THEME, JETTY, k) {
                assert!(!taken(THEME, JETTY, x, z));
            }
        }
    }

    #[test]
    fn the_jetty_is_passed_on_a_downbeat() {
        let bar = 4.0 * RIDE_M_PER_BEAT as f32;
        // Mid piece is a bar line, as the gate's and the bridge's are.
        assert!(MID.rem_euclid(bar) < 1e-4);
        assert_ne!(JETTY, super::super::GATE);
        assert_ne!(JETTY, super::super::BRIDGE);
    }

    #[test]
    fn the_lighthouse_rises_over_the_coast_and_shines_in_a_drop() {
        let (piece, side) = (0..PIECES).find_map(|p| match side_of(THEME, p) {
            Some((Side::Lighthouse, s)) => Some((p, s)),
            _ => None,
        }).unwrap();
        let (plain, lit) = (only(false, |f| f.lighthouse(piece, side)), only(true, |f| f.lighthouse(piece, side)));
        let peak = all(&plain).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(peak > super::super::FIELD_SKY, "{peak}");
        assert!(glow(&plain) > 4.0 && glow(&lit) > 3.0 * glow(&plain), "{} {}", glow(&plain), glow(&lit));
        // Its rock and its cottage keep trees off.
        assert!(super::super::taken(THEME, piece, side * SIDE_X, SIDE_Z));
        assert!(super::super::taken(THEME, piece, side * (SIDE_X - 2.6), SIDE_Z + 4.0));
        // The boats show more light in a drop as well.
        assert!(glow(&faces(JETTY, true)) > glow(&faces(JETTY, false)));
    }
}
