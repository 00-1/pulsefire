//! Ember Relay's forge. White-hot tools work behind the hand-coloured
//! bodies, leaving the timing ring in front even at full extension.

// The furnace and crucible carry the same hot metal. Redder than the
// amber hand, and still subject to the usual hand and body hue checks.
pub(super) const EMBER: [f32; 3] = [1.0, 0.06, 0.25];

// A pot with a wide lip and sparks leaping out of it.
pub(super) const CRUCIBLE: &[&str] = &[
    "....h", "..h.t", "ttttt", "bbbbb", ".bddd", ".bdhh", ".bbbb", "..ttt",
];

// A capped chimney between two independently driven hammers.
pub(super) const STAMPER: &[&str] = &[
    "..ttt", "...bb", "..bbb", ".bbbb", ".bdhb", ".bddb", ".bbbb", "..ttt", "..t..",
];
pub(super) const HAMMER: &[&str] = &[".tt.", ".tt.", "bbb.", "..s.", ".ttt", ".hhh"];

// One folded panel across the back, narrowing to blow through the nozzle.
pub(super) const BELLOWS: &[&str] = &[
    "...th", "...tb", "..bbb", ".bdhb", ".bddb", "..bbb", "...tt", "....t",
];
pub(super) const FOLDS: &[&str] = &[
    "t.t....", "t.t....", "tbtbbbb", "tbtbbbb", "tbtbbbb", "t.t....", "t.t....",
];

// Twin stacks and a barred firebox revealed as the plates break off.
// Both hot ends of the press ride on the same crossbar.
pub(super) const FURNACE: &[&str] = &[
    "..h..", "..t..", ".bbbb", ".bdhb", ".bddb", ".bbbb", ".btht", ".btht", "..ttt",
];
pub(super) const PRESS: &[&str] = &["tt.....", "tt.....", "tbbbbbb", "tt.....", "hh....."];

/// Height in voxels. Wind up for one beat, hang for half a beat, then
/// accelerate down to strike. The boss receives the beat at half speed.
pub(super) fn lift(beat: Option<f64>, side: f32) -> f32 {
    let Some(b) = beat else { return 0.0 };
    let t = (b + if side < 0.0 { 1.0 } else { 0.0 }).rem_euclid(2.0) as f32;
    let travel = (1.0 - t).max(2.0 * t - 3.0).max(0.0);
    2.0 - 4.0 * travel * travel
}

