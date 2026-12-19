//! Salt Radio. The hare listens to the offbeat snares. The aerial
//! on the receiver swings the same way, at half speed on the giant.

// Leave space above the brow for two long ears. The shaded muzzle
// sits behind the white aim diamond when the hare carries a shield.
pub(super) const HARE: &[&str] = &[
    "....", "....", ".bbb", "bdss", "bdst", ".bbb", ".ttt", ".b..",
];
pub(super) const EAR: &[&str] = &["ttts", "bbb."];

// Bright brow, short bill, dark tail tips and barred flight feathers.
pub(super) const PTARMIGAN: &[&str] = &[".tt", "bdb", "bdt", "bbb", "bsb", ".tt", ".bb", ".d."];
pub(super) const WING: &[&str] = &["ttt", "sss", "ss."];

// Black ear tips, broad cheek fur and a dark button nose.
pub(super) const FOX: &[&str] = &[
    ".d...", ".bt..", ".bbbb", "tbdhb", ".ttbd", "..ttt", "...bb",
];

// Two lit tuning knobs above the steel. The plates come away to
// uncover the speaker grille.
pub(super) const RADIO: &[&str] = &[
    ".....", ".bhdb", ".bddb", "tbbbb", "tbttt", ".bsds", ".bttt", "..b..",
];
pub(super) const AERIAL: &[&str] = &["ssst"];

/// Salt Radio's hook repeats every eight sixteenths. Point straight
/// up on the kick, right on step 3, left on step 6, then back up.
/// Ease to a stop at each accent, including the short return stroke.
pub(super) fn sway(beat: Option<f64>) -> f32 {
    let Some(b) = beat else { return 0.0 };
    let step = (b.rem_euclid(2.0) * 4.0) as f32;
    let (from, to, t) = if step < 3.0 {
        (0.0, 1.0, step / 3.0)
    } else if step < 6.0 {
        (1.0, -1.0, (step - 3.0) / 3.0)
    } else {
        (-1.0, 0.0, (step - 6.0) / 2.0)
    };
    from + (to - from) * t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use crate::enemies::{self, Species::*, Stance};
    use crate::game::Scene;
    use crate::math;
    use crate::mesh::BASE_MESHES;

    fn stance(beat: Option<f64>) -> Stance {
        Stance {
            pos: [0.; 3],
            face: math::QUAT_ID,
            size: 1.,
            body: [1.; 3],
            trim: [0.; 3],
            glow: 1.,
            beat,
            id: 0,
        }
    }

    #[test]
    fn each_salt_radio_note_fits_its_previous_draw_budget() {
        let theme = pulsefire_game::catalogue::theme("salt-radio");
        let cast = enemies::BIOMES[theme as usize];
        assert_eq!(cast, [SnowHare, Ptarmigan, ArcticFox, Radio]);
        let meshes = enemies::meshes();
        let mut scene = Scene::default();
        let mut cost = |s| {
            scene.clear();
            enemies::draw(&mut scene, s, &stance(Some(0.75)));
            let quads = scene.lists[BASE_MESHES..]
                .iter()
                .zip(&meshes)
                .map(|(list, mesh)| list.len() * mesh.len() / 6)
                .sum::<usize>();
            (scene.len(), quads)
        };
        for (new, old) in cast.into_iter().zip([Crab, Owl, Watcher, Drone]) {
            let (n, q) = cost(new);
            let (limit, budget) = cost(old);
            assert!(
                n <= limit && q <= budget,
                "{new:?}: {n}/{limit} instances, {q}/{budget} quads"
            );
        }
    }

    #[test]
    fn ears_and_aerial_lean_together_on_the_two_offbeat_snares() {
        use pulsefire_audio::song::{find, Section, Song};
        use pulsefire_audio::synth::Instr;
        use pulsefire_core::tempo::PPQ;

        let song = Song::generate(find("salt-radio").unwrap());
        let mut scene = Scene::default();
        let mut pose = |beat| {
            scene.clear();
            for s in [SnowHare, Radio] {
                enemies::draw(&mut scene, s, &stance(beat));
            }
            // Measure both ears relative to the face to remove its idle lean.
            let head = scene.lists[BASE_MESHES + SnowHare as usize][0];
            let parts = &scene.lists[BASE_MESHES + enemies::SPECIES..];
            let ears = &parts[enemies::EAR];
            let [a, b] = [0, 1].map(|i| {
                let q = math::quat_mul(math::quat_conj(head.rot), ears[i].rot);
                math::quat_rotate(q, [1., 0., 0.])[0]
            });
            let aerial = parts[enemies::AERIAL][0].rot;
            [a + b, math::quat_rotate(aerial, [1., 0., 0.])[0]]
        };
        let mut seen = [0; 2];
        for e in &song.events {
            if e.section != Section::Drop || e.instr != Instr::Snare || e.salience != 2 {
                continue;
            }
            let beat = e.tick as f64 / f64::from(PPQ);
            let first = beat.rem_euclid(2.0) < 1.0;
            let sign = if first { 1. } else { -1. };
            assert!(pose(Some(beat)).iter().all(|x| x * sign > 0.5));
            seen[usize::from(first)] += 1;
        }
        assert!(seen[0] > 0 && seen[0] == seen[1]);
        for beat in [None, Some(0.), Some(2.), Some(1024.)] {
            assert!(pose(beat).iter().all(|x| x.abs() < 1e-5));
        }
    }
}
