//! Tin Carousel's swing ship: a boat on two arms that hangs from a tall
//! A-frame beside the way and swings across it, out to one side and back
//! once every two bars. It stands where every so many-th tent would.
//!
//! The frame is part of the piece; the boat is a mover ([`SHIP`]) whose roll is
//! the swing. It only stands far enough out that the boat, swung anywhere,
//! stays beyond [`FIELD_X`].

use super::*;

/// Tall thing `k` of Tin Carousel is a ship where `k % WHEEL_EVERY` is
/// `SHIP_K`: half way between two wheels. Odd and even `k` stand on
/// opposite sides.
const SHIP_K: i32 = 3;
/// Height of the axle over the ground, and of the boat's keel under it.
pub(super) const SHIP_UP: f32 = 7.0;
const ARM: f32 = 5.6;
/// The furthest any part of the boat is from the axle, metres.
const REACH: f32 = 7.0;
/// Swing out to each side, radians, and the beats from one side and back.
const SWING: f32 = 0.7;
const SWING_BEATS: f64 = 8.0;

/// Whether tall thing `k`, standing at `x`, is a ship's frame: only where the
/// swung boat stays out of the targets' way.
pub(super) fn ship(theme: usize, k: i32, x: f32) -> bool {
    theme == 12 && k % WHEEL_EVERY == SHIP_K && x.abs() - REACH >= FIELD_X
}

/// The ship's roll at `beat`. Every other ship swings the other way, and each
/// is out furthest on a bar line: the turn comes with a downbeat.
pub(super) fn swing(beat: f64, k: i32) -> f32 {
    let half = if (k / WHEEL_EVERY) % 2 == 0 { 0.0 } else { 0.5 };
    SWING * ((beat / SWING_BEATS + half).rem_euclid(1.0) as f32 * std::f32::consts::TAU).cos()
}

impl Faces {
    /// The frame: four legs leaning in to an axle with a lamp at each end.
    pub(super) fn ship_frame(&mut self, [x, y, z]: [f32; 3]) {
        for dx in [-2.4f32, 2.4] {
            for dz in [-1.7f32, 1.7] {
                for j in 0..4 {
                    let u = 1.0 - (j as f32 + 0.5) / 4.0;
                    self.block([x + dx * u, y + SHIP_UP * (j as f32 + 0.5) / 4.0, z + dz * (0.8 + 0.2 * u)], [0.4, SHIP_UP / 4.0, 0.3], Mat::Dark);
                }
            }
        }
        self.block([x, y + SHIP_UP, z], [0.6, 0.6, 3.6], Mat::Dark);
        for dz in [-1.9f32, 1.9] {
            self.block([x, y + SHIP_UP, z + dz], [0.5, 0.5, 0.2], Mat::Glow);
        }
        // A plinth for the boat to swing over.
        self.block([x, y + 0.2, z], [5.6, 0.4, 2.4], Mat::Pale);
    }
}

/// The boat and its arms, hanging from the axle at the origin.
pub(super) fn ship_mesh(f: &mut Faces) {
    for dz in [-0.75f32, 0.75] {
        f.block([0.0, -ARM / 2.0, dz], [0.25, ARM, 0.2], Mat::Dark);
    }
    let keel = -ARM - 0.3;
    f.block([0.0, keel - 0.35, 0.0], [3.6, 0.5, 1.2], Mat::Dark);
    f.block([0.0, keel + 0.2, 0.0], [5.0, 0.8, 1.7], Mat::Pale);
    // Bow and stern rise, striped.
    for s in [-1.0f32, 1.0] {
        f.block([s * 2.8, keel + 0.5, 0.0], [0.8, 1.4, 1.5], Mat::Leaf);
        f.block([s * 3.1, keel + 1.35, 0.0], [0.4, 0.3, 0.6], Mat::Glow);
    }
    // A row of lamps along both sides.
    for dz in [-0.9f32, 0.9] {
        f.block([0.0, keel + 0.45, dz], [4.0, 0.16, 0.1], Mat::Glow);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reach_covers_the_boat_and_ships_stand_in_tin_carousel() {
        let mut f = Faces { whole: true, ..Faces::default() };
        ship_mesh(&mut f);
        let far = f.front.iter().chain(&f.back).map(|v| v.pos[0].hypot(v.pos[1])).fold(0.0f32, f32::max);
        assert!(far <= REACH && far > REACH - 0.3, "{far}");
        let sides: Vec<f32> = (0..PIECES)
            .flat_map(|p| (count(12).0..count(12).0 + count(12).1).filter_map(move |k| spot(12, p, k).map(|(at, _)| (k, at))))
            .filter(|&(k, at)| ship(12, k, at[0]))
            .map(|(_, at)| at[0].signum())
            .collect();
        println!("{} ships", sides.len());
        assert!((1..=3 * PIECES).contains(&sides.len()), "{} ships beside Tin Carousel's way", sides.len());
        assert!(sides.contains(&-1.0) && sides.contains(&1.0), "ships on both sides");
        assert!(!ship(11, SHIP_K, 30.0) && !ship(12, SHIP_K, FIELD_X + 2.0) && !ship(12, 0, 30.0));
    }

    #[test]
    fn it_turns_on_a_bar_line_and_swings_smoothly() {
        for k in [3, 10] {
            for bar in 0..8 {
                let beat = 4.0 * f64::from(bar);
                // Furthest out, so still for a moment, on every downbeat.
                assert!((swing(beat, k).abs() - SWING).abs() < 1e-4, "k {k} bar {bar}");
                assert!((swing(beat + 0.05, k) - swing(beat, k)).abs() < 2e-3);
            }
            for i in 0..800 {
                let beat = f64::from(i) * 0.05;
                assert!((swing(beat + 0.05, k) - swing(beat, k)).abs() < 0.03);
                assert!(swing(beat, k).abs() <= SWING + 1e-6);
            }
        }
        // Two ships beside each other swing opposite ways.
        assert!((swing(0.0, 3) + swing(0.0, 10)).abs() < 1e-4);
    }
}
