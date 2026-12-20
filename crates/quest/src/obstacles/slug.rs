//! Slugs (`pulsefire_core::obstacle`): a shot with a white core, a red shell
//! and a tail, charged for half a second where it is fired from. Drawing only.

use pulsefire_core::geom::{spherical, Vec3};
use pulsefire_core::obstacle::{Kind, Obstacle, SLUG_M};

use super::{EDGE, FADE_M};
use crate::debris::{self, Burst, Voxel};
use crate::game::Scene;
use crate::math::QUAT_ID;
use crate::mesh::MeshId;

const CORE: [f32; 3] = [1.0, 0.92, 0.84];
/// Seconds it gathers before it is fired.
const CHARGE_SECS: f32 = 0.5;
/// Blocks of the shell: the corners of a cube, and how far out they sit.
const SHELL_M: f32 = 0.17;
const TAIL: usize = 4;

/// Every slug charging or in flight at `frame`. `head` is the judge's place
/// for the head, which shots are judged from; `rest` is how far from there
/// it rests now. The path bends by that much, nearly all of it at the end:
/// in the far half, where most are shot, it is where the judge has it, and
/// it still arrives at the player.
#[allow(clippy::too_many_arguments)]
pub(crate) fn scene(scene: &mut Scene, list: &[Obstacle], frame: i64, rate: u32, head: Vec3, rest: Vec3, live: f32, calm: bool) {
    for o in list {
        let Kind::Slug { az, el } = o.kind else { continue };
        let d = o.distance(frame, rate);
        let wait = (d - SLUG_M) / o.speed;
        if wait > CHARGE_SECS {
            break;
        }
        if d < FADE_M.1 || live <= 0.0 {
            continue;
        }
        let dir = spherical(f32::from(az), f32::from(el), 1.0, 0.0).norm();
        let at = |d: f32| {
            let d = d.min(SLUG_M);
            head + dir * d + rest * (1.0 - d / SLUG_M).powi(3)
        };
        // Larger far away, so it is seen leaving. Gone before it fills the view.
        let grow = (1.0 - wait.max(0.0) / CHARGE_SECS) * ((d - FADE_M.1) / (FADE_M.0 - FADE_M.1)).min(1.0) * live * (1.0 + 0.8 * (d / SLUG_M).min(1.0));
        let mut put = |p: Vec3, size: f32, c: [f32; 3]| scene.push(MeshId::Cube, [p.x, p.y, p.z], [size * grow; 3], QUAT_ID, [c[0], c[1], c[2], 1.0]);
        let p = at(d);
        put(p, 0.2, CORE);
        // The shell turns as it flies and closes in while it charges.
        let turn = if calm { 0.0 } else { d * 0.9 };
        let (s, c) = turn.sin_cos();
        let out = SHELL_M * grow * (1.0 + 1.6 * wait.max(0.0) / CHARGE_SECS);
        for k in 0..8 {
            let side = |bit: i32| if (k >> bit) & 1 == 0 { -1.0f32 } else { 1.0 };
            let (x, y) = (side(0), side(1));
            put(p + Vec3 { x: x * c - y * s, y: x * s + y * c, z: side(2) } * out, 0.11, EDGE);
        }
        if wait <= 0.0 {
            for k in 1..=TAIL {
                let back = d + 0.42 * k as f32;
                if back < SLUG_M {
                    let fade = 1.0 - k as f32 / (TAIL + 1) as f32;
                    put(at(back), 0.17 * fade, EDGE.map(|v| v * (0.4 + 0.6 * fade)));
                }
            }
        }
    }
}

