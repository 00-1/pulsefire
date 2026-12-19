//! Lantern Drift's rice paddies. Leave the lanterns on the banks and
//! give each creature a silhouette that also works with motion off.

// A round head tapering to a tail.
pub(super) const TADPOLE: &[&str] = &[
    "..bb", ".bbb", "bdhb", "bddb", "bbbb", ".bbb", "..tt", "...t", "...t",
];

// Each side carries two wings with daylight between their tips.
pub(super) const DRAGONFLY: &[&str] = &[
    ".bb.", "bhdd", "bddd", "bbbb", ".bbb", "..tt", "...t", "...t",
];
pub(super) const WINGS: &[&str] = &[".tttt", "btttt", "bb...", ".tttt"];

// A striped back and two oar-like hind legs.
pub(super) const BOATMAN: &[&str] = &[
    "..tt", ".bbb", "hdbb", "ddbb", "bbbb", "ttbb", ".bbb", "..tt",
];
pub(super) const PADDLE: &[&str] = &["...tt", "bbbtt", "...tt"];

// Raised eyes look out over the plates. The last one hides the mouth.
pub(super) const BULLFROG: &[&str] = &[
    "..bb.", ".bhdb", ".bddb", "bbbbb", "bbdbb", "bbbdd", ".bttt", "..t.t",
];

/// Angle and breadth of the paddle. Both legs sweep down together,
/// broadside on the beat, then narrow on the way back up. Reduce
/// Motion keeps the full span.
pub(super) fn stroke(beat: Option<f64>) -> (f32, f32) {
    let (s, c) = beat.map_or((0.0, 1.0), |b| super::turn(b).sin_cos());
    (-0.68 * s, 0.72 + 0.28 * c)
}

/// The bullfrog takes two beats to puff up and settle, four as the
/// giant. Use the body's own scale so the eyes and mouth stay together.
pub(super) fn breath(beat: f64) -> f32 {
    0.07 * super::turn(beat * 0.5).cos()
}

#[cfg(test)]
mod tests {
    use crate::enemies::{self, Species::*, Stance, Tone};
    use crate::game::Scene;
    use crate::math;
    use crate::mesh::{MeshId, BASE_MESHES};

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
    fn oars_pull_together_and_fold_on_recovery_while_wings_beat_twice() {
        let mut scene = Scene::default();
        let mut pose = |species, part: usize, beat| {
            scene.clear();
            enemies::draw(&mut scene, species, &stance(beat));
            let body = scene.lists[BASE_MESHES + species as usize][0];
            let pair = &scene.lists[BASE_MESHES + enemies::SPECIES + part];
            assert_eq!(pair.len(), 2);
            // Remove the body's lean to compare the two tip directions.
            let [a, b] = [0, 1].map(|i| {
                let q = math::quat_mul(math::quat_conj(body.rot), pair[i].rot);
                math::quat_rotate(q, [1.0, 0.0, 0.0])
            });
            assert!((a[0] + b[0]).abs() + (a[1] - b[1]).abs() < 1e-5);
            assert_eq!(pair[0].scale, pair[1].scale);
            (a[1], pair[0].scale[1])
        };
        for b in [-1.0, 0.0, 1024.0] {
            let [pull, low, recover, high] =
                [0.0, 0.25, 0.5, 0.75].map(|t| pose(Boatman, enemies::PADDLE, Some(b + t)));
            assert!(pull.0.abs() < 1e-5 && recover.0.abs() < 1e-5);
            assert!(pull.1 > 0.99 && recover.1 < 0.5);
            assert!(low.0 < -0.6 && high.0 > 0.6);
            for half in [b, b + 0.5] {
                assert!(pose(Dragonfly, enemies::DOUBLE_WING, Some(half)).0 > 0.4);
                assert!(pose(Dragonfly, enemies::DOUBLE_WING, Some(half + 0.25)).0 < -0.4);
            }
        }
        assert_eq!(pose(Boatman, enemies::PADDLE, None), (0.0, 1.0));
    }

