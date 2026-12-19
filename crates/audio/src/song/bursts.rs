//! Route each burst toward the next shot on its starting side, once
//! holds, twins and mines have settled. All costs use tenths of a cell
//! so ties (including mirrored phrases) resolve identically across CPUs.

use super::BEAT;
use pulsefire_core::chart::{Note, NoteKind, Shape};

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

pub(super) fn steer(mut notes: &mut [Note]) {
    // Mines count from before the burst as well as after it.
    let mines: Vec<Note> = notes.iter().filter(|n| n.kind == NoteKind::Mine).copied().collect();
    while let Some((head, following)) = notes.split_first_mut() {
        notes = following;
        let Shape::Burst { n, step, dir } = head.shape else { continue };
        let Some(left) = left_side(head) else { continue };
        let end = head.end_tick();
        let next = notes.iter().take_while(|a| a.tick <= end + 2 * BEAT).find_map(|a| match a.shape {
            _ if a.kind == NoteKind::Mine => None,
            Shape::Twin { col2, row2 } if !left => Some(cell(col2, row2)),
            _ if left_side(a) == Some(left) => Some(cell(a.col, a.row)),
            _ => None,
        });
        let Some(goal) = next else { continue };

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
            if mines.iter().any(|m| m.tick + 2 * BEAT >= head.tick && m.tick <= end + 2 * BEAT && within(m.col, m.row, 57)) {
                continue;
            }
            if notes
                .iter()
                .take_while(|a| a.tick <= end + BEAT)
                .any(|a| near(a.col, a.row) || matches!(a.shape, Shape::Twin { col2, row2 } if near(col2, row2)))
            {
                continue;
            }
            head.shape = Shape::Burst { n, step, dir: (dx as f32 / 10.0, dy as f32 / 10.0) };
            best = cost;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song::{cell_sweep_deg, Song, CATALOGUE};
    use pulsefire_core::chart::Difficulty;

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
