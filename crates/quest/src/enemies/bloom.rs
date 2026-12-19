//! The meadow in Static Bloom. Petals and wings move behind the faces
//! so the timing ring can close in front of them.

// A bright stamen and a short stem between two tipped petals.
pub(super) const TULIP: &[&str] = &[
    "...h", "..bt", ".bbb", ".dhb", ".ddb", ".bbb", "..tt", "...t", "...t",
];
pub(super) const PETAL: &[&str] = &["...tt", ".bbtt", "bbbt.", "bbb.."];

// Antennae, a dark band across the belly and a single sting.
pub(super) const BUMBLEBEE: &[&str] = &[
    "..t..", "..tbb", ".bbbb", ".bdhb", ".bddb", ".bbbb", ".dddd", "..ttt", "....d",
];
pub(super) const BEE_WING: &[&str] = &["..hh", ".hhh", "thhh", "tt.."];

// A seed hanging from its tuft of down.
pub(super) const DANDELION: &[&str] = &[
    "..h.h", ".hht.", "htttt", "....t", ".bbbb", ".bdhb", ".bddb", "..bbb",
];

// The eyes sit above the armour. Its last plate hides a smile.
pub(super) const SUNFLOWER: &[&str] = &[
    "..tt", ".bbb", "bdhb", "bddb", "tbbb", "bbdb", ".bbd", "..tt",
];
// Four long petals in the trim colour echo the flowers on the hills.
// The four in between carry the hand colour beyond the armour.
pub(super) const COROLLA: &[&str] = &[
    ".....tt", "..bb.tt", ".bbb.tt", ".bbbbbb", "...bbbb", "tttbbbb", "tttbbbb",
    "tttbbbb", "...bbbb", ".bbbbbb", ".bbb.tt", "..bb.tt", ".....tt",
];

/// Fully open on the beat. Reduce Motion holds this pose. The giant
/// receives the beat at half speed, so it opens once a bar.
pub(super) fn opening(beat: Option<f64>, rate: f64) -> f32 {
    beat.map_or(1.0, |b| 0.5 + 0.5 * super::turn(b * rate).cos())
}

#[cfg(test)]
mod tests {
    use crate::enemies::{self, Species::*, Stance};
    use crate::game::Scene;
    use crate::math;
    use crate::mesh::BASE_MESHES;

    #[test]
    fn meadow_creatures_fit_the_previous_draw_budgets_and_clear_the_ring_and_hand_marks() {
        let theme = pulsefire_game::catalogue::theme("static-bloom");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [Tulip, Bumblebee, Dandelion, Sunflower]);
        // Per note ID, including both sides of each pair. Previously
        // Sprout, Moth, Hopper and Beetle, in that order.
        let budgets = [(3, 110), (3, 140), (1, 91), (3, 154)];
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
                assert!(scene.len() <= instances);
                let mut corners = 0;
                for (list, mesh) in scene.lists[BASE_MESHES..].iter().zip(&meshes) {
                    corners += list.len() * mesh.len();
                    for item in list {
                        for v in mesh {
                            let p = math::quat_rotate(item.rot, [0, 1, 2].map(|i| item.scale[i] * v.pos[i]));
                            let [x, y, z] = [0, 1, 2].map(|i| p[i] + item.pos[i]);
                            // Inside or behind the ring at radius 1, and short
                            // of either hand mark's inner edge at 1.42.
                            assert!(x.hypot(y) < 0.96 || z < 0.0, "{species:?} cuts ring at {beat:?}");
                            assert!(x.abs() < 1.4, "{species:?} reaches hand mark at {beat:?}");
                        }
                    }
                }
                assert!(corners <= 6 * quads, "{species:?}: {} quads", corners / 6);
            }
        }
    }
}
