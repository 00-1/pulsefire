//! Parallax Engine's water tower: on the right bank where the ruined keep
//! stood, a round riveted tank on a steel trestle, with a ladder, pale hoops,
//! a stepped roof and a lamp, a level gauge on the face the player sees, and
//! nearer the way a water crane. It answers the song's signature
//! (`GAME_DESIGN` §5, "a low run one way, a high run the other"): at rest the
//! crane's arm is stowed along the way and the gauge's float sits low; in a
//! drop the arm swings out away from the way and pours, while the float has
//! run up to the top, the gauge and its float light and the lamp grows.
//!
//! All of it stands beyond [`FIELD_X`].

use super::super::*;

/// Parallax Engine.
const THEME: usize = super::signal::THEME;
/// The tank's middle: how far out from the way and where along the piece.
const OUT: f32 = 27.0;
const ALONG: f32 = 9.0;
/// The trestle: half the distance between its legs, its height over the
/// ground at the tank's middle, and its storeys.
const LEG_HALF: f32 = 1.8;
const TRESTLE_H: f32 = 10.0;
const STOREYS: usize = 3;
/// The tank: radius and height. Slabs of a voxel disc.
const R: f32 = 2.6;
const TANK_H: f32 = 5.0;
const SLABS: usize = 7;
/// Steps of one brace, corner to corner of a storey.
const BRACE_STEPS: usize = 6;
/// The crane: how far out and along, and its column's height.
const CRANE_OUT: f32 = 22.6;
const CRANE_Z: f32 = ALONG + R + 2.4;
const CRANE_H: f32 = 4.6;
/// The arm's length from the column, and the float's height in the tank at
/// rest and in a drop, as a share of the tank's height.
const ARM: f32 = 3.0;
const LEVEL: [f32; 2] = [0.18, 0.86];

