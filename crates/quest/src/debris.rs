//! Voxel debris and drifting particles (GAME_DESIGN §8, §9), after brickmap's
//! emissive cube particles and Scraped Again's wisps: unlit cubes square to
//! the world, colours that fade in steps, a shape that breaks along its own
//! voxel grid. What only drifts by is a square pixel turned to the player. Drawing only.
//!
//! Everything is a closed-form function of display time or of the beat, so 72,
//! 90 and 120 Hz draw the same picture and a frame allocates nothing.

use crate::game::{hash01, Scene};
use crate::math::{self, QUAT_ID};
use crate::mesh::MeshId;
use crate::show::Show;

/// A body is this many voxels across.
const GRID: i32 = 3;
const CELLS: u32 = (GRID * GRID * GRID) as u32;
const GRAVITY: f32 = 9.8;
/// Air drag (1/s): a burst opens fast, then hangs and falls.
const DRAG: f32 = 4.0;
/// Colours fade in this many steps instead of smoothly (brickmap's palette look).
const STEPS: f32 = 4.0;
/// Longest life of a voxel from a shot.
pub const MAX_SECS: f32 = 0.5;

/// One voxel thrown by a hit.
#[derive(Clone, Copy, Debug)]
pub struct Voxel {
    pos: [f32; 3],
    vel: [f32; 3],
    t0: f64,
    secs: f32,
    size: f32,
    colour: [f32; 3],
}

impl Voxel {
    pub fn live(&self, t: f64) -> bool {
        t - self.t0 < f64::from(self.secs)
    }

    /// Centre `age` seconds after the hit.
    fn at(&self, age: f32) -> [f32; 3] {
        let glide = (1.0 - (-DRAG * age).exp()) / DRAG;
        [
            self.pos[0] + self.vel[0] * glide,
            self.pos[1] + self.vel[1] * glide - 0.5 * GRAVITY * age * age,
            self.pos[2] + self.vel[2] * glide,
        ]
    }

    pub fn draw(&self, t: f64, scene: &mut Scene) {
        let age = (t - self.t0).max(0.0) as f32;
        let k = age / self.secs;
        if k >= 1.0 {
            return;
        }
        // Shrinks to nothing: a solid cube that only dimmed would end black.
        cube(scene, self.at(age), self.size * (1.0 - k * k), self.colour, stepped(1.0 - 0.6 * k));
    }
}

fn stepped(level: f32) -> f32 {
    (level * STEPS).ceil() / STEPS
}

/// An unlit voxel square to the world.
fn cube(scene: &mut Scene, p: [f32; 3], size: f32, c: [f32; 3], level: f32) {
    scene.push(MeshId::Cube, p, [size; 3], QUAT_ID, [c[0] * level, c[1] * level, c[2] * level, 1.0]);
}

/// An unlit square upright at `p`, facing the player's place.
fn pixel(scene: &mut Scene, p: [f32; 3], size: [f32; 2], c: [f32; 3]) {
    let rot = math::quat_axis_angle([0.0, 1.0, 0.0], (-p[0]).atan2(-p[2]));
    scene.push(MeshId::Tile, p, [size[0], size[1], 1.0], rot, [c[0], c[1], c[2], 1.0]);
}

/// Cell `i` of a body, -1..=1 per axis.
fn cell(i: u32) -> [f32; 3] {
    let i = (i % CELLS) as i32;
    [i % GRID, i / GRID % GRID, i / (GRID * GRID)].map(|v| (v - GRID / 2) as f32)
}

/// What broke, and how hard.
#[derive(Clone, Copy, Debug)]
pub struct Burst {
    pub pos: [f32; 3],
    /// Unit direction of the shot: the debris leaves with it, away from the player.
    pub along: [f32; 3],
    /// Radius of the body that broke.
    pub radius: f32,
    /// Two voxels in three take the body's colour, the rest the hot one.
    pub body: [f32; 3],
    pub hot: [f32; 3],
    /// 0..=1.
    pub force: f32,
    pub count: u32,
    pub seed: u32,
}

