//! How well the score's digits stand out from whatever is behind them, in
//! every song, with and without their dark edge (`game::hud_back`).
use super::*;
use pulsefire::game::{hud_back::INK, Instance};
use pulsefire::mesh::MeshId;

/// WCAG's floor for large text, for all but one bar in twenty (the ground's
/// edges cross a few). Tracers and lasers are left out: they pass in a blink.
const FLOOR: f32 = 3.0;

pub(super) fn digits(cam: &mut Camera, out: &Path) {
    let profile = Profile::default();
    let mut worst = f32::MAX;
    for spec in pulsefire_audio::song::CATALOGUE {
        let song = Song::generate(spec);
        let pulses = pulsefire::game::PulseTrack::from_song(&song);
        let chart = song.chart(Difficulty::Hard);
        let mut ratios = [Vec::new(), Vec::new()];
        for part in [4, 2] {
            let mut play = Play::new(&chart, RATE, HEAD);
            play.view = pulsefire::app::view_of(&profile, spec.id);
            let frame = render_frame(&mut play, chart.notes.len() / part);
            let t = frame as f64 / f64::from(RATE);
            let mut scene = Scene::default();
            play.build_scene_with(frame, t, chart.tempo.beat_at_seconds(t), Some(&pulses), true, &[HandPose::default(); 2], &mut scene);
            (0..scene.lists.len()).filter(|&m| pulsefire::mesh::is_glow(m)).for_each(|m| scene.lists[m].clear());
            let z = play.hud_base()[2];
            let top = play.hud_base()[1] + 0.2;
            let tiles = scene.lists[MeshId::Tile as usize].clone();
            let bars: Vec<_> = tiles.iter().filter(|i| i.pos[2] == z && i.pos[1] < top).copied().collect();
            let edges: Vec<_> = tiles.iter().filter(|i| i.color == INK).copied().collect();
            // Digits have an edge each; a word below them has one strip.
            let backed = |b: &Instance| edges.iter().any(|e| (0..2).all(|a| (b.pos[a] - e.pos[a]).abs() + b.scale[a] / 2.0 < e.scale[a] / 2.0));
            let bare = bars.iter().filter(|b| !backed(b)).count();
            assert!(bars.len() > 4 && bare == 0, "{}: {} of {} bars with nothing dark behind them", spec.id, bare, bars.len());
            for (k, ratios) in ratios.iter_mut().enumerate() {
                if k == 0 {
                    scene.lists[MeshId::Tile as usize].retain(|i| i.color != INK);
                } else {
                    scene.lists[MeshId::Tile as usize].clone_from(&tiles);
                }
                // Pixels are read back only for a picture; one pair is kept.
                let path = if (spec.id, part) == ("tin-carousel", 4) {
                    out.join(["score-plain.png", "score-edged.png"][k])
                } else {
                    std::env::temp_dir().join("score.png")
                };
                cam.draw(&scene, Some(&path), |pixels| {
                    for eye in 0..2 {
                        ratios.extend(bars.iter().filter_map(|b| contrast(pixels, eye, b, &bars)));
                    }
                });
            }
        }
        let [before, after] = ratios.map(|mut r| {
            r.sort_unstable_by(f32::total_cmp);
            let low = r.iter().filter(|&&v| v < FLOOR).count() as f32 / r.len() as f32;
            (r[r.len() / 20], r[r.len() / 2], low * 100.0)
        });
        println!("score {}: contrast p5 {:.1} -> {:.1}, median {:.1} -> {:.1}, under {FLOOR}: {:.0}% -> {:.0}%",
            spec.id, before.0, after.0, before.1, after.1, before.2, after.2);
        worst = worst.min(after.0);
    }
    assert!(worst >= FLOOR, "the score is hard to read in some song: {worst:.1}");
}

/// Luminance of a bar's middle against the ground just beside it.
fn contrast(pixels: &[u8], eye: usize, bar: &Instance, bars: &[Instance]) -> Option<f32> {
    let [x, y, z, _] = bar.pos;
    let [w, h, ..] = bar.scale;
    let beside = 0.006;
    let (mut sum, mut n) = (0.0, 0);
    for [dx, dy] in [[w / 2.0 + beside, 0.0], [-w / 2.0 - beside, 0.0], [0.0, h / 2.0 + beside], [0.0, -h / 2.0 - beside]] {
        let p = [x + dx, y + dy, z];
        let on = |b: &Instance| (p[0] - b.pos[0]).abs() < b.scale[0] / 2.0 + 0.004 && (p[1] - b.pos[1]).abs() < b.scale[1] / 2.0 + 0.004;
        if !bars.iter().any(on) {
            sum += luminance(pixels, eye, p)?;
            n += 1;
        }
    }
    (n > 0).then(|| Some((luminance(pixels, eye, [x, y, z])? + 0.05) / (sum / n as f32 + 0.05)))?
}

/// `pixels` holds one square picture per eye, one after the other.
fn luminance(pixels: &[u8], eye: usize, at: [f32; 3]) -> Option<f32> {
    let [x, y, _, w] = math::transform(&eyes()[eye], at);
    let size = EYE as usize;
    let px = |v: f32| ((v / w * 0.5 + 0.5) * EYE as f32) as usize;
    let (x, y) = (px(x), px(y));
    let i = (eye * size * size + y * size + x) * 4;
    let rgb = (w > 0.0 && x < size && y < size).then(|| &pixels[i..i + 3])?;
    Some(luma(rgb))
}

/// Relative luminance of an sRGB pixel.
pub(super) fn luma(rgb: &[u8]) -> f32 {
    let linear = |c: u8| (f32::from(c) / 255.0).powf(2.2);
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
}
