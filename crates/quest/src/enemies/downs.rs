//! Second Wind's chalk downs above the inlet: a herring gull off the
//! harbour, a kite on its string, a sheep on the turf that braces against
//! the wind and, heavy, a tower windmill whose sails turn a quarter in a
//! gust on every bar. Moving parts stay behind the bodies, so the timing
//! ring is never crossed.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

// A gull head on: round white head, eyes, a beak of trim, a band of
// trim across its full chest and webbed feet.
pub(super) const GULL: &[&str] = &[
    "...bb", "..bbb", ".bdhb", "..bbt", "..bbt", ".tttt", "bbbbb", ".bbbb", "..ttt", "...t.",
];
/// A long wing, dark at the tip.
pub(super) const GULL_WING: &[&str] = &["bbb.", "bbbs", ".bss"];

// A diamond kite with a face, its cross spar and both tips in trim.
pub(super) const KITE: &[&str] = &[
    "....t", "...bb", "..bbb", ".bdhb", "ttttt", ".bbbb", "..bbb", "...bb", "....t",
];
/// Its tail, hanging from the lower spar with a bow of trim. The top half is
/// empty so it swings below the joint like a pendulum.
pub(super) const KITE_TAIL: &[&str] = &["..", "..", "..", "..", ".s", ".s", "tt", ".s"];

// A sheep's long face looking out of its fleece, ears and a collar of
// trim, two legs.
pub(super) const SHEEP: &[&str] = &[
    "...bb", "..bbb", ".bbbb", "tssss", "bsdhs", "bssss", "bbsss", ".tttt", "..bbb", "...s.",
];

// The heavy one: a tower mill under a cap of trim, two windows for eyes,
// the reefing stage round its middle and a door.
pub(super) const WINDMILL: &[&str] = &[
    "....t", "..ttt", "..bbb", ".bdhb", ".bddb", ".tttt", ".bbbs", ".bbss", "..bss", "...tt",
];
/// Four sails: thin stocks from the hub, cloth on their outer halves. The
/// left half and the middle.
pub(super) const SAILS: &[&str] = &[
    "....tt", "....tt", "....tt", ".....t", "ttt..t", "tttttt", "ttt..t", ".....t", "....tt",
    "....tt", "....tt",
];

/// The sails' angle, radians: a quarter turn per bar, most of it in a gust
/// just after the downbeat. Four sails look the same after a quarter turn,
/// so the mill shows the bar line. They rest as an X, clear of the cap.
/// Reduce Motion holds them there.
pub(super) fn gust(beat: Option<f64>) -> f32 {
    FRAC_PI_4
        + beat.map_or(0.0, |b| {
            let bars = b / 4.0;
            let (whole, part) = (bars.floor(), bars.rem_euclid(1.0));
            let eased = 1.0 - (1.0 - part).powi(3);
            // Only the angle within a revolution matters; keep it small for f32.
            ((whole.rem_euclid(4.0) + eased) * f64::from(FRAC_PI_2)) as f32
        })
}

/// How hard the bar's gust (the one that turns the sails, [`gust`]) leans on
/// a sheep, 0 to 1: it rises fast just after the downbeat, peaks at `PEAK`
/// beats and has died away well before the next bar. Reduce Motion: none.
fn shove(beat: Option<f64>) -> f32 {
    beat.map_or(0.0, |b| {
        let x = (b.rem_euclid(4.0) / PEAK) as f32;
        x * (1.0 - x).exp()
    })
}
const PEAK: f64 = 0.3;

