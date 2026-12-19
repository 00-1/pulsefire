//! The SLUG lesson's slugs (GAME_DESIGN §2 "Volleys", §7 lessons): one from
//! each side, with time to aim and nothing else to shoot while one flies.
//! After a hit, the retry sends them slower: four seconds of flight in
//! place of under three, and only one shot, after each slug.

use pulsefire_core::chart::Chart;
use pulsefire_core::obstacle::Obstacle;
use pulsefire_core::TempoMap;

use super::{BAR, BEAT};

/// (bearing, beat it arrives) of each slug, then its flight in beats.
const SLUGS: [(i8, u64); 2] = [(14, 6), (-14, 12)];
const FLIGHT: u64 = 4;
/// The retry after a hit: fired on beats 0 and 8, so no shot is due while
/// one is in the air.
const SLOW: [(i8, u64); 2] = [(14, 6), (-14, 14)];
const SLOW_FLIGHT: u64 = 6;
/// Beats of the retry's shots: one after each slug.
const SLOW_SHOTS: [u64; 2] = [7, 15];

pub(super) fn obstacles(start_bar: u64, slow: bool, tempo: &TempoMap, rate: u32, seated: bool) -> Vec<Obstacle> {
    let (slugs, flight) = if slow { (SLOW, SLOW_FLIGHT) } else { (SLUGS, FLIGHT) };
    slugs
        .into_iter()
        .map(|(az, beat)| Obstacle::slug(az, 12, start_bar * BAR + beat * BEAT, flight * BEAT, tempo, rate, seated))
        .collect()
}

/// The slow retry's shots: the lesson's pulse, moved to after each slug.
pub(super) fn retry(chart: &mut Chart, start_bar: u64) {
    chart.notes.truncate(SLOW_SHOTS.len());
    for (n, beat) in chart.notes.iter_mut().zip(SLOW_SHOTS) {
        n.tick = start_bar * BAR + beat * BEAT;
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use pulsefire_core::judge::{Arena, Judge};

    fn at_slug() -> Tutorial {
        let mut t = Tutorial::warm_up(later_bits([Stage::Slug]), None).unwrap();
        t.warm_up = false;
        t
    }

    fn score(hit: u32, passed: u32, shots: u32) -> ScoreState {
        let mut s = ScoreState::new(Difficulty::Easy, true);
        (s.obstacles_hit, s.obstacles_passed, s.perfect, s.miss) = (hit, passed, shots, 3 - shots.min(3));
        s
    }

    fn flights(t: &Tutorial, bar: u64, seated: bool) -> Vec<(i64, i64)> {
        t.obstacles(bar, 48_000, seated).iter().map(|o| (o.fired(48_000), o.frame)).collect()
    }

    #[test]
    fn a_hit_slows_the_retry_and_clears_the_shots_from_every_flight() {
        let mut t = at_slug();
        let first = flights(&t, 4, false);
        assert_eq!(t.finish(&score(1, 1, 3), 0.0), Verdict::Retry);
        for seated in [false, true] {
            let slow = flights(&t, 9, seated);
            assert_eq!(slow.len(), 2);
            for (k, &(fired, arrives)) in slow.iter().enumerate() {
                // A good second more to see it and aim than before.
                let (f0, a0) = first[k];
                assert!(arrives - fired >= a0 - f0 + 48_000, "{k}: {} vs {}", arrives - fired, a0 - f0);
                assert!(arrives - fired >= 4 * 48_000);
            }
            // Still one from each side.
            let sides: Vec<_> = t.obstacles(9, 48_000, seated).iter().map(|o| match o.kind {
                Kind::Slug { az, .. } => az.signum(),
                _ => panic!("{o:?}"),
            }).collect();
            assert_eq!(sides, [1, -1]);
            let c = t.chart(9);
            c.validate().unwrap();
            let judge = Judge::new(&c, 48_000, Arena { seated, ..Arena::default() });
            let shots: Vec<i64> = judge.targets().iter().map(|t| t.frame).collect();
            assert_eq!(shots.len(), 2, "one shot after each slug");
            for (&(fired, arrives), &shot) in slow.iter().zip(&shots) {
                assert!(shot > arrives, "the shot follows its slug");
                assert!(shots.iter().all(|&s| s < fired || s > arrives), "nothing due in flight");
            }
            let last = c.notes.iter().map(Note::end_tick).max().unwrap();
            assert!(last < (9 + Stage::Slug.bars()) * BAR, "fits the lesson's bars");
        }
        // A perfect slow retry passes.
        let mut s = perfect_score(&t.chart(9));
        (s.obstacles_passed, s.obstacles_hit) = (2, 0);
        assert!(passed(Stage::Slug, &s));
        assert_eq!(t.finish(&s, 1.0), Verdict::Done, "passed, and the last lesson here");
        assert_eq!(t.results, [true]);
    }

    #[test]
    fn a_retry_without_a_hit_keeps_the_lesson_as_it_was() {
        let mut t = at_slug();
        let (chart, slugs) = (t.chart(4), flights(&t, 4, false));
        // Both slugs dodged or shot, but no shot hit.
        assert_eq!(t.finish(&score(0, 2, 0), 0.0), Verdict::Retry);
        assert_eq!(flights(&t, 4, false), slugs);
        assert_eq!(t.chart(4).notes, chart.notes);
    }

    fn perfect_score(c: &Chart) -> ScoreState {
        let j = Judge::new(c, 48_000, Arena::default());
        let mut s = ScoreState::new(c.difficulty, true);
        for o in j.perfect_outcomes() {
            s.apply(&o);
        }
        s
    }
}
