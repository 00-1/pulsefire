//! The figures the two hands draw (GAME_DESIGN §5, Choreography): where a
//! phrase's targets sit across the grid, the paths of long notes, and the
//! quiet round the first of each kind. The tune's pitch still sets the rows
//! of its own notes. Plain arithmetic only, no trigonometry, so that every
//! machine gets the same chart.

use super::{cell_sweep_deg, hash3, BAR, BEAT};
use pulsefire_core::chart::{Difficulty, Note, NoteKind, Shape, MAX_PATH};
use pulsefire_core::tempo::TempoMap;

/// One figure lasts two bars. Both hands are on it at once, each side of a
/// moving centre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Figure {
    /// Both hands rise and open, then close again.
    Fan,
    /// The pair travels from one side to the other: turn with it.
    Sweep,
    /// One hand goes over the other like a steering wheel.
    Wheel,
    /// High and low change places every two beats.
    Seesaw,
    /// Up from wide to narrow.
    Ladder,
    /// The pair visits four corners.
    Square,
    /// The hands swap sides for two beats, twice. Hard and Expert only.
    Cross,
}

use Figure::*;

/// Every song goes through all of them, in an order of its own.
const DECK: [Figure; 7] = [Fan, Sweep, Cross, Wheel, Seesaw, Square, Ladder];

/// The `n`th figure of a song, never the same twice running.
pub(crate) fn nth(seed: u64, n: usize) -> Figure {
    // A stride that does not divide the deck visits all of it.
    let (start, stride) = (hash3(seed, 1, 21) as usize % 7, 1 + hash3(seed, 2, 21) as usize % 6);
    DECK[(start + n * stride) % 7]
}

/// Where a hand is, in cells from the middle of the grid, before the notes'
/// own heights: (columns to the right, rows up, whether the hands are crossed).
/// `off` is the place in the figure's two bars, `hand` 0 left or 1 right.
pub(crate) fn place(fig: Figure, diff: Difficulty, off: u64, hand: usize, mirror: bool) -> (f32, f32, bool) {
    let p = off as f32 / (2 * BAR) as f32;
    // 0 at both ends, 1 in the middle.
    let bow = 4.0 * p * (1.0 - p);
    let beat = off / BEAT;
    let fig = if fig == Cross && diff < Difficulty::Hard { Fan } else { fig };
    let crossed = fig == Cross && (beat / 2) % 2 == 1;
    // The pair's centre, then the right hand from it.
    let (cx, cy, w, h) = match fig {
        Fan => (0.0, bow - 0.5, 1.0 + 2.0 * bow, 0.0),
        Sweep => (3.2 * p - 1.6, 0.6 * bow - 0.3, 1.3, 0.0),
        Wheel => {
            let h = 2.4 * p - 1.2;
            (0.0, 0.0, 2.4 - 0.9 * h * h, h)
        }
        Seesaw => (0.0, 0.0, 2.0, if (beat / 2) % 2 == 0 { 0.8 } else { -0.8 }),
        Ladder => (0.0, 2.0 * p - 1.0, 2.8 - 1.8 * p, 0.0),
        Square => {
            let (x, y) = [(-1.2, 0.6), (1.2, 0.6), (1.2, -0.6), (-1.2, -0.6)][(beat / 2) as usize % 4];
            (x, y, 1.4, 0.0)
        }
        // The right hand passes over the left.
        Cross if crossed => (0.0, 0.0, -1.2, 0.6),
        Cross => (0.0, 0.0, 2.0, 0.0),
    };
    let wide = match diff {
        Difficulty::Easy => 0.7,
        Difficulty::Normal => 0.85,
        _ => 1.0,
    };
    let (side, turn) = (if hand == 0 { -1.0 } else { 1.0 }, if mirror { -1.0 } else { 1.0 });
    let col = turn * cx * wide + side * if crossed { w } else { (w * wide).max(1.0) };
    (col, (cy + turn * side * h) * wide, crossed)
}

