//! Ember Relay's drop counter-line. The hook is a busy run of eighths and
//! sixteenths; above it a soft pluck carries two long notes a bar. The first
//! sounds on beat two, under the snare, between the hook's notes. The second
//! is passed on early: it starts on the bar's last sixteenth with the
//! gallop's pickup, a tone of the next bar's chord, and rings across the bar
//! line, the way a runner hands on the baton before the line. Both notes
//! start where the drums or the bass already do, so no chart gains a
//! target. The line falls while the hook
//! climbs (its first two bars) and climbs while the hook falls, by steps of
//! at most two degrees. In the bar before each eighth, where the snare fills
//! and every other phrase plays the lead's run, it only plays beat two, and
//! briefly.

/// Two notes a bar, `bar % 4`: 16th step, scale degree from the lead's root
/// (the caller lifts it an octave), length in 16ths and velocity. The
/// second is a tone of the next bar's chord (i i VI VII).
const LINE: [[(u8, i32, u8, f32); 2]; 4] = [
    [(4, 4, 9, 0.4), (15, 2, 5, 0.36)],
    [(4, 0, 9, 0.38), (15, -2, 5, 0.36)],
    [(4, 0, 9, 0.38), (15, 1, 5, 0.4)],
    [(4, 3, 9, 0.42), (15, 4, 5, 0.4)],
];

/// The counter-line's notes in drop bar `bar`. `close` is the fill bar or
/// the section's last: beat two alone, cut before the bar's second half.
pub(super) fn relay(bar: u32, close: bool) -> impl Iterator<Item = (u8, i32, u8, f32)> {
    let notes = &LINE[bar as usize % 4];
    notes.iter().take(if close { 1 } else { 2 }).map(move |&(st, d, len, vel)| (st, d, if close { len.min(4) } else { len }, vel))
}

#[cfg(test)]
mod tests {
    use super::super::{find, Section, Song, BAR, S16};
    use crate::synth::Instr;

    #[test]
    fn the_ember_counter_line_hands_each_chord_on_early_by_steps() {
        let spec = find("ember-relay").unwrap();
        let song = Song::generate(spec);
        // The last drop's arp plays every sixteenth in its second half; build
        // plucks are outside drops.
        let drop_bar = |b: u64| song.events.iter().filter(move |e| e.section == Section::Drop && e.instr == Instr::Pluck && e.tick / BAR == b);
        let plucks: Vec<_> = (0..u64::from(song.bars)).filter(|&b| drop_bar(b).count() <= 2).flat_map(drop_bar).collect();
        let bars: std::collections::BTreeSet<_> = plucks.iter().map(|e| e.tick / BAR).collect();
        assert!(bars.len() >= 12, "counter-line bars: {bars:?}");
        let pc = |n: u8| n % 12;
        let onset = |tick: u64, instr: &[Instr]| song.events.iter().any(|e| e.tick == tick && instr.contains(&e.instr) && e.vel > 0.3);
        for p in &plucks {
            let b = (p.tick / BAR) as usize;
            let step = p.tick % BAR / S16;
            assert!(step == 4 || step == 15, "bar {b}: step {step}");
            assert!(!onset(p.tick, &[spec.lead]), "bar {b} step {step} starts with the hook");
            // It shares its start with the snare or the gallop, so Expert finds no new target.
            assert!(onset(p.tick, &[Instr::Snare, spec.bass]), "bar {b} step {step} starts alone");
            // Beat two sits in its own chord; the pass on is the next bar's.
            let owner = if step == 15 { b + 1 } else { b };
            assert!(song.bar_chords[owner].iter().any(|&c| pc(c) == pc(p.note)), "bar {b} step {step}: {} off bar {owner}'s chord", p.note);
            // Above the hook, under it in level, never charted.
            assert!(p.note > spec.lead_root() + 7 && p.vel < 0.45 && p.salience == 0);
            // Fill bars keep their second half for the snare fill and the run.
            if b % 8 == 7 || song.bar_sections.get(b + 1) != Some(&Section::Drop) {
                assert!(step == 4 && p.tick + p.len <= (b as u64) * BAR + BAR / 2, "bar {b} crowds the fill");
            }
        }
        // By steps: no leap over a third between neighbours in a run of bars.
        for w in plucks.windows(2).filter(|w| w[1].tick - w[0].tick < BAR) {
            assert!(w[0].note.abs_diff(w[1].note) <= 4, "leap {} to {} at bar {}", w[0].note, w[1].note, w[1].tick / BAR);
        }
        // Against the hook: falls through its first two bars, climbs through the last two.
        let at = |b: u64, st: u64| plucks.iter().find(|p| p.tick == b * BAR + st * S16).map(|p| p.note);
        let first = *bars.iter().find(|&&b| b % 8 == 0 && bars.contains(&(b + 3))).unwrap();
        let line: Vec<u8> = (0..4).flat_map(|i| [at(first + i, 4), at(first + i, 15)]).map(Option::unwrap).collect();
        assert!(line[0] > line[3] && line[3] < line[7], "{line:?}");
    }
}
