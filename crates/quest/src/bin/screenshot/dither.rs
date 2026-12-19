//! Exercise the actual scene and glow fragment shaders on the stereo rig.
use super::{Camera, Path, Scene, EYE, HEAD};
use pulsefire::{math::QUAT_ID, mesh::MeshId};
use std::time::Instant;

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
    println!("{name} scene/glow dither: {PAIRS} pairs, median stereo draw off {before:.2} ms, on {after:.2} ms, invocations {on:?}");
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
    // Blue at the centres of the two strips. At 24 sqrt-light steps the
    // fractional parts are 0.322 and 0.731, rounding up 5 and 12 of 16.
    for (row, high) in [(w / 5, 5), (w * 7 / 20, 12)] {
        let mut levels = [0; 16];
        for y in row..row + 4 {
            for x in w / 2..w / 2 + 4 {
                levels[BAYER[y % 4][x % 4]] = pixels[(y * w + x) * 4 + 2];
            }
        }
        let mid = 16 - high;
        assert!(levels[0] + 4 < levels[15], "eye {eye} row {row}: {levels:?}");
        assert!(levels[..mid].iter().all(|&v| v == levels[0]) && levels[mid..].iter().all(|&v| v == levels[15]),
            "eye {eye} row {row}: {levels:?}");
        let mean = levels.map(i32::from).iter().sum::<i32>() / 16;
        assert!((mean - i32::from(plain[(row * w + w / 2) * 4 + 2])).abs() <= 2);
    }

    // The lower half contains only the halo. Compare its red falloff to
    // the smooth draw at the two ends of the Bayer scale.
    let mut error = [0; 16];
    let mut count = [0; 16];
    for i in w * w / 2..w * w {
        let a = plain[4 * i];
        let b = pixels[4 * i];
        if (64..=192).contains(&a) {
            let rank = BAYER[(i / w) % 4][i % 4];
            error[rank] += i32::from(b) - i32::from(a);
            count[rank] += 1;
        }
    }
    assert!(count.iter().all(|&n| n > 100), "eye {eye}: missing halo");
    assert!(error[0] < -3 * count[0] && error[15] > 3 * count[15], "eye {eye}: {error:?}");
    assert!(error.iter().sum::<i32>().abs() < count.iter().sum::<i32>(), "eye {eye}: halo brightness shifted");
}
