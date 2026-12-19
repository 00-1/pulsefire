//! Glasswork's rays. Each half includes the centre column. Bright, stepped
//! edges echo the spires, leaving the biggest patch for the hand colour.

use crate::math::{self, Quat};
use std::f32::consts::PI;

// Diamond back, bright keel and a forked tail.
pub(super) const SKATE: &[&str] = &[
    "....t", "...bb", "..bbh", ".bdhb", "tbddb", ".bbbb", "..bbt", "...bb", "...t.", "..tt.",
];

// Raised tips, a single band across the eyes and one trailing barb.
pub(super) const STINGRAY: &[&str] = &[
    "t....", "tb.bb", "tbbbb", "bdddd", "bdhbd", ".bbbb", "..sss", "....t", "....t", "....h",
];

// The two open horns point ahead of the eyes.
pub(super) const MANTA: &[&str] = &["..t..", "..b..", ".bbbb", "bdhbb", "bddbb", ".bbbt", "..bbb", "...ss", "....t"];

// The heavy ray's eyes sit above its first plate. Three crystal spires
// make the same silhouette recognisable on the giant in the last drop.
pub(super) const CROWN: &[&str] = &[
    "....h", ".t..t", ".tbbt", "bdhbb", "bddbt", "bbbbb", ".bbbb", "..sss", "..t.t", "..t.t",
];

pub(super) const SAIL: &[&str] = &["tttth", "bbbb.", "bbs..", "ss..."];

