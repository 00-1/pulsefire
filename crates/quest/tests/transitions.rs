//! Frame cost of changes the player meets in mid-flow: a start, a restart, a
//! section wrap, the next ENDLESS drop, results, another player. Each must
//! fit in a frame, or the picture hitches just as the player looks for the
//! first target. Steady play is `soak`'s.
//!
//! A figure is the worst `App::frame` call of the change, the best of `TRIES`
//! tries (a shared machine adds time, never removes it). A CI runner, not a
//! Quest: expect several times as much there.
//!
//! Release build only: `cargo test --release --features desktop --test transitions`.

use pulsefire::harness::Driver;
use pulsefire_core::chart::Difficulty;
use pulsefire_core::score::Grade;
use pulsefire_game::profile::Record;
use pulsefire_game::{Act, Profile, Screen};

const S: usize = 90;
const TRIES: usize = 5;
/// Worst frame allowed, ms, of the 11.1 ms a 90 Hz frame has. The highest is
/// the results: this host encodes the replay in the frame, the Quest's on a
/// worker.
const LIMIT_MS: f64 = 3.0;

/// Every song open.
fn profile() -> Profile {
    let mut p = Profile { tutorial_done: true, calibrated: true, ..Profile::default() };
    for s in pulsefire_game::catalogue::songs().iter().filter(|s| !s.tutorial) {
        for difficulty in Difficulty::ALL {
            let r = Record { difficulty, chart_hash: 0, score: 1, acc_bp: 9_600, grade: Grade::S, full_combo: false, no_fail: false, plays: 1, stars: 3, assist: false };
            p.insert(s.id, r);
        }
    }
    p
}

#[derive(Default)]
struct Costs(Vec<(&'static str, u64)>);

impl Costs {
    /// Presses `act` and watches the `after` frames that follow.
    fn press(&mut self, d: &mut Driver, name: &'static str, act: Act, after: usize) {
        d.press(act);
        self.watch(d, name, after);
    }

    /// Worst of the last frame and the next `after`.
    fn watch(&mut self, d: &mut Driver, name: &'static str, after: usize) {
        let mut worst = d.frame_ns;
        for _ in 0..after {
            d.idle(1);
            worst = worst.max(d.frame_ns);
        }
        self.0.push((name, worst));
    }
}

fn round() -> Vec<(&'static str, u64)> {
    let mut c = Costs::default();
    let mut d = Driver::new(profile());
    d.host.day = 0; // No weekly pick: TOUR opens on the first page.
    d.app.fe.set_players(0, std::array::from_fn(|_| profile()));
    d.idle(S);
    c.press(&mut d, "switch player: page", Act::Players, 5);
    c.press(&mut d, "switch player", Act::Player(1), 5);
    assert_eq!((d.screen(), d.app.fe.player()), (Screen::Title, 1));

    c.press(&mut d, "song select", Act::Play, 5);
    let hardest = d.app.fe.songs.iter().position(|s| s.id == "parallax-engine").expect("song");
    while d.app.fe.selected_song() != hardest {
        c.press(&mut d, "next song", Act::NextSong, 30);
    }
    d.press(Act::Diff(Difficulty::Expert));
    d.idle(5);
    c.press(&mut d, "start, Expert", Act::Start, 10);
    assert_eq!(d.screen(), Screen::Playing);
    d.bot_until(S * 15, |_| false);
    d.app.pause(&mut d.host);
    c.watch(&mut d, "pause", 5);
    c.press(&mut d, "restart", Act::Restart, 10);
    d.bot_until(S * 5, |_| false);
    d.app.pause(&mut d.host);
    c.press(&mut d, "resume", Act::Resume, 10);
    // To the results: the replay is encoded and the record kept.
    let mut worst = 0;
    while d.screen() == Screen::Playing {
        d.bot_step();
        worst = if d.screen() == Screen::Playing { worst } else { d.frame_ns };
    }
    c.watch(&mut d, "results", 5);
    c.0.push(("results: first frame", worst));
    c.press(&mut d, "back to song select", Act::ToSongSelect, 5);
    c.press(&mut d, "watch best", Act::WatchBest, 10);
    d.app.pause(&mut d.host);
    d.idle(5);

    d.press(Act::Section);
    c.press(&mut d, "start of a section", Act::Start, 5);
    let origin = |d: &Driver| d.app.running().expect("section").2;
    let (mut before, mut wrapped) = (origin(&d), false);
    for _ in 0..S * 90 {
        d.bot_step();
        let now = origin(&d);
        if now < before {
            c.watch(&mut d, "section wrap", 3);
            wrapped = true;
            break;
        }
        before = now;
    }
    assert!(wrapped, "the section never wrapped");
    d.app.pause(&mut d.host);
    d.press(Act::QuitSong);
    d.press(Act::Back);

    d.press(Act::Tour);
    d.press(Act::PrevTour);
    d.press(Act::Diff(Difficulty::Hard));
    c.press(&mut d, "start of ENDLESS", Act::StartTour, 5);
    let n = d.app.fe.endless_run().expect("endless run").cleared;
    d.bot_until(S * 90, |d| d.app.fe.endless_run().expect("run").cleared > n);
    c.watch(&mut d, "next ENDLESS drop", 10);
    c.0
}

#[test]
fn no_change_of_scene_costs_a_frame() {
    let mut best: Vec<(&str, u64)> = Vec::new();
    for _ in 0..TRIES {
        let mut seen: Vec<(&str, u64)> = Vec::new();
        for (name, ns) in round() {
            match seen.iter_mut().find(|b| b.0 == name) {
                Some(b) => b.1 = b.1.max(ns),
                None => seen.push((name, ns)),
            }
        }
        for (name, ns) in seen {
            match best.iter_mut().find(|b| b.0 == name) {
                Some(b) => b.1 = b.1.min(ns),
                None => best.push((name, ns)),
            }
        }
    }
    best.sort_by_key(|b| std::cmp::Reverse(b.1));
    for (name, ns) in &best {
        println!("{name:<24} {:>7.3} ms", *ns as f64 / 1e6);
    }
    let slow: Vec<_> = best.iter().filter(|b| b.1 as f64 / 1e6 > LIMIT_MS).collect();
    assert!(slow.is_empty(), "over {LIMIT_MS} ms: {slow:?}");
}
