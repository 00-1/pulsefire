//! A burst that opens next to a shot the same hand fired a moment ago goes
//! to the other hand (GAME_DESIGN §5). Before this, most Expert jacks (one
//! hand twice within 0.3 s) were a tap and then a burst head on its side,
//! while the other hand had been idle for half a second or more. The burst
//! is mirrored to the other side. That only happens when the other hand
//! can reach it, no mine or shot comes near its pips, and no new jack
//! follows it. `bursts::steer` then aims it at its new side's next shot.
//! A plain uncoloured tap in a jack goes across the same way: the hand
//! that rested takes it, mirrored, if it can reach it and its next shot.
//! A long burst is first cut in two, its second half answered from the
//! other side (`answer`).

mod answer;

use super::{grazed, in_the_way, BEAT};
use crate::flow::JACK_SECS;
use crate::song::cell_sweep_deg;
use pulsefire_core::chart::{Note, NoteKind, Shape};
use pulsefire_core::modifier::one_hand_lanes;
use pulsefire_core::tempo::TempoMap;

/// The other hand has rested at least this long before it takes the burst.
const REST_SECS: f64 = 0.4;

/// Which hand a shot is for: its colour's, else its side's. `None` in the
/// middle column.
fn side(n: &Note) -> Option<usize> {
    match n.kind {
        NoteKind::Left => Some(0),
        NoteKind::Right => Some(1),
        NoteKind::Any if n.col != 3 => Some(usize::from(n.col > 3)),
        _ => None,
    }
}

fn is_run(n: &Note) -> bool {
    matches!(n.shape, Shape::Burst { .. } | Shape::Armour { .. } | Shape::Split { .. })
}

/// `n` seen in a mirror: other side, same height, running the other way.
fn mirrored(n: &Note) -> Note {
    let shape = match n.shape {
        Shape::Burst { n, step, dir } => Shape::Burst { n, step, dir: (-dir.0, dir.1) },
        s => s,
    };
    Note { col: 6 - n.col, shape, ..*n }
}

/// True if the mirrored shot `new`, in place of `notes[i]`, would be
/// unfair: another shot due within a beat of it on its cells, or a mine
/// it grazes, for two hands or for one.
fn blocked(notes: &[Note], i: usize, new: &Note, tempo: &TempoMap) -> bool {
    let (head, end) = (notes[i].tick, new.end_tick());
    let mine_near = notes.iter().filter(|m| m.kind == NoteKind::Mine && m.tick + 2 * BEAT >= head && m.tick <= end + 2 * BEAT).any(|m| {
        grazed(m, new, tempo) || in_the_way(m, new) || grazed(&one_hand_lanes(m), &one_hand_lanes(new), tempo)
    });
    let near = |c: (f32, f32)| {
        (0..=new.pips().0).any(|k| {
            let q = new.pip_cell(k);
            (q.0 - c.0).hypot(q.1 - c.1) < 0.5
        })
    };
    let crowded = notes.iter().enumerate().filter(|&(j, a)| j != i && a.kind != NoteKind::Mine && a.tick + BEAT >= head && a.tick <= end + BEAT).any(|(_, a)| {
        near((f32::from(a.col), a.row)) || matches!(a.shape, Shape::Twin { col2, row2 } if near((f32::from(col2), row2)))
    });
    mine_near || crowded
}

/// Mirrors bursts and plain uncoloured taps that would be a jack for the
/// hand on their side. `notes` are in time order and include mines.
pub(super) fn hand_off(notes: &mut Vec<Note>, tempo: &TempoMap, max_jump: f32) {
    answer::answer(notes, tempo, max_jump);
    for i in 0..notes.len() {
        let n = notes[i];
        if n.kind != NoteKind::Any {
            continue;
        }
        let new = match n.shape {
            Shape::Burst { .. } => burst_hand_off(notes, i, tempo, max_jump),
            Shape::Tap => tap_hand_off(notes, i, tempo, max_jump),
            _ => None,
        };
        if let Some(new) = new.filter(|new| !blocked(notes, i, new, tempo)) {
            notes[i] = new;
        }
    }
}

