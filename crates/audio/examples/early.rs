//! `cargo run --release -p pulsefire-audio --example early`: the rows of
//! `EARLY_SHARE` (`audio/src/song.rs`), and how much harder each last drop is.
use pulsefire_audio::flow::strain;
use pulsefire_audio::song::{Section, Song, CATALOGUE};
use pulsefire_core::{chart::Difficulty, rating};

fn main() {
    for spec in CATALOGUE.iter().filter(|s| !s.tutorial) {
        let song = Song::generate(*spec);
        let (mut row, mut over, mut tried) = (Vec::new(), Vec::new(), Vec::new());
        for d in Difficulty::ALL {
            let lift = |early: usize| {
                let r = rating::rate(&song.chart_with(d, early));
                strain(&song, &r, Section::Drop, true).unwrap_or(0.0) / strain(&song, &r, Section::Drop, false).unwrap_or(1.0)
            };
            let all: Vec<(usize, f64)> = (0..9).map(|k| 100 - 5 * k).map(|e| (e, lift(e))).collect();
            let &(early, l) = all.iter().find(|a| a.1 >= 1.05).unwrap_or_else(|| all.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap());
            row.push(early);
            over.push(format!("{l:.2}"));
            tried.push(all.iter().map(|a| format!("{:.2}", a.1)).collect::<Vec<_>>().join(" "));
        }
        println!("    (\"{}\", {row:?}), // {}", spec.id, over.join(" "));
        if std::env::args().nth(1).is_some() {
            tried.iter().for_each(|t| println!("        {t}"));
        }
    }
}
