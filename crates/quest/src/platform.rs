//! What the player stands on: a still stone platform while the world passes,
//! with a lit rim (a fixed thing in view makes a ride easier on the stomach).
//!
//! The top is paved in the low-fi way of the land (docs/LOOK.md): a few
//! tones of the arena's stone, placed between by a 4x4 Bayer pattern at the
//! scale of a paving slab. Worn lighter where the player stands, darker
//! towards the rim. Slabs never move, so both eyes see the same pattern.

use crate::game::Scene;
use crate::math::QUAT_ID;
use crate::mesh::MeshId;

/// Half the side of the platform, metres.
pub const PLATFORM_M: f32 = 1.8;

/// Slabs per side.
pub const SLABS: u32 = 6;

/// How many tones the paving uses.
pub const TONES: usize = 4;

/// Height of the walking surface (the tops of the slabs), metres.
const TOP: f32 = -0.04;

/// Slab thickness, metres; the deep blocks start below it.
const SLAB_H: f32 = 0.06;

/// The gap between two slabs, metres: a dark joint at slab scale.
const JOINT: f32 = 0.025;

/// The ordered 4x4 Bayer ranks (0..16), as in `shaders/dither.glsl`.
const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// Bayer threshold of slab (`i`, `j`), strictly inside 0..1.
fn threshold(i: u32, j: u32) -> f32 {
    (f32::from(BAYER[(j % 4) as usize][(i % 4) as usize]) + 0.5) / 16.0
}

/// Wear of slab (`i`, `j`), 0..=1: most in the middle, where the player
/// stands, none at the corners.
fn wear(i: u32, j: u32) -> f32 {
    let half = (SLABS as f32 - 1.0) / 2.0;
    let (x, z) = ((i as f32 - half) / half, (j as f32 - half) / half);
    (1.0 - (x * x + z * z).sqrt() / std::f32::consts::SQRT_2).clamp(0.0, 1.0)
}

/// The tone step (0 darkest .. TONES-1 lightest) of slab (`i`, `j`): the
/// wear, ordered-dithered to a few steps.
pub fn tone(i: u32, j: u32) -> usize {
    let g = wear(i, j) * (TONES - 1) as f32;
    ((g + threshold(i, j)).floor() as usize).min(TONES - 1)
}

/// The stone's ramp for an arena colour `c`: greys leaning to the arena,
/// shadows a little bluer, each step clearly apart.
pub fn ramp(c: [f32; 3]) -> [[f32; 3]; TONES] {
    std::array::from_fn(|k| {
        let grey = 0.085 + 0.03 * k as f32;
        let tint = 0.08 + 0.025 * k as f32;
        let cool = 0.012 * (TONES - 1 - k) as f32;
        [grey * 0.7 + tint * c[0], grey * 0.7 + tint * c[1], grey * 0.8 + cool + tint * c[2]]
    })
}

