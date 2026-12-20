//! Lantern Drift's drop descant. The bell hook holds each note for half a
//! bar or more; a soft pluck above it answers inside those holds, on the
//! bar's chord tones, and never starts with the hook, the kick, the
//! bass or the half-time clap: it lives on the off-beat sixteenths. It falls where the hook climbs and rises where the hook
//! sinks, and keeps out of the fourth bar's second half, where every other
//! phrase plays the lead's run up the chord.

/// The descant of the hook's bar `bar % 4`: 16th step, chord tone (0
/// root, 1 third, 2 fifth, an octave above the lead), length in 16ths and
/// velocity.
pub(super) fn descant(bar: u32) -> &'static [(u8, usize, u8, f32)] {
    match bar % 4 {
        // Hook 3 to 5 to 4: the descant steps down through the hold.
        0 => &[(4, 2, 2, 0.42), (7, 1, 3, 0.36), (11, 0, 3, 0.38)],
        // Two long notes: a turn in each.
        1 => &[(4, 1, 2, 0.38), (7, 2, 3, 0.42), (12, 2, 1, 0.4), (13, 1, 1, 0.34)],
        // The hook's top note: the descant climbs to meet it.
        2 => &[(4, 0, 3, 0.36), (7, 1, 4, 0.4), (11, 2, 3, 0.44)],
        // One long hold, then room for the run and the snare fill.
        _ => &[(3, 2, 1, 0.34), (4, 1, 3, 0.4), (7, 0, 1, 0.36)],
    }
}

#[cfg(test)]
mod tests {
    use super::super::{find, Section, Song, BAR, S16};
    use crate::synth::Instr;

    #[test]
    fn the_lantern_descant_answers_inside_the_hooks_holds() {
        let spec = find("lantern-drift").unwrap();
        let song = Song::generate(spec);
        let in_bar = |b: u64| song.events.iter().filter(move |e| e.section == Section::Drop && e.instr == Instr::Pluck && e.tick / BAR == b);
        // The last drop's arp plays every sixteenth: those bars are not the descant's.
        let plucks: Vec<_> = (0..u64::from(song.bars)).filter(|&b| in_bar(b).count() < 8).flat_map(in_bar).collect();
        // Twelve bars of the first drop, four of the last before its arp.
        let bars: std::collections::BTreeSet<_> = plucks.iter().map(|e| e.tick / BAR).collect();
        assert_eq!(bars.len(), 16, "descant bars: {bars:?}");
        assert!(bars.iter().all(|&b| in_bar(b).count() >= 3));
        let onset = |tick: u64, instr: &[Instr]| song.events.iter().any(|e| e.tick == tick && instr.contains(&e.instr) && e.vel > 0.3);
        for p in &plucks {
            let b = (p.tick / BAR) as usize;
            let step = p.tick % BAR / S16;
            assert!(!onset(p.tick, &[spec.lead, spec.bass, Instr::Kick, Instr::Clap, Instr::Snare]), "descant at step {step} of bar {b} starts with the hook, bass or drums");
            // The hook holds a note through it, on the lead or the voice that
            // answers for it (`hook`).
            assert!(
                song.events.iter().any(|e| e.instr == spec.lead && e.salience >= 1 && e.tick < p.tick && p.tick < e.tick + e.len),
                "bar {b} step {step}: no hook note held"
            );
            // A chord tone, above the hook's register.
            let pc = |n: u8| n % 12;
            assert!(song.bar_chords[b].iter().any(|&c| pc(c) == pc(p.note)), "bar {b} step {step}: {} off the chord", p.note);
            assert!(p.vel < 0.45 && p.salience == 0, "under the hook and never charted");
        }
        // It rests where the answer run goes up the chord.
        assert!(plucks.iter().all(|p| !(p.tick / BAR % 4 == 3 && p.tick % BAR >= BAR / 2)));
        // The descant moves: no bar repeats one note.
        for &b in &bars {
            let notes: std::collections::BTreeSet<_> = plucks.iter().filter(|p| p.tick / BAR == b).map(|p| p.note).collect();
            assert!(notes.len() >= 2, "bar {b}: {notes:?}");
        }
    }
}
