//! Second Wind's inlet between the windmill downs: a gull riding the
//! wind, a puffin off the cliffs, a kite on its line and, heavy, a tower
//! windmill whose sails turn behind it. Moving parts stay behind the
//! bodies, so the timing ring is never crossed.

// A herring gull head on: white crown, eyes wide apart, a bill of trim
// down the middle, a full chest and two feet.
pub(super) const GULL: &[&str] = &[
    "...bb", "..bbb", ".dhbb", ".bbtt", "..btt", "bbbbb", "bbbbb", ".bbbb", "..sss", "...t.",
];
/// A long grey wing with a trim tip, held out to soar.
pub(super) const GULL_WING: &[&str] = &["ssst", "sss.", "ss.."];

// A puffin: dark cap and back, a pale face, and the big striped bill of
// trim with a bright band across it.
pub(super) const PUFFIN: &[&str] = &[
    "...ss", "..sss", ".dhbb", "..btt", "..bhh", "..btt", ".bbbb", ".bbbb", "..bbb", "...t.",
];
/// A short dark wing that whirs.
pub(super) const STUB: &[&str] = &["sss", "sss"];

// A diamond kite with a face, its spars in trim, and two bows on the tail.
pub(super) const KITE: &[&str] = &[
    "....t", "...bt", "..bbt", ".dhbt", "ttttt", ".bbbt", "..bbt", "...bt", "....t", "...ts",
];

// The heavy one: a tower mill, its cap in trim, eyes under the cap and a
// dark door. Plates come away from below to show the door.
pub(super) const WINDMILL: &[&str] = &[
    "...tt", "..ttt", ".tttt", ".dhbb", ".bbbb", ".bbbb", ".bbss", ".bbsd", "..tsd",
];
/// Four sails on a hub, behind the cap: spars of trim and shaded cloth.
/// Left half and middle column, mirrored into a cross.
pub(super) const SAILS: &[&str] = &[
    ".....st", ".....st", ".....st", ".....st", ".....st", "sssssst", "ttttttt", "sssssst", ".....st", ".....st", ".....st", ".....st",
    ".....st",
];

/// Sail turns per beat: from an X to a cross on every beat. The beat is
/// the song's, so when Second Wind shifts up a gear the sails speed up,
/// and the giant, on half the beat, takes two beats per eighth turn.
pub(super) const SAIL_RATE: f32 = 0.125;

#[cfg(test)]
mod tests {
    use crate::enemies::{self, Species::*, Stance};
    use crate::game::Scene;
    use crate::math;
    use crate::mesh::BASE_MESHES;

    fn stance(beat: Option<f64>) -> Stance {
        Stance { pos: [0.0; 3], face: math::QUAT_ID, size: 1.0, body: [1.0; 3], trim: [0.0; 3], glow: 1.0, beat, id: 0 }
    }

    fn cost(scene: &mut Scene, meshes: &[Vec<crate::mesh::Vertex>], s: enemies::Species) -> (usize, usize) {
        scene.clear();
        enemies::draw(scene, s, &stance(Some(0.75)));
        let quads = scene.lists[BASE_MESHES..].iter().zip(meshes).map(|(list, mesh)| list.len() * mesh.len() / 6).sum();
        (scene.len(), quads)
    }

    #[test]
    fn the_inlet_cast_costs_no_more_than_the_one_it_replaced() {
        let theme = pulsefire_game::catalogue::theme("second-wind");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [Gull, Puffin, Kite, Windmill]);
        let meshes = enemies::meshes();
        let mut scene = Scene::default();
        let old = [Owl, Sprout, Fish, Hopper];
        // Every common note costs no more than the one it replaced.
        for (new, old) in cast[..3].iter().zip(&old[..3]) {
            let ((n, q), (limit, budget)) = (cost(&mut scene, &meshes, *new), cost(&mut scene, &meshes, *old));
            assert!(n <= limit && q <= budget, "{new:?}: {n}/{limit} instances, {q}/{budget} quads");
        }
        // The windmill's sails are one instance more than the hopper, paid
        // for by the kite, which has no limbs where the fish had two fins:
        // the cast as a whole still costs less than before.
        let mut total = |c: &[enemies::Species]| c.iter().fold((0, 0), |(n, q), s| {
            let (a, b) = cost(&mut scene, &meshes, *s);
            (n + a, q + b)
        });
        let ((n, q), (limit, budget)) = (total(&cast), total(&old));
        assert!(n < limit && q < budget, "cast: {n}/{limit} instances, {q}/{budget} quads");
        let [mill, kite, hopper, fish] = [Windmill, Kite, Hopper, Fish].map(|s| cost(&mut scene, &meshes, s));
        assert!(mill.0 + kite.0 <= hopper.0 + fish.0 && mill.1 + kite.1 <= hopper.1 + fish.1, "{mill:?} {kite:?} {hopper:?} {fish:?}");
    }

    #[test]
    fn wings_and_sails_move_on_the_beat_and_keep_the_ring_and_hand_marks_clear() {
        let meshes = enemies::meshes();
        let mut scene = Scene::default();
        let mut moved = [false; 4];
        for (k, species) in [Gull, Puffin, Kite, Windmill].into_iter().enumerate() {
            let mut first = None;
            for beat in (0..128).map(|k| Some(f64::from(k) / 32.0)).chain([None]) {
                scene.clear();
                enemies::draw(&mut scene, species, &stance(beat));
                let limbs: Vec<_> = scene.lists[BASE_MESHES + enemies::SPECIES..].iter().flatten().map(|i| (i.pos, i.rot)).collect();
                moved[k] |= beat.is_some() && first.get_or_insert(limbs.clone()) != &limbs;
                for (list, mesh) in scene.lists[BASE_MESHES..].iter().zip(&meshes) {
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
            }
        }
        // The gull soars, the puffin whirs, the kite hangs on its line, the sails turn.
        assert_eq!(moved, [true, true, false, true]);
    }

    #[test]
    fn the_sails_go_from_an_x_to_a_cross_on_each_beat_and_hold_still_in_reduce_motion() {
        let mut scene = Scene::default();
        let mut angle = |beat| {
            scene.clear();
            enemies::draw(&mut scene, Windmill, &stance(beat));
            let r = scene.lists[BASE_MESHES + enemies::SPECIES + enemies::SAILS][0].rot;
            let a = math::quat_rotate(r, [1.0, 0.0, 0.0]);
            a[1].atan2(a[0])
        };
        for b in [0.0, 7.0, 300.0] {
            let step = (angle(Some(b + 1.0)) - angle(Some(b))).rem_euclid(std::f32::consts::TAU);
            assert!((step - std::f32::consts::FRAC_PI_4).abs() < 1e-3, "{step}");
        }
        assert_eq!(angle(None), angle(None));
        assert!(angle(None).abs() < 1e-6);
    }

    #[test]
    fn the_windmills_eyes_clear_its_top_plate_and_every_burst_carries_both_colours() {
        use enemies::Tone;
        assert!(enemies::cells(Windmill).iter().any(|c| c.tone == Tone::Dark && c.at[1] > 0.0));
        for s in [Gull, Puffin, Kite, Windmill] {
            let first = &enemies::cells(s)[..24];
            assert!([Tone::Body, Tone::Trim].iter().all(|t| first.iter().any(|c| c.tone == *t)), "{s:?}");
        }
    }
}
