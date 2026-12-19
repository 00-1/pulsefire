//! The soundscapes (`pulsefire_audio::ambience`) as WAVs and levels.

use super::RATE;
use pulsefire_audio::ambience::{Ambience, BEDS};
use pulsefire_audio::song::CATALOGUE;
use pulsefire_audio::wav::write_wav;
use std::fmt::Write;
use std::path::Path;

const SECS: usize = 10;

const CENTRES: [f64; 8] = [63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0];

/// Level in dB of `x` (one channel) in the octaves around `CENTRES`.
fn octaves(x: &[f32]) -> [f64; 8] {
    CENTRES.map(|hz| {
        // Two-pole band-pass, one octave wide, unity at the centre.
        let w = std::f64::consts::TAU * hz / f64::from(RATE);
        let alpha = w.sin() / (2.0 * std::f64::consts::SQRT_2);
        let (a1, a2, b) = (-2.0 * w.cos() / (1.0 + alpha), (1.0 - alpha) / (1.0 + alpha), alpha / (1.0 + alpha));
        let (mut x1, mut x2, mut y1, mut y2, mut sum) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for &x in x {
            let x = f64::from(x);
            let y = b * (x - x2) - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, x, y1, y);
            sum += y * y;
        }
        10.0 * (sum / x.len() as f64).max(1e-12).log10()
    })
}

pub fn append(report: &mut String, out: &Path) {
    let dir = out.join("soundscapes");
    std::fs::create_dir_all(&dir).expect("soundscapes dir");
    let heads = CENTRES.map(|c| format!("{c:.0}")).join(" | ");
    let _ = writeln!(report, "\n## Soundscapes at full level (menus use 80%)\n\nLevels in dB, octave bands in Hz.\n\n| Song | RMS | peak | {heads} | % of real time |\n|{}", "---|".repeat(12));
    // Beds go by `catalogue::theme`: the setlist's order.
    for (bed, spec) in CATALOGUE.iter().enumerate().take(BEDS) {
        let mut a = Ambience::new(RATE);
        let mut pcm = vec![0.0f32; RATE as usize * 2 * SECS];
        let t = std::time::Instant::now();
        for b in pcm.chunks_mut(2 * 192) {
            a.render_add(b, bed, 1.0);
        }
        let cost = 100.0 * t.elapsed().as_secs_f64() / SECS as f64;
        // Past the fade in.
        let left: Vec<f32> = pcm[2 * RATE as usize..].iter().step_by(2).copied().collect();
        let rms = (left.iter().map(|x| f64::from(x * x)).sum::<f64>() / left.len() as f64).max(1e-12);
        let peak = left.iter().fold(0f32, |a, x| a.max(x.abs()));
        let bands = octaves(&left).map(|d| format!("{d:.0}")).join(" | ");
        let _ = writeln!(report, "| {} | {:.1} | {peak:.2} | {bands} | {cost:.2} |", spec.title, 10.0 * rms.log10());
        let f = std::fs::File::create(dir.join(format!("{}.wav", spec.id))).expect("wav");
        write_wav(std::io::BufWriter::new(f), RATE, 2, &pcm).expect("write wav");
    }
}
