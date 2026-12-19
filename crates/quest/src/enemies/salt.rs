//! Salt Radio. The hare listens to the offbeat snares. The aerial
//! on the receiver swings the same way, at half speed on the giant.

// Leave space above the brow for two long ears. The shaded muzzle
// sits behind the white aim diamond when the hare carries a shield.
pub(super) const HARE: &[&str] = &[
    "....", "....", ".bbb", "bdss", "bdst", ".bbb", ".ttt", ".b..",
];
pub(super) const EAR: &[&str] = &["ttts", "bbb."];

// Bright brow, short bill, dark tail tips and barred flight feathers.
pub(super) const PTARMIGAN: &[&str] = &[".tt", "bdb", "bdt", "bbb", "bsb", ".tt", ".bb", ".d."];
pub(super) const WING: &[&str] = &["ttt", "sss", "ss."];

// Black ear tips, broad cheek fur and a dark button nose.
pub(super) const FOX: &[&str] = &[
    ".d...", ".bt..", ".bbbb", "tbdhb", ".ttbd", "..ttt", "...bb",
];

// Two lit tuning knobs above the steel. The plates come away to
// uncover the speaker grille.
pub(super) const RADIO: &[&str] = &[
    ".....", ".bhdb", ".bddb", "tbbbb", "tbttt", ".bsds", ".bttt", "..b..",
];
pub(super) const AERIAL: &[&str] = &["ssst"];

