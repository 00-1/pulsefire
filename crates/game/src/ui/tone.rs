//! The panel face in tone steps, the low-fi way of the land (docs/LOOK.md):
//! a few dark tones of the panel, lit from above and falling off towards the
//! sides, placed between by a 4x4 Bayer pattern at the size of a face patch.
//! The lighter tones lean to the rim's stone, so menus, results and pause
//! take the colour of the arena they float in. Cells never move on the
//! panel, so both eyes see the same pattern.

/// How many tones the face uses.
pub const TONES: usize = 4;

/// The tone of the plain face quad under the patches: cells in this tone
/// draw nothing more.
pub const BASE: usize = 1;

/// The ordered 4x4 Bayer ranks (0..16), as in `shaders/dither.glsl`.
const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// Bayer threshold of cell (`x`, `y`), strictly inside 0..1.
fn threshold(x: i32, y: i32) -> f32 {
    (f32::from(BAYER[y.rem_euclid(4) as usize][x.rem_euclid(4) as usize]) + 0.5) / 16.0
}

/// Light on cell (`x`, `y`) of an `nx` x `ny` face, 0..=1: most along the
/// top, less towards the sides and least at the bottom corners.
fn light(x: i32, y: i32, nx: i32, ny: i32) -> f32 {
    let u = if nx > 1 { 2.0 * x as f32 / (nx - 1) as f32 - 1.0 } else { 0.0 };
    let v = if ny > 1 { y as f32 / (ny - 1) as f32 } else { 0.5 };
    (0.1 + 0.85 * v * (1.0 - 0.35 * u * u)).clamp(0.0, 1.0)
}

/// Tone step (0 darkest .. TONES-1 lightest) of cell (`x`, `y`), counted from
/// the bottom-left of an `nx` x `ny` face: the light, ordered-dithered.
pub fn step(x: i32, y: i32, nx: i32, ny: i32) -> usize {
    let g = light(x, y, nx, ny) * (TONES - 1) as f32;
    ((g + threshold(x, y)).floor() as usize).min(TONES - 1)
}

/// The face's ramp: below the base a darker face, above it the face with a
/// little of the rim's `stone` in it. All stay far darker than any text.
pub fn ramp(face: [f32; 3], stone: [f32; 3]) -> [[f32; 3]; TONES] {
    const DARK: [f32; TONES] = [0.7, 1.0, 1.0, 1.0];
    const STONE: [f32; TONES] = [0.0, 0.0, 0.09, 0.18];
    std::array::from_fn(|k| [0, 1, 2].map(|i| face[i] * DARK[k] + stone[i] * STONE[k]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{Rim, DIM};

    fn luma(c: [f32; 3]) -> f32 {
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    }

    #[test]
    fn the_bayer_ranks_are_ordered_dither() {
        let mut seen = [false; 16];
        for y in 0..4 {
            for x in 0..4 {
                seen[BAYER[y][x] as usize] = true;
            }
        }
        assert!(seen.iter().all(|s| *s), "16 distinct thresholds");
        // Each 2x2 block holds one rank from each quarter of 0..16.
        for (by, bx) in [(0, 0), (0, 2), (2, 0), (2, 2)] {
            let mut q: Vec<u8> = [(0, 0), (0, 1), (1, 0), (1, 1)].iter().map(|(dy, dx)| BAYER[by + dy][bx + dx] / 4).collect();
            q.sort_unstable();
            assert_eq!(q, [0, 1, 2, 3]);
        }
        // Negative cells wrap rather than panic.
        assert_eq!(threshold(-1, -1), threshold(3, 3));
    }

    #[test]
    fn the_face_is_lit_from_above_and_uses_every_tone() {
        let (nx, ny) = (14, 10);
        let mean = |y: i32| (0..nx).map(|x| step(x, y, nx, ny) as f32).sum::<f32>() / nx as f32;
        assert!(mean(ny - 1) > mean(ny / 2) && mean(ny / 2) > mean(0), "{} {} {}", mean(ny - 1), mean(ny / 2), mean(0));
        let mut used = [false; TONES];
        for y in 0..ny {
            for x in 0..nx {
                used[step(x, y, nx, ny)] = true;
                // Dither, not noise: a cell is at most one step from the light.
                let g = light(x, y, nx, ny) * (TONES - 1) as f32;
                assert!((step(x, y, nx, ny) as f32 - g).abs() < 1.0 + 1e-4);
            }
        }
        assert!(used.iter().all(|u| *u), "{used:?}");
        // Sides darker than the middle along the top.
        assert!(light(0, ny - 1, nx, ny) < light(nx / 2, ny - 1, nx, ny));
        // A one-cell face still works.
        assert!(step(0, 0, 1, 1) < TONES);
    }

    #[test]
    fn tones_step_up_and_stay_far_below_the_text_in_every_arena() {
        let face = crate::ui::FACE;
        let mut rims = vec![Rim::default()];
        for spec in pulsefire_audio::song::CATALOGUE {
            for choice in 0..crate::profile::ARENAS.len() {
                let (base, sun) = crate::catalogue::arena_palette(choice, spec.id);
                rims.push(Rim::of(base, sun));
            }
        }
        for rim in rims {
            let r = ramp(face, rim.stone);
            assert_eq!(r[BASE], face, "the plain quad is the base tone");
            for k in 1..TONES {
                assert!(luma(r[k]) > luma(r[k - 1]) * 1.1, "{k}: {:?}", r);
            }
            // The lightest face keeps dim labels at least 5:1 in linear light.
            assert!(luma(DIM) > 5.0 * luma(r[TONES - 1]), "{:?}", r[TONES - 1]);
            assert!(r[TONES - 1].iter().all(|c| *c < 0.1), "{:?}", r[TONES - 1]);
        }
    }

    #[test]
    fn the_panel_face_is_patched_in_its_tones_inside_the_rim() {
        use crate::ui::{slab, PanelPose, DEPTH, FACE, PATCH, Z_PANEL};
        let pose = PanelPose { centre: pulsefire_core::geom::Vec3::ZERO, yaw: 0.0 };
        let (w, h) = (1.4, 0.95);
        let rim = Rim::of([0.30, 0.10, 0.05], [1.0, 0.6, 0.2]);
        let tones = ramp(FACE, rim.stone);
        let mut out = Vec::new();
        slab(&pose, w, h, &rim, &mut out);
        let face = |q: &&crate::ui::Quad| q.size[2] == DEPTH && q.pos[2] > Z_PANEL + 1e-4;
        let patches: Vec<_> = out.iter().filter(face).collect();
        let cells = ((w / PATCH).round() * (h / PATCH).round()) as usize;
        assert!(patches.len() > cells / 3 && patches.len() < cells, "{} of {cells}", patches.len());
        let mut top = 0.0;
        let mut bottom = 0.0;
        for q in &patches {
            let c = [q.colour[0], q.colour[1], q.colour[2]];
            assert!(tones.contains(&c) && c != tones[BASE], "{c:?}");
            assert!(q.pos[0].abs() + q.size[0] * 0.5 <= w * 0.5 + 1e-4 && q.pos[1].abs() + q.size[1] * 0.5 <= h * 0.5 + 1e-4);
            if q.pos[1] > h * 0.25 {
                top += luma(c);
            } else if q.pos[1] < -h * 0.25 {
                bottom += luma(c);
            }
        }
        assert!(top > bottom, "lit from above: {top} vs {bottom}");
    }
}