/// Whether the water tower stands at (`x`, `z`) of a piece seen from `side`.
pub(super) fn taken(x: f32, z: f32, side: f32) -> bool {
    x * side > CRANE_OUT - 1.4 && (ALONG - R - 1.2..CRANE_Z + ARM + 1.0).contains(&z)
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

/// Where the crane's arm reaches, from its column, as (out, along): along the
/// way towards the player at rest, straight out from the way in a drop.
fn reach(drop: bool) -> [f32; 2] {
    if drop { [ARM, 0.0] } else { [0.0, ARM] }
}

impl Faces {
    /// The water tower and its crane.
    pub(super) fn tank(&mut self, piece: usize, side: f32) {
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let s = side;
        let drop = self.drop;
        let (tx, z) = (s * OUT, ALONG);
        let y = ground(tx, z);
        let deck = y + TRESTLE_H;
        // Four legs on footings, each down to its own ground.
        let legs = [(-1.0f32, -1.0f32), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)];
        for (a, b) in legs {
            let (lx, lz) = (tx + a * LEG_HALF, z + b * LEG_HALF);
            let g = ground(lx, lz);
            self.block([lx, g - 0.2, lz], [0.9, 1.6, 0.9], Mat::Rock);
            self.block([lx, (g + 0.6 + deck) / 2.0, lz], [0.35, deck - g - 0.6, 0.35], Mat::Dark);
        }
        // A band round the head of each storey, and on the face the player
        // sees a brace across each storey, one way then the other.
        let h = (deck - y) / STOREYS as f32;
        let front = z + LEG_HALF + 0.2;
        for j in 0..STOREYS {
            let (lo, hi) = (y + h * j as f32, y + h * (j + 1) as f32);
            self.block([tx, hi, z + LEG_HALF], [2.0 * LEG_HALF, 0.25, 0.2], Mat::Dark);
            self.block([tx, hi, z - LEG_HALF], [2.0 * LEG_HALF, 0.25, 0.2], Mat::Dark);
            self.block([tx - s * LEG_HALF, hi, z], [0.2, 0.25, 2.0 * LEG_HALF], Mat::Dark);
            let dir = if j % 2 == 0 { 1.0 } else { -1.0 };
            for i in 0..BRACE_STEPS {
                let t = (i as f32 + 0.5) / BRACE_STEPS as f32;
                let (bx, by) = (tx + dir * LEG_HALF * (2.0 * t - 1.0), lo + 0.3 + t * (hi - lo - 0.3));
                self.across([bx - 0.25, bx + 0.25], [by - 0.25, by + 0.25], front, 1.0, Mat::Dark);
            }
        }
        // A ladder up the leg nearest the way, on the player's side.
        let lx = tx - s * LEG_HALF;
        for i in 0..((TRESTLE_H / 0.7) as usize) {
            let up = y + 0.6 + 0.7 * i as f32;
            self.across([lx - 0.45, lx + 0.45], [up, up + 0.09], front + 0.05, 1.0, Mat::Pale);
        }
        // The standpipe down the middle to the ground.
        self.block([tx, (y - 1.0 + deck) / 2.0, z], [0.5, deck - y + 1.0, 0.5], Mat::Dark);
        // The deck, the tank on it with three pale hoops, a roof in steps.
        self.block([tx, deck + 0.15, z], [2.0 * R + 0.8, 0.3, 2.0 * R + 0.8], Mat::Dark);
        let (bottom, top) = (deck + 0.3, deck + 0.3 + TANK_H);
        for [b, w, d] in disc(R) {
            self.block([tx, (bottom + top) / 2.0, z + b], [w, TANK_H, d], Mat::Rock);
        }
        for k in 0..3 {
            let up = bottom + 0.5 + (TANK_H - 1.0) * k as f32 / 2.0;
            for [b, w, d] in disc(R + 0.08) {
                self.block([tx, up, z + b], [w, 0.22, d], Mat::Pale);
            }
        }
        let mut roof = top;
        for r in [R + 0.3, R * 0.65, R * 0.3] {
            for [b, w, d] in disc(r) {
                self.block([tx, roof + 0.3, z + b], [w, 0.6, d], Mat::Dark);
            }
            roof += 0.6;
        }
        let lamp = if drop { 0.8 } else { 0.4 };
        self.block([tx, roof + lamp / 2.0, z], [lamp; 3], Mat::Glow);
        // The gauge in the middle of the face towards the player, over the
        // hoops: a board, and the float on it, low at rest and high in a drop.
        let gx = tx;
        let face = z + R + 0.12;
        let board = if drop { Mat::Glow } else { Mat::Pale };
        self.across([gx - 0.2, gx + 0.2], [bottom + 0.2, top - 0.2], face, 1.0, board);
        let float = bottom + TANK_H * LEVEL[usize::from(drop)];
        self.across([gx - 0.45, gx + 0.45], [float - 0.3, float + 0.3], face + 0.04, 1.0, if drop { Mat::Glow } else { Mat::Dark });
        // The crane: a column on a footing, a pivot, the arm and its hose.
        let cx = s * CRANE_OUT;
        let cy = ground(cx, CRANE_Z);
        self.block([cx, cy - 0.1, CRANE_Z], [1.2, 1.4, 1.2], Mat::Rock);
        self.block([cx, (cy + 0.6 + cy + CRANE_H) / 2.0, CRANE_Z], [0.5, CRANE_H - 0.6, 0.5], Mat::Dark);
        self.block([cx, cy + CRANE_H + 0.15, CRANE_Z], [0.8, 0.3, 0.8], Mat::Pale);
        let [ox, oz] = reach(drop);
        let arm_y = cy + CRANE_H - 0.3;
        let (ex, ez) = (cx + s * ox, CRANE_Z + oz);
        self.block([(cx + ex) / 2.0, arm_y, (CRANE_Z + ez) / 2.0], [(ex - cx).abs() + 0.4, 0.4, (ez - CRANE_Z).abs() + 0.4], Mat::Dark);
        self.block([ex, arm_y - 0.5, ez], [0.3, 0.7, 0.3], Mat::Dark);
        if drop {
            // Water from the hose to the ground.
            let wy = ground(ex, ez);
            self.block([ex, (wy - 0.5 + arm_y - 0.85) / 2.0, ez], [0.35, arm_y - 0.35 - wy, 0.35], Mat::Glow);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{side_of, Side};
    use crate::terrain::{count as count_of, spot};

    fn only(drop: bool, piece: usize, side: f32) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        f.tank(piece, side);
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

    fn tower() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Tank, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    fn at(piece: usize, x: f32, z: f32) -> f32 {
        FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32
    }

    #[test]
    fn one_water_tower_in_parallax_engine_only_on_the_bank_the_others_leave() {
        let n = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Tank, _)))).count();
        assert_eq!(n, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Tank, _)))));
        }
        // No shared keep left in the song, and the tower has the right bank
        // while the signal box and the pithead stand on the left.
        assert!((0..PIECES).all(|p| !matches!(side_of(THEME, p), Some((Side::Tower | Side::Viaduct | Side::Stack | Side::Temple, _)))));
        let (_, side) = tower();
        assert!(side > 0.0);
        assert!((0..PIECES).filter_map(|p| side_of(THEME, p)).filter(|&(k, _)| k != Side::Tank).all(|(_, s)| s < 0.0));
    }

    #[test]
    fn the_tower_stays_beyond_the_field_in_its_piece_and_keeps_props_off() {
        let (piece, side) = tower();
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
        assert!(super::super::taken(THEME, piece, side * CRANE_OUT, CRANE_Z));
        assert!(!super::super::taken(THEME, piece, -side * OUT, ALONG));
        assert!(!super::super::taken(THEME, piece, side * OUT, PIECE_M as f32 - 1.0));
        for k in 0..count_of(THEME).0 + count_of(THEME).1 {
            if let Some(([x, _, z], _)) = spot(THEME, piece, k) {
                assert!(!taken(x, z, side), "prop at {x}, {z}");
            }
        }
    }

    #[test]
    fn it_stands_in_the_ground_and_the_parts_fit() {
        let (piece, side) = tower();
        let f = only(false, piece, side);
        let low = all(&f).map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        for (a, b) in [(-1.0f32, -1.0f32), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            assert!(low < at(piece, side * OUT + a * LEG_HALF, ALONG + b * LEG_HALF) - 0.5);
        }
        assert!(low < at(piece, side * CRANE_OUT, CRANE_Z) - 0.5);
        // The legs carry the tank: they stand inside it, and the tank is wider
        // than the trestle.
        assert!(LEG_HALF * std::f32::consts::SQRT_2 < R);
        // The crane sits clear of the trestle and under the tank, and its arm
        // never crosses the legs.
        assert!(OUT - LEG_HALF - CRANE_OUT > ARM.min(1.5));
        assert!(CRANE_Z - ALONG > R);
        assert!(CRANE_H < TRESTLE_H);
        // The float stays on the tank.
        assert!(LEVEL.iter().all(|l| (0.1..0.95).contains(l)));
        // The roof and lamp crown the whole thing.
        let peak = all(&f).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(peak > at(piece, side * OUT, ALONG) + TRESTLE_H + TANK_H + 1.5, "{peak}");
    }

    #[test]
    fn in_a_drop_the_arm_swings_out_and_pours_and_the_float_runs_up() {
        let (piece, side) = tower();
        let (plain, lit) = (only(false, piece, side), only(true, piece, side));
        // The arm: at rest along the way, in a drop out from it, never nearer.
        let arm = |f: &Faces| {
            let floor = at(piece, side * CRANE_OUT, CRANE_Z) + CRANE_H - 0.6;
            all(f).filter(|v| v.pos[1] > floor && v.pos[1] < floor + 0.5 && v.pos[2] > ALONG + R + 0.6).map(|v| [v.pos[0] * side, v.pos[2]]).fold([f32::MAX, f32::MIN, f32::MIN], |a, [x, z]| [a[0].min(x), a[1].max(x), a[2].max(z)])
        };
        let [near, far, along] = arm(&plain);
        assert!(near >= CRANE_OUT - 0.45 && far <= CRANE_OUT + 0.45 && along > CRANE_Z + ARM, "{near} {far} {along}");
        let [near, far, along] = arm(&lit);
        assert!(near >= CRANE_OUT - 0.45 && far > CRANE_OUT + ARM && along < CRANE_Z + 0.45, "{near} {far} {along}");
        // Water only in a drop, down to the ground under the hose.
        let water = |f: &Faces| {
            let x = side * (CRANE_OUT + ARM);
            all(f).filter(|v| is(v, Mat::Glow) && (v.pos[0] - x).abs() < 0.2).map(|v| v.pos[1]).fold(f32::MAX, f32::min)
        };
        assert_eq!(water(&plain), f32::MAX);
        assert!(water(&lit) < at(piece, side * (CRANE_OUT + ARM), CRANE_Z));
        // The float: low at rest, high and lit in a drop.
        let float = |f: &Faces, m: Mat| {
            let ys: Vec<f32> = all(f).filter(|v| is(v, m) && v.nrm[2] > 0.0 && (ALONG + R + 0.14..ALONG + R + 0.22).contains(&v.pos[2])).map(|v| v.pos[1]).collect();
            assert_eq!(ys.len(), 6, "{ys:?}");
            ys.iter().sum::<f32>() / 6.0
        };
        let deck = at(piece, side * OUT, ALONG) + TRESTLE_H + 0.3;
        assert!(float(&plain, Mat::Dark) < deck + TANK_H * 0.3);
        assert!(float(&lit, Mat::Glow) > deck + TANK_H * 0.75);
        // More light in a drop, and some at rest.
        assert!(count(&plain, Mat::Glow) > 0);
        assert!(count(&lit, Mat::Glow) > count(&plain, Mat::Glow) + 8);
        assert!(count(&lit, Mat::Pale) < count(&plain, Mat::Pale));
    }

    #[test]
    fn the_discs_close() {
        for r in [R, R + 0.3] {
            let d: Vec<_> = disc(r).collect();
            assert_eq!(d.len(), SLABS);
            let span: f32 = d.iter().map(|s| s[2]).sum();
            assert!((span - 2.0 * r).abs() < 1e-4);
            assert!(d.iter().all(|s| s[1] > 0.0 && s[1] <= 2.0 * r + 1e-4));
            assert!((d[0][0] + d[SLABS - 1][0]).abs() < 1e-4);
        }
    }
}
