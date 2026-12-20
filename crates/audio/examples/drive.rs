//! `cargo run --release -p pulsefire-audio --example drive [song]`: what a
//! drop adds to a verse, and the multiplier's layers to a drop. Levels are
//! RMS in dB under 100 Hz (sub) and from 300 Hz to 3 kHz (mid), over the
//! first eight bars of each; onsets are different moments a second.
use pulsefire_audio::heat;
use pulsefire_audio::mixer::Mixer;
use pulsefire_audio::song::{Section, Song, SongSpec, CATALOGUE};
use pulsefire_audio::SfxQueue;
use std::sync::Arc;

const RATE: u32 = 48_000;

/// [sub, mid] of bars `from..to` at `heat`.
fn bands(song: &Song, (from, to): (u64, u64), heat: u8) -> [f64; 2] {
    let mut m = Mixer::new(RATE, Arc::new(SfxQueue::new()));
    let at = |b: u64| song.tempo.tick_to_frame(b * 1920, RATE);
    m.load(Arc::from(heat::schedule(song, RATE)), at(from));
    m.set_delay(song.delay_secs());
    m.set_trim(song.spec.music_trim());
    m.controls().set_heat(heat);
    m.set_playing(true);
    let mut pcm = vec![0.0f32; 2 * (at(to) - at(from)) as usize];
    pcm.chunks_mut(960).for_each(|b| m.render(b));
    // Two poles each, so that a band is mostly its own.
    let k = |hz: f64| 1.0 - (-std::f64::consts::TAU * hz / f64::from(RATE)).exp();
    let (mut s, mut lo, mut hi) = ([0.0; 2], [0.0; 2], [0.0; 2]);
    let mut sum = [0.0f64; 2];
    for f in pcm.chunks_exact(2) {
        let x = f64::from(f[0] + f[1]) / 2.0;
        let mut step = |v: &mut [f64; 2], hz: f64| {
            v[0] += k(hz) * (x - v[0]);
            v[1] += k(hz) * (v[0] - v[1]);
            v[1]
        };
        let (sub, low, high) = (step(&mut s, 100.0), step(&mut lo, 300.0), step(&mut hi, 3000.0));
        sum[0] += sub * sub;
        sum[1] += (high - low) * (high - low);
    }
    sum.map(|v| 10.0 * (2.0 * v / pcm.len() as f64).log10())
}

fn row(spec: SongSpec) -> String {
    let song = Song::generate(spec);
    let first = |s: Section| song.bar_sections.iter().position(|&x| x == s).map(|b| b as u64);
    let onsets = |(a, b): (u64, u64)| {
        let secs = |t: u64| song.tempo.tick_to_seconds(t * 1920);
        let mut f: Vec<i64> = song.compile(RATE).iter().map(|e| e.frame).filter(|f| (secs(a)..secs(b)).contains(&(*f as f64 / f64::from(RATE)))).collect();
        f.dedup();
        f.len() as f64 / (secs(b) - secs(a))
    };
    let drop = first(Section::Drop).unwrap();
    let build = song.bar_sections[..drop as usize].iter().rposition(|&s| s == Section::Build).map_or(0, |b| b as u64 + 1);
    let d = (drop, drop + 8);
    let cold = bands(&song, d, 0);
    let hot = bands(&song, d, 3);
    let verse = first(Section::Verse).map_or([f64::NAN; 2], |v| bands(&song, (v, v + 8), 0));
    format!(
        "{:16} sub over verse {:+5.1}  mid {:+5.1} | x8 mid {:+4.1} | onsets/s build {:4.1} drop {:4.1}",
        spec.id, cold[0] - verse[0], cold[1] - verse[1], hot[1] - cold[1], onsets((build.saturating_sub(4), build)), onsets(d)
    )
}

fn main() {
    let only = std::env::args().nth(1);
    let songs: Vec<SongSpec> = CATALOGUE.into_iter().filter(|s| only.as_ref().map_or(true, |o| s.id == o)).collect();
    std::thread::scope(|s| {
        let parts: Vec<_> = songs.chunks(4).map(|c| s.spawn(move || c.iter().map(|&x| row(x)).collect::<Vec<_>>())).collect();
        parts.into_iter().for_each(|p| p.join().unwrap().iter().for_each(|r| println!("{r}")));
    });
}
