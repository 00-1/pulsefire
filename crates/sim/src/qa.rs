mod peak;

use super::{per_song, Mixer, SfxQueue, Song, RATE};
use pulsefire_core::tempo::PPQ;
use std::fmt::Write;
use std::sync::Arc;

#[derive(Default)]
struct Levels {
    frames: usize,
    sum: [f64; 2],
    energy: f64,
    near: usize,
    full: usize,
    clipped: usize,
}

impl Levels {
    fn add(&mut self, stereo: &[f32]) {
        self.frames += stereo.len() / 2;
        for (i, &sample) in stereo.iter().enumerate() {
            assert!(sample.is_finite(), "non-finite mixer output");
            let x = f64::from(sample);
            self.sum[i % 2] += x;
            self.energy += x * x;
            self.near += usize::from(sample.abs() > 0.99);
            self.full += usize::from(sample.abs() >= 1.0);
            self.clipped += usize::from(sample.abs() > 1.0);
        }
    }

    fn db(&self) -> f64 {
        10.0 * (self.energy / (2 * self.frames) as f64).log10()
    }

    fn hot(&self) -> bool {
        self.near * 1000 > 2 * self.frames
    }
}

pub fn append(report: &mut String) {
    report.push_str("\n## Section levels at 48 kHz\n\nQuiet below −24 dBFS RMS. Hot above 0.1% of samples past ±0.99. Full counts samples at or beyond ±1. Clips count values the WAV writer would clamp. Outro includes the ending bar.\n\n");
    report.push_str("| Song | Start bar | Section | RMS dBFS | DC L | DC R | Past ±0.99 | Full | Clips | Flags |\n|---|---|---|---|---|---|---|---|---|---|\n");
    let mut peaks = String::from("\n## Music peaks at 48 kHz\n\nFourfold interpolation estimates peaks between samples. Positive dBTP warrants review. Gameplay feedback excluded.\n\n| Song | Sample dBFS | Estimated dBTP |\n|---|---:|---:|\n");
    for (rows, peak_row) in per_song(|spec| {
        let mut report = String::new();
        let mut peak = peak::Peak::default();
        let song = Song::generate(spec);
        let mut mixer = Mixer::new(RATE, Arc::new(SfxQueue::new()));
        mixer.load(Arc::from(song.compile(RATE)), 0);
        mixer.set_delay(song.delay_secs());
        mixer.set_trim(spec.music_trim());
        mixer.set_playing(true);
        let mut frame = 0;
        let mut bar = 0;
        let mut buf = [0.0; 384];
        for &(section, bars) in spec.sections {
            let start = bar + 1;
            bar += bars;
            let tick = if bar == song.bars { song.end_tick() } else { u64::from(bar) * 4 * PPQ as u64 };
            let end = song.tempo.tick_to_frame(tick, RATE) as usize;
            let mut levels = Levels::default();
            while frame < end {
                let n = (end - frame).min(buf.len() / 2);
                mixer.render(&mut buf[..2 * n]);
                peak.add(&buf[..2 * n]);
                levels.add(&buf[..2 * n]);
                frame += n;
            }
            let dc = levels.sum.map(|sum| sum / levels.frames as f64);
            let quiet = if levels.db() < -24.0 { "quiet" } else { "" };
            let hot = if levels.hot() { "hot" } else { "" };
            writeln!(
                report,
                "| {} | {start} | {section:?} | {:.2} | {:.6} | {:.6} | {} | {} | {} | {quiet} {hot} |",
                spec.title, levels.db(), dc[0], dc[1], levels.near, levels.full, levels.clipped
            ).unwrap();
        }
        let (sample, estimate) = peak.finish();
        (report, format!("| {} | {sample:.2} | {estimate:.2} |\n", spec.title))
    }) {
        report.push_str(&rows);
        peaks.push_str(&peak_row);
    }
    report.push_str(&peaks);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opposite_channels_preserve_energy_and_dc() {
        let mut levels = Levels::default();
        levels.add(&[1.0, -1.0, 0.0, 0.0]);
        assert!((levels.db() + 3.0103).abs() < 0.0001);
        assert_eq!(levels.sum, [1.0, -1.0]);
        assert_eq!((levels.full, levels.clipped), (2, 0));
    }

    #[test]
    fn strict_thresholds_across_blocks() {
        let mut levels = Levels::default();
        levels.add(&[0.0; 998]);
        assert_eq!(levels.db(), f64::NEG_INFINITY);
        levels.add(&[-1.1, 0.99]);
        assert_eq!((levels.near, levels.clipped), (1, 1));
        assert!(!levels.hot());
        levels.add(&[-0.991, 0.0]);
        assert!(levels.hot());
    }
}
