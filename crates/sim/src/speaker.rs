//! What the music loses on small speakers, and what the mixer's speaker stage
//! gives back. The Quest 3's own response is not published, so the speaker is
//! a 24 dB/oct high-pass at three guesses.

use super::mix::{Biquad, KWeight};
use super::{per_song, Mixer, SfxQueue, Song, RATE};
use pulsefire_audio::mixer::FrameEvent;
use pulsefire_audio::song::Section;
use pulsefire_audio::synth::{Instr, Patch};
use pulsefire_core::tempo::PPQ;
use std::fmt::Write;
use std::sync::Arc;

/// Speaker corner frequencies; 0 = full range (headphones).
const CORNERS: [f64; 4] = [0.0, 120.0, 200.0, 300.0];
/// Bars of the first drop that are measured.
const BARS: u32 = 8;

fn low_end(p: Patch) -> Option<usize> {
    match p {
        Patch::Instr(Instr::Kick | Instr::SubDrop) => Some(0),
        Patch::Instr(Instr::Bass | Instr::Reese) => Some(1),
        _ => None,
    }
}

/// K-weighted level in dB of `pcm` through each speaker.
fn levels(pcm: &[f32]) -> [f64; 4] {
    CORNERS.map(|hz| {
        let mut sum = 0.0;
        for c in 0..2 {
            let mut hp = [Biquad::highpass(hz.max(1.0)); 2];
            let mut k = KWeight::new();
            for x in pcm.iter().skip(c).step_by(2) {
                let mut y = f64::from(*x);
                if hz > 0.0 {
                    y = hp[0].run(y);
                    y = hp[1].run(y);
                }
                sum += k.run(y).powi(2);
            }
        }
        10.0 * (sum / (pcm.len() / 2) as f64).max(1e-12).log10()
    })
}

fn render(events: Vec<FrameEvent>, from: i64, frames: usize, setup: &dyn Fn(&mut Mixer), stage: bool) -> Vec<f32> {
    let mut m = Mixer::new(RATE, Arc::new(SfxQueue::new()));
    m.controls().set_speaker(stage);
    setup(&mut m);
    m.load(Arc::from(events), from);
    m.set_playing(true);
    let mut pcm = vec![0.0f32; 2 * frames];
    for b in pcm.chunks_mut(2 * 192) {
        m.render(b);
    }
    pcm
}

pub fn append(report: &mut String) {
    let rows = per_song(|spec| {
        let mut bar = 0;
        for &(section, bars) in spec.sections {
            if section == Section::Drop {
                break;
            }
            bar += bars;
        }
        let song = Song::generate(spec);
        let at = |bar: u32| song.tempo.tick_to_frame(u64::from(bar) * 4 * PPQ as u64, RATE);
        let (from, to) = (at(bar), at((bar + BARS).min(song.bars)));
        let all = song.compile(RATE);
        let setup = |m: &mut Mixer| {
            m.set_delay(song.delay_secs());
            m.set_trim(spec.music_trim());
        };
        // Stems: kick, bass, everything else, whole mix.
        let stems = [false, true].map(|stage| {
            [0, 1, 2, 3].map(|s| {
                let ev = all.iter().copied().filter(|e| s == 3 || low_end(e.patch).unwrap_or(2) == s).collect();
                let pcm = render(ev, from, (to - from) as usize, &setup, stage);
                let peak = pcm.iter().fold(0f32, |a, x| a.max(x.abs()));
                (levels(&pcm), peak)
            })
        });
        // Render cost of the whole mix, stage off and on.
        let cost = [false, true].map(|stage| {
            let t = std::time::Instant::now();
            render(all.to_vec(), from, (to - from) as usize, &setup, stage);
            t.elapsed().as_secs_f64() * f64::from(RATE) / (to - from) as f64
        });
        (spec.title, stems, cost)
    });
    report.push_str("\n## Built-in speaker stage (off by default)\n\nThe first 8 bars of the first drop. Kick and bass: K-weighted level against the rest of the music, in dB, on headphones and through a small speaker modelled as a 24 dB/oct high-pass at 120, 200 and 300 Hz (the Quest 3's response is not published). Each cell is stage off > on. `mix` is the change in level of the whole mix with the stage on, at 200 Hz; `peak` the sample peak.\n\n");
    let heads = ["phones", "120", "200", "300"];
    let cols = |n: &str| heads.map(|h| format!("{n} {h}")).join(" | ");
    let _ = writeln!(report, "| Song | {} | {} | mix | peak |\n|---|---|---|---|---|---|---|---|---|---|---|", cols("kick"), cols("bass"));
    for (title, [off, on], _) in &rows {
        let cell = |s: usize| {
            (0..4).map(|k| format!("{:+.1} > {:+.1}", off[s].0[k] - off[2].0[k], on[s].0[k] - on[2].0[k])).collect::<Vec<_>>().join(" | ")
        };
        let _ = writeln!(report, "| {title} | {} | {} | {:+.1} | {:.2} > {:.2} |", cell(0), cell(1), on[3].0[2] - off[3].0[2], off[3].1, on[3].1);
    }
    let mean = |i: usize| 100.0 * rows.iter().map(|r| r.2[i]).sum::<f64>() / rows.len() as f64;
    let _ = writeln!(report, "\nMixer time, share of real time on this machine: {:.2}% off, {:.2}% on.", mean(0), mean(1));
}
