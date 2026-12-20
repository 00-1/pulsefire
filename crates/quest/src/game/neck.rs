//! Turning the head to aim is not a dodge (GAME_DESIGN §2, Obstacles).
//!
//! The runtime tracks the eyes, which sit in front of and above the neck.
//! Looking 60° to one side moves them 7 cm that way, and looking up at a
//! high target lifts them 3 cm. Judged from the eyes alone, a player who
//! leans clear of a wall and turns to shoot a target on the wall's side
//! can be hit, and one who ducks a beam while looking up can be too.
//!
//! So each head sample has two places: the eyes, and the eyes as they would
//! be on the same neck with the head level and facing ahead. The resting
//! place follows the second, so looking around for a while never moves it.
//! A wall, beam or slug takes whichever of the two is further past its
//! judged edge: turning can no longer cost a dodge, and nothing the eyes
//! alone passed today is hit. The judge and replays are unchanged: the
//! chosen place is the head sample sent and recorded.

use pulsefire_core::geom::{v3, Vec3};
use pulsefire_core::obstacle::Obstacle;

use crate::math::{quat_rotate, Quat};

/// The eyes from the pivot of the neck with the head level, metres: up and
/// forward (-z). Common averages for adults.
const EYE_UP_M: f32 = 0.075;
const EYE_FWD_M: f32 = 0.0805;

/// A tracked head relative to the arena's head origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Head {
    pub eye: Vec3,
    /// The eyes with the head level and facing ahead on the same neck.
    pub level: Vec3,
}

impl Head {
    /// The head at `pos` turned by `rot` (stage space), from `origin`.
    pub(crate) fn new(pos: [f32; 3], rot: Quat, origin: Vec3) -> Head {
        let n = [0.0, EYE_UP_M, -EYE_FWD_M];
        let r = quat_rotate(rot, n);
        let eye = v3(pos[0], pos[1], pos[2]) - origin;
        Head { eye, level: eye + v3(n[0] - r[0], n[1] - r[1], n[2] - r[2]) }
    }

    pub(crate) fn moved(self, by: Vec3) -> Head {
        Head { eye: self.eye + by, level: self.level + by }
    }

