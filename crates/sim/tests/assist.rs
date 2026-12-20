//! AIM assist() (GAME_DESIGN §2/§7 Accessibility): every note's hit volume is
//! doubled, mines keep theirs, and the run is flagged like No-Fail. The
//! core has unit tests for the volumes and the replay flag; until now no
//! bot ever played a song with it, and no assisted result went through
//! the records. Here every chart of the setlist is played with and
//! without it, the assisted run is replayed from its bytes, and its
//! result goes through `progress::record_result` as the app sends it.

use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::chart::{Chart, Difficulty, NoteKind};
use pulsefire_core::judge::{Arena, Judge};
use pulsefire_core::replay::Replay;
use pulsefire_core::score::{max_score_for, Grade, ScoreState};
use pulsefire_game::catalogue::songs;
use pulsefire_game::{progress, Profile, RunResult};
use pulsefire_sim::{play_run, Bot, Playthrough, RunRules};

const RATE: u32 = 48_000;

/// Every song's chart per difficulty as the game plays it, with its
/// catalogue index (the tutorial left out).
fn every_chart() -> Vec<(usize, &'static str, Chart)> {
    CATALOGUE
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.tutorial)
        .flat_map(|(i, spec)| {
            let song = Song::generate(*spec);
            Difficulty::ALL.map(move |d| (i, spec.id, pulsefire_game::authored::chart(&song, d).chart))
        })
        .collect()
}

/// The player's arena with AIM ASSIST on.
fn assist() -> Arena {
    Arena { assist: true, ..Arena::default() }
}

fn play(chart: &Chart, bot: Bot, arena: Arena, rules: RunRules) -> Playthrough {
    play_run(chart, bot, RATE, 90, 6, arena, rules)
}

/// What the app hands the front end after a run (`app.rs` sets the
/// assist flag from the judge's arena).
fn result(song: usize, d: Difficulty, s: &ScoreState, assist: bool) -> RunResult {
    RunResult { assist, ..RunResult::from_score(song, d, 0, s, RATE) }
}

/// Targets due at the same moment never overlap, not even at assist's double
/// size. The judge gives a shot the lowest id of two it can reach at once, so
/// a pulse under a coloured one could go to the wrong hand and turn the
/// other hand's good shot into a stray.
fn one_target_per_shot(chart: &Chart, id: &str) {
    let judge = Judge::new(chart, RATE, assist());
    for due in judge.targets().chunk_by(|a, b| a.frame == b.frame) {
        for (i, a) in due.iter().enumerate() {
            for b in due[i + 1..].iter().filter(|b| b.kind != NoteKind::Mine && a.kind != NoteKind::Mine) {
                let d = judge.position(a, a.frame) - judge.position(b, b.frame);
                let gap = (d.x * d.x + d.y * d.y + d.z * d.z).sqrt();
                let reach = judge.hit_radius(a) + judge.hit_radius(b);
                assert!(gap >= reach, "{id} {:?}: notes {} and {} are {gap:.2} m apart and reach {reach:.2} m", chart.difficulty, a.id, b.id);
            }
        }
    }
}

