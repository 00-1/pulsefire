//! How hard a chart is to play: for the sim report and the charter's tests
//! (GAME_DESIGN §5). Each hand tires with every shot and rests between
//! them; a far or small target tires it more than a near one (Fitts). A
//! target for either hand goes to the one that has less to do for it.
//!
//! Never an input to the charter or the judge: floating point logarithms may
//! differ between machines, and a chart may not.

use crate::chart::{Chart, NoteKind};
use crate::geom::Vec3;
use crate::judge::{Arena, Judge, Role};

/// What a second leaves of the effort of aiming, and of pulling the trigger.
const AIM_DECAY: f64 = 0.15;
const TAP_DECAY: f64 = 0.3;
/// Effort is read as the peak of every window this long, seconds.
pub const WINDOW_SECS: f64 = 0.4;
/// Nobody turns round in less, seconds.
const MIN_GAP: f64 = 0.04;
/// Only shots in the first hour are rated, seconds. Songs last minutes, but
/// a chart that validates may run far longer (a note at `MAX_TICK` at 1 bpm
/// is years away), and one window each [`WINDOW_SECS`] up to it would not fit
/// in memory.
pub const MAX_RATED_SECS: f64 = 3600.0;

#[derive(Clone, Debug, Default)]
pub struct Rating {
    /// One number for the chart. Only comparisons between charts mean
    /// anything: it is not fitted to any player.
    pub total: f64,
    pub aim: f64,
    pub tap: f64,
    /// Peak effort in each [`WINDOW_SECS`] from song frame zero, up to the
    /// last rated shot (at most [`MAX_RATED_SECS`]).
    pub windows: Vec<f64>,
}

impl Rating {
    /// For the song card: 1 to 10 over today's songs, in steps that feel
    /// about even (effort grows with the square).
    pub fn level(&self) -> u8 {
        (1.2 * self.total.max(0.0).sqrt()).round().clamp(1.0, 99.0) as u8
    }

    /// The hard part of some of the windows: the mean of their top fifth.
    pub fn strain(&self, within: impl Fn(f64) -> bool) -> f64 {
        let mut v: Vec<f64> = (0..self.windows.len()).filter(|&k| within((k as f64 + 0.5) * WINDOW_SECS)).map(|k| self.windows[k]).collect();
        v.sort_by(|a, b| b.total_cmp(a));
        let n = v.len().div_ceil(5);
        v[..n].iter().sum::<f64>() / n.max(1) as f64
    }
}

fn together(aim: f64, tap: f64) -> f64 {
    (aim.powf(1.1) + tap.powf(1.1)).powf(1.0 / 1.1)
}

/// The hardest windows count most, so a longer song is hardly harder.
fn weighted(peaks: &[f64]) -> f64 {
    let mut v = peaks.to_vec();
    v.sort_by(|a, b| b.total_cmp(a));
    let mut w = 0.1;
    let mut sum = 0.0;
    for p in v {
        sum += p * w;
        w *= 0.9;
    }
    sum
}

fn unit(v: Vec3) -> [f64; 3] {
    let d = v.norm();
    [f64::from(d.x), f64::from(d.y), f64::from(d.z)]
}

/// Targets this near the middle belong to neither side, metres.
const MIDDLE_M: f32 = 0.7;

