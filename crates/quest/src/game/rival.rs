//! The run being raced, in the world (GAME_DESIGN §4, best pace): its hits as
//! faint lines near the targets, and the lead as lit blocks along the front
//! rim of the platform. Both are for the edge of the eye; the number beside
//! the score stays the exact reading. Off with REDUCE MOTION.

use super::{a, Play, Scene};
use crate::math::QUAT_ID;
use crate::mesh::MeshId;
use crate::platform::PLATFORM_M;
use crate::scenery::beam;

/// How long one of its shots shows.
const SHOT_SECS: f64 = 0.16;
/// Soft, and under the level of the player's own halo.
const SHOT_LEVEL: f32 = 0.32;
const SHOT_HALF_M: f32 = 0.028;
/// The part of the way to the target that is drawn: clear of the player's
/// hands and short of the target. The far half alone is a speck: seen from
/// behind the gun it shrinks to a few pixels beside the target.
const SHOT_SPAN: [f32; 2] = [0.2, 0.91];
/// The player's own best, when nobody else's run is raced.
const OWN: [f32; 3] = [0.75, 0.8, 0.9];

/// A lead of this share of the raced score lights one more block.
const STEPS: [f32; 6] = [0.0, 0.004, 0.01, 0.02, 0.04, 0.08];
/// Against the number's colour: the blocks are large and low in view.
const RIM_DIM: f32 = 0.6;
const BLOCK_M: f32 = 0.2;
const BLOCK_GAP_M: f32 = 0.05;

/// Green ahead, orange behind, gold once the raced score itself is beaten.
pub(super) fn pace_colour(delta: i64, beaten: bool) -> [f32; 4] {
    match delta {
        _ if beaten => [1.0, 0.8, 0.3, 0.9],
        0 => [0.6, 0.65, 0.75, 0.7],
        d if d > 0 => [0.35, 1.0, 0.6, 0.8],
        _ => [1.0, 0.55, 0.3, 0.8],
    }
}

/// Blocks lit for a lead or lag of `delta` on a run worth `total`.
fn blocks(delta: i64, total: u64) -> usize {
    if delta == 0 {
        return 0;
    }
    let share = delta.unsigned_abs() as f32 / total.max(1) as f32;
    STEPS.iter().filter(|&&s| share >= s).count()
}

impl Play {
    /// How many of its shots show at `frame`.
    pub fn rival_shots(&self, frame: i64) -> usize {
        self.pace.as_ref().map_or(0, |p| p.shots(frame, self.rival_life()).len())
    }

    fn rival_life(&self) -> i64 {
        (SHOT_SECS * f64::from(self.rate)) as i64
    }

    pub(super) fn rival_scene(&self, frame: i64, live: f32, scene: &mut Scene) {
        let Some(pace) = self.pace.as_ref().filter(|_| !self.view.reduce_motion && live > 0.0) else { return };
        let head = self.judge.arena.head;
        let life = self.rival_life();
        let colour = self.rival.unwrap_or(OWN);
        for s in pace.shots(frame, life) {
            // In flat steps, the hands a dither apart (`ghost_tone`).
            let fade = crate::ghost_tone::shot(s.from.x >= 0.0, (frame - s.frame) as f32 / life as f32);
            if fade <= 0.0 {
                continue;
            }
            let [from, to] = SHOT_SPAN.map(|k| a(head + s.from + (s.to - s.from) * k));
            beam(scene, a(head), from, to, SHOT_HALF_M, colour, SHOT_LEVEL * fade * live);
        }
        if let Some(d) = pace.delta() {
            rim(scene, d, pace.best_total(), pace.beaten(), live);
        }
    }
}

