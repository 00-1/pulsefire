//! Three goals per chart beside the stars (GAME_DESIGN §7 "Missions"): an
//! icon and a number each, kept once reached.

use crate::icon::Icon;
use crate::profile::Profile;
use crate::progress::{ChartStats, RunResult};

pub const PER_CHART: usize = 3;

/// Share of a chart's judged hits (taps, heads, pips; a twin once) that the
/// combo and the Perfects must reach, percent.
const COMBO_PCT: u32 = 50;
const PERFECT_PCT: u32 = 75;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    /// Longest combo of at least this.
    Combo(u32),
    /// At least this many Perfects.
    Perfect(u32),
    /// No mine shot.
    NoMines,
    /// No shot that met nothing.
    NoStrays,
}

/// The goals of one chart. Their order is that of the bits in the profile.
pub fn goals(song: &str, st: &ChartStats) -> [Goal; PER_CHART] {
    // Down to a round number; a chart of a few notes still asks for one.
    let share = |pct: u32| {
        let n = st.hits * pct / 100;
        if n >= 20 { n / 10 * 10 } else { n.max(1) }
    };
    // By song, so that neighbours in the list differ.
    let odd = song.bytes().fold(0u8, |a, b| a ^ b) & 1 == 1;
    let clean = if st.mines > 0 && odd { Goal::NoMines } else { Goal::NoStrays };
    [Goal::Combo(share(COMBO_PCT)), Goal::Perfect(share(PERFECT_PCT)), clean]
}

impl Goal {
    pub fn icon(self) -> Icon {
        match self {
            Goal::Combo(_) => Icon::Chain,
            Goal::Perfect(_) => Icon::Target,
            Goal::NoMines => Icon::Mine,
            Goal::NoStrays => Icon::Stray,
        }
    }
    /// The number to reach, or 0 for what must not happen.
    pub fn number(self) -> u32 {
        match self {
            Goal::Combo(n) | Goal::Perfect(n) => n,
            Goal::NoMines | Goal::NoStrays => 0,
        }
    }
    /// The run's own number for this goal.
    pub fn reached(self, r: &RunResult) -> u32 {
        match self {
            Goal::Combo(_) => r.max_combo,
            Goal::Perfect(_) => r.counts[0],
            Goal::NoMines => r.counts[4],
            Goal::NoStrays => r.counts[5],
        }
    }
    pub fn met(self, r: &RunResult) -> bool {
        match self {
            Goal::Combo(n) | Goal::Perfect(n) => self.reached(r) >= n,
            Goal::NoMines | Goal::NoStrays => self.reached(r) == 0,
        }
    }
}

impl Goal {
    /// Missed by so little that another try could do it: nine tenths of the
    /// number, or three slips.
    pub fn close(self, r: &RunResult) -> bool {
        match self {
            Goal::Combo(n) | Goal::Perfect(n) => self.reached(r) * 10 >= n * 9,
            Goal::NoMines | Goal::NoStrays => self.reached(r) <= 3,
        }
    }
}

/// Missions count on the same runs as medals: full-tempo clears without
/// No-Fail or aim assist, with any modifier.
pub fn counts(r: &RunResult) -> bool {
    r.cleared() && !r.flagged() && r.speed_pct == 100
}

/// Keep the goals this run met; returns the bits that are new.
pub fn record(p: &mut Profile, song: &str, r: &RunResult, st: &ChartStats) -> u8 {
    if !counts(r) || st.hits == 0 {
        return 0;
    }
    let met = goals(song, st).iter().enumerate().fold(0, |b, (i, g)| b | u8::from(g.met(r)) << i);
    p.add_missions(song, r.difficulty, met)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::tests::run;
    use pulsefire_core::chart::{Difficulty, Hand};
    use pulsefire_core::judge::{Arena, Judge};
    use pulsefire_core::score::{Grade, ScoreState};

    fn stats(hits: u32, mines: u32) -> ChartStats {
        ChartStats { notes: hits, hits, mines, nps: 2.0, level: 3 }
    }

    /// On every chart, for two hands and either one, a flawless run meets
    /// all three, and the numbers ask for a real share of the song.
    #[test]
    fn a_flawless_run_meets_every_mission_of_every_chart() {
        std::thread::scope(|s| {
            for (i, spec) in pulsefire_audio::song::CATALOGUE.iter().enumerate().filter(|(_, s)| !s.tutorial) {
                s.spawn(move || {
                    let song = pulsefire_audio::song::Song::generate(*spec);
                    for d in Difficulty::ALL {
                        let full = song.chart(d);
                        for chart in [full.one_handed(Hand::Left), full.one_handed(Hand::Right), full] {
                            let mut score = ScoreState::new(d, false);
                            for o in Judge::new(&chart, 48_000, Arena::default()).perfect_outcomes() {
                                score.apply(&o);
                            }
                            let st = ChartStats::of(&chart);
                            assert_eq!(st.hits, score.perfect, "{} {d:?}", spec.id);
                            let r = RunResult::from_score(i, d, 1, &score, 48_000);
                            let mut p = Profile::default();
                            assert_eq!(record(&mut p, spec.id, &r, &st), 0b111, "{} {d:?}", spec.id);
                            assert!(goals(spec.id, &st)[0].number() >= 20, "{} {d:?}", spec.id);
                        }
                    }
                });
            }
        });
    }

    #[test]
    fn missions_add_up_over_runs_and_only_plain_clears_count() {
        let st = stats(200, 0);
        assert_eq!(goals("a", &st), [Goal::Combo(100), Goal::Perfect(150), Goal::NoStrays]);
        let base = RunResult { max_combo: 99, counts: [149, 0, 0, 1, 0, 1], ..run(1, Difficulty::Hard, Grade::B, 9_000, false) };
        let mut p = Profile::default();
        assert_eq!(record(&mut p, "a", &base, &st), 0);
        assert!(p.missions.is_empty(), "nothing to save");
        let combo = RunResult { max_combo: 100, ..base.clone() };
        for r in [
            RunResult { grade: Grade::F, ..combo.clone() },
            RunResult { no_fail: true, ..combo.clone() },
            RunResult { assist: true, ..combo.clone() },
            RunResult { speed_pct: 90, ..combo.clone() },
        ] {
            assert_eq!(record(&mut p, "a", &r, &st), 0);
        }
        assert_eq!(record(&mut p, "a", &combo, &st), 0b001);
        let clean = RunResult { counts: [150, 0, 0, 1, 0, 0], ..combo.clone() };
        assert_eq!(record(&mut p, "a", &clean, &st), 0b110, "only the new ones");
        assert_eq!(record(&mut p, "a", &clean, &st), 0);
        assert_eq!((p.missions("a", Difficulty::Hard), p.missions("a", Difficulty::Easy)), (0b111, 0));
        assert_eq!(p.total_missions(), 3);
    }

    #[test]
    fn mines_are_asked_about_only_where_there_are_any() {
        // `a` is odd, `c` too, `b` even.
        assert_eq!(goals("a", &stats(200, 3))[2], Goal::NoMines);
        assert_eq!(goals("a", &stats(200, 0))[2], Goal::NoStrays);
        assert_eq!(goals("b", &stats(200, 3))[2], Goal::NoStrays);
        assert_eq!(goals("b", &stats(3, 0))[..2], [Goal::Combo(1), Goal::Perfect(2)]);
    }
}
