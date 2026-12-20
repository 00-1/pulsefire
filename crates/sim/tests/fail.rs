//! Runs that can fail (GAME_DESIGN §7): ONE LIFE, and plain songs with
//! No-Fail off. Until now every bot run was No-Fail, so the health bar,
//! the ONE LIFE rule and the replay of a failed run were never played
//! through a whole chart.

use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::chart::{Chart, Difficulty};
use pulsefire_core::judge::{Arena, Judge, Judgement, Outcome, Part};
use pulsefire_core::modifier::Modifier;
use pulsefire_core::replay::Replay;
use pulsefire_core::score::{max_score_for, Grade, ScoreState, health_start, HEALTH_MAX};
use pulsefire_sim::{play_run, Bot, RunRules};

const RATE: u32 = 48_000;

/// Every song's charts as the game plays them, with the song's id.
fn every_chart() -> impl Iterator<Item = (&'static str, Chart)> {
    CATALOGUE.iter().filter(|s| !s.tutorial).flat_map(|spec| {
        let song = Song::generate(*spec);
        Difficulty::ALL.map(move |d| (spec.id, pulsefire_game::authored::chart(&song, d).chart))
    })
}

/// ONE LIFE's rule, read off GAME_DESIGN rather than the score code: a
/// miss (a whole note or a pip), a mine or a broken hold ends the run. A
/// dropped tick follows a break that already counted, and a Twin is judged
/// whole, not by its first half.
fn fatal(o: &Outcome) -> bool {
    matches!(o.part, Part::Break) || (matches!(o.judgement, Judgement::Miss | Judgement::MineHit) && !matches!(o.part, Part::Tick(_) | Part::TwinHalf))
}

/// A perfect player never fails: with ONE LIFE or with health on, every
/// chart is cleared with full score, S+ and the bar full at the end.
#[test]
fn perfect_bot_clears_every_chart_with_one_life_and_with_fail_on() {
    for (id, chart) in every_chart() {
        let d = chart.difficulty;
        let judge = Judge::new(&chart, RATE, Arena::default());
        for rules in [RunRules::FAIL_ON, RunRules::ONE_LIFE] {
            let tag = format!("{id} {d:?} {:?}", rules.modifier);
            let p = play_run(&chart, Bot::PERFECT, RATE, 90, 0, Arena::default(), rules);
            let s = &p.score;
            assert!(!s.no_fail && !s.failed && p.failed_at.is_none(), "{tag}");
            assert!(s.perfect_run(), "{tag}: {s:?}");
            assert_eq!(s.score, max_score_for(&judge, d), "{tag}");
            assert_eq!(s.grade(), Grade::SPlus, "{tag}");
            assert_eq!(s.health, HEALTH_MAX, "{tag}");
        }
    }
}

/// ONE LIFE ends on the first mistake and on nothing before it. A good
/// player's run is judged exactly as with No-Fail (the judge does not see
/// the score), fails on its first miss, mine or broken hold, and up to
/// that outcome scores what the No-Fail run scored; the bar stays full
/// until then. Nothing after it counts.
#[test]
fn one_life_fails_on_the_first_mistake_and_counts_nothing_after() {
    let mut failed = 0;
    let mut runs = 0;
    for (id, chart) in every_chart() {
        let d = chart.difficulty;
        for bot in [Bot::GOOD, Bot::NOVICE] {
            let tag = format!("{id} {d:?} bot {}", bot.seed);
            let free = play_run(&chart, bot, RATE, 90, 6, Arena::default(), RunRules::NO_FAIL);
            let one = play_run(&chart, bot, RATE, 90, 6, Arena::default(), RunRules::ONE_LIFE);
            runs += 1;
            assert_eq!(one.outcomes, free.outcomes, "{tag}: the judge saw the modifier");
            let first = free.outcomes.iter().position(fatal);
            assert_eq!(one.failed_at, first, "{tag}: failed on the wrong outcome");
            assert_eq!(one.score.failed, first.is_some(), "{tag}");
            let Some(k) = first else {
                assert!(one.score.full_combo(), "{tag}: no mistake, yet no full combo");
                continue;
            };
            failed += 1;
            // The same outcomes into a No-Fail score, stopped at the fatal one.
            let mut upto = ScoreState::new(d, true);
            let mut health = Vec::new();
            for o in &free.outcomes[..=k] {
                upto.apply(o);
            }
            let mut s = ScoreState::new(d, false);
            s.one_life = true;
            for o in &free.outcomes[..k] {
                s.apply(o);
                health.push(s.health);
            }
            // The bar starts where every run's does and fills on the first
            // scored outcome; from then on it stays full until the mistake.
            let full = health.iter().position(|&h| h == HEALTH_MAX).unwrap_or(health.len());
            assert!(health[..full].iter().all(|&h| h == health_start(d)), "{tag}: the bar moved before the first mistake");
            assert!(health[full..].iter().all(|&h| h == HEALTH_MAX), "{tag}: the bar moved before the first mistake");
            let o = &one.score;
            assert_eq!((o.score, o.max_combo, o.perfect, o.great, o.good), (upto.score, upto.max_combo, upto.perfect, upto.great, upto.good), "{tag}");
            assert_eq!((o.miss, o.mine_hit, o.holds_broken, o.stray), (upto.miss, upto.mine_hit, upto.holds_broken, upto.stray), "{tag}");
            assert_eq!((o.health, o.combo), (0.0, 0), "{tag}");
            assert!(o.score < free.score.score, "{tag}: failing early cost nothing");
        }
    }
    // Both bots make mistakes on every chart: ONE LIFE is really played.
    assert_eq!(failed, runs, "only {failed} of {runs} ONE LIFE runs failed");
}

