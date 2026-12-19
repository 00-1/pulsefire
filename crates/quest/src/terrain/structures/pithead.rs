//! Parallax Engine's pithead: a steel headframe on the left bank where the
//! ruined temple stood, with a raking back leg, two winding wheels, a low one
//! near the way and a high one further out, and behind it a brick engine house
//! with tall windows and a chimney, the ropes running down to its drums.
//! The two cages are the song's signature (`GAME_DESIGN` §5, "a low run one
//! way, a high run the other"): at rest the low wheel's cage stands at the
//! landing and the high wheel's near the top; in a drop they have passed each
//! other, the low one up and the high one down, the wheels and cages light,
//! and every window of the engine house burns.
//!
//! All of it stands beyond [`FIELD_X`].

use super::super::*;
use super::SIDE_Z;

/// Parallax Engine.
const THEME: usize = super::signal::THEME;
/// The headframe: its middle across the way, half its width (across and
/// along), its height over the ground and its storeys.
const FRAME_OUT: f32 = 23.9;
const FRAME_HALF: f32 = 1.9;
const FRAME_H: f32 = 19.0;
const STOREYS: usize = 4;
/// The wheels: radius, and for the low and the high one how far out their
/// middles are and how far over the head of the frame.
const R: f32 = 1.5;
const WHEELS: [[f32; 2]; 2] = [[24.3, -1.0], [26.5, 2.2]];
/// Ring segments of a wheel.
const RING: usize = 16;
/// The cages' height over the ground at the landing, and under the frame's
/// head at the top.
const LANDING: f32 = 2.4;
const UP_TOP: f32 = 4.0;
const CAGE: [f32; 3] = [1.0, 1.6, 0.9];
/// The engine house: its middle across the way, its size across, up (to the
/// eaves) and along.
const HOUSE_OUT: f32 = 30.5;
const HOUSE: [f32; 3] = [4.4, 6.0, 6.4];
/// The chimney: how far out, where along the piece, and its height.
const STACK_OUT: f32 = 31.0;
const STACK_Z: f32 = SIDE_Z - 4.2;
const STACK_H: f32 = 16.0;
/// Steps of a rope from a wheel to the engine house.
const ROPE_STEPS: usize = 9;

/// Whether the pithead stands at (`x`, `z`) of a piece seen from `side`.
pub(super) fn taken(x: f32, z: f32, side: f32) -> bool {
    x * side > FRAME_OUT - FRAME_HALF - 0.8 && (STACK_Z - 1.2..SIDE_Z + HOUSE[2] / 2.0 + 0.6).contains(&z)
}

/// How far out the cage of wheel `k` (0 low, 1 high) hangs: under the edge of
/// its wheel nearer the way.
fn cage_out(k: usize) -> f32 {
    WHEELS[k][0] - R
}

/// Whether the cage of wheel `k` is up at the head: the high one at rest,
/// the low one in a drop.
fn up(k: usize, drop: bool) -> bool {
    (k == 1) != drop
}

/// The ring of a wheel: the middles of its segments, as (across, up) from
/// the wheel's middle.
fn ring() -> impl Iterator<Item = [f32; 2]> {
    (0..RING).map(|i| {
        let a = std::f32::consts::TAU * (i as f32 + 0.5) / RING as f32;
        [R * a.cos(), R * a.sin()]
    })
}

