//! Route each burst or splitter toward the next shot on its starting side, once
//! holds, twins and mines have settled. All costs use tenths of a cell
//! so ties (including mirrored phrases) resolve identically across CPUs.

use super::{in_the_way, BEAT, MINE_CELLS};
use pulsefire_core::chart::{Note, NoteKind, Shape};
use pulsefire_core::modifier::one_hand_lanes;

fn cell(col: u8, row: f32) -> (i32, i32) {
    (10 * i32::from(col), (10.0 * row) as i32)
}

fn distance_sq((x, y): (i32, i32), (u, v): (i32, i32)) -> i32 {
    (x - u).pow(2) + (y - v).pow(2)
}

/// Whose the note is: its colour's hand, else the hand on its side. `true`
/// for the left, nothing for a neutral one in the middle.
fn left_side(n: &Note) -> Option<bool> {
    match n.kind {
        NoteKind::Left => Some(true),
        NoteKind::Right => Some(false),
        _ if n.col == 3 => None,
        _ => Some(n.col < 3),
    }
}

/// True if `m` is in the way of `n`, or a wide shot at one of `n`'s parts
/// sets it off, in the narrower lanes of 1 HAND.
fn one_hand_close(m: &Note, n: &Note) -> bool {
    let (m, n) = (one_hand_lanes(m), one_hand_lanes(n));
    in_the_way(&m, &n)
        || (0..=n.pips().0).any(|k| {
            let (col, row) = n.pip_cell(k);
            let (x, y) = (col - f32::from(m.col), row - m.row);
            x * x + y * y < MINE_CELLS * MINE_CELLS
        })
}

pub(super) fn steer(mut notes: &mut [Note]) {
    // Mines count from before the burst as well as after it.
    let mines: Vec<Note> = notes.iter().filter(|n| n.kind == NoteKind::Mine).copied().collect();
    while let Some((head, following)) = notes.split_first_mut() {
        notes = following;
        if !matches!(head.shape, Shape::Burst { .. } | Shape::Split { .. }) {
            continue;
        }
        let Some(left) = left_side(head) else { continue };
        let end = head.end_tick();
        let next = notes.iter().take_while(|a| a.tick <= end + 2 * BEAT).find_map(|a| match a.shape {
            _ if a.kind == NoteKind::Mine => None,
            Shape::Twin { col2, row2 } if !left => Some(cell(col2, row2)),
            _ if left_side(a) == Some(left) => Some(cell(a.col, a.row)),
            _ => None,
        });
        let Some(goal) = next else { continue };

        let (n, step, dir) = match head.shape {
            Shape::Split { step, dir } => {
                steer_split(head, step, dir, goal, notes, &mines);
                continue;
            }
            Shape::Burst { n, step, dir } => (n, step, dir),
            _ => continue,
        };
        // Try the original inward sweep first. A 3-4-5 diagonal travels
        // exactly as far as the horizontal or vertical half-cell step.
        let (x, y) = cell(head.col, head.row);
        let sign = if dir.0 > 0.0 { 1 } else { -1 };
        let dirs = [(5, 0), (4, 3), (4, -3), (-4, 3), (-4, -3), (-5, 0), (0, 5), (0, -5)];
        let limit = distance_sq((x + sign * 5 * i32::from(n), y), goal);
        // Accept a tie with a blocked original, never a longer return.
        // If nothing qualifies, leave the original in place.
        let mut best = limit + 1;
        for (inward, dy) in dirs {
            let dx = sign * inward;
            let pip = |k: u8| (x + dx * i32::from(k), y + dy * i32::from(k));
            let (u, v) = pip(n);
            let cost = distance_sq((u, v), goal);
            if cost >= best || !(0..=60).contains(&u) || !(10..=40).contains(&v) {
                continue;
            }
            // Don't run over another head or mine arriving within a beat.
            let within = |c, r, sq| (1..=n).any(|k| distance_sq(pip(k), cell(c, r)) < sq);
            let near = |c, r| within(c, r, 25);
            // A mine needs three quarters of a cell: a wide shot sets it off.
            // Two beats are at least half a second in every song.
            let shape = Shape::Burst { n, step, dir: (dx as f32 / 10.0, dy as f32 / 10.0) };
            let candidate = Note { shape, ..*head };
            if mines.iter().any(|m| m.tick + 2 * BEAT >= head.tick && m.tick <= end + 2 * BEAT && (within(m.col, m.row, 57) || one_hand_close(m, &candidate))) {
                continue;
            }
            if crowded(notes, end, near) {
                continue;
            }
            head.shape = shape;
            best = cost;
        }
    }
}

fn crowded(notes: &[Note], end: u64, near: impl Fn(u8, f32) -> bool) -> bool {
    notes.iter().take_while(|a| a.tick <= end + BEAT).any(|a| {
        near(a.col, a.row) || matches!(a.shape, Shape::Twin { col2, row2 } if near(col2, row2))
    })
}