/// Tight on the beat, fully open on the offbeat. Reduce Motion leaves
/// the folds open and both hammers level.
pub(super) fn spread(beat: Option<f64>) -> f32 {
    beat.map_or(1.0, |b| 0.875 - 0.175 * super::turn(b).cos())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enemies::{self, Species::*, Stance};
    use crate::game::Scene;
    use crate::math;
    use crate::mesh::{MeshId, BASE_MESHES};

    #[test]
    fn the_hammers_take_turns_and_the_bellows_close_on_the_beat() {
        for b in [-2.0, 0.0, 512.0] {
            let heights = |t| [1.0, -1.0].map(|side| lift(Some(b + t), side));
            assert_eq!(heights(0.0), [-2.0, 2.0]);
            assert_eq!(heights(0.5), [1.0, 2.0]);
            assert_eq!(heights(0.75)[1], 1.0);
            assert_eq!(heights(1.0), [2.0, -2.0]);
            assert_eq!(heights(2.0), heights(0.0));
            assert!(spread(Some(b)) < 0.71 && spread(Some(b + 0.5)) > 1.04);
        }
        assert_eq!((lift(None, -1.0), lift(None, 1.0), spread(None)), (0.0, 0.0, 1.0));
    }

    #[test]
    fn forge_fits_the_previous_draw_budget_and_keeps_the_ring_and_hand_marks_clear() {
        let theme = pulsefire_game::catalogue::theme("ember-relay");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [Crucible, Stamper, Bellows, Furnace]);
        // Instances and quads, including both limbs, on the very same note IDs
        // as Lantern, Beetle, Owl and Gearbot respectively.
        let budgets = [(1, 72), (3, 154), (3, 142), (2, 115)];
        let meshes = enemies::meshes();
        let mut scene = Scene::default();
        for (species, (instances, quads)) in cast.into_iter().zip(budgets) {
            for beat in (0..128).map(|k| Some(f64::from(k) / 32.0)).chain([None]) {
                scene.clear();
                let stance = Stance {
                    pos: [0.0; 3],
                    face: math::QUAT_ID,
                    size: 1.0,
                    body: [1.0; 3],
                    trim: [0.0; 3],
                    glow: 1.0,
                    beat,
                    id: 0,
                };
                enemies::draw(&mut scene, species, &stance);
                assert_eq!(scene.lists[BASE_MESHES + species as usize].len(), 1);
                assert!(scene.len() <= instances);
                let mut corners = 0;
                for (list, mesh) in scene.lists[BASE_MESHES..].iter().zip(&meshes) {
                    corners += list.len() * mesh.len();
                    for item in list {
                        for v in mesh {
                            let p = math::quat_rotate(item.rot, [0, 1, 2].map(|i| item.scale[i] * v.pos[i]));
                            let [x, y, z] = [0, 1, 2].map(|i| p[i] + item.pos[i]);
                            // The ring closes at radius 1. The hand bar starts at 1.42.
                            assert!(x.hypot(y) < 0.96 || z < 0.0, "{species:?} cuts the ring at {beat:?}");
                            assert!(x.abs() < 1.4, "{species:?} reaches the hand mark at {beat:?}");
                        }
                    }
                }
                assert!(corners <= quads * 6, "{species:?}: {} quads", corners / 6);
            }
        }
    }

    #[test]
    fn a_full_burst_carries_both_machine_colours_for_every_starting_cell() {
        use crate::debris::{shatter, Burst, Made};

        let mut scene = Scene::default();
        let mut pieces = Vec::new();
        let view = crate::app::view_of(&pulsefire_game::Profile::default(), "ember-relay");
        let body = view.hands[0];
        for species in [Crucible, Stamper, Bellows, Furnace] {
            let trim = enemies::trim(view.theme, species, body, &view.hands);
            let cells = enemies::cells(species);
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
                scene.clear();
                pieces.clear();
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
    fn hard_drop_machines_line_up_with_the_same_shots_with_or_without_the_giant() {
        use crate::boss;
        use crate::game::{HandPose, Play};
        use crate::harness::{HEAD, RATE};
        use pulsefire_audio::song::{find, Song};
        use pulsefire_core::chart::{Difficulty, Hand, NoteKind, Shape};
        use pulsefire_core::judge::{Form, Judgement, TargetState};
        use pulsefire_core::tempo::PPQ;

        // Keep the taps and complete armour sequences of the boss fight
        // with the chart's own note IDs, lanes, hands and tempo.
        let spec = find("ember-relay").unwrap();
        let mut chart = Song::generate(spec).chart(Difficulty::Hard);
        let bars = spec.boss_bars();
        let ticks = [bars.start, bars.end].map(|bar| bar * 4 * u64::from(PPQ));
        chart.notes.retain(|note| {
            let end = match note.shape {
                Shape::Tap if note.kind != NoteKind::Mine => note.tick,
                Shape::Armour { n, step } => note.tick + u64::from(n) * step,
                _ => return false,
            };
            note.tick >= ticks[0] && end < ticks[1]
        });
        let mut plain = Play::new(&chart, RATE, HEAD);
        let mut forge = Play::new(&chart, RATE, HEAD);
        forge.view = crate::app::view_of(&pulsefire_game::Profile::default(), spec.id);
        forge.set_boss(ticks.map(|tick| chart.tempo.tick_to_frame(tick, RATE)));
        let mut scene = Scene::default();
        let mut seen = [false; 3];
        let mut cues = Vec::new();
        let draw_at = |play: &Play, frame: i64, t: f64, scene: &mut Scene| {
            scene.clear();
            play.build_scene(frame, t, chart.tempo.beat_at_seconds(t), &[HandPose::default(); 2], scene);
        };
        let giant = |scene: &Scene| scene.lists[BASE_MESHES + Furnace as usize].iter().any(|m| m.pos[..3] == boss::CENTRE);
        for i in 0..plain.judge.targets().len() {
            let tg = plain.judge.targets()[i];
            let p = plain.judge.position(&tg, tg.frame);
            let t = tg.frame as f64 / f64::from(RATE);
            draw_at(&forge, tg.frame, t, &mut scene);
            assert!(giant(&scene));
            let at = |m: &crate::game::Instance| m.pos[..3] == [p.x, p.y, p.z];
            assert!(scene.lists[MeshId::Ring as usize].iter().any(at));
            if matches!(tg.form, Form::Armour { .. }) {
                assert!(scene.lists[BASE_MESHES + Furnace as usize].iter().any(at));
            } else {
                let slot = [Crucible, Stamper, Bellows].iter().position(|s| scene.lists[BASE_MESHES + *s as usize].iter().any(at));
                seen[slot.expect("machine in the timing ring")] = true;
            }
            let hand = if tg.kind == NoteKind::Right { Hand::Right } else { Hand::Left };
            let aim = HandPose { pos: HEAD, rot: math::quat_look([p.x, p.y - HEAD[1], p.z]), valid: true };
            for play in [&mut plain, &mut forge] {
                cues.clear();
                play.shoot(tg.frame, hand, aim, t, &mut cues);
                play.update(tg.frame, t, &mut cues);
            }
            assert_eq!(forge.outcomes(), plain.outcomes());
            assert_eq!(forge.judge.state(i), TargetState::Done(Judgement::Perfect));
            if i + 1 == plain.judge.targets().len() {
                draw_at(&forge, tg.frame, t, &mut scene);
                assert!(!giant(&scene), "the furnace breaks on the final shot");
            }
        }
        assert_eq!(seen, [true; 3]);
        assert_eq!(forge.score.score, plain.score.score);
    }
}
