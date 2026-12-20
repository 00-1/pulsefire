//! The meadow in Static Bloom. Petals and wings move behind the faces
//! so the timing ring can close in front of them.

// A bright stamen and a short stem between two tipped petals.
pub(super) const TULIP: &[&str] = &[
    "...h", "..bt", ".bbb", ".dhb", ".ddb", ".bbb", "..tt", "...t", "...t",
];
pub(super) const PETAL: &[&str] = &["...tt", ".bbtt", "bbbt.", "bbb.."];

// Antennae, a dark band across the belly and a single sting.
pub(super) const BUMBLEBEE: &[&str] = &[
    "..t..", "..tbb", ".bbbb", ".bdhb", ".bddb", ".bbbb", ".dddd", "..ttt", "....d",
];
pub(super) const BEE_WING: &[&str] = &["..hh", ".hhh", "thhh", "tt.."];

// A seed hanging from its tuft of down.
pub(super) const DANDELION: &[&str] = &[
    "..h.h", ".hht.", "htttt", "....t", ".bbbb", ".bdhb", ".bddb", "..bbb",
];

// The eyes sit above the armour. Its last plate hides a smile.
pub(super) const SUNFLOWER: &[&str] = &[
    "..tt", ".bbb", "bdhb", "bddb", "tbbb", "bbdb", ".bbd", "..tt",
];
// Four long petals in the trim colour echo the flowers on the hills.
// The four in between carry the hand colour beyond the armour.
pub(super) const COROLLA: &[&str] = &[
    ".....tt", "..bb.tt", ".bbb.tt", ".bbbbbb", "...bbbb", "tttbbbb", "tttbbbb",
    "tttbbbb", "...bbbb", ".bbbbbb", ".bbb.tt", "..bb.tt", ".....tt",
];

/// Fully open on the beat. Reduce Motion holds this pose. The giant
/// receives the beat at half speed, so it opens once a bar.
pub(super) fn opening(beat: Option<f64>, rate: f64) -> f32 {
    beat.map_or(1.0, |b| 0.5 + 0.5 * super::turn(b * rate).cos())
}

#[cfg(test)]
mod tests {
    use crate::enemies::{self, Species::*, Stance};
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
    fn one_tulip_opening_and_two_wingbeats_per_beat() {
        let mut scene = Scene::default();
        // Measure the drawn pair in the body's frame, without its lean.
        let mut tip = |species, part: usize, beat| {
            scene.clear();
            enemies::draw(&mut scene, species, &stance(beat));
            let body = scene.lists[BASE_MESHES + species as usize][0];
            let pair = &scene.lists[BASE_MESHES + enemies::SPECIES + part];
            assert_eq!(pair.len(), 2);
            let [l, r] = [0, 1].map(|i| {
                let rot = math::quat_mul(math::quat_conj(body.rot), pair[i].rot);
                math::quat_rotate(rot, [1.0, 0.0, 0.0])
            });
            assert!((l[0] + r[0]).abs() + (l[1] - r[1]).abs() < 1e-5);
            [l[0].abs(), l[1]]
        };
        for b in [-2.0, 0.0, 512.0] {
            assert!(tip(Tulip, enemies::PETAL, Some(b))[0] > 0.98);
            assert!(tip(Tulip, enemies::PETAL, Some(b + 0.5))[0] < 0.55);
            for half in [b, b + 0.5] {
                assert!(tip(Bumblebee, enemies::BEE_WING, Some(half))[1] > 0.5);
                assert!(tip(Bumblebee, enemies::BEE_WING, Some(half + 0.25))[1] < -0.5);
            }
        }
        assert!(tip(Tulip, enemies::PETAL, None)[0] > 0.98);
    }

    #[test]
    fn every_perfect_burst_includes_the_body_and_trim() {
        use crate::debris::{shatter, Burst, Made};

        let view = crate::app::view_of(&pulsefire_game::Profile::default(), "static-bloom");
        let body = view.hands[0];
        let mut scene = Scene::default();
        let mut pieces = Vec::new();
        for species in [Tulip, Bumblebee, Dandelion, Sunflower] {
            let cells = enemies::cells(species);
            let trim = enemies::trim(view.theme, species, body, &view.hands);
            for seed in 0..cells.len() as u32 {
                let burst = Burst {
                    pos: [0.0, 1.6, -7.0],
                    along: [0.0, 0.0, -1.0],
                    radius: 0.36,
                    body,
                    hot: [1.0, 0.95, 0.7],
                    made_of: Some(Made { cells, trim }),
                    force: 1.0, struck: [0.0; 2], hold: 0.0,
                    count: 24,
                    seed,
                };
                pieces.clear();
                scene.clear();
                shatter(&mut pieces, 24, &burst, 0.0);
                for p in &pieces {
                    p.draw(0.0, &mut scene);
                }
                for colour in [body, trim] {
                    assert!(scene.lists[MeshId::Cube as usize].iter().any(|c| c.color[..3] == colour), "{species:?} seed {seed}");
                }
            }
        }
    }

