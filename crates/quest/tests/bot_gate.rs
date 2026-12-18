//! Regression gate: a perfect two-handed bot plays every chart of every song
//! through the real Quest `App` (menus, song bank, transport, audio-clock
//! judging, holds, twins, bursts, mines) and must get a perfect run: every
//! note Perfect, no strays, full combo, 100.00 %.
//!
//! A judge, charter, hold/twin or app-timing change that makes a perfect
//! player lose points fails here. A second pass plays with a steady but
//! imperfect human bot and must still full-combo. Release build only (a full setlist on the
//! lock-step deck): `cargo test --release --features desktop --test bot_gate`.

use pulsefire::harness::{BotStyle, Driver};
use pulsefire_core::chart::Difficulty;
use pulsefire_core::score::Grade;
use pulsefire_game::profile::Record;
use pulsefire_game::{Act, Profile, Screen};

/// 90 Hz display frames per second.
const S: usize = 90;

/// A profile with every song open (a placeholder record carries the stars;
/// Expert still needs a Hard clear, which the gate plays first).
fn open_profile() -> Profile {
    let mut p = Profile { tutorial_done: true, calibrated: true, ..Profile::default() };
    for i in 0..4 {
        p.records.push((
            format!("zz-gate-{i}"),
            Record {
                difficulty: Difficulty::Normal,
                chart_hash: 0,
                score: 0,
                acc_bp: 0,
                grade: Grade::F,
                full_combo: false,
                no_fail: false,
                plays: 1,
                stars: 250,
            },
        ));
    }
    p
}

/// Whether a finished chart passes, given its result and the holds the bot
/// broke during it.
type Check = fn(&pulsefire_game::RunResult, usize) -> bool;

/// Play every chart of every song in order (Easy..Expert, so the Hard clear
/// opens Expert) with the given bot; returns the failures.
fn play_all(style: BotStyle, check: Check) -> Vec<String> {
    let mut d = Driver::new(open_profile());
    d.style = style;
    d.idle(5);
    assert_eq!(d.screen(), Screen::Title);
    d.press(Act::Play);
    assert_eq!(d.screen(), Screen::SongSelect);

    let songs: Vec<(usize, &'static str)> =
        d.app.fe.songs.iter().enumerate().filter(|(_, s)| !s.tutorial).map(|(i, s)| (i, s.id)).collect();
    assert!(songs.len() >= 7, "setlist: {songs:?}");

    let mut failures = Vec::new();
    let mut charts = 0;
    for &(idx, id) in &songs {
        let mut guard = 0;
        while d.app.fe.selected_song() != idx {
            d.press(Act::NextSong);
            guard += 1;
            assert!(guard < 32, "could not select {id}");
        }
        for diff in Difficulty::ALL {
            d.press(Act::Diff(diff));
            d.press(Act::Start);
            d.strays.clear();
            d.breaks.clear();
            let secs = d.app.fe.songs[idx].secs as usize;
            d.bot_step();
            let fastest = d.app.running().map(|(p, _, _)| fastest_hold(&p.judge));
            let frames = 1 + d.bot_until(S * (secs + 60), |d| d.screen() == Screen::Results);
            let line = match d.app.fe.result() {
                Some((r, _)) if d.screen() == Screen::Results => {
                    charts += 1;
                    let line = format!(
                        "{id} {diff:?}: {frames} frames, counts {:?} (P/G/G/M/mine/stray), max combo {}, fc {}, acc {}, timing {:?}, {}",
                        r.counts, r.max_combo, r.full_combo, r.acc_bp, r.timing_ms, fastest.unwrap_or_default()
                    );
                    if r.difficulty != diff || !check(r, d.breaks.len()) {
                        failures.push(format!("{line} (played {:?}); strays {:?}; breaks {:?}", r.difficulty, d.strays, d.breaks));
                    }
                    line
                }
                _ => {
                    let l = format!("{id} {diff:?}: no results after {frames} frames (screen {:?})", d.screen());
                    failures.push(l.clone());
                    l
                }
            };
            println!("{line}");
            if d.screen() == Screen::Results {
                d.press(Act::ToSongSelect);
            }
            assert_eq!(d.screen(), Screen::SongSelect, "back to song select after {id} {diff:?}");
        }
    }
    println!("{charts} charts played");
    failures
}

/// The fastest hold cursor on the strike shell (m/s) and how far behind it
/// a hand may trail, ms, before the ray leaves the tube.
fn fastest_hold(j: &pulsefire_core::judge::Judge) -> String {
    let rate = 48_000.0;
    let mut best = 0.0f32;
    for h in j.holds() {
        let n = 32;
        let secs = (h.end - h.start) as f32 / rate / n as f32;
        for k in 0..n {
            let a = j.hold_point(h, k as f32 / n as f32);
            let b = j.hold_point(h, (k + 1) as f32 / n as f32);
            best = best.max((b - a).len() / secs);
        }
    }
    if best == 0.0 {
        "no moving holds".into()
    } else {
        format!("fastest hold {best:.2} m/s (lag budget {:.0} ms)", j.tube_radius() / best * 1000.0)
    }
}

#[test]
fn perfect_bot_gets_a_perfect_run_on_every_chart() {
    let failures = play_all(BotStyle::default(), |r, _| {
        r.counts[0] > 0 && r.counts[1..].iter().all(|&c| c == 0) && r.full_combo && r.acc_bp == 10_000
    });
    assert!(failures.is_empty(), "imperfect runs:\n{}", failures.join("\n"));
}

/// A steady human (12 ms timing spread, 0.8 degree aim spread, 30 ms behind
/// moving hold cursors) full-combos every Easy and Normal chart (no misses,
/// mine hits, strays or broken holds, accuracy >= 95 %), and on Hard and
/// Expert never breaks a hold and keeps >= 90 %. Catches charts only a
/// perfect player can clear: holds too fast to track, twins or bursts too
/// tight. (Hard/Expert burst pips are 0.29/0.24 m at 7 m, so this aim spread
/// misses a few of them by design; the log shows how many.)
#[test]
fn steady_human_bot_full_combos_easy_and_normal_and_keeps_holds() {
    let failures = play_all(BotStyle::human(0x5eed), |r, breaks| {
        let clean = r.counts[3..].iter().all(|&c| c == 0) && r.full_combo && r.acc_bp >= 9_500;
        let ok = breaks == 0 && r.acc_bp >= 9_000;
        ok && (clean || matches!(r.difficulty, Difficulty::Hard | Difficulty::Expert))
    });
    assert!(failures.is_empty(), "charts a steady human cannot clear cleanly:\n{}", failures.join("\n"));
}
