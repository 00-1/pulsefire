//! Second Wind's tower mill: a whitewashed tower on the left-hand down where
//! the boulder stack stood, with a reefing stage, a dark boat cap, and four
//! sails turned to the player, a fantail behind. The sails
//! are the song's signature (`GAME_DESIGN` §5, "two runways climb and open"):
//! at rest they stand bare as an X, pale stocks and hemlaths only; in a drop
//! the second wind catches them, they stand as a cross with their cloth
//! spread and their stocks lit, and the windows and a lamp on the boss light
//! up.
//!
//! All of it stands beyond [`FIELD_X`].

use super::super::*;
use super::{SIDE_X, SIDE_Z};

/// Second Wind.
const THEME: usize = super::harbour::THEME;
/// The tower's middle: how far out from the way, so the sails reach neither
/// the field nor the land's edge.
const OUT: f32 = SIDE_X + 0.5;
/// The tower's stages from the ground up: width and height.
const STAGES: [(f32, f32); 4] = [(5.0, 4.0), (4.4, 4.0), (3.8, 4.0), (3.2, 3.5)];
/// The reefing stage rings the top of this stage.
const REEF: usize = 1;
/// How far towards the player the sails turn, from the tower's middle.
const FACE: f32 = 2.6;
/// A sail: its length from the boss, the blocks along it, and the width of
/// its cloth.
const SAIL: f32 = 5.5;
const STEPS: usize = 8;
const CLOTH: f32 = 1.1;
/// A bare sail's outer edge, seen against the night: pale, and thin.
const HEMLATH: f32 = 0.3;

/// The tower's height over the ground at its middle: the cap sits on it.
fn tower_h() -> f32 {
    STAGES.iter().map(|s| s.1).sum::<f32>() + 0.5
}

/// Whether the mill stands at (`x`, `z`) of a piece seen from `side`: the
/// tower, its fantail, and the ground under its sails.
pub(super) fn taken(x: f32, z: f32, side: f32) -> bool {
    x * side > OUT - SAIL - 1.0 && (z - SIDE_Z).abs() < FACE + 2.0
}

/// The sails' angles, in degrees clockwise from straight up: an X at rest,
/// a cross in a drop.
fn sails(drop: bool) -> [f32; 4] {
    let turn = if drop { 0.0 } else { 45.0 };
    [0.0, 90.0, 180.0, 270.0].map(|a| a + turn)
}

/// The blocks of a sail at `deg`, from the boss out: the stock's middles and
/// the cloth's (or the hemlath's when `edge`), as (rise, across the way) from
/// the boss. The cloth trails the stock, clockwise.
fn sail(deg: f32, edge: bool) -> [[[f32; 2]; 2]; STEPS] {
    let (s, c) = deg.to_radians().sin_cos();
    let off = if edge { CLOTH } else { CLOTH / 2.0 + 0.2 };
    std::array::from_fn(|k| {
        let r = 0.8 + (SAIL - 0.8) * (k as f32 + 0.5) / STEPS as f32;
        [[r * c, r * s], [r * c + off * s, r * s - off * c]]
    })
}