/// A failed ONE LIFE run is saved and watched as it was played: the replay
/// carries the modifier and No-Fail off, survives the bytes, and playing
/// it back fails at the same score.
#[test]
fn a_failed_one_life_run_replays_to_the_same_end() {
    for (id, chart) in every_chart() {
        let d = chart.difficulty;
        let tag = format!("{id} {d:?}");
        let live = play_run(&chart, Bot::GOOD, RATE, 90, 6, Arena::default(), RunRules::ONE_LIFE);
        assert!(live.score.failed, "{tag}");
        let back = Replay::from_bytes(&live.replay.to_bytes()).expect("replay decodes");
        assert_eq!(Modifier::from_flags(back.header.flags), Modifier::OneLife, "{tag}");
        let (score, _) = back.play_back(&chart).expect("replay plays back");
        assert!(score.failed && !score.no_fail && score.one_life, "{tag}");
        assert_eq!((score.score, score.max_combo, score.miss + score.mine_hit + score.holds_broken), (live.score.score, live.score.max_combo, live.score.miss + live.score.mine_hit + live.score.holds_broken), "{tag}");
    }
}

/// With health on and no modifier, the bar decides. A perfect player never
/// fails (above). A good player (about 90 % accuracy on Hard) clears every
/// Easy, Normal and Hard chart; Expert is meant to take more, and it fails
/// about two in three of those (not checked: that is the design's call). A
/// novice who skips one note in eight and shoots mines fails every Expert
/// chart, and about one Easy run in three (`pulsefire-sim clears` has the
/// whole ladder of players). A failed run fails once, where its health first ran out, and on
/// a loss: a miss, a mine, a broken hold, or on Hard and Expert a stray.
#[test]
fn health_lets_a_good_player_through_and_stops_a_novice_on_expert() {
    for (id, chart) in every_chart() {
        let d = chart.difficulty;
        let good = play_run(&chart, Bot::GOOD, RATE, 90, 6, Arena::default(), RunRules::FAIL_ON);
        if d != Difficulty::Expert {
            assert!(!good.score.failed, "{id} {d:?}: a good player failed ({}% accuracy)", good.score.accuracy_bp() as f32 / 100.0);
        }
        let novice = play_run(&chart, Bot::NOVICE, RATE, 90, 6, Arena::default(), RunRules::FAIL_ON);
        assert!(novice.failed_at.is_some() || d != Difficulty::Expert, "{id} Expert: a novice cleared it");
        for p in [good, novice] {
            let Some(k) = p.failed_at else { continue };
            let mut s = ScoreState::new(d, false);
            for (i, o) in p.outcomes[..k].iter().enumerate() {
                s.apply(o);
                assert!(!s.failed, "{id} {d:?}: failed at outcome {i}, not {k}");
            }
            s.apply(&p.outcomes[k]);
            let o = &p.outcomes[k];
            let stray = o.judgement == Judgement::Stray && matches!(d, Difficulty::Hard | Difficulty::Expert);
            assert!(s.failed && s.health == 0.0 && (fatal(o) || stray), "{id} {d:?}: failed on {o:?}");
            assert_eq!(p.score.score, s.score, "{id} {d:?}: points after the fail counted");
        }
    }
}
