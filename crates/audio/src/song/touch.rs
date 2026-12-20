//! A player's touch: how hard each stroke of the hats, the arps and the ghost
//! notes falls drifts a little, as a drummer's hand does, so no bar is a copy
//! of another. The drift is correlated (slow swells under small differences):
//! listeners prefer that to plain chance (Hennig et al., PLoS ONE 2011).
//!
//! Loudness only. No note moves, because players time their shots by what they
//! hear, and whatever a chart is made from keeps its level.

use super::{BEAT, S16};
use crate::synth::Instr;

/// Ticks between the points of each swell: a stroke, a beat, a bar, a phrase.
const SWELLS: [u64; 4] = [S16, BEAT, 4 * BEAT, 16 * BEAT];

/// The most a stroke may gain or lose, as a share of its velocity.
fn depth(instr: Instr) -> f32 {
    match instr {
        Instr::Hat | Instr::OpenHat => 0.3,
        Instr::Pluck | Instr::Pulse | Instr::Bell => 0.2,
        Instr::Snare | Instr::Clap => 0.3,
        _ => 0.0,
    }
}

/// What to multiply the velocity of a stroke nobody shoots at by. Closed and
/// open hats share a hand, so they swell together; so do the drum's voices.
pub(crate) fn touch(seed: u64, instr: Instr, tick: u64) -> f32 {
    let depth = depth(instr);
    if depth == 0.0 {
        return 1.0;
    }
    let hand = match instr {
        Instr::Hat | Instr::OpenHat => 1,
        Instr::Snare | Instr::Clap => 2,
        _ => 3,
    };
    let drift: f32 = SWELLS
        .iter()
        .zip(0u64..)
        .map(|(&span, i)| {
            let at = |n: u64| chance(seed ^ (hand << 60) ^ (i << 56) ^ n);
            let (n, k) = (tick / span, (tick % span) as f32 / span as f32);
            at(n) + (at(n + 1) - at(n)) * k
        })
        .sum();
    1.0 + depth * drift / SWELLS.len() as f32
}

/// An even spread over -1..1 (splitmix64).
fn chance(x: u64) -> f32 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 23) as f32 - 1.0
}

#[cfg(test)]
mod tests {
    use super::super::{Section, Song, BAR, CATALOGUE};
    use super::*;
    use crate::mixer::FrameEvent;
    use crate::synth::Patch;

    #[test]
    fn strokes_drift_a_little_around_their_level_and_never_jump() {
        for spec in CATALOGUE {
            let hats: Vec<f32> = (0..1024).map(|i| touch(spec.seed, Instr::Hat, i * S16)).collect();
            let mean = hats.iter().sum::<f32>() / hats.len() as f32;
            let spread = (hats.iter().map(|h| (h - mean).powi(2)).sum::<f32>() / hats.len() as f32).sqrt();
            assert!((mean - 1.0).abs() < 0.04, "{}: mean {mean}", spec.id);
            assert!((0.04..0.13).contains(&spread), "{}: spread {spread}", spec.id);
            assert!(hats.iter().all(|h| (0.7..=1.3).contains(h)), "{}", spec.id);
            // Neighbours are more alike than strokes far apart.
            let apart = |n: usize| hats.iter().zip(&hats[n..]).map(|(a, b)| (a - b).abs()).sum::<f32>() / (hats.len() - n) as f32;
            assert!(apart(1) < 0.8 * apart(256), "{}: {} {}", spec.id, apart(1), apart(256));
        }
    }

    #[test]
    fn no_two_bars_of_hats_are_alike_and_what_a_chart_is_made_from_stays_even() {
        for spec in CATALOGUE.into_iter().filter(|s| !s.tutorial) {
            let song = Song::generate(spec);
            let events = song.compile(48_000);
            let frame = |tick| song.tempo.tick_to_frame(tick, 48_000);
            let found = |e: &super::super::SeqEvent| -> Vec<&FrameEvent> {
                let from = events.partition_point(|f| f.frame < frame(e.tick));
                events[from..].iter().take_while(|f| f.frame == frame(e.tick)).filter(|f| f.patch == Patch::Instr(e.instr)).collect()
            };
            // Outside verses, and drops before the last, compile leaves levels as written.
            let climb = song.last_drop_tick().unwrap();
            for e in song.events.iter().filter(|e| e.salience > 0 && (e.section == Section::Break || (e.section == Section::Drop && e.tick >= climb))) {
                assert!(found(e).iter().any(|f| f.vel == e.vel), "{}: {:?} at {} changed its level", spec.id, e.instr, e.tick);
            }
            let bars: Vec<Vec<u32>> = (0..song.bars as usize)
                .filter(|&b| song.bar_sections[b] == Section::Drop)
                .map(|b| {
                    let t0 = b as u64 * BAR;
                    events.iter().filter(|f| (frame(t0)..frame(t0 + BAR)).contains(&f.frame) && f.patch == Patch::Instr(Instr::Hat)).map(|f| f.vel.to_bits()).collect()
                })
                .filter(|hats: &Vec<u32>| hats.len() > 3)
                .collect();
            assert!(bars.len() > 4, "{}", spec.id);
            for (i, a) in bars.iter().enumerate() {
                assert!(bars[..i].iter().all(|b| a != b), "{}: two bars of hats are the same", spec.id);
            }
        }
    }
}
