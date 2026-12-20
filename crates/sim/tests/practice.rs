//! Practice (GAME_DESIGN §10): bots play every section of every chart at
//! each practice tempo of song select (x1.00, x0.90, x0.75), and whole
//! songs slowed, which the app's bot gate (whole songs at full tempo, one
//! looped Expert section per song) never reaches.

use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::chart::{Chart, Difficulty};
use pulsefire_core::judge::{Arena, Judge};
use pulsefire_core::score::{max_score_for, Grade};
use pulsefire_game::menu::PRACTICE_SPEEDS;
use pulsefire_game::practice::{scaled_tempo, section_chart, sections};
use pulsefire_sim::{play_in, Bot};

const RATE: u32 = 48_000;

/// Every song's charts as the game plays them (authored overrides
/// included), with the song's id.
fn every_chart() -> impl Iterator<Item = (&'static str, Chart)> {
    CATALOGUE.iter().filter(|s| !s.tutorial).flat_map(|spec| {
        let song = Song::generate(*spec);
        Difficulty::ALL.map(move |d| (spec.id, pulsefire_game::authored::chart(&song, d).chart))
    })
}

/// `chart` at practice tempo `pct`, as the song bank builds it.
fn at_tempo(chart: &Chart, pct: u32) -> Chart {
    Chart { tempo: scaled_tempo(&chart.tempo, pct), ..chart.clone() }
}

/// A slowed chart is the same chart: the same notes on the same ticks,
/// each arriving `100 / pct` times later and so further apart, while every
/// target still takes as long to fly in (approach is in seconds).
#[test]
fn practice_tempo_slows_every_note_and_keeps_the_chart() {
    for (id, chart) in every_chart() {
        let full = Judge::new(&chart, RATE, Arena::default());
        for pct in PRACTICE_SPEEDS.into_iter().filter(|&p| p != 100) {
            let slow_chart = at_tempo(&chart, pct);
            let slow = Judge::new(&slow_chart, RATE, Arena::default());
            let d = chart.difficulty;
            assert_eq!(slow_chart.notes, chart.notes, "{id} {d:?} x{pct}");
            assert_eq!(slow.approach_frames(), full.approach_frames(), "{id} {d:?} x{pct}");
            assert_eq!(slow.targets().len(), full.targets().len(), "{id} {d:?} x{pct}");
            // bpm is kept in milli-bpm, so allow a frame per second of song.
            for (s, f) in slow.targets().iter().zip(full.targets()) {
                assert_eq!((s.id, s.sub, s.kind), (f.id, f.sub, f.kind), "{id} {d:?} x{pct}");
                let want = f.frame as f64 * 100.0 / f64::from(pct);
                let slack = 1.0 + want.abs() / f64::from(RATE);
                assert!((s.frame as f64 - want).abs() <= slack, "{id} {d:?} x{pct}: note {} at {} not {want:.0}", s.id, s.frame);
            }
            for (s, f) in slow.holds().iter().zip(full.holds()) {
                assert!(s.end - s.start >= f.end - f.start, "{id} {d:?} x{pct}: a hold got shorter");
            }
        }
    }
}

/// The perfect bot clears every section of every chart on its own, at each
/// practice tempo: full score for the section, S+, nothing stray, no mine,
/// no dropped tick or broken hold. Section runs are No-Fail like the game's.
#[test]
fn perfect_bot_clears_every_section_at_every_practice_tempo() {
    let mut played = 0;
    for (id, chart) in every_chart() {
        let d = chart.difficulty;
        let secs = sections(id);
        assert!(!secs.is_empty(), "{id}: no sections");
        for pct in PRACTICE_SPEEDS {
            let slowed = at_tempo(&chart, pct);
            for sec in &secs {
                let part = section_chart(&slowed, sec);
                if part.notes.is_empty() {
                    continue;
                }
                let tag = format!("{id} {d:?} {} x{pct}", sec.label);
                let judge = Judge::new(&part, RATE, Arena::default());
                let p = play_in(&part, Bot::PERFECT, RATE, 90, 0, Arena::default());
                let s = &p.score;
                assert!(s.no_fail, "{tag}");
                assert!(s.perfect_run(), "{tag}: {s:?}");
                assert_eq!((s.stray, s.mine_hit, s.ticks_dropped, s.holds_broken), (0, 0, 0, 0), "{tag}");
                assert_eq!(s.score, max_score_for(&judge, d), "{tag}");
                assert_eq!(s.grade(), Grade::SPlus, "{tag}");
                played += 1;
            }
        }
    }
    assert!(played > 100, "only {played} section runs");
}

/// Slowing a song down never judges a player more harshly. A good player
/// (timing and aim noise in ms and metres, as a person's are) gets the
/// same verdict on every note at x0.90 and x0.75 as at full tempo, to the
/// frame: nothing in the judge is measured in ticks or beats where it
/// should be in time (windows, hold grace). Its score is within 0.5 %: a
/// miss counts when its window closes, a time in ms, so with the notes
/// further apart it can break the combo after the next hit instead of
/// before it. A novice's wild shot, 50 ms or more off between two close
/// notes, can be judged on the other note, or on none, when the notes are
/// further apart: for the novice each count (misses, strays, mines, ticks,
/// holds) is within 3, or 1 % of a long chart's hundreds, and accuracy
/// within half a point.
#[test]
fn the_same_player_is_judged_alike_at_every_practice_tempo() {
    use pulsefire_core::judge::Judgement;
    for (id, chart) in every_chart() {
        let d = chart.difficulty;
        for bot in [Bot::GOOD, Bot::NOVICE] {
            let run = |pct: u32| {
                let p = play_in(&at_tempo(&chart, pct), bot, RATE, 90, 6, Arena::default());
                let mut v: Vec<(Option<u32>, Judgement, i64)> = p.outcomes.iter().map(|o| (o.note_id, o.judgement, o.error)).collect();
                v.sort_unstable_by_key(|&(n, j, e)| (n, j as u8, e));
                (v, p.score)
            };
            let counts = |s: &pulsefire_core::score::ScoreState| [s.miss, s.stray, s.mine_hit, s.ticks_dropped, s.holds_broken];
            let (full_v, full) = run(100);
            assert!(full.miss > 0, "{id} {d:?} {bot:?}: the bot should miss something");
            for pct in PRACTICE_SPEEDS.into_iter().filter(|&p| p != 100) {
                let tag = format!("{id} {d:?} x{pct} bot {}", bot.seed);
                let (slow_v, slow) = run(pct);
                if bot.seed == Bot::GOOD.seed {
                    assert_eq!(counts(&slow), counts(&full), "{tag}: misses, strays, mines, ticks, holds");
                    assert!(slow.score.abs_diff(full.score) * 200 <= full.score, "{tag}: score {} vs {}", slow.score, full.score);
                    assert!(slow_v == full_v, "{tag}: verdicts differ");
                } else {
                    let near = counts(&slow).iter().zip(counts(&full)).all(|(a, b)| a.abs_diff(b) <= (b / 100).max(3));
                    assert!(near, "{tag}: misses, strays, mines, ticks, holds {:?} vs {:?}", counts(&slow), counts(&full));
                    assert!(slow.accuracy_bp().abs_diff(full.accuracy_bp()) <= 50, "{tag}: accuracy {} vs {}", slow.accuracy_bp(), full.accuracy_bp());
                }
            }
        }
    }
}
