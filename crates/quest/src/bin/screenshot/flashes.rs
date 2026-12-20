//! How much of the view the music's light flashes, and how often, in every
//! song: the measure photosensitivity guidelines use (WCAG 2.3.1). It
//! allows three flashes a second, or more if they are small.
use super::legible::luma;
use super::*;
use pulsefire::game::PulseTrack;

/// A flash: a change of relative luminance by a tenth of full white, where
/// the darker side is under 0.8.
const CHANGE: f32 = 0.1;
const BRIGHT: f32 = 0.8;
/// Ten degrees of the view in pixels, and how much of such a square may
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
                cam.render(&scene, &eyes(), CLEAR, Some(|data: &[u8]| light.extend(data[..(EYE * EYE * 4) as usize].chunks_exact(4).map(luma))));
                light
            });
            let [on, off] = &mut seen;
            let flashes: Vec<bool> = on.iter().zip(off.iter()).map(|(a, b)| (a - b).abs() >= CHANGE && a.min(*b) < BRIGHT).collect();
            let size = EYE as usize;
            let view = flashes.iter().filter(|f| **f).count() as f32 / flashes.len() as f32;
            let square = |x: usize, y: usize| (y..y + WINDOW).map(|y| flashes[y * size + x..][..WINDOW].iter().filter(|f| **f).count()).sum::<usize>();
            let at = || (0..=size - WINDOW).step_by(WINDOW / 4);
            let densest = at().flat_map(|y| at().map(move |x| (x, y))).map(|(x, y)| square(x, y)).max().unwrap_or(0) as f32 / (WINDOW * WINDOW) as f32;
            worst = (worst.0.max(view), worst.1.max(densest));
        }
        println!("flashes {}: at most {most} a second, {:.1}% of the view, {:.0}% of the densest 10 degrees", spec.id, worst.0 * 100.0, worst.1 * 100.0);
        if most > OFTEN && worst.1 >= SHARE {
            bad.push(spec.id);
        }
    }
    assert!(bad.is_empty(), "large flashes more than {OFTEN} times a second in {bad:?}");
}
