//! Undertow's sea creatures. The hand colour runs through each face.
//! The long swimming strokes stay behind the timing ring.

// A luminous lure above a mouthful of teeth.
pub(super) const ANGLERFISH: &[&str] = &[
    "...hh", "....t", "..tbb", ".tdhb", "bbddb", "bbbbb", ".tddd", ".bhbh", "...tb",
];

// Pointed mantle and two short arms between the long hooked pair.
pub(super) const SQUID: &[&str] = &[
    "....b", "...bb", "..bbb", ".ttbb", "ttbbb", "..dhb", "..ddb", "..bbb", "...t.",
];
// Shade the length that sweeps behind the ring. A white MONO limb
// there would blend into the rim even with the right depth order.
pub(super) const TENTACLE: &[&str] = &["....t", "bb..t", ".ssst"];

// A broad head, patterned shell and two little hind feet.
pub(super) const SEA_TURTLE: &[&str] = &[
    "..bbb", ".bhdb", ".bddb", "..bbb", ".ttbt", ".tbtb", ".ttbt", "..b..",
];
pub(super) const FLIPPER: &[&str] = &["bb...", "bbss.", ".sstt", "...tt"];

// Short spines all round. The eyes sit above the steel, the puckered
// mouth behind the last plate.
pub(super) const PUFFERFISH: &[&str] = &[
    "..t.t", ".bhdb", ".bddb", "tbbbb", "bbbbb", ".bbtd", ".btbb", "..t.t",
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

    #[test]
    fn full_great_and_perfect_bursts_keep_both_colours_at_every_cell_offset() {
        use crate::debris::{shatter, Burst, Made};

        let mut scene = Scene::default();
        let mut pieces = Vec::new();
        let view = crate::app::view_of(&pulsefire_game::Profile::default(), "undertow");
        let body = view.hands[0];
        for s in [Anglerfish, Squid, SeaTurtle, Pufferfish] {
            // Only the body supplies chips. The tentacles and flippers
            // cannot be the only trim in a creature's picture.
            let cells = enemies::cells(s);
            let trim = enemies::trim(view.theme, s, body, &view.hands);
            for seed in 0..cells.len() as u32 {
                for count in [16, 24] {
                    let burst = Burst {
                        pos: [0.0, 1.6, -7.0],
                        along: [0.0, 0.0, -1.0],
                        radius: 0.36,
                        body,
                        hot: [1.0, 1.0, 1.0],
                        made_of: Some(Made { cells, trim }),
                        force: count as f32 / 24.0, struck: [0.0; 2], hold: 0.0,
                        count,
                        seed,
                    };
                    pieces.clear();
                    shatter(&mut pieces, 24, &burst, 0.0);
                    scene.clear();
                    for chip in &pieces {
                        chip.draw(0.0, &mut scene);
                    }
                    let chips = &scene.lists[MeshId::Cube as usize];
                    for colour in [body, trim] {
                        assert!(
                            chips.iter().any(|c| c.color[..3] == colour),
                            "{s:?}, offset {seed}, {count} chips"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn tentacles_close_each_beat_and_flippers_sweep_back_every_other_beat() {
        let mut scene = Scene::default();
        let mut stroke = |species, beat| {
            scene.clear();
            enemies::draw(&mut scene, species, &stance(beat));
            let body = scene.lists[BASE_MESHES + species as usize][0];
            let part = enemies::limb(species).unwrap().part;
            let pair = &scene.lists[BASE_MESHES + enemies::SPECIES + part];
            assert_eq!(pair.len(), 2);
            // Compare the two outstretched axes without the whole body's lean.
            let [a, b] = [0, 1].map(|i| {
                let rot = math::quat_mul(math::quat_conj(body.rot), pair[i].rot);
                math::quat_rotate(rot, [1.0, 0.0, 0.0])
            });
            assert!((a[0] + b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs() < 1e-5);
            a
        };
        for b in [-2.0, 0.0, 1024.0] {
            for beat in [b, b + 1.0] {
                assert!(stroke(Squid, Some(beat))[1] < -0.9);
                assert!(stroke(Squid, Some(beat + 0.5))[0] > 0.98);
            }
            assert!(stroke(SeaTurtle, Some(b))[1] < -0.45);
            assert!(stroke(SeaTurtle, Some(b + 0.5))[2] < -0.6);
            assert!(stroke(SeaTurtle, Some(b + 1.0))[1] > 0.45);
        }
        for s in [Squid, SeaTurtle] {
            assert!(stroke(s, None)[0] > 0.98);
        }
    }

    #[test]
    fn both_eyes_can_see_the_closed_ring_hand_marks_and_pufferfish_eyes() {
        use pulsefire_core::chart::{cell_angles, Difficulty};
        use pulsefire_core::judge::Arena;

        let meshes = enemies::meshes();
        let mut scene = Scene::default();
        enemies::plates(&mut scene, &stance(None), 2);
        let plate = scene.lists[MeshId::Cube as usize][0];
        // The ring faces us in yaw only. Project onto its plane in units
        // of the largest shell radius, from the lowest and highest rows.
        let radius = Difficulty::Easy.target_radius();
        let distance = Arena::default().strike;
        let views = [
            cell_angles(3.0, 1.0, true).1,
            0.0,
            cell_angles(3.0, 4.0, false).1,
        ]
        .map(|pitch| {
            let (s, c) = pitch.to_radians().sin_cos();
            let (rise, depth) = (distance * s, distance * c);
            let top = plate.pos[1] + plate.scale[1] * 0.5;
            let [back, front] = [-0.5, 0.5].map(|k| {
                let z = plate.pos[2] + k * plate.scale[2];
                (top * depth + z * rise) / (depth - z * radius)
            });
            (rise, depth, back.max(front))
        });
        for s in [Anglerfish, Squid, SeaTurtle, Pufferfish] {
            // Sample all four beats of the lean. A quarter-cycle offset
            // also checks peak lean with the pufferfish fully expanded.
            for (id, beat) in [0, 2]
                .into_iter()
                .flat_map(|id| (0..128).map(move |k| (id, Some(f64::from(k) / 32.0))))
                .chain([(0, None)])
            {
                scene.clear();
                enemies::draw(&mut scene, s, &Stance { id, ..stance(beat) });
                let mut pupils = [false; 2];
                for (list, mesh) in scene.lists[BASE_MESHES..].iter().zip(&meshes) {
                    for item in list {
                        for v in mesh {
                            let local = [0, 1, 2].map(|i| item.scale[i] * v.pos[i]);
                            let p = math::quat_rotate(item.rot, local);
                            let [x, y, z] = [0, 1, 2].map(|i| p[i] + item.pos[i]);
                            // Even behind the ring, the full hand colour must
                            // stay inside it. Normals encode tone by length.
                            let hand = v.nrm.iter().any(|n| n.abs() == Tone::Body as i32 as f32);
                            for (rise, depth, top) in views {
                                let d = depth - z * radius;
                                let py = (y * depth + z * rise) / d;
                                // The farther of the two projected x positions.
                                let px = (x.abs() * depth + 0.032 * z.abs()) / d;
                                assert!(px < 1.40, "{s:?} reaches hand mark at {beat:?}");
                                assert!(
                                    (z < 0.0 && !hand) || px.hypot(py) < 0.98,
                                    "{s:?} cuts ring at {beat:?}"
                                );
                                if s == Pufferfish && v.nrm[2] == Tone::Hot as i32 as f32 {
                                    assert!(py > top + 0.02, "eye behind armour at {beat:?}");
                                    pupils[usize::from(x > 0.0)] = true;
                                }
                            }
                        }
                    }
                }
                if s == Pufferfish {
                    assert_eq!(pupils, [true; 2]);
                }
            }
        }
    }

    #[test]
    fn the_giant_inflates_once_a_bar_and_motion_never_changes_the_shots() {
        use crate::boss;
        use crate::game::{HandPose, Instance, Play};
        use crate::harness::{HANDS, HEAD, RATE};
        use crate::mesh::RING_INNER;
        use pulsefire_core::chart::{Hand, NoteKind};
        use pulsefire_core::judge::{Judgement, TargetState};
        use pulsefire_core::Chart;
        use pulsefire_game::{Key, Profile};

        // One of each common species, then two plates and the core.
        let chart = Chart::parse(
            "pulsefire-chart 1\nsong undertow\nseed 1\ndifficulty hard\ntempo 0 145\n\
             tap 1920 1 L d4\ntap 2400 2 R f2\ntap 2880 3 L b1\narmour 3360 4 R d3 n=2 step=480\n",
        )
        .unwrap();
        let run = |calm: bool| {
            let mut profile = Profile::default();
            profile.settings.set(Key::HandColours, 3); // MONO
            profile.settings.set(Key::ReduceMotion, i32::from(calm));
            let mut play = Play::new(&chart, RATE, HEAD);
            play.view = crate::app::view_of(&profile, "undertow-practice");
            play.set_boss([1920, 4800].map(|tick| chart.tempo.tick_to_frame(tick, RATE)));
            let mut scene = Scene::default();
            let mut cues = Vec::new();
            let cast = [
                Squid, SeaTurtle, Anglerfish, Pufferfish, Pufferfish, Pufferfish,
            ];
            for (i, species) in cast.into_iter().enumerate() {
                let tg = play.judge.targets()[i];
                let t = tg.frame as f64 / f64::from(RATE);
                let p = play.judge.position(&tg, tg.frame);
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
                let at = |m: &&Instance| m.pos[..3] == [p.x, p.y, p.z];
                let ring = scene.lists[MeshId::Ring as usize].iter().find(at).unwrap();
                let body = scene.lists[BASE_MESHES + species as usize]
                    .iter()
                    .find(at)
                    .unwrap();
                let radius = play.judge.radius * tg.radius_scale;
                assert!((ring.scale[0] * RING_INNER - radius).abs() < 1e-5);
                let puffs = &scene.lists[BASE_MESHES + Pufferfish as usize];
                let giant = puffs.iter().find(|m| m.pos[..3] == boss::CENTRE).unwrap();
                let check = |m: &Instance, size: f32, width: f32| {
                    let expected = size * if calm { 1.0 } else { width };
                    assert!((m.scale[0] - expected).abs() < 1e-4);
                    assert_eq!(m.scale[0], m.scale[1]);
                    assert_eq!(m.scale[2], size);
                };
                check(giant, boss::SIZE, [1.02, 0.95, 0.88, 0.95][i % 4]);
                if species == Pufferfish {
                    check(body, radius, [1.02, 0.88][i % 2]);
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
                if i + 1 == cast.len() {
                    draw(&play, &mut scene);
                    assert!(scene.lists[BASE_MESHES + Pufferfish as usize].is_empty());
                }
            }
            (play.score.score, play.outcomes().to_vec())
        };
        assert_eq!(run(false), run(true));
    }
}
