//! Parallax Engine's railway. The signal clears as the ring closes.
//! The locomotive's coupling rods run a quarter turn apart.

// One coloured lamp in a dark housing. Keep the hand colour on
// the caps, clear of a guard's white aim diamond on either side.
pub(super) const SEMAPHORE: &[&str] = &[
    "..bb", ".tbb", ".tsb", ".sdd", ".sdt", ".sdd", ".tsb", ".tbb", "..tb",
];
pub(super) const FLAG: &[&str] = &["sttst", "sttst"];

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
    use crate::enemies::{self, Species::*, Stance, Tone, EDGE, SPECIES};
    use crate::game::{Instance, Scene, RING_SECS};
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

    #[test]
    fn every_hard_drop_has_all_three_machines_on_unshielded_taps() {
        use pulsefire_audio::song::{find, Section, Song};
        use pulsefire_core::chart::{Difficulty, NoteKind, Shape};
        use pulsefire_core::tempo::PPQ;

        let spec = find("parallax-engine").unwrap();
        let theme = pulsefire_game::catalogue::theme(spec.id);
        let chart = Song::generate(spec).chart(Difficulty::Hard);
        let mut start = 0;
        let mut drops = 0;
        for &(section, bars) in spec.sections {
            let end = start + u64::from(bars) * 4 * u64::from(PPQ);
            if section == Section::Drop {
                drops += 1;
                for s in [Semaphore, Boiler, Flywheel] {
                    assert!(
                        chart.notes.iter().any(|n| {
                            (start..end).contains(&n.tick)
                                && n.shape == Shape::Tap
                                && n.kind != NoteKind::Mine
                                && enemies::common(theme, n.id) == s
                        }),
                        "{s:?} absent from drop {drops}"
                    );
                }
            }
            start = end;
        }
        assert!(drops > 0);
    }

    #[test]
    fn signal_follows_the_ring_even_between_beats_and_flywheel_turns_once_in_eight() {
        let mut scene = Scene::default();
        let mut axis = |s, part: usize, beat, secs| {
            scene.clear();
            enemies::draw_timed(&mut scene, s, &stance(beat), Some(secs));
            let body = scene.lists[BASE_MESHES + s as usize][0];
            let limb = scene.lists[BASE_MESHES + SPECIES + part][0];
            // Remove the lean to measure the motion about the pivot.
            let rot = math::quat_mul(math::quat_conj(body.rot), limb.rot);
            math::quat_rotate(rot, [1.0, 0.0, 0.0])
        };
        for b in [-0.5, 0.0, 6.5, 1024.75] {
            let mut angle = |k| axis(Semaphore, enemies::FLAG, Some(b), RING_SECS * k)[1].asin();
            assert!(angle(0.5).abs() < 1e-5);
            assert!((angle(0.25).to_degrees() - 22.5).abs() < 1e-4);
            assert!((angle(0.0).to_degrees() - 45.0).abs() < 1e-4);
            assert_eq!(angle(0.0), angle(-0.1));
        }
        for (beat, x, y) in [(0., 1., 0.), (2., 0., 1.), (4., -1., 0.), (8., 1., 0.)] {
            let p = axis(Flywheel, enemies::SPOKES, Some(beat), 0.0);
            assert!((p[0] - x).abs() + (p[1] - y).abs() < 1e-5);
        }
        for (s, part) in [(Semaphore, enemies::FLAG), (Flywheel, enemies::SPOKES)] {
            assert_eq!(axis(s, part, None, 0.0), [1.0, 0.0, 0.0]);
        }
    }

    #[test]
    fn both_eyes_see_the_ring_hand_marks_and_cab_lamps_over_the_plates() {
        use pulsefire_core::chart::{cell_angles, Difficulty};
        use pulsefire_core::judge::Arena;

        let meshes = enemies::meshes();
        let mut scene = Scene::default();
        enemies::plates(&mut scene, &stance(None), 2);
        let plate = scene.lists[MeshId::Cube as usize][0];
        let radius = Difficulty::Easy.target_radius();
        let distance = Arena::default().strike;
        // Project onto the upright ring at the bottom seated row, eye
        // level and the top standing row. Distances are in shell radii.
        let views = [
            cell_angles(3., 1., true).1,
            0.,
            cell_angles(3., 4., false).1,
        ]
        .map(|pitch| {
            let (s, c) = pitch.to_radians().sin_cos();
            let (depth, rise) = (distance * c, distance * s);
            let project = move |y, z| (y * depth + z * rise) / (depth - z * radius);
            let top = plate.pos[1] + 0.5 * plate.scale[1];
            let [a, b] = [-0.5, 0.5].map(|k| project(top, plate.pos[2] + k * plate.scale[2]));
            (depth, project, a.max(b))
        });
        for s in [Semaphore, Boiler, Flywheel, Locomotive] {
            for beat in (0..128).map(|k| Some(f64::from(k) / 16.0)).chain([None]) {
                scene.clear();
                let remaining = beat.map(|b| RING_SECS * 0.5 * b.fract() as f32);
                enemies::draw_timed(&mut scene, s, &stance(beat), remaining);
                let mut lamps = [false; 2];
                for (list, mesh) in scene.lists[BASE_MESHES..].iter().zip(&meshes) {
                    for item in list {
                        for v in mesh {
                            let local = [0, 1, 2].map(|i| item.scale[i] * v.pos[i]);
                            let p = math::quat_rotate(item.rot, local);
                            let [x, y, z] = [0, 1, 2].map(|i| p[i] + item.pos[i]);
                            // A white MONO face can merge with the ring
                            // even if the depth test draws it behind.
                            let bright = v.nrm.iter().any(|n| {
                                n.abs() == Tone::Body as i32 as f32
                                    || n.abs() == Tone::Hot as i32 as f32
                            });
                            for (depth, project, edge) in &views {
                                let py = project(y, z);
                                // Whichever eye projects the point farther out.
                                let px = (x.abs() * depth + 0.032 * z.abs()) / (depth - z * radius);
                                assert!(px < 1.40, "{s:?} touches hand bar at {beat:?}");
                                assert!(
                                    (z < 0. && !bright) || px.hypot(py) < 0.98,
                                    "{s:?} crosses ring at {beat:?}"
                                );
                                if s == Locomotive && v.nrm[2] == Tone::Hot as i32 as f32 {
                                    assert!(py > edge + 0.02, "cab lamp behind plate");
                                    lamps[usize::from(x > 0.0)] = true;
                                }
                            }
                        }
                    }
                }
                if s == Locomotive {
                    assert_eq!(lamps, [true; 2]);
                }
            }
        }
    }

    #[test]
    fn full_great_and_perfect_bursts_keep_the_hand_colour_and_trim() {
        use crate::debris::{shatter, Burst, Made};
        let mut scene = Scene::default();
        let mut chips = Vec::new();
        let view = crate::app::view_of(&pulsefire_game::Profile::default(), "parallax-engine");
        let body = view.hands[0];
        for s in [Semaphore, Boiler, Flywheel, Locomotive] {
            let cells = enemies::cells(s);
            let trim = enemies::trim(view.theme, s, body, &view.hands);
            // Shatter selects only body voxels, starting at the note's
            // offset. A machine can't carry all its trim on the limbs.
            for seed in 0..cells.len() as u32 {
                for count in [16, 24] {
                    chips.clear();
                    let burst = Burst {
                        pos: [0., 1.6, -7.],
                        along: [0., 0., -1.],
                        radius: 0.36,
                        body,
                        hot: [1.; 3],
                        made_of: Some(Made { cells, trim }),
                        force: count as f32 / 24., struck: [0.0; 2], hold: 0.0,
                        count,
                        seed,
                    };
                    shatter(&mut chips, 24, &burst, 0.);
                    scene.clear();
                    for chip in &chips {
                        chip.draw(0., &mut scene);
                    }
                    let cubes = &scene.lists[MeshId::Cube as usize];
                    for colour in [body, trim] {
                        assert!(
                            cubes.iter().any(|c| c.color[..3] == colour),
                            "{s:?}, {count} chips, offset {seed}"
                        );
                    }
                }
            }
        }
    }

    // Check both rods in cab coordinates. The boss and its armoured
    // target can be on screen at the same time, at different scales.
    fn check_rods(scene: &Scene, cab: &Instance, beat: Option<f64>) {
        let size = cab.scale[2];
        let rods = &scene.lists[BASE_MESHES + SPECIES + enemies::ROD];
        let mut seen = [false; 2];
        for rod in rods.iter().filter(|r| r.scale[2] == size) {
            let local = math::quat_conj(cab.rot);
            let delta = [0, 1, 2].map(|i| (rod.pos[i] - cab.pos[i]) / (size * EDGE));
            let [x, y, _] = math::quat_rotate(local, delta);
            let left = usize::from(x < 0.);
            seen[left] = true;
            let upright = math::quat_rotate(math::quat_mul(local, rod.rot), [0., 1., 0.]);
            assert!((upright[1] - 1.).abs() < 1e-5);
            let (dx, dy) = beat.map_or((0., 0.), |b| {
                let (sin, cos) = (b * std::f64::consts::PI).sin_cos();
                if left == 0 {
                    (sin, cos)
                } else {
                    (cos, -sin)
                }
            });
            assert!((x.abs() - 2.6 - 0.9 * dx as f32).abs() < 1e-4);
            assert!((y + 0.5 - 0.9 * dy as f32).abs() < 1e-4);
        }
        assert_eq!(seen, [true; 2]);
    }

    #[test]
    fn the_giant_runs_at_half_speed_and_mono_practice_scores_identically_with_motion_off() {
        use crate::boss;
        use crate::game::{HandPose, Play};
        use crate::harness::{HANDS, HEAD, RATE};
        use crate::mesh::RING_INNER;
        use pulsefire_core::chart::{Hand, NoteKind};
        use pulsefire_core::judge::{Judgement, TargetState};
        use pulsefire_core::Chart;
        use pulsefire_game::{Key, Profile};

        // One of each machine, including an offbeat signal and two plates.
        let chart = Chart::parse(
            "pulsefire-chart 1\nsong parallax-engine\nseed 1\ndifficulty hard\ntempo 0 160\n\
             tap 1920 1 L d4\ntap 2400 2 R f2\ntap 3120 3 L b1\narmour 3840 4 R d3 n=2 step=240\n",
        )
        .unwrap();
        let run = |calm: bool| {
            let mut profile = Profile::default();
            profile.settings.set(Key::HandColours, 3);
            profile.settings.set(Key::ReduceMotion, i32::from(calm));
            let mut play = Play::new(&chart, RATE, HEAD);
            play.view = crate::app::view_of(&profile, "parallax-engine-practice");
            play.set_boss([1920, 4800].map(|tick| chart.tempo.tick_to_frame(tick, RATE)));
            let mut scene = Scene::default();
            let mut cues = Vec::new();
            let mut outcomes = Vec::new();
            let cast = [
                Boiler, Flywheel, Semaphore, Locomotive, Locomotive, Locomotive,
            ];
            for (i, species) in cast.into_iter().enumerate() {
                let tg = play.judge.targets()[i];
                let t = tg.frame as f64 / f64::from(RATE);
                let beat = chart.tempo.beat_at_seconds(t);
                let p = play.judge.position(&tg, tg.frame);
                let draw = |play: &Play, scene: &mut Scene| {
                    scene.clear();
                    play.build_scene(tg.frame, t, beat, &[HandPose::default(); 2], scene);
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
                if species == Locomotive {
                    check_rods(&scene, body, (!calm).then_some(beat));
                }
                let engines = &scene.lists[BASE_MESHES + Locomotive as usize];
                let giant = engines.iter().find(|m| m.pos[..3] == boss::CENTRE).unwrap();
                check_rods(&scene, giant, (!calm).then_some(beat * 0.5));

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
                outcomes.extend_from_slice(play.outcomes());
                if i + 1 == cast.len() {
                    draw(&play, &mut scene);
                    assert!(scene.lists[BASE_MESHES + Locomotive as usize].is_empty());
                    assert!(scene.lists[BASE_MESHES + SPECIES + enemies::ROD].is_empty());
                }
            }
            (play.score.score, outcomes)
        };
        assert_eq!(run(false), run(true));
    }
}
