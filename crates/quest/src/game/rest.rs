//! Where the head rests between obstacles (GAME_DESIGN §2, Obstacles).
//!
//! Over a song a standing player drifts. Measured from the place at the
//! start, a lean towards the drift would need less movement and a lean away
//! more. So the head's resting place follows it slowly while nothing is in
//! view, and holds still from the moment a wall or beam appears until it is
//! decided. Walls and beams are drawn, and head samples sent to the judge,
//! relative to that place: the judge and replays are unchanged.

use pulsefire_core::geom::{v3, Vec3};

/// Seconds for the resting place to cover 63% of the way to the head.
pub(crate) const FOLLOW_SECS: f32 = 4.0;
/// A longer gap between tracked frames (a stall, lost tracking) counts as
/// this long, so the place never jumps.
const MAX_STEP_SECS: f64 = 0.1;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Rest {
    /// From the arena's head origin, metres. Forward is ignored.
    offset: Vec3,
    last_t: Option<f64>,
    /// The tracked head relative to the arena's head origin.
    rel: Option<Vec3>,
}

impl Rest {
    pub(crate) fn offset(&self) -> Vec3 {
        self.offset
    }

    /// The head as the judge measures it, from its resting place, after
    /// the last `follow`; None while untracked.
    pub(crate) fn head(&self) -> Option<Vec3> {
        self.rel.map(|r| r - self.offset)
    }

    /// One frame: `rel` is the tracked head relative to the arena's head
    /// origin (None while untracked), `t` seconds, `hold` while an obstacle
    /// is in view or undecided.
    pub(crate) fn follow(&mut self, rel: Option<Vec3>, t: f64, hold: bool) {
        self.rel = rel;
        let Some(rel) = rel else {
            self.last_t = None;
            return;
        };
        let dt = self.last_t.map_or(0.0, |l| (t - l).clamp(0.0, MAX_STEP_SECS)) as f32;
        self.last_t = Some(t);
        if hold || dt <= 0.0 {
            return;
        }
        let k = 1.0 - (-dt / FOLLOW_SECS).exp();
        self.offset = self.offset + (v3(rel.x, rel.y, 0.0) - self.offset) * k;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(rest: &mut Rest, rel: Vec3, from: f64, secs: f64, hold: bool) {
        let mut t = from;
        while t <= from + secs {
            rest.follow(Some(rel), t, hold);
            t += 1.0 / 90.0;
        }
    }

    #[test]
    fn follows_slow_drift_and_ignores_forward() {
        let mut r = Rest::default();
        run(&mut r, v3(0.1, -0.05, 0.3), 0.0, 20.0, false);
        let o = r.offset();
        assert!((o.x - 0.1).abs() < 0.002 && (o.y + 0.05).abs() < 0.002, "{o:?}");
        assert_eq!(o.z, 0.0);
    }

    #[test]
    fn a_one_second_lean_barely_moves_it() {
        let mut r = Rest::default();
        run(&mut r, v3(0.3, 0.0, 0.0), 0.0, 1.0, false);
        assert!(r.offset().x < 0.3 * 0.25, "{:?}", r.offset());
    }

    #[test]
    fn holds_still_while_an_obstacle_is_in_view() {
        let mut r = Rest::default();
        run(&mut r, v3(0.1, 0.0, 0.0), 0.0, 20.0, false);
        let before = r.offset();
        run(&mut r, v3(-0.3, -0.3, 0.0), 20.0, 5.0, true);
        assert_eq!(r.offset(), before);
    }

    #[test]
    fn the_head_is_measured_from_the_resting_place() {
        let mut r = Rest::default();
        assert_eq!(r.head(), None);
        run(&mut r, v3(0.1, 0.0, 0.0), 0.0, 20.0, false);
        r.follow(Some(v3(0.3, -0.1, 0.2)), 20.1, true);
        let h = r.head().unwrap();
        assert!((h.x - (0.3 - r.offset().x)).abs() < 1e-6 && (h.y + 0.1 - r.offset().y).abs() < 1e-6, "{h:?}");
        r.follow(None, 20.2, true);
        assert_eq!(r.head(), None, "untracked");
    }

    #[test]
    fn a_stall_or_lost_tracking_cannot_make_it_jump() {
        let mut r = Rest::default();
        r.follow(Some(Vec3::ZERO), 0.0, false);
        r.follow(Some(v3(0.4, 0.0, 0.0)), 30.0, false);
        assert!(r.offset().x < 0.4 * 0.03, "{:?}", r.offset());
        r.follow(None, 31.0, false);
        r.follow(Some(v3(0.4, 0.0, 0.0)), 60.0, false);
        assert!(r.offset().x < 0.4 * 0.03, "first frame after tracking returns sets no step");
        // Time going back (a rewind) moves nothing.
        let o = r.offset();
        r.follow(Some(v3(0.4, 0.0, 0.0)), 50.0, false);
        assert_eq!(r.offset(), o);
    }
}
