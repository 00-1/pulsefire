//! Moth Parade's bandstand: on the right bank, where the ruined keep stood,
//! across the way from the great lamp, an iron bandstand for the song's
//! stroll. A stone plinth with a pale step, eight slender pale columns with a
//! low rail between them, and a stepped roof with a valance under its eaves
//! and a lantern on top. At rest the lantern and two eave lamps burn and the
//! valance is pale; in a drop the band has struck up: every eave lamp burns,
//! the valance is lit, and the lantern grows.
//!
//! Each round part is a voxel disc of slabs along the way, each ring a run of
//! short blocks round the columns. All of it stands beyond [`FIELD_X`].

use super::super::*;
use super::SIDE_Z;

/// Moth Parade.
const THEME: usize = super::lamp::THEME;
/// The bandstand's middle across the way and along the piece.
const OUT: f32 = 26.0;
const ALONG: f32 = SIDE_Z + 2.0;
/// The plinth: radius and height over the ground, and its step.
const PLINTH: [f32; 2] = [3.9, 1.3];
const STEP: f32 = 4.3;
/// The columns: radius they stand on, how many, and their height over the
/// plinth.
const RADIUS: f32 = 3.3;
const COLUMNS: usize = 8;
const COLUMN_H: f32 = 4.4;
/// Blocks in a ring, and the rail's height over the plinth.
const RING: usize = 16;
const RAIL: f32 = 1.0;
/// The roof: radius and height of each step, from the eaves up.
const ROOF: [[f32; 2]; 4] = [[4.6, 0.5], [3.7, 0.6], [2.6, 0.6], [1.4, 0.6]];
/// Slabs in a disc.
const SLABS: usize = 5;
/// The columns whose lamps burn at rest.
const WARM: [usize; 2] = [2, 5];
/// The lantern's size on top, at rest and in a drop.
const LANTERN: [f32; 2] = [0.7, 1.0];
/// How far from the middle the bandstand keeps trees off.
const REACH: f32 = 5.2;

