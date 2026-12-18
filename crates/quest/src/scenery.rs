//! Sky, stars and the per-song arena scenery (GAME_DESIGN §6, §9).
//!
//! Every song has its own skyline around the same floor grid and beat sun:
//! faceted shapes in the song's dark base colour whose edges flash with the
//! kick. Nothing stands within `CLEAR_M` of the player, so scenery is always
//! behind the strike shell (7 m) and the targets stay the brightest thing.
//! Deterministic, allocation-free (lists are pre-reserved) and frozen when
//! the caller holds `beat` still (reduce motion).

use crate::game::{hash01, line, Scene};
use crate::math::{self, Quat, QUAT_ID};
use crate::mesh::MeshId;

/// Scenery stays at least this far from the player, metres.
pub const CLEAR_M: f32 = 10.0;

/// Colours and levels of one frame's scenery.
#[derive(Clone, Copy)]
pub struct Tone {
    /// Dark body colour, accent-tinted edge colour and the accent itself.
    pub body: [f32; 3],
    pub rim: [f32; 3],
    pub accent: [f32; 3],
    /// Musical position, constant with reduce motion.
    pub beat: f32,
    /// Kick flash 0..=1.
    pub kick: f32,
}

fn rgba(c: [f32; 3], a: f32) -> [f32; 4] {
    [c[0], c[1], c[2], a]
}

