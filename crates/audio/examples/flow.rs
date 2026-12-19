//! `cargo run --release -p pulsefire-audio --example flow`: how every chart
//! moves and where its targets are, in a second (no bots, no sound).
use pulsefire_audio::flow;
use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::{chart::Difficulty, rating};

fn main() {
    let (mut table, mut sections) = (String::from(flow::HEADER), String::from(flow::SECTION_HEADER));
    let mut ratings = String::from(flow::RATING_HEADER);
    for spec in CATALOGUE {
        let song = Song::generate(spec);
        let mut below = None;
        for d in Difficulty::ALL {
            let chart = song.chart(d);
            table.push_str(&flow::row(&song, &chart));
            sections.push_str(&flow::section_row(&song, &chart));
            let r = rating::rate(&chart);
            ratings.push_str(&flow::rating_row(&song, &chart, &r, below));
            below = Some(r.total);
        }
    }
    println!("{table}{sections}{ratings}");
}
