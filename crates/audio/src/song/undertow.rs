//! Undertow's second voice. The hook is few notes over a broken beat: each
//! bar starts three long notes, on steps 0, 6 and 10, and leaves the
//! backbeat to the snare. Before the last drop's arp, nothing else in the
//! drop has a tune. Now a soft pluck plays a short chord tone with each
//! snare (steps 4 and 12), above the note the hook is holding and never on
//! its pitch class. While the hook climbs through bars one to three the
//! line sinks, and it rises again as the hook falls home: a current running
//! against the swimmer.
//!
//! Every note starts with a snare, which the charter always prefers to a
//! pluck, so no chart changes. Where the tune takes a turn of its own the
//! line gives way: in bars with graces (one on step 4) it keeps only the
//! second snare; where another voice answers, or the tune leaps an octave,
//! it keeps quiet for as long. In fill bars and a section's last bar, the lead's run
//! has the second half, so the line plucks only on beat two.

use super::hook::Turn;

/// The line of one bar, `bar % 4`, over i VI iv v: 16th step, scale degree
/// above the lead's root, length in 16ths and velocity.
const PULL: [[(u8, i32, u8, f32); 2]; 4] = [
    // i: E over the held G#, then G# over the held C#.
    [(4, 9, 2, 0.36), (12, 11, 2, 0.4)],
    // VI: down to C# over the held E, E over the held A.
    [(4, 7, 2, 0.34), (12, 9, 2, 0.36)],
    // iv: lowest, A over the held F#, F# over the held high C#.
    [(4, 5, 2, 0.32), (12, 10, 2, 0.36)],
    // v: back up, D# over the held B, G# over the held D#.
    [(4, 8, 2, 0.36), (12, 11, 2, 0.4)],
];

/// The line in drop bar `bar`, whose tune does `turn`. `close`: a fill bar
/// or the section's last, where the lead runs from beat three.
pub(super) fn pull(bar: u32, close: bool, turn: Turn) -> impl Iterator<Item = (u8, i32, u8, f32)> {
    PULL[bar as usize % 4].into_iter().filter(move |&(st, ..)| !turn.answer && turn.octave_at(st.into()) == 0 && !(turn.grace && st < 8) && !(close && st >= 8))
}

#[cfg(test)]
mod tests {
    use super::super::{find, Difficulty, SeqEvent, Section, Song, BAR, S16};
    use crate::synth::Instr;
    use std::collections::BTreeSet;

    fn line(song: &Song) -> Vec<&SeqEvent> {
        // The drops' plucks, but for the last drop's arp (sixteenths).
        song.events.iter().filter(|e| e.instr == Instr::Pluck && e.section == Section::Drop && e.len > S16).collect()
    }

    #[test]
    fn the_undertow_line_plucks_with_the_snares_over_the_hook() {
        let spec = find("undertow").unwrap();
        let song = Song::generate(spec);
        let notes = line(&song);
        let bars: BTreeSet<_> = notes.iter().map(|e| (e.tick / BAR) as usize).collect();
        assert!(bars.len() >= 12, "line bars: {bars:?}");
        let onset = |tick: u64, instr: Instr| song.events.iter().any(|e| e.tick == tick && e.instr == instr && e.vel > 0.3);
        let held = |tick: u64| {
            let sounding = |e: &&SeqEvent| e.instr == spec.lead && e.salience > 0 && e.vel > 0.3 && e.tick <= tick && tick < e.tick + e.len;
            song.events.iter().filter(sounding).map(|e| i32::from(e.note) + 12 * i32::from(e.octave)).collect::<Vec<_>>()
        };
        let extras = song.extras();
        let drop_start = |b: usize| (0..=b).rev().take_while(|&i| song.bar_sections[i] == Section::Drop).last().unwrap();
        for n in &notes {
            let b = (n.tick / BAR) as usize;
            let step = n.tick % BAR / S16;
            assert!(onset(n.tick, spec.snare), "bar {b} step {step} plucks without a snare");
            assert!(!onset(n.tick, spec.lead), "bar {b} step {step} starts with the hook");
            assert!(song.bar_chords[b].iter().any(|&c| c % 12 == n.note % 12), "bar {b} step {step}: {} off the chord", n.note);
            assert!(n.vel < 0.45 && n.salience == 0 && n.octave == 0, "bar {b} step {step}");
            assert!(n.note <= 93, "bar {b} step {step}: {} is shrill", n.note);
            let under = held(n.tick);
            assert!(!under.is_empty(), "bar {b} step {step}: no hook note held");
            for h in under {
                assert!(i32::from(n.note) > h, "bar {b} step {step}: {} under the hook's {h}", n.note);
                assert!(i32::from(n.note % 12) != h % 12, "bar {b} step {step}: {} doubles the hook", n.note);
            }
            // No grace, answer or leapt note sounds with it.
            let near = |e: &&SeqEvent| e.section == Section::Drop && e.tick / BAR == n.tick / BAR && (e.octave != 0 || e.tick + e.len > n.tick && e.tick < n.tick + n.len);
            assert!(!extras.iter().any(|e| near(&e)), "bar {b} step {step} talks over a turn");
            assert!(!song.events.iter().any(|e| e.instr == spec.lead && e.octave != 0 && e.tick / (BAR / 2) == n.tick / (BAR / 2)), "bar {b} leaps");
            // The lead's run keeps the fill's second half.
            let close = (b - drop_start(b)) % 8 == 7 || song.bar_sections.get(b + 1) != Some(&Section::Drop);
            assert!(!close || step < 8, "bar {b} crowds the fill");
        }
        // Against the hook: down while it climbs, up as it falls home (mean
        // degree of each bar's line).
        let mean = |notes: &[(u8, i32, u8)]| notes.iter().map(|n| n.1).sum::<i32>() as f32 / notes.len() as f32;
        let pull = |b: usize| super::PULL[b].iter().map(|n| n.1).sum::<i32>() as f32 / 2.0;
        for b in 0..4 {
            let next = (b + 1) % 4;
            let hook = mean(spec.style.hook.0[next]) - mean(spec.style.hook.0[b]);
            assert!(hook * (pull(next) - pull(b)) < 0.0, "bar {b} to {next}");
        }
    }

    #[test]
    fn the_undertow_line_leaves_every_chart_as_it_was() {
        // A twin of the song without the line charts the same targets.
        let spec = find("undertow").unwrap();
        let song = Song::generate(spec);
        let mut bare = song.clone();
        let line: BTreeSet<u64> = line(&song).iter().map(|e| e.tick).collect();
        bare.events.retain(|e| !(e.instr == Instr::Pluck && e.section == Section::Drop && e.len > S16 && line.contains(&e.tick)));
        assert!(bare.events.len() < song.events.len());
        for d in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard, Difficulty::Expert] {
            assert_eq!(song.chart(d).hash_hex(), bare.chart(d).hash_hex(), "{d:?}");
        }
    }
}