    #[test]
    fn meadow_creatures_fit_the_previous_draw_budgets_and_clear_the_ring_and_hand_marks() {
        let theme = pulsefire_game::catalogue::theme("static-bloom");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [Tulip, Bumblebee, Dandelion, Sunflower]);
        // Per note ID, including both sides of each pair. Previously
        // Sprout, Moth, Hopper and Beetle, in that order.
        let budgets = [(3, 110), (3, 140), (1, 91), (3, 154)];
        let meshes = enemies::meshes();
        let mut scene = Scene::default();
        for (species, (instances, quads)) in cast.into_iter().zip(budgets) {
            for beat in (0..128).map(|k| Some(f64::from(k) / 32.0)).chain([None]) {
                scene.clear();
                enemies::draw(&mut scene, species, &stance(beat));
                assert!(scene.len() <= instances);
                let mut corners = 0;
                for (list, mesh) in scene.lists[BASE_MESHES..].iter().zip(&meshes) {
                    corners += list.len() * mesh.len();
                    for item in list {
                        for v in mesh {
                            let p = math::quat_rotate(item.rot, [0, 1, 2].map(|i| item.scale[i] * v.pos[i]));
                            let [x, y, z] = [0, 1, 2].map(|i| p[i] + item.pos[i]);
                            // Inside or behind the ring at radius 1, and short
                            // of either hand mark's inner edge at 1.42.
                            assert!(x.hypot(y) < 0.96 || z < 0.0, "{species:?} cuts ring at {beat:?}");
                            assert!(x.abs() < 1.4, "{species:?} reaches hand mark at {beat:?}");
                        }
                    }
                }
                assert!(corners <= 6 * quads, "{species:?}: {} quads", corners / 6);
            }
        }
    }

    #[test]
    fn the_sunflower_opens_once_a_bar_behind_the_same_six_perfect_shots() {
        use crate::boss;
        use crate::game::{HandPose, Play};
        use crate::harness::{HEAD, RATE};
        use pulsefire_core::chart::{Hand, NoteKind};
        use pulsefire_core::judge::{Judgement, TargetState};
        use pulsefire_core::Chart;

        // One of each common creature, then a three-hit sunflower.
        let chart = Chart::parse(
            "pulsefire-chart 1\nsong static-bloom\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\n\
             tap 1920 1 L b3\ntap 2400 2 R f3\ntap 2880 3 any d2\narmour 3360 4 R e3 n=2 step=480\n",
        ).unwrap();
        let mut scene = Scene::default();
        let mut moving = Play::new(&chart, RATE, HEAD);
        let mut still = Play::new(&chart, RATE, HEAD);
        for play in [&mut moving, &mut still] {
            play.view = crate::app::view_of(&pulsefire_game::Profile::default(), "static-bloom-practice");
            play.set_boss([1920, 4800].map(|tick| chart.tempo.tick_to_frame(tick, RATE)));
        }
        still.view.reduce_motion = true;
        let petals = BASE_MESHES + enemies::SPECIES + enemies::COROLLA;
        let targets = [Bumblebee, Dandelion, Tulip, Sunflower, Sunflower, Sunflower];
        let mut cues = Vec::new();
        for (i, species) in targets.into_iter().enumerate() {
            let tg = moving.judge.targets()[i];
            let p = moving.judge.position(&tg, tg.frame);
            let hand = if tg.kind == NoteKind::Right { Hand::Right } else { Hand::Left };
            let aim = HandPose { pos: HEAD, rot: math::quat_look([p.x, p.y - HEAD[1], p.z]), valid: true };
            let t = tg.frame as f64 / f64::from(RATE);
            let draw = |play: &Play, scene: &mut Scene| {
                scene.clear();
                play.build_scene(tg.frame, t, chart.tempo.beat_at_seconds(t), &[HandPose::default(); 2], scene);
            };
            for play in [&mut moving, &mut still] {
                draw(play, &mut scene);
                let at = |m: &crate::game::Instance| m.pos[..3] == [p.x, p.y, p.z];
                assert!(scene.lists[BASE_MESHES + species as usize].iter().any(at));
                assert!(scene.lists[MeshId::Ring as usize].iter().any(at));
                let giant = scene.lists[petals].iter().find(|m| m.scale[2] == boss::SIZE).unwrap();
                let spread = giant.scale[0] / boss::SIZE;
                if play.view.reduce_motion || i % 4 == 0 {
                    assert!((spread - 1.0).abs() < 1e-5);
                } else if i % 4 == 2 {
                    assert!(spread < 0.8);
                }
                if species == Sunflower {
                    let flower = scene.lists[petals].iter().find(|m| m.scale[2] < boss::SIZE).unwrap();
                    assert_eq!(flower.scale[0] == flower.scale[2], play.view.reduce_motion || i % 2 == 0);
                }
                cues.clear();
                play.shoot(tg.frame, hand, aim, t, &mut cues);
                play.update(tg.frame, t, &mut cues);
                assert_eq!(play.judge.state(i), TargetState::Done(Judgement::Perfect));
                if i + 1 == targets.len() {
                    draw(play, &mut scene);
                    assert!(scene.lists[petals].is_empty());
                }
            }
            assert_eq!(moving.outcomes(), still.outcomes());
        }
        assert_eq!(moving.score.score, still.score.score);
    }
}