/// A sheep braced against the gust: how far it leans into the wind,
/// radians about its facing, and how low it hunkers (the squash its body
/// takes, wider and shorter). The whole flock leans the same way, into one
/// wind, and stands still between gusts instead of swaying.
pub(super) fn brace(beat: Option<f64>) -> (f32, f32) {
    let w = shove(beat);
    (BRACE * w, HUNKER * w)
}
const BRACE: f32 = 0.12;
const HUNKER: f32 = 0.08;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enemies::{self, Species::*, Stance};
    use crate::game::Scene;
    use crate::math;
    use crate::mesh::BASE_MESHES;
    use std::f32::consts::TAU;

    #[test]
    fn the_sails_gust_a_quarter_turn_on_each_bar_and_rest_as_an_x() {
        let q = f64::from(FRAC_PI_2) as f32;
        for bar in [0.0, 1.0, 7.0, 258.0] {
            let b = bar * 4.0;
            // An X on every downbeat, a quarter on from the last.
            let at = (gust(Some(b)) - FRAC_PI_4).rem_euclid(q);
            assert!(at < 1e-4 || q - at < 1e-4, "bar {bar}: {at}");
            // Most of the turn is done by the second beat, then it eases in.
            let second = gust(Some(b + 1.0)) - gust(Some(b));
            let rest = gust(Some(b + 3.99)) - gust(Some(b + 1.0));
            assert!(
                second.rem_euclid(TAU) > 0.55 * q && rest.rem_euclid(TAU) < 0.45 * q,
                "bar {bar}"
            );
        }
        // Never backwards within a bar.
        let mut last = gust(Some(16.0));
        for k in 1..64 {
            let now = gust(Some(16.0 + f64::from(k) / 16.0));
            assert!(now >= last);
            last = now;
        }
        assert_eq!(gust(None), FRAC_PI_4);
    }

    #[test]
    fn a_sheep_braces_in_each_bars_gust_and_stands_still_between() {
        for bar in [0.0, 4.0, 1032.0] {
            let at = |x: f64| brace(Some(bar + x));
            // Upright on the downbeat, as the sails start to turn.
            assert!(at(0.0).0.abs() < 1e-6 && at(0.0).1.abs() < 1e-6);
            // Leaning hardest and lowest while the sails turn fastest.
            let (lean, low) = at(PEAK);
            assert!((lean - BRACE).abs() < 1e-5 && (low - HUNKER).abs() < 1e-5);
            assert!(at(0.15).0 > 0.6 * BRACE, "it is shoved fast: {}", at(0.15).0);
            // Settled by the second half of the bar, upright again before
            // the next.
            assert!(at(2.0).0 < 0.05 * BRACE && at(3.99).0 < 2e-3 * BRACE);
            for k in 0..128 {
                let (lean, low) = at(f64::from(k) / 32.0);
                // Always into the one wind, never past the shared sway.
                assert!((0.0..=0.14).contains(&lean) && (0.0..=0.09).contains(&low));
            }
        }
        assert_eq!(brace(None), (0.0, 0.0));
    }

    /// A sheep's turn about its facing and its squash, from its body's instance.
    fn lean_of(beat: Option<f64>, id: u32) -> (f32, [f32; 4]) {
        let mut scene = Scene::default();
        let stance = Stance {
            pos: [0.0; 3],
            face: math::QUAT_ID,
            size: 1.0,
            body: [1.0; 3],
            trim: [0.0; 3],
            glow: 1.0,
            beat,
            id,
        };
        enemies::draw(&mut scene, Sheep, &stance);
        let body = scene.lists[BASE_MESHES + Sheep as usize][0];
        let up = math::quat_rotate(body.rot, [0.0, 1.0, 0.0]);
        assert!(up[2].abs() < 1e-5, "it leans across, never towards the ring: {up:?}");
        (-up[0].atan2(up[1]), body.scale)
    }

    #[test]
    fn a_drawn_flock_leans_together_into_the_gust_and_hunkers_low() {
        let rest = lean_of(None, 0);
        assert_eq!(rest.0, 0.0, "Reduce Motion leaves it standing");
        for b in [0.0, 8.0, 1032.0] {
            for k in 0..64 {
                let x = b + f64::from(k) / 16.0;
                let (roll, scale) = lean_of(Some(x), 0);
                assert!((roll - brace(Some(x)).0).abs() < 1e-4, "{x}: {roll}");
                // Neighbours lean the same way: one wind.
                assert!((lean_of(Some(x), 5).0 - roll).abs() < 1e-6);
                // Never taller or narrower than at rest.
                assert!(scale[0] >= rest.1[0] - 1e-6 && scale[1] <= rest.1[1] + 1e-6);
            }
            // In the gust it is low and wide, lower than the beat's crouch.
            let (_, low) = lean_of(Some(b + PEAK), 0);
            assert!(low[1] < rest.1[1] * (1.0 - 0.9 * HUNKER), "{low:?}");
            // Between gusts it stands without the shared sway.
            assert!(lean_of(Some(b + 2.5), 0).0.abs() < 0.01);
        }
    }

    #[test]
    fn the_downs_fit_the_previous_draw_budget_and_keep_the_ring_and_hand_marks_clear() {
        let theme = pulsefire_game::catalogue::theme("second-wind");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [Gull, Kite, Sheep, Windmill]);
        let meshes = enemies::meshes();
        let quads = |species: enemies::Species| {
            let mut n = meshes[species as usize].len();
            if let Some(l) = enemies::limb(species) {
                n += meshes[enemies::SPECIES + l.part].len() * if l.pair { 2 } else { 1 };
            }
            n / 6
        };
        // The species they replace, with their instances: Owl and its wings,
        // Sprout and its leaves, Fish and its fins, Hopper alone.
        let old = [(Owl, 3), (Sprout, 3), (Fish, 3), (Hopper, 1)];
        // Each common one costs no more than before; the heavy mill has one
        // more instance (its sails) than the Hopper, but the set as a whole
        // costs less: a sheep has no moving parts, only its body braces.
        let instances = [3, 2, 1, 2];
        assert!(instances.iter().sum::<usize>() < old.iter().map(|o| o.1).sum::<usize>());
        let mut scene = Scene::default();
        let mut moved = [false; 4];
        for (k, species) in cast.into_iter().enumerate() {
            if k < 3 {
                assert!(
                    quads(species) <= quads(old[k].0),
                    "{species:?}: {} quads, {:?} had {}",
                    quads(species),
                    old[k].0,
                    quads(old[k].0)
                );
            }
            // No one of them costs more than the dearest it replaces.
            assert!(
                old.iter().any(|o| quads(species) <= quads(o.0)),
                "{species:?}: {} quads",
                quads(species)
            );
            let mut first = None;
            for beat in (0..128).map(|k| Some(f64::from(k) / 16.0)).chain([None]) {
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
                assert_eq!(scene.len(), instances[k], "{species:?}");
                let limbs: Vec<_> = scene.lists[BASE_MESHES + enemies::SPECIES..]
                    .iter()
                    .flatten()
                    .map(|i| (i.pos, i.rot))
                    .collect();
                moved[k] |= first.get_or_insert(limbs.clone()) != &limbs;
                for (list, mesh) in scene.lists[BASE_MESHES..].iter().zip(&meshes) {
                    for item in list {
                        for v in mesh {
                            let p = math::quat_rotate(
                                item.rot,
                                [0, 1, 2].map(|i| item.scale[i] * v.pos[i]),
                            );
                            let [x, y, z] = [0, 1, 2].map(|i| p[i] + item.pos[i]);
                            // The ring closes at radius 1. The hand bar starts at 1.42.
                            assert!(
                                x.hypot(y) < 0.96 || z < 0.0,
                                "{species:?} cuts the ring at {beat:?}: {:?}",
                                [x, y, z]
                            );
                            assert!(
                                x.abs() < 1.4,
                                "{species:?} reaches the hand mark at {beat:?}"
                            );
                        }
                    }
                }
            }
        }
        // The wings beat, the tail swings, the sails turn; the sheep has no limbs.
        assert_eq!(moved, [true, true, false, true]);
    }

    #[test]
    fn the_mills_windows_clear_its_top_plate() {
        // Plates cover an armoured one from below; the top one ends 0.05
        // of its size under the middle.
        assert!(
            enemies::cells(Windmill)
                .iter()
                .any(|c| c.tone == enemies::Tone::Dark && c.at[1] > 0.0)
        );
    }

    #[test]
    fn a_full_burst_carries_both_colours_for_every_starting_cell() {
        use crate::debris::{Burst, Made, shatter};
        use crate::mesh::MeshId;

        let mut scene = Scene::default();
        let mut pieces = Vec::new();
        let view = crate::app::view_of(&pulsefire_game::Profile::default(), "second-wind");
        for (species, body) in [Gull, Kite, Sheep, Windmill].into_iter().zip([
            view.hands[0],
            view.hands[1],
            [0.85, 0.75, 1.0],
            view.hands[0],
        ]) {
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
                    assert!(
                        scene.lists[MeshId::Cube as usize]
                            .iter()
                            .any(|c| c.color[..3] == colour),
                        "{species:?} seed {seed}"
                    );
                }
            }
        }
    }
}