/// The mirrored burst at `i`, if it opens right after its hand's last shot
/// and the other hand is rested, near enough, and not jacked after it.
fn burst_hand_off(notes: &[Note], i: usize, tempo: &TempoMap, max_jump: f32) -> Option<Note> {
    let secs = |t: u64| tempo.tick_to_seconds(t);
    let head = notes[i];
    let h = side(&head)?;
    let shots = |range: &mut dyn Iterator<Item = usize>| -> Vec<usize> { range.filter(|&j| notes[j].kind != NoteKind::Mine).collect() };
    let before = shots(&mut (0..i).rev());
    // The shot just before: the same hand's, near, and not one that
    // left both hands busy or the other holding.
    let prev = &notes[*before.first()?];
    let held = before.iter().any(|&j| matches!(notes[j].shape, Shape::Hold { .. }) && notes[j].end_tick() + BEAT / 2 > head.tick);
    if side(prev) != Some(h) || is_run(prev) || matches!(prev.shape, Shape::Twin { .. }) || held || secs(head.tick) - secs(prev.end_tick()) >= JACK_SECS {
        return None;
    }
    // The other hand: rested, and near enough to get there.
    let other = 1 - h;
    let new = mirrored(&head);
    let last = before.iter().map(|&j| &notes[j]).find(|n| side(n) == Some(other) || matches!(n.shape, Shape::Twin { .. }) || is_run(n));
    if let Some(l) = last {
        let from = match l.shape {
            Shape::Twin { col2, row2 } if other == 1 => (f32::from(col2), row2),
            _ => l.pip_cell(l.pips().0),
        };
        if secs(head.tick) - secs(l.end_tick()) < REST_SECS || cell_sweep_deg(from, new.pip_cell(0)) > max_jump {
            return None;
        }
    }
    // No jack right after it.
    let after = shots(&mut (i + 1..notes.len()));
    let jack_after = after.first().is_some_and(|&j| side(&notes[j]) == Some(other) && secs(notes[j].tick) - secs(new.end_tick()) < JACK_SECS);
    (!jack_after).then_some(new)
}