impl Faces {
    /// The tower mill.
    pub(super) fn mill(&mut self, piece: usize, side: f32) {
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let (x, z) = (side * OUT, SIDE_Z);
        let base = STAGES[0].0 / 2.0 + 0.3;
        let foot = [-1.0f32, 1.0].iter().flat_map(|a| [-1.0f32, 1.0].map(|b| ground(x + a * base, z + b * base))).fold(f32::MAX, f32::min);
        let y = ground(x, z);
        // A chalk plinth sunk into the down, then the stages narrowing up.
        self.block([x, (foot - 1.0 + y + 0.5) / 2.0, z], [2.0 * base, y + 1.5 - foot, 2.0 * base], Mat::Rock);
        let mut up = y + 0.5;
        for (k, (w, h)) in STAGES.into_iter().enumerate() {
            self.block([x, up + h / 2.0, z], [w, h, w], Mat::Pale);
            // A window towards the way, lit on the reefing stage or in a drop.
            let lit = self.drop || k == REEF;
            let wall = x - side * (w / 2.0 + 0.02);
            self.along(wall, [up + h * 0.4, up + h * 0.4 + 1.0], [z - 0.3, z + 0.3], -side, if lit { Mat::Glow } else { Mat::Deep });
            up += h;
            if k == REEF {
                // The reefing stage: a dark ring and its rail posts.
                self.block([x, up + 0.15, z], [w + 1.4, 0.3, w + 1.4], Mat::Dark);
                let r = w / 2.0 + 0.55;
                for (a, b) in [(-1.0f32, -1.0f32), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                    self.block([x + a * r, up + 0.75, z + b * r], [0.2, 0.9, 0.2], Mat::Dark);
                }
            }
        }
        // A lit door towards the player.
        self.across([x - 0.6, x + 0.6], [y + 0.5, y + 2.6], z + STAGES[0].0 / 2.0 + 0.02, 1.0, Mat::Glow);
        // The boat cap and its ridge.
        let top = y + tower_h();
        self.block([x, top + 0.7, z], [3.6, 1.4, 3.8], Mat::Dark);
        self.block([x, top + 1.85, z], [2.4, 0.9, 2.8], Mat::Dark);
        self.block([x, top + 2.45, z], [0.5, 0.3, 2.2], Mat::Pale);
        // The fantail on a beam out behind.
        self.block([x, top + 0.6, z - 2.7], [0.3, 0.3, 1.8], Mat::Dark);
        self.block([x, top + 1.4, z - 3.6], [0.2, 1.8, 1.8], Mat::Pale);
        // The windshaft and the boss, with a lamp in a drop.
        let hub = top + 0.7;
        self.block([x, hub, z + 2.15], [0.6, 0.6, 0.9], Mat::Dark);
        let boss = z + FACE;
        self.block([x, hub, boss], [1.0, 1.0, 0.4], Mat::Dark);
        if self.drop {
            self.block([x, hub, boss + 0.25], [0.6, 0.6, 0.1], Mat::Glow);
        }
        // The sails: a stock, and a hemlath or the cloth just behind it. Only
        // the player ever sees them face on, so each step is one face.
        let drop = self.drop;
        let (stock, w) = if drop { (Mat::Glow, CLOTH) } else { (Mat::Pale, HEMLATH) };
        for deg in sails(drop) {
            for [[su, sr], [cu, cr]] in sail(deg, !drop) {
                self.across([x + sr - 0.28, x + sr + 0.28], [hub + su - 0.28, hub + su + 0.28], boss + 0.1, 1.0, stock);
                self.across([x + cr - w / 2.0, x + cr + w / 2.0], [hub + cu - w / 2.0, hub + cu + w / 2.0], boss - 0.05, 1.0, Mat::Pale);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{side_of, Side, FIELD_SKY};

    fn only(drop: bool, piece: usize, side: f32) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        f.mill(piece, side);
        f
    }

    fn all(f: &Faces) -> impl Iterator<Item = &crate::mesh::Vertex> {
        f.front.iter().chain(&f.back)
    }

    fn count(f: &Faces, m: Mat) -> usize {
        count_in(all(f), m)
    }

    fn count_in<'a>(vs: impl IntoIterator<Item = &'a crate::mesh::Vertex>, m: Mat) -> usize {
        vs.into_iter()
            .filter(|v| {
                let over = v.nrm.iter().map(|c| c * c).sum::<f32>().sqrt() - 1.0 - m as u8 as f32;
                over.abs() < 0.01 || (over - 0.375).abs() < 0.01
            })
            .count()
    }

    fn mill() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Mill, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    fn at(piece: usize, x: f32, z: f32) -> f32 {
        FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32
    }

    #[test]
    fn one_mill_in_second_wind_only() {
        let n = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Mill, _)))).count();
        assert_eq!(n, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Mill, _)))));
        }
        // Across the way from the lighthouse.
        let light = (0..PIECES).find_map(|p| match side_of(THEME, p) {
            Some((Side::Lighthouse, s)) => Some(s),
            _ => None,
        });
        assert_eq!(light, Some(-mill().1));
    }

    #[test]
    fn the_mill_stays_beyond_the_field_in_its_piece_and_keeps_trees_off() {
        let (piece, side) = mill();
        for drop in [false, true] {
            let f = only(drop, piece, side);
            assert!(!f.front.is_empty());
            for v in all(&f) {
                assert!(v.pos[0] * side > FIELD_X + 3.0, "{:?}", v.pos);
                assert!(v.pos[0].abs() < HALF as f32 + 1.0, "{:?}", v.pos);
                assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "{:?}", v.pos);
                assert!(taken(v.pos[0], v.pos[2], side), "{:?}", v.pos);
            }
        }
        assert!(super::super::taken(THEME, piece, side * OUT, SIDE_Z));
        assert!(super::super::taken(THEME, piece, side * (OUT - SAIL), SIDE_Z + FACE));
        assert!(!super::super::taken(THEME, piece, -side * OUT, SIDE_Z));
        assert!(!super::super::taken(THEME, piece, side * OUT, SIDE_Z + 8.0));
    }

    #[test]
    fn the_mill_stands_on_the_down_and_its_sails_clear_the_ground_and_tower() {
        let (piece, side) = mill();
        let (x, z) = (side * OUT, SIDE_Z);
        let y = at(piece, x, z);
        let f = only(false, piece, side);
        let low = all(&f).map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        let base = STAGES[0].0 / 2.0;
        for (a, b) in [(-1.0f32, -1.0f32), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            assert!(low < at(piece, x + a * base, z + b * base), "{low}");
        }
        // The stages narrow as they go up, and the cap stands over the gates.
        assert!(STAGES.windows(2).all(|w| w[1].0 < w[0].0));
        assert!(y + tower_h() > FIELD_SKY, "{}", y + tower_h());
        let peak = all(&f).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(peak > FIELD_SKY + 4.0, "{peak}");
        // Every sail, at rest and in a drop, clears the ground under it, the
        // reefing stage, and the tower's widest stage below the cap.
        let hub = y + tower_h() + 0.7;
        let reef = y + 0.5 + STAGES[..=REEF].iter().map(|s| s.1).sum::<f32>() + 0.3;
        for drop in [false, true] {
            for deg in sails(drop) {
                for [stock, cloth] in sail(deg, !drop) {
                    for [u, r] in [stock, cloth] {
                        let bottom = hub + u - CLOTH / 2.0;
                        assert!(bottom > at(piece, x + r, z + FACE) + 3.0);
                        assert!(bottom > reef, "{deg}: {bottom} under the stage at {reef}");
                    }
                }
            }
        }
        let wide = STAGES.iter().skip(REEF + 1).map(|s| s.0).fold(0.0, f32::max);
        assert!(FACE - 0.2 > wide / 2.0);
    }

    #[test]
    fn the_sails_stand_bare_as_an_x_and_open_as_a_cross_in_a_drop() {
        // An X at rest, a cross in a drop, each four sails a quarter apart.
        assert_eq!(sails(false), [45.0, 135.0, 225.0, 315.0]);
        assert_eq!(sails(true), [0.0, 90.0, 180.0, 270.0]);
        // A sail runs out from the boss along its angle, its cloth beside it,
        // never across the boss.
        for deg in sails(false).into_iter().chain(sails(true)) {
            let s = sail(deg, false);
            let (sn, cs) = deg.to_radians().sin_cos();
            assert!(s.windows(2).all(|w| w[1][0][0] * cs + w[1][0][1] * sn > w[0][0][0] * cs + w[0][0][1] * sn));
            assert!((s[STEPS - 1][0][0].hypot(s[STEPS - 1][0][1]) - SAIL).abs() < 0.5);
            for [stock, cloth] in s {
                let gap = (cloth[0] - stock[0]).hypot(cloth[1] - stock[1]);
                assert!((gap - (CLOTH / 2.0 + 0.2)).abs() < 1e-4);
                assert!(cloth[0].hypot(cloth[1]) > 0.8);
            }
        }
        // In a drop the cloth is out: far more pale sail, and more light.
        let (piece, side) = mill();
        let (plain, lit) = (only(false, piece, side), only(true, piece, side));
        let cloth = |f: &Faces| -> f32 {
            f.front
                .chunks_exact(6)
                .filter(|q| q.iter().all(|v| (v.pos[2] - (SIDE_Z + FACE - 0.05)).abs() < 1e-4) && count_in(q.iter(), Mat::Pale) == 6)
                .map(|q| (q[2].pos[0] - q[0].pos[0]).abs() * (q[2].pos[1] - q[0].pos[1]).abs())
                .sum()
        };
        assert!((cloth(&plain) - 4.0 * STEPS as f32 * HEMLATH * HEMLATH).abs() < 0.01, "{}", cloth(&plain));
        assert!(cloth(&lit) > 10.0 * cloth(&plain), "{} {}", cloth(&lit), cloth(&plain));
        assert!(count(&lit, Mat::Glow) > count(&plain, Mat::Glow));
        assert!(count(&lit, Mat::Deep) < count(&plain, Mat::Deep));
    }
}
