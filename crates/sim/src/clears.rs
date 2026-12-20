//! `pulsefire-sim clears`: who gets to the end of a song with health on.
//! A ladder of players from a first-timer up, every chart, several runs
//! each. The numbers behind the health table in `core::score`. Each run
//! is played twice: with OBSTACLES off, which the health table was set
//! by, and at LOW, the default (`game/src/profile.rs`), where a wall,
//! beam or slug the player stays in costs what a mine does.

use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::chart::{Chart, Difficulty, Hand};
use pulsefire_core::judge::{Arena, Judgement, Part};
use pulsefire_core::obstacle::Level;
use pulsefire_core::score::ScoreState;
use pulsefire_sim::{play_run, Bot, RunRules};
use std::fmt::Write as _;

/// Weakest first. `hits` in the report says what each really lands.
pub const LADDER: [(&str, Bot); 7] = [
    ("flailing", Bot { sigma_ms: 80.0, bias_ms: -30.0, aim_sigma: 0.40, skip: 0.30, decoy_hit: 0.5, dodge_miss: 0.4, slug_shoot: 0.0, seed: 0 }),
    ("novice", Bot::NOVICE),
    ("first-timer", Bot { sigma_ms: 55.0, bias_ms: -20.0, aim_sigma: 0.24, skip: 0.12, decoy_hit: 0.3, dodge_miss: 0.2, slug_shoot: 0.0, seed: 0 }),
    ("casual", Bot { sigma_ms: 45.0, bias_ms: 10.0, aim_sigma: 0.18, skip: 0.06, decoy_hit: 0.15, dodge_miss: 0.1, slug_shoot: 0.0, seed: 0 }),
    ("regular", Bot { sigma_ms: 35.0, bias_ms: 8.0, aim_sigma: 0.15, skip: 0.04, decoy_hit: 0.08, dodge_miss: 0.05, slug_shoot: 0.0, seed: 0 }),
    ("good", Bot::GOOD),
    ("strong", Bot { sigma_ms: 18.0, bias_ms: 4.0, aim_sigma: 0.09, skip: 0.01, decoy_hit: 0.02, dodge_miss: 0.01, slug_shoot: 0.0, seed: 0 }),
];
const RUNS: u64 = 5;

pub fn charts() -> Vec<Vec<Chart>> {
    CATALOGUE
        .iter()
        .filter(|s| !s.tutorial)
        .map(|spec| {
            let song = Song::generate(*spec);
            Difficulty::ALL.map(|d| pulsefire_game::authored::chart(&song, d).chart).into()
        })
        .collect()
}

/// One player on one chart, over all its runs.
#[derive(Clone, Copy, Default)]
struct Tally {
    hit: usize,
    all: usize,
    accuracy: f64,
    cleared: usize,
    /// Runs cleared with OBSTACLES LOW.
    cleared_low: usize,
    /// Obstacles met at LOW, and how many of them the player got out of
    /// the way of.
    obstacles: usize,
    passed: usize,
}

/// The arena at OBSTACLES LOW as the app sets it up (`arena_of`): standing,
/// leaning towards the right hand, which the judge uses on Easy.
fn low() -> Arena {
    Arena { obstacles: Level::Low, lean: Some(Hand::Right), ..Arena::default() }
}

/// The judge does not see the score, so one play gives both how the run
/// ends with health on and the accuracy of the whole chart. The run at
/// LOW is the same player with the same seed: the same shots, plus a head
/// that moves (`bot_inputs`).
fn tally(chart: &Chart, bot: Bot, fails: &mut Vec<usize>) -> Tally {
    let mut t = Tally::default();
    for run in 0..RUNS {
        let p = play_run(chart, Bot { seed: 100 + run, ..bot }, 48_000, 90, 6, Arena::default(), RunRules::FAIL_ON);
        let mut whole = ScoreState::new(chart.difficulty, true);
        for o in &p.outcomes {
            whole.apply(o);
            if matches!(o.part, Part::Note | Part::Pip(_)) && matches!(o.judgement, Judgement::Perfect | Judgement::Great | Judgement::Good | Judgement::Miss) {
                t.all += 1;
                t.hit += usize::from(o.judgement != Judgement::Miss);
            }
        }
        t.accuracy += whole.accuracy();
        match p.failed_at {
            Some(k) => fails.push(k * 100 / p.outcomes.len()),
            None => t.cleared += 1,
        }
        let p = play_run(chart, Bot { seed: 100 + run, ..bot }, 48_000, 90, 6, low(), RunRules::FAIL_ON);
        t.cleared_low += usize::from(p.failed_at.is_none());
        for o in p.outcomes.iter().filter(|o| o.part == Part::Obstacle) {
            t.obstacles += 1;
            t.passed += usize::from(o.judgement != Judgement::MineHit);
        }
    }
    t
}