/// Directions of a long note's parts: (out from the middle, up).
const BENDS: [[(f32, f32); 4]; 4] = [
    [(1.0, 0.0), (0.7, 0.7), (0.0, 1.0), (-0.7, 0.7)],
    [(0.7, -0.7), (1.0, 0.0), (0.7, 0.7), (0.0, 1.0)],
    [(0.7, 0.7), (0.7, -0.7), (0.7, 0.7), (0.7, -0.7)],
    [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)],
];

/// Fastest first part of a moving beam, degrees a second. The hand starts to
/// follow only when it sees the end of the beam move: at this speed one that
/// needs a quarter of a second is still inside the tube's grace.
pub(crate) fn first_dps(diff: Difficulty, dps: f32) -> f32 {
    let safe = match diff {
        Difficulty::Easy | Difficulty::Normal => 20.0,
        Difficulty::Hard => 19.0,
        Difficulty::Expert => 16.0,
    };
    dps.min(safe)
}

/// The path of a long note from `from`: bent if it is long enough, on its
/// hand's own side, and slow enough to follow (`dps`) in every part.
pub(crate) fn hold_path(h: u64, diff: Difficulty, hand: usize, from: (f32, f32), beats: u64, secs: f32, dps: f32) -> ([(f32, f32); MAX_PATH], u8) {
    let mut path = [(0.0, 0.0); MAX_PATH];
    path[0] = from;
    let most = match diff {
        Difficulty::Easy => 0,
        Difficulty::Normal => 2,
        Difficulty::Hard => 3,
        Difficulty::Expert => 4,
    };
    let parts = (beats as usize).min(most);
    if parts == 0 || h % 6 == 0 {
        return (path, 1);
    }
    let budget = dps * secs / parts as f32;
    // Cells out from the middle: the same for either hand.
    let side = if hand == 0 { -1.0 } else { 1.0 };
    let mut at = ((from.0 - 3.0) * side, from.1);
    // Towards the free space: back in from the edge, down from the top.
    let sx = if at.0 >= 2.0 { -1.0 } else { 1.0 };
    let sy = if at.1 >= 2.5 { -1.0 } else { 1.0 };
    let bend = BENDS[(h >> 8) as usize % BENDS.len()];
    let mut len = 1;
    for (k, &(dx, dy)) in bend[..parts].iter().enumerate() {
        let budget = if k == 0 { first_dps(diff, dps) * secs / parts as f32 } else { budget };
        let step = (budget / 12.0).min(2.0);
        let want = (dx * sx * step, dy * sy * step);
        let mut best = (f32::MAX, at);
        for dc in -2i32..=2 {
            for dr in -4i32..=4 {
                let to = (at.0 + dc as f32, at.1 + 0.5 * dr as f32);
                if (dc, dr) == (0, 0) || !(0.0..=3.0).contains(&to.0) || !(1.0..=4.0).contains(&to.1) || cell_sweep_deg(at, to) > budget {
                    continue;
                }
                let (ex, ey) = (dc as f32 - want.0, 0.5 * dr as f32 - want.1);
                // Never against the wanted way.
                if dc as f32 * want.0 + 0.5 * dr as f32 * want.1 > 0.0 && ex * ex + ey * ey < best.0 {
                    best = (ex * ex + ey * ey, to);
                }
            }
        }
        if best.0 == f32::MAX {
            if k > 0 || parts == 1 {
                // No room on this side of the grid.
                break;
            }
            // Too short to move gently: wait, then go.
            best.1 = at;
        }
        at = best.1;
        path[len] = (3.0 + side * at.0, at.1);
        len += 1;
    }
    // Only the wait was possible: a still beam.
    if len == 2 && path[1] == path[0] {
        path[1] = (0.0, 0.0);
        len = 1;
    }
    (path, len as u8)
}

