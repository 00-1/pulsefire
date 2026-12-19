//! Parallax Engine's signal box: a two-storey cabin on the left bank where
//! the viaduct ran, with a glazed operating floor looking over the way, a
//! hipped roof, a chimney and an outside stair, and beside it a tall bracket
//! signal. Its two arms are the song's signature (`GAME_DESIGN` §5, "a low
//! run one way, a high run the other"): a low arm pointing towards the
//! player and a high arm pointing away. At rest both stand level, at danger;
//! in a drop both are raised to clear, their lamps grow, and the cabin's
//! windows and door light up.
//!
//! All of it stands beyond [`FIELD_X`].

use super::super::*;
use super::{FIELD_SKY, SIDE_X, SIDE_Z};

/// Parallax Engine.
pub(super) const THEME: usize = 7;
/// The cabin: how far out from the way its middle is, and its size across,
/// up (to the eaves) and along.
const BOX_OUT: f32 = SIDE_X + 1.0;
const BOX: [f32; 3] = [4.4, 6.4, 7.0];
/// The brick floor's height; the glazed floor is above it.
const LOCKING: f32 = 3.6;
/// Panes on the face towards the way.
const PANES: usize = 6;
/// The signal post: how far out, where along the piece, and how far its top
/// rises over the gates.
const POST_OUT: f32 = SIDE_X - 2.0;
const POST_Z: f32 = 16.0;
const POST_TOP: f32 = FIELD_SKY + 5.0;
/// The arms: the low one this far under the top, the high one near it.
const LOW: f32 = 5.5;
const HIGH: f32 = 1.6;
/// A blade's length and its steps.
const BLADE: f32 = 2.4;
const STEPS: usize = 4;

/// Whether the box or the signal stands at (`x`, `z`) of a piece seen from
/// `side`.
pub(super) fn taken(x: f32, z: f32, side: f32) -> bool {
    x * side > POST_OUT - 1.6 && (SIDE_Z - BOX[2] / 2.0 - 0.8..POST_Z + 1.8).contains(&z)
}

/// The blocks of an arm's blade, from the post out: their middles' rise over
/// the pivot and their distance along the way. `to` is +1 towards the player,
/// -1 away; a cleared arm is raised by 45°.
fn blade(to: f32, clear: bool) -> [[f32; 2]; STEPS] {
    let rise = if clear { 1.0 } else { 0.0 };
    std::array::from_fn(|k| {
        let along = 0.35 + BLADE * (k as f32 + 0.5) / STEPS as f32;
        [rise * along * std::f32::consts::FRAC_1_SQRT_2, to * along * if clear { std::f32::consts::FRAC_1_SQRT_2 } else { 1.0 }]
    })
}

