//! Undertow's sea creatures. The hand colour runs through each face.
//! The long swimming strokes stay behind the timing ring.

// A luminous lure above a mouthful of teeth.
pub(super) const ANGLERFISH: &[&str] = &[
    "...hh", "....t", "..bbb", ".bdhb", "bbddb", "bbbbb", ".tddd", ".bhbh", "...bb",
];

// Pointed mantle and two short arms between the long hooked pair.
pub(super) const SQUID: &[&str] = &[
    "....b", "...bb", "..bbb", ".tbbb", "ttbbb", "..dhb", "..ddb", "..bbb", "...t.",
];
pub(super) const TENTACLE: &[&str] = &["....t", "bb..t", ".bbbt"];

// A broad head, patterned shell and two little hind feet.
pub(super) const SEA_TURTLE: &[&str] = &[
    "..bbb", ".bhdb", ".bddb", "..bbb", ".ttbt", ".tbtb", ".ttbt", "..b..",
];
pub(super) const FLIPPER: &[&str] = &["bb...", "bbbb.", ".bbtt", "...tt"];

// Short spines all round. The eyes sit above the steel, the puckered
// mouth behind the last plate.
pub(super) const PUFFERFISH: &[&str] = &[
    "..t.t", ".bhdb", ".bddb", "tbbbb", "bbbbb", ".bbtd", ".bbbb", "..t.t",
];

/// Pinch the tentacles together on the beat, then let them trail
/// apart. Squaring the pulse keeps them spread for most of the stroke.
pub(super) fn jet(beat: Option<f64>) -> f32 {
    let pulse = beat.map_or(0.0, |b| 0.5 + 0.5 * super::turn(b).cos());
    -0.12 - 1.10 * pulse * pulse
}

/// Swell in both directions every two beats (one bar for the giant).
/// Keep the depth fixed so the face never pokes through the plates.
pub(super) fn inflate(beat: f64) -> f32 {
    0.95 + 0.07 * super::turn(beat * 0.5).cos()
}

#[cfg(test)]
mod tests {
    use crate::enemies::{self, Species::*, Stance};
    use crate::game::Scene;
    use crate::math;
    use crate::mesh::BASE_MESHES;

    fn stance(beat: Option<f64>) -> Stance {
        Stance {
            pos: [0.0; 3],
            face: math::QUAT_ID,
            size: 1.0,
            body: [1.0; 3],
            trim: [0.0; 3],
            glow: 1.0,
            beat,
            id: 0,
        }
    }

    #[test]
    fn undertow_keeps_the_instance_and_face_budgets_of_each_note() {
        let theme = pulsefire_game::catalogue::theme("undertow");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [Anglerfish, Squid, SeaTurtle, Pufferfish]);
        let meshes = enemies::meshes();
        let mut scene = Scene::default();
        let mut cost = |species| {
            scene.clear();
            enemies::draw(&mut scene, species, &stance(Some(0.0)));
            let quads = scene.lists[BASE_MESHES..]
                .iter()
                .zip(&meshes)
                .map(|(list, mesh)| list.len() * mesh.len() / 6)
                .sum::<usize>();
            (scene.len(), quads)
        };
        for (species, old) in cast.into_iter().zip([Jelly, Fish, Crab, Watcher]) {
            let (count, quads) = cost(species);
            let (limit, budget) = cost(old);
            assert!(
                count <= limit && quads <= budget,
                "{species:?}: {count}/{limit} instances, {quads}/{budget} quads"
            );
        }
    }
}
