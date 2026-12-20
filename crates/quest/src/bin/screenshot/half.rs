//! The shaders mark light and colour `mediump`: the Quest works those out in
//! 16 bits. The software GPU ignores the mark, so each arena is drawn a
//! second time with shaders that really use 16 bits, and compared.
use super::{Camera, Path, Scene, EYE};

/// Pixels whose colour may move by more than a dot's edge does. Where a
/// value lies right at a threshold, a dot may fall either way.
const MOVED: u8 = 12;
const MAX_MOVED: f64 = 0.005;
/// Most the whole picture may grow lighter or darker, in steps of 255.
const MAX_SHIFT: f64 = 0.1;

/// Says what is wrong, and then leaves `half-<name>.png` beside the picture.
pub(super) fn compare(cam: &mut Camera, scene: &Scene, name: &str, out: &Path) -> Option<String> {
    let path = out.join(format!("half-{name}.png"));
    let mut full = Vec::new();
    cam.draw(scene, Some(&path), |pixels| full.extend_from_slice(pixels));
    let real = cam.renderer.swap_half().expect("16-bit shaders");
    let (mut moved, mut shift) = (0usize, [0i64; 3]);
    cam.draw(scene, Some(&path), |pixels| {
        for (a, b) in full.chunks_exact(4).zip(pixels.chunks_exact(4)) {
            moved += usize::from((0..3).any(|k| a[k].abs_diff(b[k]) > MOVED));
            for k in 0..3 {
                shift[k] += i64::from(b[k]) - i64::from(a[k]);
            }
        }
    });
    cam.renderer.swap_half().expect("shipping shaders");
    if !real {
        assert!(std::env::var_os("REQUIRE_GPU_STATS").is_none(), "no spirv-opt: 16-bit shaders were not checked");
        let _ = std::fs::remove_file(path);
        return None;
    }
    let pixels = 2.0 * f64::from(EYE * EYE);
    let moved = moved as f64 / pixels;
    let shift = shift.map(|s| s as f64 / pixels);
    println!("{name} in 16 bits: {:.3}% of pixels moved, shift {shift:.3?}", moved * 100.0);
    if moved > MAX_MOVED || shift.iter().any(|s| s.abs() > MAX_SHIFT) {
        return Some(format!("{name}: {:.2}% of pixels moved, shift {shift:.3?}", moved * 100.0));
    }
    let _ = std::fs::remove_file(path);
    None
}
