//! Night Courier's arpeggio, heard in the second half of its last drop.
//! The two-step break leaves beat three without a kick: the arpeggio's
//! strongest note fills that hole. Two lighter accents answer the kick
//! (after it) and the second snare (before the push into the next bar).
//! It ducks under every kick and snare, and the fill bar's second half
//! leaves room for the snare fill and the lead's run.
//!
//! Before that arp, from each drop's fifth bar, a pluck taps a call sign
//! above the bell hook: short-short-long on one pitch a bar, a chord tone.
//! Every tap starts with the snare or the Reese, never with the hook, so
//! no chart gains a target. The pitch falls while the hook climbs (bars
//! one and two), and rises while it sinks (bars three and four). In fill
//! bars it taps once, on the snare, and leaves the rest to the snare roll
//! and the lead's run.

/// Velocity of the arpeggio's 16th `step` in `bar` of the drop.
pub(super) fn pulse(bar: u32, step: u64) -> f32 {
    match (bar % 8, step) {
        (7, 8..) => 0.2,
        // Under the kicks (1, its double every other pair of bars, and the
        // push after 3) and the snares.
        (_, 0 | 2 | 4 | 10 | 12) => 0.24,
        // Where a straight beat would kick on three.
        (_, 8) => 0.62,
        (_, 3 | 14) => 0.5,
        _ => 0.32,
    }
}

/// Taps of one bar: 16th step, length in 16ths, velocity.
type Taps = &'static [(u8, u8, f32)];

/// The call sign, `bar % 4`: scale degree above the lead's root (chord
/// tones of VI VII i i, an octave up) and its taps.
const SIGNAL: [(i32, Taps); 4] = [
    (9, &[(4, 1, 0.36), (10, 1, 0.34), (14, 2, 0.4)]),
    (8, &[(4, 1, 0.36), (10, 1, 0.34), (14, 2, 0.4)]),
    // The hook sounds on 14 here: the long tap moves to 10.
    (9, &[(4, 1, 0.36), (10, 3, 0.4)]),
    // The hook holds from 0 to 10: the second tap follows the Reese on 6.
    (11, &[(4, 1, 0.36), (6, 1, 0.34), (14, 2, 0.42)]),
];

/// The call sign's taps in drop bar `bar`: 16th step, scale degree,
/// length in 16ths and velocity. `close` is a fill bar or the section's
/// last: one tap on the snare.
pub(super) fn signal(bar: u32, close: bool) -> impl Iterator<Item = (u8, i32, u8, f32)> {
    let (d, taps) = SIGNAL[bar as usize % 4];
    taps.iter().take(if close { 1 } else { taps.len() }).map(move |&(st, len, vel)| (st, d, len, vel))
}

#[cfg(test)]
mod tests {
    use super::super::{find, Section, Song, BAR, S16};
    use crate::synth::Instr;

    #[test]
    fn the_courier_arp_fills_the_missing_kick_and_ducks_under_the_break() {
        let spec = find("night-courier").unwrap();
        let song = Song::generate(spec);
        let in_drop = |e: &&super::super::SeqEvent| e.section == Section::Drop;
        let plucks_in = |b: u64| song.events.iter().filter(|e| e.instr == Instr::Pluck && e.tick / BAR == b).count();
        // Bars of three taps or fewer are the call sign's.
        let arps: Vec<_> = song.events.iter().filter(in_drop).filter(|e| e.instr == Instr::Pluck && plucks_in(e.tick / BAR) > 3).collect();
        assert!(arps.len() >= 8 * 16, "the last drop's second half plays the arp: {}", arps.len());
        let drums_at = |tick: u64| song.events.iter().any(|e| e.tick == tick && matches!(e.instr, Instr::Kick | Instr::Snare) && e.vel > 0.5);
        let (mut holes, mut ducked) = (0, 0);
        for a in &arps {
            let step = a.tick % BAR / S16;
            if drums_at(a.tick) {
                // Never louder than a ghost note under a kick or snare.
                assert!(a.vel <= 0.3, "arp at step {step} of tick {} over the drums: {}", a.tick, a.vel);
                ducked += 1;
            }
            if step == 8 {
                assert!(!drums_at(a.tick), "beat three of tick {} has a kick", a.tick);
                if a.vel > 0.6 {
                    holes += 1;
                }
            }
        }
        // Every bar but the fills accents beat three.
        let bars = arps.iter().map(|a| a.tick / BAR).collect::<std::collections::BTreeSet<_>>();
        let fills = bars.iter().filter(|&&b| is_fill(&song, b)).count();
        assert!(fills >= 1, "the drop ends in a fill");
        assert_eq!(holes, bars.len() - fills, "{holes} accents on three in {} bars", bars.len());
        assert!(ducked >= 3 * bars.len(), "{ducked} ducked notes in {} bars", bars.len());
        // Its loudest notes stay below the old fixed accent's sum, so the
        // mix keeps its level (`pulsefire-sim -- balance night-courier`).
        let mean = arps.iter().map(|a| a.vel).sum::<f32>() / arps.len() as f32;
        assert!((0.3..0.4).contains(&mean), "mean arp velocity {mean}");
    }

