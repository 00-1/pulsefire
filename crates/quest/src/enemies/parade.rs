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
            let beat_secs = tempo.tick_to_seconds(u64::from(pulsefire_core::tempo::PPQ));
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

    fn for_each_corner(
        scene: &Scene,
        meshes: &[Vec<crate::mesh::Vertex>],
        mut check: impl FnMut([f32; 3], f32),
    ) {
        for (list, mesh) in scene.lists[BASE_MESHES..].iter().zip(meshes) {
            for part in list {
                for v in mesh {
                    let scaled = [0, 1, 2].map(|i| part.scale[i] * v.pos[i]);
                    let p = math::quat_rotate(part.rot, scaled);
                    check([0, 1, 2].map(|i| part.pos[i] + p[i]), v.nrm[2]);
                }
            }
        }
    }

    #[test]
    fn centred_moths_clear_the_ring_in_both_eyes_and_atlas_peers_over_its_plates() {
        use crate::enemies::Tone;
        use crate::mesh::MeshId;
        use pulsefire_core::chart::{cell_angles, Difficulty};
        use pulsefire_core::judge::Arena;

        let mut scene = Scene::default();
        enemies::plates(&mut scene, &stance(None), 2);
        let plate = scene.lists[MeshId::Cube as usize][0];
        let top = plate.pos[1] + plate.scale[1] * 0.5;
        // The ring stays upright. Project back to its plane in shell radii,
        // including the far side of each wing, at both ends of the size range.
        let views = [
            cell_angles(3., 1., true).1,
            0.,
            cell_angles(3., 4., false).1,
        ]
        .map(|pitch| {
            let (s, c) = pitch.to_radians().sin_cos();
            let depth = Arena::default().strike * c;
            let rise = Arena::default().strike * s;
            [Difficulty::Easy, Difficulty::Expert].map(move |difficulty| {
                let radius = difficulty.target_radius();
                let project_y = move |y, z| (depth * y + rise * z) / (depth - radius * z);
                let ends = [-0.5, 0.5].map(|k| project_y(top, plate.pos[2] + k * plate.scale[2]));
                (depth, radius, project_y, ends[0].max(ends[1]))
            })
        });
        let meshes = enemies::meshes();
        for s in [LunaMoth, HawkMoth, PlumeMoth, AtlasMoth] {
            // Four beats cover all the even ID lean offsets, one more
            // starting phase covers the odd ones. Also check Reduce Motion.
            let phases = (0..2).flat_map(|id| {
                (0..128).map(move |k| Stance {
                    id,
                    ..stance(Some(f64::from(k) / 32.0))
                })
            });
            for st in phases.chain([stance(None)]) {
                scene.clear();
                enemies::draw_timed(&mut scene, s, &st, Some(0.0));
                let mut pupils = [false; 2];
                for_each_corner(&scene, &meshes, |[x, y, z], normal_z| {
                    for &(depth, radius, project_y, brow) in views.iter().flatten() {
                        let py = project_y(y, z);
                        for eye in [-0.032, 0.032] {
                            let px = (depth * x - eye * z) / (depth - radius * z);
                            // Inner edge at 1.0 (0.995 between the
                            // 32 corners). Hand bars start at 1.42.
                            assert!(px.hypot(py) < 0.98, "{s:?} at {:?}: {px}, {py}", st.beat);
                        }
                        if s == AtlasMoth && normal_z == Tone::Hot as i32 as f32 {
                            assert!(py > brow + 0.02, "plate covers eye at {:?}", st.beat);
                            pupils[usize::from(x > 0.)] = true;
                        }
                    }
                });
                if s == AtlasMoth {
                    assert_eq!(pupils, [true; 2]);
                }
            }
        }
    }

    #[test]
    fn giant_spreads_both_wings_inside_the_orbit_of_its_armour() {
        use crate::boss::{Boss, CENTRE, SIZE};
        use crate::harness::{HEAD, RATE};
        use pulsefire_game::Profile;

        let meshes = enemies::meshes();
        let boss = Boss::new(0, 20 * i64::from(RATE), 8).unwrap();
        let mut scene = Scene::default();
        let mut view = crate::app::view_of(&Profile::default(), "moth-parade");
        let depth = -CENTRE[2];
        let project = |p: [f32; 3]| {
            let [x, y, z] = [0, 1, 2].map(|i| (p[i] - CENTRE[i]) / SIZE);
            let py = (y * depth + (CENTRE[1] - HEAD[1]) * z) / (depth - SIZE * z);
            [-0.032, 0.032].map(|eye| ((x * depth - eye * z) / (depth - SIZE * z), py))
        };
        // Sixteen song beats turn the armour once. In the plane through
        // the giant, use its ellipse of plate centres as a unit circle.
        for beat in (0..256).map(|i| Some(f64::from(i) / 16.)).chain([None]) {
            scene.clear();
            view.reduce_motion = beat.is_none();
            boss.scene(0, i64::MIN, RATE, beat.unwrap_or(0.), &view, 1., 0., &mut scene);
            let mut reach = [0.0f32; 2];
            for_each_corner(&scene, &meshes, |p, _| {
                for (px, py) in project(p) {
                    assert!((px / 1.5).hypot(py / 1.15) < 0.85);
                    let span = &mut reach[usize::from(px > 0.)];
                    *span = span.max(px.abs());
                }
            });
            assert!(
                reach.iter().all(|x| *x > 0.94),
                "short wings at {beat:?}: {reach:?}"
            );
            // A separating line for each plate. Checking just the distance
            // to the corners could miss the middle of its long edge.
            let plates = &scene.lists[crate::mesh::MeshId::Cube as usize];
            assert_eq!(plates.len(), 8);
            for plate in plates {
                let [nx, ny, _] = math::quat_rotate(plate.rot, [0., 1., 0.]);
                for corner in 0..8 {
                    let local = [0, 1, 2]
                        .map(|i| plate.scale[i] * if corner & (1 << i) == 0 { -0.5 } else { 0.5 });
                    let offset = math::quat_rotate(plate.rot, local);
                    for (px, py) in project([0, 1, 2].map(|i| plate.pos[i] + offset[i])) {
                        assert!(nx * px / 1.5 + ny * py / 1.15 > 0.90);
                    }
                }
            }
        }
    }

    #[test]
    fn atlas_and_its_giant_beat_at_different_rates_but_the_same_mono_shots_score() {
        use crate::boss;
        use crate::game::{HandPose, Play};
        use crate::harness::{HANDS, HEAD, RATE};
        use crate::mesh::{MeshId, RING_INNER};
        use pulsefire_core::chart::{Hand, NoteKind};
        use pulsefire_core::judge::{Judgement, TargetState};
        use pulsefire_core::Chart;
        use pulsefire_game::{Key, Profile};

        // Three common moths, then the Atlas at beats 10, 10½, 11.
        // The last two shots are only a short shuffled eighth apart.
        let mut chart = Chart::parse(
            "pulsefire-chart 1\nsong moth-parade\nseed 1\ndifficulty hard\ntempo 0 112\n\
             tap 1920 1 L d4\ntap 2640 2 R f3\ntap 3360 3 L b1\narmour 4800 4 R d2 n=2 step=240\n",
        )
        .unwrap();
        chart.tempo = pulsefire_audio::song::find("moth-parade")
            .unwrap()
            .tempo_map();
        let run = |calm: bool| {
            let mut profile = Profile::default();
            profile.settings.set(Key::HandColours, 3);
            profile.settings.set(Key::ReduceMotion, i32::from(calm));
            let mut play = Play::new(&chart, RATE, HEAD);
            play.view = crate::app::view_of(&profile, "moth-parade-practice");
            play.set_boss([1920, 5760].map(|tick| chart.tempo.tick_to_frame(tick, RATE)));
            let mut scene = Scene::default();
            let mut cues = Vec::new();
            let mut outcomes = Vec::new();
            let cast = [
                HawkMoth, PlumeMoth, LunaMoth, AtlasMoth, AtlasMoth, AtlasMoth,
            ];
            for (i, species) in cast.into_iter().enumerate() {
                let tg = play.judge.targets()[i];
                let p = play.judge.position(&tg, tg.frame);
                let t = tg.frame as f64 / f64::from(RATE);
                let beat = chart.tempo.beat_at_seconds(t);
                scene.clear();
                play.build_scene(tg.frame, t, beat, &[HandPose::default(); 2], &mut scene);
                let radius = play.judge.radius * tg.radius_scale;
                let body = scene.lists[BASE_MESHES + species as usize]
                    .iter()
                    .find(|b| b.pos[..3] == [p.x, p.y, p.z])
                    .unwrap();
                let ring = scene.lists[MeshId::Ring as usize]
                    .iter()
                    .find(|r| r.pos[..3] == body.pos[..3])
                    .unwrap();
                assert!((ring.scale[0] * RING_INNER - radius).abs() < 1e-5);
                if species == AtlasMoth {
                    let giant = scene.lists[BASE_MESHES + AtlasMoth as usize]
                        .iter()
                        .find(|b| b.pos[..3] == boss::CENTRE)
                        .unwrap();
                    let wings = &scene.lists[BASE_MESHES + enemies::SPECIES + enemies::ATLAS_WING];
                    for (moth, expected) in
                        [(body, [-1., 1., -1.][i - 3]), (giant, [-1., 0., 1.][i - 3])]
                    {
                        let mut count = 0;
                        for part in wings.iter().filter(|w| w.scale[2] == moth.scale[2]) {
                            let q = math::quat_mul(math::quat_conj(moth.rot), part.rot);
                            let y = math::quat_rotate(q, [1., 0., 0.])[1];
                            if calm || expected == 0. {
                                assert!(y.abs() < 0.001);
                            } else {
                                assert!(y * expected > 0.25);
                            }
                            count += 1;
                        }
                        assert_eq!(count, 2);
                    }
                }
                let hand = if tg.kind == NoteKind::Left {
                    Hand::Left
                } else {
                    Hand::Right
                };
                let pos = HANDS[hand as usize];
                let rot = math::quat_look([p.x - pos[0], p.y - pos[1], p.z - pos[2]]);
                play.shoot(
                    tg.frame,
                    hand,
                    HandPose {
                        pos,
                        rot,
                        valid: true,
                    },
                    t,
                    &mut cues,
                );
                play.update(tg.frame, t, &mut cues);
                assert_eq!(play.judge.state(i), TargetState::Done(Judgement::Perfect));
                outcomes.extend_from_slice(play.outcomes());
            }
            (play.score.score, outcomes)
        };
        assert_eq!(run(false), run(true));
    }
}