/// Break a body into `count` voxels of its own grid, at most `cap` in `out`.
pub fn shatter(out: &mut Vec<Voxel>, cap: usize, b: &Burst, t: f64) {
    let pitch = b.radius * 0.55;
    for k in 0..b.count {
        if out.len() >= cap {
            return;
        }
        // 10 and 27 share no factor: every cell once before any repeats.
        let c = cell(b.seed.wrapping_add(k * 10));
        let r = |salt: u32| hash01(b.seed.wrapping_mul(97).wrapping_add(k * 7919) ^ salt);
        // Outwards from the body's centre, a little ragged.
        let dir = math::normalize([c[0] + r(0x11) - 0.5, c[1] + r(0x55) - 0.35, c[2] + r(0xAA) - 0.5]);
        let speed = 2.5 + (2.0 + 3.5 * r(0x1234)) * b.force;
        out.push(Voxel {
            pos: [0, 1, 2].map(|i| b.pos[i] + c[i] * pitch),
            vel: [0, 1, 2].map(|i| dir[i] * speed + b.along[i] * 2.5),
            t0: t,
            secs: MAX_SECS * (0.6 + 0.4 * r(0x77)),
            size: pitch * (0.55 + 0.4 * r(0x99)),
            colour: if k % 3 == 0 { b.hot } else { b.body },
        });
    }
}

/// A missed target crumbling, `k` 0 to 1 through its life: eight grey blocks
/// sink 0.3 m, the lower four first.
pub fn crumble(scene: &mut Scene, p: [f32; 3], radius: f32, colour: [f32; 3], k: f32) {
    let pitch = radius * 0.8;
    for i in 0..8u32 {
        let side = |bit: u32| if (i >> bit) & 1 == 0 { -0.5 } else { 0.5 };
        let (x, y, z) = (side(0), side(1), side(2));
        let open = pitch * (1.0 + 0.5 * k);
        let fall = 0.3 * k * (1.0 - 0.6 * y * (1.0 - k));
        // Uneven, so the blocks tell apart when still close together.
        let c = colour.map(|v| v * (0.7 + 0.5 * hash01(i * 37 + 3)));
        cube(scene, [p[0] + x * open, p[1] + y * pitch - fall, p[2] + z * open], pitch * 0.94 * (1.0 - k * k), c, stepped(1.0 - 0.75 * k));
    }
}

/// The air passes the player with the land.
use crate::terrain::{FLOOR, RIDE_M_PER_BEAT};

/// What drifts through a song's world.
#[derive(Clone, Copy, Debug)]
struct Drift {
    count: u32,
    size: f32,
    /// Height over width (rain and bubbles are not cubes).
    tall: f32,
    /// Metres per beat, upwards.
    rise: f32,
    /// Metres per beat, to the right.
    wind: f32,
    /// Side to side, metres.
    sway: f32,
    /// Share of the accent in the colour, the rest is the arena's.
    accent: f32,
}

/// By `catalogue::theme`.
fn drift(theme: u8) -> Drift {
    let d = Drift { count: 112, size: 0.072, tall: 1.0, rise: 0.0, wind: 0.0, sway: 0.2, accent: 0.5 };
    match theme {
        // Glasswork: ice dust, sinking.
        1 => Drift { rise: -0.15, sway: 0.1, ..d },
        // Ember Relay: embers.
        2 => Drift { count: 140, rise: 0.5, sway: 0.3, accent: 0.7, ..d },
        // Static Bloom: petals.
        3 => Drift { size: 0.096, tall: 0.4, rise: -0.25, wind: 0.2, sway: 0.5, accent: 0.6, ..d },
        // Lantern Drift: sparks from the lanterns.
        4 => Drift { rise: 0.2, sway: 0.4, accent: 0.4, ..d },
        // Copper Circuit: filings.
        5 => Drift { size: 0.056, rise: -0.6, sway: 0.0, ..d },
        // Undertow: bubbles.
        6 => Drift { size: 0.096, rise: 0.4, accent: 0.25, ..d },
        // Parallax Engine: ash.
        7 => Drift { rise: -0.2, wind: -0.2, accent: 0.2, ..d },
        // Moth Parade: moths, hardly travelling, all flutter.
        8 => Drift { count: 84, size: 0.096, tall: 0.5, sway: 0.9, accent: 0.4, ..d },
        // Salt Radio: snow.
        9 => Drift { count: 168, rise: -0.4, wind: 0.15, sway: 0.3, accent: 0.3, ..d },
        // Second Wind: seeds in the wind.
        10 => Drift { rise: 0.05, wind: 0.8, accent: 0.35, ..d },
        // Night Courier: rain.
        11 => Drift { count: 168, size: 0.032, tall: 14.0, rise: -4.0, sway: 0.0, accent: 0.35, ..d },
        // Tin Carousel: confetti.
        12 => Drift { size: 0.096, tall: 0.5, rise: -0.3, sway: 0.4, accent: 0.4, ..d },
        // First Light: dust in the dawn.
        _ => Drift { rise: 0.08, accent: 0.4, ..d },
    }
}

