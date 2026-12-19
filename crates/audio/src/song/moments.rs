//! Each song's signature moment (GAME_DESIGN §5): the two bars before its last
//! drop, written by hand. The lead plays every shot while the band steps back,
//! so the player's shots are the solo. Hard and Expert play all of it, Normal
//! its notes on the beats. Easy keeps the plain build.

use super::{BAR, BEAT, HOLD_TICK, S16};
use pulsefire_core::chart::{Difficulty, Note, NoteKind, Shape, MAX_PATH};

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
const SALT_RADIO: Moment = solo(&[l(0, 2, 3.5), r(2, 3, 3.5), l(4, 4, 3.5), both(8, (2, 1.5), (4, 1.5)), both(12, (1, 1.5), (5, 1.5)), both(16, (0, 1.5), (6, 1.5)), r(22, 4, 3.5), l(24, 3, 3.5), r(26, 2, 3.5)]);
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
    r(12, 5, 3.5),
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
        let normal = diff == Difficulty::Normal;
        let wanted = |c: &&Cue| diff >= Difficulty::Hard || normal && c.at % 4 == 0;
        let note = |c: &Cue| {
            let kind = if normal { NoteKind::Any } else { c.kind };
            let shape = match c.act {
                Act::Twin(col2, row2) => Shape::Twin { col2, row2 },
                Act::Burst(n, step, dir) if !normal => Shape::Burst { n, step: u64::from(step) * S16, dir },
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
        self.cues.iter().filter(wanted).map(note).collect()
    }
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
