//! Keep the first two-hand accent, then bring it back in the longest
//! stretches without one. Only bar downbeats compete for this quota.

use super::{Note, BAR};

pub(super) fn spread(notes: &[Note], pairs: &[usize], openings: &[usize], candidates: &mut Vec<usize>, limit: usize) {
    // The drops' opening twins are part of it and keep their distance.
    candidates.retain(|&i| openings.iter().all(|&o| notes[o].tick.abs_diff(notes[i].tick) >= 4 * BAR));
    let limit = limit.saturating_sub(openings.len());
    if candidates.len() <= limit {
        return;
    }
    // The first stays put (including its teaching pause on Normal).
    // Rank by whole phrases, then breathing room, then exact distance.
    // Keep the remaining candidates in time order for later ties.
    for i in 1..limit {
        let (chosen, rest) = candidates.split_at(i);
        let farthest = rest
            .iter()
            .enumerate()
            .max_by_key(|&(_, &j)| {
                let gap = chosen
                    .iter()
                    .chain(openings)
                    .map(|&k| notes[k].tick.abs_diff(notes[j].tick))
                    .min()
                    .unwrap();
                let crowded = pairs
                    .iter()
                    .filter(|&&k| notes[k].tick.abs_diff(notes[j].tick) < BAR)
                    .nth(1)
                    .is_some();
                let before = notes[j].tick - notes[j - 1].end_tick();
                let after = notes
                    .get(j + 1)
                    .map_or(u64::MAX, |n| n.tick - notes[j].tick);
                (!crowded, gap / (4 * BAR), before.min(after), gap)
            })
            .unwrap()
            .0;
        candidates[i..=i + farthest].rotate_right(1);
    }
    candidates.truncate(limit);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song::{Song, CATALOGUE};
    use pulsefire_core::chart::{Difficulty, Shape};

    #[test]
    fn downbeat_twins_return_late_without_crowding_the_opening() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            for d in [Difficulty::Normal, Difficulty::Hard, Difficulty::Expert] {
                if !crate::song::ramp::of(spec.id, d).twins {
                    continue; // not taught yet
                }
                let chart = song.chart(d);
                let beats: Vec<_> = chart
                    .notes
                    .iter()
                    .filter(|n| n.tick % BAR == 0 && matches!(n.shape, Shape::Twin { .. }))
                    .map(|n| n.tick / BAR)
                    .collect();
                let half = u64::from(song.bars).div_ceil(2);
                assert!(
                    beats.iter().any(|&b| b >= half),
                    "{} {d:?}: {beats:?}",
                    spec.id
                );
                if d != Difficulty::Expert {
                    // A signature moment's twins are written, not dealt out.
                    let written = song.moment().map_or(0..0, |(_, t0)| t0 / BAR..(t0 + super::super::moments::SPAN) / BAR);
                    let beats: Vec<_> = beats.into_iter().filter(|b| !written.contains(b)).collect();
                    assert!(
                        beats.windows(2).all(|w| w[1] - w[0] >= 4),
                        "{} {d:?}: {beats:?}",
                        spec.id
                    );
                }
            }
        }
    }
}
