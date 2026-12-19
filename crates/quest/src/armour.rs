//! Armour plates on an armoured target (GAME_DESIGN §2): one voxel plate
//! above the body per hit still owed after the next one, so a target that
//! needs three shots shows two plates, then one, then the bare shell. Plates
//! sit above and below the body, clear of the left/right notch, and take the
//! target's hand colour, darker, so the hand cue is unchanged. Drawing only.

use crate::game::Scene;
use crate::math::{self, Quat};
use crate::mesh::MeshId;

/// Plate colour relative to the hand colour: steel over the glowing core.
const PLATE_SHADE: f32 = 0.7;
/// Plate emissive level: lit mostly by the scene, a little self-lit.
const PLATE_GLOW: f32 = 0.6;
/// Distance of a plate's centre from the body centre, in body sizes.
const PLATE_OFFSET: f32 = 1.55;
/// Plates bob this far (body sizes) on the beat, so they read as loose.
const PLATE_BOB: f32 = 0.08;

/// Push `plates` plates around a body at `p` of `size`, facing the player
/// through `face`. `beat` is the song's beat phase (0 with reduce motion).
pub fn armour_scene(scene: &mut Scene, p: [f32; 3], size: f32, face: Quat, plates: u8, beat: f32, c: [f32; 3]) {
    let bob = PLATE_BOB * (beat * std::f32::consts::TAU).cos().abs();
    let colour = [c[0] * PLATE_SHADE, c[1] * PLATE_SHADE, c[2] * PLATE_SHADE, PLATE_GLOW];
    // First plate above, second below.
    for side in [1.0, -1.0].into_iter().take(usize::from(plates)) {
        let off = math::quat_rotate(face, [0.0, side * size * (PLATE_OFFSET + bob), 0.0]);
        scene.push(MeshId::Cube, [p[0] + off[0], p[1] + off[1], p[2] + off[2]], [size * 2.0, size * 0.45, size * 1.0], face, colour);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::QUAT_ID;

    #[test]
    fn one_plate_per_hit_owed_above_then_below() {
        for (plates, want) in [(0u8, 0usize), (1, 1), (2, 2), (3, 2)] {
            let mut s = Scene::default();
            armour_scene(&mut s, [0.0, 1.6, -7.0], 0.3, QUAT_ID, plates, 0.25, [1.0, 0.62, 0.12]);
            let cubes = &s.lists[MeshId::Cube as usize];
            assert_eq!((cubes.len(), s.len()), (want, want), "{plates}");
            if want > 0 {
                assert!(cubes[0].pos[1] > 1.6 + 0.3, "first plate above the body");
                // Darker than the hand colour, same hue.
                assert!(cubes[0].color[0] < 1.0 && (cubes[0].color[1] / cubes[0].color[0] - 0.62).abs() < 1e-5);
            }
            if want > 1 {
                assert!(cubes[1].pos[1] < 1.6 - 0.3, "second plate below");
            }
        }
    }
}
