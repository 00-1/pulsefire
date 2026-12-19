//! Check actual terrain tones at a fixed range under different foreshortening.
use super::{eyes, math, Camera, Path, Scene, BAYER, EYE, HEAD};
use pulsefire::{
    game::{Ground, Instance},
    terrain::{FLOOR, PIECES},
};
use pulsefire_game::catalogue;

pub(super) fn probe(cam: &mut Camera<'_>, out: &Path) {
    // Second Wind's first piece gives us a clear patch of water around
    // local (4, 12). Move its centre to 11 m, where 7 * exp(-.022 d) is
    // almost exactly 5.5. Half the Bayer ranks should round fog up.
    const RANGE: f32 = 11.;
    for (angle, pitch) in [("steep", 0.125), ("grazing", 0.5)] {
        // For a projected pitch of 1/170 radian, sin(angle) = d/(170 pitch).
        let drop = RANGE * RANGE / (170. * pitch);
        let depth = (RANGE * RANGE - drop * drop).sqrt();
        let y = HEAD[1] - drop;
        let mut scene = Scene::default();
        scene.ground.push(Ground {
            piece: u16::from(catalogue::theme("second-wind")) * PIECES as u16,
            behind: true,
            inst: Instance {
                pos: [-4., y - (FLOOR - 1.), -depth - 12., 0.],
                // Amber water, no glints. Blue comes only from the fog.
                scale: [1., 0.5, 0., 1.],
                ..Instance::default()
            },
        });

        for zoom in [1, 2] {
            let mut views = eyes();
            // Halve sample spacing in just the right eye. This stresses
            // derivative-based sizing without requiring a density map.
            for col in &mut views[1] {
                col[0] *= zoom as f32;
                col[1] *= zoom as f32;
            }
            let name = format!("terrain-{angle}-{zoom}x");
            cam.draw_from(
                &scene,
                &views,
                Some(&out.join(format!("{name}.png"))),
                |rgba| {
                    let mut samples = [[[0; 2]; 16]; 2];
                    for (eye, view) in views.iter().enumerate() {
                        for j in 0..4 {
                            for i in 0..4 {
                                let offset = |k: usize| (k as f32 - 1.5) * pitch;
                                let point = [offset(i), y, offset(j) - depth];
                                let [x, y, _, w] = math::transform(view, point);
                                let px = |p: f32| ((p / w + 1.) * 0.5 * EYE as f32) as usize;
                                let at = ((eye * EYE as usize + px(y)) * EYE as usize + px(x)) * 4;
                                let rank = BAYER[(j + 2) % 4][(i + 2) % 4];
                                samples[eye][rank] = [rgba[at], rgba[at + 2]];
                            }
                        }
                    }
                    check(&name, samples);
                },
            );
        }
    }
}

fn check(name: &str, [left, right]: [[[u8; 2]; 16]; 2]) {
    // Blue in sRGB is about 17 or 9 for fog 5/7 or 6/7. The far and near
    // rows blend in adjacent grid sizes, so allow two marginal ranks.
    let errors = [left, right].map(|eye| {
        eye.iter()
            .enumerate()
            .filter(|&(rank, &[_, blue])| blue.abs_diff(if rank < 8 { 17 } else { 9 }) > 1)
            .count()
    });
    let different = left
        .iter()
        .zip(&right)
        .filter(|(l, r)| l[0].abs_diff(r[0]) > 1 || l[1].abs_diff(r[1]) > 1)
        .count();
    println!("{name} fog rank errors {errors:?}, stereo tone differences {different}/16");
    assert!(
        errors.into_iter().all(|n| n <= 2),
        "{name}: wrong dot size {left:?} {right:?}"
    );
    assert!(different <= 1, "{name}: eyes disagree {left:?} {right:?}");
}
