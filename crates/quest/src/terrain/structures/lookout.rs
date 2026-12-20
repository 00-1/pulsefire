//! Second Wind's lookout: on the left-hand down where the shared viaduct
//! stood, a whitewashed watch hut on a chalk plinth with a glazed lookout
//! room under a dark roof, and beside it, nearer the way and the player, a
//! mast with a yard of signal flags and a windsock at its head. The wind is
//! the song's signature (`GAME_DESIGN` §5, "two runways climb and open"): at
//! rest the sock droops down the mast and the flags hang limp on their
//! halyards; in a drop the second wind gets up, the sock streams out
//! straight, lit, the flags fly out full, and every pane of the lookout and
//! a lamp at the masthead light up.
//!
//! The wind blows away from the way, so what it lifts only moves further
//! from the field. All of it stands beyond [`FIELD_X`].

use super::super::*;
use super::SIDE_Z;

/// Second Wind.
const THEME: usize = super::harbour::THEME;
/// The hut's middle across the way, and its size: across, up, along.
const OUT: f32 = 27.0;
const HUT: [f32; 3] = [4.2, 3.0, 4.6];
/// The lookout room on the hut: across, up, along, and its panes towards
/// the way.
const ROOM: [f32; 3] = [3.6, 1.6, 4.0];
const PANES: usize = 3;
/// The pane lit at rest.
const WARM: usize = 1;
/// The mast: across the way, along the piece, and its height over the ground.
const MAST_X: f32 = 22.0;
const MAST_Z: f32 = SIDE_Z + 4.0;
const MAST_H: f32 = 20.0;
/// The yard: how far below the masthead, and how far it reaches each way.
const YARD_DOWN: f32 = 4.0;
const YARD: f32 = 2.4;
/// Flags on each halyard, and a flag's size flying (out, up) and hanging.
const FLAGS: usize = 3;
const FLAG: [f32; 2] = [1.4, 0.9];
const LIMP: [f32; 2] = [0.35, 1.0];
/// The windsock: its rings from the mast out, and the first one's width.
const RINGS: usize = 5;
const RING: f32 = 0.7;
const MOUTH: f32 = 0.9;

/// Whether the lookout stands at (`x`, `z`) of a piece seen from `side`: the
/// hut and its plinth, and the mast with all its wind can lift.
pub(super) fn taken(x: f32, z: f32, side: f32) -> bool {
    let out = x * side;
    let hut = (out - OUT).abs() < 3.2 && (z - SIDE_Z).abs() < 3.2;
    let mast = (MAST_X - YARD - 1.0..MAST_X + 1.0 + RING * RINGS as f32).contains(&out) && (z - MAST_Z).abs() < 1.2;
    hut || mast
}

/// The windsock's rings, each as its middle (out from the mast, up from the
/// masthead), its size (out, up, along) and what it is made of: at rest
/// drooping down the mast, in a drop straight out and striped with light.
fn sock(drop: bool) -> impl Iterator<Item = ([f32; 2], [f32; 3], Mat)> {
    (0..RINGS).map(move |k| {
        let w = MOUTH - 0.12 * k as f32;
        if drop {
            let m = if k % 2 == 0 { Mat::Glow } else { Mat::Pale };
            ([0.45 + RING * (k as f32 + 0.5), 0.0], [RING, w, w], m)
        } else {
            let m = if k % 2 == 0 { Mat::Dark } else { Mat::Pale };
            ([0.55 + 0.08 * k as f32, -0.3 - 0.45 * (k as f32 + 0.5)], [w, 0.5, w], m)
        }
    })
}

/// The flags on the two halyards, each as (out from the mast, up from the
/// yard) of its two corners and what it is made of: hanging below each end
/// of the yard at rest, flying out from it in a drop, one lit in each hoist.
fn flags(drop: bool) -> impl Iterator<Item = ([[f32; 2]; 2], Mat)> {
    [-YARD, YARD].into_iter().flat_map(move |end| {
        (0..FLAGS).map(move |k| {
            let m = [Mat::Pale, Mat::Leaf, if drop { Mat::Glow } else { Mat::Dark }][k];
            let top = -0.2 - 1.15 * k as f32;
            let [w, h] = if drop { FLAG } else { LIMP };
            ([[end, top - h], [end + w, top]], m)
        })
    })
}

