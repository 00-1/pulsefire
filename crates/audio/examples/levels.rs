//! `cargo run --release -p pulsefire-audio --example levels [song]`: how loud
//! each section of the songs is, and each bar of the builds, in seconds.
//! RMS after a first-order cut at 150 Hz, so that one deep kick does not
//! speak for the whole mix. `lift`: how much louder the first beat after a
//! build is than the build's last bar, with all of its bass. The sim's `balance` report has the real LUFS.
use pulsefire_audio::mixer::Mixer;
use pulsefire_audio::song::{Section, Song, SongSpec, CATALOGUE};
use pulsefire_audio::SfxQueue;
use std::fmt::Write as _;
use std::sync::Arc;

const RATE: u32 = 48_000;

/// Energy of every bar of the song: without the deep bass, with it, and with
/// it in the first beat alone.
fn bars(spec: SongSpec) -> (Song, Vec<[f64; 3]>) {
    let song = Song::generate(spec);
    let mut m = Mixer::new(RATE, Arc::new(SfxQueue::new()));
    m.load(Arc::from(song.compile(RATE)), 0);
    m.set_delay(song.delay_secs());
    m.set_trim(spec.music_trim());
    m.set_playing(true);
    let (mut out, mut frame, mut low) = (Vec::new(), 0usize, [0.0f64; 2]);
    let k = 1.0 - (-std::f64::consts::TAU * 150.0 / f64::from(RATE)).exp();
    for bar in 1..=u64::from(song.bars) {
        let end = song.tempo.tick_to_frame(bar * 1920, RATE) as usize;
        let beat = song.tempo.tick_to_frame((bar - 1) * 1920 + 480, RATE) as usize;
        let (mut sum, mut full, mut first, from) = (0.0, 0.0, 0.0, frame);
        while frame < end {
            let mut buf = [0.0f32; 960];
            let n = (end - frame).min(480);
            m.render(&mut buf[..2 * n]);
            let early = frame < beat;
            for fr in buf[..2 * n].chunks_exact(2) {
                for (x, l) in fr.iter().zip(&mut low) {
                    *l += (f64::from(*x) - *l) * k;
                    let e = f64::from(*x).powi(2);
                    full += e;
                    first += if early { e } else { 0.0 };
                    sum += (f64::from(*x) - *l).powi(2);
                }
            }
            frame += n;
        }
        out.push([sum / (2 * (end - from)) as f64, full / (2 * (end - from)) as f64, first / (2 * (beat - from)) as f64]);
    }
    (song, out)
}

fn main() {
    let only = std::env::args().nth(1);
    let specs: Vec<SongSpec> = CATALOGUE.into_iter().filter(|s| only.as_deref().map_or(true, |id| id == s.id)).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let lines = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(&spec) = specs.get(i) else { return };
                let (song, db) = bars(spec);
                let dec = |e: f64| 10.0 * e.log10();
                let (mut line, mut at) = (format!("{:15}", spec.id), 0);
                for run in song.bar_sections.chunk_by(|a, b| a == b) {
                    let part = &db[at..at + run.len()];
                    at += run.len();
                    let _ = write!(line, " {:?} {:.1}", run[0], dec(part.iter().map(|e| e[0]).sum::<f64>() / part.len() as f64));
                    if run[0] == Section::Build {
                        let each: Vec<String> = part.iter().map(|e| format!("{:.1}", dec(e[0]))).collect();
                        let _ = write!(line, " [{}]", each.join(" "));
                        if let (Some(last), Some(next)) = (part.last(), db.get(at)) {
                            let _ = write!(line, " lift {:+.1}", dec(next[2] / last[1]));
                        }
                    }
                }
                lines.lock().unwrap().push((i, line));
            });
        }
    });
    let mut lines = lines.into_inner().unwrap();
    lines.sort();
    lines.iter().for_each(|l| println!("{}", l.1));
}