    /// The eighth bar of a drop phrase, whose second half the arp leaves.
    fn is_fill(song: &Song, b: u64) -> bool {
        let start = (0..=b as usize).rev().take_while(|&i| song.bar_sections[i] == Section::Drop).last().unwrap();
        (b as usize - start) % 8 == 7
    }

    #[test]
    fn the_courier_call_sign_taps_with_the_snare_and_reese_above_the_hook() {
        let spec = find("night-courier").unwrap();
        let song = Song::generate(spec);
        let plucks_in = |b: u64| song.events.iter().filter(move |e| e.instr == Instr::Pluck && e.section == Section::Drop && e.tick / BAR == b);
        let taps: Vec<_> = (0..u64::from(song.bars)).filter(|&b| plucks_in(b).count() <= 3).flat_map(plucks_in).collect();
        let bars: std::collections::BTreeSet<_> = taps.iter().map(|e| e.tick / BAR).collect();
        assert!(bars.len() >= 20, "call-sign bars: {bars:?}");
        let onset = |tick: u64, instr: &[Instr]| song.events.iter().any(|e| e.tick == tick && instr.contains(&e.instr) && e.vel > 0.3);
        let hook_sounding = |tick: u64| song.events.iter().filter(|e| e.instr == spec.lead && e.vel > 0.3 && e.tick <= tick && tick < e.tick + e.len).map(|e| e.note).max();
        for t in &taps {
            let b = (t.tick / BAR) as usize;
            let step = t.tick % BAR / S16;
            assert!(!onset(t.tick, &[spec.lead]), "bar {b} step {step} starts with the hook");
            assert!(onset(t.tick, &[Instr::Snare, spec.bass]), "bar {b} step {step} starts alone");
            assert!(song.bar_chords[b].iter().any(|&c| c % 12 == t.note % 12), "bar {b} step {step}: {} off the chord", t.note);
            assert!(t.vel < 0.45 && t.salience == 0, "bar {b} step {step}");
            if let Some(top) = hook_sounding(t.tick) {
                assert!(t.note > top, "bar {b} step {step}: {} under the hook's {top}", t.note);
            }
            // The snare roll and the lead's run keep the fill's second half.
            if is_fill(&song, b as u64) || song.bar_sections.get(b + 1) != Some(&Section::Drop) {
                assert!(step == 4 && t.len <= S16, "bar {b} crowds the fill");
            }
        }
        // One pitch a bar, its last tap the longest: short-short-long.
        for &b in &bars {
            let bar: Vec<_> = taps.iter().filter(|t| t.tick / BAR == b).collect();
            assert!(bar.iter().all(|t| t.note == bar[0].note), "bar {b} changes pitch");
            if bar.len() > 1 {
                let last = bar.last().unwrap();
                assert!(bar.iter().all(|t| t.len <= last.len) && last.len > S16, "bar {b} ends short");
            }
        }
        // Against the hook: down through its climb, up through its fall.
        let first = *bars.iter().find(|&&b| (0..4).all(|i| bars.contains(&(b + i))) && b % 4 == 0).unwrap();
        let pitch: Vec<u8> = (first..first + 4).map(|b| taps.iter().find(|t| t.tick / BAR == b).unwrap().note).collect();
        assert!(pitch[0] > pitch[1] && pitch[1] < pitch[2] && pitch[2] < pitch[3], "{pitch:?}");
    }
}