/// Assist only ever helps aim: a perfect player still gets every point
/// the assisted chart has, and less than without it, as assist gives up
/// the bullseye bonus (GAME_DESIGN §3): it is never a way to score more. Players who
/// miss by aim lose fewer notes, and nobody hits more mines, as mines keep
/// their own size. Compared No-Fail, so every run is judged to its end.
#[test]
fn assist_turns_wide_shots_into_hits_and_leaves_mines_alone() {
    let charts = every_chart();
    let songs = (charts.len() / Difficulty::ALL.len()) as f64;
    for (_, id, chart) in &charts {
        let d = chart.difficulty;
        let p = play(chart, Bot::PERFECT, assist(), RunRules::NO_FAIL).score;
        assert!(p.perfect_run() && p.grade() == Grade::SPlus, "{id} {d:?}: {p:?}");
        assert_eq!(p.score, max_score_for(&Judge::new(chart, RATE, assist()), d), "{id} {d:?}");
        // It gives up the bullseye bonus, so it never pays more.
        let plain = play(chart, Bot::PERFECT, Arena::default(), RunRules::NO_FAIL).score;
        assert!(plain.bullseyes > 0 && p.bullseyes == 0 && p.score < plain.score, "{id} {d:?}: {} bullseyes, {} vs {}", p.bullseyes, p.score, plain.score);
        assert_eq!(p.max_combo, plain.max_combo, "{id} {d:?}");
        one_target_per_shot(chart, id);
    }
    for bot in [Bot::GOOD, Bot::NOVICE] {
        let mut sums = [[0u64; 4]; 4];
        for (_, id, chart) in &charts {
            let d = chart.difficulty;
            let tag = format!("seed {} {id} {d:?}", bot.seed);
            let plain = play(chart, bot, Arena::default(), RunRules::NO_FAIL).score;
            let on = play(chart, bot, assist(), RunRules::NO_FAIL).score;
            assert!(on.no_fail && !on.failed, "{tag}");
            // Fewer is possible: a shot through a mine can now meet a
            // widened note first, and the judge gives it the note.
            assert!(on.mine_hit <= plain.mine_hit, "{tag}: more mines hit with assist: {} vs {}", on.mine_hit, plain.mine_hit);
            assert!(on.miss + on.stray <= plain.miss + plain.stray, "{tag}: more misses with assist: {} vs {}", on.miss + on.stray, plain.miss + plain.stray);
            assert!(on.accuracy_bp() >= plain.accuracy_bp() && on.max_combo >= plain.max_combo, "{tag}: assist lowered the result");
            let e = &mut sums[d as usize];
            *e = [e[0] + u64::from(plain.accuracy_bp()), e[1] + u64::from(on.accuracy_bp()), e[2] + u64::from(plain.miss + plain.stray), e[3] + u64::from(on.miss + on.stray)];
        }
        for d in Difficulty::ALL {
            let [a, b, m, n] = sums[d as usize];
            println!("seed {} {d:?}: accuracy {:.1} % -> {:.1} % with assist, misses and strays {m} -> {n}", bot.seed, a as f64 / songs / 100.0, b as f64 / songs / 100.0);
        }
        // The novice's aim is wide enough that assist must matter on
        // every difficulty.
        if bot.seed == Bot::NOVICE.seed {
            for d in Difficulty::ALL {
                let [a, b, ..] = sums[d as usize];
                assert!(b > a, "novice {d:?}: assist did not help");
            }
        }
    }
}

/// With health on, assist is what lets a beginner finish: the novice
/// (about 50 % on Easy) fails nearly every song without it, and with it
/// clears every Easy song. A good player clears everything with assist that it
/// clears without. Measured, not enforced: with assist the novice also
/// clears every Normal song and fails every Hard and Expert one, and the
/// good player clears every Expert song (it fails 8 of 12 without).
#[test]
fn with_health_on_assist_lets_a_beginner_finish_easy() {
    let charts = every_chart();
    let mut cleared = [[0u32; 4]; 2];
    let mut alone = 0;
    for (_, id, chart) in &charts {
        let d = chart.difficulty;
        for (k, bot) in [Bot::GOOD, Bot::NOVICE].into_iter().enumerate() {
            let tag = format!("seed {} {id} {d:?}", bot.seed);
            let plain = play(chart, bot, Arena::default(), RunRules::FAIL_ON).score;
            let on = play(chart, bot, assist(), RunRules::FAIL_ON).score;
            if !plain.failed {
                assert!(!on.failed, "{tag}: cleared without assist, failed with it");
            }
            if bot.seed == Bot::NOVICE.seed && d == Difficulty::Easy {
                alone += u32::from(!plain.failed);
                assert!(!on.failed, "{tag}: the novice failed Easy with assist at {} %", on.accuracy_bp() / 100);
            }
            cleared[k][d as usize] += u32::from(!on.failed);
        }
    }
    assert!(alone <= 2, "the novice cleared {alone} Easy songs without assist; this test no longer shows what assist does");
    println!("cleared with assist, of {} per difficulty: good {:?}, novice {:?}", charts.len() / Difficulty::ALL.len(), cleared[0], cleared[1]);
}

