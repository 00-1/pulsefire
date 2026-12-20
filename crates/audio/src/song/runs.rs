//! No long rows of the same plain target (GAME_DESIGN §5): where a chart has
//! asked for nothing but taps for a while, one becomes an armoured, splitting
//! or shielded target. The shots stay on the sounds they were on.

use super::{hash3, moments, ramp, Song, ARMOUR_STEP_SECS, BAR, BEAT, HALF_BEAT, RUN_SECS, SPLIT_STEP_SECS};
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

/// Fewest armoured, splitting and shielded targets in a Hard or Expert chart,
/// where the music has room for them.
const LEAST: usize = 4;

fn is_armour(s: &Shape) -> bool {
    matches!(s, Shape::Armour { .. })
}
fn is_split(s: &Shape) -> bool {
    matches!(s, Shape::Split { .. })
}
fn is_guard(s: &Shape) -> bool {
    matches!(s, Shape::Guard { .. })
}

/// The tap at `i` as armour for one hand, hit on two beats, while the other
/// hand shoots the one tap between them: for music whose eighths are too
/// fast to hit one enemy on.
fn astride(song: &Song, notes: &[Note], i: usize, beam: &dyn Fn(u64) -> bool) -> Option<Shape> {
    let [a, b, c] = notes.get(i..i + 3)? else { return None };
    let secs = |t: u64| song.tempo.tick_to_seconds(t);
    let taps = [a, b, c].iter().all(|n| n.shape == Shape::Tap && !beam(n.tick));
    let even = b.tick == a.tick + HALF_BEAT && c.tick == a.tick + BEAT && c.tick / BAR == a.tick / BAR;
    // The same hand for both hits, the other between them, and well apart.
    let hands = side(a).is_some() && side(a) == side(c) && side(b) == side(a).map(|l| !l) && a.col.abs_diff(b.col) >= 2;
    let near = [a, c].iter().all(|n| !matches!((n.kind, n.col), (NoteKind::Left, 4..) | (NoteKind::Right, ..=2)));
    let pace = secs(c.tick) - secs(a.tick);
    let rested = notes.get(i + 3).map_or(true, |d| secs(d.tick) - secs(c.tick) >= RUN_SECS || side(d).is_some_and(|l| Some(l) != side(a)));
    (taps && even && hands && near && rested && (ARMOUR_STEP_SECS.0..=ARMOUR_STEP_SECS.1).contains(&pace)).then_some(Shape::Armour { n: 1, step: BEAT })
}

/// The tap at `i` as a splitter for one hand, its two a beat apart, while the
/// other hand shoots the taps between them far over on its own side. Also
/// how many taps from `i` on it spans. The shots a beat and two beats later
/// become the two.
fn split_astride(song: &Song, notes: &[Note], i: usize, beam: &dyn Fn(u64) -> bool) -> Option<(Shape, usize)> {
    let a = notes[i];
    let rest = &notes[i..];
    let run = &rest[..rest.iter().take_while(|n| n.tick <= a.tick + 2 * BEAT).count()];
    let secs = |t: u64| song.tempo.tick_to_seconds(t);
    let own = side(&a)?;
    let fits = run.iter().all(|n| {
        let at = n.tick - a.tick;
        let placed = if at % BEAT == 0 {
            // One hand for all three, on its side of the field.
            side(n) != Some(!own) && if own { n.col <= 3 } else { n.col >= 3 }
        } else {
            // A neutral one moves out of the way (`clear_of`).
            at % BEAT == HALF_BEAT && (n.kind == NoteKind::Any || side(n) == Some(!own))
        };
        n.shape == Shape::Tap && n.kind != NoteKind::Mine && !beam(n.tick) && n.tick / BAR == a.tick / BAR && placed
    });
    let beats = run.iter().filter(|n| (n.tick - a.tick) % BEAT == 0).count();
    let paced = (0..2).all(|k| (SPLIT_STEP_SECS.0..=SPLIT_STEP_SECS.1).contains(&(secs(a.tick + (k + 1) * BEAT) - secs(a.tick + k * BEAT))));
    // The hand needs a moment before its next target.
    let rested = rest.get(run.len()).map_or(true, |n| secs(n.tick) - secs(a.tick + 2 * BEAT) >= RUN_SECS || side(n) == Some(!own));
    // Outwards first, so that the hand ends near the middle.
    let dir = if own { -1.0 } else { 1.0 };
    (fits && beats == 3 && run.len() > 3 && paced && rested).then_some((Shape::Split { step: BEAT, dir: (dir, 0.0) }, run.len()))
}

/// The column of the other hand's tap between the shots of a splitter at
/// `split`, two columns clear of the nearer of its two.
fn clear_of(split: &Note, own: bool, col: u8) -> u8 {
    let at = split.col.clamp(1, 5);
    if own { col.max(at + 3).min(6) } else { col.min(at.saturating_sub(3)) }
}