/// Whether the bandstand stands at (`x`, `z`) of a piece seen from `side`.
pub(super) fn taken(x: f32, z: f32, side: f32) -> bool {
    (x * side - OUT).abs() < REACH && (z - ALONG).abs() < REACH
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

/// Where column `k` stands, as (across, along) from the middle.
fn column_at(k: usize) -> [f32; 2] {
    let a = std::f32::consts::TAU * (k as f32 + 0.5) / COLUMNS as f32;
    [RADIUS * a.cos(), RADIUS * a.sin()]
}

/// The blocks of a ring through the columns: middle (across, along) and
/// size (across, along).
fn ring() -> impl Iterator<Item = ([f32; 2], [f32; 2])> {
    let chord = 2.0 * RADIUS * (std::f32::consts::PI / RING as f32).sin();
    (0..RING).map(move |i| {
        let (s, c) = (std::f32::consts::TAU * (i as f32 + 0.5) / RING as f32).sin_cos();
        ([RADIUS * c, RADIUS * s], [(chord * s).abs() + 0.15, (chord * c).abs() + 0.15])
    })
}

/// Whether column `k`'s lamp burns.
fn lamp_lit(k: usize, drop: bool) -> bool {
    drop || WARM.contains(&k)
}

impl Faces {
    /// The bandstand.
    pub(super) fn bandstand(&mut self, piece: usize, side: f32) {
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let (x, z) = (side * OUT, ALONG);
        let drop = self.drop;
        let y = ground(x, z);
        // Down to the lowest ground under the step, so it never floats.
        let foot = disc(STEP).flat_map(|[b, w, _]| [ground(x - w / 2.0, z + b), ground(x + w / 2.0, z + b)]).fold(y, f32::min) - 1.0;
        for [b, w, d] in disc(STEP) {
            self.block([x, (foot + y + 0.4) / 2.0, z + b], [w, y + 0.4 - foot, d], Mat::Pale);
        }
        let floor = y + PLINTH[1];
        for [b, w, d] in disc(PLINTH[0]) {
            self.block([x, (y + floor) / 2.0, z + b], [w, PLINTH[1], d], Mat::Rock);
        }
        // Columns, the rail between them, and a lamp at each column's head.
        let eaves = floor + COLUMN_H;
        let lamp = if drop { 0.5 } else { 0.4 };
        for (k, [a, b]) in (0..COLUMNS).map(column_at).enumerate() {
            self.block([x + a, floor + COLUMN_H / 2.0, z + b], [0.3, COLUMN_H, 0.3], Mat::Pale);
            let m = if lamp_lit(k, drop) { Mat::Glow } else { Mat::Dark };
            let [la, lb] = [a, b].map(|c| c * (RADIUS + 0.45) / RADIUS);
            self.block([x + la, eaves - 0.5, z + lb], [lamp; 3], m);
        }
        let valance = if drop { Mat::Glow } else { Mat::Pale };
        for ([a, b], [w, d]) in ring() {
            self.block([x + a, floor + RAIL, z + b], [w, 0.2, d], Mat::Dark);
            self.block([x + a, eaves - 0.25, z + b], [w, 0.5, d], valance);
        }
        // The roof in steps, and the lantern on it.
        let mut up = eaves;
        for [r, h] in ROOF {
            for [b, w, d] in disc(r) {
                self.block([x, up + h / 2.0, z + b], [w, h, d], Mat::Dark);
            }
            up += h;
        }
        let s = LANTERN[usize::from(drop)];
        self.block([x, up + 0.2, z], [0.3, 0.4, 0.3], Mat::Dark);
        self.block([x, up + 0.4 + s / 2.0, z], [s; 3], Mat::Glow);
        self.block([x, up + 0.5 + s, z], [0.2, 0.2, 0.2], Mat::Dark);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{side_of, Side, FIELD_SKY};

    fn only(drop: bool, piece: usize, side: f32) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        f.bandstand(piece, side);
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

    fn bandstand() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Bandstand, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    fn at(piece: usize, x: f32, z: f32) -> f32 {
        FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32
    }

    #[test]
    fn one_bandstand_in_moth_parade_only_across_from_the_lamp() {
        let n = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Bandstand, _)))).count();
        assert_eq!(n, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Bandstand, _)))));
        }
        let lamp = (0..PIECES).find_map(|p| match side_of(THEME, p) {
            Some((Side::Lamp, s)) => Some(s),
            _ => None,
        });
        assert_eq!(lamp, Some(-bandstand().1));
    }

    #[test]
    fn the_bandstand_stays_beyond_the_field_in_its_piece_and_keeps_trees_off() {
        let (piece, side) = bandstand();
        for drop in [false, true] {
            let f = only(drop, piece, side);
            assert!(!f.front.is_empty());
            for v in all(&f) {
                assert!(v.pos[0] * side > FIELD_X + 3.0, "{:?}", v.pos);
                assert!(v.pos[0].abs() < HALF as f32, "{:?}", v.pos);
                assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "{:?}", v.pos);
                assert!(taken(v.pos[0], v.pos[2], side), "{:?}", v.pos);
            }
        }
        assert!(super::super::taken(THEME, piece, side * OUT, ALONG));
        assert!(!super::super::taken(THEME, piece, side * OUT, ALONG + REACH + 1.0));
        assert!(!taken(-side * OUT, ALONG, side));
    }

    #[test]
    fn it_stands_in_the_ground_and_the_parts_fit() {
        let (piece, side) = bandstand();
        let (x, z) = (side * OUT, ALONG);
        let f = only(false, piece, side);
        let low = all(&f).map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        for [b, w, _] in disc(STEP) {
            assert!(low < at(piece, x - w / 2.0, z + b) && low < at(piece, x + w / 2.0, z + b), "{low}");
        }
        // The columns stand on the plinth, inside its edge, and the eaves
        // overhang the lamps; the step is wider than the plinth.
        assert!(STEP > PLINTH[0] && RADIUS + 0.15 < PLINTH[0]);
        assert!(ROOF[0][0] > RADIUS + 0.45 + 0.5);
        assert!(ROOF.windows(2).all(|w| w[1][0] < w[0][0]));
        // The rail is low enough to see the band over it.
        assert!(RAIL < COLUMN_H / 3.0);
        // The lantern tops the wood's trees but stays well under the lamp.
        let peak = all(&f).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(peak > at(piece, x, z) + 8.0 && peak < FIELD_SKY, "{peak}");
    }

    #[test]
    fn the_band_strikes_up_in_a_drop() {
        let (piece, side) = bandstand();
        let (plain, lit) = (only(false, piece, side), only(true, piece, side));
        assert_eq!((0..COLUMNS).filter(|&k| lamp_lit(k, false)).count(), WARM.len());
        assert!((0..COLUMNS).all(|k| lamp_lit(k, true)));
        assert!(LANTERN[1] > LANTERN[0]);
        assert!(count(&plain, Mat::Glow) > 0);
        assert!(count(&lit, Mat::Glow) > count(&plain, Mat::Glow) + RING * 12);
        // Pale is only the columns and the step in a drop: the valance burns.
        assert!(count(&plain, Mat::Pale) > count(&lit, Mat::Pale) + RING * 12);
        // Lamps face the way and the player.
        let eaves = at(piece, side * OUT, ALONG) + PLINTH[1] + 2.0;
        let lamps: Vec<_> = all(&lit).filter(|v| is(v, Mat::Glow) && v.pos[1] > eaves).collect();
        assert!(lamps.iter().any(|v| v.nrm[0] * side < 0.0) && lamps.iter().any(|v| v.nrm[2] > 0.0));
    }

    #[test]
    fn the_rings_close_and_the_columns_stand_on_them() {
        let g: Vec<_> = ring().collect();
        for (k, ([a, b], [w, d])) in g.iter().enumerate() {
            let ([a2, b2], [w2, d2]) = g[(k + 1) % RING];
            assert!((a2 - a).abs() <= (w + w2) / 2.0 + 1e-3 && (b2 - b).abs() <= (d + d2) / 2.0 + 1e-3, "{k}");
        }
        for k in 0..COLUMNS {
            let [a, b] = column_at(k);
            assert!((a.hypot(b) - RADIUS).abs() < 1e-4);
        }
        let s: Vec<_> = disc(PLINTH[0]).collect();
        assert_eq!(s.len(), SLABS);
        assert!(s.iter().all(|[b, w, _]| (w / 2.0).hypot(*b) <= PLINTH[0] + 1e-4));
    }
}
