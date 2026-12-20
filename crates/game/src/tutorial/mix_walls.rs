//! Walls in MIX (GAME_DESIGN §7): the DODGE lesson leans between easy shots,
//! but songs bring walls among their targets. With OBSTACLES on, the mixed
//! run sends one wall each way in the middle of its shooting, the first
//! launch's shorter MIX one. A player whose DODGE ran out of tries gets the
//! first wall only. Walls, never a beam, so seated is the same.
//!
//! Each beat was chosen where every target and hold due around it stays on
//! the open side, two hands or 1 HAND, standing or seated, and where no twin
//! or hold end falls: the rules a song's own walls keep (`core/src/obstacle.rs`).

use pulsefire_core::obstacle::{Kind, Obstacle};
use pulsefire_core::TempoMap;

use super::{BAR, BEAT};

/// (beat in the MIX, kind) of each wall: left half between the L/R pair at
/// 20 and 21, right half on the shot after the second mine.
pub(super) const WALLS: [(u64, Kind); 2] = [(20, Kind::WallLeft), (38, Kind::WallRight)];
/// The first launch's MIX: one wall, on the free beat between two taps.
pub(super) const FIRST_WALL: (u64, Kind) = (19, Kind::WallRight);

/// The walls of the MIX attempt starting at `start_bar`.
pub(super) fn obstacles(start_bar: u64, first: bool, dodge_ran_out: bool, tempo: &TempoMap, rate: u32, seated: bool) -> Vec<Obstacle> {
    let walls: &[(u64, Kind)] = match (first, dodge_ran_out) {
        (true, _) => &[FIRST_WALL],
        (false, true) => &WALLS[..1],
        (false, false) => &WALLS,
    };
    walls.iter().map(|&(beat, kind)| Obstacle::at(kind, start_bar * BAR + beat * BEAT, tempo, rate, seated)).collect()
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::{FIRST_WALL, WALLS};
    use pulsefire_core::judge::{Arena, Judge};
    use pulsefire_core::obstacle::Level;

    const START: u64 = 57;
    const RATE: u32 = 48_000;

    /// The tutorial at its MIX, with the `failed` lessons out of tries.
    fn at_mix(first: bool, dodge: bool, hand: Option<Hand>, failed: &[Stage]) -> Tutorial {
        let mut t = if first { Tutorial::first(dodge) } else { Tutorial::new(dodge) };
        if let Some(h) = hand {
            t = t.one_handed(h);
        }
        while t.stage() != Stage::Mix {
            t.results.push(!failed.contains(&t.stage()));
            t.stage += 1;
        }
        t
    }

    /// Whether a song would keep `kind` on `beat` of this chart: its own
    /// rules for an authored wall, which a hidden target or a twin refuses.
    fn fits(chart: &Chart, beat: u64, kind: Kind, seated: bool) -> bool {
        let mut c = chart.clone();
        c.obstacles = vec![(START * BAR + beat * BEAT, kind)];
        let arena = Arena { seated, obstacles: Level::Full, ..Arena::default() };
        Judge::new(&c, RATE, arena).obstacles().list().iter().any(|o| o.kind == kind)
    }

    #[test]
    fn mix_walls_leave_every_target_open_whatever_ran_out() {
        let failures: [&[Stage]; 4] = [&[], &[Stage::Bursts, Stage::Tough], &[Stage::Mines, Stage::Holds], &[Stage::Twins, Stage::Dodge]];
        for first in [false, true] {
            for hand in [None, Some(Hand::Left), Some(Hand::Right)] {
                for failed in failures {
                    for seated in [false, true] {
                        let t = at_mix(first, true, hand, failed);
                        let chart = t.chart(START);
                        // The MIX slug has its own test (`mix_slug.rs`).
                        let walls: Vec<_> = t.obstacles(START, RATE, seated).into_iter().filter(|o| !o.is_slug()).collect();
                        let want: &[_] = if first { &[FIRST_WALL] } else if failed.contains(&Stage::Dodge) { &WALLS[..1] } else { &WALLS };
                        assert_eq!(walls.len(), want.len());
                        let tempo = &chart.tempo;
                        for (o, &(beat, kind)) in walls.iter().zip(want) {
                            assert_eq!((o.kind, o.frame), (kind, tempo.tick_to_frame(START * BAR + beat * BEAT, RATE)));
                            assert!(fits(&chart, beat, kind, seated), "first={first} {hand:?} {failed:?} seated={seated} beat {beat}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn mix_walls_go_one_way_then_the_other_inside_the_run() {
        let t = at_mix(false, true, None, &[]);
        let kinds: Vec<_> = t.obstacles(START, RATE, false).iter().filter(|o| !o.is_slug()).map(|o| o.kind).collect();
        assert_eq!(kinds, [Kind::WallLeft, Kind::WallRight]);
        // Two bars of targets before the first, and the last bar left free.
        let mix = Stage::Mix.bars() * 4;
        for (beat, _) in WALLS {
            assert!((8..mix - 4).contains(&beat), "{beat}");
        }
        let first = Tutorial::first(true);
        assert!(first.stages.contains(&Stage::Dodge));
        assert!((8..28).contains(&FIRST_WALL.0));
    }

    #[test]
    fn no_walls_with_obstacles_off_or_outside_mix() {
        for first in [false, true] {
            assert!(at_mix(first, false, None, &[]).obstacles(START, RATE, false).is_empty());
        }
        // Lessons other than DODGE and SLUG still have none.
        let mut t = Tutorial::new(true);
        while t.stage() != Stage::Mix {
            let n = t.obstacles(START, RATE, false).len();
            assert_eq!(n > 0, matches!(t.stage(), Stage::Dodge | Stage::Slug), "{:?}", t.stage());
            t.stage += 1;
            t.results.push(true);
        }
    }

    #[test]
    fn mix_walls_change_no_note_and_a_perfect_run_still_ends_it() {
        for first in [false, true] {
            let t = at_mix(first, true, None, &[]);
            let off = at_mix(first, false, None, &[]);
            let chart = t.chart(START);
            assert_eq!(chart.notes, off.chart(START).notes);
            let mut s = ScoreState::new(chart.difficulty, true);
            for o in Judge::new(&chart, RATE, Arena::default()).perfect_outcomes() {
                s.apply(&o);
            }
            assert_eq!(t.clone().finish(&s, 0.0), Verdict::Done);
        }
    }
}
