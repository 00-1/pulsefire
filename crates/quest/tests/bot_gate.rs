//! Regression gate: a perfect two-handed bot plays every chart of every song
//! through the real Quest `App` (menus, song bank, transport, audio-clock
//! judging, holds, twins, bursts, mines) and must get a perfect run: every
//! note Perfect, no strays, full combo, 100.00 %.
//!
//! A judge, charter, hold/twin or app-timing change that makes a perfect
//! player lose points fails here. Release build only (a full setlist on the
//! lock-step deck): `cargo test --release --features desktop --test bot_gate`.

use pulsefire::harness::Driver;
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

#[test]
fn perfect_bot_gets_a_perfect_run_on_every_chart() {
    let mut d = Driver::new(open_profile());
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
            let frames = d.bot_until(S * (secs + 60), |d| d.screen() == Screen::Results);
            let line = match d.app.fe.result() {
                Some((r, _)) if d.screen() == Screen::Results => {
                    charts += 1;
                    let line = format!(
                        "{id} {diff:?}: {frames} frames, counts {:?} (P/G/G/M/mine/stray), max combo {}, fc {}, acc {}",
                        r.counts, r.max_combo, r.full_combo, r.acc_bp
                    );
                    let perfect =
                        r.difficulty == diff && r.counts[0] > 0 && r.counts[1..].iter().all(|&c| c == 0) && r.full_combo && r.acc_bp == 10_000;
                    if !perfect {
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
    assert!(failures.is_empty(), "imperfect runs:\n{}", failures.join("\n"));
}
