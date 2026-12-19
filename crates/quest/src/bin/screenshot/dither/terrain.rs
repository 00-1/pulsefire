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
    // almost exactly 5.5. Watch which Bayer ranks round fog up.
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
            let path = out.join(format!("{name}.png"));
            cam.draw_from(&scene, &views, Some(&path), |rgba| {
                let mut samples = [[[0; 2]; 16]; 2];
                for (eye, view) in views.iter().enumerate() {
                    let offset = |k: usize| (k as f32 - 1.5) * pitch;
                    for j in 0..4 {
                        for i in 0..4 {
                            let point = [offset(i), y, offset(j) - depth];
                            let [x, y, _, w] = math::transform(view, point);
                            let px = |p: f32| ((p / w + 1.) * 0.5 * EYE as f32) as usize;
                            let at = ((eye * EYE as usize + px(y)) * EYE as usize + px(x)) * 4;
                            // The patch centre is at the start of a Bayer tile.
                            let rank = BAYER[(j + 2) % 4][(i + 2) % 4];
                            samples[eye][rank] = [rgba[at], rgba[at + 2]];
                        }
                    }
                }
                check(&name, pitch, samples);
            });
        }
    }
}

fn check(name: &str, pitch: f32, [left, right]: [[[u8; 2]; 16]; 2]) {
    for (rank, (l, r)) in left.iter().zip(&right).enumerate() {
        // Blue in sRGB is about 17 or 9 for fog 5/7 or 6/7. At grazing
        // rank 9 lies 11.75 m away. Its 5.406 plus the threshold (0.546
        // after blending with the next grid) still rounds down.
        let blue = if rank < 8 || (pitch == 0.5 && rank == 9) {
            17
        } else {
            9
        };
        assert!(
            l[1].abs_diff(blue) <= 1 && r[1].abs_diff(blue) <= 1,
            "{name} rank {rank}: expected fog blue {blue}, got {l:?} {r:?}"
        );
        assert!(
            l[0].abs_diff(r[0]) <= 1 && l[1].abs_diff(r[1]) <= 1,
            "{name} rank {rank}: eyes disagree {l:?} {r:?}"
        );
    }
    if pitch == 0.125 {
        // Same half-metre grain and same fog. Only the lighting step differs.
        for eye in [left, right] {
            assert!(
                eye[6][0] > eye[2][0].saturating_add(4),
                "{name}: flat water {eye:?}"
            );
        }
    }
    println!("{name}: 16 matching light and fog samples");
}
