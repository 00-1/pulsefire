//! Sky, stars, and the soft lights other scenes use (GAME_DESIGN §6, §9).
//! The land below them is `terrain`.

use crate::game::{hash01, Instance, Scene};
use crate::math;
use crate::mesh::MeshId;

/// Lights of the show stay at least this far from the player, metres.
pub const CLEAR_M: f32 = 10.0;

fn rgba(c: [f32; 3], a: f32) -> [f32; 4] {
    [c[0], c[1], c[2], a]
}

/// Additive soft disc at `p` facing `eye`. `far` skips the distance fog.
pub fn glow(scene: &mut Scene, eye: [f32; 3], p: [f32; 3], radius: f32, colour: [f32; 3], level: f32, far: bool) {
    if level <= 0.0 || radius <= 0.0 {
        return;
    }
    scene.add(MeshId::Glow as usize, disc(eye, p, radius, rgba(colour, level), far));
}

fn disc(eye: [f32; 3], p: [f32; 3], radius: f32, color: [f32; 4], far: bool) -> Instance {
    Instance {
        pos: [p[0], p[1], p[2], 0.0],
        scale: [radius, radius, radius, if far { 1.0 } else { 0.0 }],
        rot: math::quat_look([eye[0] - p[0], eye[1] - p[1], eye[2] - p[2]]),
        color,
    }
}

/// Additive soft strip from `from` to `to`, `half_width` metres to each
/// side, turned about its length to face `eye`.
pub fn beam(scene: &mut Scene, eye: [f32; 3], from: [f32; 3], to: [f32; 3], half_width: f32, colour: [f32; 3], level: f32) {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if len <= 1e-4 || level <= 0.0 {
        return;
    }
    let mid = [from[0] + d[0] * 0.5, from[1] + d[1] * 0.5, from[2] + d[2] * 0.5];
    let q = math::quat_look(d);
    let side = math::cross(d, [eye[0] - mid[0], eye[1] - mid[1], eye[2] - mid[2]]);
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (x, y) = (math::quat_rotate(q, [1.0, 0.0, 0.0]), math::quat_rotate(q, [0.0, 1.0, 0.0]));
    let roll = dot(side, y).atan2(dot(side, x));
    let rot = math::quat_mul(q, math::quat_axis_angle([0.0, 0.0, 1.0], roll));
    scene.push(MeshId::Beam, mid, [half_width, 1.0, len], rot, rgba(colour, level));
}

/// Direction of the beat sun from a standing head (`show::sun`).
const SUN_DIR: [f32; 3] = [0.0, 0.287_35, -0.957_83];
const STARS: usize = 110;

/// Beats in which the weather drifts through its pattern once.
const DRIFT_BEATS: f64 = 96.0;

const AURORA: f32 = 9.0;

/// Whether `weather` has northern lights: they have a pipeline of their own.
pub fn is_aurora(weather: [f32; 4]) -> bool {
    weather[1] == AURORA
}

/// Weather over biome `theme` at `beat`, as `sky.frag` reads it: drift in
/// radians, how much of the sky stays clear (-2..2; `AURORA` for curtains of
/// light instead of clouds), how fine the clouds are across the way (0 is
/// bands from side to side), and brightness.
pub fn weather(theme: u8, beat: f64) -> [f32; 4] {
    let (clear, fine, level) = match theme {
        // Glasswork, Salt Radio: northern lights.
        1 => (AURORA, 0.6, 0.8),
        9 => (AURORA, 1.0, 1.0),
        // Ember Relay: smoke. Copper Circuit: a thunder sky.
        2 => (-0.5, 0.7, 1.0),
        5 => (-0.3, 1.0, 1.0),
        // Static Bloom, Second Wind: fair weather.
        3 => (0.5, 1.3, 0.8),
        10 => (0.3, 1.1, 0.9),
        // Lantern Drift, Moth Parade: thin veils.
        4 => (0.4, 0.3, 0.7),
        8 => (0.6, 0.8, 0.6),
        // Undertow: ripples of the surface.
        6 => (0.0, 2.4, 0.9),
        // Parallax Engine: straight bands.
        7 => (0.2, 0.0, 0.7),
        // Night Courier, Tin Carousel: low cloud.
        11 => (-0.2, 0.9, 0.8),
        12 => (0.1, 0.5, 0.9),
        // First Light: streaks at dawn.
        _ => (0.2, 0.4, 0.8),
    };
    [((beat / DRIFT_BEATS).rem_euclid(1.0) * std::f64::consts::TAU) as f32, clear, fine, level]
}