/// The tips bottom out together on the beat. On the way up they sweep
/// back in depth, then spread for the next downstroke. The mirrored
/// rotation keeps both fins behind the ring even on the return stroke.
pub(super) fn glide(beat: Option<f64>, rate: f64, side: f32) -> Quat {
    let (lift, sweep) = beat.map_or((0.0, 0.0), |b| {
        let (s, c) = super::turn(b * rate).sin_cos();
        (-0.55 * c, 0.34 * (1.0 + s))
    });
    let yaw = if side > 0.0 { sweep } else { PI - sweep };
    math::quat_mul(
        math::quat_axis_angle([0.0, 0.0, 1.0], side * lift),
        math::quat_axis_angle([0.0, 1.0, 0.0], yaw),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enemies::{self, Species, Stance};
    use crate::game::Scene;
    use crate::mesh::BASE_MESHES;

    #[test]
    fn each_glasswork_slot_fits_its_previous_mesh_budget() {
        // Same slot means the same note IDs. Count both fins, even when
        // they are instances of the same mesh.
        let meshes = enemies::meshes();
        let theme = pulsefire_game::catalogue::theme("glasswork");
        let limits = [(1, 81), (1, 98), (3, 137), (3, 149)]; // Watcher, Jelly, Fish, Crab
        for (s, (instances, quads)) in enemies::BIOMES[theme as usize].into_iter().zip(limits) {
            let mut corners = meshes[s as usize].len();
            if let Some(limb) = enemies::limb(s) {
                let n = if limb.pair { 2 } else { 1 };
                assert!(1 + n <= instances);
                corners += n * meshes[enemies::SPECIES + limb.part].len();
            }
            assert!(corners <= 6 * quads, "{s:?}: {} quads", corners / 6);
        }
    }

    #[test]
    fn fins_clear_the_timing_ring_and_side_marks_through_the_stroke() {
        let meshes = enemies::meshes();
        let fin = enemies::SPECIES + enemies::SAIL;
        let mut scene = Scene::default();
        for species in [Species::Manta, Species::CrownRay] {
            // Also cover the resting pose used by Reduce Motion.
            for beat in (0..128).map(|k| Some(f64::from(k) / 64.0)).chain([None]) {
                scene.clear();
                enemies::draw(
                    &mut scene,
                    species,
                    &Stance {
                        pos: [0.0; 3],
                        face: math::QUAT_ID,
                        size: 1.0,
                        body: [1.0; 3],
                        trim: [0.0; 3],
                        glow: 1.0,
                        beat,
                        id: 3,
                    },
                );
                assert_eq!(scene.len(), 3);
                let fins = &scene.lists[BASE_MESHES + fin];
                assert_eq!(fins.len(), 2);
                for f in fins {
                    for v in &meshes[fin] {
                        let p = math::quat_rotate(f.rot, v.pos);
                        assert!(p[2] + f.pos[2] < 0.0, "ring in front");
                        // The bar's inner edge is at 1.55 - 0.13 radii.
                        assert!((p[0] + f.pos[0]).abs() < 1.4, "{species:?} at {beat:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn fins_mirror_and_recover_in_depth_on_the_upstroke() {
        for period in [1.0, 2.0] {
            let tip = |side, phase| math::quat_rotate(glide(Some(phase * period), 1.0 / period, side), [5.0, 0.0, 0.0]);
            let [down, rise, up, fall] = [0.0, 0.25, 0.5, 0.75].map(|phase| tip(1.0, phase));
            assert!(down[1] < -2.0 && up[1] > 2.0 && rise[2] < fall[2] - 2.0);
            assert_eq!(down, tip(1.0, 1.0));
            for phase in [0.0, 0.25, 0.5, 0.75] {
                let [x, y, z] = tip(-1.0, phase);
                let other = tip(1.0, phase);
                assert!((x + other[0]).abs() + (y - other[1]).abs() + (z - other[2]).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn glasswork_hard_drop_shows_all_three_rays_at_the_same_judged_points() {
        use crate::game::{HandPose, Play};
        use crate::mesh::MeshId;
        use pulsefire_audio::song::{find, Section, Song};
        use pulsefire_core::chart::{Difficulty, Hand, NoteKind, Shape};
        use pulsefire_core::tempo::PPQ;

        // Keep the first drop's single taps with their actual note IDs,
        // positions and timing. Shoot them with and without the new art.
        let song = Song::generate(find("glasswork").unwrap());
        let first = song.bar_sections.iter().position(|s| *s == Section::Drop).unwrap();
        let bars = song.bar_sections[first..].iter().take_while(|s| **s == Section::Drop).count();
        let mut chart = song.chart(Difficulty::Hard);
        chart.notes.retain(|n| {
            let bar = (n.tick / (4 * u64::from(PPQ))) as usize;
            (first..first + bars).contains(&bar) && n.shape == Shape::Tap && n.kind != NoteKind::Mine
        });
        let head = [0.0, 1.6, 0.0];
        let mut other = Play::new(&chart, 48_000, head);
        let mut rays = Play::new(&chart, 48_000, head);
        rays.view = crate::app::view_of(&pulsefire_game::Profile::default(), "glasswork");
        let mut scene = Scene::default();
        let mut seen = [false; 3];
        for i in 0..rays.judge.targets().len() {
            let tg = rays.judge.targets()[i];
            let p = rays.judge.position(&tg, tg.frame);
            let t = tg.frame as f64 / 48_000.0;
            scene.clear();
            rays.build_scene(tg.frame, t, chart.tempo.beat_at_seconds(t), &[HandPose::default(); 2], &mut scene);
            let at = |item: &crate::game::Instance| item.pos[..3] == [p.x, p.y, p.z];
            assert!(scene.lists[MeshId::Ring as usize].iter().any(at));
            let kinds = [Species::Skate, Species::Stingray, Species::Manta];
            let which = kinds.iter().position(|s| scene.lists[BASE_MESHES + *s as usize].iter().any(at));
            seen[which.expect("ray centred in its ring")] = true;
            let aim = HandPose {
                pos: head,
                rot: math::quat_look([p.x, p.y - head[1], p.z]),
                valid: true,
            };
            let hand = if tg.kind == NoteKind::Right { Hand::Right } else { Hand::Left };
            for play in [&mut other, &mut rays] {
                let mut cues = Vec::new();
                play.shoot(tg.frame, hand, aim, t, &mut cues);
                play.update(tg.frame, t, &mut cues);
            }
            assert_eq!(rays.outcomes(), other.outcomes());
        }
        assert_eq!(seen, [true; 3]);
        assert_eq!(rays.score.perfect as usize, chart.notes.len());
    }
}
