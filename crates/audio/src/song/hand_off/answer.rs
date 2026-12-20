//! A long burst is answered from the other side (GAME_DESIGN §5). Expert
//! folds up to nine even shots into one burst, and in Glasswork, Copper
//! Circuit and Second Wind most targets ended up as long sweeps down one
//! side. Now a burst of six pips or more keeps its first half; the hand
//! takes a breath of at least [`BREATH_SECS`] (a pip or two left out),
//! and the rest comes back mirrored on the other side, sweeping in to
//! meet it. A coloured half for the other side takes that side's colour.
//! The answer is kept only if the other hand can reach it and no shot or
//! mine is near it; otherwise the burst stays whole.

use super::{blocked, cell_sweep_deg, mirrored, side};
use pulsefire_core::chart::{Note, NoteKind, Shape};
use pulsefire_core::tempo::TempoMap;

/// Bursts with at least this many pips are answered.
const LONG: u8 = 6;
/// Shortest gap between the first half's last shot and the answer, seconds.
const BREATH_SECS: f64 = 0.25;
/// Neither half is shorter than this many shots.
const HALF: u64 = 3;

/// The burst at `i` as its first half and its mirrored answer, if it is long
/// and the answer fits.
fn split(notes: &[Note], i: usize, tempo: &TempoMap, max_jump: f32) -> Option<(Note, Note)> {
    let head = notes[i];
    let Shape::Burst { n, step, dir } = head.shape else { return None };
    if n < LONG {
        return None;
    }
    let secs = |t: u64| tempo.tick_to_seconds(t);
    let shots = u64::from(n) + 1;
    // Shots left out for the breath: the fewest that make it long enough.
    let gap = (1..shots).find(|&d| secs(head.tick + (d + 1) * step) - secs(head.tick) >= BREATH_SECS)?;
    let first = (shots - gap).div_ceil(2);
    let second = shots - gap - first;
    if second < HALF {
        return None;
    }
    let a = Note { shape: Shape::Burst { n: (first - 1) as u8, step, dir }, ..head };
    let kind = match head.kind {
        NoteKind::Left => NoteKind::Right,
        NoteKind::Right => NoteKind::Left,
        k => k,
    };
    let b = mirrored(&Note { tick: head.tick + (first + gap) * step, kind, shape: Shape::Burst { n: (second - 1) as u8, step, dir }, ..head });
    // The other hand gets to the answer from its last shot before the burst.
    let h = side(&head)?;
    let last = notes[..i].iter().rev().filter(|m| m.kind != NoteKind::Mine).find(|m| side(m) == Some(1 - h) || matches!(m.shape, Shape::Twin { .. }));
    let from = last.map(|l| match l.shape {
        Shape::Twin { col2, row2 } if h == 0 => (f32::from(col2), row2),
        _ => l.pip_cell(l.pips().0),
    });
    if from.is_some_and(|c| cell_sweep_deg(c, b.pip_cell(0)) > max_jump) {
        return None;
    }
    Some((a, b))
}

/// Splits every long burst in `notes` (time order, mines included) that can
/// be answered, keeping the order.
pub(super) fn answer(notes: &mut Vec<Note>, tempo: &TempoMap, max_jump: f32) {
    let mut i = 0;
    while i < notes.len() {
        if let Some((a, b)) = split(notes, i, tempo, max_jump).filter(|(_, b)| !blocked(notes, i, b, tempo)) {
            notes[i] = a;
            // After everything due before it or with it, mines first as in
            // `kind_order`.
            let at = notes.partition_point(|m| m.tick < b.tick || (m.tick == b.tick && m.kind == NoteKind::Mine));
            notes.insert(at, b);
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song::{Song, CATALOGUE};
    use pulsefire_core::chart::Difficulty;
    use pulsefire_core::tempo::PPQ;

    const S16: u64 = PPQ as u64 / 4;

    fn long(tick: u64, n: u8, kind: NoteKind) -> Note {
        Note { shape: Shape::Burst { n, step: S16, dir: (0.5, 0.0) }, ..Note::tap(0, tick, kind, 0, 2.5) }
    }

    #[test]
    fn a_long_burst_is_answered_from_the_other_side() {
        // 120 BPM: a sixteenth is 0.125 s, so one pip makes the breath.
        let tempo = TempoMap::constant(120_000);
        let bar = 4 * PPQ as u64;
        let mut notes = vec![Note::tap(0, 0, NoteKind::Right, 5, 2.5), long(bar, 8, NoteKind::Any)];
        answer(&mut notes, &tempo, 60.0);
        assert_eq!(notes.len(), 3);
        assert_eq!((notes[1].col, notes[1].shape), (0, Shape::Burst { n: 3, step: S16, dir: (0.5, 0.0) }));
        assert_eq!((notes[2].tick, notes[2].col, notes[2].kind), (bar + 5 * S16, 6, NoteKind::Any));
        assert_eq!(notes[2].shape, Shape::Burst { n: 3, step: S16, dir: (-0.5, 0.0) });

        // A coloured answer takes the other colour.
        let mut coloured = vec![long(bar, 8, NoteKind::Left)];
        answer(&mut coloured, &tempo, 60.0);
        assert_eq!(coloured[1].kind, NoteKind::Right);

        // Faster, two pips make the breath, and seven shots leave too
        // little for the answer.
        let fast = TempoMap::constant(160_000);
        let mut nine = vec![long(bar, 8, NoteKind::Any)];
        answer(&mut nine, &fast, 60.0);
        assert_eq!((nine[0].pips().0, nine[1].pips().0, nine[1].tick), (3, 2, bar + 6 * S16));
        let mut seven = vec![long(bar, 6, NoteKind::Any)];
        answer(&mut seven, &fast, 60.0);
        assert_eq!(seven, vec![long(bar, 6, NoteKind::Any)]);

        // Short bursts stay whole.
        let mut short = vec![long(bar, 5, NoteKind::Any)];
        answer(&mut short, &tempo, 60.0);
        assert_eq!(short.len(), 1);

        // The other hand is too far away, or a mine or a shot waits by the
        // answer: the burst stays whole.
        let mut far = vec![Note::tap(0, 0, NoteKind::Right, 1, 0.0), long(bar, 8, NoteKind::Any)];
        answer(&mut far, &tempo, 30.0);
        assert_eq!(far.len(), 2);
        for kind in [NoteKind::Mine, NoteKind::Right] {
            let mut near = vec![long(bar, 8, NoteKind::Any), Note::tap(0, bar + 6 * S16, kind, 6, 2.5)];
            answer(&mut near, &tempo, 60.0);
            assert_eq!(near.len(), 2, "{kind:?}");
        }
    }

    /// Expert bursts of [`LONG`] pips or more, over the setlist.
    #[test]
    fn long_bursts_are_few_on_expert() {
        let (mut total, mut each) = (0, Vec::new());
        for spec in CATALOGUE {
            let c = Song::generate(spec).chart(Difficulty::Expert);
            let n = c.notes.iter().filter(|n| matches!(n.shape, Shape::Burst { n, .. } if n >= LONG)).count();
            total += n;
            each.push((spec.id, n));
        }
        // 162 before the answer, 43 of them in Second Wind and 30 in
        // Copper Circuit. What is left has a mine or a shot by the answer.
        assert!(total <= 60 && each.iter().all(|&(_, n)| n <= 20), "{total}: {each:?}");
    }
}
