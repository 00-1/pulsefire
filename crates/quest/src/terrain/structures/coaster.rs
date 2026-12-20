//! Tin Carousel's roller coaster: a cranberry track on dark trestles along
//! the right bank, where the shared viaduct ran. It climbs a lift hill from
//! a low start, crests, and drops back to the bank by the next piece. Its
//! train of three cars plays the song's signature (`GAME_DESIGN` §5, "rising
//! and falling in threes"): at rest the train waits at the foot of the lift
//! with dark lamps; in a drop it is over the crest, one car rising, one on
//! top and one falling, its headlamps and the trestles' lamps lit.
//!
//! All of it stands beyond [`FIELD_X`], where the viaduct kept rides off.

use super::super::*;
use super::SIDE_X;

/// Tin Carousel.
const THEME: usize = 12;
/// The track's middle: how far out from the way, and its width.
const OUT: f32 = 26.0;
const WIDE: f32 = 1.6;
/// The track's top over its base, every [`EVERY`] metres from the piece's
/// start: a lift hill, the crest, the drop and a run-out to the bank.
const HEIGHTS: [f32; 13] = [1.0, 2.4, 3.8, 5.2, 6.6, 8.0, 9.2, 9.6, 7.4, 5.0, 4.2, 3.0, 1.4];
const EVERY: f32 = 2.0;
/// How deep the track is under its top.
const DEEP: f32 = 0.6;
/// The cars: how many, how long, how tall, and the gap between them.
const CARS: usize = 3;
const CAR: f32 = 1.5;
const TALL: f32 = 0.9;
const GAP: f32 = 0.3;
/// Where the first car's middle is: at the foot of the lift, or rising up
/// to the crest in a drop.
const WAITS: f32 = 0.4;
const RIDES: f32 = 11.45;

/// Whether the coaster's bank is at `x`, seen from `side`: the whole length
/// of the piece, as the viaduct it replaced.
pub(super) fn taken(x: f32, side: f32) -> bool {
    x * side > SIDE_X - 5.0
}

/// The track's top at `z` along the piece, over its base.
fn top(z: f32) -> f32 {
    let at = (z / EVERY).clamp(0.0, (HEIGHTS.len() - 1) as f32);
    let i = (at as usize).min(HEIGHTS.len() - 2);
    let u = at - i as f32;
    HEIGHTS[i] + (HEIGHTS[i + 1] - HEIGHTS[i]) * u
}

/// The middle of car `i` along the piece.
fn car(i: usize, drop: bool) -> f32 {
    (if drop { RIDES } else { WAITS }) + i as f32 * (CAR + GAP) + CAR / 2.0
}

