//! MIX after a BURST, TOUGH or MINE lesson that ran out of tries
//! (GAME_DESIGN §7): the mixed run keeps every note, beat and id, but eases
//! the one thing that lesson could not get across, as it already does for
//! HOLD and TWIN.
//!
//! - BURST: each sweep crosses two cells at most, as on the lesson's
//!   retries, so its pips keep their beats but ask for a slower swing.
//! - TOUGH: a splitter's two shards land half as far from it, so they are
//!   shot with a small turn of the wrist instead of a swing across.
//! - MINE: each mine keeps its beat but stands at the edge of the grid,
//!   well clear of every shot a bar either side. The player learns to
//!   leave it where it is before having to break the cadence for it.

use pulsefire_core::chart::{NoteKind, Shape};
use pulsefire_core::Note;

use super::{Stage, BAR, BEAT};

/// Most cells a sweep crosses after BURST ran out: the lesson's retry span.
pub(super) const SWEEP_CELLS: f32 = 2.0;

/// (beat in the MIX, cell) of each mine when they stand apart.
pub(super) const APART: [(u64, (u8, f32)); 3] = [(7, (0, 1.0)), (19, (0, 4.0)), (37, (6, 1.0))];

/// Eases the MIX attempt that starts at `start_bar` for the lessons that
/// `missed` says ran out of tries.
pub(super) fn revisit(notes: &mut [Note], start_bar: u64, missed: impl Fn(Stage) -> bool) {
    let (bursts, tough, mines) = (missed(Stage::Bursts), missed(Stage::Tough), missed(Stage::Mines));
    for note in notes {
        match &mut note.shape {
            Shape::Burst { n, dir, .. } if bursts => {
                let span = f32::from(*n) * dir.0.hypot(dir.1);
                if span > SWEEP_CELLS {
                    let k = SWEEP_CELLS / span;
                    *dir = (dir.0 * k, dir.1 * k);
                }
            }
            Shape::Split { dir, .. } if tough => *dir = (dir.0 / 2.0, dir.1 / 2.0),
            _ if mines && note.kind == NoteKind::Mine => {
                let beat = (note.tick - start_bar * BAR) / BEAT;
                if let Some(&(_, (col, row))) = APART.iter().find(|(b, _)| *b == beat) {
                    (note.col, note.row) = (col, row);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::{APART, SWEEP_CELLS};
    use pulsefire_core::judge::{Arena, Judge};

    const START: u64 = 57;

    fn perfect(c: &Chart) -> ScoreState {
        let mut s = ScoreState::new(c.difficulty, true);
        for o in Judge::new(c, 48_000, Arena::default()).perfect_outcomes() {
            s.apply(&o);
        }
        s
    }

    /// The full tutorial up to MIX, running the `failed` lessons out of tries.
    fn to_mix(hand: Option<Hand>, failed: &[Stage]) -> Tutorial {
        let mut tut = Tutorial::new(true);
        if let Some(h) = hand {
            tut = tut.one_handed(h);
        }
        let idle = ScoreState::new(Difficulty::Easy, true);
        while tut.stage() != Stage::Mix {
            if failed.contains(&tut.stage()) {
                for v in [Verdict::Retry, Verdict::Retry, Verdict::MovedOn] {
                    assert_eq!(tut.finish(&idle, 0.0), v);
                }
                continue;
            }
            let mut score = perfect(&tut.chart(1));
            score.overdrives = 1;
            score.obstacles_passed = if tut.stage() == Stage::Slug { 2 } else { 3 };
            assert_eq!(tut.finish(&score, 0.0), Verdict::Passed);
        }
        tut
    }

    /// Every cell a note asks the gun to point at.
    fn cells(n: &Note) -> Vec<(f32, f32)> {
        match n.shape {
            Shape::Twin { col2, row2 } => vec![(f32::from(n.col), n.row), (f32::from(col2), row2)],
            Shape::Hold { path, len, .. } => path[..usize::from(len)].to_vec(),
            _ => (0..=n.pips().0).map(|k| n.pip_cell(k)).collect(),
        }
    }

    /// The nearest shot, in cells, to each mine, a bar either side.
    fn clearance(chart: &Chart) -> Vec<f32> {
        let mines = chart.notes.iter().filter(|n| n.kind == NoteKind::Mine);
        mines
            .map(|m| {
                chart.notes.iter()
                    .filter(|n| n.kind != NoteKind::Mine && n.tick <= m.tick + BAR && n.end_tick() + BAR >= m.tick)
                    .flat_map(cells)
                    .map(|(c, r)| (c - f32::from(m.col)).hypot(r - m.row))
                    .fold(f32::INFINITY, f32::min)
            })
            .collect()
    }

    #[test]
    fn mix_eases_only_the_tough_and_mine_lessons_that_ran_out() {
        for hand in [None, Some(Hand::Left), Some(Hand::Right)] {
            for (tough, mines) in [(false, false), (true, false), (false, true), (true, true)] {
                let failed: Vec<_> = [(tough, Stage::Tough), (mines, Stage::Mines)].into_iter().filter(|f| f.0).map(|f| f.1).collect();
                let tut = to_mix(hand, &failed);
                let chart = tut.chart(START);
                chart.validate().unwrap();
                let mut clean = tut.clone();
                clean.results.fill(true);
                let original = clean.chart(START);
                // Nothing is added, dropped or moved in time, also for 1 HAND.
                assert_eq!(chart.notes.len(), original.notes.len(), "{hand:?}");
                let mut splits = 0;
                for (a, b) in chart.notes.iter().zip(&original.notes) {
                    assert_eq!((a.id, a.tick, a.end_tick(), a.kind), (b.id, b.tick, b.end_tick(), b.kind));
                    match (a.shape, b.shape) {
                        (Shape::Split { dir, .. }, Shape::Split { dir: was, .. }) => {
                            splits += 1;
                            let k = if tough { 0.5 } else { 1.0 };
                            assert_eq!(dir, (was.0 * k, was.1 * k), "{hand:?}");
                            assert_eq!((a.col, a.row), (b.col, b.row));
                        }
                        _ if a.kind == NoteKind::Mine && mines => {
                            let beat = (a.tick - START * BAR) / BEAT;
                            assert!(APART.iter().any(|&(b, _)| b == beat), "{beat}");
                            assert_ne!((a.col, a.row), (b.col, b.row), "{hand:?} {beat}");
                        }
                        _ => assert_eq!(a, b),
                    }
                }
                assert_eq!(splits, 1, "{hand:?}");
                // Still a run that a perfect player finishes without a mine.
                let score = perfect(&chart);
                assert_eq!((score.perfect, score.mine_hit), (perfect(&original).perfect, 0));
                assert_eq!(tut.clone().finish(&score, 0.0), Verdict::Done);
            }
        }
    }

    #[test]
    fn mines_that_ran_out_stand_well_clear_of_the_shots_around_them() {
        for hand in [None, Some(Hand::Left), Some(Hand::Right)] {
            let eased = clearance(&to_mix(hand, &[Stage::Mines]).chart(START));
            let plain = clearance(&to_mix(hand, &[]).chart(START));
            assert_eq!(eased.len(), APART.len());
            // Songs keep shots 0.75 cells off a mine (MINE_CELLS in the
            // charter): twice that two hands wide, a whole cell in the
            // narrowed lanes of 1 HAND.
            let least = if hand.is_some() { 1.0 } else { 1.5 };
            for (now, was) in eased.iter().zip(&plain) {
                assert!(*now >= least && now > was, "{hand:?} {eased:?} {plain:?}");
            }
        }
    }

    /// Cells a sweep crosses from its head to its last pip.
    fn span(n: &Note) -> f32 {
        let (c0, r0) = n.pip_cell(0);
        let (c1, r1) = n.pip_cell(n.pips().0);
        (c1 - c0).hypot(r1 - r0)
    }

    #[test]
    fn mix_sweeps_cross_two_cells_after_bursts_ran_out() {
        for hand in [None, Some(Hand::Left), Some(Hand::Right)] {
            // With and without another lesson run out beside it.
            for others in [&[][..], &[Stage::Tough, Stage::Mines]] {
                let mut failed = others.to_vec();
                let plain = to_mix(hand, &failed).chart(START);
                failed.push(Stage::Bursts);
                let tut = to_mix(hand, &failed);
                let chart = tut.chart(START);
                chart.validate().unwrap();
                assert_eq!(chart.notes.len(), plain.notes.len());
                let width = if hand.is_some() { 0.6 } else { 1.0 };
                let mut shorter = 0;
                for (a, b) in chart.notes.iter().zip(&plain.notes) {
                    let (Shape::Burst { n, step, dir }, Shape::Burst { n: n0, step: s0, dir: d0 }) = (a.shape, b.shape) else {
                        assert_eq!(a, b, "{hand:?}");
                        continue;
                    };
                    // Same pips on the same beats from the same cell, the
                    // same way, never further than the lesson's retry.
                    assert_eq!((a.id, a.tick, a.end_tick(), a.col, a.row, n, step), (b.id, b.tick, b.end_tick(), b.col, b.row, n0, s0));
                    assert!(dir.0 * d0.0 >= 0.0 && dir.1 * d0.1 >= 0.0 && (dir.0 * d0.1 - dir.1 * d0.0).abs() < 1e-6);
                    assert!(span(a) <= SWEEP_CELLS * 1.0001, "{hand:?} {}", span(a));
                    if span(a) < span(b) - 1e-4 {
                        shorter += 1;
                        assert!((span(a) - SWEEP_CELLS * width).abs() < 1e-4, "{hand:?} {}", span(a));
                    } else {
                        assert_eq!(a, b);
                    }
                }
                // The two sideways sweeps, both hands ending them on the
                // centre column; the upward one already crossed two rows.
                assert_eq!(shorter, 2, "{hand:?}");
                if hand.is_none() {
                    let ends: Vec<_> = chart.notes.iter().filter(|n| matches!(n.shape, Shape::Burst { .. })).map(|n| n.pip_cell(n.pips().0).0).collect();
                    assert!(ends[..2].iter().all(|c| (c - 3.0).abs() < 1e-4), "{ends:?}");
                }
                let score = perfect(&chart);
                assert_eq!((score.perfect, score.mine_hit), (perfect(&plain).perfect, 0));
                assert_eq!(tut.clone().finish(&score, 0.0), Verdict::Done);
            }
        }
    }
}
