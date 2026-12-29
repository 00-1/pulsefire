//! How much of the view the music's light flashes, and how often, in every
//! song: the measure photosensitivity guidelines use (WCAG 2.3.1). It
//! allows three flashes a second, or more if they are small.
use super::*;
use pulsefire::game::PulseTrack;

/// A flash: a change of relative luminance by a tenth of full white, where
/// the darker side is under 0.8.
const CHANGE: f32 = 0.1;
const BRIGHT: f32 = 0.8;
/// Approximately ten degrees at the centre of the view in pixels, and how much of such a square may
/// flash more often than `OFTEN` times in a second.
const WINDOW: usize = 77;
const SHARE: f32 = 0.25;
const OFTEN: usize = 3;
/// Moments looked at in each song.
const LOOKS: usize = 6;

pub(super) fn measure(cam: &mut Camera, _: &Path) {
    let profile = Profile::default();
    let mut bad = Vec::new();
    for spec in pulsefire_audio::song::CATALOGUE {
        let song = Song::generate(spec);
        let pulses = PulseTrack::from_song(&song);
        let chart = song.chart(Difficulty::Hard);
        let mut beats = [pulses.kicks(), pulses.accents()].concat();
        beats.sort_by(f64::total_cmp);
        beats.dedup();
        let secs = |beat: f64| chart.tempo.tick_to_seconds((beat * f64::from(pulsefire_core::tempo::PPQ)).round() as u64);
        let times: Vec<f64> = beats.iter().map(|&b| secs(b)).collect();
        let a_second = |i: usize| times[i..].iter().take_while(|&&t| t < times[i] + 1.0).count();
        let most = (0..times.len()).map(a_second).max().unwrap_or(0);

        let mut play = Play::new(&chart, RATE, HEAD);
        play.view = pulsefire::app::view_of(&profile, spec.id);
        let mut worst = (0.0f32, 0.0f32);
        for k in 1..=LOOKS {
            // The same moment of the ride lit as the light jumps and just
            // before it: only the music's light differs.
            let i = k * (beats.len() - 1) / (LOOKS + 1);
            let frame = (times[i] * f64::from(RATE)) as i64;
            let mut seen = [beats[i], beats[i] - 1e-4].map(|beat| {
                let mut scene = Scene::default();
                play.build_scene_with(frame, times[i], beat, Some(&pulses), true, &[HandPose::default(); 2], &mut scene);
                let mut light = Vec::new();
                cam.render(&scene, &eyes(), CLEAR, Some(|data: &[u8]| light.extend(data.chunks_exact(4).map(luma))));
                light
            });
            let [on, off] = &mut seen;
            let (view, densest) = coverage(on, off, EYE as usize, WINDOW);
            worst = (worst.0.max(view), worst.1.max(densest));
        }
        println!("flashes {}: at most {most} a second, {:.1}% of the view, {:.0}% of the densest {WINDOW}px square", spec.id, worst.0 * 100.0, worst.1 * 100.0);
        if most > OFTEN && worst.1 >= SHARE {
            bad.push(spec.id);
        }
    }
    assert!(bad.is_empty(), "large flashes more than {OFTEN} times a second in {bad:?}");
}

// The screenshot target is R8G8B8A8_SRGB. Decode before comparing luminance.
fn luma(rgb: &[u8]) -> f32 {
    let linear = |c: u8| {
        let v = f32::from(c) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
}

// Readback packs the eyes consecutively. Never average one eye into the other.
fn coverage(on: &[f32], off: &[f32], size: usize, width: usize) -> (f32, f32) {
    let area = size * size;
    assert_eq!(on.len(), area * VIEW_COUNT as usize);
    assert_eq!(off.len(), on.len());
    let mut view = 0;
    let mut peak = 0;
    for (a, b) in on.chunks_exact(area).zip(off.chunks_exact(area)) {
        let mask: Vec<bool> = a.iter().zip(b).map(|(&x, &y)| (x - y).abs() >= CHANGE && x.min(y) < BRIGHT).collect();
        view = view.max(mask.iter().filter(|&&v| v).count());
        peak = peak.max(densest(&mask, size, width));
    }
    (view as f32 / area as f32, peak as f32 / (width * width) as f32)
}

// Slide by one pixel in both directions, including the bottom and right edges.
// Rolling column sums keep the work linear in the number of pixels.
fn densest(mask: &[bool], size: usize, width: usize) -> usize {
    let mut columns = vec![0usize; size];
    let mut peak = 0;
    for y in 0..size {
        for (x, col) in columns.iter_mut().enumerate() {
            *col += usize::from(mask[y * size + x]);
            if y >= width {
                *col -= usize::from(mask[(y - width) * size + x]);
            }
        }
        if y + 1 >= width {
            let mut sum = columns[..width].iter().sum::<usize>();
            peak = peak.max(sum);
            for x in width..size {
                sum = sum - columns[x - width] + columns[x];
                peak = peak.max(sum);
            }
        }
    }
    peak
}

#[test]
fn right_eye_corner_can_exceed_the_limit_alone() {
    let n = EYE as usize;
    let off = vec![0.0; 2 * n * n];
    let mut on = off.clone();
    for row in on[n * n..].chunks_mut(n).rev().take(20) {
        row[n - WINDOW..].fill(1.0);
    }
    let (_, peak) = coverage(&on, &off, n, WINDOW);
    assert_eq!(peak, 20.0 / WINDOW as f32);
    assert!(peak > SHARE);
}

#[test]
fn rolling_counts_match_all_squares() {
    let mut seed = 42u32;
    for n in 1..=24 {
        let mask: Vec<bool> = (0..n * n).map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 31 != 0
        }).collect();
        for w in 1..=n {
            let mut expected = 0;
            for y in 0..=n - w {
                for x in 0..=n - w {
                    let count = (y..y + w).map(|r| mask[r * n + x..][..w].iter().filter(|&&v| v).count()).sum::<usize>();
                    expected = expected.max(count);
                }
            }
            assert_eq!(densest(&mask, n, w), expected);
        }
    }
}
