//! The boss in MIX (GAME_DESIGN §2 "Boss", §7): every song's last drop
//! ends on a giant that throws the targets and wears down as they are hit,
//! but no lesson showed one. MIX now ends on it, so the first one a player
//! meets is in the tutorial: it rises behind the last bars with its growl,
//! throws their targets, sheds plates as they are hit and bursts on the last
//! one, or gets away. Drawing and sound only, as in songs: no note, judging
//! or pass rule changes, and MIX always passes.
//!
//! The full MIX fights from its second sweep to the end, through the armour,
//! the splitter and the last hold. The first launch's shorter MIX fights its
//! last four bars, through the armour and the turning hold. Either way there
//! are enough targets for a fight (`quest/src/boss.rs` needs six), two hands
//! or 1 HAND.

use std::ops::Range;

use super::{BAR, BEAT};

/// Beats of the full MIX the boss is out for: the last five bars.
pub(super) const FULL: Range<u64> = 28..48;
/// Beats of the first launch's MIX: its last four bars.
pub(super) const FIRST: Range<u64> = 16..32;

/// Ticks of the MIX starting at `start_bar` whose targets the boss throws.
pub(super) fn ticks(start_bar: u64, first: bool) -> Range<u64> {
    let beats = if first { FIRST } else { FULL };
    let at = |beat: u64| start_bar * BAR + beat * BEAT;
    at(beats.start)..at(beats.end)
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::{Range, FIRST, FULL};
    use pulsefire_core::judge::{Arena, Judge, Role};

    const START: u64 = 57;
    const RATE: u32 = 48_000;

    /// The tutorial at its MIX, with the `failed` lessons out of tries.
    fn at_mix(first: bool, hand: Option<Hand>, failed: &[Stage]) -> Tutorial {
        let mut t = if first { Tutorial::first(true) } else { Tutorial::new(true) };
        if let Some(h) = hand {
            t = t.one_handed(h);
        }
        while t.stage() != Stage::Mix {
            t.results.push(!failed.contains(&t.stage()));
            t.stage += 1;
        }
        t
    }

    /// Targets the boss would count in `ticks`, as the app does: no mines,
    /// and a twin is one.
    fn fight(chart: &Chart, ticks: &Range<u64>) -> usize {
        let judge = Judge::new(chart, RATE, Arena::default());
        let (from, to) = (chart.tempo.tick_to_frame(ticks.start, RATE), chart.tempo.tick_to_frame(ticks.end, RATE));
        let ours = judge.targets().iter().filter(|g| g.kind != NoteKind::Mine && (from..to).contains(&g.frame));
        ours.filter(|g| !matches!(g.role, Role::TwinHalf { .. }) || g.sub == 0).count()
    }

    #[test]
    fn mix_ends_on_a_boss_with_a_fight_whatever_ran_out() {
        let failures: [&[Stage]; 4] = [&[], &[Stage::Bursts, Stage::Tough], &[Stage::Holds, Stage::Twins], &[Stage::Mines, Stage::Overdrive]];
        for first in [false, true] {
            for hand in [None, Some(Hand::Left), Some(Hand::Right)] {
                for failed in failures {
                    let t = at_mix(first, hand, failed);
                    let ticks = t.boss(START).expect("MIX has a boss");
                    let beats = if first { FIRST } else { FULL };
                    assert_eq!(ticks, START * BAR + beats.start * BEAT..START * BAR + beats.end * BEAT);
                    let chart = t.chart(START);
                    // It is out from at least two bars in to the attempt's
                    // last bar line, and the last note falls in its last bar.
                    let bars = if first { 8 } else { Stage::Mix.bars() };
                    assert!(beats.start >= 8 && beats.start % 4 == 0 && beats.end == bars * 4);
                    let last = chart.notes.iter().map(|n| n.tick).max().unwrap();
                    assert!((ticks.end - BAR..ticks.end).contains(&last));
                    let n = fight(&chart, &ticks);
                    assert!(n >= 6, "first={first} {hand:?} {failed:?}: {n} targets");
                }
            }
        }
    }

    #[test]
    fn only_mix_has_a_boss() {
        for t in [Tutorial::new(true), Tutorial::first(false)] {
            let mut t = t;
            while t.stage() != Stage::Mix {
                assert_eq!(t.boss(START), None, "{:?}", t.stage());
                t.results.push(true);
                t.stage += 1;
            }
            assert!(t.boss(START).is_some());
        }
        // Lessons before a song never reach MIX.
        let mut w = Tutorial::warm_up(later_bits(LATER), None).unwrap();
        while !w.done() {
            assert_eq!(w.boss(START), None, "{:?}", w.stage());
            w.results.push(true);
            w.stage += 1;
        }
    }
}