/// The mirrored tap at `i`, if its hand also shoots within a jack just
/// before or just after it while the other hand has rested
/// [`REST_SECS`] and has no shot within a jack after it. Around the tap
/// only plain shots of one side, no hold, twin or run, so the swap is
/// all the two hands change.
fn tap_hand_off(notes: &[Note], i: usize, tempo: &TempoMap, max_jump: f32) -> Option<Note> {
    let secs = |t: u64| tempo.tick_to_seconds(t);
    let tap = notes[i];
    let (h, at) = (side(&tap)?, secs(tap.tick));
    let new = mirrored(&tap);
    let shots: Vec<usize> = (0..notes.len()).filter(|&j| j != i && notes[j].kind != NoteKind::Mine).collect();
    let plain = |n: &Note| matches!(n.shape, Shape::Tap) && side(n).is_some();
    // A hold still running leaves one hand to play on.
    if shots.iter().any(|&j| matches!(notes[j].shape, Shape::Hold { .. }) && notes[j].tick < tap.tick && notes[j].end_tick() + BEAT / 2 > tap.tick) {
        return None;
    }
    let (before, after): (Vec<usize>, Vec<usize>) = shots.iter().partition(|&&j| notes[j].tick < tap.tick || (notes[j].tick == tap.tick && j < i));
    // Within the other hand's rest before and a jack after, every shot is
    // a plain one of this hand.
    // (A hold may end after shots that start later, so look at them all.)
    let around = before.iter().filter(|&&j| at - secs(notes[j].end_tick()) < REST_SECS).chain(after.iter().take_while(|&&j| secs(notes[j].tick) - at < JACK_SECS));
    let mut jacked = false;
    for &j in around {
        let n = &notes[j];
        if !plain(n) || side(n) != Some(h) {
            return None;
        }
        jacked |= (secs(n.tick) - at).abs() < JACK_SECS || (at - secs(n.end_tick())).abs() < JACK_SECS;
    }
    if !jacked {
        return None;
    }
    // The other hand gets there from its last shot and on to its next.
    let other = 1 - h;
    let cell = |n: &Note| n.pip_cell(n.pips().0);
    let reach = |j: &usize| {
        let n = &notes[*j];
        let c = match n.shape {
            Shape::Twin { col2, row2 } if other == 1 => (f32::from(col2), row2),
            _ => cell(n),
        };
        cell_sweep_deg(c, (f32::from(new.col), new.row)) <= max_jump
    };
    let for_other = |n: &Note| side(n) == Some(other) || matches!(n.shape, Shape::Twin { .. }) || is_run(n);
    let last_ok = before.iter().rev().find(|&&j| for_other(&notes[j])).is_none_or(reach);
    let next_ok = after.iter().find(|&&j| for_other(&notes[j])).is_none_or(|j| secs(notes[*j].tick) - at >= JACK_SECS && reach(j));
    (last_ok && next_ok).then_some(new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song::{Song, CATALOGUE};
    use pulsefire_core::chart::Difficulty;
    use pulsefire_core::tempo::PPQ;

    const S16: u64 = PPQ as u64 / 4;

    fn tap(tick: u64, kind: NoteKind, col: u8, row: f32) -> Note {
        Note::tap(0, tick, kind, col, row)
    }

    fn burst(tick: u64, col: u8, dx: f32) -> Note {
        Note { shape: Shape::Burst { n: 2, step: S16, dir: (dx, 0.0) }, ..tap(tick, NoteKind::Any, col, 2.5) }
    }

    /// A shot by one hand, then a burst head on its side within a jack.
    /// Runs and twins before it leave both hands busy, so they do not count.
    fn jacks_into_bursts(c: &pulsefire_core::chart::Chart) -> usize {
        let shots: Vec<&Note> = c.notes.iter().filter(|n| n.kind != NoteKind::Mine).collect();
        shots
            .windows(2)
            .filter(|w| {
                let (a, b) = (w[0], w[1]);
                b.kind == NoteKind::Any
                    && matches!(b.shape, Shape::Burst { .. })
                    && !is_run(a)
                    && !matches!(a.shape, Shape::Twin { .. })
                    && side(a).is_some()
                    && side(a) == side(b)
                    && c.tempo.tick_to_seconds(b.tick) - c.tempo.tick_to_seconds(a.end_tick()) < JACK_SECS
            })
            .count()
    }

    #[test]
    fn a_burst_next_to_a_fresh_shot_goes_to_the_rested_hand() {
        let tempo = TempoMap::constant(120_000);
        // Left taps at 0, then a left-side burst an eighth later; the right
        // hand last shot a bar before.
        let mut notes = vec![tap(0, NoteKind::Any, 5, 2.5), tap(4 * PPQ as u64, NoteKind::Left, 1, 2.5), burst(4 * PPQ as u64 + 2 * S16, 1, 0.5)];
        hand_off(&mut notes, &tempo, 60.0);
        assert_eq!((notes[2].col, notes[2].shape), (5, Shape::Burst { n: 2, step: S16, dir: (-0.5, 0.0) }));

        // Too far for the other hand's jump limit: it stays.
        let mut far = vec![tap(0, NoteKind::Any, 6, 4.0), tap(4 * PPQ as u64, NoteKind::Left, 1, 1.0), burst(4 * PPQ as u64 + 2 * S16, 1, 0.5)];
        hand_off(&mut far, &tempo, 20.0);
        assert_eq!(far[2].col, 1);

        // The other hand fired just before: it is no better off.
        let mut busy = vec![tap(4 * PPQ as u64 - S16, NoteKind::Any, 5, 2.5), tap(4 * PPQ as u64, NoteKind::Left, 1, 2.5), burst(4 * PPQ as u64 + 2 * S16, 1, 0.5)];
        hand_off(&mut busy, &tempo, 60.0);
        assert_eq!(busy[2].col, 1);

        // A mine waits where the mirrored burst would run.
        let mut mined = notes.clone();
        mined[2] = burst(4 * PPQ as u64 + 2 * S16, 1, 0.5);
        mined.push(tap(4 * PPQ as u64 + 6 * S16, NoteKind::Mine, 5, 2.5));
        hand_off(&mut mined, &tempo, 60.0);
        assert_eq!(mined[2].col, 1);

        // A coloured burst keeps its hand.
        let mut coloured = vec![tap(4 * PPQ as u64, NoteKind::Left, 1, 2.5), Note { kind: NoteKind::Left, ..burst(4 * PPQ as u64 + 2 * S16, 1, 0.5) }];
        hand_off(&mut coloured, &tempo, 60.0);
        assert_eq!(coloured[1].col, 1);
    }

    #[test]
    fn a_tap_in_a_jack_goes_to_the_rested_hand() {
        let tempo = TempoMap::constant(120_000);
        let bar = 4 * PPQ as u64;
        // The right hand shot a bar ago; the left taps, then an uncoloured
        // tap on its side follows a sixteenth later (0.125 s).
        let jack = vec![tap(0, NoteKind::Right, 5, 2.5), tap(bar, NoteKind::Left, 1, 2.0), tap(bar + S16, NoteKind::Any, 1, 3.0)];
        let mut notes = jack.clone();
        hand_off(&mut notes, &tempo, 60.0);
        assert_eq!((notes[2].col, notes[2].row, notes[2].kind), (5, 3.0, NoteKind::Any));
        assert_eq!(notes[..2], jack[..2]);

        // The same when the uncoloured tap comes first.
        let mut first = vec![tap(0, NoteKind::Right, 5, 2.5), tap(bar, NoteKind::Any, 1, 3.0), tap(bar + S16, NoteKind::Left, 1, 2.0)];
        hand_off(&mut first, &tempo, 60.0);
        assert_eq!(first[1].col, 5);

        // A coloured tap keeps its hand.
        let mut coloured = jack.clone();
        coloured[2].kind = NoteKind::Left;
        hand_off(&mut coloured, &tempo, 60.0);
        assert_eq!(coloured[2].col, 1);

        // The other hand fired too lately, or must fire again within a jack.
        let mut tired = jack.clone();
        tired[0].tick = bar - S16;
        hand_off(&mut tired, &tempo, 60.0);
        assert_eq!(tired[2].col, 1);
        let mut next = jack.clone();
        next.push(tap(bar + 2 * S16, NoteKind::Right, 5, 2.0));
        hand_off(&mut next, &tempo, 60.0);
        assert_eq!(next[2].col, 1);

        // Out of the other hand's reach from its last shot.
        let mut far = jack.clone();
        far[0] = tap(0, NoteKind::Right, 6, 1.0);
        hand_off(&mut far, &tempo, 20.0);
        assert_eq!(far[2].col, 1);

        // The other hand still holds.
        let mut held = jack.clone();
        held[0] = Note { shape: Shape::Hold { dur: bar + 4 * S16, path: [(5.0, 2.5); 8], len: 1 }, ..held[0] };
        hand_off(&mut held, &tempo, 60.0);
        assert_eq!(held[2].col, 1);

        // A mine waits by the mirrored cell.
        let mut mined = jack.clone();
        mined.push(tap(bar + 2 * S16, NoteKind::Mine, 5, 3.0));
        hand_off(&mut mined, &tempo, 60.0);
        assert_eq!(mined[2].col, 1);

        // A run or a twin next to it leaves both hands busy.
        let mut twin = jack.clone();
        twin[1].shape = Shape::Twin { col2: 5, row2: 2.0 };
        hand_off(&mut twin, &tempo, 60.0);
        assert_eq!(twin[2].col, 1);
    }

    /// Jacks per chart as the flow table counts them, over the setlist.
    #[test]
    fn jacks_stay_few_over_the_setlist() {
        let mut total = 0.0;
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            for d in Difficulty::ALL {
                let c = song.chart(d);
                total += crate::flow::measure(&song, &c).jacks * c.notes.iter().filter(|n| n.kind != NoteKind::Mine && !matches!(n.shape, Shape::Twin { .. })).count() as f32 / 100.0;
            }
        }
        // 31 before plain taps were handed off too (Copper Circuit Expert
        // lost three). What is left sits by a hold, a coloured run or a
        // burst the other hand needs.
        assert!(total.round() <= 28.0, "{total}");
    }

    #[test]
    fn bursts_rarely_open_on_a_hand_that_just_fired() {
        let (mut left, mut total) = (Vec::new(), 0);
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            for d in [Difficulty::Hard, Difficulty::Expert] {
                let c = song.chart(d);
                let n = jacks_into_bursts(&c);
                total += n;
                if n > 0 {
                    left.push(format!("{} {d:?} {n}", spec.id));
                }
                // The hand-off keeps every burst inside the field.
                for b in c.notes.iter().filter(|n| matches!(n.shape, Shape::Burst { .. })) {
                    let (col, _) = b.pip_cell(b.pips().0);
                    assert!((0.0..=6.0).contains(&col), "{} {d:?}: {b:?}", spec.id);
                }
            }
        }
        // 23 before the hand-off. In what is left the other hand fired too
        // lately, or a mine or the next shots sit on the mirrored run.
        assert!(total <= 15, "{total}: {left:?}");
    }
}
