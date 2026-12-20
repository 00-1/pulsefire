//! Copper Circuit. The moving contacts reach their stops as the ring
//! closes, even when the shot falls between beats.

// A plunger with a wide cap slides into the striped winding.
pub(super) const COIL: &[&str] = &[
    ".ttt", "bbbb", "bdhb", "bddb", "bbbb", ".ttt", ".bbb", ".ttt",
];
// The shaft and the back of each breaker blade pass behind the ring.
// Shade them so a white MONO ring still has a distinct inner edge.
pub(super) const PLUNGER: &[&str] = &["ttt", "..s", "..s", "..s"];

// One large eye between the two spinning poles.
pub(super) const DYNAMO: &[&str] = &["..tt", ".bbb", "bbdd", "bbdh", "bbdd", ".bbb", "..tt"];
pub(super) const ROTOR: &[&str] = &["tt.....", "ttbbbbb", "tt....."];

// The relay's two arms swing down to the terminals beside its eyes.
pub(super) const RELAY: &[&str] = &[
    "...tt", "..bbb", "..bbb", "t.bbb", "tbdhb", "bbddb", "..bbb", "..t.t",
];
pub(super) const ARM: &[&str] = &["...tt", "bbbtt"];

// A breaker with a high brow above the armour and a grille under it.
// Heavier blades reach one voxel farther than the relay's.
pub(super) const BREAKER: &[&str] = &[
    "..ttt", ".bhdb", ".bddb", "tbbbb", "bbbtb", "bbsts", ".bttt", "..t.t",
];
pub(super) const BLADE: &[&str] = &[".ssss", "bbttt"];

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

    fn stance(beat: Option<f64>) -> Stance {
        Stance {
            pos: [0.0; 3],
            face: math::QUAT_ID,
            size: 1.0,
            body: [1.0; 3],
            trim: [0.0; 3],
            glow: 1.0,
            beat,
            id: 3,
        }
    }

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
            let st = stance(Some(1.5));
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

    // Read the plunger height or both blade angles back from the instances.
    // A target and the giant can share a mesh, but never a scale.
    fn check_gap(scene: &Scene, species: enemies::Species, size: f32, expected: f32) {
        let body = scene.lists[BASE_MESHES + species as usize]
            .iter()
            .find(|i| i.scale[2] == size)
            .unwrap();
        let local = math::quat_conj(body.rot);
        let part = enemies::limb(species).unwrap();
        let moving = &scene.lists[BASE_MESHES + enemies::SPECIES + part.part];
        let mut count = 0;
        for piece in moving.iter().filter(|i| i.scale[2] == size) {
            let actual = if species == Coil {
                let d = [0, 1, 2].map(|i| piece.pos[i] - body.pos[i]);
                let y = math::quat_rotate(local, d)[1] / (size * enemies::EDGE);
                (y - 3.0) / 2.0
            } else {
                let q = math::quat_mul(local, piece.rot);
                math::quat_rotate(q, [1.0, 0.0, 0.0])[1].asin() / 0.76
            };
            assert!(
                (actual - expected).abs() < 1e-4,
                "{species:?} gap {actual}, expected {expected}"
            );
            count += 1;
        }
        assert_eq!(count, if species == Coil { 1 } else { 2 });
    }

    #[test]
    fn contacts_follow_offbeat_rings_and_the_giant_keeps_its_own_time() {
        use crate::boss;
        use crate::game::{HandPose, Play};
        use crate::harness::{HANDS, HEAD, RATE};
        use crate::mesh::{MeshId, RING_INNER};
        use pulsefire_core::chart::{Hand, NoteKind};
        use pulsefire_core::judge::{Judgement, TargetState};
        use pulsefire_core::Chart;
        use pulsefire_game::{Key, Profile};

        // Beats 4, 5½, 7½, 9½, 10 and 10½. Only the last three share a body.
        let chart = Chart::parse(
            "pulsefire-chart 1\nsong copper-circuit\nseed 1\ndifficulty hard\ntempo 0 120\n\
             tap 1920 1 L d4\nguard 2640 2 R f3 shield=R\ntap 3600 3 L b1\n\
             armour 4560 4 R d3 n=2 step=240\n",
        )
        .unwrap();
        let run = |calm: bool| {
            let mut profile = Profile::default();
            profile.settings.set(Key::HandColours, 3);
            profile.settings.set(Key::ReduceMotion, i32::from(calm));
            let mut play = Play::new(&chart, RATE, HEAD);
            play.view = crate::app::view_of(&profile, "copper-circuit-practice");
            play.set_boss([1920, 5760].map(|tick| chart.tempo.tick_to_frame(tick, RATE)));
            let mut scene = Scene::default();
            let mut cues = Vec::new();
            let cast = [Dynamo, Relay, Coil, Breaker, Breaker, Breaker];
            for (i, species) in cast.into_iter().enumerate() {
                let tg = play.judge.targets()[i];
                let size = play.judge.radius * tg.radius_scale;
                for early in [RATE / 8, 0] {
                    let frame = tg.frame - i64::from(early);
                    let secs = frame as f64 / f64::from(RATE);
                    let p = play.judge.position(&tg, frame);
                    scene.clear();
                    play.build_scene(
                        frame,
                        secs,
                        chart.tempo.beat_at_seconds(secs),
                        &[HandPose::default(); 2],
                        &mut scene,
                    );
                    let ring = scene.lists[MeshId::Ring as usize]
                        .iter()
                        .find(|r| r.pos[..3] == [p.x, p.y, p.z])
                        .unwrap();
                    let inner = ring.scale[0] * RING_INNER / size;
                    assert!((inner - if early > 0 { 1.5 } else { 1.0 }).abs() < 1e-5);
                    if species != Dynamo {
                        let gap = if calm {
                            1.0
                        } else if early > 0 {
                            0.75
                        } else {
                            0.0
                        };
                        check_gap(&scene, species, size, gap);
                    }
                    if early == 0 {
                        let gap = if calm {
                            1.0
                        } else {
                            [0.0, 1.0, 1.0, 1.0, 0.0, 0.75][i]
                        };
                        check_gap(&scene, Breaker, boss::SIZE, gap);
                    }
                }
                let p = play.judge.position(&tg, tg.frame);
                let hand = if tg.kind == NoteKind::Right {
                    Hand::Right
                } else {
                    Hand::Left
                };
                let pos = HANDS[hand as usize];
                let rot = math::quat_look([p.x - pos[0], p.y - pos[1], p.z - pos[2]]);
                let t = tg.frame as f64 / f64::from(RATE);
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
            }
            (play.score.score, play.outcomes().to_vec())
        };
        assert_eq!(run(false), run(true));
    }

    #[test]
    fn contacts_leave_the_ring_and_hand_marks_clear_and_the_breaker_can_see_over_its_plates() {
        use crate::enemies::Tone;
        use crate::mesh::MeshId;
        use pulsefire_core::chart::{cell_angles, Difficulty};
        use pulsefire_core::judge::Arena;

        // The shell stays upright, even on the high row. Project onto
        // the closing ring's plane at the largest stock radius.
        let mut scene = Scene::default();
        enemies::plates(&mut scene, &stance(None), 2);
        let plate = scene.lists[MeshId::Cube as usize][0];
        let top = plate.pos[1] + 0.5 * plate.scale[1];
        let radius = Difficulty::Easy.target_radius();
        let views = [
            cell_angles(3.0, 1.0, true).1,
            0.0,
            cell_angles(3.0, 4.0, false).1,
        ]
        .map(|pitch| {
            let (s, c) = pitch.to_radians().sin_cos();
            let (depth, rise) = (c * Arena::default().strike, s * Arena::default().strike);
            let y = move |y, z| (depth * y + rise * z) / (depth - radius * z);
            let edge = [-0.5, 0.5].map(|k| y(top, plate.pos[2] + k * plate.scale[2]));
            (depth, y, edge[0].max(edge[1]))
        });
        let meshes = enemies::meshes();
        for species in [Coil, Dynamo, Relay, Breaker] {
            // Eight beats take the dynamo through a full turn. Sweep the
            // handles independently through the last 250 ms of the ring.
            for beat in (0..128).map(|k| Some(f64::from(k) / 16.0)).chain([None]) {
                let to_hit = beat.map(|b| b.fract() as f32 * RING_SECS * 0.5);
                scene.clear();
                enemies::draw_timed(&mut scene, species, &stance(beat), to_hit);
                let mut eyes = 0;
                for (list, mesh) in scene.lists[BASE_MESHES..].iter().zip(&meshes) {
                    for item in list {
                        for v in mesh {
                            let p = math::quat_rotate(
                                item.rot,
                                [0, 1, 2].map(|i| v.pos[i] * item.scale[i]),
                            );
                            let [x, y, z] = [0, 1, 2].map(|i| p[i] + item.pos[i]);
                            // Even behind the ring, a full-bright hand colour
                            // joins it visually. Keep those faces inside too.
                            let hand = v.nrm.iter().any(|n| n.abs() == Tone::Body as i32 as f32);
                            for (depth, project_y, brow) in &views {
                                let py = project_y(y, z);
                                for eye in [-0.032, 0.032] {
                                    let px = (x * depth - eye * z) / (depth - radius * z);
                                    // Inner edges at 1.42 and 1.0 respectively.
                                    assert!(px.abs() < 1.40, "{species:?} reaches hand mark");
                                    assert!(
                                        (z < 0.0 && !hand) || px.hypot(py) < 0.98,
                                        "{species:?} cuts ring"
                                    );
                                }
                                if species == Breaker && v.nrm[2] == Tone::Hot as i32 as f32 {
                                    assert!(py > brow + 0.02, "plate hides eye");
                                    eyes |= if x < 0.0 { 1 } else { 2 };
                                }
                            }
                        }
                    }
                }
                if species == Breaker {
                    assert_eq!(eyes, 3);
                }
            }
        }
    }

    #[test]
    fn great_and_perfect_head_bursts_keep_both_machine_colours() {
        use crate::debris::{shatter, Burst, Made};
        use crate::mesh::MeshId;

        let mut scene = Scene::default();
        let mut pieces = Vec::new();
        let view = crate::app::view_of(&pulsefire_game::Profile::default(), "copper-circuit");
        let body = view.hands[0];
        for species in [Coil, Dynamo, Relay, Breaker] {
            let cells = enemies::cells(species);
            let trim = enemies::trim(view.theme, species, body, &view.hands);
            for seed in 0..cells.len() as u32 {
                for count in [16, 24] {
                    let burst = Burst {
                        pos: [0.0, 1.6, -7.0],
                        along: [0.0, 0.0, -1.0],
                        radius: 0.36,
                        body,
                        hot: [1.0, 0.95, 0.7],
                        made_of: Some(Made { cells, trim }),
                        force: count as f32 / 24.0, struck: [0.0; 2], hold: 0.0,
                        count,
                        seed,
                    };
                    scene.clear();
                    pieces.clear();
                    shatter(&mut pieces, 24, &burst, 0.0);
                    for piece in &pieces {
                        piece.draw(0.0, &mut scene);
                    }
                    for colour in [body, trim] {
                        assert!(
                            scene.lists[MeshId::Cube as usize]
                                .iter()
                                .any(|c| c.color[..3] == colour),
                            "{species:?} seed {seed}, {count} chips"
                        );
                    }
                }
            }
        }
    }
}