/// Shot down: it bursts where it was, away from the player.
pub(crate) fn burst(pos: [f32; 3], head: Vec3, seed: u32, out: &mut Vec<Voxel>, cap: usize, t: f64) {
    let along = (Vec3 { x: pos[0], y: pos[1], z: pos[2] } - head).norm();
    let b = Burst { pos, along: [along.x, along.y, along.z], radius: 0.3, body: EDGE, hot: CORE, made_of: None, force: 0.6, struck: [0.0; 2], hold: 0.0, count: 18, seed };
    debris::shatter(out, cap, &b, t);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Cue, Play};
    use pulsefire_audio::song::{find, Song};
    use pulsefire_audio::synth::{Gunship, Sfx};
    use pulsefire_core::chart::{Difficulty, Hand};
    use pulsefire_core::geom::Ray;
    use pulsefire_core::judge::{Arena, Input, InputKind};
    use pulsefire_core::obstacle::{Level, SLUG_RADIUS_M};

    const RATE: u32 = 48_000;

    fn play() -> (Play, Obstacle) {
        let chart = Song::generate(find("ember-relay").unwrap()).chart(Difficulty::Hard);
        let p = Play::with_arena(&chart, RATE, Arena { obstacles: Level::Full, ..Arena::default() });
        let o = *p.judge.obstacles().list().iter().find(|o| o.is_slug()).unwrap();
        (p, o)
    }

    fn drawn(list: &[Obstacle], frame: i64, rest: Vec3) -> Vec<crate::game::Instance> {
        let mut s = Scene::default();
        scene(&mut s, list, frame, RATE, Arena::default().head, rest, 1.0, false);
        s.lists[MeshId::Cube as usize].clone()
    }

    #[test]
    fn it_is_drawn_where_shots_are_judged_and_ends_at_the_player() {
        let (_, o) = play();
        let head = Arena::default().head;
        let charge = (CHARGE_SECS * RATE as f32) as i64;
        assert!(drawn(&[o], o.fired(RATE) - charge - 480, Vec3::ZERO).is_empty());
        assert_eq!(drawn(&[o], o.fired(RATE) - charge / 2, Vec3::ZERO).len(), 9, "charging, no tail yet");
        let rest = Vec3 { x: 0.2, y: 0.0, z: 0.0 };
        for back in [4_800, 12_000, 24_000, 48_000] {
            let frame = o.frame - back;
            let core = drawn(&[o], frame, Vec3::ZERO)[0].pos;
            let judged = head + o.slug_at(frame, RATE).unwrap();
            assert!((Vec3 { x: core[0], y: core[1], z: core[2] } - judged).len() < 1e-3);
            // For a player who has drifted it bends in, less the further out.
            let bent = drawn(&[o], frame, rest)[0].pos[0] - core[0];
            let left = o.distance(frame, RATE) / SLUG_M;
            assert!((bent - 0.2 * (1.0 - left).powi(3)).abs() < 1e-3);
        }
        // A shot at what is seen counts, for a head 30 cm from its place at
        // the start, whenever one can count at all.
        let far = Vec3 { x: 0.3, y: 0.0, z: 0.0 };
        for frame in (o.fired(RATE)..=o.frame - 4_000).step_by(480) {
            let seen = drawn(&[o], frame, far)[0].pos;
            let judged = head + o.slug_at(frame, RATE).unwrap();
            let off = (Vec3 { x: seen[0], y: seen[1], z: seen[2] } - judged).len();
            let most = if o.distance(frame, RATE) > SLUG_M / 2.0 { 0.04 } else { 0.3 };
            assert!(off < most && most < SLUG_RADIUS_M, "{off} at {frame}");
        }
        // Nothing big in the face, nothing after it has passed.
        let face = drawn(&[o], o.frame - (0.45 / o.speed * RATE as f32) as i64, Vec3::ZERO);
        assert!(face.iter().all(|i| i.scale[0] < 0.03), "{face:?}");
        assert!(drawn(&[o], o.frame + 480, Vec3::ZERO).is_empty());
    }

    #[test]
    fn a_shot_bursts_it_and_it_is_gone() {
        for calm in [false, true] {
            let (mut p, o) = play();
            p.view.reduce_motion = calm;
            p.set_no_fail(true);
            let mut cues = Vec::new();
            let free = |f: i64| !p.judge.targets().iter().any(|t| (t.frame - f).abs() < 8_000);
            let frame = (o.fired(RATE) + 12_000..o.frame - 7_200).step_by(480).find(|&f| free(f)).expect("a spare moment");
            p.update(frame - 480, 1.0, &mut cues);
            let muzzle = Arena::default().head + Vec3 { x: 0.2, y: -0.4, z: -0.3 };
            let dir = Arena::default().head + o.slug_at(frame, RATE).unwrap() - muzzle;
            let before = p.score.obstacles_passed;
            cues.clear();
            p.feed(Input { frame, hand: Hand::Right, kind: InputKind::Press, ray: Ray { origin: muzzle, dir } }, 1.01, &mut cues);
            p.update(frame, 1.01, &mut cues);
            assert_eq!((p.score.obstacles_passed, p.score.stray), (before + 1, 0));
            assert!(cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::SlugPop)), "heard");
            let booms: Vec<f32> = cues.iter().filter_map(|c| match c { Cue::Sfx(s) if s.sfx == Sfx::Gunship(Gunship::Boom) => Some(s.pan), _ => None }).collect();
            assert_eq!(booms.len(), 1, "the gunship is heard breaking");
            assert!(booms[0] * crate::obstacles::pan(&o) > 0.0, "on the side it fired from: {booms:?}");
            assert!(cues.iter().any(|c| matches!(c, Cue::Haptic { hand: 1, .. })), "felt in the hand that shot");
            assert_eq!(p.particles.is_empty(), calm);
            assert!(!p.pending_obstacles().contains(&o));
        }
    }
}