    /// Where `o` judges this head: the place further past its edge. With
    /// nothing to pass, the level one.
    pub(crate) fn for_obstacle(&self, o: Option<&Obstacle>) -> Vec3 {
        match o {
            Some(o) if o.margin(self.eye) > o.margin(self.level) => self.eye,
            _ => self.level,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{a, Play};
    use crate::math::{quat_axis_angle, quat_mul, QUAT_ID};
    use pulsefire_audio::song::{find, Song};
    use pulsefire_core::chart::Difficulty;
    use pulsefire_core::judge::Arena;
    use pulsefire_core::obstacle::{Kind, Level};

    const RATE: u32 = 48_000;

    /// Eyes on a neck whose pivot is at `neck` (from the level eyes),
    /// turned `yaw` degrees left and `pitch` degrees up.
    fn eyes(neck: Vec3, yaw: f32, pitch: f32) -> ([f32; 3], Quat) {
        let rot = quat_mul(quat_axis_angle([0.0, 1.0, 0.0], yaw.to_radians()), quat_axis_angle([1.0, 0.0, 0.0], pitch.to_radians()));
        let r = quat_rotate(rot, [0.0, EYE_UP_M, -EYE_FWD_M]);
        (a(neck + v3(r[0], r[1] - EYE_UP_M, r[2] + EYE_FWD_M)), rot)
    }

    #[test]
    fn level_is_where_the_eyes_are_when_looking_ahead() {
        let h = Head::new([0.1, 1.5, 0.2], QUAT_ID, v3(0.0, 1.6, 0.0));
        assert_eq!(h.eye, h.level);
        assert!((h.eye - v3(0.1, -0.1, 0.2)).len() < 1e-6);
        for (yaw, pitch) in [(60.0, 0.0), (-90.0, 0.0), (0.0, 35.0), (0.0, -50.0), (45.0, -30.0)] {
            let (pos, rot) = eyes(v3(0.05, -0.02, 0.0), yaw, pitch);
            let h = Head::new(pos, rot, Vec3::ZERO);
            assert!((h.level - v3(0.05, -0.02, 0.0)).len() < 1e-5, "{yaw} {pitch}: {:?}", h.level);
            assert!((h.eye - h.level).len() > 0.02, "{yaw} {pitch}: the eyes moved");
        }
    }

    #[test]
    fn each_obstacle_takes_the_place_further_past_its_edge() {
        let o = |kind| Obstacle { kind, frame: 0, speed: 1.0, clear: 0.18 };
        // Leaning right with the neck, looking left: the eyes are back towards the wall.
        let h = Head { eye: v3(0.12, 0.0, 0.0), level: v3(0.19, 0.0, 0.0) };
        assert_eq!(h.for_obstacle(Some(&o(Kind::WallLeft))), h.level);
        assert_eq!(h.for_obstacle(Some(&o(Kind::WallRight))), h.eye);
        let up = Head { eye: v3(0.0, -0.15, 0.0), level: v3(0.0, -0.19, 0.0) };
        assert_eq!(up.for_obstacle(Some(&o(Kind::Beam))), up.level);
        assert_eq!(up.for_obstacle(None), up.level);
        assert_eq!(h.moved(v3(0.0, 0.1, 0.0)).level, v3(0.19, 0.1, 0.0));
    }

    /// One run of First Light Normal, at 90 Hz. Between
    /// obstacles the player aims `aside` degrees to the right with the neck still. In
    /// the 0.6 s round each wall or beam the neck moves `by` it, and the head
    /// turns `look(o)` (yaw, pitch). Walls, beams and slugs passed and hit, and the
    /// furthest the resting place got from the start.
    fn run(seated: bool, aside: f32, by: impl Fn(&Obstacle) -> Vec3, look: impl Fn(&Obstacle) -> (f32, f32)) -> (u32, u32, f32) {
        let chart = Song::generate(find("first-light").unwrap()).chart(Difficulty::Normal);
        let mut p = Play::with_arena(&chart, RATE, Arena { obstacles: Level::Full, seated, ..Arena::default() });
        p.set_no_fail(true);
        let list: Vec<Obstacle> = p.judge.obstacles().list().to_vec();
        assert!(list.iter().filter(|o| !o.is_slug()).count() >= 3, "{list:?}");
        let end = list.last().unwrap().frame + i64::from(RATE);
        let (mut cues, mut drift) = (Vec::new(), 0.0f32);
        for i in 0.. {
            let f = i * i64::from(RATE) / 90;
            if f > end {
                break;
            }
            let t = f as f64 / f64::from(RATE);
            let near = list.iter().find(|o| (o.frame - f).abs() < i64::from(RATE) * 6 / 10);
            let (neck, (yaw, pitch)) = near.map_or((Vec3::ZERO, (-aside, 0.0)), |o| (by(o), look(o)));
            let (pos, rot) = eyes(p.judge.arena.head + neck, yaw, pitch);
            p.head_pose_input(f, f, Some((pos, rot)), t, &mut cues);
            p.update(f, t, &mut cues);
            drift = drift.max(p.rest.offset().len());
        }
        (p.score.obstacles_passed, p.score.obstacles_hit, drift)
    }

    /// Towards the wall's or the slug's side, or up at a high target under a beam.
    fn at_the_wall(o: &Obstacle) -> (f32, f32) {
        match o.kind {
            Kind::Beam => (0.0, 35.0),
            _ => (60.0 * o.way_out().x.signum(), 0.0),
        }
    }

    #[test]
    fn a_lean_or_duck_passes_while_looking_at_the_wall_or_up() {
        for seated in [false, true] {
            // Two leans the same way in a row move the resting place up to 2 cm,
            // the turn of the head 7 cm.
            let lean = |o: &Obstacle| o.way_out().norm() * (o.clear + 0.03);
            let (passed, hit, drift) = run(seated, 50.0, lean, at_the_wall);
            assert_eq!(hit, 0, "seated {seated}: the turn cost a dodge ({passed} passed)");
            assert!(passed >= 3, "seated {seated}: {passed}");
            // The leans move it a little; aiming aside between them does not.
            let (_, _, ahead) = run(seated, 0.0, lean, at_the_wall);
            assert!((drift - ahead).abs() < 0.003, "seated {seated}: aiming aside moved the resting place {drift} m, {ahead} m looking ahead");
        }
    }

    #[test]
    fn turning_or_nodding_alone_never_passes() {
        for seated in [false, true] {
            // As far as a head turns towards the open side, and down for beams.
            let away = |o: &Obstacle| match o.kind {
                Kind::Beam => (0.0, -50.0),
                _ => (-90.0 * o.way_out().x.signum(), 0.0),
            };
            let (passed, hit, _) = run(seated, 50.0, |_| Vec3::ZERO, away);
            assert_eq!(passed, 0, "seated {seated}: {hit} hit");
            assert!(hit >= 3);
            // A lean 2 cm short of the edge, eyes ahead.
            let (passed, _, _) = run(seated, 50.0, |o| o.way_out().norm() * (o.clear - 0.02), |_| (0.0, 0.0));
            assert_eq!(passed, 0, "seated {seated}: short");
        }
    }
}