/// Easy and Normal: the first of each kind of target comes alone, with no
/// other shot within this many ticks before it or after its end.
pub(crate) const ALONE: u64 = 2 * BEAT;

fn kind_of(s: &Shape) -> Option<usize> {
    match s {
        Shape::Tap => None,
        Shape::Twin { .. } => Some(0),
        Shape::Hold { .. } => Some(1),
        Shape::Burst { .. } => Some(2),
        Shape::Armour { .. } => Some(3),
        Shape::Split { .. } => Some(4),
        Shape::Guard { .. } => Some(5),
    }
}

/// Ticks of the first of each kind of target, in song order.
pub(crate) fn firsts(notes: &[Note]) -> Vec<u64> {
    let mut seen = [false; 6];
    notes.iter().filter(|n| kind_of(&n.shape).is_some_and(|k| !std::mem::replace(&mut seen[k], true))).map(|n| n.tick).collect()
}

/// Take away the single targets round the first of each kind. What is left
/// near it is another kind's first, or a shape that needs its notes.
pub(crate) fn introduce(notes: &mut Vec<Note>) {
    let new: Vec<(u64, u64)> = firsts(notes).iter().filter_map(|t| notes.iter().find(|n| n.tick == *t)).map(|n| (n.tick, n.end_tick())).collect();
    notes.retain(|n| n.shape != Shape::Tap || !new.iter().any(|&(a, e)| n.tick + ALONE > a && n.tick < e + ALONE));
}

/// How often a chart's hands cross, and whether any hand is thrown back and
/// forth: per hand, two wide moves in opposite directions within a beat.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Moves {
    pub crossed: usize,
    pub jerks: usize,
    /// Share of targets in the fullest half row.
    pub row: f32,
    /// Degrees the middle of the action swings, 10th to 90th percentile.
    pub turn: f32,
}

/// Wide enough to count as thrown, degrees.
const WIDE_DEG: f32 = 48.0;

pub(crate) fn moves(notes: &[Note], tempo: &TempoMap) -> Moves {
    let shots: Vec<&Note> = notes.iter().filter(|n| n.kind != NoteKind::Mine).collect();
    let mut out = Moves::default();
    for (kind, far) in [(NoteKind::Left, 1.0), (NoteKind::Right, -1.0)] {
        let mine: Vec<(f64, f32, f32)> = shots.iter().filter(|n| n.kind == kind).map(|n| (tempo.tick_to_seconds(n.tick), f32::from(n.col), n.row)).collect();
        out.crossed += mine.iter().filter(|n| (n.1 - 3.0) * far > 0.0).count();
        for w in mine.windows(3) {
            let (a, b) = ((w[1].1 - w[0].1, w[1].2 - w[0].2), (w[2].1 - w[1].1, w[2].2 - w[1].2));
            let wide = |d: (f32, f32)| cell_sweep_deg((0.0, 0.0), d) >= WIDE_DEG;
            out.jerks += usize::from(wide(a) && wide(b) && a.0 * b.0 + a.1 * b.1 < 0.0 && w[2].0 - w[0].0 < 1.0);
        }
    }
    let mut rows = [0usize; 8];
    let mut middle: Vec<f32> = Vec::new();
    for n in &shots {
        rows[(n.row * 2.0) as usize % 8] += 1;
        let near: Vec<f32> = shots.iter().filter(|m| m.tick.abs_diff(n.tick) <= BEAT).map(|m| f32::from(m.col) - 3.0).collect();
        middle.push(12.0 * near.iter().sum::<f32>() / near.len() as f32);
    }
    middle.sort_by(f32::total_cmp);
    if !shots.is_empty() {
        out.row = *rows.iter().max().unwrap_or(&0) as f32 / shots.len() as f32;
        let at = |q: usize| middle[(middle.len() - 1) * q / 10];
        out.turn = at(9) - at(1);
    }
    out
}
