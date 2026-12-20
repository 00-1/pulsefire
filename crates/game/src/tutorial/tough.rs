//! The TOUGH lesson's retry follows what the try before it missed
//! (GAME_DESIGN §7, lesson 6), as the HOLD and TWIN retries do. The host
//! hands over the attempt's judge ([`super::Tutorial::review`]) before
//! [`super::Tutorial::finish`]; its targets say which of the three skills
//! slipped:
//!
//! - **Plates** (a follow-up hit on an armoured one was missed): both
//!   armoured targets wait at the same cell, so only the extra pulls are new.
//! - **Shards**: both splitters cross the same way, right to left, and
//!   their shards land half as far, a turn of the wrist instead of a swing.
//! - **Weak spots**: every shield stands on the right, so the diamond is
//!   always on the steel's left, and as the three step leftwards the next
//!   diamond never comes in behind the last one's shield.
//!
//! Only what slipped changes: notes, beats, ids, kinds and the pass rule
//! stay. With no review, or misses only on first hits, the retry eases
//! plates and shards, as it did before it looked.

use pulsefire_core::chart::{Hand, Shape};
use pulsefire_core::judge::{Form, Judge, Judgement, TargetState};
use pulsefire_core::Note;

/// Missed hits per skill in one TOUGH attempt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Misses {
    /// Follow-up hits on armoured targets (not the first).
    pub plates: u8,
    pub shards: u8,
    /// Weak spots of shielded targets.
    pub spots: u8,
}

/// Before a review, or when only first hits were missed.
const UNKNOWN: Misses = Misses { plates: 1, shards: 1, spots: 0 };

/// Half a cell each side instead of one.
const SHARD_SPREAD: f32 = 0.5;

impl Misses {
    /// Counts the attempt's missed targets by skill. Runs once per attempt.
    pub(super) fn of(judge: &Judge) -> Misses {
        let mut m = Misses::default();
        for (i, t) in judge.targets().iter().enumerate() {
            if judge.state(i) != TargetState::Done(Judgement::Miss) {
                continue;
            }
            let count = match t.form {
                Form::Armour { .. } if t.sub > 0 => &mut m.plates,
                Form::Shard { .. } => &mut m.shards,
                Form::Guard { .. } => &mut m.spots,
                _ => continue,
            };
            *count = count.saturating_add(1);
        }
        m
    }
}

