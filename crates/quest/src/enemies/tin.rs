//! Tin Carousel's wind-up toys. Painted tin with a seam of trim, each a
//! little stiff: the key turns, the horses ride their poles.

// A round tin bird with a seam round its belly and a key in its back.
pub(super) const WINDUP: &[&str] = &["...tt", "..bbb", ".bbbb", "bdhbb", "bddbb", "bbbbb", ".tttt", "..t.t"];
/// Two bows and a shaft into the bird. Turns about the shaft.
pub(super) const KEY: &[&str] = &["tt.", "ttb", "..b"];

// A carousel horse seen head on, its pole running through the forelock.
pub(super) const PONY: &[&str] = &[
    "....t", ".b..t", ".bttt", "bdhbb", "bddbb", ".bbbb", "..bbb", "..bsb", "..ttt", "....t",
];

// A toy drum with two sticks splayed over its rim and a cord low on its front.
pub(super) const DRUM: &[&str] = &[".t...", "..t..", "ttttt", "bbbbb", "bdhbb", "bddbb", ".bsbb", ".tttt"];

// The heavy one: a canopy over a drum with eyes, on a platform. Its
// horses ride behind it.
pub(super) const CAROUSEL: &[&str] = &["....t", "..ttt", "ttttt", "..bbb", "..dhb", "..ddb", "..bbb", ".tttt"];
/// A horse hanging from its pole at each side, out past the canopy.
pub(super) const RIDERS: &[&str] = &[".t.....", ".t.....", "bbb...."];

/// Height in voxels of a horse on its pole: top on the beat, bottom on
/// the offbeat, smooth in between. Reduce Motion leaves it level.
pub(super) fn bob(beat: Option<f64>, rate: f64) -> f32 {
    beat.map_or(0.0, |b| 1.5 * super::turn(b * rate).cos())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enemies::{self, Species::*, Stance};
    use crate::game::Scene;
    use crate::math;
    use crate::mesh::BASE_MESHES;

    #[test]
    fn horses_top_out_on_the_beat_and_rest_level() {
        for b in [0.0, 4.0, 812.0] {
            assert!((bob(Some(b), 1.0) - 1.5).abs() < 1e-4);
            assert!((bob(Some(b + 0.5), 1.0) + 1.5).abs() < 1e-4);
            assert!((bob(Some(b + 1.0), 0.5) + 1.5).abs() < 1e-4);
        }
        assert_eq!(bob(None, 1.0), 0.0);
    }

    #[test]
    fn toys_fit_the_previous_draw_budget_and_keep_the_ring_and_hand_marks_clear() {
        let theme = pulsefire_game::catalogue::theme("tin-carousel");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [Windup, Pony, Drum, Carousel]);
        // Instances and quads on the very same note IDs as Gearbot (with
        // its cog), Hopper, Lantern and Drone (with its rotor) before.
        let budgets = [(2, 115), (1, 91), (1, 72), (2, 95)];
        let meshes = enemies::meshes();
        let mut scene = Scene::default();
        let mut moved = [false; 4];
        for (k, (species, (instances, quads))) in cast.into_iter().zip(budgets).enumerate() {
            let mut first = None;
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
                assert!(scene.len() <= instances, "{species:?}: {} instances", scene.len());
                let limbs: Vec<_> = scene.lists[BASE_MESHES + enemies::SPECIES..].iter().flatten().map(|i| (i.pos, i.rot)).collect();
                moved[k] |= first.get_or_insert(limbs.clone()) != &limbs;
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
        // The bird's key turns and the carousel's horses ride.
        assert_eq!(moved, [true, false, false, true]);
    }

    #[test]
    fn a_full_burst_carries_both_tin_colours_for_every_starting_cell() {
        use crate::debris::{shatter, Burst, Made};
        use crate::mesh::MeshId;

        let mut scene = Scene::default();
        let mut pieces = Vec::new();
        let view = crate::app::view_of(&pulsefire_game::Profile::default(), "tin-carousel");
        for (species, body) in [Windup, Pony, Drum, Carousel].into_iter().zip([view.hands[0], view.hands[1], [0.85, 0.75, 1.0], view.hands[0]]) {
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
                    force: 1.0, hold: 0.0,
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
}
