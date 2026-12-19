//! Where mines go (GAME_DESIGN §5 step 6). A mine only matters where a gun
//! passes: each sits on the way a hand is about to go, and in drops some
//! come in pairs, a gate with a target in the middle. None is close enough
//! to a shot for a slightly wide one to set it off, with one hand or two.

use super::{grazed, hash3, in_the_way, unit, Section, Song, BAR, BEAT, S16};
use pulsefire_core::chart::{Difficulty, Note, NoteKind, Shape};
use pulsefire_core::geom::length;
use pulsefire_core::modifier::one_hand_lanes;

/// Bars of a drop with room for one gate.
fn gate_bars(d: Difficulty) -> Option<u64> {
    match d {
        Difficulty::Easy | Difficulty::Normal => None,
        Difficulty::Hard => Some(8),
        Difficulty::Expert => Some(4),
    }
}

/// Ticks from a mine to either end of a way past it at the most: after a longer rest the gun is anywhere.
const PATH_TICKS: u64 = 2 * BEAT;
/// A mine this near a path, in cells, is on it.
pub(crate) const ON_WAY: f32 = 1.0;

/// The ways the two hands go past `t`. They take turns, so one goes from the
/// last shot but one to the next, the other from the last to the next but one.
fn paths<'a>(shots: &'a [&Note], t: u64) -> impl Iterator<Item = [(f32, f32); 2]> + 'a {
    let i = shots.partition_point(|n| n.tick < t);
    let end = |n: &Note| n.pip_cell(n.pips().0);
    [(i.checked_sub(2), i), (i.checked_sub(1), i + 1)].into_iter().filter_map(move |(a, b)| {
        let (a, b) = (shots.get(a?)?, shots.get(b)?);
        (t.abs_diff(a.end_tick()) <= PATH_TICKS && b.tick - t <= PATH_TICKS).then(|| [end(a), (f32::from(b.col), b.row)])
    })
}

/// Cells from `p` to the line between a path's ends.
fn off([a, b]: [(f32, f32); 2], p: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let k = if l2 > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    length(a.0 + dx * k - p.0, a.1 + dy * k - p.1)
}

/// How far a mine is from the nearest way a hand goes past it, in cells.
/// None in a rest with no way through.
pub(crate) fn off_way(shots: &[&Note], mine: &Note) -> Option<f32> {
    paths(shots, mine.tick).map(|p| off(p, (f32::from(mine.col), mine.row))).min_by(f32::total_cmp)
}

/// Two mines round `n` at `tick`: side by side, above and below, or aslant.
fn gate(n: &Note, tick: u64, turn: u64) -> impl Iterator<Item = [Note; 2]> {
    let (col, row) = (i16::from(n.col), n.row);
    (0..4).filter_map(move |k| {
        let (dc, dr) = [(1i16, 0.0f32), (0, 1.0), (1, 1.0), (1, -1.0)][((k + turn) % 4) as usize];
        let at = |s: i16| {
            let (c, r) = (col + s * dc, row + f32::from(s) * dr);
            ((0..7).contains(&c) && (1.0..=4.0).contains(&r)).then(|| Note::tap(0, tick, NoteKind::Mine, c as u8, r))
        };
        Some([at(-1)?, at(1)?])
    })
}

impl Song {
    /// `shots` are the ticks with a shot on them, pips included; `solo`
    /// marks the notes of the song's signature moment.
    pub(super) fn mines(&self, d: Difficulty, chance: f32, shots: &[u64], notes: &[Note], solo: &dyn Fn(u64) -> bool) -> Vec<Note> {
        let mut mines: Vec<Note> = Vec::new();
        if chance <= 0.0 {
            return mines;
        }
        let seed = self.spec.seed ^ ((d as u64 + 1) << 40);
        let heads: Vec<&Note> = notes.iter().collect();
        let narrowed: Vec<Note> = notes.iter().map(one_hand_lanes).collect();
        let free = |m: &Note| {
            let clear = |m: &Note, of: &[Note]| !of.iter().any(|n| in_the_way(m, n) || grazed(m, n, &self.tempo));
            clear(m, notes) && clear(&one_hand_lanes(m), &narrowed)
        };
        let clearance = |t: u64| {
            let i = shots.partition_point(|&shot| shot < t);
            shots[i.saturating_sub(1)..(i + 1).min(shots.len())].iter().map(|shot| shot.abs_diff(t)).min().unwrap_or(u64::MAX)
        };
        // 12/8 has nothing to dodge between its thirds.
        let step = |t: u64| self.spec.feel != super::Feel::Triple || super::Feel::Triple.has_step(t % BAR / S16);

        // Gates first: they need a target with room on both sides.
        if let Some(every) = gate_bars(d) {
            let mut from = 0;
            for (b, _) in self.bar_sections.iter().enumerate().filter(|(_, s)| **s == Section::Drop) {
                let t0 = b as u64 * BAR;
                if t0 < from {
                    continue;
                }
                let found = notes
                    .iter()
                    .filter(|n| (t0..t0 + BAR).contains(&n.tick) && n.shape == Shape::Tap && !solo(n.tick))
                    // Just behind the target, so they hang there as it is shot.
                    .filter_map(|n| (1..=4).map(|k| n.tick + k * S16).find(|&t| step(t) && clearance(t) >= BEAT / 4).map(|t| (n, t)))
                    .filter_map(|(n, t)| gate(n, t, hash3(seed, n.tick, 6)).find(|g| g.iter().all(free)).map(|g| (n, g)))
                    .min_by_key(|(n, _)| (n.tick % BEAT, hash3(seed, n.tick, 7)));
                if let Some((_, g)) = found {
                    mines.extend(g);
                    from = t0 + every * BAR;
                }
            }
        }

        // Then single ones on rests.
        for b in 0..self.bars {
            if !matches!(self.bar_sections[b as usize], Section::Drop | Section::Verse) || unit(hash3(seed, u64::from(b), 3)) >= chance {
                continue;
            }
            // The off-beat 16th in this bar farthest from any note.
            let t0 = u64::from(b) * BAR;
            let tick = (0..16).map(|i| t0 + i * S16).filter(|&t| step(t) && t % BEAT != 0).max_by_key(|&t| (clearance(t).min(BEAT), hash3(seed, t, 4))).unwrap_or(t0 + BEAT / 2);
            if clearance(tick) < BEAT / 4 || mines.iter().any(|n| n.tick.abs_diff(tick) < BAR) {
                continue;
            }
            // Of the 25 middle cells (rows 1.5 to 3.5) that no shot passes close to, the
            // one nearest to the way a hand goes.
            let h = hash3(seed, tick, 5);
            let at = |c: u64| Note::tap(0, tick, NoteKind::Mine, 1 + (c % 5) as u8, 1.5 + (c / 5) as f32 * 0.5);
            let cell = (0..25).map(|k| at((h + 7 * k) % 25)).filter(free).min_by_key(|m| off_way(&heads, m).map_or(0, |o| (o * 4.0) as u32));
            mines.extend(cell);
        }
        mines
    }
}