// Both shards wait in view. Keep a clear left/right split and the
// two-cell span. Change their order or tilt only for a shorter exit.
fn steer_split(
    head: &mut Note,
    step: u64,
    dir: (f32, f32),
    goal: (i32, i32),
    notes: &[Note],
    mines: &[Note],
) {
    let (x, y) = cell(head.col, head.row);
    let end = head.end_tick();
    let sign = if dir.0 > 0.0 { 1 } else { -1 };
    let mut best = distance_sq((x - (dir.0 * 10.0) as i32, y - (dir.1 * 10.0) as i32), goal);
    for (dx, dy) in [(10, 0), (-10, 0), (8, 6), (8, -6), (-8, 6), (-8, -6)] {
        let dx = dx * sign;
        let shards = [(x + dx, y + dy), (x - dx, y - dy)];
        let cost = distance_sq(shards[1], goal);
        if cost >= best || shards.iter().any(|&(_, v)| !(10..=40).contains(&v)) {
            continue;
        }
        let near = |c, r, sq| shards.iter().any(|&p| distance_sq(p, cell(c, r)) < sq);
        if crowded(notes, end, |c, r| near(c, r, 25)) {
            continue;
        }
        let shape = Shape::Split {
            step,
            dir: (dx as f32 / 10.0, dy as f32 / 10.0),
        };
        let candidate = Note { shape, ..*head };
        if mines.iter().any(|m| {
            m.tick + 2 * BEAT >= head.tick
                && m.tick <= end + 2 * BEAT
                && (in_the_way(m, &candidate) || near(m.col, m.row, 57) || one_hand_close(m, &candidate))
        }) {
            continue;
        }
        head.shape = shape;
        best = cost;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song::{cell_sweep_deg, Song, CATALOGUE};
    use pulsefire_core::chart::Difficulty;

    #[test]
    fn splitter_leads_into_the_next_twin_unless_the_other_shard_is_blocked() {
        let split = Note { shape: Shape::Split { step: BEAT / 2, dir: (-1.0, 0.0) }, ..Note::tap(1, BEAT, NoteKind::Left, 3, 2.0) };
        let twin = |row2| Note { shape: Shape::Twin { col2: 4, row2 }, ..Note::tap(2, 3 * BEAT, NoteKind::Any, 1, 3.5) };
        let mut clear = [split, twin(3.0)];
        steer(&mut clear);
        assert_eq!(clear[0].pip_cell(2), (2.2, 2.6));

        // The same tilt puts the first shard on the right partner or
        // beside a mine. Swap the horizontal order instead.
        let mine = Note::tap(3, BEAT / 2, NoteKind::Mine, 4, 1.0);
        let mut blocked = [split, twin(1.5)];
        let mut mined = [mine, split, twin(3.0)];
        steer(&mut blocked);
        steer(&mut mined);
        assert_eq!(blocked[0].pip_cell(2), (2.0, 2.0));
        assert_eq!(mined[1], blocked[0]);
    }

    #[test]
    fn burst_exits_shorten_returns_and_mirror_with_the_music() {
        let mut saved = 0.0;
        let mut total = 0.0;
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            for diff in Difficulty::ALL {
                let mut chart = song.chart(diff);
                // A signature moment's runs are written, not steered.
                if let Some((_, t0)) = song.moment() {
                    chart.notes.retain(|n| !(t0..t0 + super::super::moments::SPAN).contains(&n.tick));
                }
                let mut answer = chart.mirrored();
                for b in &mut answer.notes {
                    if let Shape::Burst { dir, .. } = &mut b.shape {
                        // Middle heads are mirrored, not rebuilt.
                        *dir = match b.col {
                            3 => (dir.0, 0.0),
                            c => (if c < 3 { 0.5 } else { -0.5 }, 0.0),
                        };
                    }
                }
                steer(&mut answer.notes);
                assert_eq!(answer.notes, chart.mirrored().notes);
                for (i, b) in chart.notes.iter().enumerate() {
                    let Shape::Burst { n, .. } = b.shape else { continue };
                    let (x, y) = b.pip_cell(0);
                    let exit = b.pip_cell(n);
                    assert!((cell_sweep_deg((x, y), exit) - 6.0 * f32::from(n)).abs() < 0.001);
                    let Some(left) = left_side(b) else { continue };
                    let old = (x + if x <= 3.0 { 0.5 } else { -0.5 } * f32::from(n), y);
                    for a in &chart.notes[i + 1..] {
                        if a.kind == NoteKind::Mine {
                            continue;
                        }
                        let goal = match a.shape {
                            Shape::Twin { col2, row2 } if !left => (f32::from(col2), row2),
                            _ if left_side(a) == Some(left) => a.pip_cell(0),
                            _ => continue,
                        };
                        let before = cell_sweep_deg(old, goal);
                        let after = cell_sweep_deg(exit, goal);
                        assert!(after <= before + 0.001, "{} {diff:?} {}", spec.id, b.id);
                        saved += before - after;
                        total += before;
                        break;
                    }
                }
            }
        }
        assert!(saved > total * 0.15, "{saved} degrees saved of {total}");
    }
}
