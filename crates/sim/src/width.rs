//! The music's stereo picture: how far each song leans to one side, and how
//! wide it is. In a headset a lean is heard as the whole song standing beside
//! you, and bass that differs between the ears as pressure in one of them.

use super::{mix::Biquad, per_song, Mixer, SfxQueue, Song, RATE};
use pulsefire_audio::song::Section;
use pulsefire_core::tempo::PPQ;
use std::fmt::Write;
use std::sync::Arc;

/// Most one ear may be louder than the other in any band, dB.
const LEAN_DB: f64 = 0.8;
/// Width of each band, dB: the bass in the middle, the rest wide but never
/// wider than what both ears share, so that it stays whole in mono.
const WIDTH_DB: [std::ops::RangeInclusive<f64>; 4] = [-99.0..=-20.0, -12.0..=0.0, -15.0..=0.0, -15.0..=0.0];

const BANDS: [&str; 4] = ["<150", "150-2k", "2k-6k", ">6k"];

/// Energy of the left, right, middle and side signal in each band.
#[derive(Default)]
struct Picture([[f64; 4]; 4]);

impl Picture {
    fn of(stereo: &[f32]) -> Picture {
        let mut e = Picture::default();
        for (band, e) in e.0.iter_mut().enumerate() {
            let (lo, hi) = [(None, Some(150.0)), (Some(150.0), Some(2000.0)), (Some(2000.0), Some(6000.0)), (Some(6000.0), None)][band];
            let stages: Vec<Biquad> = lo.map(Biquad::highpass).into_iter().chain(hi.map(Biquad::lowpass)).flat_map(|b| [b, b]).collect();
            let mut f = [stages.clone(), stages];
            for fr in stereo.chunks_exact(2) {
                let [l, r] = [0, 1].map(|c| f[c].iter_mut().fold(f64::from(fr[c]), |x, b| b.run(x)));
                for (a, x) in e.iter_mut().zip([l, r, (l + r) * 0.5, (l - r) * 0.5]) {
                    *a += x * x;
                }
            }
        }
        e
    }
    /// How much louder the right ear is, dB.
    fn lean(&self, band: usize) -> f64 {
        db(self.0[band][1] / self.0[band][0])
    }
    /// The difference between the ears against what they share, dB.
    fn width(&self, band: usize) -> f64 {
        db(self.0[band][3] / self.0[band][2])
    }
}

fn db(x: f64) -> f64 {
    10.0 * x.max(1e-9).log10()
}

/// Appends the report. Returns one message per part outside the limits.
pub fn append(report: &mut String) -> Vec<String> {
    report.push_str("\n## Stereo picture\n\nFirst 8 bars of the first verse, the first drop, that drop at x8, and in Overdrive. Lean: how much louder the right ear is, dB. Width: side against middle, dB. CI fails outside the limits in `width.rs`.\n\n| Song | Part |");
    for what in ["Lean", "Width"] {
        BANDS.iter().for_each(|b| write!(report, " {what} {b} |").unwrap());
    }
    report.push_str("\n|---|---|---|---|---|---|---|---|---|---|\n");
    let mut failures = Vec::new();
    for (spec, parts) in per_song(|spec| {
        let song = Song::generate(spec);
        let events: Arc<[_]> = Arc::from(pulsefire_audio::heat::schedule(&song, RATE));
        let at = |b: usize| song.tempo.tick_to_frame(b as u64 * 4 * PPQ as u64, RATE);
        let parts = [("verse", Section::Verse, 0), ("drop", Section::Drop, 0), ("drop x8", Section::Drop, 3), ("drop overdrive", Section::Drop, pulsefire_audio::heat::OVERDRIVE)].map(|(name, section, heat)| {
            let bar = song.bar_sections.iter().position(|s| *s == section).unwrap_or(0);
            let mut mixer = Mixer::new(RATE, Arc::new(SfxQueue::new()));
            mixer.load(events.clone(), at(bar));
            mixer.set_delay(song.delay_secs());
            mixer.set_trim(spec.music_trim());
            mixer.controls().set_heat(heat);
            mixer.set_playing(true);
            let mut pcm = vec![0.0f32; 2 * (at(bar + 8) - at(bar)) as usize];
            pcm.chunks_mut(2 * 480).for_each(|b| mixer.render(b));
            (name, Picture::of(&pcm))
        });
        (spec, parts)
    }) {
        for (name, p) in parts {
            let _ = write!(report, "| {} | {name} |", spec.title);
            (0..4).for_each(|b| write!(report, " {:+.1} |", p.lean(b)).unwrap());
            (0..4).for_each(|b| write!(report, " {:.1} |", p.width(b)).unwrap());
            report.push('\n');
            for b in (0..4).filter(|&b| p.lean(b).abs() > LEAN_DB || !WIDTH_DB[b].contains(&p.width(b))) {
                failures.push(format!("{} {name}, {} Hz: leans {:+.1} dB, width {:.1} dB", spec.id, BANDS[b], p.lean(b), p.width(b)));
            }
        }
    }
    failures
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_in_one_ear_leans_and_one_in_both_does_not() {
        let tone = |r: f32| -> Vec<f32> { (0..RATE / 10).flat_map(|i| { let x = (i as f32 * 0.13).sin(); [x, x * r] }).collect() };
        let (both, half) = (Picture::of(&tone(1.0)), Picture::of(&tone(0.5)));
        assert!(both.lean(1).abs() < 1e-6 && both.width(1) < -80.0);
        assert!((half.lean(1) + 6.02).abs() < 0.01 && (half.width(1) + 9.54).abs() < 0.01);
    }
}
