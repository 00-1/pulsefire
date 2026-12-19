//! Night Courier's arpeggio, heard in the second half of its last drop.
//! The two-step break leaves beat three without a kick: the arpeggio's
//! strongest note fills that hole. Two lighter accents answer the kick
//! (after it) and the second snare (before the push into the next bar).
//! It ducks under every kick and snare, and the fill bar's second half
//! leaves room for the snare fill and the lead's run.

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

#[cfg(test)]
mod tests {
    use super::super::{find, Section, Song, BAR, S16};
    use crate::synth::Instr;

    #[test]
    fn the_courier_arp_fills_the_missing_kick_and_ducks_under_the_break() {
        let spec = find("night-courier").unwrap();
        let song = Song::generate(spec);
        let in_drop = |e: &&super::super::SeqEvent| e.section == Section::Drop;
        let arps: Vec<_> = song.events.iter().filter(in_drop).filter(|e| e.instr == Instr::Pluck).collect();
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
}