impl Faces {
    /// The coaster.
    pub(super) fn coaster(&mut self, piece: usize, side: f32) {
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let x = side * OUT;
        let drop = self.drop;
        // The base: the highest bank under the track, so all of it clears the ground.
        let base = (0..=PIECE_M).map(|z| ground(x, z as f32)).fold(f32::MIN, f32::max);
        // The track, a metre at a time, each block reaching down to the
        // next one's top so the climb and the drop have no gaps.
        for k in 0..PIECE_M {
            let (z0, z1) = (k as f32, k as f32 + 1.0);
            let (a, b) = (top(z0), top(z1));
            let (hi, lo) = (a.max(b), a.min(b) - DEEP);
            let m = if k % 4 == 3 { Mat::Pale } else { Mat::Leaf };
            self.block([x, base + (hi + lo) / 2.0, z0 + 0.5], [WIDE, hi - lo, 1.0], m);
        }
        // Trestles at every node but the ends, each with a lamp facing the way.
        let lamp = if drop { Mat::Glow } else { Mat::Pale };
        for j in 1..HEIGHTS.len() - 1 {
            let z = j as f32 * EVERY;
            let (foot, up) = (ground(x, z) - 1.0, base + HEIGHTS[j] - DEEP);
            self.block([x, (foot + up) / 2.0, z], [0.5, up - foot, 0.5], Mat::Dark);
            self.along(x - side * 0.26, [up - 0.9, up - 0.5], [z - 0.15, z + 0.15], -side, lamp);
        }
        // The train, on the track, each car with a headlamp towards the way.
        let head = if drop { Mat::Glow } else { Mat::Dark };
        for i in 0..CARS {
            let z = car(i, drop);
            let on = base + top(z);
            self.block([x, on + TALL / 2.0, z], [WIDE - 0.3, TALL, CAR], if i % 2 == 0 { Mat::Pale } else { Mat::Leaf });
            self.along(x - side * (WIDE / 2.0 - 0.14), [on + 0.25, on + 0.6], [z - 0.3, z + 0.3], -side, head);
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
        f.coaster(piece, side);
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

    fn coaster() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Coaster, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn one_coaster_in_tin_carousel_only() {
        let n = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Coaster, _)))).count();
        assert_eq!(n, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Coaster, _)))));
        }
        assert_eq!(THEME, THEMES - 1);
        // Not on the gate's piece, whose legs stand on the banks.
        assert_ne!(coaster().0, super::super::GATE);
    }

    #[test]
    fn the_coaster_stays_beyond_the_field_in_its_piece_and_keeps_rides_off() {
        let (piece, side) = coaster();
        for drop in [false, true] {
            let f = only(drop, piece, side);
            assert!(!f.front.is_empty());
            for v in all(&f) {
                assert!(v.pos[0] * side > FIELD_X + 4.0, "{:?}", v.pos);
                assert!(v.pos[0].abs() < HALF as f32 + 1.0, "{:?}", v.pos);
                assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "{:?}", v.pos);
                assert!(taken(v.pos[0], side), "{:?}", v.pos);
                assert!(super::super::taken(THEME, piece, v.pos[0], v.pos[2]), "{:?}", v.pos);
            }
        }
        // No tent, wheel or swing ship stands on its bank.
        for k in count_of(THEME).0..count_of(THEME).0 + count_of(THEME).1 {
            if let Some(([hx, _, _], _)) = spot(THEME, piece, k) {
                assert!(hx * side <= SIDE_X - 5.0, "ride {k} at {hx}");
            }
        }
    }

    #[test]
    fn the_track_climbs_a_lift_crests_and_drops_without_gaps() {
        // Low at both ends, one crest, a climb in even steps, a drop no
        // steeper than a car can hold to.
        let crest = HEIGHTS.iter().cloned().fold(f32::MIN, f32::max);
        let at = HEIGHTS.iter().position(|&h| h == crest).unwrap();
        assert!(crest > 8.0 && HEIGHTS[0] < 1.5 && HEIGHTS[HEIGHTS.len() - 1] < 1.5);
        assert!(HEIGHTS[..=at].windows(2).all(|w| w[1] > w[0]));
        assert!(HEIGHTS[at..].windows(2).all(|w| (w[0] - w[1]).abs() <= 2.4));
        assert_eq!((HEIGHTS.len() - 1) as f32 * EVERY, PIECE_M as f32);
        // Each metre's block shares its top with the next one's, and none
        // is deeper than a step of the drop: a track, not a wall.
        for k in 0..PIECE_M {
            let (a, b) = (top(k as f32), top(k as f32 + 1.0));
            assert!((a - b).abs() + DEEP <= 1.2 + DEEP + 0.01, "{k}: {a} {b}");
        }
        // The track clears the bank everywhere, and every trestle stands in it.
        let (piece, side) = coaster();
        let f = only(false, piece, side);
        let x = side * OUT;
        let ground = |z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let low = all(&f).map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        assert!((1..HEIGHTS.len() - 1).all(|j| low < ground(j as f32 * EVERY)));
        let base = (0..=PIECE_M).map(|z| ground(z as f32)).fold(f32::MIN, f32::max);
        assert!((0..=PIECE_M).all(|z| base + top(z as f32) - DEEP >= ground(z as f32)));
    }

    #[test]
    fn the_train_waits_at_rest_and_rises_tops_and_falls_in_a_drop() {
        // At rest all three cars sit low at the foot of the lift.
        let crest = HEIGHTS.iter().cloned().fold(f32::MIN, f32::max);
        let crest_z = HEIGHTS.iter().position(|&h| h == crest).unwrap() as f32 * EVERY;
        for i in 0..CARS {
            assert!(top(car(i, false)) < crest / 2.0 && car(i, false) - CAR / 2.0 >= 0.0, "car {i}");
        }
        // In a drop the first car is rising, the middle one on top, the
        // last falling, all on the track's high ground.
        let [a, b, c] = [0, 1, 2].map(|i| car(i, true));
        assert!(a < crest_z && c > crest_z && (b - crest_z).abs() < CAR, "{a} {b} {c}");
        assert!(top(b) > top(a) && top(b) > top(c));
        assert!([a, b, c].iter().all(|&z| top(z) > 7.0));
        // The cars do not overlap, and stay inside the piece.
        assert!(car(1, true) - car(0, true) >= CAR && car(CARS - 1, true) + CAR / 2.0 < PIECE_M as f32);
        // In a drop the headlamps and the trestles' lamps light up.
        let (piece, side) = coaster();
        let (plain, lit) = (only(false, piece, side), only(true, piece, side));
        assert_eq!(count(&plain, Mat::Glow), 0);
        assert!(count(&lit, Mat::Glow) >= 6 * (CARS + HEIGHTS.len() - 2));
    }
}
