//! Salt Radio's drop beacon. The hook, the bass and the snare all start on
//! the dembow's 3+3+2; only the kicks on beats two and four (steps 4 and
//! 12) stand alone. A soft bell pings there, an octave over the plucked
//! hook, like a beacon keeping straight time under a broadcast: two chord
//! tones a bar, the second a third under the first. The fourth bar turns
//! the pair round and asks upward, back into the phrase's start. It rises
//! while the hook sinks (bar two) and sinks while the hook climbs (bars
//! three and four). Every ping starts with a kick, never with the hook, so
//! no chart gains a target.
//!
//! In fill bars and a section's last bar it pings once, on beat two, and
//! leaves the second half to the snare roll and the lead's run. In a bar
//! where the bell answers the tune (`hook::turn`) the beacon keeps quiet,
//! so the two bells never talk over each other; where the tune leaps an
//! octave the beacon leaps with it and stays on top.

use super::hook::Turn;

/// Pings of one bar, `bar % 4`: 16th step, scale degree above the lead's
/// root (chord tones of i VII VI VII, an octave up), length in 16ths and
/// velocity.
const BEACON: [[(u8, i32, u8, f32); 2]; 4] = [
    [(4, 9, 4, 0.34), (12, 7, 4, 0.3)],
    [(4, 10, 4, 0.36), (12, 8, 4, 0.3)],
    [(4, 9, 4, 0.34), (12, 7, 4, 0.3)],
    [(4, 8, 4, 0.32), (12, 10, 4, 0.38)],
];

/// The beacon's pings in drop bar `bar`: 16th step, scale degree, length in
/// 16ths and velocity. `close` is a fill bar or the section's last: one
/// ping, on beat two. `turn`: what the tune does in this bar.
pub(super) fn beacon(bar: u32, close: bool, turn: Turn) -> impl Iterator<Item = (u8, i32, u8, f32)> {
    let n = match (turn.answer, close) {
        (true, _) => 0,
        (_, true) => 1,
        _ => 2,
    };
    let up = 7 * i32::from(turn.octave.max(0));
    BEACON[bar as usize % 4].iter().take(n).map(move |&(st, d, len, vel)| (st, d + up, len, vel))
}

#[cfg(test)]
mod tests {
    use super::super::{find, Section, Song, BAR, S16};
    use crate::synth::Instr;
    use std::collections::BTreeSet;

    #[test]
    fn the_radio_beacon_pings_with_the_lone_kicks_above_the_hook() {
        let spec = find("salt-radio").unwrap();
        let song = Song::generate(spec);
        let pings: Vec<_> = song.events.iter().filter(|e| e.instr == Instr::Bell && e.section == Section::Drop).collect();
        let bars: BTreeSet<_> = pings.iter().map(|e| e.tick / BAR).collect();
        assert!(bars.len() >= 12, "beacon bars: {bars:?}");
        let onset = |tick: u64, instr: Instr| song.events.iter().any(|e| e.tick == tick && e.instr == instr && e.vel > 0.3);
        let hook_top = |tick: u64| {
            let sounding = |e: &&super::super::SeqEvent| e.instr == spec.lead && e.vel > 0.3 && e.tick <= tick && tick < e.tick + e.len;
            song.events.iter().filter(sounding).map(|e| i32::from(e.note) + 12 * i32::from(e.octave)).max()
        };
        let drop_start = |b: usize| (0..=b).rev().take_while(|&i| song.bar_sections[i] == Section::Drop).last().unwrap();
        for p in &pings {
            let b = (p.tick / BAR) as usize;
            let step = p.tick % BAR / S16;
            assert!(step == 4 || step == 12, "bar {b} pings on step {step}");
            assert!(onset(p.tick, Instr::Kick), "bar {b} step {step} pings without a kick");
            assert!(!onset(p.tick, spec.lead), "bar {b} step {step} starts with the hook");
            assert!(song.bar_chords[b].iter().any(|&c| c % 12 == p.note % 12), "bar {b} step {step}: {} off the chord", p.note);
            assert!(p.vel < 0.4 && p.salience == 0 && p.octave == 0, "bar {b} step {step}");
            // Not shrill: no higher than the tune's own leaps may go.
            assert!(p.note <= 93, "bar {b} step {step}: {}", p.note);
            if let Some(top) = hook_top(p.tick) {
                assert!(i32::from(p.note) > top, "bar {b} step {step}: {} under the hook's {top}", p.note);
            }
            // The snare roll and the lead's run keep the fill's second half.
            let close = (b - drop_start(b)) % 8 == 7 || song.bar_sections.get(b + 1) != Some(&Section::Drop);
            assert!(!close || step == 4, "bar {b} crowds the fill");
        }
        // The bell that answers the tune has its bars to itself.
        let answers: BTreeSet<_> = song.extras().iter().filter(|e| e.instr == Instr::Bell && e.section == Section::Drop).map(|e| e.tick / BAR).collect();
        assert!(!answers.is_empty() && answers.is_disjoint(&bars), "answers {answers:?} beacon {bars:?}");
        // Two pings a bar, a third apart: down, but up in the fourth bar.
        let mut asked = 0;
        for &b in &bars {
            let bar: Vec<_> = pings.iter().filter(|p| p.tick / BAR == b).collect();
            if let [a, z] = bar[..] {
                let leap = i32::from(z.note) - i32::from(a.note);
                assert!((3..=4).contains(&leap.abs()), "bar {b}: {leap}");
                asked += usize::from(leap > 0);
            }
        }
        assert!(asked >= 1, "{asked} bars ask upward");
        // Against the hook: up as it sinks into bar two, down as it climbs
        // through bars three and four (mean degree of each bar's notes).
        let mean = |b: usize| {
            let notes = super::super::SALT_RADIO.hook.0[b];
            notes.iter().map(|n| n.1).sum::<i32>() as f32 / notes.len() as f32
        };
        for b in 0..3 {
            let (hook, ping) = (mean(b + 1) - mean(b), super::BEACON[b + 1][0].1 - super::BEACON[b][0].1);
            assert!(hook * (ping as f32) < 0.0, "bar {b} to {}: hook {hook}, beacon {ping}", b + 1);
        }
    }
}
