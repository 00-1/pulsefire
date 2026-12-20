//! REWARDS preview: a target in the pointed-at shell beside the panel, shot
//! again and again with the pointed-at tracer. Drawing only.

use crate::enemies::{self, Stance};
use crate::game::{self, Scene, View};
use crate::mesh::MeshId;
use crate::{math, scenery};
use pulsefire_core::geom::{v3, Vec3};
use pulsefire_game::menu::RewardPreview;
use pulsefire_game::profile::TRACER_COLOURS;

/// Target centre and the shot's origin, in metres from the panel's centre.
const TARGET: Vec3 = v3(1.36, 0.08, 0.0);
const MUZZLE: Vec3 = v3(1.2, -0.42, 0.7);
/// About the size a target has at 1.2 s before its beat.
const SIZE: f32 = 0.12;
/// One loop: the ring closes until `HIT`, the shot fades for `SHOT` (slower
/// than in play, to show its colour), then the target grows back.
const LOOP: f64 = 1.8;
const HIT: f64 = 1.0;
const SHOT: f64 = 0.4;
const GROW: f64 = 0.25;

pub fn draw(scene: &mut Scene, head: [f32; 3], t: f64, r: &RewardPreview, view: &View) {
    let at = |p: Vec3| {
        let w = r.panel.to_world(p);
        [w.x, w.y, w.z]
    };
    let (p, muzzle) = (at(TARGET), at(MUZZLE));
    let run = (t - r.since).max(0.0) + if r.shot_first { HIT } else { 0.0 };
    // REDUCE MOTION: a still target and a steady tracer.
    let ph = if view.reduce_motion { HIT } else { run.rem_euclid(LOOP) };
    // Hands take turns, so the HAND tracer shows both colours.
    let hand = if view.reduce_motion { 1 } else { (run / LOOP) as usize % 2 };
    let c = view.hands[hand].map(|v| v * view.brightness);
    let grown = if ph <= HIT { (ph / GROW).min(1.0) as f32 } else { 0.0 };
    if grown > 0.0 {
        let (size, to_hit) = (SIZE * grown, (HIT - ph) as f32);
        let k = game::core_glow(to_hit);
        scenery::glow(scene, head, p, size * game::HALO_SCALE, c, game::HALO_LEVEL * k, false);
        let species = enemies::common(view.theme, 0);
        let face = math::quat_look([head[0] - p[0], 0.0, head[2] - p[2]]);
        let stance = Stance {
            pos: p,
            face: math::quat_mul(face, math::quat_axis_angle([0.0, 1.0, 0.0], std::f32::consts::PI)),
            size,
            body: c,
            trim: enemies::trim(view.theme, species, view.hands[hand], &view.hands),
            glow: k,
            beat: (!view.reduce_motion).then_some(t * 2.0),
            id: 0,
        };
        game::shell_scene(scene, r.shell as u8, species, &stance, to_hit);
        if to_hit < game::RING_SECS && !view.reduce_motion {
            let s = game::ring_scale(size, to_hit);
            let face = math::quat_look([p[0] - head[0], p[1] - head[1], p[2] - head[2]]);
            scene.push(MeshId::Ring, p, [s, s, 1.0], face, [c[0], c[1], c[2], 1.0 - 0.6 * to_hit / game::RING_SECS]);
        }
    }
    if (HIT..HIT + SHOT).contains(&ph) {
        let tracer = if r.tracer == 0 { view.hands[hand] } else { TRACER_COLOURS[r.tracer].1 };
        game::tracer_scene(scene, head, muzzle, p, ((ph - HIT) / SHOT) as f32, tracer, game::Shine::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_game::ui::PanelPose;

    fn near(sc: &Scene, m: MeshId, at: Vec3) -> usize {
        let at = [at.x, at.y, at.z];
        sc.lists[m as usize].iter().filter(|x| (0..3).all(|k| (x.pos[k] - at[k]).abs() < 1e-3)).count()
    }

    #[test]
    fn shows_the_shell_then_the_shot_in_the_tracer_colour() {
        let panel = PanelPose { centre: v3(0.3, 1.4, -2.0), yaw: 0.4 };
        let p = panel.to_world(TARGET);
        let draw = |t: f64, tracer: usize, shell: usize, calm: bool| {
            let mut sc = Scene::default();
            let view = View { reduce_motion: calm, ..View::default() };
            super::draw(&mut sc, [0.0, 1.6, 0.0], t, &RewardPreview { panel, tracer, shell, blaster: 0, arena: None, since: 0.0, shot_first: false }, &view);
            sc
        };
        let has = |sc: &Scene, c: [f32; 3]| sc.lists[MeshId::Cube as usize].iter().any(|x| x.color[..3] == c);
        let enemies = |sc: &Scene| crate::enemies::bodies(sc).count();
        let mid = HIT * 0.4;
        assert_eq!(enemies(&draw(mid, 0, 0, false)), 1);
        assert_eq!(near(&draw(mid, 0, 1, false), MeshId::Ring, p), 1, "HALO ring, timing ring not yet");
        assert_eq!(draw(mid, 0, 2, false).lists[MeshId::Cube as usize].len(), 4);
        // Shot: the target is gone, the tracer is there, then nothing.
        let ice = TRACER_COLOURS[1].1;
        let shot = draw(HIT + 0.05, 1, 0, false);
        assert!(enemies(&shot) == 0 && has(&shot, ice));
        assert!(draw(HIT + SHOT + 0.05, 1, 0, false).is_empty());
        // HAND takes turns between the two hand colours.
        let v = View::default();
        assert!(has(&draw(HIT + 0.05, 0, 0, false), v.hands[0]) && has(&draw(LOOP + HIT + 0.05, 0, 0, false), v.hands[1]));
        // A row pointed at later starts over: a tracer's with the shot.
        let mut sc = Scene::default();
        let r = RewardPreview { panel, tracer: 1, shell: 0, blaster: 0, arena: None, since: 7.3, shot_first: true };
        super::draw(&mut sc, [0.0, 1.6, 0.0], 7.31, &r, &v);
        assert!(enemies(&sc) == 0 && has(&sc, ice));
        // REDUCE MOTION: the same picture at any time.
        let pic = |t| draw(t, 1, 1, true).lists.iter().flatten().map(|x| (x.pos, x.color)).collect::<Vec<_>>();
        assert!(pic(0.1) == pic(7.77) && has(&draw(0.1, 1, 1, true), ice));
    }
}
