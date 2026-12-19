//! Moth Parade. The wing tips turn around on the song's shuffled eighths.
//! Keep even the backs of the wings inside the ring at the shot.

use crate::math::{self, Quat};
use std::f32::consts::PI;

// Twin trailing tails with clear space beside the abdomen.
pub(super) const LUNA: &[&str] = &[".t.", ".bb", "bbb", "dhb", "ddb", "bbb", ".tt", "..t"];
pub(super) const TAILS: &[&str] = &[".tt.", ".ttt", "ttts", ".tt.", ".tt.", "..t.", "..t."];

// Wings folded into a striped triangle.
pub(super) const HAWK: &[&str] = &[
    "..t.", "..bb", ".dhb", ".ddb", ".bbb", "tbtb", "tbbt", ".tt.",
];

// A narrow T with a shaded fringe beneath it.
pub(super) const PLUME: &[&str] = &[
    "..b", ".tt", "hdb", "ddb", "bbb", ".tt", "..b", "..t", "..t",
];
pub(super) const FRINGE: &[&str] = &["tttt", "sst."];

// The eyes and hooked tips sit above the plates.
pub(super) const ATLAS: &[&str] = &[
    ".t.t", ".hdb", ".ddb", ".bbb", ".bbt", ".tbt", ".btb", "..tt",
];
pub(super) const HOOK: &[&str] = &[".ttt", "tt.t", "tss.", "ttt.", ".tt."];

/// The tempo map changes speed at each eighth. Both rotations reach
/// zero velocity there. Neighbours can lean apart but lift together.
/// Reduce Motion holds the wings level and fully spread.
pub(super) fn wing(beat: Option<f64>, amplitude: f32, side: f32) -> Quat {
    let (lift, sweep) = beat.map_or((0.0, 0.0), |b| {
        let up = -super::turn(b).cos();
        (amplitude * up, 0.19 * (1.0 + up))
    });
    let yaw = if side > 0.0 { sweep } else { PI - sweep };
    math::quat_mul(
        math::quat_axis_angle([0.0, 0.0, 1.0], side * lift),
        math::quat_axis_angle([0.0, 1.0, 0.0], yaw),
    )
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
    fn wings_lift_for_the_long_eighth_and_return_on_the_short_one() {
        let tempo = pulsefire_audio::song::find("moth-parade")
            .unwrap()
            .tempo_map();
        let mut scene = Scene::default();
        for s in [LunaMoth, PlumeMoth, AtlasMoth] {
            let mut directions = |beat| {
                scene.clear();
                enemies::draw(&mut scene, s, &stance(beat));
                let body = scene.lists[BASE_MESHES + s as usize][0];
                let part = enemies::limb(s).unwrap().part;
                let pair = &scene.lists[BASE_MESHES + enemies::SPECIES + part];
                assert_eq!(pair.len(), 2);
                let [a, b] = [0, 1].map(|i| {
                    let q = math::quat_mul(math::quat_conj(body.rot), pair[i].rot);
                    math::quat_rotate(q, [1.0, 0.0, 0.0])
                });
                assert!((a[0] + b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs() < 1e-5);
                a
            };
            assert_eq!(directions(None), [1.0, 0.0, 0.0]);
            let beat_secs = 60.0 / 112.0;
            for n in [0.0, 17.0, 127.0] {
                let [low, middle, high, next] = [0.0, 0.5, 2.0 / 3.0, 1.0]
                    .map(|t| directions(Some(tempo.beat_at_seconds((n + t) * beat_secs))));
                assert!(low[1] < -0.25 && low[2].abs() < 1e-5);
                assert!(high[1] > middle[1] && high[1] > 0.25 && high[2] < -0.35);
                assert!((next[1] - low[1]).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn each_note_keeps_its_instance_and_quad_budget() {
        let theme = pulsefire_game::catalogue::theme("moth-parade");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [LunaMoth, HawkMoth, PlumeMoth, AtlasMoth]);
        let meshes = enemies::meshes();
        let mut scene = Scene::default();
        let mut cost = |s| {
            scene.clear();
            enemies::draw(&mut scene, s, &stance(Some(0.0)));
            let quads = scene.lists[BASE_MESHES..]
                .iter()
                .zip(&meshes)
                .map(|(list, mesh)| list.len() * mesh.len() / 6)
                .sum::<usize>();
            (scene.len(), quads)
        };
        for (new, old) in cast.into_iter().zip([Moth, Hopper, Sprout, Beetle]) {
            let (n, q) = cost(new);
            let (limit, budget) = cost(old);
            assert!(
                n <= limit && q <= budget,
                "{new:?}: {n}/{limit} instances, {q}/{budget} quads"
            );
        }
    }
}
