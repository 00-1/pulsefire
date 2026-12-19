//! Second Wind's downs above the inlet: a herring gull, a sheep off the
//! chalk, a kite on the breeze and, heavy, a windmill. The sails and the
//! kite's tail sit behind the bodies, so the timing ring is never crossed.
//! Everything follows the musical beat, so when the song lifts from 105 to
//! 140 BPM the gulls beat and the sails turn faster with it.

// A gull head on: round white head, the bill in trim, a full chest and
// pink-trim feet.
pub(super) const GULL: &[&str] = &[
    "....b", "...bb", "..dhb", "..bbt", "...tt", ".bbbb", "bbbbb", ".bbbb", "..sss", "...t.",
];
/// A long wing with dark tips, glided on each beat.
pub(super) const GULL_WING: &[&str] = &["bbbd", "bbdd"];

// A sheep off the downs: a tuft of wool, ears of trim, a long shaded face
// down the middle, a collar of trim and two legs.
pub(super) const SHEEP: &[&str] = &[
    "...bb", ".bbbb", ".tbss", "tbsds", ".bsss", "bbbss", ".tttt", ".bbbb", "...t.",
];

// A diamond kite with a cross spar of trim, its eyes on the spar.
pub(super) const KITE: &[&str] = &[
    "....t", "...bt", "..bbt", ".dhbt", "ttttt", ".bbbt", "..bbt", "...bt", "....t",
];
/// Its tail of bows, hanging from the bottom tip and swinging behind it.
pub(super) const KITE_TAIL: &[&str] = &["...", "...", "t..", ".b.", "t..", "tt."];

// The heavy one: a post mill, its body under a roof of trim with eyes in
// the upper window and a door, up on its post. The sails turn behind it.
pub(super) const WINDMILL: &[&str] = &[
    "...tt", "..ttt", ".bbbb", ".bdhb", ".bddb", ".bbbb", ".bbbt", "....t", "..ttt",
];
/// Four sails about the hub, spars in trim and cloth in the body's colour.
pub(super) const SAILS: &[&str] = &[
    "......t", ".....bt", ".....bt", ".....bt", "......t", ".bbb..t", "ttttttt",
    ".bbb..t", "......t", ".....bt", ".....bt", ".....bt", "......t",
];

#[cfg(test)]
mod tests {
    use crate::enemies::{self, Move, Species::*, Stance};
    use crate::game::Scene;
    use crate::math;
    use crate::mesh::BASE_MESHES;

    fn stance(beat: Option<f64>) -> Stance {
        Stance { pos: [0.0; 3], face: math::QUAT_ID, size: 1.0, body: [1.0; 3], trim: [0.0; 3], glow: 1.0, beat, id: 0 }
    }

    #[test]
    fn the_downs_fit_the_previous_draw_budget_and_keep_the_ring_and_hand_marks_clear() {
        let theme = pulsefire_game::catalogue::theme("second-wind");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [Gull, Sheep, Kite, Windmill]);
        let meshes = enemies::meshes();
        let mut scene = Scene::default();
        let mut cost = |s, beat| {
            scene.clear();
            enemies::draw(&mut scene, s, &stance(beat));
            let quads = scene.lists[BASE_MESHES..].iter().zip(&meshes).map(|(list, mesh)| list.len() * mesh.len() / 6).sum::<usize>();
            (scene.len(), quads)
        };
        // Fish (with its fins), Hopper, Sprout (with its leaves) and Owl
        // (with its wings) lived here before.
        for (new, old) in cast.into_iter().zip([Fish, Hopper, Sprout, Owl]) {
            let (n, q) = cost(new, Some(0.75));
            let (limit, budget) = cost(old, Some(0.75));
            assert!(n <= limit && q <= budget, "{new:?}: {n}/{limit} instances, {q}/{budget} quads");
        }
        let mut moved = [false; 4];
        for (k, species) in cast.into_iter().enumerate() {
            let mut first = None;
            for beat in (0..128).map(|k| Some(f64::from(k) / 32.0)).chain([None]) {
                scene.clear();
                enemies::draw(&mut scene, species, &stance(beat));
                assert_eq!(scene.lists[BASE_MESHES + species as usize].len(), 1);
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
        // The wings glide, the tail swings, the sails turn; the sheep only
        // bobs on the beat with every body.
        assert_eq!(moved, [true, false, true, true]);
    }

    #[test]
    fn the_sails_come_round_every_two_beats_and_hold_still_without_motion() {
        let sails = |beat| {
            let mut scene = Scene::default();
            enemies::draw(&mut scene, Windmill, &stance(beat));
            let s = scene.lists[BASE_MESHES + enemies::SPECIES + enemies::SAILS][0];
            math::quat_rotate(s.rot, [1.0, 0.0, 0.0])
        };
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4);
        assert!(matches!(enemies::limb(Windmill).map(|l| l.how), Some(Move::Wheel(_))));
        for b in [0.0, 6.0, 1030.0] {
            // Four sails: a quarter turn brings the same picture round.
            let [a, c] = [sails(Some(b)), sails(Some(b + 2.0))];
            assert!(near(c, [-a[1], a[0], a[2]]), "{a:?} then {c:?}");
            assert!(!near(a, sails(Some(b + 1.0))));
        }
        assert!(near(sails(None), sails(None)));
    }

    #[test]
    fn the_windmills_eyes_clear_its_top_plate_and_every_burst_carries_both_colours() {
        use enemies::Tone;
        assert!(enemies::cells(Windmill).iter().any(|c| c.tone == Tone::Dark && c.at[1] > 0.0));
        for s in [Gull, Sheep, Kite, Windmill] {
            let first = &enemies::cells(s)[..24];
            assert!([Tone::Body, Tone::Trim].iter().all(|t| first.iter().any(|c| c.tone == *t)), "{s:?}");
        }
    }
}
