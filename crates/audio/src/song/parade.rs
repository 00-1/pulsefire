//! Moth Parade's second voice. The tune takes a turn in most of its drop
//! phrases (`hook::turn`): grace notes into its gaps, or the bell answering
//! it. The plain phrases and the ones that only leap an octave had nothing
//! of their own; there a soft pluck plays the band's reply, an octave and
//! more above the hook, on the swung eighths the hook leaves free: two notes
//! a bar, and in the fourth bar a climb up the home chord while the hook
//! holds its long note. Each is a chord tone of I bVII IV I that never
//! doubles the note the hook holds under it. The line falls while the hook
//! climbs through its first three bars and climbs as the hook sinks home.
//!
//! Its notes sit only on even sixteenths, where the shuffle's hats already
//! play, and never start with the hook, so no chart gains a target. It
//! keeps out of the grace notes and the answers, which take the same gaps,
//! and of the last drop's arp, which answers in the same places.

use super::hook::Turn;

/// The reply of one bar, `bar % 4`: 16th step, scale degree above the
/// lead's root, length in 16ths and velocity.
const REPLY: [&[(u8, i32, u8, f32)]; 4] = [
    // I: a sixth over the held F, then up over the held D into the next bar.
    &[(6, 9, 2, 0.36), (14, 11, 2, 0.4)],
    // bVII: C over the held Ab, then up a third over the held C.
    &[(6, 8, 2, 0.34), (14, 10, 2, 0.38)],
    // IV: asks upward, the second over the hook's high Bb.
    &[(6, 7, 2, 0.34), (10, 10, 2, 0.38)],
    // I: climbs the chord under the hook's long F.
    &[(2, 7, 2, 0.32), (4, 9, 2, 0.36), (6, 11, 2, 0.42)],
];

/// The reply in drop bar `bar`, whose tune does `turn`: nothing when the
/// tune has graces or an answer of its own.
pub(super) fn reply(bar: u32, turn: Turn) -> impl Iterator<Item = (u8, i32, u8, f32)> {
    let quiet = turn.answer || turn.grace;
    REPLY[bar as usize % 4].iter().copied().filter(move |_| !quiet)
}

#[cfg(test)]
mod tests {
    use super::super::{find, SeqEvent, Section, Song, BAR, S16};
    use crate::synth::Instr;
    use std::collections::BTreeSet;

    #[test]
    fn the_parade_reply_answers_the_plain_phrases_in_the_hooks_swung_gaps() {
        let spec = find("moth-parade").unwrap();
        let song = Song::generate(spec);
        // The drops' only plucks: the build's climbing plucks are outside them.
        let notes: Vec<&SeqEvent> = song.events.iter().filter(|e| e.instr == Instr::Pluck && e.section == Section::Drop).collect();
        let bars: BTreeSet<_> = notes.iter().map(|e| (e.tick / BAR) as usize).collect();
        assert!(bars.len() >= 12, "reply bars: {bars:?}");
        let onset = |tick: u64, instr: Instr| song.events.iter().any(|e| e.tick == tick && e.instr == instr && e.vel > 0.1);
        let held = |tick: u64| {
            // The tune itself, not the last drop's third below it.
            let sounding = |e: &&SeqEvent| e.instr == spec.lead && e.salience > 0 && e.vel > 0.3 && e.tick <= tick && tick < e.tick + e.len;
            song.events.iter().filter(sounding).map(|e| i32::from(e.note) + 12 * i32::from(e.octave)).collect::<Vec<_>>()
        };
        for n in &notes {
            let b = (n.tick / BAR) as usize;
            let step = n.tick % BAR / S16;
            assert!(step % 2 == 0, "bar {b}: step {step} is off the shuffle");
            assert!(onset(n.tick, Instr::Hat), "bar {b} step {step} starts without a hat");
            assert!(!onset(n.tick, spec.lead), "bar {b} step {step} starts with the hook");
            assert!(song.bar_chords[b].iter().any(|&c| c % 12 == n.note % 12), "bar {b} step {step}: {} off the chord", n.note);
            assert!(n.vel < 0.45 && n.salience == 0 && n.octave == 0, "bar {b} step {step}");
            assert!(n.note <= 93, "bar {b} step {step}: {} is shrill", n.note);
            for h in held(n.tick) {
                assert!(i32::from(n.note) > h, "bar {b} step {step}: {} under the hook's {h}", n.note);
                assert!(i32::from(n.note % 12) != h % 12, "bar {b} step {step}: {} doubles the hook", n.note);
            }
        }
        // Graces and answers have their bars to themselves.
        let turns: BTreeSet<_> = song.extras().iter().filter(|e| e.section == Section::Drop).map(|e| (e.tick / BAR) as usize).collect();
        assert!(turns.is_disjoint(&bars), "turns {turns:?} reply {bars:?}");
        // So does the last drop's arp.
        let arp: BTreeSet<_> = song.events.iter().filter(|e| e.instr == Instr::Pulse && e.section == Section::Drop && e.len == S16).map(|e| (e.tick / BAR) as usize).collect();
        assert!(!arp.is_empty() && arp.is_disjoint(&bars), "arp {arp:?} reply {bars:?}");
        // Against the hook: down while it climbs, up as it sinks home (mean
        // degree of each bar's notes).
        let mean = |notes: &[(u8, i32, u8)]| notes.iter().map(|n| n.1).sum::<i32>() as f32 / notes.len() as f32;
        let reply = |b: usize| super::REPLY[b].iter().map(|n| n.1).sum::<i32>() as f32 / super::REPLY[b].len() as f32;
        for b in 0..3 {
            let hook = mean(spec.style.hook.0[b + 1]) - mean(spec.style.hook.0[b]);
            assert!(hook * (reply(b + 1) - reply(b)) < 0.0, "bar {b} to {}", b + 1);
        }
    }
}
