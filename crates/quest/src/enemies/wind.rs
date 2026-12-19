//! Second Wind's inlet between the windmill downs: a gull riding the
//! wind, a kite with its tail streaming out, a little post mill with its
//! sails turning and, heavy, the lighthouse on the point. Moving parts sit
//! behind the bodies, so the timing ring is never crossed.

// A gull head on: white crown, eyes, a beak of trim and its feet tucked up.
pub(super) const GULL: &[&str] = &[
    "...bb", "..bbb", ".bdhb", ".bddb", "..btt", "..bbt", ".bbbb", ".bbbb", "..bbb", "...t.",
];
/// The long wing, up at the elbow and down to a trim tip.
pub(super) const GULL_WING: &[&str] = &["..bb.", "bbbbt", "...tt"];

// A diamond kite with a face, its spars in trim.
pub(super) const KITE: &[&str] = &[
    "....t", "...bb", "..bbb", ".bdhb", "tbddt", ".bbbb", "..bbb", "...bt", "....t",
];
/// The tail streaming downwind behind the kite's foot: a bow on its line.
pub(super) const KITE_TAIL: &[&str] = &["..t..", "bbtbb", "..t.t"];

// A post mill: pitched roof, eyes under the eaves, a door and its trestle.
pub(super) const MILL: &[&str] = &[
    "....t", "...tt", "..ttt", ".bbbb", ".bdhb", ".bddb", ".bbbb", ".bbss", "..t.t",
];
/// Four sails round the hub, turning like a wheel facing the player.
pub(super) const SAILS: &[&str] = &[
    "...tt", "...tt", "...tt", "ttt.b", "tttbb", "ttt.b", "...tt", "...tt", "...tt",
];

// The heavy one: a lighthouse. The lamp burns between the eyes in the
// lantern room, a gallery of trim under it, the tower on its rocks.
// The eyes sit high, so armour plates never cover them.
pub(super) const LIGHTHOUSE: &[&str] = &[
    "....t", "..ttt", ".bdhh", ".bddh", ".tttt", "..bbb", "..bbb", "..bbb", "..sss",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enemies::{self, Species::*, Stance};
    use crate::game::Scene;
    use crate::math;
    use crate::mesh::BASE_MESHES;

    #[test]
    fn the_inlet_fits_the_previous_draw_budget_and_keeps_the_ring_and_hand_marks_clear() {
        let theme = pulsefire_game::catalogue::theme("second-wind");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [Gull, Kite, Mill, Lighthouse]);
        let meshes = enemies::meshes();
        let quads = |species: enemies::Species| {
            let mut n = meshes[species as usize].len();
            if let Some(l) = enemies::limb(species) {
                n += meshes[enemies::SPECIES + l.part].len() * if l.pair { 2 } else { 1 };
            }
            n / 6
        };
        // Instances and quads of Owl (with its wings), Sprout (with its
        // leaves), Fish (with its fins) and Hopper, whose places they take.
        let budgets = [(Owl, 3), (Sprout, 3), (Fish, 3), (Hopper, 1)];
        let mut scene = Scene::default();
        let mut moved = [false; 4];
        for (k, (species, (old, instances))) in cast.into_iter().zip(budgets).enumerate() {
            assert!(quads(species) <= quads(old), "{species:?}: {} quads, {old:?} had {}", quads(species), quads(old));
            let mut first = None;
            for beat in (0..128).map(|k| Some(f64::from(k) / 32.0)).chain([None]) {
                scene.clear();
                let stance = Stance { pos: [0.0; 3], face: math::QUAT_ID, size: 1.0, body: [1.0; 3], trim: [0.0; 3], glow: 1.0, beat, id: 0 };
                enemies::draw(&mut scene, species, &stance);
                assert_eq!(scene.lists[BASE_MESHES + species as usize].len(), 1);
                assert!(scene.len() <= instances, "{species:?}: {} instances", scene.len());
                let limbs: Vec<_> = scene.lists[BASE_MESHES + enemies::SPECIES..].iter().flatten().map(|i| (i.pos, i.rot)).collect();
                moved[k] |= first.get_or_insert(limbs.clone()) != &limbs;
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
        // The wings beat, the tail streams, the sails turn; the lighthouse
        // only sways and crouches like every body.
        assert_eq!(moved, [true, true, true, false]);
    }

    #[test]
    fn the_sails_turn_slowly_on_the_beat_and_hold_under_reduce_motion() {
        let at = |beat| {
            let mut scene = Scene::default();
            let stance = Stance { pos: [0.0; 3], face: math::QUAT_ID, size: 1.0, body: [1.0; 3], trim: [0.0; 3], glow: 1.0, beat, id: 0 };
            enemies::draw(&mut scene, Mill, &stance);
            scene.lists[BASE_MESHES + enemies::SPECIES + enemies::SAIL_CROSS][0].rot
        };
        // An eighth of a turn a beat: two beats on, the cross has come
        // round a quarter, into its own shape again.
        let (a, b) = (at(Some(8.0)), at(Some(10.0)));
        let dot: f32 = (0..4).map(|k| a[k] * b[k]).sum();
        assert!((dot.abs() - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3, "{dot}");
        assert_eq!(at(None), at(None));
        assert_ne!(at(Some(8.0)), at(Some(8.5)));
    }

    #[test]
    fn the_lighthouse_eyes_clear_its_top_plate_and_every_burst_carries_both_colours() {
        use enemies::Tone;
        assert!(enemies::cells(Lighthouse).iter().any(|c| c.tone == Tone::Dark && c.at[1] > 0.0));
        // Its lamp burns: the hot cells sit between the eyes.
        assert!(enemies::cells(Lighthouse).iter().any(|c| c.tone == Tone::Hot && c.at[1] > 0.0 && c.at[0].abs() < 0.1));
        for s in [Gull, Kite, Mill, Lighthouse] {
            let first = &enemies::cells(s)[..24];
            assert!([Tone::Body, Tone::Trim].iter().all(|t| first.iter().any(|c| c.tone == *t)), "{s:?}");
        }
    }
}
