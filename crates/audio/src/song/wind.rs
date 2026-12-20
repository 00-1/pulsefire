//! Second Wind's drop bass. Over IV I V vi each bar opens on its root,
//! pops the octave on the sixteenth after, and climbs the chord before
//! the last three notes walk by scale steps into the next root: down
//! from IV into I, up from I into V, down from V's upper octave into
//! vi and from vi into IV. The eighth bar softens under the
//! lead run. In the last drop, where the tempo shifts gear, the note on
//! the second beat's last eighth pops the octave too, so the line pumps.

/// Degree and velocity of the drop bass at 16th `step` of `bar`.
/// `step` is one of the line's onsets: 0, 3, 6, 8, 10, 12, 14.
pub(super) fn bass(bar: u32, step: u8, lift: bool) -> (i32, f32) {
    // Root, then the three steps into the next chord's root.
    let (root, third, walk) = match bar % 4 {
        0 => (3, 5, [3, 2, 1]),
        1 => (0, 2, [1, 2, 3]),
        2 => (4, 6, [8, 7, 6]),
        _ => (5, 7, [6, 5, 4]),
    };
    let soft = bar % 8 == 7 && step >= 8;
    let (d, vel) = match step {
        0 => (root, 1.0),
        3 => (root + 7, 0.7),
        6 if lift => (root + 7, 0.78),
        6 => (root, 0.82),
        8 => (third, 0.9),
        10 => (walk[0], 0.84),
        12 => (walk[1], 0.86),
        _ => (walk[2], 0.8),
    };
    (d, if soft { 0.72 } else { vel })
}

/// Velocity of the drop arpeggio's 16th `step` in `bar`. Under the
/// four-on-the-floor every kick is a ghost and the bass's onsets stay
/// light; the free sixteenths between them swell beat by beat, so each
/// bar gathers like a gust into the next downbeat. The fill bar's second
/// half leaves room for the snare roll and the lead's run.
pub(super) fn gust(bar: u32, step: u64) -> f32 {
    match (bar % 8, step) {
        (7, 8..) => 0.2,
        // The kicks (with the claps on two and four).
        (_, 0 | 4 | 8 | 12) => 0.24,
        // The bass's octave pop and its walk.
        (_, 3) => 0.28,
        (_, 6 | 10 | 14) => 0.34,
        // The gust: the free sixteenths rise through the bar.
        (_, 1) => 0.36,
        (_, 2) => 0.5,
        (_, 5) => 0.44,
        (_, 7) => 0.54,
        (_, 9) => 0.48,
        (_, 11) => 0.58,
        (_, 13) => 0.6,
        _ => 0.66,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{find, Section, Song, BAR, S16};
    use crate::synth::Instr;

    #[test]
    fn the_wind_bass_climbs_its_chords_and_walks_by_steps_into_the_next() {
        let spec = find("second-wind").unwrap();
        let song = Song::generate(spec);
        let degree = |n: u8| (0..21).find(|&d| spec.scale.note(spec.root, d) == n).expect("bass note in key");
        let bass = |b: usize| -> Vec<(u64, i32)> {
            let bar = b as u64 * BAR..(b as u64 + 1) * BAR;
            song.events.iter().filter(|e| e.instr == spec.bass && bar.contains(&e.tick)).map(|e| ((e.tick - bar.start) / S16, degree(e.note))).collect()
        };
        let (mut links, mut pumps, mut drop_bars) = (0, 0, 0);
        for b in 0..song.bars as usize {
            if song.bar_sections[b] != Section::Drop {
                continue;
            }
            drop_bars += 1;
            let this = bass(b);
            let root = degree(song.bar_chords[b][0]);
            if this.len() == 7 {
                assert_eq!(this.iter().map(|n| n.0).collect::<Vec<_>>(), [0, 3, 6, 8, 10, 12, 14], "bar {b}");
                // Opens on its chord's root, then pops its octave.
                assert_eq!(this[0].1, root, "bar {b}: {this:?}");
                assert_eq!(this[1].1, root + 7, "bar {b}: {this:?}");
                // The walk moves by scale steps only.
                for w in this[3..].windows(2).skip(1) {
                    assert_eq!((w[1].1 - w[0].1).abs(), 1, "bar {b} walks by steps: {this:?}");
                }
                pumps += usize::from(this[2].1 == root + 7);
            }
            // ... into the next drop bar's root.
            if song.bar_sections.get(b + 1) == Some(&Section::Drop) {
                let next = bass(b + 1);
                assert_eq!((next[0].1 - this.last().unwrap().1).abs(), 1, "bar {b} steps into {next:?}: {this:?}");
                links += 1;
            }
        }
        assert_eq!(drop_bars, 36, "drops of twelve and twenty-four bars");
        assert!(links >= 34, "{links} links");
        // Only the last drop, after the gear shift, pumps octaves.
        assert!((20..=24).contains(&pumps), "{pumps} pumping bars");
    }

    #[test]
    fn the_wind_arp_gathers_through_each_bar_between_kicks_and_bass() {
        let spec = find("second-wind").unwrap();
        let song = Song::generate(spec);
        let arps: Vec<_> = song.events.iter().filter(|e| e.section == Section::Drop && e.instr == Instr::Pluck).collect();
        assert!(arps.len() >= 3 * 8 * 16, "every drop plays the arp from its fifth bar: {}", arps.len());
        let at = |tick: u64, instr: &[Instr]| song.events.iter().any(|e| e.tick == tick && instr.contains(&e.instr) && e.vel > 0.5);
        for a in &arps {
            let step = a.tick % BAR / S16;
            if at(a.tick, &[Instr::Kick, Instr::Snare, Instr::Clap]) {
                assert!(a.vel <= 0.3, "arp at step {step} of tick {} over the drums: {}", a.tick, a.vel);
            }
            if a.vel > 0.45 {
                assert!(!at(a.tick, &[spec.bass]), "bass under the gust at step {step} of tick {}", a.tick);
            }
        }
        // Each beat's loudest note is louder than the last beat's, and the
        // bar peaks on its last sixteenth, into the next downbeat; fill
        // bars only through their first half.
        let bars: std::collections::BTreeSet<_> = arps.iter().map(|a| a.tick / BAR).collect();
        let mut gusts = 0;
        for &b in &bars {
            let peak = |beat: u64| arps.iter().filter(|a| a.tick / BAR == b && a.tick % BAR / (4 * S16) == beat).map(|a| a.vel).fold(0.0, f32::max);
            let rising = (1..4).take_while(|&beat| peak(beat) > peak(beat - 1)).count();
            assert!(rising >= 1, "bar {b} gathers past its first beat");
            if rising == 3 {
                gusts += 1;
            }
        }
        let start = |b: u64| (0..=b as usize).rev().take_while(|&i| song.bar_sections[i] == Section::Drop).last().unwrap() as u64;
        let fills = bars.iter().filter(|&&b| (b - start(b)) % 8 == 7).count();
        assert!(fills >= 3 && gusts == bars.len() - fills, "{gusts} full gusts in {} bars, {fills} fills", bars.len());
        // About the old fixed accent's level, so the drop keeps its lift
        // over the verse (`pulsefire-sim -- balance second-wind`).
        let mean = arps.iter().map(|a| a.vel).sum::<f32>() / arps.len() as f32;
        assert!((0.36..0.42).contains(&mean), "mean arp velocity {mean}");
    }
}
