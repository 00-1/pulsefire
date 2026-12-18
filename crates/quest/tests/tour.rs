//! TOUR through the real Quest `App`: the bot clears the first song, NEXT
//! starts the second, nobody shoots, the fail ends the tour and its totals
//! show with the menu music back.
//!
//! Release build only: `cargo test --release --features desktop --test tour`.

use pulsefire::harness::Driver;
use pulsefire_core::chart::Difficulty;
use pulsefire_core::score::Grade;
use pulsefire_game::profile::Record;
use pulsefire_game::{Act, Profile, Screen};

const S: usize = 90;

#[test]
fn a_tour_runs_song_to_song_and_ends_on_a_fail() {
    let mut profile = Profile::default();
    // Enough stars for every song of the first tour.
    for (i, s) in pulsefire_game::catalogue::songs().iter().filter(|s| !s.tutorial).take(3).enumerate() {
        for difficulty in Difficulty::ALL {
            let r = Record { difficulty, chart_hash: i as u64, score: 1, acc_bp: 9_600, grade: Grade::S, full_combo: false, no_fail: false, plays: 1, stars: 3, assist: false };
            profile.insert(s.id, r);
        }
    }
    let mut d = Driver::new(profile);
    d.idle(10);
    d.press(Act::Tour);
    d.idle(S);
    assert_eq!(d.screen(), Screen::Tour);
    d.press(Act::Diff(Difficulty::Easy));
    d.press(Act::StartTour);
    let songs = d.app.fe.tour_run().expect("tour started").songs.clone();
    d.bot_until(S * 400, |d| d.screen() == Screen::Results);
    let first = d.app.fe.result().expect("first result").0.clone();
    assert_eq!((first.song, first.difficulty, first.counts[3]), (songs[0], Difficulty::Easy, 0));
    d.idle(S * 3);
    // The saved replay of a tour song is watchable and comes back to its results.
    d.press(Act::WatchReplay);
    d.idle(S);
    assert_eq!(d.screen(), Screen::Replay);
    d.app.fe.stop_replay(&mut Vec::new());
    d.idle(S);
    assert_eq!(d.screen(), Screen::Results);

    d.press(Act::NextTourSong);
    d.idle(S);
    assert_eq!((d.screen(), d.app.fe.selected_song()), (Screen::Playing, songs[1]));
    for _ in 0..S * 240 {
        if d.screen() == Screen::Results {
            break;
        }
        d.idle(1);
    }
    let second = d.app.fe.result().expect("second result").0.clone();
    assert_eq!((second.song, second.grade), (songs[1], Grade::F));
    d.idle(S * 2);
    d.press(Act::EndTour);
    d.idle(S);
    assert_eq!(d.screen(), Screen::Tour);
    let run = d.app.fe.tour_run().expect("totals");
    assert!(run.over && run.new_best);
    assert_eq!((run.cleared(), run.score()), (1, first.score + second.score));
    assert_eq!(d.app.fe.profile.tours.len(), 1);
    // The menu music loops under the totals.
    let mut peak = 0.0f32;
    let mut buf = vec![0.0; 2 * 48_000];
    d.host.deck.render(&mut buf);
    for v in &buf {
        peak = peak.max(v.abs());
    }
    assert!(peak > 0.01, "silent tour screen: {peak}");
}