/// Sky dome and stars. `base`/`sun` are the arena palette, `pulse` the
/// backdrop flash (0 with reduce motion), `level` the sky's brightness and
/// `weather` from [`weather`].
pub fn sky(scene: &mut Scene, base: [f32; 3], sun: [f32; 3], pulse: f32, level: f32, weather: [f32; 4]) {
    scene.push(MeshId::Sky, base, sun, weather, rgba(SUN_DIR, 0.0));
    if let Some(i) = scene.lists[MeshId::Sky as usize].last_mut() {
        i.pos[3] = level;
        i.scale[3] = pulse;
    }
    let tint = sun.map(|v| 0.6 + 0.4 * v);
    for &star in STAR_FIELD.iter() {
        let light = star.color[3] * level;
        if light > 0.0 {
            scene.add(MeshId::Glow as usize, Instance { color: rgba(tint, light), ..star });
        }
    }
}

// Stars always face the same nominal eye. Only tint and level vary.
static STAR_FIELD: std::sync::LazyLock<[Instance; STARS]> = std::sync::LazyLock::new(|| {
    std::array::from_fn(|k| {
        let k = k as u32;
        // Even over azimuth and the sine of elevation, 8 to 80 degrees up.
        let az = hash01(k * 17 + 3) * std::f32::consts::TAU;
        let up = 0.14 + 0.84 * hash01(k * 29 + 11);
        let flat = (1.0 - up * up).sqrt();
        let mag = hash01(k * 41 + 5);
        let p = [60.0 * az.sin() * flat, 1.6 + 60.0 * up, -60.0 * az.cos() * flat];
        // 0.15 to 0.3 degrees: several Quest pixels, so they do not shimmer.
        disc([0.0, 1.6, 0.0], p, 0.16 + 0.16 * mag * mag, rgba([1.; 3], 0.15 + 0.45 * mag * mag), true)
    })
});

#[cfg(test)]
mod tests {
    use super::*;

    const EYE: [f32; 3] = [0.0, 1.6, 0.0];

    #[test]
    fn steady_stars_only_need_relighting() {
        let mut s = Scene::default();
        for level in [1., 0., 0.5] {
            s.clear();
            crate::game::HASH_CALLS.set(0);
            sky(&mut s, [0.; 3], [1.; 3], 0., level, [0.; 4]);
            if level != 1. {
                assert_eq!(crate::game::HASH_CALLS.get(), 0);
            }
            let stars = &s.lists[MeshId::Glow as usize];
            assert_eq!(stars.len(), if level > 0. { STARS } else { 0 });
            for (i, star) in stars.iter().zip(STAR_FIELD.iter()) {
                assert_eq!(i.scale[3], 1.);
                assert_eq!(i.color, [1., 1., 1., star.color[3] * level]);
            }
        }
    }

    #[test]
    fn beams_run_end_to_end_and_turn_their_flat_side_to_the_eye() {
        for (a, b) in [([0.2, 1.2, -0.4], [2.0, 2.5, -7.0]), ([5.0, 0.0, 9.0], [5.0, 8.0, 9.5]), ([1.0, 1.0, 3.0], [1.0, 1.0, 9.0])] {
            let mut s = Scene::default();
            beam(&mut s, EYE, a, b, 0.1, [1.0; 3], 1.0);
            let i = s.lists[MeshId::Beam as usize][0];
            let along = math::quat_rotate(i.rot, [0.0, 0.0, -0.5 * i.scale[2]]);
            let normal = math::quat_rotate(i.rot, [0.0, 1.0, 0.0]);
            let x = math::quat_rotate(i.rot, [1.0, 0.0, 0.0]);
            let mut off = 0.0;
            for k in 0..3 {
                assert!((i.pos[k] + along[k] - b[k]).abs() < 1e-3, "{a:?} {b:?}: ends at {along:?}");
                off += x[k] * (EYE[k] - i.pos[k]);
            }
            assert!(off.abs() < 1e-3, "width axis is square to the line of sight ({off})");
            assert!(normal.iter().all(|v| v.is_finite()));
        }
    }
}
