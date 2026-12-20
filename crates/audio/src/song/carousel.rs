//! Tin Carousel's drop arpeggio: a music box turning over the oom-pah-pah.
//! In 12/8 every beat's first third has a kick or snare and the bass's
//! oom, its last third the pah. The middle third is the one nothing
//! loud plays, so the arpeggio rings there, rising through the bar to
//! beat three and leaning into the next bar where the hats pick up. It
//! stays a ghost on the beats and light on the pahs (where every other
//! pair of bars kicks), and leaves the fill bar's second half to the
//! snare roll and the lead's run.

/// Velocity of the arpeggio's 16th `step` (a third: `step % 4 < 3`) in
/// `bar` of the drop.
pub(super) fn whirl(bar: u32, step: u64) -> f32 {
    match (bar % 8, step) {
        (7, 8..) => 0.2,
        // The beats: kick, snare and the bass's oom.
        (_, 0 | 4 | 8 | 12) => 0.26,
        // The ring between oom and pah, highest on beat three.
        (_, 1) => 0.58,
        (_, 5) => 0.62,
        (_, 9) => 0.68,
        // The pickup, louder where the hats answer (odd bars).
        (_, 13) if bar % 2 == 1 => 0.58,
        (_, 13) => 0.48,
        // The pahs: the second and fourth carry the other groove's kicks.
        (_, 6 | 14) => 0.3,
        _ => 0.36,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{find, Section, Song, BAR, S16};
    use crate::synth::Instr;

    #[test]
    fn the_carousel_arp_rings_between_oom_and_pah_and_ducks_under_the_drums() {
        let spec = find("tin-carousel").unwrap();
        let song = Song::generate(spec);
        let arps: Vec<_> = song.events.iter().filter(|e| e.section == Section::Drop && e.instr == Instr::Pluck).collect();
        assert!(arps.len() >= 2 * 12 * 12, "both drops play the arp from their fifth bar: {}", arps.len());
        let loud_at = |tick: u64, instr: &[Instr]| song.events.iter().any(|e| e.tick == tick && instr.contains(&e.instr) && e.vel > 0.5);
        let mut rings = 0;
        for a in &arps {
            let step = a.tick % BAR / S16;
            assert_ne!(step % 4, 3, "12/8 has three thirds a beat");
            if loud_at(a.tick, &[Instr::Kick, Instr::Snare]) {
                assert!(a.vel <= 0.3, "arp at step {step} of tick {} over the drums: {}", a.tick, a.vel);
            }
            if step % 4 == 1 && a.vel > 0.55 {
                // The middle third: no kick, snare or oom under it.
                assert!(!loud_at(a.tick, &[Instr::Kick, Instr::Snare]), "drums under the ring at tick {}", a.tick);
                assert!(step == 13 || !loud_at(a.tick, &[spec.bass]), "bass under the ring at tick {}", a.tick);
                rings += 1;
            }
        }
        // Every bar rings on its middle thirds; beat three rings highest.
        let bars: std::collections::BTreeSet<_> = arps.iter().map(|a| a.tick / BAR).collect();
        assert!(rings >= 3 * bars.len() - 2, "{rings} rings in {} bars", bars.len());
        for &b in &bars {
            let of = |st: u64| arps.iter().find(|a| a.tick == b * BAR + st * S16).map(|a| a.vel);
            let peak = arps.iter().filter(|a| a.tick / BAR == b).map(|a| a.vel).fold(0.0, f32::max);
            assert!(of(9) == Some(peak) || of(9) == Some(0.2), "bar {b} peaks at beat three's ring");
        }
        // About the old fixed accent's level, so the drop keeps its lift
        // over the verse (`pulsefire-sim -- balance tin-carousel`).
        let mean = arps.iter().map(|a| a.vel).sum::<f32>() / arps.len() as f32;
        assert!((0.36..0.42).contains(&mean), "mean arp velocity {mean}");
    }
}
