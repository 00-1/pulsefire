//! `pulsefire-sim [out_dir]` — exports charts, bot playthrough tables, a WAV
//! render and mixer timing for CI artifacts.

use pulsefire_audio::mixer::Mixer;
use pulsefire_audio::song::{Song, SongSpec, CATALOGUE};
use pulsefire_audio::wav::write_wav;
use pulsefire_audio::SfxQueue;
use pulsefire_core::chart::Difficulty;
use pulsefire_sim::{play, Bot};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

mod ambience;
mod audible;
mod clears;
mod fingerprint;
mod mix;
mod speaker;
mod qa;
mod width;

const RATE: u32 = 48_000;

/// Songs rendered whole to the artifact.
const FULL_WAVS: [&str; 5] = ["moth-parade", "salt-radio", "second-wind", "night-courier", "tin-carousel"];

/// The one song a quick report was asked for (`layers first-light`).
fn only_song() -> Option<String> {
    std::env::args().nth(2)
}

/// `f` for every song, in setlist order, on up to four threads.
fn per_song<T: Send>(f: impl Fn(SongSpec) -> T + Sync) -> Vec<T> {
    if let Some(id) = only_song() {
        let spec = CATALOGUE.iter().find(|s| s.id == id).expect("a song id from the catalogue");
        return vec![f(*spec)];
    }
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let next = AtomicUsize::new(0);
    let mut out: Vec<(usize, T)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(spec) = CATALOGUE.get(i) else { return done };
                        done.push((i, f(*spec)));
                    }
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().expect("song worker")).collect()
    });
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, t)| t).collect()
}

/// One at a time, so the songs do not slow each other down.
fn mixer_cost() -> String {
    let mut out = String::from("\nShare of a 4 ms block over 20 s of the last drop, mean / 99th percentile:\n\n");
    for spec in [CATALOGUE[2], CATALOGUE[7], CATALOGUE[10]] {
        let [plain, full] = mix::layers_cost(spec);
        let _ = writeln!(out, "- {}: plain {:.1}% / {:.1}%, x8 layers {:.1}% / {:.1}%", spec.title, plain[0], plain[1], full[0], full[1]);
    }
    out
}

