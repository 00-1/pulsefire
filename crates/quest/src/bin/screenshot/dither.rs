//! Exercise the actual scene, glow, land and sky shaders on the stereo rig.
use super::{eyes, math, Camera, Path, Scene, EYE, HEAD};
use pulsefire::{math::QUAT_ID, mesh::MeshId};
use std::time::Instant;

#[path = "dither/terrain.rs"]
mod terrain;

/// Pair two of the heaviest regular captures with their undithered versions.
/// Time warm draws through queue completion, alternating AB and BA to share
/// drift. Wall time on a software GPU is diagnostic. Invocation counts can
/// be checked exactly, even on a busy runner.
pub(super) fn compare(cam: &mut Camera<'_>, scene: &Scene, out: &Path, name: &str) {
    let on = cam.draw(scene, None, |_| {});
    cam.renderer.swap_dither_reference().expect("dither off");
    let off = cam.draw(scene, Some(&out.join(format!("before-{name}.png"))), |_| {});
    assert_eq!(on, off, "{name}: shader invocation counts changed");

    const PAIRS: usize = 24;
    let mut samples = [[0.0; PAIRS]; 2];
    for i in 0..PAIRS {
        let first = i % 2;
        let start = Instant::now();
        cam.draw(scene, None, |_| {});
        samples[first][i] = start.elapsed().as_secs_f64() * 1e3;
        cam.renderer.swap_dither_reference().expect("swap dither");
        let start = Instant::now();
        cam.draw(scene, None, |_| {});
        samples[1 - first][i] = start.elapsed().as_secs_f64() * 1e3;
    }
    cam.renderer.swap_dither_reference().expect("dither on");
    let [before, after] = samples.map(|mut times| {
        times.sort_unstable_by(f64::total_cmp);
        (times[PAIRS / 2 - 1] + times[PAIRS / 2]) * 0.5
    });
    println!("{name} dithered shaders: {PAIRS} pairs, median stereo draw off {before:.2} ms, on {after:.2} ms, invocations {on:?}");
}

const BAYER: [[usize; 4]; 4] = [
    [0, 8, 2, 10],
    [12, 4, 14, 6],
    [3, 11, 1, 9],
    [15, 7, 13, 5],
];

/// Identical cyan faces at 2 and 24 metres above an amber halo. The faces
/// occupy the same angular width. Only fog should change their tone.
pub(super) fn probe(cam: &mut Camera<'_>, out: &Path) {
    terrain::probe(cam, out);
    let mut scene = Scene::default();
    for (z, slope) in [(2., 0.55), (24., 0.20)] {
        scene.push(MeshId::Tile, [0., HEAD[1] + slope * z, -z], [z, 0.25 * z, 1.], QUAT_ID, [0.1, 0.85, 1., 0.]);
    }
    scene.push(MeshId::Glow, [0., HEAD[1] - 1., -2.], [0.8; 3], QUAT_ID, [1., 0.62, 0.12, 0.8]);
    let mut plain = Vec::new();
    cam.renderer.swap_dither_reference().expect("dither off");
    cam.draw(&scene, Some(&out.join("before-dither-probe.png")), |pixels| plain.extend_from_slice(pixels));
    cam.renderer.swap_dither_reference().expect("dither on");
    cam.draw(&scene, Some(&out.join("dither-probe.png")), |pixels| {
        let size = EYE as usize * EYE as usize * 4;
        for (eye, (a, b)) in plain.chunks_exact(size).zip(pixels.chunks_exact(size)).enumerate() {
            check_eye(eye, a, b);
        }
    });
}

fn check_eye(eye: usize, plain: &[u8], pixels: &[u8]) {
    let w = EYE as usize;
    // Sample the same points on each surface despite asymmetric frusta and
    // parallax. A screen-fixed pattern would miss these cell centres.
    let view = eyes()[eye];
    let sample = |x: f32, y: f32, z: f32| {
        let [cx, cy, _, cw] = math::transform(&view, [x, HEAD[1] + y, -z]);
        let pixel = |p: f32| ((p / cw + 1.0) * 0.5 * EYE as f32) as usize;
        (pixel(cy) * w + pixel(cx)) * 4
    };
    // At 24 sqrt-light steps the fractional parts of the two faces' light
    // are 0.322 and 0.731, rounding up 5 and 12 of the 16 blue samples.
    for (z, slope, high) in [(2., 0.55, 5), (24., 0.20, 12)] {
        let mut levels = [0; 16];
        for (y, row) in BAYER.iter().enumerate() {
            for (x, &rank) in row.iter().enumerate() {
                let u = (x as f32 + 0.5) / 8.0;
                let v = (y as f32 + 0.5) / 8.0;
                levels[rank] = pixels[sample(u * z, (slope + v * 0.25) * z, z) + 2];
            }
        }
        let mid = 16 - high;
        assert!(levels[0] + 4 < levels[15], "eye {eye} at {z} m: {levels:?}");
        assert!(levels[..mid].iter().all(|&v| v == levels[0]) && levels[mid..].iter().all(|&v| v == levels[15]),
            "eye {eye} at {z} m: {levels:?}");
        let mean = levels.map(i32::from).iter().sum::<i32>() / 16;
        assert!((mean - i32::from(plain[sample(0., slope * z, z) + 2])).abs() <= 2);
    }

    // Compare the halo's red falloff to the smooth draw at each Bayer rank.
    let mut error = [0; 16];
    let mut count = [0; 16];
    for y in 0..48 {
        for x in 0..48 {
            let point = |cell: usize| (cell as f32 - 23.5) * 0.8 / 24.0;
            let i = sample(point(x), point(y) - 1., 2.);
            let a = plain[i];
            let b = pixels[i];
            if (64..=192).contains(&a) {
                let rank = BAYER[y % 4][x % 4];
                error[rank] += i32::from(b) - i32::from(a);
                count[rank] += 1;
            }
        }
    }
    assert!(count.iter().all(|&n| n > 20), "eye {eye}: missing halo");
    assert!(error[0] < -3 * count[0] && error[15] > 3 * count[15], "eye {eye}: {error:?}");
    assert!(error.iter().sum::<i32>().abs() < count.iter().sum::<i32>(), "eye {eye}: halo brightness shifted");
}
