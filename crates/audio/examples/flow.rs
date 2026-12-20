//! `cargo run --release -p pulsefire-audio --example flow`: how every chart
//! moves and where its targets are, in a second (no bots, no sound).
use pulsefire_audio::flow;
use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::{chart::Difficulty, rating};

fn main() {
    let (mut table, mut sections) = (String::from(flow::HEADER), String::from(flow::SECTION_HEADER));
    let mut ratings = String::from(flow::RATING_HEADER);
    let mut dance = String::from(flow::DANCE_HEADER);
    let mut tune = String::from(flow::SUNG_HEADER);
    let mut charts = vec![Vec::new(); Difficulty::ALL.len()];
    for spec in CATALOGUE {
        let song = Song::generate(spec);
        let mut below = None;
        for (i, d) in Difficulty::ALL.into_iter().enumerate() {
            let chart = song.chart(d);
            table.push_str(&flow::row(&song, &chart));
            sections.push_str(&flow::section_row(&song, &chart));
            dance.push_str(&flow::dance_row(&chart));
            tune.push_str(&flow::sung_row(&song, &chart));
            let r = rating::rate(&chart);
            ratings.push_str(&flow::rating_row(&song, &chart, &r, below));
            below = Some(r.total);
            if !spec.tutorial {
                charts[i].push(chart);
            }
        }
    }
    println!("{table}{sections}{ratings}{dance}{tune}");
    for (d, c) in Difficulty::ALL.iter().zip(&charts) {
        println!("{} charts use the same places: {:.3}", d.name(), flow::sameness(c));
    }
}