fn main() {
    // Only what must come out the same on every device, for comparing two.
    if std::env::args().nth(1).as_deref() == Some("fingerprint") {
        print!("{}", fingerprint::lines());
        return;
    }
    // Only who can finish which songs, for setting the health table.
    if std::env::args().nth(1).as_deref() == Some("clears") {
        let mut report = String::new();
        clears::append(&mut report);
        println!("{report}");
        return;
    }
    // Only the speaker report, for tuning that stage.
    if std::env::args().nth(1).as_deref() == Some("speaker") {
        let mut report = String::new();
        speaker::append(&mut report);
        println!("{report}");
        return;
    }
    // Only the multiplier's layers, for balancing them.
    if std::env::args().nth(1).as_deref() == Some("layers") {
        let mut report = String::new();
        let failures = mix::append_layers(&mut report);
        let cost = if only_song().is_none() { mixer_cost() } else { String::new() };
        println!("{report}\n{cost}\n{}", failures.join("\n"));
        return;
    }
    // Only how well the cues are heard at x8.
    if std::env::args().nth(1).as_deref() == Some("audible") {
        let mut report = String::new();
        let failures = audible::append(&mut report);
        println!("{report}\n{}", failures.join("\n"));
        return;
    }
    // Only the stereo picture, for placing instruments.
    if std::env::args().nth(1).as_deref() == Some("width") {
        let mut report = String::new();
        let failures = width::append(&mut report);
        println!("{report}\n{}", failures.join("\n"));
        return;
    }
    // Only loudness and balance, for setting the trims.
    if std::env::args().nth(1).as_deref() == Some("balance") {
        let mut report = String::new();
        let failures = mix::append(&mut report);
        println!("{report}\n{}", failures.join("\n"));
        return;
    }
    let out = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "target/sim-out".into()));
    std::fs::create_dir_all(out.join("charts")).expect("create out dir");
    let mut report = String::new();
    let _ = writeln!(report, "# Pulsefire simulation report\n");
    let _ = writeln!(report, "| song | bpm | length | difficulty | notes | perfect bot | good bot | novice bot |");
    let _ = writeln!(report, "|---|---|---|---|---|---|---|---|");
    let mut flow = String::from(pulsefire_audio::flow::HEADER);
    let mut sections = String::from(pulsefire_audio::flow::SECTION_HEADER);
    let mut ratings = String::from(pulsefire_audio::flow::RATING_HEADER);
    let mut dance = String::from(pulsefire_audio::flow::DANCE_HEADER);
    for (rows, flows, by_section, rated, danced) in per_song(|spec| {
        let (mut report, mut flow, mut sections, mut ratings) = (String::new(), String::new(), String::new(), String::new());
        let mut dance = String::new();
        let mut below = None;
        let song = Song::generate(spec);
        for d in Difficulty::ALL {
            // The chart the game plays: an authored override when one fits.
            let picked = pulsefire_game::authored::chart(&song, d);
            assert!(picked.rejected.is_none(), "{} {}: authored chart refused: {:?}", spec.id, d.name(), picked.rejected);
            let chart = picked.chart;
            let mark = if picked.authored { " (authored)" } else { "" };
            std::fs::write(out.join("charts").join(format!("{}-{}.pfc", spec.id, d.name())), chart.to_text()).expect("write chart");
            flow.push_str(&pulsefire_audio::flow::row(&song, &chart));
            sections.push_str(&pulsefire_audio::flow::section_row(&song, &chart));
            dance.push_str(&pulsefire_audio::flow::dance_row(&chart));
            let rating = pulsefire_core::rating::rate(&chart);
            ratings.push_str(&pulsefire_audio::flow::rating_row(&song, &chart, &rating, below));
            below = Some(rating.total);
            let res: Vec<String> = [Bot::PERFECT, Bot::GOOD, Bot::NOVICE]
                .iter()
                .map(|&b| {
                    let p = play(&chart, b, RATE, 90, 6);
                    format!("{} {:.1}% x{}", p.score.grade().label(), p.score.accuracy() * 100.0, p.score.max_combo)
                })
                .collect();
            let _ = writeln!(
                report,
                "| {} | {} | {:.0}s | {}{mark} | {} | {} |",
                spec.title,
                spec.bpm_milli / 1000,
                song.duration_secs(),
                d.name(),
                chart.notes.len(),
                res.join(" | ")
            );
        }
        (report, flow, sections, ratings, dance)
    }) {
        report.push_str(&rows);
        flow.push_str(&flows);
        sections.push_str(&by_section);
        ratings.push_str(&rated);
        dance.push_str(&danced);
    }

    report.push_str(&flow);
    report.push_str(&sections);
    report.push_str(&ratings);
    report.push_str(&dance);

    // Offline render of the first 40 s of three songs, with mixer timing.
    let _ = writeln!(report, "\n## Mixer render timing (block = 192 frames = 4 ms at 48 kHz)\n");
    for spec in [CATALOGUE[1], CATALOGUE[2], CATALOGUE[7]] {
        let song = Song::generate(spec);
        let mut m = Mixer::new(RATE, Arc::new(SfxQueue::new()));
        m.load(Arc::from(song.compile(RATE)), 0);
        m.set_delay(song.delay_secs());
        m.set_trim(spec.music_trim());
        m.set_playing(true);
        let frames = RATE as usize * 40;
        let mut pcm = vec![0.0f32; frames * 2];
        let mut worst = 0f64;
        let start = Instant::now();
        for block in pcm.chunks_mut(192 * 2) {
            let t = Instant::now();
            m.render(block);
            worst = worst.max(t.elapsed().as_secs_f64());
        }
        let total = start.elapsed().as_secs_f64();
        let peak = pcm.iter().fold(0f32, |a, s| a.max(s.abs()));
        let rms = (pcm.iter().map(|s| f64::from(*s) * f64::from(*s)).sum::<f64>() / pcm.len() as f64).sqrt();
        let _ = writeln!(
            report,
            "- {}: {:.1}x real time, worst block {:.3} ms of 4 ms budget, peak {:.2}, RMS {:.3}, steals {}",
            spec.title,
            40.0 / total,
            worst * 1000.0,
            peak,
            rms,
            m.stats.music_steals
        );
        let f = std::fs::File::create(out.join(format!("{}.wav", spec.id))).expect("wav");
        write_wav(std::io::BufWriter::new(f), RATE, 2, &pcm).expect("write wav");
    }
    report.push_str(&mixer_cost());
    // The newest songs in full, for a listening pass without unlocking them.
    per_song(|spec| {
        if !FULL_WAVS.contains(&spec.id) {
            return;
        }
        let song = Song::generate(spec);
        let mut m = Mixer::new(RATE, Arc::new(SfxQueue::new()));
        m.load(Arc::from(song.compile(RATE)), 0);
        m.set_delay(song.delay_secs());
        m.set_trim(spec.music_trim());
        m.set_playing(true);
        let mut pcm = vec![0.0f32; song.tempo.tick_to_frame(song.end_tick(), RATE) as usize * 2];
        for block in pcm.chunks_mut(192 * 2) {
            m.render(block);
        }
        let f = std::fs::File::create(out.join(format!("{}.wav", spec.id))).expect("wav");
        write_wav(std::io::BufWriter::new(f), RATE, 2, &pcm).expect("write wav");
    });
    // The multiplier's layers coming in and going, for the same pass.
    std::fs::create_dir_all(out.join("layers")).expect("create layers dir");
    per_song(|spec| {
        let f = std::fs::File::create(out.join("layers").join(format!("{}.wav", spec.id))).expect("wav");
        write_wav(std::io::BufWriter::new(f), RATE, 2, &mix::layers_demo(spec)).expect("write wav");
    });
    qa::append(&mut report);
    let mut level_failures = mix::append(&mut report);
    level_failures.extend(mix::append_layers(&mut report));
    level_failures.extend(audible::append(&mut report));
    level_failures.extend(width::append(&mut report));
    speaker::append(&mut report);
    ambience::append(&mut report, &out);
    std::fs::write(out.join("report.md"), &report).expect("report");
    println!("{report}");
    if !level_failures.is_empty() {
        for f in &level_failures {
            eprintln!("music level off target: {f}");
        }
        std::process::exit(1);
    }
}