impl Faces {
    /// The lookout and its mast.
    pub(super) fn lookout(&mut self, piece: usize, side: f32) {
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        // The lowest ground under a footprint of half size `r`, every half metre.
        let lowest = |x: f32, z: f32, r: [f32; 2]| {
            let steps = |r: f32| (0..=(4.0 * r).ceil() as i32).map(move |k| -r + 0.5 * k as f32);
            steps(r[0]).flat_map(|a| steps(r[1]).map(move |b| (a, b))).map(|(a, b)| ground(x + a, z + b)).fold(f32::MAX, f32::min)
        };
        let (x, z) = (side * OUT, SIDE_Z);
        let [w, h, d] = HUT;
        let y = ground(x, z);
        // A chalk plinth sunk into the down, its top a step over the ground.
        let foot = lowest(x, z, [w / 2.0 + 0.4, d / 2.0 + 0.4]) - 1.0;
        self.block([x, (foot + y + 0.4) / 2.0, z], [w + 0.8, y + 0.4 - foot, d + 0.8], Mat::Rock);
        // The whitewashed hut, a dark door and a window towards the player.
        let floor = y + 0.4;
        self.block([x, floor + h / 2.0, z], [w, h, d], Mat::Pale);
        let front = z + d / 2.0 + 0.02;
        self.across([x - 0.5, x + 0.5], [floor, floor + 2.1], front, 1.0, Mat::Dark);
        self.across([x - side * 1.4 - 0.4, x - side * 1.4 + 0.4], [floor + 1.2, floor + 2.0], front, 1.0, if self.drop { Mat::Glow } else { Mat::Deep });
        // The lookout room: a dark frame, glazed towards the way and the
        // player, under a roof that overhangs.
        let [rw, rh, rd] = ROOM;
        let sill = floor + h;
        self.block([x, sill + 0.15, z], [w + 0.4, 0.3, d + 0.4], Mat::Dark);
        self.block([x, sill + 0.3 + rh / 2.0, z], [rw, rh, rd], Mat::Dark);
        let glass = [sill + 0.55, sill + 0.15 + rh];
        let wall = x - side * (rw / 2.0 + 0.02);
        let pane = rd / PANES as f32;
        for k in 0..PANES {
            let at = z - rd / 2.0 + pane * k as f32;
            let lit = self.drop || k == WARM;
            self.along(wall, glass, [at + 0.12, at + pane - 0.12], -side, if lit { Mat::Glow } else { Mat::Deep });
        }
        self.across([x - rw / 2.0 + 0.2, x + rw / 2.0 - 0.2], glass, z + rd / 2.0 + 0.02, 1.0, if self.drop { Mat::Glow } else { Mat::Deep });
        let eaves = sill + 0.3 + rh;
        self.block([x, eaves + 0.2, z], [rw + 1.0, 0.4, rd + 1.0], Mat::Dark);
        self.block([x, eaves + 0.6, z], [rw - 0.6, 0.4, rd - 0.6], Mat::Dark);
        // The mast on a footing, a yard across it, a cap at the head.
        let (mx, mz) = (side * MAST_X, MAST_Z);
        let base = ground(mx, mz);
        let mfoot = lowest(mx, mz, [0.6, 0.6]) - 1.0;
        self.block([mx, (mfoot + base + 0.3) / 2.0, mz], [1.2, base + 0.3 - mfoot, 1.2], Mat::Rock);
        let head = base + MAST_H;
        self.block([mx, (base + head) / 2.0, mz], [0.35, MAST_H, 0.35], Mat::Dark);
        let yard = head - YARD_DOWN;
        self.block([mx, yard, mz], [2.0 * YARD + 0.3, 0.25, 0.25], Mat::Dark);
        self.block([mx, head + 0.2, mz], [0.5, 0.4, 0.5], if self.drop { Mat::Glow } else { Mat::Dark });
        // The windsock on its swivel.
        let neck = head - 0.6;
        self.block([mx + side * 0.25, neck, mz], [0.5, 0.15, 0.15], Mat::Dark);
        for ([out, up], size, m) in sock(self.drop) {
            self.block([mx + side * out, neck + up, mz], size, m);
        }
        // The flags, flat on their halyards, seen face on by the player.
        for ([[o0, u0], [o1, u1]], m) in flags(self.drop) {
            let (a, b) = (mx + side * o0, mx + side * o1);
            self.across([a.min(b), a.max(b)], [yard + u0, yard + u1], mz + 0.2, 1.0, m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{side_of, Side, FIELD_SKY};
    use super::*;

    fn only(drop: bool, piece: usize, side: f32) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        f.lookout(piece, side);
        f
    }

    fn all(f: &Faces) -> impl Iterator<Item = &crate::mesh::Vertex> {
        f.front.iter().chain(&f.back)
    }

    fn count(f: &Faces, m: Mat) -> usize {
        all(f)
            .filter(|v| {
                let over = v.nrm.iter().map(|c| c * c).sum::<f32>().sqrt() - 1.0 - m as u8 as f32;
                over.abs() < 0.01 || (over - 0.375).abs() < 0.01
            })
            .count()
    }

    fn lookout() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Lookout, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    fn at(piece: usize, x: f32, z: f32) -> f32 {
        FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32
    }

    #[test]
    fn one_lookout_in_second_wind_only_and_no_shared_viaduct_left_there() {
        let n = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Lookout, _)))).count();
        assert_eq!(n, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Lookout, _)))));
        }
        // Every side spot of the inlet has its own landmark now.
        for p in 0..PIECES {
            assert!(!matches!(side_of(THEME, p), Some((Side::Viaduct | Side::Tower | Side::Stack | Side::Temple, _))));
        }
        // On the same bank as the mill, a piece apart.
        let mill = (0..PIECES).find_map(|p| match side_of(THEME, p) {
            Some((Side::Mill, s)) => Some((p, s)),
            _ => None,
        });
        let (piece, side) = lookout();
        assert_eq!(mill.map(|m| m.1), Some(side));
        assert!(mill.is_some_and(|m| m.0.abs_diff(piece) > 1));
    }

    #[test]
    fn the_lookout_stays_beyond_the_field_in_its_piece_and_keeps_trees_off() {
        let (piece, side) = lookout();
        for drop in [false, true] {
            let f = only(drop, piece, side);
            assert!(!f.front.is_empty());
            for v in all(&f) {
                assert!(v.pos[0] * side > FIELD_X + 2.0, "{:?}", v.pos);
                assert!(v.pos[0].abs() < HALF as f32 + 1.0, "{:?}", v.pos);
                assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "{:?}", v.pos);
                assert!(taken(v.pos[0], v.pos[2], side), "{:?}", v.pos);
            }
        }
        assert!(super::super::taken(THEME, piece, side * OUT, SIDE_Z));
        assert!(super::super::taken(THEME, piece, side * MAST_X, MAST_Z));
        assert!(!super::super::taken(THEME, piece, -side * OUT, SIDE_Z));
        assert!(!super::super::taken(THEME, piece, side * OUT, SIDE_Z + 12.0));
        // Unlike the viaduct it replaces, it leaves most of the bank to grow.
        assert!(!super::super::taken(THEME, piece, side * OUT, 20.0));
    }

    #[test]
    fn the_lookout_and_mast_stand_in_the_down_and_the_mast_rises_over_the_gates() {
        let (piece, side) = lookout();
        let f = only(false, piece, side);
        let low = |x: f32, z: f32, r: f32| {
            all(&f)
                .filter(|v| (v.pos[0] - x).abs() <= r + 0.5 && (v.pos[2] - z).abs() <= r + 0.5)
                .map(|v| v.pos[1])
                .fold(f32::MAX, f32::min)
        };
        let (x, mx) = (side * OUT, side * MAST_X);
        for (a, b) in [(-1.0f32, -1.0f32), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            let (cx, cz) = (x + a * HUT[0] / 2.0, SIDE_Z + b * HUT[2] / 2.0);
            assert!(low(x, SIDE_Z, 2.5) < at(piece, cx, cz), "hut corner {a} {b}");
            assert!(low(mx, MAST_Z, 0.6) < at(piece, mx + a * 0.6, MAST_Z + b * 0.6), "mast foot {a} {b}");
        }
        let head = at(piece, mx, MAST_Z) + MAST_H;
        assert!(head > FIELD_SKY, "{head}");
        // The hut's roof is under the yard, so the flags fly over it.
        let roof = all(&f).filter(|v| (v.pos[0] * side - OUT).abs() < 3.0 && (v.pos[2] - SIDE_Z).abs() < 3.0).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(roof < head - YARD_DOWN - 1.0, "{roof} {head}");
        // Hanging or flying, every flag and the sock's last ring clear the
        // ground, and the sock never reaches the yard.
        for drop in [false, true] {
            for ([[_, u0], _], _) in flags(drop) {
                assert!(head - YARD_DOWN + u0 > at(piece, mx, MAST_Z) + 6.0);
            }
            for ([_, up], [_, h, _], _) in sock(drop) {
                assert!(head - 0.6 + up - h / 2.0 > head - YARD_DOWN + 0.5, "{drop} {up}");
            }
        }
    }

    #[test]
    fn the_sock_droops_and_the_flags_hang_at_rest_and_both_stream_out_in_a_drop() {
        // At rest the sock hangs down the mast, each ring lower; in a drop it
        // streams out level, each ring further out, smaller to the tail.
        let rest: Vec<_> = sock(false).collect();
        let wind: Vec<_> = sock(true).collect();
        assert!(rest.windows(2).all(|w| w[1].0[1] < w[0].0[1] && (w[1].0[0] - w[0].0[0]).abs() < 0.2));
        assert!(wind.windows(2).all(|w| w[1].0[0] > w[0].0[0] && w[1].0[1] == w[0].0[1] && w[1].1[1] < w[0].1[1]));
        assert!(wind[RINGS - 1].0[0] > 3.0 && rest[RINGS - 1].0[0] < 1.0);
        assert!(rest.iter().all(|r| r.2 != Mat::Glow) && wind.iter().filter(|r| r.2 == Mat::Glow).count() == 3);
        // Flags: narrow and tall at rest, wide and flown away from the field
        // in a drop, on both ends of the yard.
        let area = |drop: bool| flags(drop).map(|([[o0, u0], [o1, u1]], _)| (o1 - o0) * (u1 - u0)).sum::<f32>();
        assert!(area(true) > 3.0 * area(false), "{} {}", area(true), area(false));
        for ([[o0, u0], [o1, u1]], _) in flags(false) {
            assert!(u1 - u0 > o1 - o0);
        }
        for ([[o0, u0], [o1, u1]], _) in flags(true) {
            assert!(o1 - o0 > u1 - u0 && o0.abs() == YARD);
        }
        assert_eq!(flags(true).count(), 2 * FLAGS);
        // In a drop every pane is lit, with the masthead and the sock.
        let (piece, side) = lookout();
        let (plain, lit) = (only(false, piece, side), only(true, piece, side));
        assert!(count(&lit, Mat::Glow) > 2 * count(&plain, Mat::Glow), "{} {}", count(&lit, Mat::Glow), count(&plain, Mat::Glow));
        assert!(count(&plain, Mat::Glow) > 0);
        assert_eq!(count(&lit, Mat::Deep), 0);
    }
}
