//! A burst that opens next to a shot the same hand fired a moment ago goes
//! to the other hand (GAME_DESIGN §5). Before this, most Expert jacks (one
//! hand twice within 0.3 s) were a tap and then a burst head on its side,
//! while the other hand had been idle for half a second or more. The burst
//! is mirrored to the other side. That only happens when the other hand
//! can reach it, no mine or shot comes near its pips, and no new jack
//! follows it. `bursts::steer` then aims it at its new side's next shot.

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

/// Mirrors bursts that would be a jack for the hand on their side. `notes`
/// are in time order and include mines.
pub(super) fn hand_off(notes: &mut [Note], tempo: &TempoMap, max_jump: f32) {
    let secs = |t: u64| tempo.tick_to_seconds(t);
    for i in 0..notes.len() {
        let head = notes[i];
        if head.kind != NoteKind::Any || !matches!(head.shape, Shape::Burst { .. }) {
            continue;
        }
        let Some(h) = side(&head) else { continue };
        let shots = |range: &mut dyn Iterator<Item = usize>| -> Vec<usize> { range.filter(|&j| notes[j].kind != NoteKind::Mine).collect() };
        let before = shots(&mut (0..i).rev());
        // The shot just before: the same hand's, near, and not one that
        // left both hands busy or the other holding.
        let Some(&p) = before.first() else { continue };
        let prev = &notes[p];
        let held = before.iter().any(|&j| matches!(notes[j].shape, Shape::Hold { .. }) && notes[j].end_tick() + BEAT / 2 > head.tick);
        if side(prev) != Some(h) || is_run(prev) || matches!(prev.shape, Shape::Twin { .. }) || held || secs(head.tick) - secs(prev.end_tick()) >= JACK_SECS {
            continue;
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
                continue;
            }
        }
        // Clear of mines, for two hands and for one.
        let end = new.end_tick();
        let mine_near = notes.iter().filter(|m| m.kind == NoteKind::Mine && m.tick + 2 * BEAT >= head.tick && m.tick <= end + 2 * BEAT).any(|m| {
            grazed(m, &new, tempo) || in_the_way(m, &new) || grazed(&one_hand_lanes(m), &one_hand_lanes(&new), tempo)
        });
        // Clear of shots arriving within a beat, and no jack right after it.
        let after = shots(&mut (i + 1..notes.len()));
        let crowded = after.iter().map(|&j| &notes[j]).take_while(|a| a.tick <= end + BEAT).any(|a| {
            let near = |c: (f32, f32)| (0..=new.pips().0).any(|k| {
                let q = new.pip_cell(k);
                (q.0 - c.0).hypot(q.1 - c.1) < 0.5
            });
            near((f32::from(a.col), a.row)) || matches!(a.shape, Shape::Twin { col2, row2 } if near((f32::from(col2), row2)))
        });
        let jack_after = after.first().is_some_and(|&j| side(&notes[j]) == Some(other) && secs(notes[j].tick) - secs(end) < JACK_SECS);
        if mine_near || crowded || jack_after {
            continue;
        }
        notes[i] = new;
    }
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
        // 48 before the hand-off. In what is left the other hand fired too
        // lately, or a mine or the next shots sit on the mirrored run.
        assert!(total <= 20, "{total}: {left:?}");
    }
}
