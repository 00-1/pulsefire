//! Voxel debris and drifting particles (GAME_DESIGN §8, §9), after brickmap's
//! emissive cube particles and Scraped Again's wisps: unlit cubes square to
//! the world, colours that fade in steps, a shape that breaks along its own
//! voxel grid. What only drifts by is a square pixel turned to the player. Drawing only.
//!
//! Everything is a closed-form function of display time or of the beat, so 72,
//! 90 and 120 Hz draw the same picture and a frame allocates nothing.

use crate::air_tone;
use crate::game::{hash01, Scene};
use crate::math::{self, QUAT_ID};
use crate::mesh::MeshId;
use crate::show::Show;

mod shatter;
pub use shatter::{draw_all, embers, fall_apart, shatter, Burst, Giant, Made, Voxel, MAX_SECS};
mod snap;
pub use snap::{link, snap, Chain, LINKS};
mod blast;
pub use blast::{blast, Mine, VOXELS as MINE_VOXELS};
mod swarm;
pub use swarm::{fliers, scatter, Swarm, VOXELS as SWARM_VOXELS};
mod unravel;
pub use unravel::{joint_u, unravel, width as beam_width, Beam, JOINTS as BEAM_JOINTS, VOXELS as BEAM_VOXELS};
mod flake;
pub use flake::{flake, Joint, FLAKES, SECS as FLAKE_SECS};

/// Colours fade in this many steps instead of smoothly (brickmap's palette look).
const STEPS: f32 = 4.0;

fn stepped(level: f32) -> f32 {
    (level * STEPS).ceil() / STEPS
}

/// An unlit voxel square to the world.
fn cube(scene: &mut Scene, p: [f32; 3], size: f32, c: [f32; 3], level: f32) {
    scene.push(MeshId::Cube, p, [size; 3], QUAT_ID, [c[0] * level, c[1] * level, c[2] * level, 1.0]);
}

