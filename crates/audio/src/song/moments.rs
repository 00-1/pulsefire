//! Each song's signature moment (GAME_DESIGN §5): the two bars before its last
//! drop, written by hand. The lead plays every shot while the band steps back,
//! so the player's shots are the solo. Hard and Expert play all of it, Normal
//! its shots on the beats (a run's pips as taps where they are), Easy one
//! shot every two beats or more as plain taps.

use super::{cell_sweep_deg, BAR, BEAT, HOLD_TICK, S16};
use pulsefire_core::chart::{Difficulty, Note, NoteKind, Shape, MAX_PATH};
use pulsefire_core::tempo::TempoMap;
use std::collections::BTreeSet;

/// Length of a moment, ticks. It ends where the last drop starts.
pub(crate) const SPAN: u64 = 2 * BAR;

#[derive(Clone, Copy, Debug)]
enum Act {
    Tap,
    /// Both hands at once: the other half's place.
    Twin(u8, f32),
    /// More shots, 16ths between them, cells from one to the next.
    Burst(u8, u8, (f32, f32)),
    /// Length in 16ths, and the way after the head.
    Hold(u8, &'static [(f32, f32)]),
}

#[derive(Clone, Copy, Debug)]
struct Cue {
    /// 16ths from the start of the moment.
    at: u8,
    kind: NoteKind,
    col: u8,
    row: f32,
    act: Act,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Moment {
    cues: &'static [Cue],
    /// 16ths in which nothing but the riser plays.
    silence: (u8, u8),
}

const fn l(at: u8, col: u8, row: f32) -> Cue {
    Cue { at, kind: NoteKind::Left, col, row, act: Act::Tap }
}
const fn r(at: u8, col: u8, row: f32) -> Cue {
    Cue { at, kind: NoteKind::Right, col, row, act: Act::Tap }
}
const fn both(at: u8, left: (u8, f32), right: (u8, f32)) -> Cue {
    Cue { at, kind: NoteKind::Any, col: left.0, row: left.1, act: Act::Twin(right.0, right.1) }
}
const fn run(at: u8, from: (u8, f32), more: u8, step: u8, way: (f32, f32)) -> Cue {
    Cue { at, kind: NoteKind::Any, col: from.0, row: from.1, act: Act::Burst(more, step, way) }
}
const fn solo(cues: &'static [Cue]) -> Moment {
    Moment { cues, silence: (0, 0) }
}

/// A spiral: the hands circle each other and meet in the middle.
const GLASSWORK: Moment = solo(&[l(0, 0, 2.5), r(4, 6, 2.5), l(8, 1, 3.5), r(10, 5, 1.5), l(12, 2, 4.0), r(14, 4, 1.0), l(16, 3, 3.5), r(18, 3, 1.5), l(20, 2, 3.0), r(22, 4, 2.0), both(24, (2, 2.5), (4, 2.5))]);
/// A hammer: two-handed blows, lower and faster.
const EMBER_RELAY: Moment = solo(&[both(0, (1, 4.0), (5, 4.0)), both(8, (1, 3.0), (5, 3.0)), both(14, (2, 2.5), (4, 2.5)), both(20, (1, 2.0), (5, 2.0)), both(24, (2, 1.5), (4, 1.5)), both(28, (1, 1.0), (5, 1.0))]);
/// Petals: four runs open from the middle, one each way.
const STATIC_BLOOM: Moment = solo(&[run(0, (3, 2.5), 3, 2, (-0.5, 0.0)), run(8, (3, 2.5), 3, 2, (0.5, 0.0)), run(16, (3, 2.5), 3, 2, (0.0, 0.5)), run(24, (3, 2.5), 2, 2, (0.0, -0.5))]);
/// A lantern let go: one long beam floats up past the other hand.
const LANTERN_DRIFT: Moment = solo(&[
    Cue { at: 0, kind: NoteKind::Left, col: 1, row: 1.0, act: Act::Hold(24, &[(0.0, 2.0), (1.0, 3.0), (2.0, 4.0)]) },
    r(8, 5, 1.5),
    r(12, 4, 2.0),
    r(16, 5, 2.5),
    r(20, 4, 3.0),
    r(24, 5, 3.5),
]);
/// Crossed wires: the hands swap sides and swap back.
const COPPER_CIRCUIT: Moment = solo(&[l(0, 2, 2.0), r(4, 4, 2.0), l(8, 4, 3.5), r(12, 2, 1.5), l(16, 2, 3.5), r(18, 4, 1.5), l(22, 4, 1.5), r(26, 2, 3.5)]);
/// The undertow: a beam drags one hand down, then the swell.
const UNDERTOW: Moment = solo(&[
    Cue { at: 0, kind: NoteKind::Left, col: 1, row: 3.5, act: Act::Hold(16, &[(1.0, 2.5), (1.0, 1.0)]) },
    r(8, 5, 3.0),
    r(12, 5, 2.0),
    r(16, 5, 1.0),
    run(20, (4, 1.0), 4, 2, (0.0, 0.5)),
]);
/// Two layers pass each other, the near one low, the far one high.
const PARALLAX_ENGINE: Moment = solo(&[run(0, (1, 1.0), 5, 2, (0.5, 0.0)), r(12, 5, 3.0), run(16, (5, 4.0), 5, 2, (-0.5, 0.0)), l(28, 1, 2.0)]);
/// Moths: pairs flutter in and out, then settle on the lamp.
const MOTH_PARADE: Moment = solo(&[l(0, 1, 2.5), r(4, 5, 3.0), l(8, 2, 3.5), r(10, 4, 3.5), l(12, 1, 1.5), r(14, 5, 1.5), l(16, 2, 3.0), r(18, 4, 3.0), l(20, 1, 2.0), r(22, 5, 2.0), l(24, 3, 3.0), r(26, 3, 2.0)]);
/// S O S: three short, three long, three short.
const SALT_RADIO: Moment = solo(&[l(0, 2, 3.5), r(2, 3, 3.5), l(4, 4, 3.5), both(8, (1, 1.5), (5, 1.5)), both(12, (2, 1.5), (4, 1.5)), both(16, (1, 1.5), (5, 1.5)), r(22, 4, 3.5), l(24, 3, 3.5), r(26, 2, 3.5)]);
/// Two runways climb and open, the second from the other hand.
const SECOND_WIND: Moment = solo(&[l(0, 2, 1.0), r(2, 4, 1.5), l(4, 2, 2.0), r(6, 4, 2.5), l(8, 1, 3.0), r(10, 5, 3.5), l(12, 0, 4.0), r(16, 4, 1.0), l(18, 2, 1.5), r(20, 4, 2.0), l(22, 2, 2.5), r(24, 5, 3.0), l(26, 1, 3.5), r(28, 6, 4.0)]);
/// Stop time: three blows, only the riser, and one more.
const NIGHT_COURIER: Moment = Moment { cues: &[both(0, (1, 3.0), (5, 3.0)), both(6, (2, 2.0), (4, 2.0)), both(12, (0, 2.5), (6, 2.5)), both(24, (2, 1.5), (4, 1.5))], silence: (14, 24) };
/// The carousel: horses go all the way round, rising and falling in
/// threes.
const TIN_CAROUSEL: Moment = solo(&[
    run(0, (0, 2.0), 2, 1, (0.0, 0.5)),
    l(4, 1, 3.5),
    l(8, 3, 4.0),
    r(12, 4, 3.5),
    run(16, (6, 2.0), 2, 1, (0.0, -0.5)),
    r(20, 5, 1.0),
    run(24, (3, 2.0), 2, 1, (0.0, -0.5)),
]);

/// The moment of song `id`; none for the tutorial's.
pub(crate) fn of(id: &str) -> Option<Moment> {
    Some(match id {
        "glasswork" => GLASSWORK,
        "ember-relay" => EMBER_RELAY,
        "static-bloom" => STATIC_BLOOM,
        "lantern-drift" => LANTERN_DRIFT,
        "copper-circuit" => COPPER_CIRCUIT,
        "undertow" => UNDERTOW,
        "parallax-engine" => PARALLAX_ENGINE,
        "moth-parade" => MOTH_PARADE,
        "salt-radio" => SALT_RADIO,
        "second-wind" => SECOND_WIND,
        "night-courier" => NIGHT_COURIER,
        "tin-carousel" => TIN_CAROUSEL,
        _ => return None,
    })
}

impl Moment {
    /// Whether all but the riser is silent at `off` ticks into the moment.
    pub(crate) fn silent(&self, off: u64) -> bool {
        (u64::from(self.silence.0)..u64::from(self.silence.1)).contains(&(off / S16))
    }