/// Salt Radio's hook repeats every eight sixteenths. Point straight
/// up on the kick, right on step 3, left on step 6, then back up.
/// Ease to a stop at each accent, including the short return stroke.
pub(super) fn sway(beat: Option<f64>) -> f32 {
    let Some(b) = beat else { return 0.0 };
    let step = (b.rem_euclid(2.0) * 4.0) as f32;
    let (from, to, t) = if step < 3.0 {
        (0.0, 1.0, step / 3.0)
    } else if step < 6.0 {
        (1.0, -1.0, (step - 3.0) / 3.0)
    } else {
        (-1.0, 0.0, (step - 6.0) / 2.0)
    };
    from + (to - from) * t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use crate::enemies::{self, Species::*, Stance};
    use crate::game::Scene;
    use crate::math;
    use crate::mesh::BASE_MESHES;

    fn stance(beat: Option<f64>) -> Stance {
        Stance {
            pos: [0.; 3],
            face: math::QUAT_ID,
            size: 1.,
            body: [1.; 3],
            trim: [0.; 3],
            glow: 1.,
            beat,
            id: 0,
        }
    }

    #[test]
    fn each_salt_radio_note_fits_its_previous_draw_budget() {
        let theme = pulsefire_game::catalogue::theme("salt-radio");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [SnowHare, Ptarmigan, ArcticFox, Radio]);
        let meshes = enemies::meshes();
        let mut scene = Scene::default();
        let mut cost = |s| {
            scene.clear();
            enemies::draw(&mut scene, s, &stance(Some(0.75)));
            let quads = scene.lists[BASE_MESHES..]
                .iter()
                .zip(&meshes)
                .map(|(list, mesh)| list.len() * mesh.len() / 6)
                .sum::<usize>();
            (scene.len(), quads)
        };
        for (new, old) in cast.into_iter().zip([Crab, Owl, Watcher, Drone]) {
            let (n, q) = cost(new);
            let (limit, budget) = cost(old);
            assert!(
                n <= limit && q <= budget,
                "{new:?}: {n}/{limit} instances, {q}/{budget} quads"
            );
        }
    }

    #[test]
    fn ears_and_aerial_lean_together_on_the_two_offbeat_snares() {
        use pulsefire_audio::song::{find, Section, Song};
        use pulsefire_audio::synth::Instr;
        use pulsefire_core::tempo::PPQ;

        let song = Song::generate(find("salt-radio").unwrap());
        let mut scene = Scene::default();
        let mut pose = |beat| {
            scene.clear();
            for s in [SnowHare, Radio] {
                enemies::draw(&mut scene, s, &stance(beat));
            }
            // Measure both ears relative to the face to remove its idle lean.
            let head = scene.lists[BASE_MESHES + SnowHare as usize][0];
            let parts = &scene.lists[BASE_MESHES + enemies::SPECIES..];
            let ears = &parts[enemies::EAR];
            let [a, b] = [0, 1].map(|i| {
                let q = math::quat_mul(math::quat_conj(head.rot), ears[i].rot);
                math::quat_rotate(q, [1., 0., 0.])[0]
            });
            let aerial = parts[enemies::AERIAL][0].rot;
            [a + b, math::quat_rotate(aerial, [1., 0., 0.])[0]]
        };
        let mut seen = [0; 2];
        for e in &song.events {
            if e.section != Section::Drop || e.instr != Instr::Snare || e.salience != 2 {
                continue;
            }
            let beat = e.tick as f64 / f64::from(PPQ);
            let first = beat.rem_euclid(2.0) < 1.0;
            let sign = if first { 1. } else { -1. };
            assert!(pose(Some(beat)).iter().all(|x| x * sign > 0.5));
            seen[usize::from(first)] += 1;
        }
        assert!(seen[0] > 0 && seen[0] == seen[1]);
        for beat in [None, Some(0.), Some(2.), Some(1024.)] {
            assert!(pose(beat).iter().all(|x| x.abs() < 1e-5));
        }
    }

    #[test]
    fn both_eyes_see_clear_rings_and_both_knobs_above_the_plates() {
        use crate::enemies::Tone;
        use crate::mesh::MeshId;
        use pulsefire_core::chart::{cell_angles, Difficulty};
        use pulsefire_core::judge::Arena;

        let meshes = enemies::meshes();
        let mut scene = Scene::default();
        enemies::plates(&mut scene, &stance(None), 2);
        let plate = scene.lists[MeshId::Cube as usize][0];
        let top = plate.pos[1] + 0.5 * plate.scale[1];

        // The ring turns in yaw only. Project onto its plane in shell
        // radii from the lowest seated and highest standing sightlines.
        let mut views = Vec::new();
        for pitch in [
            cell_angles(3., 1., true).1,
            0.,
            cell_angles(3., 4., false).1,
        ] {
            let (sin, cos) = pitch.to_radians().sin_cos();
            let strike = Arena::default().strike;
            for radius in [
                Difficulty::Easy.target_radius(),
                Difficulty::Expert.target_radius(),
            ] {
                let depth = strike * cos;
                let py = move |y, z| (depth * y + strike * sin * z) / (depth - radius * z);
                let [a, b] = [-0.5, 0.5].map(|k| py(top, plate.pos[2] + k * plate.scale[2]));
                views.push((depth, radius, py, a.max(b)));
            }
        }
        for s in [SnowHare, Ptarmigan, ArcticFox, Radio] {
            // The 3+3+2 repeats after two beats. Include every initial
            // phase of the slower body lean and the motionless pose.
            let moving = (0..8).flat_map(|id| {
                (0..64).map(move |k| Stance {
                    id,
                    ..stance(Some(f64::from(k) / 32.))
                })
            });
            for st in moving.chain([stance(None)]) {
                scene.clear();
                enemies::draw_timed(&mut scene, s, &st, Some(0.));
                let mut knobs = [false; 2];
                for (list, mesh) in scene.lists[BASE_MESHES..].iter().zip(&meshes) {
                    for item in list {
                        for v in mesh {
                            let p = math::quat_rotate(
                                item.rot,
                                [0, 1, 2].map(|i| v.pos[i] * item.scale[i]),
                            );
                            let [x, y, z] = [0, 1, 2].map(|i| item.pos[i] + p[i]);
                            for &(depth, radius, py, edge) in &views {
                                // Use the farther-out projection of the two eyes.
                                // The ring's inner edge is 0.995 at its narrowest.
                                let px = (x.abs() * depth + 0.032 * z.abs()) / (depth - radius * z);
                                let y = py(y, z);
                                assert!(
                                    px.hypot(y) < 0.98,
                                    "{s:?} touches ring at {:?}: {px}, {y}",
                                    st.beat
                                );
                                if s == Radio && v.nrm[2] == Tone::Hot as i32 as f32 {
                                    assert!(y > edge + 0.02, "knob behind plate");
                                    knobs[usize::from(x > 0.)] = true;
                                }
                            }
                        }
                    }
                }
                if s == Radio {
                    assert_eq!(knobs, [true; 2]);
                }
            }
        }
    }

    #[test]
    fn last_snare_turns_the_two_aerials_apart_without_moving_the_shot() {
        use crate::boss;
        use crate::game::{HandPose, Play};
        use crate::harness::{HANDS, HEAD, RATE};
        use crate::mesh::{MeshId, RING_INNER};
        use pulsefire_core::chart::{Hand, NoteKind};
        use pulsefire_core::judge::{Judgement, TargetState};
        use pulsefire_core::Chart;
        use pulsefire_game::{Key, Profile};

        // The radio's three hits land on the 3+3+2 figure at beats
        // 8, 8.75 and 9.5. At the last one the giant is at beat 4.75.
        let chart = Chart::parse(
            "pulsefire-chart 1\nsong salt-radio\nseed 1\ndifficulty hard\ntempo 0 104\n\
             tap 1920 1 L d4\ntap 2400 2 R f2\ntap 2880 3 L b1\narmour 3840 4 R d3 n=2 step=360\n",
        )
        .unwrap();
        let run = |still: bool| {
            let mut profile = Profile::default();
            profile.settings.set(Key::HandColours, 3);
            profile.settings.set(Key::ReduceMotion, i32::from(still));
            let mut play = Play::new(&chart, RATE, HEAD);
            play.view = crate::app::view_of(&profile, "salt-radio-practice");
            play.set_boss([1920, 4800].map(|tick| chart.tempo.tick_to_frame(tick, RATE)));
            let mut scene = Scene::default();
            let mut cues = Vec::new();
            let mut outcomes = Vec::new();
            let aerial = BASE_MESHES + enemies::SPECIES + enemies::AERIAL;
            let cast = [Ptarmigan, ArcticFox, SnowHare, Radio, Radio, Radio];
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
                let at = |m: &crate::game::Instance| m.pos[..3] == [p.x, p.y, p.z];
                let ring = scene.lists[MeshId::Ring as usize]
                    .iter()
                    .find(|m| at(m))
                    .unwrap();
                let radius = play.judge.radius * tg.radius_scale;
                assert!((ring.scale[0] * RING_INNER - radius).abs() < 1e-5);
                assert!(scene.lists[BASE_MESHES + species as usize].iter().any(at));
                if i + 1 == cast.len() {
                    let parts = &scene.lists[aerial];
                    assert_eq!(parts.len(), 2);
                    for size in [boss::SIZE, radius] {
                        let rod = parts.iter().find(|m| m.scale[2] == size).unwrap();
                        let x = math::quat_rotate(rod.rot, [1., 0., 0.])[0];
                        if still {
                            assert!(x.abs() < 1e-5);
                        } else if size == boss::SIZE {
                            assert!(x > 0.6);
                        } else {
                            assert!(x < -0.6);
                        }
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
                if i + 1 == cast.len() {
                    draw(&play, &mut scene);
                    assert!(scene.lists[aerial].is_empty());
                    assert!(scene.lists[BASE_MESHES + Radio as usize].is_empty());
                }
            }
            (play.score.score, outcomes)
        };
        assert_eq!(run(false), run(true));
    }
}