/// Blocks out from the middle of the front rim: to the right ahead, to the
/// left behind. Level runs light one in the middle.
fn rim(scene: &mut Scene, delta: i64, total: u64, beaten: bool, live: f32) {
    let [r, g, b, level] = pace_colour(delta, beaten).map(|v| v * RIM_DIM);
    let mut block = |x: f32, w: f32| scene.push(MeshId::Cube, [x, 0.012, -PLATFORM_M], [w, 0.024, 0.09], QUAT_ID, [r, g, b, level * live]);
    block(0.0, BLOCK_GAP_M);
    let side = delta.signum() as f32;
    for k in 0..blocks(delta, total) {
        block(side * (BLOCK_GAP_M * 1.5 + BLOCK_M / 2.0 + k as f32 * (BLOCK_M + BLOCK_GAP_M)), BLOCK_M);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::HandPose;
    use pulsefire_core::chart::{Chart, Hand};
    use pulsefire_core::judge::Arena;
    use pulsefire_core::pace::PaceLine;

    #[test]
    fn blocks_step_with_the_lead_and_fit_the_rim() {
        assert_eq!([0, 1, -1, 500, -1_000, 2_000, 4_000, 8_000, 99_999].map(|d| blocks(d, 100_000)), [0, 1, 1, 2, 3, 4, 5, 6, 6]);
        assert_eq!(blocks(5, 0), STEPS.len(), "an empty best is finite");
        for delta in [0, 90_000, -90_000] {
            let mut s = Scene::default();
            rim(&mut s, delta, 100_000, false, 1.0);
            let list = &s.lists[MeshId::Cube as usize];
            assert_eq!(list.len(), 1 + blocks(delta, 100_000));
            for w in list.windows(2) {
                assert!((w[1].pos[0] - w[0].pos[0]).abs() > (w[0].scale[0] + w[1].scale[0]) / 2.0, "blocks stay apart");
            }
            for c in list {
                assert!(c.pos[0].abs() + c.scale[0] / 2.0 < PLATFORM_M);
                assert!(c.pos[0] * delta as f32 >= 0.0, "right ahead, left behind");
            }
        }
    }

    #[test]
    fn the_rivals_shot_shows_after_its_beat_short_of_the_target_and_never_in_calm() {
        let chart = Chart::parse("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\ntap 480 1 any d2\ntap 960 2 any d2").unwrap();
        let play = || Play::with_arena(&chart, 48_000, Arena::default());
        let hand = HandPose { pos: a(Arena::default().head), rot: QUAT_ID, valid: true };
        let mut best = play();
        let (beat, window) = (best.judge.targets()[0].frame, best.judge.windows);
        let target = best.judge.position(&best.judge.targets()[0], beat);
        let d = [target.x - hand.pos[0], target.y - hand.pos[1], target.z - hand.pos[2]];
        best.shoot(beat - 480, Hand::Right, HandPose { rot: crate::math::quat_look(d), ..hand }, 0.0, &mut Vec::new());
        best.update(beat, 0.0, &mut Vec::new());
        let line = PaceLine::of(&best.replay, &chart).unwrap();
        assert!(line.total() > 0);

        let mut p = play();
        p.begin_pace_load();
        p.finish_pace_load(Some((line, Some([1.0, 0.0, 0.0]))));
        let draw = |p: &Play, frame| {
            let mut s = Scene::default();
            p.rival_scene(frame, 1.0, &mut s);
            (s.lists[MeshId::Beam as usize].clone(), s.lists[MeshId::Cube as usize].len())
        };
        assert_eq!(draw(&p, beat - 1).0.len(), 0, "its early shot waits for the beat");
        let (shots, _) = draw(&p, beat);
        assert_eq!(shots.len(), 1);
        assert_eq!(shots[0].color[..3], [1.0, 0.0, 0.0], "in the rival's colour");
        let end = shots[0].pos[2] - shots[0].scale[2] / 2.0;
        assert!(end > target.z + p.judge.radius, "ends at {end}, target at {}", target.z);
        assert_eq!(draw(&p, beat + 48_000).0.len(), 0);

        // It goes out in flat shares of its level, never brighter on the way.
        let life = p.rival_life();
        let mut seen: Vec<f32> = Vec::new();
        for f in beat..beat + life {
            let level = draw(&p, f).0.first().map_or(0.0, |b| b.color[3]);
            assert!(seen.last().is_none_or(|&l| level <= l), "brightened at {}", f - beat);
            if seen.last() != Some(&level) {
                seen.push(level);
            }
        }
        let shares: Vec<f32> = seen.iter().map(|l| l / SHOT_LEVEL).collect();
        assert_eq!(shares.len(), 5, "{shares:?}");
        for (s, want) in shares.iter().zip([1.0, 0.75, 0.5, 0.25, 0.0]) {
            assert!((s - want).abs() < 1e-5, "{shares:?}");
        }

        // From a hand below the eyes the line is long enough to be seen.
        let (eye, gun) = (p.judge.arena.head, pulsefire_core::geom::Vec3 { x: 0.2, y: -0.4, z: -0.3 });
        let angle = |k: f32| {
            let d = gun + (target - (eye + gun)) * k;
            [d.x.atan2(-d.z).to_degrees(), d.y.atan2(-d.z).to_degrees()]
        };
        let [near, far] = SHOT_SPAN.map(angle);
        assert!((near[0] - far[0]).hypot(near[1] - far[1]) > 8.0, "{near:?} to {far:?} degrees");

        p.update(beat + window.good + window.late_grace + 1, 0.1, &mut Vec::new());
        assert!(p.pace_delta().unwrap() < 0);
        assert_eq!(draw(&p, beat + 1).1, 1 + STEPS.len(), "a whole target behind");
        p.view.reduce_motion = true;
        let (shots, rim) = draw(&p, beat);
        assert_eq!((shots.len(), rim), (0, 0));
    }
}
