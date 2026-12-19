//! Where the head rests between obstacles (GAME_DESIGN §2, Obstacles).
//!
//! Over a song a standing player drifts. Measured from the place at the
//! start, a lean towards the drift would need less movement and a lean away
//! more. So the head's resting place follows it slowly while nothing is in
//! view, and holds still from the moment a wall or beam appears until it is
//! decided. Walls and beams are drawn, and head samples sent to the judge,
//! relative to that place: the judge and replays are unchanged. It follows
//! the head as if level (`neck`), so aiming aside for a while never moves it.

use pulsefire_core::geom::{v3, Vec3};
use pulsefire_core::obstacle::{Obstacle, VIEW_M};
use pulsefire_core::replay::{head_at, PoseSample};

use super::neck::Head;
use super::Play;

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
    rel: Option<Head>,
}

impl Rest {
    pub(crate) fn offset(&self) -> Vec3 {
        self.offset
    }

    /// The head as `o` judges it (`Head::for_obstacle`), from its resting
    /// place, after the last `follow`; None while untracked.
    pub(crate) fn head(&self, o: Option<&Obstacle>) -> Option<Vec3> {
        self.rel.map(|r| r.moved(-self.offset).for_obstacle(o))
    }

    /// One frame: `rel` is the tracked head relative to the arena's head
    /// origin (None while untracked), `t` seconds, `hold` while an obstacle
    /// is in view or undecided.
    pub(crate) fn follow(&mut self, rel: Option<Head>, t: f64, hold: bool) {
        self.rel = rel;
        let Some(Head { level: rel, .. }) = rel else {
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

impl Play {
    /// The resting place holds from when the next wall or beam comes into
    /// view (at song frame `frame`, as drawn) until it is decided.
    pub(super) fn rest_holds(&self, frame: i64) -> bool {
        self.pending_obstacles().first().is_some_and(|o| o.distance(frame, self.rate) <= VIEW_M)
    }

    /// WATCH: the recorded head moves the resting place as the live head
    /// did, so walls and beams stand where the player saw them and the red
    /// edge goes out where they were clear. Drawing only: the recorded head
    /// samples are judged as they were. `frame` is the song frame drawn;
    /// files without a head track leave the place at the start.
    pub(crate) fn watch_head(&mut self, frame: i64, track: &[PoseSample]) {
        let head = head_at(track, frame, self.rate).map(|s| Head::new([s.pos.x, s.pos.y, s.pos.z], s.rot, self.judge.arena.head));
        let hold = self.rest_holds(frame);
        self.rest.follow(head, frame as f64 / f64::from(self.rate), hold);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(rest: &mut Rest, rel: Vec3, from: f64, secs: f64, hold: bool) {
        let mut t = from;
        while t <= from + secs {
            rest.follow(Some(Head { eye: rel, level: rel }), t, hold);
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
        assert_eq!(r.head(None), None);
        run(&mut r, v3(0.1, 0.0, 0.0), 0.0, 20.0, false);
        let h = v3(0.3, -0.1, 0.2);
        r.follow(Some(Head { eye: h, level: h }), 20.1, true);
        let h = r.head(None).unwrap();
        assert!((h.x - (0.3 - r.offset().x)).abs() < 1e-6 && (h.y + 0.1 - r.offset().y).abs() < 1e-6, "{h:?}");
        r.follow(None, 20.2, true);
        assert_eq!(r.head(None), None, "untracked");
    }

    #[test]
    fn a_stall_or_lost_tracking_cannot_make_it_jump() {
        let mut r = Rest::default();
        let (zero, out) = (Head { eye: Vec3::ZERO, level: Vec3::ZERO }, Head { eye: v3(0.4, 0.0, 0.0), level: v3(0.4, 0.0, 0.0) });
        r.follow(Some(zero), 0.0, false);
        r.follow(Some(out), 30.0, false);
        assert!(r.offset().x < 0.4 * 0.03, "{:?}", r.offset());
        r.follow(None, 31.0, false);
        r.follow(Some(out), 60.0, false);
        assert!(r.offset().x < 0.4 * 0.03, "first frame after tracking returns sets no step");
        // Time going back (a rewind) moves nothing.
        let o = r.offset();
        r.follow(Some(out), 50.0, false);
        assert_eq!(r.offset(), o);
    }
}

#[cfg(test)]
mod watch_tests {
    use super::*;
    use crate::game::{HandPose, Play};
    use crate::math::QUAT_ID;
    use crate::obstacles;
    use pulsefire_audio::song::{find, Song};
    use pulsefire_core::chart::Difficulty;
    use pulsefire_core::judge::Arena;
    use pulsefire_core::obstacle::{Level, Obstacle};
    use pulsefire_core::replay::Replay;

    const RATE: u32 = 48_000;

    /// A standing player who drifts up to 12 cm over the song and leans
    /// clear of every other wall and beam, at 90 Hz. Per obstacle: where the
    /// head rested and whether its edge was out, just before its beat.
    fn live(lean: impl Fn(usize) -> bool) -> (Replay, Vec<Obstacle>, Vec<(Vec3, bool)>) {
        let chart = Song::generate(find("ember-relay").unwrap()).chart(Difficulty::Normal);
        let mut p = Play::with_arena(&chart, RATE, Arena { obstacles: Level::Full, ..Arena::default() });
        p.set_no_fail(true);
        let list: Vec<Obstacle> = p.judge.obstacles().list().iter().copied().filter(|o| !o.is_slug()).collect();
        assert!(list.len() >= 4, "walls and beams to dodge: {}", list.len());
        let end = list.last().unwrap().frame + i64::from(RATE);
        let mut seen = vec![(Vec3::ZERO, false); list.len()];
        let mut cues = Vec::new();
        for i in 0.. {
            let f = i * i64::from(RATE) / 90;
            if f > end {
                break;
            }
            let t = f as f64 / f64::from(RATE);
            let sway = v3(0.12 * (t * 0.04).sin() as f32, 0.04 * (t * 0.03).sin() as f32, 0.0);
            let near = list.iter().position(|o| (o.frame - f).abs() < i64::from(RATE) * 6 / 10);
            let out = near.filter(|&k| lean(k)).map_or(Vec3::ZERO, |k| list[k].way_out());
            let head = HandPose { pos: crate::game::a(p.judge.arena.head + sway + out), rot: QUAT_ID, valid: true };
            p.head_input(f, f, Some(head.pos), t, &mut cues);
            p.update(f, t, &mut cues);
            p.record_pose(f, &[HandPose::default(); 2], &head);
            if let Some(k) = list.iter().position(|o| o.frame > f && o.frame - f <= i64::from(RATE) / 90 + 1) {
                seen[k] = (p.rest.offset(), obstacles::edge_out(&list[k], p.rest.head(Some(&list[k]))) > 0.0);
            }
        }
        (Replay::from_bytes(&p.replay.to_bytes()).unwrap(), list, seen)
    }

    #[test]
    fn watch_rests_the_head_where_it_rested_live() {
        let (saved, list, seen) = live(|k| k % 2 == 0);
        assert!(seen.iter().any(|s| s.0.len() > 0.05), "the head drifted: {seen:?}");
        assert!(seen.iter().enumerate().all(|(k, s)| s.1 == (k % 2 == 0)), "live edge out for the leans only: {seen:?}");
        let chart = Song::generate(find("ember-relay").unwrap()).chart(Difficulty::Normal);
        // Watched at 72 and 120 Hz, from the 50 Hz pose track.
        for hz in [72, 120] {
            let mut w = Play::with_arena(&chart, RATE, saved.arena());
            let (mut next, mut cues) = (0, Vec::new());
            let mut got = vec![None; list.len()];
            for i in 0.. {
                let f = i * i64::from(RATE) / hz;
                if f > list.last().unwrap().frame + i64::from(RATE) {
                    break;
                }
                w.watch(&saved.inputs, &mut next, f, f as f64 / f64::from(RATE), &mut cues);
                w.watch_head(f, &saved.poses);
                if let Some(k) = list.iter().position(|o| o.frame > f && o.frame - f <= i64::from(RATE) / hz + 1) {
                    got[k] = Some((w.rest.offset(), obstacles::edge_out(&list[k], w.rest.head(Some(&list[k]))) > 0.0));
                }
            }
            for (k, (s, g)) in seen.iter().zip(&got).enumerate() {
                let g = g.expect("watched up to the beat");
                assert!((g.0 - s.0).len() < 0.003, "{hz} Hz, obstacle {k}: rested at {:?}, live {:?}", g.0, s.0);
                assert_eq!(g.1, s.1, "{hz} Hz, obstacle {k}: the edge as it was live");
            }
            assert_eq!((w.score.obstacles_passed, w.score.obstacles_hit), (saved.play_back(&chart).unwrap().0.obstacles_passed, saved.play_back(&chart).unwrap().0.obstacles_hit));
        }
    }

    #[test]
    fn watch_without_a_head_track_keeps_the_start() {
        let (mut saved, list, _) = live(|_| true);
        saved.poses.clear();
        let chart = Song::generate(find("ember-relay").unwrap()).chart(Difficulty::Normal);
        let mut w = Play::with_arena(&chart, RATE, saved.arena());
        for f in (0..list[2].frame).step_by(RATE as usize / 90) {
            w.watch_head(f, &saved.poses);
        }
        assert_eq!((w.rest.offset(), w.rest.head(None)), (Vec3::ZERO, None));
    }
}