/// Half width, height, and the near and far ends of the drifting air.
const AIR_X: f32 = 11.0;
const AIR_Y: f32 = 12.0;
/// The air's lowest point, over the valley floor.
const AIR_LOW: f32 = -4.0;
const AIR_NEAR: f32 = 4.0;
const AIR_FAR: f32 = -30.0;
/// Nothing drifts closer to the player's path than this, side to side.
pub const AIR_CLEAR: f32 = 2.2;
const WISPS: u32 = 4;
const WISP_POINTS: u32 = 14;

/// Colours and level of the drifting air.
#[derive(Clone, Copy, Debug)]
pub struct Air {
    pub base: [f32; 3],
    pub accent: [f32; 3],
    /// Backdrop pulse, 0..=1 (0 with reduce motion).
    pub pulse: f32,
    /// Brightness; follows the light show.
    pub level: f32,
    /// Share of the motes shown, 0..=1 (MIDNIGHT has fewer). Steady through
    /// a song: motes would pop if it followed the light.
    pub amount: f32,
}

/// `x` wrapped into 0..1, computed in f64 so a long song does not jitter.
fn wrap(x: f64) -> f32 {
    x.rem_euclid(1.0) as f32
}

/// Grown from nothing at both ends of a 0..1 path, so nothing pops.
fn ends(u: f32) -> f32 {
    (u.min(1.0 - u) * 8.0).min(1.0)
}

/// Motes and wisps passing the player. `beat` is held still by reduce motion.
pub fn air(scene: &mut Scene, theme: u8, beat: f64, a: &Air) {
    let d = drift(theme);
    let mix = |k: f32| {
        let c = [0, 1, 2].map(|i| a.base[i] + (a.accent[i] - a.base[i]) * k);
        let grey = (c[0] + c[1] + c[2]) / 3.0;
        // Towards grey: saturated amber and cyan belong to the targets.
        c.map(|v| 0.6 * v + 0.4 * grey)
    };
    let tint = mix(d.accent);
    let level = a.level * (0.45 + 0.25 * a.pulse);
    let length = f64::from(AIR_NEAR - AIR_FAR);
    for k in 0..(d.count as f32 * a.amount) as u32 {
        let r = |salt: u32| hash01(k.wrapping_mul(7919).wrapping_add(salt * 131 + 17));
        let along = wrap(f64::from(r(1)) + beat * RIDE_M_PER_BEAT / length);
        let up = wrap(f64::from(r(2)) + beat * f64::from(d.rise * (0.7 + 0.6 * r(3)) / AIR_Y));
        // Each keeps to its side of the lane the player looks along.
        let side = if k % 2 == 0 { -1.0 } else { 1.0 };
        let wide = AIR_X - AIR_CLEAR - d.sway;
        let across = wrap(f64::from(r(4)) + beat * f64::from(side * d.wind / wide));
        let phase = wrap(beat / 8.0 + f64::from(r(5))) * std::f32::consts::TAU;
        let x = side * (AIR_CLEAR + d.sway * (1.0 + phase.sin()) + across * wide);
        let size = d.size * (0.6 + 0.8 * r(6)) * ends(along) * ends(up) * ends(across);
        if size < 0.002 {
            continue;
        }
        let p = [x, AIR_LOW + up * AIR_Y, AIR_FAR + along * (AIR_NEAR - AIR_FAR)];
        let c = tint.map(|v| v * level * (0.6 + 0.6 * r(7)));
        pixel(scene, p, [size, size * d.tall], c);
    }
    // Wisps: tumbling swarms, brighter at the heart, that keep up with the
    // player for a while.
    let heart = mix(0.6);
    for w in 0..(WISPS as f32 * a.amount).ceil() as u32 {
        let r = |salt: u32| hash01(w.wrapping_mul(6151).wrapping_add(salt * 193 + 5));
        let along = wrap((f64::from(w) + f64::from(r(1))) / f64::from(WISPS) + 0.4 * beat * RIDE_M_PER_BEAT / length);
        let side = if w % 2 == 0 { -1.0 } else { 1.0 };
        let bob = (wrap(beat / 16.0 + f64::from(r(2))) * std::f32::consts::TAU).sin();
        let centre = [side * (6.0 + 3.0 * r(3)), 2.2 + 1.8 * r(4) + 0.4 * bob, AIR_FAR + along * (AIR_NEAR - AIR_FAR)];
        let (sin, cos) = (wrap(beat / 12.0 + f64::from(r(5))) * std::f32::consts::TAU).sin_cos();
        for i in 0..WISP_POINTS {
            let q = |salt: u32| hash01((w * 64 + i).wrapping_mul(4447).wrapping_add(salt * 71)) * 2.0 - 1.0;
            let out = 0.25 + 0.65 * i as f32 / WISP_POINTS as f32;
            let o = math::normalize([q(1), q(2), q(3) + 0.01]).map(|v| v * out);
            let p = [centre[0] + o[0] * cos - o[2] * sin, centre[1] + o[1], centre[2] + o[0] * sin + o[2] * cos];
            let glint = level * (1.1 - 0.6 * i as f32 / WISP_POINTS as f32);
            pixel(scene, p, [0.085 * ends(along); 2], heart.map(|v| v * glint));
        }
    }
}