/// An unlit square upright at `p`, facing the player's place.
fn pixel(scene: &mut Scene, p: [f32; 3], size: [f32; 2], c: [f32; 3]) {
    // The bisector of +Z and the horizontal eye direction gives
    // sin/cos of half the yaw. Air stays outside AIR_CLEAR, even
    // behind the eye, so these vectors can never be opposite.
    let [x, _, z] = p;
    let w = (x * x + z * z).sqrt() - z;
    let inv = 1.0 / (x * x + w * w).sqrt();
    let rot = [0.0, -x * inv, 0.0, w * inv];
    scene.push(MeshId::Tile, p, [size[0], size[1], 1.0], rot, [c[0], c[1], c[2], 1.0]);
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

// The same motes in every biome, with different motion and colour.
// Build the random coordinates and the wisps' local geometry just once.
const MAX_MOTES: usize = 168;
static MOTES: std::sync::LazyLock<[[f32; 7]; MAX_MOTES]> = std::sync::LazyLock::new(|| {
    std::array::from_fn(|k| std::array::from_fn(|j| hash01(k as u32 * 7919 + (j as u32 + 1) * 131 + 17)))
});
/// Sine and cosine of each mote's own sway phase (its fifth number), so a
/// frame turns one shared phase instead of taking a sine per mote.
static SWAYS: std::sync::LazyLock<[[f32; 2]; MAX_MOTES]> = std::sync::LazyLock::new(|| {
    std::array::from_fn(|k| {
        let (sin, cos) = (MOTES[k][4] * std::f32::consts::TAU).sin_cos();
        [sin, cos]
    })
});

struct Wisp {
    seed: [f32; 5],
    offsets: [[f32; 3]; WISP_POINTS as usize],
}

static SWARMS: std::sync::LazyLock<[Wisp; WISPS as usize]> = std::sync::LazyLock::new(|| {
    std::array::from_fn(|w| Wisp {
        seed: std::array::from_fn(|j| hash01(w as u32 * 6151 + (j as u32 + 1) * 193 + 5)),
        offsets: std::array::from_fn(|i| {
            let q = |salt: u32| hash01((w as u32 * 64 + i as u32) * 4447 + salt * 71) * 2.0 - 1.0;
            let out = 0.25 + 0.65 * i as f32 / WISP_POINTS as f32;
            math::normalize([q(1), q(2), q(3) + 0.01]).map(|v| v * out)
        }),
    })
});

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

#[cfg(test)]
thread_local! {
    static WRAPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `x` wrapped into 0..1, computed in f64 so a long song does not jitter.
fn wrap(x: f64) -> f32 {
    #[cfg(test)]
    WRAPS.set(WRAPS.get() + 1);
    // Unit period: avoid a general floating-point remainder per axis.
    (x - x.floor()) as f32
}

/// Side to side of a mote with its own phase `own` (sine, cosine) at the
/// frame's phase `frame`: `amount * (1 + sin(frame + own))`.
fn swayed(amount: f32, frame: (f32, f32), own: [f32; 2]) -> f32 {
    amount * (1.0 + frame.0 * own[1] + frame.1 * own[0])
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
    let count = (d.count as f32 * a.amount) as usize;
    // The sway's phase is the frame's plus the mote's own: the sine of a sum.
    let (sway_sin, sway_cos) = if d.sway == 0.0 { (0.0, 1.0) } else { (wrap(beat / 8.0) * std::f32::consts::TAU).sin_cos() };
    for (k, (seed, own)) in MOTES.iter().zip(SWAYS.iter()).take(count).enumerate() {
        let r = |salt: usize| seed[salt - 1];
        let along = wrap(f64::from(r(1)) + beat * RIDE_M_PER_BEAT / length);
        let up = wrap(f64::from(r(2)) + beat * f64::from(d.rise * (0.7 + 0.6 * r(3)) / AIR_Y));
        // Each keeps to its side of the lane the player looks along.
        let side = if k % 2 == 0 { -1.0 } else { 1.0 };
        let wide = AIR_X - AIR_CLEAR - d.sway;
        // hash01 already gives a unit coordinate on a still axis.
        let across = if d.wind == 0.0 { r(4) } else {
            wrap(f64::from(r(4)) + beat * f64::from(side * d.wind / wide))
        };
        let size = d.size * (0.6 + 0.8 * r(6)) * ends(along) * ends(up) * ends(across);
        if size < 0.002 {
            continue;
        }
        let sway = swayed(d.sway, (sway_sin, sway_cos), *own);
        let x = side * (AIR_CLEAR + sway + across * wide);
        let p = [x, AIR_LOW + up * AIR_Y, AIR_FAR + along * (AIR_NEAR - AIR_FAR)];
        // Darker in steps with distance (air_tone), so far motes give way to the targets.
        let c = tint.map(|v| v * level * air_tone::mote(along, k, r(7)));
        pixel(scene, p, [size, size * d.tall], c);
    }
    // Wisps: tumbling swarms, brighter at the heart, that keep up with the
    // player for a while.
    let heart = mix(0.6);
    let count = (WISPS as f32 * a.amount).ceil() as usize;
    for (w, swarm) in SWARMS.iter().take(count).enumerate() {
        let r = |salt: usize| swarm.seed[salt - 1];
        let along = wrap((w as f64 + f64::from(r(1))) / f64::from(WISPS) + 0.4 * beat * RIDE_M_PER_BEAT / length);
        let side = if w % 2 == 0 { -1.0 } else { 1.0 };
        let bob = (wrap(beat / 16.0 + f64::from(r(2))) * std::f32::consts::TAU).sin();
        let centre = [side * (6.0 + 3.0 * r(3)), 2.2 + 1.8 * r(4) + 0.4 * bob, AIR_FAR + along * (AIR_NEAR - AIR_FAR)];
        let (sin, cos) = (wrap(beat / 12.0 + f64::from(r(5))) * std::f32::consts::TAU).sin_cos();
        for (i, o) in swarm.offsets.iter().enumerate() {
            let p = [centre[0] + o[0] * cos - o[2] * sin, centre[1] + o[1], centre[2] + o[0] * sin + o[2] * cos];
            let glint = level * 1.1 * air_tone::wisp(i, WISP_POINTS as usize);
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
    fn air_faces_the_eye_through_the_whole_ride() {
        for theme in 0..THEMES {
            for beat in [0., 1.25, 12.5, 911.3] {
                for i in pixels(&air_at(theme, beat, 1.)) {
                    let [x, _, z, _] = i.pos;
                    let old = math::quat_axis_angle([0., 1., 0.], (-x).atan2(-z));
                    for (a, b) in i.rot.into_iter().zip(old) {
                        assert!((a - b).abs() < 1e-6, "{x} {z}: {a} vs {b}");
                    }
                }
            }
        }
    }

    #[test]
    fn air_seed_budget() {
        air_at(9, 0., 1.);
        for theme in 0..THEMES {
            assert!(drift(theme).count as usize <= MAX_MOTES);
            crate::game::HASH_CALLS.set(0);
            air_at(theme, 17., 1.);
            assert_eq!(crate::game::HASH_CALLS.get(), 0);
        }
    }

    #[test]
    fn air_wrap_budget() {
        for theme in 0..THEMES {
            WRAPS.set(0);
            let s = air_at(theme, 911.3, 1.0);
            assert!(!pixels(&s).is_empty());
            // Depth and height for every mote, across only in the wind;
            // the sway turns one phase for them all. Four wisps each wrap
            // three phases.
            let d = drift(theme);
            let limit = d.count as usize * (2 + usize::from(d.wind != 0.0)) + usize::from(d.sway != 0.0) + 12;
            assert!(WRAPS.get() <= limit, "theme {theme}: {} wraps, budget {limit}", WRAPS.get());
        }
    }

    #[test]
    fn the_shared_sway_phase_sways_each_mote_as_its_own_did() {
        // What each mote's sway was before the phase was shared: a sine per mote.
        for beat in [0.0, 3.7, 911.3, 7200.05] {
            let frame = (wrap(beat / 8.0) * std::f32::consts::TAU).sin_cos();
            for (seed, own) in MOTES.iter().zip(SWAYS.iter()) {
                let alone = 0.9 * (1.0 + (wrap(beat / 8.0 + f64::from(seed[4])) * std::f32::consts::TAU).sin());
                let shared = swayed(0.9, frame, *own);
                assert!((alone - shared).abs() < 1e-4, "beat {beat}: {alone} vs {shared}");
            }
        }
    }

    #[test]
    fn unit_wrap_matches_remainder() {
        for n in [-4096., -1., 0., 1., 4096.] {
            for delta in [-1e-10, 0., 1e-10, 0.37] {
                let x = n + delta;
                assert_eq!(wrap(x), x.rem_euclid(1.0) as f32);
            }
        }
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
    fn far_motes_are_drawn_darker_in_steps_than_near_ones() {
        for theme in 0..THEMES {
            let s = air_at(theme, 37.7, 1.0);
            let brightness = |i: &Instance| i.color[..3].iter().copied().fold(0.0, f32::max);
            let (mut far, mut near) = (Vec::new(), Vec::new());
            // Motes only: wisps are drawn last, WISPS * WISP_POINTS of them.
            let motes = &pixels(&s)[..pixels(&s).len() - (WISPS * WISP_POINTS) as usize];
            for i in motes {
                let along = (i.pos[2] - AIR_FAR) / (AIR_NEAR - AIR_FAR);
                if along < 0.2 { far.push(brightness(i)) } else if along > 0.8 { near.push(brightness(i)) }
            }
            let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
            assert!(!far.is_empty() && !near.is_empty(), "theme {theme}");
            assert!(mean(&far) < 0.75 * mean(&near), "theme {theme}: far {} near {}", mean(&far), mean(&near));
            // A few shades, not a smooth spread: four bands times two ranks.
            let mut shades: Vec<u32> = motes.iter().map(|i| (brightness(i) * 1e4).round() as u32).collect();
            shades.sort_unstable();
            shades.dedup();
            assert!(shades.len() <= 8, "theme {theme}: {} shades", shades.len());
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
