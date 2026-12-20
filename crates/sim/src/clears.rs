//! `pulsefire-sim clears`: who gets to the end of a song with health on.
//! A ladder of players from a first-timer up, every chart, several runs
//! each. The numbers behind the health table in `core::score`.

use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::chart::{Chart, Difficulty};
use pulsefire_core::judge::{Arena, Judgement, Part};
use pulsefire_core::score::ScoreState;
use pulsefire_sim::{play_run, Bot, RunRules};
use std::fmt::Write as _;

/// Weakest first. `hits` in the report says what each really lands.
pub const LADDER: [(&str, Bot); 7] = [
    ("flailing", Bot { sigma_ms: 80.0, bias_ms: -30.0, aim_sigma: 0.40, skip: 0.30, decoy_hit: 0.5, dodge_miss: 0.4, seed: 0 }),
    ("novice", Bot::NOVICE),
    ("first-timer", Bot { sigma_ms: 55.0, bias_ms: -20.0, aim_sigma: 0.24, skip: 0.12, decoy_hit: 0.3, dodge_miss: 0.2, seed: 0 }),
    ("casual", Bot { sigma_ms: 45.0, bias_ms: 10.0, aim_sigma: 0.18, skip: 0.06, decoy_hit: 0.15, dodge_miss: 0.1, seed: 0 }),
    ("regular", Bot { sigma_ms: 35.0, bias_ms: 8.0, aim_sigma: 0.15, skip: 0.04, decoy_hit: 0.08, dodge_miss: 0.05, seed: 0 }),
    ("good", Bot::GOOD),
    ("strong", Bot { sigma_ms: 18.0, bias_ms: 4.0, aim_sigma: 0.09, skip: 0.01, decoy_hit: 0.02, dodge_miss: 0.01, seed: 0 }),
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
}

/// The judge does not see the score, so one play gives both how the run
/// ends with health on and the accuracy of the whole chart.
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
    }
    t
}

pub fn append(out: &mut String) {
    let songs = charts();
    let _ = writeln!(out, "| level | player | heads and pips hit | accuracy | runs cleared | songs cleared at least once | median point of failure |\n| --- | --- | --- | --- | --- | --- | --- |");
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
            "| {:?} | {name} | {:.0}% | {:.0}% | {}/{runs} | {}/{} | {at} |",
            Difficulty::ALL[di],
            100.0 * sum(|t| t.hit) as f64 / sum(|t| t.all).max(1) as f64,
            100.0 * per.iter().map(|t| t.accuracy).sum::<f64>() / runs as f64,
            sum(|t| t.cleared),
            sum(|t| usize::from(t.cleared > 0)),
            songs.len()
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
