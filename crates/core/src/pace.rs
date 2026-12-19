//! Best pace: the live score difference against an earlier run of the same
//! chart. Points are filed under their target's frame, not the moment of the
//! hit, and both runs are compared only where every target is settled, so
//! hitting a note earlier or later than last time never flickers the number.

use crate::chart::Chart;
use crate::judge::Outcome;
use crate::replay::{Replay, ReplayError, FLAG_NO_FAIL, FLAG_ONE_LIFE};
use crate::score::ScoreState;

/// The points of a finished run by target frame, ascending.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaceLine {
    points: Vec<(i64, u64)>,
    total: u64,
}

impl PaceLine {
    /// Plays `replay` back against `chart`. Costs a whole run's judging:
    /// call it off the frame thread.
    pub fn of(replay: &Replay, chart: &Chart) -> Result<PaceLine, ReplayError> {
        let (_, outcomes) = replay.play_back(chart)?;
        Ok(Self::from_outcomes(replay, chart, &outcomes))
    }

    /// Build the comparison from the same verified run as Watch Best.
    pub fn verified(replay: &mut Replay, chart: &Chart, best: u64) -> Result<PaceLine, ReplayError> {
        let outcomes = replay.verify_best(chart, best)?;
        Ok(Self::from_outcomes(replay, chart, &outcomes))
    }

    fn from_outcomes(replay: &Replay, chart: &Chart, outcomes: &[Outcome]) -> PaceLine {
        let flags = replay.header.flags;
        let mut score = ScoreState::new(chart.difficulty, flags & FLAG_NO_FAIL != 0);
        score.one_life = flags & FLAG_ONE_LIFE != 0;
        let mut points = Vec::new();
        for o in outcomes {
            let before = score.score;
            score.apply(o);
            if score.score > before {
                points.push((o.target_frame, score.score - before));
            }
        }
        points.sort_unstable_by_key(|p| p.0);
        PaceLine { points, total: score.score }
    }

    /// The run's final score.
    pub fn total(&self) -> u64 {
        self.total
    }
}

/// A run in progress measured against a [`PaceLine`]. Allocation-free in
/// play (the pending list holds one judging window of hits).
#[derive(Clone, Debug)]
pub struct Pace {
    best: Option<PaceLine>,
    edge: i64,
    /// First point of `best` not yet counted.
    next: usize,
    best_sum: u64,
    /// This run's points whose targets are not settled yet.
    pending: Vec<(i64, u64)>,
    sum: u64,
    /// Frames after a target until no shot can change it any more.
    settle: i64,
    started: bool,
}

impl Pace {
    /// Allocates; [`Pace::join`] then starts the race without allocating.
    pub fn new(best: PaceLine) -> Pace {
        Pace { best: Some(best), ..Self::loading(0) }
    }

    /// Track live points from the first poll while a worker verifies the replay.
    pub fn loading(settle: i64) -> Pace {
        Pace { best: None, edge: i64::MIN, next: 0, best_sum: 0, pending: Vec::with_capacity(64), sum: 0, settle, started: false }
    }

    /// Catch the verified line up to the furthest comparison, even in a
    /// resume count-in. Keep live points inside the window pending.
    pub fn loaded(&mut self, best: PaceLine) {
        self.best = Some(best);
        self.next = 0;
        self.best_sum = 0;
        self.count_best();
    }

    /// Start measuring a run that has `score` points so far; its targets
    /// settle `settle` frames after their beat.
    pub fn join(mut self, settle: i64, score: u64) -> Pace {
        (self.settle, self.sum) = (settle, score);
        self
    }

    /// The final score of the run being raced.
    pub fn best_total(&self) -> u64 {
        self.best.as_ref().map_or(0, PaceLine::total)
    }

    /// This run scored `points` with outcome `o`.
    pub fn scored(&mut self, o: &Outcome, points: u64) {
        if points > 0 {
            self.pending.push((o.target_frame, points));
        }
    }

    /// Count everything settled at song frame `now`.
    pub fn advance(&mut self, now: i64) {
        self.edge = self.edge.max(now - self.settle);
        self.count_best();
        let edge = self.edge;
        let (sum, started) = (&mut self.sum, &mut self.started);
        self.pending.retain(|&(f, p)| {
            if f <= edge {
                *sum += p;
                *started = true;
            }
            f > edge
        });
    }

    fn count_best(&mut self) {
        let Some(best) = &self.best else { return };
        while let Some(&(_, p)) = best.points.get(self.next).filter(|p| p.0 <= self.edge) {
            self.best_sum += p;
            self.next += 1;
            self.started = true;
        }
    }

    /// Points ahead of (positive) or behind the best run at the same place
    /// in the song; None until either run has scored.
    pub fn delta(&self) -> Option<i64> {
        (self.started && self.best.is_some()).then(|| self.sum as i64 - self.best_sum as i64)
    }

