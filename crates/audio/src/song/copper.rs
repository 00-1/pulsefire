//! Copper Circuit's chank. The bell hook is busy and short-noted: six or
//! seven stabs a bar around the beat, with grace notes slipped into its gaps
//! when the tune takes a turn. Before, nothing else in the drop had a tune,
//! and the claps on two and four were bare. Now a short, soft pluck plays a
//! chord tone with each clap, as a funk guitar chanks on the backbeat: high
//! over the note the hook last struck, and never on its pitch class. Over
//! Gm C Gm F its top falls D C D A while the hook rises and falls, and each
//! bar's pair drops a fourth or more, so the chank leans against the tune.
//!
//! Every note starts with a clap, which the charter always prefers to a
//! pluck, so no chart changes. Each lasts one 16th, so it is gone before the
//! graces on steps 5 and 13. Where another voice answers, or the tune leaps
//! an octave into the chank's register, it keeps quiet for as long. In fill bars and a
//! section's last bar the lead's run has the second half, so it chanks only
//! on beat two; in the fourth bar of a phrase the hook's long F starts with
//! the second clap, so that bar has one chank.

use super::hook::Turn;

/// The chank of one bar, `bar % 4`, over Gm C Gm F: 16th step, scale degree
/// above the lead's root and velocity.
const CHANK: [&[(u8, i32, f32)]; 4] = [
    // Gm: D over the struck Bb, then G.
    &[(4, 11, 0.36), (12, 7, 0.32)],
    // C: C over the struck E, then E over the struck C.
    &[(4, 10, 0.36), (12, 5, 0.32)],
    // Gm again: D, then G.
    &[(4, 11, 0.36), (12, 7, 0.32)],
    // F: A over the struck C; the hook holds its F from the second clap.
    &[(4, 8, 0.38)],
];

/// The chank in drop bar `bar`, whose tune does `turn`: 16th step, degree,
/// length in 16ths and velocity. `close`: a fill bar or the section's last,
/// where the lead runs from beat three.
pub(super) fn chank(bar: u32, close: bool, turn: Turn) -> impl Iterator<Item = (u8, i32, u8, f32)> {
    CHANK[bar as usize % 4]
        .iter()
        .filter(move |&&(st, ..)| !turn.answer && turn.octave_at(st.into()) == 0 && !(close && st >= 8))
        .map(|&(st, d, vel)| (st, d, 1, vel))
}

#[cfg(test)]
mod tests {
    use super::super::{find, Difficulty, SeqEvent, Section, Song, BAR, S16};
    use crate::synth::Instr;
    use std::collections::BTreeSet;

    /// The drops' plucks, but for the last drop's arp (its second half).
    fn line(song: &Song) -> Vec<&SeqEvent> {
        let end = song.bar_sections.iter().rposition(|&s| s == Section::Drop).unwrap();
        let last = (0..=end).rev().take_while(|&i| song.bar_sections[i] == Section::Drop).last().unwrap();
        let lift = (last as u64 + 8) * BAR;
        song.events.iter().filter(|e| e.instr == Instr::Pluck && e.section == Section::Drop && e.tick < lift).collect()
    }

    #[test]
    fn the_copper_chank_sits_on_the_claps_over_the_hook() {
        let spec = find("copper-circuit").unwrap();
        let song = Song::generate(spec);
        let notes = line(&song);
        let bars: BTreeSet<_> = notes.iter().map(|e| (e.tick / BAR) as usize).collect();
        assert!(bars.len() >= 12, "chank bars: {bars:?}");
        let onset = |tick: u64, instr: Instr| song.events.iter().any(|e| e.tick == tick && e.instr == instr && e.vel > 0.3);
        let hook = |e: &&SeqEvent| e.instr == spec.lead && e.salience > 0 && e.vel > 0.3;
        let extras = song.extras();
        let drop_start = |b: usize| (0..=b).rev().take_while(|&i| song.bar_sections[i] == Section::Drop).last().unwrap();
        for n in &notes {
            let b = (n.tick / BAR) as usize;
            let step = n.tick % BAR / S16;
            assert!(onset(n.tick, spec.snare), "bar {b} step {step} chanks without a clap");
            assert!(!onset(n.tick, spec.lead), "bar {b} step {step} starts with the hook");
            assert!(song.bar_chords[b].iter().any(|&c| c % 12 == n.note % 12), "bar {b} step {step}: {} off the chord", n.note);
            assert!(n.vel < 0.45 && n.salience == 0 && n.octave == 0 && n.len == S16, "bar {b} step {step}");
            assert!(n.note <= 93, "bar {b} step {step}: {} is shrill", n.note);
            // Over the note the hook last struck in this bar, and over any
            // it still holds, never on their pitch class.
            let bar_start = n.tick - n.tick % BAR;
            let struck = song.events.iter().filter(hook).filter(|e| e.tick >= bar_start && e.tick < n.tick).max_by_key(|e| e.tick);
            let struck = struck.unwrap_or_else(|| panic!("bar {b} step {step}: no hook note before it"));
            let held = song.events.iter().filter(hook).filter(|e| e.tick <= n.tick && n.tick < e.tick + e.len);
            for h in held.chain([struck]) {
                assert!(n.note > h.sounding(), "bar {b} step {step}: {} under the hook's {}", n.note, h.sounding());
                assert!(n.note % 12 != h.note % 12, "bar {b} step {step}: {} doubles the hook", n.note);
            }
            // No grace, answer or leapt note sounds with it.
            let near = |e: &&SeqEvent| e.section == Section::Drop && e.tick / (BAR / 2) == n.tick / (BAR / 2) && (e.octave != 0 || e.tick + e.len > n.tick && e.tick < n.tick + n.len);
            assert!(!extras.iter().any(|e| near(&e)), "bar {b} step {step} talks over a turn");
            // The lead's run keeps the fill's second half.
            let close = (b - drop_start(b)) % 8 == 7 || song.bar_sections.get(b + 1) != Some(&Section::Drop);
            assert!(!close || step < 8, "bar {b} crowds the fill");
        }
        // Against the hook: down while it climbs, up as it falls (mean degree
        // of each bar's chank).
        let mean = |degrees: &mut dyn Iterator<Item = i32>| {
            let v: Vec<i32> = degrees.collect();
            v.iter().sum::<i32>() as f32 / v.len() as f32
        };
        let hook_mean = |b: usize| mean(&mut spec.style.hook.0[b].iter().map(|n| n.1));
        let chank_mean = |b: usize| mean(&mut super::CHANK[b].iter().map(|n| n.1));
        for b in 0..4 {
            let next = (b + 1) % 4;
            let rise = hook_mean(next) - hook_mean(b);
            assert!(rise * (chank_mean(next) - chank_mean(b)) < 0.0, "bar {b} to {next}");
        }
    }

    #[test]
    fn the_copper_chank_leaves_every_chart_as_it_was() {
        // A twin of the song without the chank charts the same targets.
        let spec = find("copper-circuit").unwrap();
        let song = Song::generate(spec);
        let mut bare = song.clone();
        let chank: BTreeSet<u64> = line(&song).iter().map(|e| e.tick).collect();
        bare.events.retain(|e| !(e.instr == Instr::Pluck && e.section == Section::Drop && chank.contains(&e.tick)));
        assert!(bare.events.len() < song.events.len());
        for d in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard, Difficulty::Expert] {
            assert_eq!(song.chart(d).hash_hex(), bare.chart(d).hash_hex(), "{d:?}");
        }
    }
}