/// Draws the platform in arena colour `c`; `level` is the show's light and
/// `pulse` the backdrop flash, both lighting the rim only.
pub fn draw(scene: &mut Scene, c: [f32; 3], level: f32, pulse: f32) {
    let g = level.min(1.0) * (0.30 + 0.45 * pulse);
    let p = PLATFORM_M;
    for (at, size) in [([0.0, -p], [2.0 * p, 0.07]), ([0.0, p], [2.0 * p, 0.07]), ([-p, 0.0], [0.07, 2.0 * p]), ([p, 0.0], [0.07, 2.0 * p])] {
        scene.push(MeshId::Cube, [at[0], -0.035, at[1]], [size[0], 0.07, size[1]], QUAT_ID, [c[0], c[1], c[2], g]);
    }
    // The paving.
    let tones = ramp(c);
    let side = 2.0 * p / SLABS as f32;
    for j in 0..SLABS {
        for i in 0..SLABS {
            let (x, z) = ((i as f32 + 0.5) * side - p, (j as f32 + 0.5) * side - p);
            let t = tones[tone(i, j)];
            scene.push(MeshId::Cube, [x, TOP - SLAB_H / 2.0, z], [side - JOINT, SLAB_H, side - JOINT], QUAT_ID, [t[0], t[1], t[2], 0.0]);
        }
    }
    // Under it, nine blocks of the darkest stone, thicker in the middle.
    let under = tones[0].map(|v| v * 0.8);
    for k in 0..9u32 {
        let (x, z) = ((k % 3) as f32 - 1.0, (k / 3) as f32 - 1.0);
        let side = 2.0 * p / 3.0;
        let deep = if k == 4 { 1.05 } else { 0.3 + 0.35 * crate::game::hash01(k * 7 + 1) };
        let top = TOP - SLAB_H;
        scene.push(MeshId::Cube, [x * side, top - deep / 2.0, z * side], [side - 0.02, deep, side - 0.02], QUAT_ID, [under[0], under[1], under[2], 0.0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luma(c: [f32; 3]) -> f32 {
        0.3 * c[0] + 0.55 * c[1] + 0.15 * c[2]
    }

    #[test]
    fn bayer_ranks_are_a_permutation_with_every_quad_spread() {
        let mut seen = [false; 16];
        for row in BAYER {
            for r in row {
                assert!(!seen[r as usize], "rank {r} twice");
                seen[r as usize] = true;
            }
        }
        // Each 2x2 block holds one rank from each quarter of 0..16.
        for (by, bx) in [(0, 0), (0, 2), (2, 0), (2, 2)] {
            let mut q: Vec<u8> = [(0, 0), (0, 1), (1, 0), (1, 1)].iter().map(|&(y, x)| BAYER[by + y][bx + x] / 4).collect();
            q.sort_unstable();
            assert_eq!(q, [0, 1, 2, 3]);
        }
    }

    #[test]
    fn paving_uses_every_tone_lightest_in_the_middle() {
        let mut count = [0u32; TONES];
        for j in 0..SLABS {
            for i in 0..SLABS {
                count[tone(i, j)] += 1;
            }
        }
        assert!(count.iter().all(|&n| n > 0), "every tone used: {count:?}");
        let mean = |cells: &[(u32, u32)]| cells.iter().map(|&(i, j)| tone(i, j) as f32).sum::<f32>() / cells.len() as f32;
        let centre = mean(&[(2, 2), (2, 3), (3, 2), (3, 3)]);
        let corners = mean(&[(0, 0), (0, 5), (5, 0), (5, 5)]);
        assert!(centre > corners + 1.5, "worn middle {centre} vs corners {corners}");
        // No slab differs from a neighbour by more than two steps: ordered,
        // not noise.
        for j in 0..SLABS {
            for i in 0..SLABS - 1 {
                assert!(tone(i, j).abs_diff(tone(i + 1, j)) <= 2);
                assert!(tone(j, i).abs_diff(tone(j, i + 1)) <= 2);
            }
        }
    }

    #[test]
    fn ramp_steps_apart_in_every_arena_and_stays_below_targets() {
        for id in pulsefire_game::catalogue::songs().iter().map(|s| s.id) {
            let c = pulsefire_game::catalogue::arena_colour(id);
            let r = ramp(c);
            for k in 1..TONES {
                let (a, b) = (luma(r[k - 1]), luma(r[k]));
                // At least a tenth brighter per step: a visible tone step.
                assert!(b > a * 1.1, "{id}: tone {k} {b} vs {a}");
            }
            // Stone, never a light: the lightest stays well below a lit
            // target face (scene.vert, emissive 1.25 at full colour).
            assert!(r.iter().flatten().all(|&v| v < 0.4), "{id}: {r:?}");
            assert!(luma(r[0]) > 0.04, "{id}: darkest stone stays visible");
        }
    }

    #[test]
    fn platform_keeps_its_size_and_a_flat_walking_surface() {
        let mut scene = Scene::default();
        draw(&mut scene, [0.4, 0.2, 0.6], 1.0, 0.0);
        let cubes = &scene.lists[MeshId::Cube as usize];
        assert_eq!(cubes.len(), 4 + (SLABS * SLABS) as usize + 9);
        let slabs = &cubes[4..4 + (SLABS * SLABS) as usize];
        for s in slabs {
            assert!((s.pos[1] + s.scale[1] / 2.0 - TOP).abs() < 1e-6, "slab tops level");
            assert!(s.pos[0].abs() + s.scale[0] / 2.0 <= PLATFORM_M && s.pos[2].abs() + s.scale[2] / 2.0 <= PLATFORM_M);
            assert_eq!(s.color[3], 0.0, "stone does not glow");
        }
        // Nothing rises above the walking surface except the rim.
        for b in &cubes[4..] {
            assert!(b.pos[1] + b.scale[1] / 2.0 <= TOP + 1e-6);
        }
    }
}