    #[test]
    fn paddy_meshes_fit_the_old_budgets_and_leave_both_eyes_a_clear_ring_and_hand_bar() {
        use pulsefire_core::chart::{cell_angles, Difficulty};
        use pulsefire_core::judge::Arena;

        let theme = pulsefire_game::catalogue::theme("lantern-drift");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [Tadpole, Dragonfly, Boatman, Bullfrog]);
        let meshes = enemies::meshes();
        let cost = |scene: &Scene| {
            scene.lists[BASE_MESHES..]
                .iter()
                .zip(&meshes)
                .map(|(list, mesh)| list.len() * mesh.len() / 6)
                .sum::<usize>()
        };
        let mut scene = Scene::default();
        enemies::plates(&mut scene, &stance(None), 2);
        let plate = scene.lists[MeshId::Cube as usize][0];
        // Rings face the head in yaw only. A high target's brow can
        // cross the ring when viewed from below even if it fits head-on.
        // Project onto z = 0 in shell radii at the largest stock size.
        let distance = Arena::default().strike;
        let radius = Difficulty::Easy.target_radius();
        let views = [
            cell_angles(3.0, 1.0, true).1,
            0.0,
            cell_angles(3.0, 4.0, false).1,
        ]
        .map(|pitch| {
            let (s, c) = pitch.to_radians().sin_cos();
            let (rise, depth) = (distance * s, distance * c);
            let top = plate.pos[1] + 0.5 * plate.scale[1];
            let edge = [-0.5, 0.5].map(|side| {
                let z = plate.pos[2] + side * plate.scale[2];
                (top * depth + z * rise) / (depth - radius * z)
            });
            (depth, rise, edge[0].max(edge[1]))
        });
        for (species, old) in cast.into_iter().zip([Lantern, Moth, Fish, Hopper]) {
            scene.clear();
            enemies::draw(&mut scene, old, &stance(None));
            let (instances, quads) = (scene.len(), cost(&scene));
            let check = |[x, y, z]: [f32; 3], pupil: bool| {
                for (depth, rise, top) in views {
                    let d = depth - z * radius;
                    let py = (y * depth + z * rise) / d;
                    for eye in [-0.032, 0.032] {
                        let px = (x * depth - z * eye) / d;
                        // The hand bar begins at 1.42. The ring closes to 1.
                        assert!(px.abs() < 1.40, "{species:?} reaches hand bar");
                        assert!(z < 0.0 || px.hypot(py) < 0.98, "{species:?} cuts ring");
                    }
                    if pupil {
                        assert!(py > top + 0.02, "eye behind plate");
                    }
                }
            };
            // A quarter-turn in phase lets the bullfrog lean fully in
            // both its wide and tall poses.
            for (id, beat) in [0, 2]
                .into_iter()
                .flat_map(|id| (0..128).map(move |k| (id, Some(f64::from(k) / 32.0))))
                .chain([(0, None)])
            {
                scene.clear();
                enemies::draw(&mut scene, species, &Stance { id, ..stance(beat) });
                assert!(
                    scene.len() <= instances && cost(&scene) <= quads,
                    "{species:?}"
                );
                let mut eyes = 0;
                for (list, mesh) in scene.lists[BASE_MESHES..].iter().zip(&meshes) {
                    for item in list {
                        for v in mesh {
                            let p = math::quat_rotate(
                                item.rot,
                                [0, 1, 2].map(|i| item.scale[i] * v.pos[i]),
                            );
                            let point = [0, 1, 2].map(|i| p[i] + item.pos[i]);
                            let pupil = species == Bullfrog && v.nrm[2] == Tone::Hot as i32 as f32;
                            check(point, pupil);
                            if pupil {
                                eyes |= if point[0] < 0.0 { 1 } else { 2 };
                            }
                        }
                    }
                }
                if species == Bullfrog {
                    assert_eq!(eyes, 3);
                }
            }
        }
    }

    #[test]
    fn mono_practice_keeps_the_same_hits_and_only_the_moving_fight_sheds_voxels() {
        use crate::boss;
        use crate::game::{HandPose, Instance, Play};
        use crate::harness::{HANDS, HEAD, RATE};
        use pulsefire_core::chart::{Hand, NoteKind};
        use pulsefire_core::judge::{Judgement, TargetState};
        use pulsefire_core::Chart;
        use pulsefire_game::{Key, Profile};

        // Each common species on a different row, then two plates and the core.
        let chart = Chart::parse(
            "pulsefire-chart 1\nsong lantern-drift\nseed 1\ndifficulty hard\ntempo 0 96\n\
             tap 1920 1 L d4\ntap 2400 2 R f2\ntap 2880 3 L b1\narmour 3360 4 R d3 n=2 step=480\n",
        )
        .unwrap();
        let run = |calm: bool| {
            let mut profile = Profile::default();
            profile.settings.set(Key::HandColours, 3);
            profile.settings.set(Key::ReduceMotion, i32::from(calm));
            let mut play = Play::new(&chart, RATE, HEAD);
            play.view = crate::app::view_of(&profile, "lantern-drift-practice");
            play.set_boss([1920, 4800].map(|tick| chart.tempo.tick_to_frame(tick, RATE)));
            let mut scene = Scene::default();
            let mut cues = Vec::new();
            let cast = [Dragonfly, Boatman, Tadpole, Bullfrog, Bullfrog, Bullfrog];
            let frogs = BASE_MESHES + Bullfrog as usize;
            for (i, species) in cast.into_iter().enumerate() {
                let tg = play.judge.targets()[i];
                let t = tg.frame as f64 / f64::from(RATE);
                let p = play.judge.position(&tg, tg.frame);
                let at = |m: &Instance| m.pos[..3] == [p.x, p.y, p.z];
                let draw = |play: &Play, scene: &mut Scene| {
                    scene.clear();
                    play.build_scene(
                        tg.frame,
                        t,
                        chart.tempo.beat_at_seconds(t),
                        &[HandPose::default(); 2],
                        scene,
                    );
                };
                draw(&play, &mut scene);
                assert!(scene.lists[MeshId::Ring as usize].iter().any(at));
                let body = scene.lists[BASE_MESHES + species as usize]
                    .iter()
                    .find(|m| at(m))
                    .unwrap();
                let giant = scene.lists[frogs]
                    .iter()
                    .find(|m| m.pos[..3] == boss::CENTRE)
                    .unwrap();
                // First shot is on beat four. The boss takes a whole bar
                // for the same breath that takes the armoured target two beats.
                let width = if calm {
                    1.0
                } else {
                    [1.07, 1.0, 0.93, 1.0][i % 4]
                };
                assert!((giant.scale[0] / boss::SIZE - width).abs() < 1e-5);
                if species == Bullfrog {
                    let width = if calm {
                        1.0
                    } else if i % 2 == 0 {
                        1.07
                    } else {
                        0.93
                    };
                    assert!((body.scale[0] / body.scale[2] - width).abs() < 1e-5);
                }
                let hand = if tg.kind == NoteKind::Right {
                    Hand::Right
                } else {
                    Hand::Left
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
                draw(&play, &mut scene);
                if tg.sub == 0 {
                    let colour = play.view.hands[hand as usize];
                    let trim = enemies::trim(play.view.theme, species, colour, &play.view.hands);
                    let centre = [p.x, p.y, p.z];
                    for tint in [colour, trim] {
                        let chip = scene.lists[MeshId::Cube as usize].iter().any(|m| {
                            // The next plate's rivets are also hand-coloured,
                            // but only 0.16 radii across.
                            m.color[..3] == tint
                                && m.scale[0] > 0.2 * play.judge.radius
                                && (0..3).all(|j| (m.pos[j] - centre[j]).abs() < play.judge.radius)
                        });
                        assert_eq!(chip, !calm, "{species:?} burst {tint:?}");
                    }
                }
            }
            assert!(scene.lists[frogs].is_empty());
            (play.score.score, play.outcomes().to_vec())
        };
        assert_eq!(run(false), run(true));
    }
}