    /// The best run's final score is already beaten.
    pub fn beaten(&self) -> bool {
        self.best.as_ref().is_some_and(|best| self.sum > best.total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Difficulty, Note, NoteKind};
    use crate::geom::{Ray, Vec3};
    use crate::judge::{Arena, Input, InputKind, Judge, Judgement, Part};
    use crate::tempo::TempoMap;

    const RATE: u32 = 48_000;

    fn chart() -> Chart {
        Chart {
            song: "t".into(),
            title: "t".into(),
            difficulty: Difficulty::Normal,
            seed: 1,
            tempo: TempoMap::constant(120_000),
            lead: None,
            windows_ms: None,
            radius: None,
            notes: (0..24).map(|i| Note::tap(i + 1, 480 * u64::from(i + 1), NoteKind::Any, 3, 2.0)).collect(),
            obstacles: Vec::new(),
        }
    }

    /// A run hitting every target in `hits`, `late` frames after its beat.
    fn run(chart: &Chart, hits: impl Fn(usize) -> bool, late: i64) -> Replay {
        let arena = Arena::default();
        let judge = Judge::new(chart, RATE, arena);
        let mut r = Replay::new(chart, RATE, &arena, true);
        for (i, t) in judge.targets().iter().enumerate().filter(|(i, _)| hits(*i)) {
            let hand = if i % 2 == 0 { crate::chart::Hand::Left } else { crate::chart::Hand::Right };
            let p = judge.position(t, t.frame);
            let o = arena.head;
            let ray = Ray { origin: o, dir: Vec3 { x: p.x - o.x, y: p.y - o.y, z: p.z - o.z }.norm() };
            r.record(&[
                Input { frame: t.frame + late, hand, kind: InputKind::Press, ray },
                Input { frame: t.frame + late + 2_000, hand, kind: InputKind::Release, ray },
            ]);
        }
        r
    }

    /// Plays `live` against `best`; the delta after every 10 ms.
    fn race(chart: &Chart, live: &Replay, best: &Replay) -> (Vec<i64>, Pace) {
        let (_, outcomes) = live.play_back(chart).unwrap();
        let mut pace = Pace::new(PaceLine::of(best, chart).unwrap()).join(10_000, 0);
        let mut score = ScoreState::new(chart.difficulty, true);
        let (mut i, mut seen) = (0, Vec::new());
        for now in (0..RATE as i64 * 16).step_by(480) {
            while i < outcomes.len() && outcomes[i].frame <= now {
                let before = score.score;
                score.apply(&outcomes[i]);
                pace.scored(&outcomes[i], score.score - before);
                i += 1;
            }
            pace.advance(now);
            seen.extend(pace.delta());
        }
        (seen, pace)
    }

    #[test]
    fn the_same_grades_at_other_moments_never_flicker() {
        let c = chart();
        let (seen, pace) = race(&c, &run(&c, |_| true, 900), &run(&c, |_| true, -900));
        assert!(!seen.is_empty() && seen.iter().all(|&d| d == 0), "{seen:?}");
        assert!(!pace.beaten(), "a tie is not a new best");
    }

    #[test]
    fn twin_points_settle_on_the_beat_even_when_the_first_half_is_worse() {
        let c = Chart::parse("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\ntwin 480 1 - b2,f2").unwrap();
        let mut together = run(&c, |_| true, 0);
        together.inputs.sort_by_key(|e| e.frame);
        let mut apart = together.clone();
        for e in &mut apart.inputs {
            e.frame += if e.hand == crate::chart::Hand::Left { -30 * 48 } else { 10 * 48 };
        }
        apart.inputs.sort_by_key(|e| e.frame);
        for (live, best) in [(&apart, &together), (&together, &apart)] {
            let (seen, pace) = race(&c, live, best);
            assert_eq!(pace.best_total(), 450, "a Perfect through both middles");
            assert!(!seen.is_empty() && seen.iter().all(|&delta| delta == 0), "pace flickered by {:?}", seen.iter().find(|&&d| d != 0));
        }
    }

    #[test]
    fn a_miss_falls_behind_and_the_end_matches_both_scores() {
        let c = chart();
        let (full, holed) = (run(&c, |_| true, 0), run(&c, |i| i != 12, 0));
        let total = |r: &Replay| r.play_back(&c).unwrap().0.score as i64;
        assert_eq!(PaceLine::of(&full, &c).unwrap().total() as i64, total(&full));
        let (seen, pace) = race(&c, &holed, &full);
        assert_eq!((seen[0], *seen.last().unwrap()), (0, total(&holed) - total(&full)));
        assert!(*seen.last().unwrap() < 0 && !pace.beaten());
        let (seen, pace) = race(&c, &full, &holed);
        assert_eq!(*seen.last().unwrap(), total(&full) - total(&holed));
        assert!(pace.beaten());
    }

    #[test]
    fn loading_across_a_rewind_keeps_early_points_pending() {
        let c = chart();
        let replay = run(&c, |_| true, -900);
        let line = PaceLine::of(&replay, &c).unwrap();
        let (_, out) = replay.play_back(&c).unwrap();
        for step in [400, 667, 12_000] {
            let mut pace = Pace::loading(10_000);
            let mut score = ScoreState::new(c.difficulty, true);
            let mut hits = out.iter().peekable();
            for now in (0..=600_000).step_by(step) {
                while let Some(o) = hits.next_if(|o| o.frame <= now) {
                    let before = score.score;
                    score.apply(o);
                    pace.scored(o, score.score - before);
                }
                pace.advance(now);
                if now < 48_000 {
                    assert_eq!(pace.delta(), None);
                    continue;
                }
                if now < 48_000 + step as i64 {
                    pace.advance(0);
                    pace.loaded(line.clone());
                }
                assert_eq!(pace.delta(), Some(0), "step {step}, frame {now}");
            }
        }
    }

    #[test]
    fn joining_late_still_ends_on_the_true_difference() {
        let c = chart();
        let best = PaceLine::of(&run(&c, |i| i != 3, 0), &c).unwrap();
        let mut pace = Pace::new(best.clone()).join(10_000, 5_000);
        assert_eq!(pace.delta(), None, "nothing to show before the first target");
        let hit = Outcome { note_id: Some(9), judgement: Judgement::Perfect, error: 100, hand: None, frame: 200_100, target_frame: 200_000, pos: Vec3::ZERO, part: Part::Note, bullseye: false };
        pace.scored(&hit, 300);
        pace.advance(200_000);
        assert!(pace.delta().unwrap() > 0);
        pace.advance(i64::from(RATE) * 60);
        assert_eq!(pace.delta(), Some(5_300 - best.total() as i64));
    }
}