impl Faces {
    /// The signal box and the bracket signal beside it.
    pub(super) fn signal(&mut self, piece: usize, side: f32) {
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let (x, z) = (side * BOX_OUT, SIDE_Z);
        let [w, h, d] = BOX;
        let foot = [-1.0f32, 1.0].iter().flat_map(|a| [-1.0f32, 1.0].map(|b| ground(x + a * w / 2.0, z + b * d / 2.0))).fold(f32::MAX, f32::min);
        let y = ground(x, z);
        // The locking room: dark brick, sunk into the plates, a pale course on top.
        let lo = foot - 0.8;
        self.block([x, (lo + y + LOCKING) / 2.0, z], [w, y + LOCKING - lo, d], Mat::Dark);
        self.block([x, y + LOCKING + 0.15, z], [w + 0.3, 0.3, d + 0.3], Mat::Pale);
        // The operating floor, glazed towards the way and the player.
        let (fl, eave) = (y + LOCKING + 0.3, y + h);
        self.block([x, (fl + eave) / 2.0, z], [w, eave - fl, d], Mat::Dark);
        let face = x - side * (w / 2.0 + 0.02);
        let pane = (d - 0.6) / PANES as f32;
        let tall = if self.drop { 1.9 } else { 1.6 };
        for k in 0..PANES {
            let z0 = z - d / 2.0 + 0.3 + pane * k as f32;
            self.along(face, [fl + 0.5, fl + 0.5 + tall], [z0 + 0.08, z0 + pane - 0.08], -side, Mat::Glow);
        }
        let (a, b) = (x - side * (w / 2.0 - 0.2), x + side * 0.2);
        self.across([a.min(b), a.max(b)], [fl + 0.5, fl + 0.5 + tall], z + d / 2.0 + 0.02, 1.0, Mat::Glow);
        // The name board under the glass.
        self.along(face, [y + LOCKING - 0.9, y + LOCKING - 0.4], [z - 1.6, z + 1.6], -side, Mat::Pale);
        // A hipped roof over wide eaves, a pale ridge, a chimney at the far end.
        self.block([x, eave + 0.15, z], [w + 0.9, 0.3, d + 0.9], Mat::Dark);
        for (j, (a, b)) in [(3.6f32, 7.4f32), (2.4, 6.6), (1.2, 5.8)].into_iter().enumerate() {
            self.block([x, eave + 0.55 + 0.5 * j as f32, z], [a, 0.5, b], Mat::Dark);
        }
        self.block([x, eave + 1.95, z], [0.4, 0.3, 5.0], Mat::Pale);
        self.block([x + side * 0.8, eave + 1.6, z - d / 2.0 + 0.8], [0.7, 3.0, 0.7], Mat::Dark);
        // The stair up the end the player sees, on the far side from the way.
        let sx = x + side * (w / 2.0 - 0.7);
        for k in 0..6 {
            let up = y + (k + 1) as f32 * (LOCKING + 0.3) / 6.0;
            let sz = z + d / 2.0 + 0.3 + 0.55 * (6 - k) as f32;
            self.block([sx, (y - 0.5 + up) / 2.0, sz], [1.2, up - y + 0.5, 0.55], Mat::Rock);
        }
        self.across([sx - 0.5, sx + 0.5], [fl, fl + 2.0], z + d / 2.0 + 0.02, 1.0, if self.drop { Mat::Glow } else { Mat::Pale });

        // The bracket signal: a banded post, a cap and a finial.
        let (px, pz) = (side * POST_OUT, POST_Z);
        let py = ground(px, pz);
        self.block([px, py - 0.2, pz], [1.6, 1.6, 1.6], Mat::Rock);
        let bands = 8;
        let step = (POST_TOP - py) / bands as f32;
        for j in 0..bands {
            let m = if j % 2 == 0 { Mat::Dark } else { Mat::Pale };
            self.block([px, py + 0.6 + step * (j as f32 + 0.5), pz], [0.4, step, 0.4], m);
        }
        self.block([px, POST_TOP + 0.75, pz], [0.7, 0.3, 0.7], Mat::Dark);
        self.block([px, POST_TOP + 1.2, pz], [0.14, 0.6, 0.14], Mat::Dark);
        // Rods from the box to the post, along the ground.
        let rx = px + side * 0.5;
        self.block([rx, ground(rx, pz - 3.0) + 0.25, (z + d / 2.0 + 3.8 + pz) / 2.0], [0.12, 0.12, pz - z - d / 2.0 - 3.8], Mat::Dark);
        // The arms, on the face towards the way: the low one points at the
        // player, the high one away. Each has a lamp behind its spectacle.
        let ax = px - side * 0.3;
        let lamp = if self.drop { 0.6 } else { 0.4 };
        for (up, to) in [(POST_TOP - LOW, 1.0f32), (POST_TOP - HIGH, -1.0)] {
            self.block([ax + side * 0.1, up, pz], [0.2, 0.5, 0.5], Mat::Dark);
            for (k, [rise, along]) in blade(to, self.drop).into_iter().enumerate() {
                let m = if k == STEPS - 2 { Mat::Dark } else { Mat::Pale };
                self.block([ax, up + rise, pz + along], [0.1, 0.5, BLADE / STEPS as f32 + 0.05], m);
            }
            self.block([ax + side * 0.25, up - 0.1, pz - to * 0.4], [0.5, 0.6, 0.5], Mat::Dark);
            self.block([ax + side * 0.25, up - 0.1, pz - to * 0.4 + 0.3], [lamp, lamp, 0.12], Mat::Glow);
        }
        // A walkway under the low arm, for the lamp man.
        self.block([px - side * 0.2, POST_TOP - LOW - 1.2, pz], [1.2, 0.15, 2.2], Mat::Dark);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{side_of, Side};

    fn only(drop: bool, piece: usize, side: f32) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        f.signal(piece, side);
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

    fn signal() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Signal, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn one_signal_box_in_parallax_engine_only() {
        let n = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Signal, _)))).count();
        assert_eq!(n, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Signal, _)))));
        }
    }

    #[test]
    fn the_box_and_signal_stay_beyond_the_field_and_in_their_piece() {
        let (piece, side) = signal();
        for drop in [false, true] {
            let f = only(drop, piece, side);
            assert!(!f.front.is_empty());
            for v in all(&f) {
                assert!(v.pos[0] * side > FIELD_X + 4.0, "{:?}", v.pos);
                assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "{:?}", v.pos);
                // Near the ground it keeps trees off; only the arms reach further.
                if v.pos[1] < POST_TOP - LOW - 2.0 {
                    assert!(taken(v.pos[0], v.pos[2], side), "{:?}", v.pos);
                }
            }
        }
    }

    #[test]
    fn the_signal_rises_over_the_gates_and_both_stand_in_the_ground() {
        let (piece, side) = signal();
        let f = only(false, piece, side);
        let peak = all(&f).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(peak > FIELD_SKY + 4.0, "{peak}");
        let at = |out: f32, z: f32| FLOOR + column(THEME, &land(THEME), (side * out + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        for (out, z, r) in [(BOX_OUT, SIDE_Z, BOX[2] / 2.0), (POST_OUT, POST_Z, 0.8)] {
            let low = all(&f).filter(|v| (v.pos[0] * side - out).abs() <= r && (v.pos[2] - z).abs() <= r).map(|v| v.pos[1]).fold(f32::MAX, f32::min);
            assert!(low < at(out, z), "{low} at {out}, {z}");
        }
        // The chimney stays under the low arm: both arms read against the sky.
        assert!(at(BOX_OUT, SIDE_Z) + BOX[1] + 3.2 < POST_TOP - LOW);
        assert!(super::super::taken(THEME, piece, side * BOX_OUT, SIDE_Z));
        assert!(super::super::taken(THEME, piece, side * POST_OUT, POST_Z));
        assert!(!super::super::taken(THEME, piece, -side * BOX_OUT, SIDE_Z));
        assert!(!super::super::taken(THEME, piece, side * BOX_OUT, POST_Z + 4.0));
    }

    #[test]
    fn the_arms_point_opposite_ways_and_clear_in_a_drop() {
        for to in [-1.0f32, 1.0] {
            let (rest, clear) = (blade(to, false), blade(to, true));
            // Level at danger, out along the way from the post.
            assert!(rest.iter().all(|b| b[0] == 0.0 && b[1] * to > 0.3));
            assert!(rest.windows(2).all(|w| (w[1][1] - w[0][1]) * to > 0.0));
            // Raised by 45° when clear: up as far as out.
            assert!(clear.windows(2).all(|w| w[1][0] > w[0][0]));
            assert!(clear.iter().all(|b| (b[0] - b[1] * to).abs() < 1e-5));
        }
        let (piece, side) = signal();
        let (plain, lit) = (only(false, piece, side), only(true, piece, side));
        // The drop lights the door too, and the high arm's blade rises over its pivot.
        assert!(count(&lit, Mat::Glow) > count(&plain, Mat::Glow));
        let top = |f: &Faces| all(f).filter(|v| (v.pos[0] * side - (POST_OUT - 0.3)).abs() < 0.2 && v.pos[2] < POST_Z - 1.5).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(top(&lit) > top(&plain) + 1.0, "{} {}", top(&lit), top(&plain));
    }
}