/// An assisted run is saved and watched as it was played: the flag
/// survives the bytes, and playing it back gives the same score, counts
/// and outcomes, which only happens if the replay judges with the doubled
/// volumes too.
#[test]
fn an_assisted_run_replays_to_the_same_result() {
    for (_, id, chart) in &every_chart() {
        let d = chart.difficulty;
        let live = play(chart, Bot::NOVICE, assist(), RunRules::FAIL_ON);
        let back = Replay::from_bytes(&live.replay.to_bytes()).expect("replay decodes");
        assert!(back.arena().assist, "{id} {d:?}: the replay lost the assist flag");
        let (s, outcomes) = back.play_back(chart).expect("replay plays back");
        let l = &live.score;
        assert_eq!(outcomes, live.outcomes, "{id} {d:?}");
        assert_eq!((s.score, s.max_combo, s.miss, s.stray, s.failed), (l.score, l.max_combo, l.miss, l.stray, l.failed), "{id} {d:?}");
    }
}

/// The records treat an assisted clear like a No-Fail one: a perfect Hard
/// run on every song with assist gives one star per song, no full combo,
/// and opens no Expert. A good player's plain clear (B or better) then
/// replaces each assisted record and opens Expert; a later assisted run, however good,
/// does not take a plain record back.
#[test]
fn an_assisted_clear_is_flagged_in_the_records() {
    let info = songs();
    let charts: Vec<_> = every_chart().into_iter().filter(|c| c.2.difficulty == Difficulty::Hard).collect();
    let mut profile = Profile { tutorial_done: true, ..Profile::default() };
    for (i, id, chart) in &charts {
        let s = play(chart, Bot::PERFECT, assist(), RunRules::FAIL_ON).score;
        let got = progress::record_result(&mut profile, &info, &result(*i, Difficulty::Hard, &s, true));
        assert!(!got.expert_unlocked, "{id}: an assisted clear opened Expert");
        let r = profile.record(id, Difficulty::Hard).expect("recorded");
        assert!(r.assist && r.flagged() && r.stars == 1 && !r.full_combo && r.grade == Grade::SPlus, "{id}: {r:?}");
        assert!(!progress::difficulty_unlocked(&profile, &info[*i], Difficulty::Expert), "{id}");
        assert!(!progress::song_fc(&profile, id), "{id}");
    }
    let assisted_stars = profile.total_stars();
    for (i, id, chart) in &charts {
        let good = play(chart, Bot::GOOD, Arena::default(), RunRules::FAIL_ON).score;
        assert!(!good.failed, "{id}");
        let got = progress::record_result(&mut profile, &info, &result(*i, Difficulty::Hard, &good, false));
        assert!(got.new_best && got.expert_unlocked, "{id}: a plain clear did not replace the assisted one");
        let r = profile.record(id, Difficulty::Hard).unwrap();
        assert!(!r.assist && !r.flagged() && r.score == good.score && r.grade >= Grade::C && r.stars >= 1, "{id}: {r:?}");
        let perfect = play(chart, Bot::PERFECT, assist(), RunRules::FAIL_ON).score;
        let got = progress::record_result(&mut profile, &info, &result(*i, Difficulty::Hard, &perfect, true));
        assert!(!got.new_best, "{id}: an assisted run took a plain record");
        let r = profile.record(id, Difficulty::Hard).unwrap();
        assert!(!r.assist && r.score == good.score, "{id}: {r:?}");
    }
    assert!(profile.total_stars() >= assisted_stars, "{} vs {assisted_stars}", profile.total_stars());
}
