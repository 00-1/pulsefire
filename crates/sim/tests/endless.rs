//! ENDLESS (GAME_DESIGN §7): drops of the setlist back to back, the score,
//! combo and life bar carried from one to the next, harder every few drops
//! (`menu::endless::ramp`) with a shrinking life bar late in the run. The
//! app's bot gate plays whole songs one at a time, so it never reaches
//! this. Each drop is set up as the app's `StartSong` does: the drop's
//! section of the chart, the score of the drop before with the new
//! difficulty, the bar capped at the stage's life, health on.

use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::chart::{Chart, Difficulty, Hand};
use pulsefire_core::judge::{Arena, Judgement};
use pulsefire_core::modifier::Modifier;
use pulsefire_core::score::{health_start, ScoreState};
use pulsefire_game::menu::endless::ramp;
use pulsefire_game::practice::{section_chart, sections};
use pulsefire_sim::{play_on, play_run, Bot, Playthrough, RunRules};

const RATE: u32 = 48_000;
/// Long enough to pass every step of the ramp from Easy and reach the
/// smallest life bar (drop 20 from Easy).
const DROPS: u32 = 24;

/// Every drop of every song as the game plays it: (song id, drop label,
/// chart of that drop per difficulty, as [`Difficulty::ALL`]).
type DropCharts = (&'static str, String, [Chart; 4]);

fn every_drop() -> Vec<DropCharts> {
    let mut out = Vec::new();
    for spec in CATALOGUE.iter().filter(|s| !s.tutorial) {
        let song = Song::generate(*spec);
        let charts = Difficulty::ALL.map(|d| pulsefire_game::authored::chart(&song, d).chart);
        for sec in sections(spec.id).iter().filter(|s| s.label.starts_with("DROP")) {
            out.push((spec.id, sec.label.to_string(), charts.clone().map(|c| section_chart(&c, sec))));
        }
    }
    assert!(out.len() > CATALOGUE.len(), "every song has a drop, some two");
    out
}

/// One drop of a run: what it was, the score it started from, how it went,
/// and the same drop played on its own (a fresh score, No-Fail).
struct Played {
    tag: String,
    life: u32,
    modifier: Modifier,
    before: ScoreState,
    run: Playthrough,
    alone: Playthrough,
}

/// An ENDLESS run by `bot` started on `start`, until the bar is empty or
/// `max` drops are cleared. The pool walks the songs one drop at a time
/// (the shuffle is the menu's own unit test).
fn endless(drops: &[DropCharts], start: Difficulty, one_hand: bool, bot: Bot, max: u32) -> Vec<Played> {
    let mut out: Vec<Played> = Vec::new();
    for n in 0..max {
        let (d, fade, life) = ramp(start, n);
        let modifier = if one_hand { Modifier::OneHand } else { fade };
        let (id, label, charts) = &drops[(n as usize * 7) % drops.len()];
        let chart = &charts[d as usize];
        let chart = if one_hand { chart.one_handed(Hand::Right) } else { chart.clone() };
        let mut score = match out.last() {
            None => ScoreState::new(d, false),
            Some(p) => p.run.score.clone(),
        };
        score.difficulty = d;
        score.health_cap = life as f32;
        score.health = score.health.min(score.health_cap);
        let rules = RunRules { no_fail: false, modifier };
        let before = score.clone();
        let run = play_on(&chart, bot, RATE, 90, 6, Arena::default(), rules, score);
        let alone = play_run(&chart, bot, RATE, 90, 6, Arena::default(), RunRules { no_fail: true, modifier });
        let failed = run.score.failed;
        out.push(Played { tag: format!("{start:?} drop {n}: {id} {label} {d:?} {modifier:?} life {life}"), life, modifier, before, run, alone });
        if failed {
            break;
        }
    }
    out
}

/// The counts a drop added to the run.
fn added(p: &Played) -> [u32; 9] {
    let c = |s: &ScoreState| [s.perfect, s.great, s.good, s.miss, s.mine_hit, s.stray, s.ticks_held, s.ticks_dropped, s.holds_broken];
    let (a, b) = (c(&p.run.score), c(&p.before));
    std::array::from_fn(|i| a[i] - b[i])
}

/// A perfect player plays on forever, from any start, two-handed or with
/// 1 HAND: no drop fails, the combo never breaks across drops, the bar is
/// full to the stage's cap at the end of every drop (100 early, down to
/// 10 late). The run counts exactly what each drop counts on its own, and
/// the carried multiplier makes every later drop pay more than it would
/// alone.
#[test]
fn perfect_bot_plays_endless_from_every_start_with_score_and_combo_carried() {
    let drops = every_drop();
    for start in Difficulty::ALL {
        for one_hand in [false, true] {
            let run = endless(&drops, start, one_hand, Bot::PERFECT, DROPS);
            assert_eq!(run.len() as u32, DROPS, "{start:?} 1 HAND {one_hand}: failed at {}", run.last().unwrap().tag);
            let mut notes = 0;
            for (n, p) in run.iter().enumerate() {
                let (s, tag) = (&p.run.score, &p.tag);
                assert!(!s.failed && p.run.failed_at.is_none(), "{tag}");
                assert_eq!(p.modifier == Modifier::OneHand, one_hand, "{tag}");
                assert_eq!(p.run.outcomes, p.alone.outcomes, "{tag}: the score changed the judging");
                let a = &p.alone.score;
                assert!(a.perfect_run(), "{tag}: {a:?}");
                assert_eq!(added(p), [a.perfect, a.great, a.good, a.miss, a.mine_hit, a.stray, a.ticks_held, a.ticks_dropped, a.holds_broken], "{tag}");
                notes += a.max_combo;
                assert_eq!((s.combo, s.max_combo), (notes, notes), "{tag}: the combo broke between drops");
                assert_eq!(s.health, p.life as f32, "{tag}: the bar is not full to its cap");
                let gain = s.score - p.before.score;
                if n == 0 {
                    assert_eq!(gain, a.score, "{tag}");
                } else {
                    assert!(gain > a.score, "{tag}: a carried x8 paid {gain}, alone {}", a.score);
                }
            }
            // The ramp was walked to its end.
            let last = &run[DROPS as usize - 1];
            assert_eq!(last.run.score.difficulty, Difficulty::Expert, "{}", last.tag);
            assert!(run.iter().any(|p| p.life == 10), "{start:?}: never reached the smallest bar");
            if !one_hand {
                assert!(run.iter().any(|p| p.modifier == Modifier::Fade), "{start:?}: no FADE drop");
            }
        }
    }
}

/// Players who make mistakes: the bar carries from drop to drop but never
/// holds more than the stage allows, the run ends on the drop where it
/// first runs dry and on a loss, and up to then each drop is judged and
/// counted exactly as on its own. Nobody plays on forever (the bar ends
/// at one Expert miss). A good player (about 90 % on Hard) reaches Expert
/// from every start, as it clears every Easy to Hard song with health on;
/// measured: it ends on Expert after 15 drops from Easy, 11 from Normal, 8
/// from Hard and 3 from Expert. A novice ends within the first few drops.
#[test]
fn a_run_with_mistakes_carries_the_bar_and_ends_where_it_runs_dry() {
    let drops = every_drop();
    for bot in [Bot::GOOD, Bot::NOVICE] {
        for start in Difficulty::ALL {
            let run = endless(&drops, start, false, bot, 80);
            let last = run.last().unwrap();
            assert!(last.run.score.failed, "seed {} from {start:?}: cleared 80 drops", bot.seed);
            if bot.seed == Bot::GOOD.seed {
                assert_eq!(last.run.score.difficulty, Difficulty::Expert, "a good player failed before Expert: {}", last.tag);
            }
            assert_eq!(run.first().unwrap().before.health, health_start(start), "{}", last.tag);
            for (n, p) in run.iter().enumerate() {
                let (s, tag) = (&p.run.score, &p.tag);
                assert_eq!(p.run.outcomes, p.alone.outcomes, "{tag}: the score changed the judging");
                assert!(s.health <= p.life as f32 && p.before.health <= p.life as f32, "{tag}: {} over the cap", s.health);
                if let Some(prev) = n.checked_sub(1).map(|k| &run[k].run.score) {
                    assert_eq!(p.before.health, prev.health.min(p.life as f32), "{tag}: the bar did not carry");
                    assert_eq!((p.before.score, p.before.combo), (prev.score, prev.combo), "{tag}");
                }
                match p.run.failed_at {
                    None => {
                        assert!(!s.failed && s.health > 0.0, "{tag}");
                        assert_eq!(added(p), {
                            let a = &p.alone.score;
                            [a.perfect, a.great, a.good, a.miss, a.mine_hit, a.stray, a.ticks_held, a.ticks_dropped, a.holds_broken]
                        }, "{tag}");
                    }
                    Some(k) => {
                        assert_eq!(n, run.len() - 1, "{tag}: the run went on after a fail");
                        assert!(s.failed && s.health == 0.0, "{tag}");
                        // Replaying the drop's outcomes on the carried score
                        // fails on that one and not before.
                        let mut again = p.before.clone();
                        for o in &p.run.outcomes[..k] {
                            again.apply(o);
                            assert!(!again.failed, "{tag}: failed before outcome {k}");
                        }
                        let o = &p.run.outcomes[k];
                        assert!(!matches!(o.judgement, Judgement::Perfect | Judgement::Great | Judgement::Good), "{tag}: failed on a hit {o:?}");
                        let had = again.health;
                        again.apply(o);
                        assert!(again.failed && had > 0.0 && again.score == s.score, "{tag}");
                    }
                }
            }
        }
    }
}
