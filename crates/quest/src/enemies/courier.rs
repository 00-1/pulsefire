//! Night Courier's street life after dark: an alley cat, a pigeon, a
//! traffic signal swinging on its wire and, heavy, the night tram. Moving
//! parts stay behind the bodies, so the timing ring is never crossed.

// An alley cat sitting up, ears pricked, a collar of trim and its nose.
pub(super) const CAT: &[&str] = &[
    "..t..", ".bb..", ".bbbb", ".dhbb", ".ddbb", ".bbbt", "..ttt", "..bbb", "..sss",
];
/// The tail, curling up beside it from a joint by its haunch.
pub(super) const TAIL: &[&str] = &["..t", "..b", "bbb"];

// A pigeon head on: small head, beak, a sheen of trim round its neck and
// a puffed chest.
pub(super) const PIGEON: &[&str] = &[
    "...bb", "..bbb", "..dhb", "..bbt", ".tttt", "bbbbb", "bbbbb", ".bbbb", "..sss", "...t.",
];
/// A grey wing with trim on its flight feathers.
pub(super) const PINION: &[&str] = &["bb..", "bbbt", "bbtt", ".ttt"];

// A traffic signal looking out under its visor, lamps lit down its middle.
pub(super) const SIGNAL: &[&str] = &[
    "..ttt", ".bbbb", ".dhbb", ".ddbb", ".bbbb", "..bbh", "..bbb", "..bbh", "..ttt",
];

// The heavy one: a tram's front, eyes behind the windscreen, headlamps low
// and a bumper of trim. Its pantograph rides above, behind the roof.
pub(super) const TRAM: &[&str] = &[
    ".tttt", ".bbbb", "bssss", "bsdhs", "bsdds", "bssss", ".hbtb", ".tttt",
];
/// The bow that touches the wire, on arms down to the roof.
pub(super) const PANTOGRAPH: &[&str] = &["ttt", ".t.", "..t"];

/// Height in voxels of the pantograph over its rest: it snaps up to the
/// wire on the beat and sinks back before the next. Reduce Motion leaves it
/// down.
pub(super) fn reach(beat: Option<f64>, rate: f64) -> f32 {
    beat.map_or(0.0, |b| (-4.0 * (b * rate).rem_euclid(1.0)).exp() as f32)
}

