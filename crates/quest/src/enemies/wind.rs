//! Second Wind's inlet between the windmills: a gull, a kite, a puffin and,
//! heavy, a windmill. Moving parts stay behind the bodies, so the timing
//! ring is never crossed. The sails turn on the song's own beats, so they
//! speed up when the last drop shifts from 105 to 140.

// A gull head on: round white head, eyes, a beak of trim, a pale chest and
// webbed feet.
pub(super) const GULL: &[&str] = &[
    "...bb", "..bbb", "..dhb", "..ddt", ".bbbb", "bbbbb", ".bbbb", "..sss", "...t.",
];
/// A long, slender wing with a dark tip, from a joint at its shoulder.
pub(super) const GULL_WING: &[&str] = &["bbb..", ".bbbt", "...tt"];

// A diamond kite with a face on its sail, a cross of spars in trim and a
// pair of bows at its foot.
pub(super) const KITE: &[&str] = &[
    "....t", "...bt", "..dht", ".bddt", "ttttt", ".bbbt", "..bbt", "...bt", "....t", "...t.",
];

// A puffin, stout and upright: dark cap, a pale face round the eyes and a
// big striped beak of trim.
pub(super) const PUFFIN: &[&str] = &[
    "...bb", ".bbbb", ".sdhs", ".sdds", ".bstt", "..sst", ".bbbb", ".bbbb", "..bbb", "...t.",
];
/// A stubby wing that whirrs.
pub(super) const PUFFIN_WING: &[&str] = &["bbt", "bt."];

// The heavy one: a tower mill with eyes under its cap, a waist, a broad
// foot and a door. Its sails turn behind the cap.
pub(super) const WINDMILL: &[&str] = &[
    "...tt", "..ttt", ".bbbb", ".bdhb", ".bddb", ".bbbb", "..bbb", ".bbbs", "..ttt",
];
/// Four long sails, a plain cross wider than the tower so they show round
/// it: few faces, readable at any size.
pub(super) const SAILS: &[&str] = &[
    ".....tt", ".....tt", ".....tt", ".....tt", ".....tt", "ttttttt", "ttttttt", "ttttttt",
    ".....tt", ".....tt", ".....tt", ".....tt", ".....tt",
];

/// Angle of the sails, radians: a gust pushes them `rate` of a turn on each
/// beat and they coast to a stop before the next. They follow the song's
/// beats, so they turn faster after a tempo change. Reduce Motion holds them.
pub(super) fn gust(beat: Option<f64>, rate: f64) -> f32 {
    beat.map_or(0.0, |b| {
        let f = b.rem_euclid(1.0);
        let push = (1.0 - (-5.0 * f).exp()) / (1.0 - (-5.0f64).exp());
        super::turn(rate * (b.floor() + push))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enemies::{self, Species::*, Stance};
    use crate::game::Scene;
    use crate::math;
    use crate::mesh::BASE_MESHES;
    use std::f32::consts::TAU;

    fn turns(beat: f64, rate: f64) -> f32 {
        gust(Some(beat), rate) / TAU
    }

    #[test]
    fn a_gust_pushes_the_sails_on_the_beat_and_they_coast_to_the_next() {
        for b in [0.0, 8.0, 1016.0] {
            // Most of the eighth turn is done in the first quarter beat.
            let push = (turns(b + 0.25, 0.125) - turns(b, 0.125)).rem_euclid(1.0);
            assert!(push > 0.7 * 0.125 && push < 0.125, "{push}");
            // A beat on, exactly an eighth: four sails look the same every
            // second beat, and nothing jumps at the beat.
            let whole = (turns(b + 1.0, 0.125) - turns(b, 0.125)).rem_euclid(1.0);
            assert!((whole - 0.125).abs() < 1e-4, "{whole}");
            assert!((turns(b + 1.0 - 1e-6, 0.125) - turns(b + 1.0, 0.125)).abs() < 1e-4);
        }
        assert_eq!(gust(None, 0.125), 0.0);
    }

    #[test]
    fn the_inlet_fits_the_previous_draw_budget_and_keeps_the_ring_and_hand_marks_clear() {
        let theme = pulsefire_game::catalogue::theme("second-wind");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [Gull, Kite, Puffin, Windmill]);
        let meshes = enemies::meshes();
        let quads = |species: enemies::Species| {
            let mut n = meshes[species as usize].len();
            if let Some(l) = enemies::limb(species) {
                n += meshes[enemies::SPECIES + l.part].len() * if l.pair { 2 } else { 1 };
            }
            n / 6
        };
        // Owl and Fish (with their wings and fins), Sprout (with its leaves)
        // and Hopper, whose places they take.
        let old = [Owl, Sprout, Fish, Hopper];
        let mut scene = Scene::default();
        let instances = |scene: &mut Scene, species, beat| {
            scene.clear();
            let stance = Stance { pos: [0.0; 3], face: math::QUAT_ID, size: 1.0, body: [1.0; 3], trim: [0.0; 3], glow: 1.0, beat, id: 0 };
            enemies::draw(scene, species, &stance);
            scene.len()
        };
        // The kite draws one instance where the Sprout drew three, so the
        // windmill's sails cost the set nothing.
        let mut total = |set: [enemies::Species; 4]| set.map(|s| instances(&mut scene, s, Some(0.0))).iter().sum::<usize>();
        let (new, before) = (total(cast), total(old));
        assert!(new <= before, "{new} instances, the old cast had {before}");
        let mut moved = [false; 4];
        for (k, (species, old)) in cast.into_iter().zip(old).enumerate() {
            assert!(quads(species) <= quads(old), "{species:?}: {} quads, {old:?} had {}", quads(species), quads(old));
            let mut first = None;
            for beat in (0..128).map(|k| Some(f64::from(k) / 32.0)).chain([None]) {
                instances(&mut scene, species, beat);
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
        // The wings beat and the sails turn; the kite only sways.
        assert_eq!(moved, [true, false, true, true]);
        // Reduce Motion holds the sails square.
        instances(&mut scene, Windmill, None);
        let sails = &scene.lists[BASE_MESHES + enemies::SPECIES + enemies::SAIL_CROSS][0];
        assert_eq!(sails.rot, math::QUAT_ID);
    }

    #[test]
    fn the_windmills_eyes_clear_its_top_plate_and_every_burst_carries_both_colours() {
        use enemies::Tone;
        // Plates cover an armoured one from below.
        assert!(enemies::cells(Windmill).iter().any(|c| c.tone == Tone::Dark && c.at[1] > 0.0));
        for s in [Gull, Kite, Puffin, Windmill] {
            let first = &enemies::cells(s)[..24];
            assert!([Tone::Body, Tone::Trim].iter().all(|t| first.iter().any(|c| c.tone == *t)), "{s:?}");
        }
    }
}
