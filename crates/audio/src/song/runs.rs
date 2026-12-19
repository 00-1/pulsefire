//! No long rows of the same plain target (GAME_DESIGN §5): where a chart has
//! asked for nothing but taps for a while, one becomes an armoured, splitting
//! or shielded target. The shots stay on the sounds they were on.

use super::{hash3, moments, Song, ARMOUR_STEP_SECS, BAR, BEAT, HALF_BEAT, RUN_SECS, SPLIT_STEP_SECS};
use pulsefire_core::chart::{Difficulty, Hand, Note, NoteKind, Shape};
use std::cmp::Reverse;

/// Most plain taps in a row. Easy has only one other kind to offer.
pub(crate) fn most(d: Difficulty) -> Option<usize> {
    match d {
        Difficulty::Easy => None,
        Difficulty::Normal => Some(16),
        Difficulty::Hard | Difficulty::Expert => Some(12),
    }
}

/// The rows of plain taps, as indices. Any other shape ends one, and so does
/// a hold for as long as it lasts: the other hand is busy with it. The song's
/// moment, at `solo`, has a shape of its own and counts for none.
pub(crate) fn rows(notes: &[Note], solo: Option<u64>) -> Vec<Vec<usize>> {
    let (mut out, mut row, mut held) = (Vec::new(), Vec::new(), 0);
    for (i, n) in notes.iter().enumerate().filter(|(_, n)| n.kind != NoteKind::Mine) {
        let own = solo.is_some_and(|t0| (t0..t0 + moments::SPAN).contains(&n.tick));
        if n.shape == Shape::Tap && n.tick > held && !own {
            row.push(i);
            continue;
        }
        if !row.is_empty() {
            out.push(std::mem::take(&mut row));
        }
        if matches!(n.shape, Shape::Hold { .. }) {
            held = n.end_tick();
        }
    }
    out.extend((!row.is_empty()).then_some(row));
    out
}

fn side(n: &Note) -> Option<bool> {
    match n.kind {
        NoteKind::Left => Some(true),
        NoteKind::Right => Some(false),
        _ if n.col == 3 => None,
        _ => Some(n.col < 3),
    }
}

impl Song {
    /// What the tap at `i` can become, and how many of the next it takes in.
    fn others(&self, d: Difficulty, notes: &[Note], i: usize, beam: &dyn Fn(u64) -> bool, tune: &dyn Fn(u64) -> bool) -> Vec<(Shape, usize)> {
        let (n, secs) = (notes[i], |t: u64| self.tempo.tick_to_seconds(t));
        let far = |n: &Note| (n.kind == NoteKind::Left && n.col > 3) || (n.kind == NoteKind::Right && n.col < 3);
        let mut out = Vec::new();
        if n.shape != Shape::Tap || beam(n.tick) {
            return out;
        }
        if n.tick % BAR != 0 {
            let side = if hash3(self.spec.seed, n.tick, 14) % 2 == 0 { Hand::Left } else { Hand::Right };
            out.push((Shape::Guard { side }, 0));
        }
        if far(&n) {
            return out;
        }
        let Some(step) = notes.get(i + 1).map(|m| m.tick - n.tick) else { return out };
        let folds = |more: usize, (low, high): (f64, f64)| {
            (1..=more).all(|k| {
                notes.get(i + k).is_some_and(|m| {
                    let pace = secs(m.tick) - secs(m.tick - step);
                    m.shape == Shape::Tap && m.tick == n.tick + k as u64 * step && m.tick / BAR == n.tick / BAR && !beam(m.tick) && !far(m) && (low..=high).contains(&pace)
                })
            })
        };
        // The hand that shot it needs a moment before its next target.
        let rested = notes.get(i + 2).map_or(true, |m| secs(m.tick) - secs(n.tick + step) >= RUN_SECS || side(m).is_some() && side(m) != side(&n));
        if matches!(step, HALF_BEAT | BEAT) && folds(1, ARMOUR_STEP_SECS) && rested && !(tune(n.tick) && tune(n.tick + step)) {
            out.push((Shape::Armour { n: 1, step }, 1));
        }
        let apart = |m: &Note| !matches!(m.shape, Shape::Split { .. }) || m.tick.abs_diff(n.tick) >= 4 * BAR;
        if matches!(step, HALF_BEAT | BEAT) && folds(2, SPLIT_STEP_SECS) && (d > Difficulty::Normal || notes.iter().all(apart)) {
            let next = notes[i + 1].col;
            let dir = if next < n.col || (next == n.col && n.col > 3) { -1.0 } else { 1.0 };
            out.push((Shape::Split { step, dir: (dir, 0.0) }, 2));
        }
        out
    }

    /// Break every row of more than [`most`] plain taps, as late as it allows,
    /// with the kind the chart has fewest of so far.
    pub(super) fn break_up(&self, d: Difficulty, notes: &mut Vec<Note>) {
        let Some(most) = most(d) else { return };
        let solo = self.moment().map(|(_, t0)| t0);
        let lead = self.lead_notes();
        let tune = |t: u64| lead.contains_key(&t);
        let mut from = 0;
        while let Some(row) = rows(notes, solo).into_iter().find(|r| r.len() > most && r[0] >= from) {
            let beams: Vec<(u64, u64)> = notes.iter().filter(|n| matches!(n.shape, Shape::Hold { .. })).map(|n| (n.tick, n.end_tick())).collect();
            let beam = |t: u64| beams.iter().any(|&(a, e)| t + HALF_BEAT >= a && t <= e + HALF_BEAT);
            let count = |s: &Shape| notes.iter().filter(|n| std::mem::discriminant(&n.shape) == std::mem::discriminant(s)).count();
            // Moments are written by hand, and nothing reaches into them.
            let own = |t: u64, end: u64| solo.map_or(true, |t0| end + HALF_BEAT <= t0 || t >= t0 + moments::SPAN);
            let best = row[most / 3..=most]
                .iter()
                .flat_map(|&i| self.others(d, notes, i, &beam, &tune).into_iter().map(move |(s, more)| (i, s, more)))
                .filter(|&(i, _, more)| own(notes[i].tick, notes[i + more].tick))
                .min_by_key(|&(i, s, _)| {
                    let t = notes[i].tick;
                    (count(&s), t % BEAT != 0, Reverse(i), matches!(s, Shape::Guard { .. }))
                });
            let Some((i, shape, more)) = best else {
                // Nothing fits here: leave these and look further on.
                from = row[0] + 1;
                if rows(notes, solo).iter().all(|r| r.len() <= most || r[0] < from) {
                    return;
                }
                continue;
            };
            if matches!(shape, Shape::Split { .. }) {
                notes[i].col = notes[i].col.clamp(1, 5);
            }
            notes[i].shape = shape;
            notes.drain(i + 1..=i + more);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song::CATALOGUE;

    #[test]
    fn no_long_rows_of_plain_taps() {
        let mut long = Vec::new();
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            for d in [Difficulty::Normal, Difficulty::Hard, Difficulty::Expert] {
                let c = song.chart(d);
                let top = rows(&c.notes, song.moment().map(|(_, t0)| t0)).into_iter().max_by_key(Vec::len).unwrap();
                println!("{} {d:?}: {} from bar {}", spec.id, top.len(), c.notes[top[0]].tick / BAR);
                if top.len() > most(d).unwrap() {
                    long.push(format!("{} {d:?}: {}", spec.id, top.len()));
                }
            }
        }
        assert!(long.is_empty(), "{long:?}");
    }
}