impl Faces {
    /// The headframe, its wheels and cages, the engine house and the chimney.
    pub(super) fn pithead(&mut self, piece: usize, side: f32) {
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let s = side;
        let z = SIDE_Z;
        let drop = self.drop;
        let fx = s * FRAME_OUT;
        let low = [-1.0f32, 1.0].iter().flat_map(|a| [-1.0f32, 1.0].map(|b| ground(fx + a * FRAME_HALF, z + b * FRAME_HALF))).fold(f32::MAX, f32::min);
        let y = ground(fx, z);
        let top = y + FRAME_H;
        // A concrete collar round the shaft, sunk into the plates.
        self.block([fx, (low - 1.0 + y + 0.5) / 2.0, z], [2.0 * FRAME_HALF + 1.2, y + 1.5 - low, 2.0 * FRAME_HALF + 1.2], Mat::Rock);
        // Four legs, a band at the head of each storey, a brace across the
        // face the player sees every other one.
        let h = (top - y) / STOREYS as f32;
        for j in 0..STOREYS {
            let (lo, hi) = (y + 0.5 + h * j as f32, y + h * (j + 1) as f32);
            for (a, b) in [(-1.0f32, -1.0f32), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                self.block([fx + a * FRAME_HALF, (lo + hi) / 2.0, z + b * FRAME_HALF], [0.3, hi - lo + 0.1, 0.3], Mat::Dark);
            }
            self.block([fx, hi, z + FRAME_HALF], [2.0 * FRAME_HALF, 0.2, 0.16], Mat::Dark);
            self.block([fx, hi, z - FRAME_HALF], [2.0 * FRAME_HALF, 0.2, 0.16], Mat::Dark);
            self.block([fx - s * FRAME_HALF, hi, z], [0.16, 0.2, 2.0 * FRAME_HALF], Mat::Pale);
            if j % 2 == 1 {
                self.across([fx - 0.08, fx + 0.08], [lo, hi], z + FRAME_HALF + 0.1, 1.0, Mat::Dark);
            }
        }
        // The head: a deck, a pale rail along the way, a lamp on the corner.
        self.block([fx, top + 0.2, z], [2.0 * FRAME_HALF + 0.6, 0.4, 2.0 * FRAME_HALF + 0.6], Mat::Dark);
        self.along(fx - s * (FRAME_HALF + 0.31), [top + 0.6, top + 0.8], [z - FRAME_HALF, z + FRAME_HALF], -s, Mat::Pale);
        let lamp = if drop { 0.7 } else { 0.4 };
        self.block([fx - s * FRAME_HALF, top + 0.6 + lamp / 2.0, z + FRAME_HALF - 0.5], [lamp; 3], Mat::Glow);
        // The back leg, raking out from the head to the engine house.
        let (from, to) = (FRAME_OUT + FRAME_HALF, HOUSE_OUT - HOUSE[0] / 2.0);
        let foot = ground(s * to, z) + 1.0;
        for b in [-1.0f32, 1.0] {
            for i in 0..6 {
                let t = (i as f32 + 0.5) / 6.0;
                let (x, up) = (from + t * (to - from), top + t * (foot - top));
                self.block([s * x, up, z + b * FRAME_HALF], [0.4, (top - foot) / 6.0 + 0.1, 0.3], Mat::Dark);
            }
        }
        // The wheels face the player in front of the frame: a ring, two
        // spokes and a hub, the high one on a post. Only the player sees them
        // face on, so each piece is one face.
        let face = z + FRAME_HALF + 0.3;
        let wheel = if drop { Mat::Glow } else { Mat::Pale };
        for (k, [out, over]) in WHEELS.into_iter().enumerate() {
            let (wx, wy) = (s * out, top + over);
            if k == 1 {
                self.block([wx, (top + wy) / 2.0 + 0.2, face - 0.3], [0.3, wy - top, 0.3], Mat::Dark);
            }
            for [a, b] in ring() {
                self.across([wx + a - 0.3, wx + a + 0.3], [wy + b - 0.3, wy + b + 0.3], face, 1.0, wheel);
            }
            self.across([wx - R, wx + R], [wy - 0.08, wy + 0.08], face - 0.02, 1.0, Mat::Dark);
            self.across([wx - 0.08, wx + 0.08], [wy - R, wy + R], face - 0.02, 1.0, Mat::Dark);
            self.across([wx - 0.25, wx + 0.25], [wy - 0.25, wy + 0.25], face + 0.02, 1.0, Mat::Glow);
            // The rope down the shaft to its cage.
            let cx = s * cage_out(k);
            let cy = if up(k, drop) { top - UP_TOP } else { y + LANDING };
            self.across([cx - 0.06, cx + 0.06], [cy + CAGE[1] / 2.0, wy], face - 0.05, 1.0, Mat::Dark);
            self.block([cx, cy, face - 0.1 - CAGE[2] / 2.0], CAGE, Mat::Dark);
            let pane = if drop { Mat::Glow } else { Mat::Deep };
            self.across([cx - 0.3, cx + 0.3], [cy - 0.4, cy + 0.5], face - 0.08, 1.0, pane);
            // The rope out over the house to its drum, in steps.
            let (rx, ry) = (out + R, wy);
            let (dx, dy) = (HOUSE_OUT - HOUSE[0] / 2.0 - 0.2, ground(s * HOUSE_OUT, z) + HOUSE[1] - 1.2 - 1.2 * k as f32);
            for i in 0..ROPE_STEPS {
                let t = (i as f32 + 0.5) / ROPE_STEPS as f32;
                let (x, up) = (rx + t * (dx - rx), ry + t * (dy - ry));
                self.across([s * x - 0.1, s * x + 0.1], [up - 0.1, up + 0.1], face - 0.05, 1.0, Mat::Dark);
            }
        }
        // The engine house: brick on a footing, a pale cornice, a roof in two
        // steps, tall windows over the way and towards the player.
        let hx = s * HOUSE_OUT;
        let (hw, hd) = (HOUSE[0] / 2.0, HOUSE[2] / 2.0);
        let hfoot = [-1.0f32, 1.0].iter().flat_map(|a| [-1.0f32, 1.0].map(|b| ground(hx + a * hw, z + b * hd))).fold(f32::MAX, f32::min);
        let hy = ground(hx, z);
        let eaves = hy + HOUSE[1];
        self.block([hx, (hfoot - 1.0 + hy + 0.4) / 2.0, z], [HOUSE[0] + 0.4, hy + 1.4 - hfoot, HOUSE[2] + 0.4], Mat::Rock);
        self.block([hx, (hy + 0.4 + eaves) / 2.0, z], [HOUSE[0], eaves - hy - 0.4, HOUSE[2]], Mat::Deep);
        self.block([hx, eaves + 0.2, z], [HOUSE[0] + 0.4, 0.4, HOUSE[2] + 0.4], Mat::Pale);
        self.block([hx, eaves + 0.8, z], [HOUSE[0] - 0.6, 0.8, HOUSE[2]], Mat::Dark);
        self.block([hx, eaves + 1.5, z], [HOUSE[0] - 2.2, 0.6, HOUSE[2]], Mat::Dark);
        for (c, at) in [-1.6f32, 0.0, 1.6].into_iter().enumerate() {
            let m = if drop || c == 1 { Mat::Glow } else { Mat::Pale };
            self.along(hx - s * (hw + 0.02), [hy + 1.6, eaves - 0.9], [z + at - 0.4, z + at + 0.4], -s, m);
        }
        for (c, at) in [-1.0f32, 1.0].into_iter().enumerate() {
            let m = if drop || c == 0 { Mat::Glow } else { Mat::Pale };
            self.across([hx + at - 0.4, hx + at + 0.4], [hy + 1.6, eaves - 0.9], z + hd + 0.02, 1.0, m);
        }
        // The chimney behind it, narrowing, a pale band under the lip.
        let sx = s * STACK_OUT;
        let sy = ground(sx, STACK_Z);
        for (j, w) in [1.6f32, 1.3, 1.1].into_iter().enumerate() {
            let (lo, hi) = (sy - 1.0 + (STACK_H + 1.0) * j as f32 / 3.0, sy + STACK_H * (j + 1) as f32 / 3.0);
            self.block([sx, (lo + hi) / 2.0, STACK_Z], [w, hi - lo, w], Mat::Dark);
        }
        self.block([sx, sy + STACK_H - 0.6, STACK_Z], [1.4, 0.4, 1.4], Mat::Pale);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{side_of, Side, FIELD_SKY};
    use crate::terrain::{count as count_of, spot};

    fn only(drop: bool, piece: usize, side: f32) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        f.pithead(piece, side);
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

    fn pithead() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Pithead, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    fn at(piece: usize, x: f32, z: f32) -> f32 {
        FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32
    }

    #[test]
    fn one_pithead_in_parallax_engine_only_not_beside_the_signal_box() {
        let n = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Pithead, _)))).count();
        assert_eq!(n, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Pithead, _)))));
        }
        let (piece, _) = pithead();
        assert!(!matches!(side_of(THEME, piece), Some((Side::Signal, _))));
    }

    #[test]
    fn the_pithead_stays_beyond_the_field_in_its_piece_and_keeps_props_off() {
        let (piece, side) = pithead();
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
        assert!(super::super::taken(THEME, piece, side * FRAME_OUT, SIDE_Z));
        assert!(super::super::taken(THEME, piece, side * HOUSE_OUT, SIDE_Z));
        assert!(!super::super::taken(THEME, piece, -side * FRAME_OUT, SIDE_Z));
        assert!(!super::super::taken(THEME, piece, side * FRAME_OUT, SIDE_Z + 8.0));
        // Nothing the land places stands in it.
        for k in 0..count_of(THEME).0 + count_of(THEME).1 {
            if let Some(([x, _, z], _)) = spot(THEME, piece, k) {
                assert!(!taken(x, z, side), "prop at {x}, {z}");
            }
        }
    }

    #[test]
    fn the_frame_stands_on_the_plates_and_its_head_over_the_gates() {
        let (piece, side) = pithead();
        let f = only(false, piece, side);
        let (fx, z) = (side * FRAME_OUT, SIDE_Z);
        let low = all(&f).map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        for (a, b) in [(-1.0f32, -1.0f32), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            assert!(low < at(piece, fx + a * FRAME_HALF, z + b * FRAME_HALF), "{low}");
        }
        let top = at(piece, fx, z) + FRAME_H;
        assert!(top > FIELD_SKY, "{top}");
        let peak = all(&f).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(peak > FIELD_SKY + 4.0, "{peak}");
        // The chimney rises over the engine house, and the house stands
        // clear of the frame.
        assert!(STACK_H > HOUSE[1] + 4.0);
        assert!(HOUSE_OUT - HOUSE[0] / 2.0 > FRAME_OUT + FRAME_HALF + 1.0);
        // The wheels neither touch each other nor the frame's head deck, and
        // the high one is higher and further out.
        let [[lo_x, lo_y], [hi_x, hi_y]] = WHEELS;
        assert!(((hi_x - lo_x).powi(2) + (hi_y - lo_y).powi(2)).sqrt() > 2.0 * R + 0.5);
        assert!(hi_y > lo_y && hi_x > lo_x);
        assert!(hi_y - R > 0.4);
        // Each cage hangs inside the frame, clear of the other's rope.
        for k in 0..2 {
            assert!((cage_out(k) - FRAME_OUT).abs() + CAGE[0] / 2.0 < FRAME_HALF, "cage {k}");
        }
        assert!((cage_out(1) - cage_out(0)).abs() > CAGE[0] + 0.2);
        assert!(LANDING - CAGE[1] / 2.0 > 1.0 && UP_TOP - CAGE[1] / 2.0 > -lo_y + R);
    }

    #[test]
    fn the_cages_pass_each_other_in_a_drop() {
        // The low run goes one way, the high run the other.
        assert!(!up(0, false) && up(1, false));
        assert!(up(0, true) && !up(1, true));
        let (piece, side) = pithead();
        let height = |drop: bool, k: usize| {
            let f = only(drop, piece, side);
            let x = side * cage_out(k);
            all(&f)
                .filter(|v| (v.pos[0] - x).abs() < CAGE[0] / 2.0 + 1e-3 && is(v, Mat::Dark) && v.nrm[2] < 0.0)
                .map(|v| v.pos[1])
                .fold(f32::MAX, f32::min)
        };
        assert!(height(false, 1) > height(false, 0) + 8.0);
        assert!(height(true, 0) > height(true, 1) + 8.0);
        // A drop lights the wheels, cages and every window: more light, and
        // no pale pane or ring left.
        let (plain, lit) = (only(false, piece, side), only(true, piece, side));
        assert!(count(&lit, Mat::Glow) > count(&plain, Mat::Glow) + 6 * 2 * RING);
        assert!(count(&plain, Mat::Glow) > 0);
        assert!(count(&lit, Mat::Deep) < count(&plain, Mat::Deep));
        let pale_faces = |f: &Faces| all(f).filter(|v| is(v, Mat::Pale) && v.nrm[2] > 0.0 && v.pos[2] > SIDE_Z + FRAME_HALF && v.pos[1] > at(piece, side * FRAME_OUT, SIDE_Z) + FRAME_H - 1.0 - R - 0.3).count();
        assert!(pale_faces(&plain) >= 6 * 2 * RING);
        assert_eq!(pale_faces(&lit), 0);
    }

    #[test]
    fn the_wheels_face_the_player_and_ring_their_hubs() {
        let pts: Vec<_> = ring().collect();
        assert_eq!(pts.len(), RING);
        for p in &pts {
            assert!((p[0].hypot(p[1]) - R).abs() < 1e-4);
        }
        // Next segments overlap a little, so the ring reads whole.
        for w in pts.windows(2) {
            assert!((w[0][0] - w[1][0]).abs() < 0.6 && (w[0][1] - w[1][1]).abs() < 0.6);
        }
        let (piece, side) = pithead();
        let f = only(true, piece, side);
        let top = at(piece, side * FRAME_OUT, SIDE_Z) + FRAME_H;
        let rings: Vec<_> = all(&f).filter(|v| is(v, Mat::Glow) && v.pos[1] > top - 1.0 - R - 0.3 && v.pos[2] > SIDE_Z + FRAME_HALF).collect();
        assert!(rings.len() >= 6 * 2 * RING);
        assert!(rings.iter().all(|v| v.nrm[2] > 0.0));
    }
}