/// The tap at `i` takes `shape`, and the next `more` taps with it.
fn turn_into(notes: &mut Vec<Note>, i: usize, shape: Shape, more: usize) {
    if is_split(&shape) {
        notes[i].col = notes[i].col.clamp(1, 5);
    }
    notes[i].shape = shape;
    notes.drain(i + 1..=i + more);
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
        let ramp = ramp::of(self.spec.id, d);
        let solo = self.moment().map(|(_, t0)| t0);
        let lead = self.lead_notes();
        // With armour alone to offer, the tune may take it too.
        let tune = |t: u64| ramp.tough && lead.contains_key(&t);
        let mut from = 0;
        while let Some(row) = rows(notes, solo).into_iter().find(|r| r.len() > most && r[0] >= from) {
            let beams: Vec<(u64, u64)> = notes.iter().filter(|n| matches!(n.shape, Shape::Hold { .. })).map(|n| (n.tick, n.end_tick())).collect();
            let beam = |t: u64| beams.iter().any(|&(a, e)| t + HALF_BEAT >= a && t <= e + HALF_BEAT);
            let count = |s: &Shape| notes.iter().filter(|n| std::mem::discriminant(&n.shape) == std::mem::discriminant(s)).count();
            // Moments are written by hand, and nothing reaches into them.
            let own = |t: u64, end: u64| solo.map_or(true, |t0| end + HALF_BEAT <= t0 || t >= t0 + moments::SPAN);
            let fits = |at: &[usize]| {
                at.iter()
                    .flat_map(|&i| self.others(d, notes, i, &beam, &tune).into_iter().map(move |(s, more)| (i, s, more)))
                    .filter(|&(i, s, more)| ramp.allows(&s) && own(notes[i].tick, notes[i + more].tick))
                    .collect::<Vec<_>>()
            };
            let best = fits(&row[most / 3..=most])
                .into_iter()
                .min_by_key(|&(i, s, _)| {
                    let t = notes[i].tick;
                    (count(&s), t % BEAT != 0, Reverse(i), matches!(s, Shape::Guard { .. }))
                })
                // Late is better than never.
                .or_else(|| fits(&row[most + 1..]).into_iter().next());
            let Some((i, shape, more)) = best else {
                // Nothing fits here: leave these and look further on.
                from = row[0] + 1;
                continue;
            };
            turn_into(notes, i, shape, more);
        }
    }

    /// Give a Hard or Expert chart [`LEAST`] of each kind its music left
    /// short, each as far as it can be from the others of its kind.
    pub(super) fn fill_in(&self, d: Difficulty, notes: &mut Vec<Note>) {
        if self.spec.tutorial || !matches!(d, Difficulty::Hard | Difficulty::Expert) {
            return;
        }
        let solo = self.moment().map(|(_, t0)| t0);
        let lead = self.lead_notes();
        let tune = |t: u64| lead.contains_key(&t);
        let own = |t: u64, end: u64| solo.map_or(true, |t0| end + HALF_BEAT <= t0 || t >= t0 + moments::SPAN);
        // Splitters first: they need the longest runs.
        for kind in [is_split, is_armour, is_guard] {
            while notes.iter().filter(|n| kind(&n.shape)).count() < LEAST {
                let beams: Vec<(u64, u64)> = notes.iter().filter(|n| matches!(n.shape, Shape::Hold { .. })).map(|n| (n.tick, n.end_tick())).collect();
                let beam = |t: u64| beams.iter().any(|&(a, e)| t + HALF_BEAT >= a && t <= e + HALF_BEAT);
                let apart = |t: u64| notes.iter().filter(|n| kind(&n.shape)).map(|n| n.tick.abs_diff(t) / BAR).min().unwrap_or(u64::MAX).min(8);
                // What is shot between a splitter's three stays a plain tap.
                let split: Vec<(u64, u64)> = notes.iter().filter(|n| is_split(&n.shape)).map(|n| (n.tick, n.end_tick())).collect();
                let alone = |t: u64, end: u64| !split.iter().any(|&(a, e)| t <= e && end >= a);
                let best = (0..notes.len())
                    .flat_map(|i| self.others(d, notes, i, &beam, &tune).into_iter().map(move |(s, more)| (i, s, more)))
                    .filter(|&(i, s, more)| kind(&s) && own(notes[i].tick, notes[i + more].tick) && alone(notes[i].tick, notes[i + more].tick) && apart(notes[i].tick) >= 2)
                    .max_by_key(|&(i, _, _)| {
                        let t = notes[i].tick;
                        (apart(t), t % BEAT == 0, hash3(self.spec.seed, t, 15))
                    });
                if let Some((i, shape, more)) = best {
                    turn_into(notes, i, shape, more);
                    continue;
                }
                // No even run left: one hand on the beats, the other between.
                let between = (0..notes.len())
                    .flat_map(|i| [astride(self, notes, i, &beam).map(|s| (i, s, 3)), split_astride(self, notes, i, &beam).map(|(s, span)| (i, s, span))])
                    .flatten()
                    .filter(|&(i, s, span)| kind(&s) && own(notes[i].tick, notes[i + span - 1].tick) && alone(notes[i].tick, notes[i + span - 1].tick) && apart(notes[i].tick) >= 2)
                    .max_by_key(|&(i, s, span)| {
                        // As few of the other hand's taps moved as can be.
                        let head = notes[i];
                        let moved = side(&head).filter(|_| is_split(&s)).map_or(0, |own| {
                            notes[i + 1..i + span].iter().filter(|n| (n.tick - head.tick) % BEAT != 0 && n.col != clear_of(&head, own, n.col)).count()
                        });
                        (Reverse(moved), apart(head.tick), head.tick % BEAT == 0, hash3(self.spec.seed, head.tick, 15))
                    });
                let Some((i, shape, span)) = between else { break };
                let (t, head) = (notes[i].tick, notes[i]);
                if let (true, Some(own)) = (is_split(&shape), side(&head)) {
                    for n in notes[i + 1..i + span].iter_mut().filter(|n| (n.tick - t) % BEAT != 0) {
                        n.col = clear_of(&head, own, n.col);
                    }
                }
                turn_into(notes, i, shape, 0);
                let mut at = 0..;
                notes.retain(|n| {
                    let inside = at.next().is_some_and(|k| (i + 1..i + span).contains(&k));
                    !inside || (n.tick - t) % BEAT != 0
                });
            }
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

    #[test]
    fn splitters_in_fast_songs_leave_the_other_hand_its_shots() {
        let mut short = Vec::new();
        let mut astride = 0;
        for spec in CATALOGUE.into_iter().filter(|s| !s.tutorial) {
            let song = Song::generate(spec);
            for d in [Difficulty::Hard, Difficulty::Expert] {
                let c = song.chart(d);
                let solo = song.moment().map(|(_, t0)| t0);
                let real: Vec<&Note> = c.notes.iter().filter(|n| n.kind != NoteKind::Mine).collect();
                let splits: Vec<&&Note> = real.iter().filter(|n| is_split(&n.shape)).collect();
                for s in &splits {
                    if solo.is_some_and(|t0| (t0..t0 + moments::SPAN).contains(&s.tick)) {
                        continue;
                    }
                    let between: Vec<_> = real.iter().filter(|n| n.tick > s.tick && n.tick <= s.end_tick()).collect();
                    astride += usize::from(!between.is_empty());
                    for n in between {
                        assert!(n.shape == Shape::Tap, "{} {d:?}: {n:?} asks too much inside {s:?}", spec.id);
                        assert!((n.tick - s.tick) % BEAT == HALF_BEAT, "{} {d:?}: {n:?} on a shot of {s:?}", spec.id);
                        for k in 0..=2 {
                            let (col, _) = s.pip_cell(k);
                            assert!((col - f32::from(n.col)).abs() >= 2.0, "{} {d:?}: {n:?} too near {s:?}", spec.id);
                        }
                        assert!(side(n) != side(s), "{} {d:?}: {n:?} needs the hand of {s:?}", spec.id);
                    }
                }
                println!("{} {d:?}: {} splitters", spec.id, splits.len());
                if splits.len() < LEAST {
                    short.push((spec.id, d.name(), splits.len()));
                }
            }
        }
        assert!(astride > 0);
        // Sixteenths and crossing hands leave these less room.
        short.retain(|s| s.1 != "expert" || s.2 < match s.0 {
            "static-bloom" | "copper-circuit" => 0,
            "night-courier" => 3,
            _ => LEAST,
        });
        assert!(short.is_empty(), "{short:?}");
    }

    #[test]
    fn hard_and_expert_have_armour_and_shields() {
        let mut short = Vec::new();
        for spec in CATALOGUE.into_iter().filter(|s| !s.tutorial) {
            let song = Song::generate(spec);
            for d in [Difficulty::Hard, Difficulty::Expert] {
                let c = song.chart(d);
                // Splitters have a test of their own.
                for (name, kind) in [("armour", is_armour as fn(&Shape) -> bool), ("guard", is_guard)] {
                    let n = c.notes.iter().filter(|n| kind(&n.shape)).count();
                    if n < LEAST {
                        short.push((spec.id, d.name(), name, n));
                    }
                }
            }
        }
        // Static Bloom on Expert is sixteenths throughout: nowhere for one
        // hand to hit the same enemy twice.
        assert!(short.iter().all(|s| (s.0, s.2) == ("static-bloom", "armour") && s.1 == "expert"), "{short:?}");
    }
}