/// Of a chart's mines: all, those in gates, single ones a hand goes past and
/// those of them on its way.
pub(crate) fn count(notes: &[Note]) -> [usize; 4] {
    let (mines, shots): (Vec<&Note>, Vec<&Note>) = notes.iter().partition(|n| n.kind == NoteKind::Mine);
    let (gates, single): (Vec<&Note>, Vec<&Note>) = mines.iter().partition(|m| mines.iter().any(|o| o.id != m.id && o.tick == m.tick));
    let off: Vec<f32> = single.iter().filter_map(|m| off_way(&shots, m)).collect();
    [mines.len(), gates.len(), off.len(), off.iter().filter(|&&o| o <= ON_WAY).count()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song::{CATALOGUE, MINE_CELLS};
    use pulsefire_core::chart::Hand;

    #[test]
    fn most_single_mines_are_on_the_way_and_charts_have_gates() {
        for d in [Difficulty::Hard, Difficulty::Expert] {
            let (mut past, mut on, mut without) = (0, 0, Vec::new());
            for spec in CATALOGUE.into_iter().filter(|s| !s.tutorial) {
                let [_, gates, p, o] = count(&Song::generate(spec).chart(d).notes);
                assert!(gates % 2 == 0, "{} {d:?}: {gates}", spec.id);
                (past, on) = (past + p, on + o);
                if gates < 4 {
                    without.push(spec.id);
                }
            }
            assert!(4 * on >= 3 * past, "{d:?}: {on} of {past} on the way");
            // Tin Carousel's drops on Expert fill every third: no rest behind a target.
            assert!(without.iter().all(|&id| id == "tin-carousel" && d == Difficulty::Expert), "{d:?}: {without:?}");
        }
    }

    #[test]
    fn a_gate_has_its_target_in_the_middle_and_hangs_there_as_it_is_shot() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            for d in [Difficulty::Hard, Difficulty::Expert] {
                let c = song.chart(d);
                let mines: Vec<&Note> = c.notes.iter().filter(|n| n.kind == NoteKind::Mine).collect();
                for w in mines.windows(2).filter(|w| w[0].tick == w[1].tick) {
                    let mid = (f32::from(w[0].col + w[1].col) / 2.0, (w[0].row + w[1].row) / 2.0);
                    let t = c.notes.iter().find(|n| n.kind != NoteKind::Mine && n.shape == Shape::Tap && n.tick < w[0].tick && w[0].tick - n.tick <= BEAT && (f32::from(n.col), n.row) == mid);
                    assert!(t.is_some(), "{} {d:?}: {w:?}", spec.id);
                }
            }
        }
    }

    #[test]
    fn one_hand_keeps_its_mines_clear_of_its_shots() {
        const { assert!(MINE_CELLS < 1.0) };
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            for d in [Difficulty::Hard, Difficulty::Expert] {
                let c = song.chart(d).one_handed(Hand::Right);
                for m in c.notes.iter().filter(|n| n.kind == NoteKind::Mine) {
                    let near = c.notes.iter().find(|n| n.kind != NoteKind::Mine && (grazed(m, n, &c.tempo) || in_the_way(m, n)));
                    assert!(near.is_none(), "{} {d:?}: {m:?} {near:?}", spec.id);
                }
            }
        }
    }
}