/// How far a signal swings on its span wire, radians about its facing:
/// the break's snare, on the bar's second and fourth beats, kicks it one
/// way and then the other, and it swings out and settles before the next.
/// Neighbours (`id`) swing mirrored. It never leans further than the sway
/// every creature shares. Reduce Motion leaves it hanging still.
pub(super) fn swing(beat: Option<f64>, id: u32) -> f32 {
    beat.map_or(0.0, |b| {
        // Beats since the last snare, and which of the bar's two it was.
        let since = (b - 1.0).rem_euclid(2.0);
        let second = (b - 1.0).rem_euclid(4.0) >= 2.0;
        let side = if second != (id % 2 == 1) { -1.0 } else { 1.0 };
        let x = since as f32;
        side * SWING * (std::f32::consts::PI * x).sin() * (-SETTLE * x).exp()
    })
}
const SWING: f32 = 0.24;
const SETTLE: f32 = 1.5;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enemies::{self, Species::*, Stance};
    use crate::game::Scene;
    use crate::math;
    use crate::mesh::BASE_MESHES;

    #[test]
    fn the_pantograph_meets_the_wire_on_the_beat_and_rests_down() {
        for b in [0.0, 8.0, 1032.0] {
            assert!((reach(Some(b), 1.0) - 1.0).abs() < 1e-6);
            assert!(reach(Some(b + 0.5), 1.0) < 0.15);
            assert!(reach(Some(b + 0.99), 1.0) < 0.02);
            // At half speed (the boss) the next touch is two beats on.
            assert!(reach(Some(b + 1.0), 0.5) < 0.15 && (reach(Some(b + 2.0), 0.5) - 1.0).abs() < 1e-6);
        }
        assert_eq!(reach(None, 1.0), 0.0);
    }

    #[test]
    fn a_signal_is_kicked_by_the_snare_one_way_then_the_other_and_settles() {
        for bar in [0.0, 4.0, 1032.0] {
            let at = |x: f64| swing(Some(bar + x), 0);
            // Hanging still as the snare lands on beats 2 and 4, kicked
            // out to opposite sides just after.
            assert!(at(1.0).abs() < 1e-4 && at(3.0).abs() < 1e-4);
            assert!(at(1.4) > 0.1 && at(3.4) < -0.1, "{} {}", at(1.4), at(3.4));
            // Settled to a small back-swing by the next snare.
            assert!(at(2.9).abs() < 0.03 && at(0.9).abs() < 0.03, "{}", at(2.9));
            // The kick is the biggest, and never past the shared sway.
            for k in 0..128 {
                let a = at(f64::from(k) / 32.0);
                assert!(a.abs() <= 0.14, "{a}");
            }
            // A neighbour swings the mirror way.
            assert!((swing(Some(bar + 1.4), 1) + at(1.4)).abs() < 1e-6);
        }
        assert_eq!(swing(None, 0), 0.0);
    }

    /// A signal's turn about its facing and its squash, from its body's instance.
    fn hang(beat: Option<f64>) -> (f32, [f32; 3]) {
        let mut scene = Scene::default();
        let stance = Stance { pos: [0.0; 3], face: math::QUAT_ID, size: 1.0, body: [1.0; 3], trim: [0.0; 3], glow: 1.0, beat, id: 4 };
        enemies::draw(&mut scene, Signal, &stance);
        let body = scene.lists[BASE_MESHES + Signal as usize][0];
        let up = math::quat_rotate(body.rot, [0.0, 1.0, 0.0]);
        assert!(up[2].abs() < 1e-5, "it swings across, never towards the ring: {up:?}");
        (-up[0].atan2(up[1]), [body.scale[0], body.scale[1], body.scale[2]])
    }

    #[test]
    fn a_drawn_signal_swings_rigid_on_the_snare_and_hangs_still_without_motion() {
        for b in [0.0, 8.0, 1032.0] {
            for k in 0..64 {
                let x = b + f64::from(k) / 16.0;
                let (roll, scale) = hang(Some(x));
                assert!((roll - swing(Some(x), 4)).abs() < 1e-4, "{x}: {roll}");
                assert_eq!(scale, hang(None).1, "a steel housing does not squash");
            }
        }
        assert_eq!(hang(None).0, 0.0, "Reduce Motion leaves it hanging still");
    }

    #[test]
    fn street_life_fits_the_previous_draw_budget_and_keeps_the_ring_and_hand_marks_clear() {
        let theme = pulsefire_game::catalogue::theme("night-courier");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [Cat, Pigeon, Signal, Tram]);
        let meshes = enemies::meshes();
        let quads = |species: enemies::Species| {
            let mut n = meshes[species as usize].len();
            if let Some(l) = enemies::limb(species) {
                n += meshes[enemies::SPECIES + l.part].len() * if l.pair { 2 } else { 1 };
            }
            n / 6
        };
        // Instances and quads of Drone (with its rotor), Owl (with its
        // wings), Lantern and Gearbot (with its cog), whose places they take.
        let budgets = [(Drone, 2), (Owl, 3), (Lantern, 1), (Gearbot, 2)];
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
        // The tail swishes, the wings beat, the pantograph rides.
        assert_eq!(moved, [true, true, false, true]);
    }

    #[test]
    fn the_trams_eyes_clear_its_top_plate_and_every_burst_carries_both_colours() {
        use enemies::Tone;
        // Plates cover an armoured one from below; the top one ends 0.05
        // of its size under the middle.
        assert!(enemies::cells(Tram).iter().any(|c| c.tone == Tone::Dark && c.at[1] > 0.0));
        for s in [Cat, Pigeon, Signal, Tram] {
            // The first few pieces a hit throws hold body and trim.
            let first = &enemies::cells(s)[..24];
            assert!([Tone::Body, Tone::Trim].iter().all(|t| first.iter().any(|c| c.tone == *t)), "{s:?}");
        }
    }
}