    /// The solo: (ticks into the moment, row, length in ticks) of each note.
    pub(crate) fn solo(&self, mut f: impl FnMut(u64, f32, u64)) {
        for c in self.cues {
            let at = u64::from(c.at) * S16;
            match c.act {
                Act::Tap => f(at, c.row, BEAT / 2),
                Act::Twin(_, row2) => {
                    f(at, c.row, BEAT / 2);
                    // A third above when both hands are level.
                    f(at, if row2 == c.row { row2 + 0.5 } else { row2 }, BEAT / 2);
                }
                Act::Burst(more, step, way) => (0..=more).for_each(|k| f(at + u64::from(k * step) * S16, c.row + f32::from(k) * way.1, u64::from(step) * S16)),
                Act::Hold(len, _) => f(at, c.row, u64::from(len) * S16),
            }
        }
    }

    /// Its targets from tick `t0` on `diff`.
    pub(crate) fn notes(&self, t0: u64, diff: Difficulty) -> Vec<Note> {
        if diff == Difficulty::Easy {
            return self.easy(t0);
        }
        let normal = diff == Difficulty::Normal;
        let wanted = |c: &&Cue| diff >= Difficulty::Hard || normal && c.at % 4 == 0;
        let note = |c: &Cue| {
            let kind = if normal { NoteKind::Any } else { c.kind };
            let shape = match c.act {
                Act::Twin(col2, row2) => Shape::Twin { col2, row2 },
                Act::Burst(n, step, dir) => Shape::Burst { n, step: u64::from(step) * S16, dir },
                Act::Hold(len, way) => {
                    let mut path = [(0.0, 0.0); MAX_PATH];
                    path[0] = (f32::from(c.col), c.row);
                    path[1..=way.len()].copy_from_slice(way);
                    Shape::Hold { dur: u64::from(len) * S16 / HOLD_TICK * HOLD_TICK, path, len: way.len() as u8 + 1 }
                }
                _ => Shape::Tap,
            };
            Note { shape, ..Note::tap(0, t0 + u64::from(c.at) * S16, kind, c.col, c.row) }
        };
        // Normal shoots a run's pips one by one.
        let run = |c: &&Cue| normal && matches!(c.act, Act::Burst(..));
        let mut notes: Vec<Note> = self.cues.iter().filter(|c| wanted(c) && !run(c)).map(note).collect();
        if normal {
            notes.extend(self.cues.iter().filter(run).flat_map(|c| on_the_beats(c, t0)));
            notes.sort_by_key(|n| n.tick);
        }
        notes
    }
}

/// Normal's taps for a run: each of its pips on a beat, where the pip is,
/// so a petal, a climb or a passing layer keeps its way without the 16ths.
fn on_the_beats(c: &Cue, t0: u64) -> impl Iterator<Item = Note> + '_ {
    let (more, step, (dc, dr)) = match c.act {
        Act::Burst(more, step, way) => (more, step, way),
        _ => (0, 0, (0.0, 0.0)),
    };
    (0..=more).filter(move |k| (c.at + k * step) % 4 == 0).map(move |k| {
        let k_ = f32::from(k);
        let col = (f32::from(c.col) + k_ * dc).round().clamp(0.0, 6.0) as u8;
        let row = ((c.row + k_ * dr) * 2.0).round() / 2.0;
        Note::tap(0, t0 + u64::from(c.at + k * step) * S16, NoteKind::Any, col, row.clamp(1.0, 4.0))
    })
}

/// 16ths from one of Easy's taps to the next at the least: two beats.
const EASY_GAP: u8 = 8;
/// Easy's rows: the other difficulties use 1 to 4.
const EASY_ROWS: (f32, f32) = (1.5, 3.0);

impl Moment {
    /// Easy's taps: of the moment's shots, each two beats or more after the
    /// last and before the drop. A shot a beat after the last tap is its
    /// second hit, so the figure still ends where the music does. A twin's
    /// halves meet between them and a run's shots are where its pips are; a
    /// run Easy shoots only once is shot where it ends, so a petal or a
    /// climb still points its way. The figure is drawn at half size round the
    /// middle of Easy's rows, so a hand reaches each tap in time.
    fn easy(&self, t0: u64) -> Vec<Note> {
        // (16th, column, row, cue) of every shot.
        let mut shots: Vec<(u8, f32, f32, usize)> = self
            .cues
            .iter()
            .enumerate()
            .flat_map(|(i, c)| {
                let (more, step, (dc, dr)) = match c.act {
                    Act::Burst(more, step, way) => (more, step, way),
                    _ => (0, 0, (0.0, 0.0)),
                };
                let (col, row) = match c.act {
                    Act::Twin(col2, row2) => ((f32::from(c.col) + f32::from(col2)) / 2.0, (c.row + row2) / 2.0),
                    _ => (f32::from(c.col), c.row),
                };
                (0..=more).map(move |k| (c.at + k * step, col + f32::from(k) * dc, row + f32::from(k) * dr, i))
            })
            .collect();
        // A run can still be going when the next cue starts.
        shots.sort_by_key(|s| s.0);
        let mut taps: Vec<(u8, f32, f32, usize)> = Vec::new();
        for &(at, col, row, i) in &shots {
            if taps.last().is_none_or(|t| at >= t.0 + EASY_GAP) && u64::from(at + EASY_GAP) * S16 <= SPAN {
                taps.push((at, col, row, i));
            }
        }
        let once = |i: usize| taps.iter().filter(|t| t.3 == i).count() == 1;
        let mut notes: Vec<Note> = taps
            .iter()
            .map(|&(at, col, row, i)| match self.cues[i].act {
                Act::Burst(more, _, (dc, dr)) if once(i) => {
                    let c = &self.cues[i];
                    let k = f32::from(more);
                    easy(at, f32::from(c.col) + k * dc, c.row + k * dr, t0)
                }
                _ => easy(at, col, row, t0),
            })
            .collect();
        if let (Some(t), Some(last)) = (taps.last(), notes.last_mut()) {
            if shots.iter().any(|s| s.0 == t.0 + 4) {
                last.shape = Shape::Armour { n: 1, step: BEAT };
            }
        }
        notes
    }
}

/// One of Easy's taps, at 16th `at` of the moment, for a shot at `col`, `row`.
fn easy(at: u8, col: f32, row: f32, t0: u64) -> Note {
    let mid = (EASY_ROWS.0 + EASY_ROWS.1) / 2.0;
    // The way from the middle is rounded, not the column: `round` takes halves
    // up, which pulled the left side in and left the right one wide. A column
    // either side is as far as one hand gets across the figure in two beats.
    let col = (3.0 + ((col - 3.0) / 2.0).round()).clamp(2.0, 4.0) as u8;
    let row = (((mid + (row - 2.5) / 2.0) * 2.0).round() / 2.0).clamp(EASY_ROWS.0, EASY_ROWS.1);
    Note::tap(0, t0 + u64::from(at) * S16, NoteKind::Any, col, row)
}

/// Puts the moment `new`, from `t0`, in the place of what `notes` has there.
pub(crate) fn place(notes: &mut Vec<Note>, new: &[Note], t0: u64) {
    notes.retain(|n| !(t0..t0 + SPAN).contains(&n.tick));
    // Nothing from before reaches into it.
    for n in notes.iter_mut().filter(|n| n.tick < t0 && n.end_tick() + BEAT / 2 > t0) {
        n.shape = Shape::Tap;
    }
    notes.extend_from_slice(new);
    notes.sort_by_key(|n| n.tick);
}

/// Seconds a hand needs from one shot to the next in a moment: what the
/// moment's own figures are written for.
const HAND_SECS: f64 = 0.26;

/// The way in. The bar before a moment is the build's, charted without it,
/// so its last shots can leave both hands where neither gets to the solo's
/// first in time (Ember Relay's Normal hammer opens wide and high straight
/// after two low taps in the middle). Its shots are taken away from the last
/// one back, until two hands play the bar and the moment through, each move
/// within `max_jump` degrees and `HAND_SECS`. A hand is free before that bar,
/// unless it is still busy in it: a hold or run from before that keeps its
/// hand from the moment is cut to its head once the bar's own shots are gone.
pub(crate) fn lead_in(notes: &mut Vec<Note>, t0: u64, tempo: &TempoMap, max_jump: f32) {
    let lead = t0.saturating_sub(BAR)..t0;
    loop {
        let window: Vec<&Note> = notes.iter().filter(|n| in_the_way_in(n, lead.start, t0)).collect();
        if two_hands_reach(&window, t0, tempo, max_jump) {
            return;
        }
        if let Some(last) = notes.iter().rposition(|n| n.kind != NoteKind::Mine && lead.contains(&n.tick)) {
            notes.remove(last);
        } else if let Some(early) = notes.iter_mut().rev().find(|n| n.tick < lead.start && in_the_way_in(n, lead.start, t0)) {
            early.shape = Shape::Tap;
        } else {
            return;
        }
    }
}

/// A shot a hand plays in the bar from `start` or the moment from `t0`: one
/// in them, or a hold or run from before that reaches `start`.
fn in_the_way_in(n: &Note, start: u64, t0: u64) -> bool {
    n.kind != NoteKind::Mine && n.tick < t0 + SPAN && n.end_tick() >= start
}

/// Whether two hands get to every shot from `t0` on. A shot before `t0` that
/// no hand reaches is the build's own business: one hand takes it anyway.
fn two_hands_reach(notes: &[&Note], t0: u64, tempo: &TempoMap, max_jump: f32) -> bool {
    // (hand, first tick, first cell, last tick, last cell)
    type Shot = (Option<usize>, u64, (f32, f32), u64, (f32, f32));
    let mut shots: Vec<Shot> = Vec::new();
    for n in notes {
        let hand = match n.kind {
            NoteKind::Left => Some(0),
            NoteKind::Right => Some(1),
            _ => None,
        };
        let at = n.pip_cell(0);
        match n.shape {
            Shape::Twin { col2, row2 } => {
                let other = (f32::from(col2), row2);
                shots.push((Some(0), n.tick, at, n.tick, at));
                shots.push((Some(1), n.tick, other, n.tick, other));
            }
            Shape::Hold { path, len, .. } => shots.push((hand, n.tick, at, n.end_tick(), path[usize::from(len) - 1])),
            _ => {
                let (more, step) = n.pips();
                for k in 0..=more {
                    let (t, cell) = (n.tick + u64::from(k) * step, n.pip_cell(k));
                    shots.push((hand, t, cell, t, cell));
                }
            }
        }
    }
    shots.sort_by_key(|s| s.1);
    // Every pair of last shots the hands can have had so far.
    let mut states: BTreeSet<[Option<usize>; 2]> = BTreeSet::from([[None; 2]]);
    for (i, shot) in shots.iter().enumerate() {
        let hands = || [0, 1].into_iter().filter(|&h| shot.0.is_none_or(|own| own == h));
        let move_to = |state: &[Option<usize>; 2], h: usize| {
            let mut s = *state;
            s[h] = Some(i);
            s
        };
        let next: BTreeSet<_> = states
            .iter()
            .flat_map(|state| {
                hands().filter(|&h| {
                    state[h].is_none_or(|j| {
                        let last = &shots[j];
                        tempo.tick_to_seconds(shot.1) - tempo.tick_to_seconds(last.3) >= HAND_SECS && cell_sweep_deg(last.4, shot.2) <= max_jump
                    })
                })
                .map(move |h| move_to(state, h))
            })
            .collect();
        states = match next.is_empty() {
            true if shot.1 >= t0 => return false,
            true => states.iter().flat_map(|state| hands().map(move |h| move_to(state, h))).collect(),
            false => next,
        };
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song::{Song, CATALOGUE};
    use std::collections::BTreeSet;

    /// Easy shoots each song's figure too: plain taps two beats apart or
    /// more (the last may take a second hit), in Easy's rows, and no two songs
    /// alike.
    #[test]
    fn easy_plays_the_moment_in_plain_taps() {
        let mut figures = BTreeSet::new();
        for spec in CATALOGUE.into_iter().filter(|s| !s.tutorial) {
            let song = Song::generate(spec);
            let (_, t0) = song.moment().expect(spec.id);
            let chart = song.chart(Difficulty::Easy);
            let notes: Vec<&Note> = chart.notes.iter().filter(|n| (t0..t0 + SPAN).contains(&n.tick)).collect();
            assert!(notes.len() >= 3, "{}: {notes:?}", spec.id);
            let gap = u64::from(EASY_GAP) * S16;
            assert!(notes.windows(2).all(|w| w[1].tick - w[0].tick >= gap) && notes.last().unwrap().tick + gap <= t0 + SPAN, "{}: {notes:?}", spec.id);
            for n in &notes {
                assert!(matches!(n.shape, Shape::Tap | Shape::Armour { n: 1, .. }) && n.kind == NoteKind::Any, "{}: {n:?}", spec.id);
                assert!((EASY_ROWS.0..=EASY_ROWS.1).contains(&n.row), "{}: {n:?}", spec.id);
            }
            let figure: Vec<_> = notes.iter().map(|n| (n.tick - t0, n.col, (n.row * 2.0) as i32)).collect();
            assert!(figures.insert(figure), "{}: the same Easy moment as another song", spec.id);
        }
    }

    #[test]
    fn easy_meets_a_twin_in_its_middle_and_follows_a_run() {
        const TWIN: Moment = solo(&[both(4, (1, 4.0), (5, 3.0))]);
        const RUN: Moment = solo(&[run(0, (0, 1.0), 12, 1, (0.5, 0.5))]);
        const TAPS: Moment = solo(&[l(0, 6, 2.5), r(6, 0, 2.5), l(8, 0, 2.5), r(26, 3, 2.5)]);
        let taps = |m: Moment| m.easy(0).iter().map(|n| (n.tick / S16, n.col, n.row)).collect::<Vec<_>>();
        // Half size round column 3, row 2.25.
        assert_eq!(taps(TWIN), [(4, 3, 3.0)]);
        // A run's pips two beats apart; nothing in the last two beats.
        assert_eq!(taps(RUN), [(0, 2, 1.5), (8, 4, 3.0)]);
        assert_eq!(taps(TAPS), [(0, 4, 2.5), (8, 2, 2.5)]);
        // A shot a beat after the last tap is its second hit.
        let n = RUN.easy(0)[1];
        assert_eq!(n.shape, Shape::Armour { n: 1, step: BEAT });
        assert_eq!(TAPS.easy(0)[1].shape, Shape::Tap);
    }

    #[test]
    fn easy_reaches_as_far_left_as_right() {
        let col = |c: u8| easy(0, f32::from(c), 2.5, 0).col;
        assert_eq!((0..=6).map(col).collect::<Vec<_>>(), [2, 2, 2, 3, 4, 4, 4]);
        for c in 0..=12u8 {
            let c = f32::from(c) / 2.0;
            assert_eq!(easy(0, c, 2.5, 0).col, 6 - easy(0, 6.0 - c, 2.5, 0).col, "column {c} and its mirror");
        }
    }

    /// A shot that comes while a run is still going is taken in its turn.
    #[test]
    fn easy_takes_overlapping_cues_in_order_of_time() {
        const OVER: Moment = solo(&[run(0, (3, 2.5), 12, 1, (0.0, 0.0)), l(5, 0, 2.5)]);
        let at: Vec<u64> = OVER.easy(0).iter().map(|n| n.tick / S16).collect();
        assert_eq!(at, [0, 8]);
        const LATE: Moment = solo(&[run(2, (3, 2.5), 8, 2, (0.0, 0.0)), l(1, 0, 2.5)]);
        assert_eq!(LATE.easy(0)[0].tick / S16, 1, "the first shot opens the figure");
    }

    /// A run Easy shoots once is shot where it ends: Static Bloom's four
    /// petals open to four sides instead of four taps on the centre.
    #[test]
    fn easy_shoots_a_lone_run_at_its_tip() {
        const PETAL: Moment = solo(&[run(0, (3, 2.5), 3, 2, (-1.0, 0.5))]);
        let taps = |m: Moment| m.easy(0).iter().map(|n| (n.tick / S16, n.col, n.row)).collect::<Vec<_>>();
        // Head's time, tip's place (column 0, row 4) at half size.
        assert_eq!(taps(PETAL), [(0, 2, 3.0)]);
        // A run Easy shoots more than once keeps each pip where it is.
        const LONG: Moment = solo(&[run(0, (0, 1.0), 12, 1, (0.5, 0.5))]);
        assert_eq!(taps(LONG), [(0, 2, 1.5), (8, 4, 3.0)]);
        let bloom = taps(STATIC_BLOOM);
        assert_eq!(bloom, [(0, 2, 2.5), (8, 4, 2.5), (16, 3, 3.0), (24, 3, 2.0)]);
    }

    /// Normal shoots a run's pips that fall on beats, each where it is, so
    /// Static Bloom's petals open instead of four taps on the centre.
    #[test]
    fn normal_follows_a_run_on_the_beats() {
        let taps = |m: Moment| m.notes(0, Difficulty::Normal).iter().map(|n| (n.tick / S16, n.col, n.row, n.shape)).collect::<Vec<_>>();
        let plain = |v: Vec<(u64, u8, f32, Shape)>| v.into_iter().map(|(t, c, r, s)| (s == Shape::Tap).then_some((t, c, r))).collect::<Option<Vec<_>>>();
        let bloom = plain(taps(STATIC_BLOOM)).expect("plain taps");
        assert_eq!(bloom, [(0, 3, 2.5), (4, 2, 2.5), (8, 3, 2.5), (12, 4, 2.5), (16, 3, 2.5), (20, 3, 3.5), (24, 3, 2.5), (28, 3, 1.5)]);
        // The near layer runs low to the right, the far one high to the left.
        let parallax = plain(taps(PARALLAX_ENGINE)).expect("plain taps");
        assert_eq!(parallax, [(0, 1, 1.0), (4, 2, 1.0), (8, 3, 1.0), (12, 5, 3.0), (16, 5, 4.0), (20, 4, 4.0), (24, 3, 4.0), (28, 1, 2.0)]);
        // Undertow's swell rises after its beam.
        let swell: Vec<_> = taps(UNDERTOW).into_iter().filter(|t| t.0 >= 20).map(|t| (t.0, t.1, t.2)).collect();
        assert_eq!(swell, [(20, 4, 1.0), (24, 4, 2.0), (28, 4, 3.0)]);
        // Holds and twins stay what they are.
        assert!(matches!(taps(UNDERTOW)[0].3, Shape::Hold { .. }));
        assert!(taps(EMBER_RELAY).iter().all(|t| matches!(t.3, Shape::Twin { .. })));
    }

    /// Two hands get from the bar before every moment into its first shots,
    /// on every difficulty, and the way in keeps most of its shots.
    #[test]
    fn hands_get_into_every_moment() {
        use crate::song::Rules;
        for spec in CATALOGUE.into_iter().filter(|s| !s.tutorial) {
            let song = Song::generate(spec);
            let (m, t0) = song.moment().expect(spec.id);
            for d in Difficulty::ALL {
                let chart = song.chart(d);
                let window: Vec<&Note> = chart.notes.iter().filter(|n| in_the_way_in(n, t0 - BAR, t0)).collect();
                assert!(two_hands_reach(&window, t0, &song.tempo, Rules::for_difficulty(d).max_jump), "{} {d:?}: {window:?}", spec.id);
                let lead = window.iter().filter(|n| (t0 - BAR..t0).contains(&n.tick)).count();
                // Hard and Expert open on their written figure with a shot
                // in the bar before; Easy and Normal may rest there.
                if d >= Difficulty::Hard {
                    assert!(lead >= 1, "{} {d:?}", spec.id);
                }
                // The moment itself is never touched.
                let written: BTreeSet<u64> = m.notes(t0, d).iter().map(|n| n.tick).collect();
                let kept: BTreeSet<u64> = window.iter().filter(|n| n.tick >= t0).map(|n| n.tick).collect();
                assert_eq!(kept, written, "{} {d:?}", spec.id);
            }
        }
    }

    #[test]
    fn the_way_in_gives_way_to_a_wide_opening() {
        let tempo = TempoMap::constant(120_000);
        let tap = |tick, col, row| Note::tap(0, tick, NoteKind::Any, col, row);
        // A hammer wide and high, two beats after two low taps in the middle.
        let hammer = Note { shape: Shape::Twin { col2: 5, row2: 4.0 }, ..tap(BAR, 1, 4.0) };
        let mut notes = vec![tap(0, 3, 1.0), tap(BAR / 2, 3, 1.0), hammer];
        lead_in(&mut notes, BAR, &tempo, 36.0);
        assert_eq!(notes, [hammer]);
        // Taps a hand can come from stay, as do mines.
        let mine = Note { kind: NoteKind::Mine, ..tap(BAR / 2 + BEAT, 3, 1.0) };
        let mut notes = vec![tap(0, 1, 3.0), tap(BAR / 2, 5, 3.0), mine, hammer];
        let kept = notes.clone();
        lead_in(&mut notes, BAR, &tempo, 36.0);
        assert_eq!(notes, kept);
        // Only the last goes when that is enough.
        let mut notes = vec![tap(0, 1, 3.0), tap(BAR / 2, 3, 1.0), hammer];
        lead_in(&mut notes, BAR, &tempo, 36.0);
        assert_eq!(notes, [tap(0, 1, 3.0), hammer]);
        // A build that trips over itself is not the moment's to mend.
        let clash = [Note { kind: NoteKind::Left, ..tap(0, 6, 1.0) }, Note { kind: NoteKind::Left, ..tap(S16, 1, 3.0) }];
        let mut notes = [clash.as_slice(), &[tap(BAR / 2, 5, 3.0), hammer]].concat();
        let kept = notes.clone();
        lead_in(&mut notes, BAR, &tempo, 36.0);
        assert_eq!(notes, kept);
    }

    /// A hold from before the bar still holds its hand in it: drawn low to the
    /// far right, its end leaves the left hand nowhere near the hammer. The
    /// bar's own shots go first, then the hold is shot as a tap.
    #[test]
    fn a_hold_into_the_way_in_lets_go_of_its_hand() {
        let tempo = TempoMap::constant(120_000);
        let tap = |tick, col, row| Note::tap(0, tick, NoteKind::Any, col, row);
        let hammer = Note { shape: Shape::Twin { col2: 5, row2: 4.0 }, ..tap(BAR, 1, 4.0) };
        let mut path = [(0.0, 0.0); MAX_PATH];
        path[..2].copy_from_slice(&[(1.0, 4.0), (6.0, 1.0)]);
        let hold = Note { kind: NoteKind::Left, shape: Shape::Hold { dur: BAR / 2 + BEAT, path, len: 2 }, ..tap(BAR / 2, 1, 4.0) };
        let t0 = 2 * BAR;
        let hammer = Note { tick: t0, ..hammer };
        // Its end alone is in the bar before, and was not seen before.
        assert!(hold.tick < t0 - BAR && hold.end_tick() > t0 - BAR);
        let right = Note { kind: NoteKind::Right, ..tap(t0 - BEAT, 5, 3.0) };
        let mut notes = vec![hold, right, hammer];
        lead_in(&mut notes, t0, &tempo, 36.0);
        // The right hand's tap never was the trouble, but went first.
        assert_eq!(notes, [Note { shape: Shape::Tap, ..hold }, hammer]);
        // A hold that ends where the hammer's hand can come from stays.
        let mut near = [(0.0, 0.0); MAX_PATH];
        near[..2].copy_from_slice(&[(6.0, 1.0), (1.0, 3.5)]);
        let back = Note { col: 6, row: 1.0, shape: Shape::Hold { dur: BAR / 2 + BEAT, path: near, len: 2 }, ..hold };
        let mut notes = vec![back, hammer];
        lead_in(&mut notes, t0, &tempo, 36.0);
        assert_eq!(notes, [back, hammer]);
    }
}
