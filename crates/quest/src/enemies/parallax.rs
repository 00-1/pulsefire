//! Parallax Engine's railway. The signal clears as the ring closes.
//! The locomotive's coupling rods run a quarter turn apart.

// A peaked cap, a pair of lamps and a striped arm on a single pivot.
pub(super) const SEMAPHORE: &[&str] = &[
    "..tt", ".bbb", "bdhb", "bddb", ".bbb", "..tt", "..bb", ".ttt",
];
pub(super) const FLAG: &[&str] = &["bttst", "bttst"];

// A little boiler with twin exhaust pipes and a fire behind a grate.
pub(super) const BOILER: &[&str] = &[
    "..t..", "..b..", ".bbbb", ".bdhb", ".bddb", ".bbbb", ".tdtd", "..hth",
];

// Three spokes turn behind the axle. The darker lengths pass behind
// the timing ring, leaving a white MONO ring distinct from the metal.
pub(super) const FLYWHEEL: &[&str] = &[".ttt", "bbbb", "bddb", "bhdb", "bbbb", ".ttt"];
pub(super) const SPOKES: &[&str] = &[
    "....tt", "....tt", ".....s", ".....s", ".....s", ".....s", ".....s", "...sss", ".sss..",
    "tts...", "tt....", "......",
];

// A flared chimney above two cab windows. The plates come off to
// reveal a striped plough between the wheels.
pub(super) const LOCOMOTIVE: &[&str] = &[
    "...tt", "....b", ".bdhb", ".bddb", ".bbbb", "bbbtb", "ttttt", ".bsbs", "...tt",
];
pub(super) const ROD: &[&str] = &[".tt", ".s.", "ss.", ".s.", ".tt"];

/// Raise the arm over the last half of the ring's travel. Ease into
/// both stops and hold clear through the late window. No ring in the
/// gallery, so show the arm halfway up.
pub(super) fn signal(beat: Option<f64>, to_hit: Option<f32>) -> f32 {
    if beat.is_none() {
        return 0.0;
    }
    let travel = crate::game::RING_SECS * 0.5;
    let t = (to_hit.unwrap_or(travel * 0.5) / travel).clamp(0.0, 1.0);
    std::f32::consts::FRAC_PI_4 * (1.0 - t * t * (3.0 - 2.0 * t))
}

/// Both pins on a coupling rod trace the same circle, keeping the
/// rod upright. Two beats per revolution, four on the giant.
pub(super) fn crank(beat: Option<f64>, side: f32) -> [f32; 2] {
    let Some(b) = beat else { return [0.0; 2] };
    let phase = if side > 0.0 { 0.0 } else { 0.25 };
    let (x, y) = super::turn(b * 0.5 + phase).sin_cos();
    [0.9 * x, 0.9 * y]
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
    fn each_railway_machine_fits_the_draw_budget_of_the_note_it_replaces() {
        let theme = pulsefire_game::catalogue::theme("parallax-engine");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [Semaphore, Boiler, Flywheel, Locomotive]);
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
        for (new, old) in cast.into_iter().zip([Drone, Watcher, Gearbot, Beetle]) {
            let (instances, faces) = cost(new);
            let (limit, budget) = cost(old);
            assert!(
                instances <= limit && faces <= budget,
                "{new:?}: {instances}/{limit} instances, {faces}/{budget} quads"
            );
        }
    }
}