/// Additive soft disc at `p` facing `eye`. `far` skips the distance fog.
pub fn glow(scene: &mut Scene, eye: [f32; 3], p: [f32; 3], radius: f32, colour: [f32; 3], level: f32, far: bool) {
    if level <= 0.0 || radius <= 0.0 {
        return;
    }
    let rot = math::quat_look([eye[0] - p[0], eye[1] - p[1], eye[2] - p[2]]);
    scene.push(MeshId::Glow, p, [radius; 3], rot, rgba(colour, level));
    if far {
        if let Some(i) = scene.lists[MeshId::Glow as usize].last_mut() {
            i.scale[3] = 1.0;
        }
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

/// Direction of the beat sun from a standing head (rings at 0, 16, -48).
const SUN_DIR: [f32; 3] = [0.0, 0.287_35, -0.957_83];
const STARS: u32 = 110;

/// Sky dome and stars. `base`/`sun` are the arena palette, `pulse` the
/// backdrop flash (0 with reduce motion), `level` the sky's brightness.
pub fn sky(scene: &mut Scene, base: [f32; 3], sun: [f32; 3], pulse: f32, level: f32) {
    scene.push(MeshId::Sky, base, sun, QUAT_ID, rgba(SUN_DIR, 0.0));
    if let Some(i) = scene.lists[MeshId::Sky as usize].last_mut() {
        i.pos[3] = level;
        i.scale[3] = pulse;
    }
    let eye = [0.0, 1.6, 0.0];
    for k in 0..STARS {
        // Even over azimuth and the sine of elevation, 8 to 80 degrees up.
        let az = hash01(k * 17 + 3) * std::f32::consts::TAU;
        let up = 0.14 + 0.84 * hash01(k * 29 + 11);
        let flat = (1.0 - up * up).sqrt();
        let mag = hash01(k * 41 + 5);
        let p = [60.0 * az.sin() * flat, 1.6 + 60.0 * up, -60.0 * az.cos() * flat];
        // 0.15 to 0.3 degrees: several Quest pixels, so they do not shimmer.
        let tint = [0, 1, 2].map(|i| 0.6 + 0.4 * sun[i]);
        glow(scene, eye, p, 0.16 + 0.16 * mag * mag, tint, (0.15 + 0.45 * mag * mag) * level, true);
    }
}

fn spot(k: u32, n: u32, radius: f32) -> (f32, [f32; 2]) {
    // Half-step offset keeps the straight-ahead sightline clear.
    let ang = (k as f32 + 0.5) / n as f32 * std::f32::consts::TAU;
    (ang, [ang.sin() * radius, -ang.cos() * radius])
}

fn yaw(a: f32) -> Quat {
    math::quat_axis_angle([0.0, 1.0, 0.0], a)
}

/// The skyline of `theme` (`catalogue::theme`).
pub fn skyline(scene: &mut Scene, theme: u8, c: &Tone) {
    match theme {
        1 => crystals(scene, c),
        2 => pylons(scene, c),
        3 => blooms(scene, c),
        4 => lanterns(scene, c),
        5 => coils(scene, c),
        6 => ribs(scene, c),
        7 => slabs(scene, c),
        8 => moths(scene, c),
        9 => masts(scene, c),
        10 => turbines(scene, c),
        11 => city(scene, c),
        12 => carousels(scene, c),
        _ => monoliths(scene, c),
    }
}

const EYE: [f32; 3] = [0.0, 1.6, 0.0];

/// First Light: a ring of faceted monoliths.
fn monoliths(scene: &mut Scene, c: &Tone) {
    for k in 0..18 {
        let (ang, [x, z]) = spot(k, 18, 20.0);
        let h = 6.0 + 5.0 * hash01(k * 31 + 7);
        let q = yaw(-ang + 0.3 * hash01(k));
        scene.push(MeshId::Cube, [x, h * 0.5 - 0.5, z], [1.6, h, 1.6], q, rgba(c.body, 0.08 + 0.35 * c.kick * hash01(k * 13 + 1)));
        scene.push(MeshId::Cube, [x, h - 0.4, z], [1.7, 0.06, 1.7], q, rgba(c.rim, 0.5 + 0.5 * c.kick));
    }
}

/// Glasswork: leaning crystal clusters, tips lit by the kick.
fn crystals(scene: &mut Scene, c: &Tone) {
    for k in 0..15 {
        let (ang, [x, z]) = spot(k, 15, 19.0);
        for j in 0..3u32 {
            let s = k * 3 + j;
            let h = (3.0 + 4.5 * hash01(s * 31 + 7)) * if j == 0 { 1.0 } else { 0.55 };
            let w = 0.55 + 0.5 * hash01(s * 7 + 2);
            let (dx, dz) = (2.2 * (hash01(s * 5) - 0.5) * j as f32, 1.6 * (hash01(s * 9) - 0.5) * j as f32);
            let lean = math::quat_axis_angle([ang.cos(), 0.0, ang.sin()], 0.5 * (hash01(s * 11) - 0.5) + 0.12 * j as f32);
            let q = math::quat_mul(lean, yaw(hash01(s) * 3.0));
            let base = [x + dx, h * 0.55, z + dz];
            let lit = 0.10 + 0.4 * c.kick * hash01(s * 13 + 1);
            scene.push(MeshId::Spike, base, [w, h, w], q, rgba(if j == 0 { c.rim.map(|v| v * 0.7) } else { c.body }, lit));
            if j == 0 {
                let tip = math::quat_rotate(q, [0.0, h, 0.0]);
                glow(scene, EYE, [base[0] + tip[0], base[1] + tip[1], base[2] + tip[2]], 1.3, c.accent, 0.25 + 0.5 * c.kick, false);
            }
        }
    }
}

/// Ember Relay: tapered pylons with a molten seam, and rising embers.
fn pylons(scene: &mut Scene, c: &Tone) {
    for k in 0..14 {
        let (ang, [x, z]) = spot(k, 14, 20.0);
        let h = 7.0 + 5.0 * hash01(k * 31 + 7);
        let q = yaw(-ang);
        for (j, (w, y0, y1)) in [(2.2, 0.0, 0.4), (1.6, 0.4, 0.75), (1.0, 0.75, 1.0)].into_iter().enumerate() {
            let lit = 0.04 + 0.05 * j as f32;
            scene.push(MeshId::Cube, [x, h * (y0 + y1) * 0.5, z], [w, h * (y1 - y0), w], q, rgba(c.body, lit));
        }
        // Seam on the face towards the player.
        let s = 1.0 - 1.14 / 20.0;
        let (a, b) = ([x * s, 0.1, z * s], [x * s, h * 0.95, z * s]);
        line(scene, a, b, 0.14, rgba(c.accent, 0.45 + 0.55 * c.kick));
        beam(scene, EYE, a, b, 0.9, c.accent, 0.10 + 0.30 * c.kick);
    }
    for k in 0..40u32 {
        let (ang, rad) = (hash01(k * 3 + 1) * std::f32::consts::TAU, 12.0 + 10.0 * hash01(k * 7 + 2));
        // One climb every 32 beats, each ember at its own phase.
        let u = (c.beat / 32.0 + hash01(k * 11 + 3)).fract();
        let p = [ang.sin() * rad + 0.6 * (u * 12.0 + k as f32).sin(), 12.0 * u, -ang.cos() * rad];
        glow(scene, EYE, p, 0.14, c.accent, 1.6 * u.min(1.0 - u).min(0.25) * 4.0, false);
    }
}

/// Static Bloom: five-petalled flowers that open on the kick.
fn blooms(scene: &mut Scene, c: &Tone) {
    for k in 0..13 {
        let (ang, [x, z]) = spot(k, 13, 18.0);
        let h = 3.5 + 5.0 * hash01(k * 31 + 7);
        let size = 1.2 + 0.7 * hash01(k * 5 + 2);
        let q = yaw(-ang);
        scene.push(MeshId::Cube, [x, h * 0.5, z], [0.12, h, 0.12], q, rgba(c.body, 0.12));
        let open = 1.0 + 0.12 * c.kick;
        for j in 0..5 {
            let a = (j as f32 + hash01(k) * 5.0) / 5.0 * std::f32::consts::TAU;
            let roll = math::quat_mul(q, math::quat_axis_angle([0.0, 0.0, 1.0], a));
            let off = math::quat_rotate(roll, [0.0, size * 0.85 * open, 0.0]);
            let p = [x + off[0], h + off[1], z + off[2]];
            scene.push(MeshId::Gem, p, [size * 0.45, size * 0.8, size * 0.16], roll, rgba(c.body, 0.16 + 0.3 * c.kick));
        }
        let heart = [x * 0.99, h, z * 0.99];
        scene.push(MeshId::Gem, heart, [size * 0.34; 3], q, rgba(c.accent, 0.5 + 0.5 * c.kick));
        glow(scene, EYE, heart, size * 1.9, c.accent, 0.12 + 0.3 * c.kick, false);
    }
}

/// Cosine of the half-width (55 degrees) of the sector holding targets.
const FIELD_COS: f32 = 0.574;
/// Lowest lantern there, as the tangent of its elevation (32 degrees for its
/// centre: its base stays clear of the top row, 26 degrees, as it bobs).
const LANTERN_LOW: f32 = 0.63;

/// Lantern Drift: low hills under slowly bobbing lanterns.
fn lanterns(scene: &mut Scene, c: &Tone) {
    for k in 0..11 {
        let (ang, [x, z]) = spot(k, 11, 30.0);
        let h = 2.5 + 3.0 * hash01(k * 31 + 7);
        scene.push(MeshId::Gem, [x, -0.6, z], [9.0, h, 5.0], yaw(-ang), rgba(c.body, 0.05));
    }
    for k in 0..34u32 {
        let (ang, _) = spot(k, 34, 1.0);
        let rad = 14.0 + 12.0 * hash01(k * 7 + 1);
        // In front they hang above the target field; elsewhere anywhere.
        let low = if ang.cos() > FIELD_COS { LANTERN_LOW } else { 0.05 };
        let up = low + 0.45 * hash01(k * 19 + 5);
        // Bob over 16 beats; held still with reduce motion.
        let bob = ((c.beat / 16.0 + hash01(k * 3)) * std::f32::consts::TAU).sin();
        let p = [ang.sin() * rad, 1.6 + rad * up + 0.35 * bob, -ang.cos() * rad];
        // Tall paper boxes, dimmer than any target: nothing round or ringed
        // that could pass for an amber one.
        let w = 0.5 + 0.3 * hash01(k * 23 + 1);
        let h = w * 1.7;
        let q = yaw(-ang + 0.6 * (hash01(k * 5) - 0.5));
        let lit = 0.20 + 0.22 * c.kick * hash01(k * 13 + 1);
        scene.push(MeshId::Cube, p, [w, h, w], q, rgba(c.accent.map(|v| v * 0.8), lit));
        for dy in [-0.53, 0.53] {
            scene.push(MeshId::Cube, [p[0], p[1] + dy * h, p[2]], [w * 1.15, h * 0.08, w * 1.15], q, rgba(c.body, 0.1));
        }
        glow(scene, EYE, p, w * 2.6, c.accent, 0.22 * lit, false);
    }
}

/// Copper Circuit: stepped towers with coils that light upwards in turn.
fn coils(scene: &mut Scene, c: &Tone) {
    let flat = math::quat_axis_angle([1.0, 0.0, 0.0], std::f32::consts::FRAC_PI_2);
    const COILS: u32 = 4;
    for k in 0..14 {
        let (ang, [x, z]) = spot(k, 14, 19.0);
        let h = 5.0 + 4.0 * hash01(k * 31 + 7);
        let q = yaw(-ang);
        scene.push(MeshId::Cube, [x, h * 0.15, z], [2.4, h * 0.3, 2.4], q, rgba(c.body, 0.05));
        scene.push(MeshId::Cube, [x, h * 0.5, z], [0.9, h, 0.9], q, rgba(c.body, 0.1));
        // One coil per beat, climbing; every coil glints on a kick.
        let lit = (c.beat.floor() as i64 + i64::from(k)).rem_euclid(i64::from(COILS)) as u32;
        for j in 0..COILS {
            let y = h * (0.42 + 0.17 * j as f32);
            let on = if j == lit { 0.45 + 0.55 * c.kick } else { 0.16 + 0.14 * c.kick };
            let r = 1.25 - 0.14 * j as f32;
            for dy in [0.0, 0.09] {
                scene.push(MeshId::Ring, [x, y + dy, z], [r, r, 1.0], flat, rgba(c.accent, on));
            }
        }
        glow(scene, EYE, [x, h * 1.02, z], 1.5, c.accent, 0.12 + 0.35 * c.kick, false);
    }
}

/// Undertow: the ribs of a vast hull; the kick runs down its length.
fn ribs(scene: &mut Scene, c: &Tone) {
    const SEG: usize = 12;
    for k in 0..7 {
        let z = 8.0 - 8.0 * k as f32;
        let (rx, ry) = (12.0 + 0.5 * k as f32, 12.2 + 0.7 * k as f32);
        // Later ribs flash later: a quarter of the decay per rib.
        let lit = c.kick * (1.0 - 0.11 * k as f32);
        let at = |i: usize, s: f32| {
            let a = i as f32 / SEG as f32 * std::f32::consts::PI;
            [a.cos() * rx * s, a.sin() * ry * s - 0.3, z]
        };
        for i in 0..SEG {
            line(scene, at(i, 1.0), at(i + 1, 1.0), 0.55, rgba(c.body, 0.10));
            line(scene, at(i, 0.965), at(i + 1, 0.965), 0.06, rgba(c.accent, 0.22 + 0.78 * lit));
        }
    }
}

/// Parallax Engine: three depths of slabs, alternate ones pumping.
fn slabs(scene: &mut Scene, c: &Tone) {
    for (layer, (n, rad, tall)) in [(10u32, 15.0f32, 4.0f32), (14, 21.0, 8.0), (18, 29.0, 14.0)].into_iter().enumerate() {
        for k in 0..n {
            let (ang, [x, z]) = spot(k, n, rad);
            let s = k + 40 * layer as u32;
            // Alternate slabs ride up over two beats, the others down.
            let way = if k % 2 == 0 { 1.0 } else { -1.0 };
            let ride = 0.35 * way * (c.beat * std::f32::consts::FRAC_PI_2).sin();
            let h = tall * (0.6 + 0.5 * hash01(s * 31 + 7));
            let y = 0.8 + h * 0.5 + ride;
            let w = 1.1 + 0.5 * layer as f32;
            let q = yaw(-ang);
            scene.push(MeshId::Cube, [x, y, z], [w, h, 0.35], q, rgba(c.body, 0.05 + 0.2 * c.kick * hash01(s * 13 + 1)));
            for dy in [-0.5, 0.5] {
                scene.push(MeshId::Cube, [x, y + dy * h, z], [w + 0.08, 0.07, 0.43], q, rgba(c.accent, 0.35 + 0.65 * c.kick));
            }
        }
    }
}

/// Moth Parade: tall street lamps, each circled by flapping moths.
fn moths(scene: &mut Scene, c: &Tone) {
    const LAMPS: u32 = 12;
    for k in 0..LAMPS {
        let (ang, [x, z]) = spot(k, LAMPS, 19.0);
        // Heads hang above the target field (26 degrees is 10.9 m here).
        let h = 12.5 + 2.5 * hash01(k * 31 + 7);
        let q = yaw(-ang);
        scene.push(MeshId::Cube, [x, h * 0.5, z], [0.22, h, 0.22], q, rgba(c.body, 0.12));
        scene.push(MeshId::Cube, [x, 0.3, z], [0.9, 0.6, 0.9], q, rgba(c.body, 0.08));
        let head = [x, h + 0.5, z];
        scene.push(MeshId::Spike, head, [0.55, 0.8, 0.55], q, rgba(c.accent.map(|v| v * 0.8), 0.25 + 0.45 * c.kick));
        glow(scene, EYE, head, 2.4, c.accent, 0.14 + 0.26 * c.kick, false);
        for j in 0..3u32 {
            let s = k * 3 + j;
            // Once round the lamp every 16 beats, half of them the other way.
            let way = if s % 2 == 0 { 1.0 } else { -1.0 };
            let turn = way * (c.beat / 16.0 + hash01(s * 17 + 4)) * std::f32::consts::TAU;
            let r = 1.5 + 1.1 * hash01(s * 5 + 3);
            let lift = 0.9 * (hash01(s * 7 + 6) - 0.5) + 0.25 * (turn * 3.0).sin();
            let p = [head[0] + r * turn.sin(), head[1] + lift, head[2] + r * turn.cos()];
            let body = yaw(turn + if way > 0.0 { 0.0 } else { std::f32::consts::PI });
            // Two flaps a beat.
            let flap = 0.5 + 0.45 * (c.beat * 2.0 * std::f32::consts::TAU + s as f32).sin();
            for side in [-1.0f32, 1.0] {
                let up = math::quat_mul(body, math::quat_axis_angle([0.0, 0.0, 1.0], side * flap));
                // Swept back, so a pair reads as a moth and not as two dots.
                let wing = math::quat_mul(up, math::quat_axis_angle([0.0, 1.0, 0.0], side * 0.5));
                let off = math::quat_rotate(wing, [side * 0.46, 0.0, 0.0]);
                scene.push(MeshId::Gem, [p[0] + off[0], p[1] + off[1], p[2] + off[2]], [0.5, 0.03, 0.2], wing, rgba(c.rim, 0.25 + 0.35 * c.kick));
            }
        }
    }
}

/// Salt Radio: lattice masts whose tops send flat rings up into the sky.
fn masts(scene: &mut Scene, c: &Tone) {
    let flat = math::quat_axis_angle([1.0, 0.0, 0.0], std::f32::consts::FRAC_PI_2);
    const MASTS: u32 = 10;
    const FLOORS: u32 = 5;
    for k in 0..MASTS {
        let (ang, [x, z]) = spot(k, MASTS, 22.0);
        let h = 13.0 + 3.0 * hash01(k * 31 + 7);
        let (tx, tz) = (ang.cos(), ang.sin());
        // A leg to each side, meeting at the top, with rungs and braces.
        let at = |side: f32, u: f32| {
            let w = side * 1.5 * (1.0 - u);
            [x + tx * w, h * u, z + tz * w]
        };
        for side in [-1.0, 1.0] {
            line(scene, at(side, 0.0), at(side, 1.0), 0.16, rgba(c.body, 0.16));
        }
        for j in 0..FLOORS {
            let (u, v) = (j as f32 / FLOORS as f32, (j + 1) as f32 / FLOORS as f32);
            let side = if j % 2 == 0 { 1.0 } else { -1.0 };
            line(scene, at(side, u), at(-side, v), 0.09, rgba(c.body, 0.14));
            // The kick climbs the mast floor by floor, fading.
            line(scene, at(-1.0, v), at(1.0, v), 0.1, rgba(c.rim, 0.2 + 0.6 * c.kick * (1.0 - 0.12 * j as f32)));
        }
        scene.push(MeshId::Cube, [x, h + 0.9, z], [0.08, 1.8, 0.08], yaw(-ang), rgba(c.accent, 0.3 + 0.6 * c.kick));
        // Level rings, seen edge on: nothing like a target's timing ring.
        for j in 0..3u32 {
            let u = (c.beat / 8.0 + (j as f32 + hash01(k * 3 + 2)) / 3.0).fract();
            let r = 0.4 + 2.8 * u;
            scene.push(MeshId::Ring, [x, h + 1.8 + 2.2 * u, z], [r, r, 1.0], flat, rgba(c.accent.map(|v| v * (1.0 - u)), 0.45 * (1.0 - u)));
        }
    }
}

/// Second Wind: wind turbines that turn with the beat, so they speed up
/// when the song does, over low hills.
fn turbines(scene: &mut Scene, c: &Tone) {
    for k in 0..9 {
        let (ang, [x, z]) = spot(k, 9, 31.0);
        let h = 2.0 + 2.5 * hash01(k * 37 + 5);
        scene.push(MeshId::Gem, [x, -0.6, z], [10.0, h, 5.0], yaw(-ang), rgba(c.body, 0.05));
    }
    const TURBINES: u32 = 11;
    for k in 0..TURBINES {
        let (ang, [x, z]) = spot(k, TURBINES, 21.0 + 3.0 * hash01(k * 11 + 3));
        let h = 9.5 + 4.0 * hash01(k * 31 + 7);
        let q = yaw(-ang);
        scene.push(MeshId::Cube, [x, h * 0.5, z], [0.4, h, 0.4], q, rgba(c.body, 0.13));
        // The rotor stands a little in front of its tower.
        let s = 1.0 - 0.5 / 21.0;
        let hub = [x * s, h, z * s];
        scene.push(MeshId::Cube, hub, [0.55, 0.55, 0.9], q, rgba(c.body, 0.2));
        // A third of a turn, one blade to the next, every four beats.
        let spin = (c.beat / 12.0 + hash01(k * 13 + 1)) * std::f32::consts::TAU;
        for j in 0..3 {
            let a = spin + j as f32 * std::f32::consts::TAU / 3.0;
            let roll = math::quat_mul(q, math::quat_axis_angle([0.0, 0.0, 1.0], a));
            let mid = math::quat_rotate(roll, [0.0, 2.1, 0.0]);
            let tip = math::quat_rotate(roll, [0.0, 3.9, 0.0]);
            scene.push(MeshId::Cube, [hub[0] + mid[0], hub[1] + mid[1], hub[2] + mid[2]], [0.3, 4.2, 0.08], roll, rgba(c.rim.map(|v| v * 0.8), 0.14 + 0.2 * c.kick));
            scene.push(MeshId::Cube, [hub[0] + tip[0], hub[1] + tip[1], hub[2] + tip[2]], [0.32, 0.6, 0.1], roll, rgba(c.accent, 0.3 + 0.6 * c.kick));
        }
    }
}

/// Night Courier: a city whose lit floors climb with the beat, and couriers'
/// light trails along the streets.
fn city(scene: &mut Scene, c: &Tone) {
    const FLOORS: u32 = 6;
    for k in 0..20 {
        let (ang, [x, z]) = spot(k, 20, 18.0 + 7.0 * hash01(k * 11 + 3));
        let h = 6.0 + 8.0 * hash01(k * 31 + 7);
        let (w, d) = (2.2 + 1.2 * hash01(k * 5 + 2), 1.6);
        let q = yaw(-ang);
        scene.push(MeshId::Cube, [x, h * 0.5, z], [w, h, d], q, rgba(c.body, 0.05));
        let lit = (c.beat.floor() as i64 + i64::from(k) * 5).rem_euclid(i64::from(FLOORS)) as u32;
        for j in 0..FLOORS {
            // Dark windows here and there.
            if hash01(k * 41 + j * 7) < 0.25 {
                continue;
            }
            let y = h * (0.14 + 0.15 * j as f32);
            let (col, on) = if j == lit { (c.accent, 0.35 + 0.65 * c.kick) } else { (c.rim, 0.10 + 0.15 * c.kick) };
            let part = 0.45 + 0.5 * hash01(k * 3 + j * 19);
            scene.push(MeshId::Cube, [x, y, z], [w * part, h * 0.035, d + 0.06], q, rgba(col, on));
        }
    }
    for k in 0..6u32 {
        // Half a lap of the block every 32 beats, low and far: no sense of
        // moving oneself.
        let way = if k % 2 == 0 { 1.0 } else { -1.0 };
        let a = way * (c.beat / 64.0 + k as f32 / 6.0) * std::f32::consts::TAU;
        let r = 14.0 + 0.6 * k as f32;
        let at = |a: f32| [a.sin() * r, 0.35, -a.cos() * r];
        beam(scene, EYE, at(a), at(a + 0.22), 0.16, c.accent, 0.45 + 0.4 * c.kick);
    }
}

/// Tin Carousel: merry-go-rounds whose mounts rise one after another, three
/// to a beat's thirds.
fn carousels(scene: &mut Scene, c: &Tone) {
    const RIDES: u32 = 9;
    const MOUNTS: u32 = 6;
    for k in 0..RIDES {
        let (ang, [x, z]) = spot(k, RIDES, 21.0 + 3.0 * hash01(k * 11 + 3));
        let h = 6.5 + 3.5 * hash01(k * 31 + 7);
        let r = 2.6;
        scene.push(MeshId::Cube, [x, h * 0.5, z], [0.5, h, 0.5], yaw(-ang), rgba(c.body, 0.12));
        scene.push(MeshId::Spike, [x, h + 0.9, z], [r * 1.1, 1.8, r * 1.1], yaw(-ang), rgba(c.body, 0.16 + 0.2 * c.kick));
        scene.push(MeshId::Cube, [x, h + 2.2, z], [0.12, 1.4, 0.12], yaw(-ang), rgba(c.accent, 0.35 + 0.6 * c.kick));
        // Once round every 24 beats, neighbours opposite ways.
        let way = if k % 2 == 0 { 1.0 } else { -1.0 };
        let turn = way * (c.beat / 24.0 + hash01(k * 13 + 1)) * std::f32::consts::TAU;
        for j in 0..MOUNTS {
            let a = turn + j as f32 / MOUNTS as f32 * std::f32::consts::TAU;
            let q = yaw(-a);
            let (px, pz) = (x + r * a.sin(), z - r * a.cos());
            // Two beats up and down; each mount a third of a beat behind.
            let lift = ((c.beat / 2.0 - j as f32 / 6.0) * std::f32::consts::TAU).sin();
            let y = h * 0.45 + 0.7 * lift;
            scene.push(MeshId::Cube, [px, h * 0.5, pz], [0.07, h, 0.07], q, rgba(c.rim, 0.12 + 0.15 * c.kick));
            // A horse of three boxes: nothing round, they ride at target height.
            let coat = rgba(c.body.map(|v| v * 1.3), 0.12 + 0.2 * c.kick);
            for (at, size, tip) in [([0.0, 0.0], [1.1, 0.34, 0.26], 0.0), ([0.55, 0.36], [0.24, 0.7, 0.2], -0.5), ([0.86, 0.62], [0.46, 0.2, 0.18], -0.4)] {
                let (fx, fz) = (a.cos() * at[0] * way, a.sin() * at[0] * way);
                let rot = math::quat_mul(q, math::quat_axis_angle([0.0, 0.0, 1.0], tip * way));
                scene.push(MeshId::Cube, [px + fx, y + at[1], pz + fz], size, rot, coat);
            }
            // Canopy and floor edges between the poles.
            let mid = a + std::f32::consts::PI / MOUNTS as f32;
            let d = r * (std::f32::consts::PI / MOUNTS as f32).cos();
            let (ex, ez) = (x + d * mid.sin(), z - d * mid.cos());
            let lit = (c.beat.floor() as i64).rem_euclid(2) as u32 == j % 2;
            let edge = if lit { rgba(c.accent, 0.25 + 0.6 * c.kick) } else { rgba(c.rim, 0.2 + 0.2 * c.kick) };
            scene.push(MeshId::Cube, [ex, h, ez], [r, 0.22, 0.08], yaw(-mid), edge);
            scene.push(MeshId::Cube, [ex, 0.3, ez], [r, 0.3, 0.08], yaw(-mid), rgba(c.body, 0.12));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::SCENE_RESERVE;

    const THEMES: u8 = 13;

    fn draw(theme: u8, beat: f32, kick: f32) -> Scene {
        let mut s = Scene::default();
        let tone = Tone { body: [0.15, 0.22, 0.5], rim: [0.5, 0.4, 0.6], accent: [1.0, 0.35, 0.6], beat, kick };
        sky(&mut s, tone.body, tone.accent, kick, 1.0);
        skyline(&mut s, theme, &tone);
        s
    }

    #[test]
    fn every_theme_stays_clear_of_the_player_and_within_budget() {
        for theme in 0..THEMES {
            for beat in [0.0, 0.7, 13.2, 500.5] {
                let s = draw(theme, beat, 1.0);
                for (m, list) in s.lists.iter().enumerate() {
                    assert!(list.len() <= SCENE_RESERVE / 2, "theme {theme} mesh {m}: {}", list.len());
                    if m == MeshId::Sky as usize {
                        assert_eq!(list.len(), 1);
                        continue;
                    }
                    for i in list {
                        assert!(i.pos.iter().chain(&i.scale).chain(&i.rot).chain(&i.color).all(|v| v.is_finite()));
                        // Ribs pass overhead and to the sides: distance from the eye.
                        let d = (i.pos[0].powi(2) + (i.pos[1] - 1.6).powi(2) + i.pos[2].powi(2)).sqrt();
                        assert!(d >= CLEAR_M, "theme {theme} mesh {m}: {d:.1} m away at {:?}", i.pos);
                    }
                }
            }
        }
    }

    #[test]
    fn themes_differ_and_flash_with_the_kick_but_hold_still_with_the_beat() {
        let shapes = |s: &Scene| s.lists.iter().map(Vec::len).collect::<Vec<_>>();
        let light = |s: &Scene| s.lists.iter().flatten().map(|i| i.color[3]).sum::<f32>();
        for theme in 0..THEMES {
            assert!(light(&draw(theme, 1.0, 1.0)) > light(&draw(theme, 1.0, 0.0)) + 1.0, "theme {theme}");
            assert_eq!(draw(theme, 0.0, 0.0).lists, draw(theme, 0.0, 0.0).lists);
            for other in 0..theme {
                assert_ne!(shapes(&draw(theme, 0.0, 0.0)), shapes(&draw(other, 0.0, 0.0)), "{theme} vs {other}");
            }
        }
    }

    #[test]
    fn lanterns_hang_above_the_target_field() {
        use pulsefire_core::chart::cell_angles;
        // The whole grid: columns a-g, rows 1-4, standing.
        let (left, top) = cell_angles(0.0, 4.0, false);
        assert!(left.abs().to_radians().cos() > FIELD_COS, "sector covers column a ({left})");
        for beat in 0..16 {
            let s = draw(4, beat as f32, 1.0);
            let boxes = s.lists[MeshId::Cube as usize].iter().filter(|i| i.scale[1] > i.scale[0]);
            let mut ahead = 0;
            for i in boxes {
                let flat = (i.pos[0].powi(2) + i.pos[2].powi(2)).sqrt();
                if -i.pos[2] / flat > FIELD_COS {
                    ahead += 1;
                    let low = ((i.pos[1] - i.scale[1] * 0.6 - 1.6) / flat).atan().to_degrees();
                    assert!(low > top + 2.0, "lantern at {low:.1} deg, top row {top:.1}");
                }
            }
            assert!(ahead >= 6, "still a sky full of lanterns ({ahead})");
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