pub fn append(out: &mut String) {
    let songs = charts();
    let _ = writeln!(out, "| level | player | heads and pips hit | accuracy | runs cleared | songs cleared at least once | median point of failure | runs cleared at OBSTACLES LOW | obstacles passed |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- |");
    let rows: Vec<(usize, usize)> = (0..Difficulty::ALL.len()).flat_map(|d| (0..LADDER.len()).map(move |b| (d, b))).collect();
    let row = |(di, bi): (usize, usize)| {
        let (name, bot) = LADDER[bi];
        let mut fails = Vec::new();
        let per: Vec<Tally> = songs.iter().map(|c| tally(&c[di], bot, &mut fails)).collect();
        fails.sort_unstable();
        let sum = |f: fn(&Tally) -> usize| per.iter().map(f).sum::<usize>();
        let runs = songs.len() * RUNS as usize;
        let at = fails.get(fails.len() / 2).map_or("-".into(), |p| format!("{p}%"));
        format!(
            "| {:?} | {name} | {:.0}% | {:.0}% | {}/{runs} | {}/{} | {at} | {}/{runs} | {:.0}% |",
            Difficulty::ALL[di],
            100.0 * sum(|t| t.hit) as f64 / sum(|t| t.all).max(1) as f64,
            100.0 * per.iter().map(|t| t.accuracy).sum::<f64>() / runs as f64,
            sum(|t| t.cleared),
            sum(|t| usize::from(t.cleared > 0)),
            songs.len(),
            sum(|t| t.cleared_low),
            100.0 * sum(|t| t.passed) as f64 / sum(|t| t.obstacles).max(1) as f64
        )
    };
    // Two threads: the house PC is shared.
    let (odd, even): (Vec<_>, Vec<_>) = rows.iter().enumerate().partition(|(i, _)| i % 2 == 1);
    let half = |part: Vec<(usize, &(usize, usize))>| part.into_iter().map(|(i, r)| (i, row(*r))).collect::<Vec<_>>();
    let mut lines = std::thread::scope(|s| {
        let other = s.spawn(|| half(odd));
        let mut mine = half(even);
        mine.extend(other.join().expect("ladder worker"));
        mine
    });
    lines.sort_by_key(|(i, _)| *i);
    for (_, l) in lines {
        let _ = writeln!(out, "{l}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_audio::song::CATALOGUE;

    /// The LOW column plays with obstacles on and counts them: a perfect
    /// player passes every one and clears every run both ways; one who
    /// never moves meets the same obstacles and passes none of them.
    #[test]
    fn the_low_column_meets_obstacles() {
        let spec = CATALOGUE.iter().rev().find(|s| !s.tutorial).expect("a song");
        let chart = pulsefire_game::authored::chart(&Song::generate(*spec), Difficulty::Hard).chart;
        let mut fails = Vec::new();
        let t = tally(&chart, Bot::PERFECT, &mut fails);
        assert!(t.obstacles > 0, "{}: no obstacle at LOW", spec.id);
        assert_eq!((t.passed, t.cleared, t.cleared_low), (t.obstacles, RUNS as usize, RUNS as usize));
        assert!(fails.is_empty());
        let still = tally(&chart, Bot { dodge_miss: 1.0, ..Bot::PERFECT }, &mut fails);
        assert_eq!((still.obstacles, still.passed, still.cleared), (t.obstacles, 0, RUNS as usize));
    }

    /// Normal is a step up from Easy, not a wall (GAME_DESIGN §4 Health):
    /// the weakest player who clears all of Easy gets through a good part
    /// of Normal, and one who is not there yet does not.
    #[test]
    fn a_first_timer_has_a_chance_on_normal_and_a_novice_does_not() {
        let cleared = |name: &str, d: Difficulty| {
            let bot = LADDER.iter().find(|l| l.0 == name).expect("on the ladder").1;
            let songs: Vec<_> = CATALOGUE.iter().filter(|s| !s.tutorial).collect();
            let of = |spec: &pulsefire_audio::song::SongSpec| {
                let chart = pulsefire_game::authored::chart(&Song::generate(*spec), d).chart;
                (0..RUNS).filter(|run| play_run(&chart, Bot { seed: 100 + run, ..bot }, 48_000, 90, 6, Arena::default(), RunRules::FAIL_ON).failed_at.is_none()).count()
            };
            let half = songs.len() / 2;
            let n = std::thread::scope(|s| {
                let other = s.spawn(|| songs[half..].iter().map(|x| of(x)).sum::<usize>());
                songs[..half].iter().map(|x| of(x)).sum::<usize>() + other.join().expect("second half")
            });
            (n, songs.len() * RUNS as usize)
        };
        let (n, all) = cleared("first-timer", Difficulty::Easy);
        assert_eq!(n, all, "a first-timer clears Easy");
        let (n, all) = cleared("first-timer", Difficulty::Normal);
        assert!(3 * n >= all, "a first-timer clears {n} of {all} Normal runs");
        let (n, all) = cleared("novice", Difficulty::Normal);
        assert!(6 * n < all, "a novice clears {n} of {all} Normal runs");
    }
}
