//! Swoops in MIX (GAME_DESIGN §2 "Swoops", §7): in every song's drops the
//! targets wheel in from 10° to the side, one bar's from the left and the
//! next bar's from the right, and the halves of a twin open. No lesson
//! showed it, so a player met it cold in a first drop. MIX now swoops in the
//! bars just before its boss rises, as a song's drops come before its last:
//! plain bars first (in the full MIX), then a swoop, then the fight. Drawing only, as in
//! songs: no note, judging or pass rule changes, and MIX always passes.
//! Reduce Motion still keeps every target on its line.
//!
//! The full MIX swoops from its first sweep to its second (four bars: the
//! sweep and answers, the far twin, the L R taps and twin, the right hand's
//! hold). The first launch's shorter MIX has only eight bars: its first
//! half swoops (two bars of taps, the first hold, two more taps) and the boss
//! throws the rest. Either way targets come from both sides.

use std::ops::Range;

use super::{BAR, BEAT};

/// Beats of the full MIX whose targets swoop: up to the boss.
pub(super) const FULL: Range<u64> = 12..super::mix_boss::FULL.start;
/// Beats of the first launch's MIX: up to its boss.
pub(super) const FIRST: Range<u64> = 0..super::mix_boss::FIRST.start;

/// Ticks of the MIX starting at `start_bar` whose targets swoop.
pub(super) fn ticks(start_bar: u64, first: bool) -> Range<u64> {
    let beats = if first { FIRST } else { FULL };
    let at = |beat: u64| start_bar * BAR + beat * BEAT;
    at(beats.start)..at(beats.end)
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::{FIRST, FULL};
    use pulsefire_core::judge::{Arena, Judge, Role};

    const START: u64 = 57;
    const RATE: u32 = 48_000;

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

    #[test]
    fn mix_swoops_whole_bars_before_its_boss_with_a_target_from_each_side() {
        let failures: [&[Stage]; 4] = [&[], &[Stage::Bursts, Stage::Tough], &[Stage::Holds, Stage::Twins], &[Stage::Mines, Stage::Overdrive]];
        for first in [false, true] {
            for hand in [None, Some(Hand::Left), Some(Hand::Right)] {
                for failed in failures {
                    let t = at_mix(first, hand, failed);
                    let ticks = t.swoop(START).expect("MIX swoops");
                    let beats = if first { FIRST } else { FULL };
                    assert_eq!(ticks, START * BAR + beats.start * BEAT..START * BAR + beats.end * BEAT);
                    // Whole bars, and the boss takes over where the swoop ends.
                    assert!(beats.start % 4 == 0 && beats.end % 4 == 0 && beats.end > beats.start + 4);
                    assert_eq!(Some(ticks.end), t.boss(START).map(|b| b.start));
                    // Bars take turns from the left and right (swoop.rs): a
                    // target that swoops must arrive in a bar of each parity,
                    // so the player sees both sides. Hold heads and mines
                    // come straight.
                    let chart = t.chart(START);
                    let judge = Judge::new(&chart, RATE, Arena::default());
                    let (from, to) = (chart.tempo.tick_to_frame(ticks.start, RATE), chart.tempo.tick_to_frame(ticks.end, RATE));
                    let bar_len = chart.tempo.tick_to_frame(ticks.start + BAR, RATE) - from;
                    let mut sides = [false; 2];
                    for g in judge.targets() {
                        let swoops = g.kind != NoteKind::Mine && !matches!(g.role, Role::HoldHead { .. });
                        if swoops && (from..to).contains(&g.arrive) {
                            sides[((g.arrive - from) / bar_len % 2) as usize] = true;
                        }
                    }
                    assert_eq!(sides, [true; 2], "first={first} {hand:?} {failed:?}");
                }
            }
        }
    }

    #[test]
    fn only_mix_swoops() {
        for t in [Tutorial::new(true), Tutorial::first(false)] {
            let mut t = t;
            while t.stage() != Stage::Mix {
                assert_eq!(t.swoop(START), None, "{:?}", t.stage());
                t.results.push(true);
                t.stage += 1;
            }
            assert!(t.swoop(START).is_some());
        }
        let mut w = Tutorial::warm_up(later_bits(LATER), None).unwrap();
        while !w.done() {
            assert_eq!(w.swoop(START), None, "{:?}", w.stage());
            w.results.push(true);
            w.stage += 1;
        }
    }
}