/// Fountains beside the path, (x, z) to the right; mirrored to the left. All
/// outside the target field.
const FOUNTAINS: [(f32, f32); 3] = [(11.0, -9.0), (15.0, -14.0), (19.0, -19.0)];
const FOUNTAIN_VOXELS: u32 = 10;
/// Beats a fountain lasts, and between one round and the next in a drop.
const FOUNTAIN_BEATS: f32 = 3.0;
const FOUNTAIN_EVERY: f32 = 16.0;

/// Brickmap's ember bursts, thrown up as a drop opens and every four bars of
/// it. None outside drops and with reduce motion (its show has no drop).
pub fn fountains(scene: &mut Scene, show: &Show, colour: [f32; 3], level: f32) {
    let Some(since) = show.drop.filter(|b| *b >= 0.0) else { return };
    let age = since % FOUNTAIN_EVERY;
    let round = (since / FOUNTAIN_EVERY) as u32;
    if level <= 0.0 {
        return;
    }
    for (f, (x, z)) in FOUNTAINS.into_iter().enumerate() {
        for side in [-1.0f32, 1.0] {
            for i in 0..FOUNTAIN_VOXELS {
                let seed = (round * 6 + f as u32 * 2 + u32::from(side > 0.0)) * 64 + i;
                let r = |salt: u32| hash01(seed.wrapping_mul(7919).wrapping_add(salt));
                // Away from the player the pairs follow one another.
                let k = (age - 0.15 * f as f32) / (FOUNTAIN_BEATS * (0.7 + 0.2 * r(1)));
                if !(0.0..1.0).contains(&k) {
                    continue;
                }
                // From the valley to 5 to 11 m over the platform, and back.
                let y = FLOOR + (13.0 + 6.0 * r(2)) * 4.0 * k * (1.0 - k);
                let p = [side * (x + 1.6 * r(3) * k), y, z + (r(4) - 0.5) * 1.6 * k];
                let c = if i % 3 == 0 { colour.map(|v| 0.5 + 0.5 * v) } else { colour };
                cube(scene, p, (0.18 + 0.2 * r(5)) * (1.0 - k * k), c, level * 0.7 * stepped(1.0 - 0.6 * k));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Instance, LEFT_COLOUR, RIGHT_COLOUR};
    use pulsefire_core::chart::cell_angles;
    use pulsefire_game::catalogue;

    const THEMES: u8 = 13;

    fn burst(count: u32) -> Vec<Voxel> {
        let mut v = Vec::new();
        let b = Burst { pos: [0.0, 1.6, -7.0], along: [0.0, 0.0, -1.0], radius: 0.25, body: [0.1, 0.8, 1.0], hot: [1.0; 3], force: 1.0, count, seed: 5 };
        shatter(&mut v, 512, &b, 2.0);
        v
    }

    fn cubes(s: &Scene) -> &[Instance] {
        &s.lists[MeshId::Cube as usize]
    }

    fn pixels(s: &Scene) -> &[Instance] {
        &s.lists[MeshId::Tile as usize]
    }

    fn air_at(theme: u8, beat: f64, amount: f32) -> Scene {
        let mut s = Scene::default();
        air(&mut s, theme, beat, &Air { base: [0.2, 0.3, 0.65], accent: [1.0, 0.35, 0.6], pulse: 1.0, level: 1.0, amount });
        s
    }

    #[test]
    fn a_body_breaks_along_its_own_grid() {
        let v = burst(24);
        assert_eq!(v.len(), 24);
        for (i, a) in v.iter().enumerate() {
            assert!(v[..i].iter().all(|b| b.pos != a.pos), "each voxel from a cell of its own");
            assert!((0..3).all(|k| (a.pos[k] - [0.0, 1.6, -7.0][k]).abs() < 0.25), "inside the body");
        }
        let mut full = v[..10].to_vec();
        shatter(&mut full, 12, &Burst { pos: [0.0; 3], along: [0.0; 3], radius: 0.2, body: [1.0; 3], hot: [1.0; 3], force: 1.0, count: 24, seed: 1 }, 0.0);
        assert_eq!(full.len(), 12, "capped");
    }

    #[test]
    fn debris_opens_never_reaches_the_player_and_is_gone_in_time() {
        let v = burst(24);
        let spread = |t: f64| {
            let mut s = Scene::default();
            v.iter().for_each(|x| x.draw(t, &mut s));
            let c = cubes(&s);
            (c.len(), c.iter().map(|i| i.pos[0].abs()).fold(0.0, f32::max), c.iter().map(|i| i.pos[2]).fold(f32::MIN, f32::max), c.iter().map(|i| i.scale[0]).fold(0.0, f32::max))
        };
        assert!(spread(2.1).1 > spread(2.0).1 + 0.15);
        for i in 0..60 {
            assert!(spread(2.0 + f64::from(i) * 0.01).2 < -5.0, "stays by the target");
        }
        assert!(spread(2.0 + 0.97 * f64::from(MAX_SECS)).3 < 0.03, "shrinks out");
        assert_eq!(spread(2.0 + f64::from(MAX_SECS)).0, 0);
        assert!(v.iter().all(|x| x.live(2.0) && !x.live(2.0 + f64::from(MAX_SECS))));
    }

    #[test]
    fn the_air_moves_smoothly_and_leaves_the_lane_open() {
        for theme in 0..THEMES {
            for beat in [0.0, 3.7, 911.3] {
                let (a, b) = (air_at(theme, beat, 1.0), air_at(theme, beat + 0.01, 1.0));
                assert!(pixels(&a).len() > 60 && a.len() <= 230, "theme {theme}: {}", a.len());
                for i in pixels(&a) {
                    assert!(i.pos[0].abs() + i.scale[0] >= AIR_CLEAR, "theme {theme}: {:?}", i.pos);
                    assert!(i.pos.iter().chain(&i.scale).chain(&i.color).all(|v| v.is_finite()));
                    // Near its size at an end a mote may come or go; a full one has a neighbour.
                    if i.scale[0] > 0.04 {
                        let moved = pixels(&b).iter().map(|j| (0..3).map(|k| (i.pos[k] - j.pos[k]).powi(2)).sum::<f32>()).fold(f32::MAX, f32::min);
                        assert!(moved.sqrt() < 0.15, "theme {theme} beat {beat}: jumped {}", moved.sqrt());
                    }
                }
            }
            assert!(air_at(theme, 1.0, 0.3).len() < air_at(theme, 1.0, 1.0).len() / 2, "MIDNIGHT is thinner");
        }
    }

    #[test]
    fn the_air_is_dimmer_than_a_target_and_never_in_a_hand_colour() {
        for id in pulsefire_audio::song::CATALOGUE.iter().map(|s| s.id) {
            for choice in 0..4 {
                let (base, accent) = catalogue::arena_palette(choice, id);
                let mut s = Scene::default();
                air(&mut s, catalogue::theme(id), 7.3, &Air { base, accent, pulse: 1.0, level: 1.3, amount: 1.0 });
                for i in pixels(&s) {
                    let c = &i.color[..3];
                    let top = c.iter().copied().fold(0.0, f32::max);
                    assert!(top < 0.95, "{id} {choice}: {c:?}");
                    for hand in [LEFT_COLOUR, RIGHT_COLOUR] {
                        // Hue and saturation only: both scaled to the same brightness.
                        let off: f32 = (0..3).map(|k| (c[k] / top - hand[k]).abs()).sum();
                        assert!(off > 0.3, "{id} {choice}: {c:?} is close to {hand:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn fountains_belong_to_drops_and_stay_out_of_the_target_field() {
        let (az, _) = cell_angles(0.0, 4.0, false);
        let draw = |drop: Option<f32>| {
            let mut s = Scene::default();
            fountains(&mut s, &Show { drop, ..Show::default() }, [1.0, 0.5, 0.2], 1.0);
            s
        };
        assert!(draw(None).is_empty());
        assert!(draw(Some(10.0)).is_empty(), "between rounds");
        assert!(draw(Some(1.0)).len() > 40 && draw(Some(17.0)).len() > 40);
        for i in 0..64 {
            for c in cubes(&draw(Some(i as f32 * 0.05))) {
                let a = c.pos[0].atan2(-c.pos[2]).abs().to_degrees();
                assert!(a > az.abs() + 6.0, "{a:.0} degrees at {:?}", c.pos);
            }
        }
    }
}