/// Eases the retry's `notes` for what `missed` lost.
pub(super) fn retry(notes: &mut [Note], missed: Option<Misses>) {
    let m = missed.filter(|&m| m != Misses::default()).unwrap_or(UNKNOWN);
    for note in notes {
        match &mut note.shape {
            // Practise the extra trigger pulls without changing aim. Keep
            // the rows distinct from the splitters as they approach.
            Shape::Armour { .. } if m.plates > 0 => (note.col, note.row) = (3, 3.0),
            // Left-first, so both crossings finish on the first guard's side.
            Shape::Split { dir, .. } if m.shards > 0 => dir.0 = -SHARD_SPREAD,
            Shape::Guard { side } if m.spots > 0 => *side = Hand::Right,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;
    use pulsefire_core::geom::Ray;
    use pulsefire_core::judge::{Arena, Shot};

    /// Plays `chart` perfectly but for targets `skip` picks. Returns the
    /// judge, the score and the attempt's misses.
    fn play(chart: &Chart, solo: Option<Hand>, seated: bool, skip: impl Fn(Form, u8) -> bool) -> (ScoreState, Misses) {
        let arena = Arena { seated, ..Arena::default() };
        let mut judge = Judge::new(chart, 48_000, arena);
        let mut shots = Vec::new();
        for t in judge.targets() {
            if skip(t.form, t.sub) {
                continue;
            }
            let hand = solo.unwrap_or(if t.az < 0.0 { Hand::Left } else { Hand::Right });
            let x = if hand == Hand::Left { -0.2 } else { 0.2 };
            let origin = arena.head + v3(x, -0.3, -0.3);
            let dir = judge.position(t, t.frame) - origin;
            shots.push(Shot { frame: t.frame, hand, ray: Ray { origin, dir } });
        }
        let mut out = Vec::new();
        judge.update(&shots, judge.last_frame() + 48_000, &mut out);
        let mut score = ScoreState::new(chart.difficulty, true);
        for o in &out {
            score.apply(o);
        }
        (score, Misses::of(&judge))
    }

    fn at_tough(solo: Option<Hand>) -> Tutorial {
        let mut tut = Tutorial::new(true);
        if let Some(hand) = solo {
            tut = tut.one_handed(hand);
        }
        while tut.stage() != Stage::Tough {
            let chart = tut.chart(1);
            tut.finish(&play(&chart, solo, false, |_, _| false).0, 0.0);
        }
        tut
    }

    /// Picks the targets a test player leaves alone.
    type Skip = fn(Form, u8) -> bool;

    fn plates(f: Form, sub: u8) -> bool {
        matches!(f, Form::Armour { .. }) && sub > 0
    }
    fn shards(f: Form, _: u8) -> bool {
        matches!(f, Form::Shard { .. })
    }
    fn spots(f: Form, _: u8) -> bool {
        matches!(f, Form::Guard { .. })
    }

    #[test]
    fn the_judge_tells_plates_shards_and_spots_apart() {
        for seated in [false, true] {
            for solo in [None, Some(Hand::Left), Some(Hand::Right)] {
                let chart = at_tough(solo).chart(20);
                let cases: [(Skip, Misses); 4] = [
                    (|_, _| false, Misses::default()),
                    (plates, Misses { plates: 3, ..Misses::default() }),
                    (shards, Misses { shards: 4, ..Misses::default() }),
                    (spots, Misses { spots: 3, ..Misses::default() }),
                ];
                for (skip, want) in cases {
                    assert_eq!(play(&chart, solo, seated, skip).1, want, "{solo:?} seated {seated}");
                }
                // First hits on armour and splitters are none of the three.
                let heads = play(&chart, solo, seated, |f, sub| matches!(f, Form::Armour { .. } | Form::Splitter) && sub == 0);
                assert!(heads.0.miss >= 4);
                assert_eq!(heads.1, Misses::default());
            }
        }
    }

    /// (armour cells, splitter directions, guard sides) of a chart.
    type Layout = (Vec<(u8, f32)>, Vec<(f32, f32)>, Vec<Hand>);
    fn layout(chart: &Chart) -> Layout {
        let mut l: Layout = Default::default();
        for n in &chart.notes {
            match n.shape {
                Shape::Armour { .. } => l.0.push((n.col, n.row)),
                Shape::Split { dir, .. } => l.1.push(dir),
                Shape::Guard { side } => l.2.push(side),
                _ => {}
            }
        }
        l
    }

    /// Both crossings right to left, half as wide (1 HAND narrows both).
    fn halved(dirs: &[(f32, f32)]) -> Vec<(f32, f32)> {
        dirs.iter().map(|d| (-SHARD_SPREAD * d.0.abs(), d.1)).collect()
    }

    #[test]
    fn the_retry_eases_only_what_slipped() {
        let combos: [&[Skip]; 6] =
            [&[plates], &[shards], &[spots], &[plates, spots], &[shards, spots], &[plates, shards, spots]];
        for seated in [false, true] {
            for solo in [None, Some(Hand::Left), Some(Hand::Right)] {
                let fresh = at_tough(solo);
                let first = fresh.chart(20);
                let base = layout(&first);
                for skips in combos {
                    let mut tut = fresh.clone();
                    let (score, misses) = play(&first, solo, seated, |f, s| skips.iter().any(|k| k(f, s)));
                    tut.review_misses(misses);
                    assert_eq!(tut.finish(&score, 0.0), Verdict::Retry);
                    let chart = tut.chart(26);
                    chart.validate().unwrap();
                    let again = layout(&chart);
                    let has = |k: Skip| skips.iter().any(|&s| s as usize == k as usize);
                    assert_eq!(again.0 == vec![(3, 3.0); 2], has(plates), "{solo:?}");
                    assert_eq!(again.0 == base.0, !has(plates));
                    assert_eq!(again.1 == halved(&base.1), has(shards));
                    assert_eq!(again.1 == base.1, !has(shards));
                    assert_eq!(again.2 == vec![Hand::Right; 3], has(spots));
                    assert_eq!(again.2 == base.2, !has(spots));
                    // Same beats, kinds and ids; only places and sides move.
                    let moved = tut.chart(20);
                    for (a, b) in first.notes.iter().zip(&moved.notes) {
                        assert_eq!((a.id, a.tick, a.kind, std::mem::discriminant(&a.shape)), (b.id, b.tick, b.kind, std::mem::discriminant(&b.shape)));
                    }
                    assert_eq!(first.notes.len(), moved.notes.len());
                    // Still fourteen shots, and a clean one passes.
                    let (clean, none) = play(&chart, solo, seated, |_, _| false);
                    assert_eq!((clean.perfect, none), (14, Misses::default()));
                    assert!(passed(Stage::Tough, &clean));
                }
            }
        }
    }

    #[test]
    fn without_a_review_the_retry_eases_plates_and_shards_as_before() {
        for solo in [None, Some(Hand::Left)] {
            let mut tut = at_tough(solo);
            let base = layout(&tut.chart(20));
            let idle = ScoreState::new(Difficulty::Easy, true);
            assert_eq!(tut.finish(&idle, 0.0), Verdict::Retry);
            let again = layout(&tut.chart(26));
            assert_eq!(again, (vec![(3, 3.0); 2], halved(&base.1), base.2.clone()));
            // A review only counts for the try it was made in.
            let mut reviewed = at_tough(solo);
            reviewed.review_misses(Misses { spots: 1, ..Misses::default() });
            reviewed.finish(&idle, 0.0);
            assert_eq!(layout(&reviewed.chart(26)).2, vec![Hand::Right; 3]);
            reviewed.finish(&idle, 0.0);
            assert_eq!(layout(&reviewed.chart(32)).0, vec![(3, 3.0); 2], "an unreviewed try eases as before");
        }
    }

    #[test]
    fn a_review_outside_tough_changes_nothing() {
        let mut tut = Tutorial::new(true);
        let idle = ScoreState::new(Difficulty::Easy, true);
        tut.review_misses(Misses { plates: 3, shards: 4, spots: 3 });
        assert_eq!(tut.finish(&idle, 0.0), Verdict::Retry);
        while tut.stage() != Stage::Tough {
            tut.finish(&idle, 0.0);
        }
        tut.finish(&idle, 0.0);
        assert_eq!(layout(&tut.chart(26)).2, layout(&stage_chart(Stage::Tough, 26)).2, "the PULSE review was not kept");
    }

    #[test]
    fn the_first_launch_armour_retry_is_unchanged() {
        let mut tut = Tutorial::first(true);
        let idle = ScoreState::new(Difficulty::Easy, true);
        while tut.stage() != Stage::Tough {
            tut.finish(&idle, 0.0);
        }
        let chart = tut.chart(20);
        let (score, misses) = play(&chart, None, false, plates);
        assert_eq!(misses, Misses { plates: 4, ..Misses::default() });
        tut.review_misses(misses);
        assert_eq!(tut.finish(&score, 0.0), Verdict::Retry);
        assert_eq!(layout(&tut.chart(26)).0, vec![(3, 3.0); 4]);
    }
}
