//! Ember Relay's forge. White-hot tools work behind the hand-coloured
//! bodies, leaving the timing ring in front even at full extension.

// A pot with a wide lip and sparks leaping out of it.
pub(super) const CRUCIBLE: &[&str] = &[
    "....h", "..h.t", "ttttt", "bbbbb", ".bddd", ".bdhh", ".bbbb", "..bbb",
];

// A capped chimney between two independently driven hammers.
pub(super) const STAMPER: &[&str] = &[
    "..ttt", "...bb", "..bbb", ".bbbb", ".bdhb", ".bddb", ".bbbb", "..bss", "..t..",
];
pub(super) const HAMMER: &[&str] = &[".tt.", ".tt.", "bbb.", "..s.", ".ttt", ".hhh"];

// One folded panel across the back, narrowing to blow through the nozzle.
pub(super) const BELLOWS: &[&str] = &[
    "...th", "...tb", "..bbb", ".bdhb", ".bddb", "..bbb", "...tt", "....t",
];
pub(super) const FOLDS: &[&str] = &[
    "t.t....", "t.t....", "tbtbbbb", "tbtbbbb", "tbtbbbb", "t.t....", "t.t....",
];

// Twin stacks and a barred firebox revealed as the plates break off.
// Both hot ends of the press ride on the same crossbar.
pub(super) const FURNACE: &[&str] = &[
    "..h..", "..t..", ".bbbb", ".bdhb", ".bddb", ".bbbb", ".btht", ".btht", "..bbb",
];
pub(super) const PRESS: &[&str] = &["tt.....", "tt.....", "tbbbbbb", "tt.....", "hh....."];

/// Height in voxels. Wind up for one beat, hang for half a beat, then
/// accelerate down to strike. The boss receives the beat at half speed.
pub(super) fn lift(beat: Option<f64>, side: f32) -> f32 {
    let Some(b) = beat else { return 0.0 };
    let t = (b + if side < 0.0 { 1.0 } else { 0.0 }).rem_euclid(2.0) as f32;
    let travel = (1.0 - t).max(2.0 * t - 3.0).max(0.0);
    2.0 - 4.0 * travel * travel
}

/// Tight on the beat, fully open on the offbeat. Reduce Motion leaves
/// the folds open and both hammers level.
pub(super) fn spread(beat: Option<f64>) -> f32 {
    beat.map_or(1.0, |b| 0.875 - 0.175 * super::turn(b).cos())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enemies::{self, Species::*, Stance};
    use crate::game::Scene;
    use crate::math;
    use crate::mesh::BASE_MESHES;

    #[test]
    fn the_hammers_take_turns_and_the_bellows_close_on_the_beat() {
        for b in [-2.0, 0.0, 512.0] {
            let heights = |t| [1.0, -1.0].map(|side| lift(Some(b + t), side));
            assert_eq!(heights(0.0), [-2.0, 2.0]);
            assert_eq!(heights(0.5), [1.0, 2.0]);
            assert_eq!(heights(0.75)[1], 1.0);
            assert_eq!(heights(1.0), [2.0, -2.0]);
            assert_eq!(heights(2.0), heights(0.0));
            assert!(spread(Some(b)) < 0.71 && spread(Some(b + 0.5)) > 1.04);
        }
        assert_eq!((lift(None, -1.0), lift(None, 1.0), spread(None)), (0.0, 0.0, 1.0));
    }

    #[test]
    fn forge_fits_the_previous_draw_budget_and_keeps_the_ring_and_hand_marks_clear() {
        let theme = pulsefire_game::catalogue::theme("ember-relay");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [Crucible, Stamper, Bellows, Furnace]);
        // Instances and quads, including both limbs, on the very same note IDs
        // as Lantern, Beetle, Owl and Gearbot respectively.
        let budgets = [(1, 72), (3, 154), (3, 142), (2, 115)];
        let meshes = enemies::meshes();
        let mut scene = Scene::default();
        for (species, (instances, quads)) in cast.into_iter().zip(budgets) {
            for beat in (0..128).map(|k| Some(f64::from(k) / 32.0)).chain([None]) {
                scene.clear();
                let stance = Stance {
                    pos: [0.0; 3],
                    face: math::QUAT_ID,
                    size: 1.0,
                    body: [1.0; 3],
                    trim: [0.0; 3],
                    glow: 1.0,
                    beat,
                    id: 0,
                };
                enemies::draw(&mut scene, species, &stance);
                assert_eq!(scene.lists[BASE_MESHES + species as usize].len(), 1);
                assert!(scene.len() <= instances);
                let mut corners = 0;
                for (list, mesh) in scene.lists[BASE_MESHES..].iter().zip(&meshes) {
                    corners += list.len() * mesh.len();
                    for item in list {
                        for v in mesh {
                            let p = math::quat_rotate(item.rot, [0, 1, 2].map(|i| item.scale[i] * v.pos[i]));
                            let [x, y, z] = [0, 1, 2].map(|i| p[i] + item.pos[i]);
                            // The ring closes at radius 1. The hand bar starts at 1.42.
                            assert!(x.hypot(y) < 0.96 || z < 0.0, "{species:?} cuts the ring at {beat:?}");
                            assert!(x.abs() < 1.4, "{species:?} reaches the hand mark at {beat:?}");
                        }
                    }
                }
                assert!(corners <= quads * 6, "{species:?}: {} quads", corners / 6);
            }
        }
    }
}
