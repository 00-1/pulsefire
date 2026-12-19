//! Copper Circuit. The moving contacts reach their stops as the ring
//! closes, even when the shot falls between beats.

// A plunger with a wide cap slides into the striped winding.
pub(super) const COIL: &[&str] = &[
    ".ttt", "bbbb", "bdhb", "bddb", "bbbb", ".ttt", ".bbb", ".ttt",
];
pub(super) const PLUNGER: &[&str] = &["ttt", "..b", "..b", "..b"];

// One large eye between the two spinning poles.
pub(super) const DYNAMO: &[&str] = &["..tt", ".bbb", "bbdd", "bbdh", "bbdd", ".bbb", "..tt"];
pub(super) const ROTOR: &[&str] = &["tt.....", "ttbbbbb", "tt....."];

// The relay's two arms swing down to the terminals beside its eyes.
pub(super) const RELAY: &[&str] = &[
    "...tt", "..bbb", "..bbb", "t.bbb", "bbdhb", "bbddb", "..bbb", "..t.t",
];
pub(super) const ARM: &[&str] = &["...tt", "bbbtt"];

// A breaker with a high brow above the armour and a grille under it.
// Heavier blades reach one voxel farther than the relay's.
pub(super) const BREAKER: &[&str] = &[
    "..ttt", ".bhdb", ".bddb", "tbbbb", "bbbbb", "bbsts", ".bttt", "..t.t",
];
pub(super) const BLADE: &[&str] = &[".bbbb", "bbttt"];

/// Fraction of the gap remaining. A fresh plate springs open with its
/// new ring. Accelerate over the last half of the ring's travel and
/// stay closed for a late shot. The boss has no ring, so it releases
/// over half a cycle and strikes again on the next (half-speed) beat.
pub(super) fn gap(beat: Option<f64>, to_hit: Option<f32>) -> f32 {
    let Some(b) = beat else { return 1.0 };
    let pull = if let Some(secs) = to_hit {
        (1.0 - 2.0 * secs / crate::game::RING_SECS).clamp(0.0, 1.0)
    } else {
        let phase = b.rem_euclid(1.0) as f32;
        (1.0 - 2.0 * phase).max(4.0 * phase - 3.0).max(0.0)
    };
    1.0 - pull * pull
}

#[cfg(test)]
mod tests {
    use super::gap;
    use crate::enemies::{self, Species::*, Stance};
    use crate::game::{Scene, RING_SECS};
    use crate::math;
    use crate::mesh::BASE_MESHES;

    #[test]
    fn contacts_accelerate_into_the_stop_and_wait_there_for_a_late_shot() {
        for beat in [-0.25, 0.0, 63.5, 1024.75] {
            let at = |secs| gap(Some(beat), Some(secs));
            assert_eq!(at(RING_SECS), 1.0);
            assert_eq!(at(RING_SECS * 0.5), 1.0);
            assert_eq!(at(RING_SECS * 0.25), 0.75);
            assert_eq!((at(0.0), at(-0.1)), (0.0, 0.0));
        }
        assert_eq!(gap(None, Some(0.0)), 1.0);
        assert_eq!(gap(None, None), 1.0);
    }

    #[test]
    fn copper_circuit_keeps_the_draw_budget_of_each_note() {
        let theme = pulsefire_game::catalogue::theme("copper-circuit");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [Coil, Dynamo, Relay, Breaker]);
        let meshes = enemies::meshes();
        let mut scene = Scene::default();
        let mut cost = |species, to_hit| {
            scene.clear();
            let st = Stance {
                pos: [0.0; 3],
                face: math::QUAT_ID,
                size: 1.0,
                body: [1.0; 3],
                trim: [0.0; 3],
                glow: 1.0,
                beat: Some(1.5),
                id: 3,
            };
            enemies::draw_timed(&mut scene, species, &st, to_hit);
            let quads = scene.lists[BASE_MESHES..]
                .iter()
                .zip(&meshes)
                .map(|(list, mesh)| list.len() * mesh.len() / 6)
                .sum::<usize>();
            (scene.len(), quads)
        };
        for (species, old) in cast.into_iter().zip([Drone, Gearbot, Beetle, Crab]) {
            let (instances, quads) = cost(species, Some(0.0));
            let (limit, budget) = cost(old, None);
            assert!(
                instances <= limit && quads <= budget,
                "{species:?}: {instances}/{limit} instances, {quads}/{budget} quads"
            );
        }
    }
}