pub fn rate(chart: &Chart) -> Rating {
    let rate = 48_000;
    let judge = Judge::new(chart, rate, Arena::default());
    // Four fifths of the target's width across, as a careful player uses it.
    let width = 1.6 * f64::from(chart.difficulty.target_radius() / 7.0).atan().to_degrees();
    let (mut aims, mut taps) = (Vec::new(), Vec::new());
    // Each hand's last place and time, and how tired it is of either.
    let mut last = [None::<(f64, [f64; 3])>; 2];
    let mut effort = [(0.0f64, 0.0f64, 0.0f64); 2];
    // Fixed hands first within a chord, as in `autoplay::inputs`.
    let mut targets: Vec<_> = judge.targets().iter().filter(|t| t.kind != NoteKind::Mine).collect();
    targets.sort_by_key(|t| (t.frame, t.kind == NoteKind::Any));
    let secs = |frame: i64| frame as f64 / f64::from(rate);
    // Sorted by frame, so the first shot past the hour ends the rating.
    for t in targets.into_iter().take_while(|t| secs(t.frame) < MAX_RATED_SECS) {
        let (at, now) = (judge.position(t, t.frame) - judge.arena.head, secs(t.frame));
        let dir = unit(at);
        // What a shot asks of a hand: (aiming, pulling the trigger).
        let ask = |h: usize| {
            last[h].map(|(then, from)| {
                let dt = (now - then).max(MIN_GAP);
                let deg = (dir[0] * from[0] + dir[1] * from[1] + dir[2] * from[2]).clamp(-1.0, 1.0).acos().to_degrees();
                ((deg / width + 1.0).log2() / dt, 1.0 / dt)
            })
        };
        let h = match t.kind {
            NoteKind::Left => 0,
            NoteKind::Right => 1,
            // Either hand: the one with less to do for it, sooner its own
            // side's. Hands take turns in a burst that way.
            _ => {
                let cost = |h: usize| {
                    let across = if h == 0 { at.x > MIDDLE_M } else { at.x < -MIDDLE_M };
                    ask(h).map_or(0.0, |(aim, tap)| aim + tap) + f64::from(across)
                };
                usize::from(cost(1) < cost(0) || (cost(1) == cost(0) && at.x > 0.0))
            }
        };
        if let Some((far, quick)) = ask(h) {
            let (since, aim, tap) = effort[h];
            let rest = now - since;
            effort[h] = (now, aim * AIM_DECAY.powf(rest) + far, tap * TAP_DECAY.powf(rest) + quick);
            let k = (now.max(0.0) / WINDOW_SECS) as usize;
            if aims.len() <= k {
                aims.resize(k + 1, 0.0f64);
                taps.resize(k + 1, 0.0f64);
            }
            aims[k] = aims[k].max(effort[h].1);
            taps[k] = taps[k].max(effort[h].2);
        } else {
            effort[h].0 = now;
        }
        last[h] = Some((now, dir));
        // A beam keeps the hand, and leaves it where it ends.
        if let Role::HoldHead { hold } = t.role {
            let beam = &judge.holds()[hold];
            last[h] = Some((secs(beam.end), unit(judge.hold_cursor(beam, beam.end) - judge.arena.head)));
        }
    }
    let (aim, tap) = (weighted(&aims), weighted(&taps));
    Rating { total: together(aim, tap), aim, tap, windows: aims.iter().zip(&taps).map(|(&a, &t)| together(a, t)).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Difficulty, Note, NoteKind};
    use crate::tempo::TempoMap;

    fn chart(step: u64, apart: u8) -> Chart {
        let notes = (0..32u64).map(|i| Note::tap(i as u32 + 1, i * step, NoteKind::Left, if i % 2 == 0 { 0 } else { apart }, 2.0)).collect();
        Chart {
            song: "t".into(),
            title: "t".into(),
            difficulty: Difficulty::Hard,
            seed: 1,
            tempo: TempoMap::constant(120_000),
            lead: None,
            windows_ms: None,
            radius: None,
            notes,
            obstacles: Vec::new(),
        }
    }

    #[test]
    fn faster_and_farther_is_harder() {
        let base = rate(&chart(480, 2)).total;
        assert!(base > 0.0);
        assert!(rate(&chart(240, 2)).total > 1.3 * base);
        assert!(rate(&chart(480, 5)).total > 1.1 * base);
        // Standing still costs only the trigger.
        assert!(rate(&chart(480, 0)).aim < 0.1);
    }

    #[test]
    fn the_hard_part_is_found_where_it_is() {
        let mut c = chart(480, 3);
        // Eight fast shots in the middle.
        for (i, n) in c.notes.iter_mut().enumerate() {
            let i = i as u64;
            n.tick = if i < 12 { i * 480 } else if i < 20 { 12 * 480 + (i - 12) * 120 } else { (i - 6) * 480 };
        }
        let r = rate(&c);
        assert!(r.strain(|t| (6.0..8.0).contains(&t)) > 1.5 * r.strain(|t| t < 5.5), "{r:?}");
        assert_eq!(r.strain(|_| false), 0.0);
    }
}
