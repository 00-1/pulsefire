//! The Feel Lab's knobs (`core::knobs`) are for the eye, ear and hand only:
//! whatever they are set to, the same play is judged the same. Alone in its
//! process, because knobs are shared by everything in one.
//! `cargo test --release --features desktop --test knobs`

use pulsefire::harness::{BotStyle, Driver};
use pulsefire_core::chart::Difficulty;
use pulsefire_core::knobs::{self, Knob};
use pulsefire_game::profile::Record;
use pulsefire_game::{Act, Profile, Screen};

/// Song 1 to 4 in the setlist, one per difficulty: holds, twins, armour,
/// mines, obstacles and a boss are all among them.
const CHARTS: [(usize, Difficulty); 4] = [(0, Difficulty::Easy), (1, Difficulty::Normal), (2, Difficulty::Hard), (3, Difficulty::Hard)];

fn open_profile() -> Profile {
    let mut p = Profile { tutorial_done: true, calibrated: true, ..Profile::default() };
    p.records.extend((0..4).map(|i| {
        let record = Record { difficulty: Difficulty::Normal, chart_hash: 0, score: 0, acc_bp: 0, grade: pulsefire_core::Grade::F, full_combo: false, no_fail: false, plays: 1, stars: 250, assist: false };
        (format!("zz-knobs-{i}"), record)
    }));
    p
}

/// Everything judged in one chart, in order, and the score it made.
fn judged(style: BotStyle, (nth, diff): (usize, Difficulty)) -> Vec<String> {
    let mut d = Driver::new(open_profile());
    d.idle(5);
    d.press(Act::Play);
    let (song, id, secs) = d.app.fe.songs.iter().enumerate().filter(|(_, s)| !s.tutorial).map(|(i, s)| (i, s.id, s.secs as usize)).nth(nth).unwrap();
    d.style = style.for_song(id);
    for _ in 0..32 {
        if d.app.fe.selected_song() != song {
            d.press(Act::NextSong);
        }
    }
    assert_eq!(d.app.fe.selected_song(), song);
    d.press(Act::Diff(diff));
    d.press(Act::Start);
    d.bot_step();
    let mut out = Vec::new();
    d.bot_until(90 * (secs + 60), |d| {
        if let Some((play, ..)) = d.app.running() {
            out.extend(play.outcomes().iter().map(|o| format!("{o:?}")));
        }
        d.screen() == Screen::Results
    });
    let (r, _) = d.app.fe.result().expect("results");
    assert_eq!(r.difficulty, diff, "{id}");
    assert!(out.len() > 50, "{id}: {} outcomes", out.len());
    out.push(format!("{id} {} {:?} {} {}", r.score, r.counts, r.max_combo, r.acc_bp));
    out
}

#[test]
fn knobs_never_change_judgement() {
    let perfect: BotStyle = BotStyle::default();
    let plays = || -> Vec<Vec<String>> {
        // The charts side by side, the settings one after another.
        std::thread::scope(|s| {
            let runs: Vec<_> = [perfect, BotStyle::human(7)].into_iter().flat_map(|b| CHARTS.map(|c| s.spawn(move || judged(b, c)))).collect();
            runs.into_iter().map(|r| r.join().unwrap()).collect()
        })
    };
    let before = plays();
    for (at, end) in [("lowest", (|k| k.spec().lo) as fn(Knob) -> f32), ("highest", |k| k.spec().hi)] {
        for &k in Knob::ALL {
            knobs::set(k, end(k));
            assert_eq!(knobs::get(k), end(k));
        }
        for (was, now) in before.iter().zip(plays()) {
            let differs = was.iter().zip(&now).position(|(a, b)| a != b);
            assert!(*was == now, "every knob at its {at}: outcome {differs:?} of {} differs", was.last().unwrap());
        }
    }
}
