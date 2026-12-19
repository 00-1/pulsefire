//! Where each instrument stands between the ears: -1 left, 1 right.

use crate::synth::Instr;

/// Hats and plucks step from side to side, hit by hit.
const HAT: f32 = 0.45;
const PLUCK: f32 = 0.35;

/// Places a song's notes in the order they are played.
#[derive(Default)]
pub struct Stage {
    hats: bool,
    open: bool,
    plucks: bool,
}

impl Stage {
    /// `voice`: which note of the chord a pad plays, from the root.
    pub fn pan(&mut self, instr: Instr, voice: Option<usize>) -> f32 {
        let mut step = |left: fn(&mut Stage) -> &mut bool, by: f32| {
            let left = left(self);
            *left = !*left;
            if *left { -by } else { by }
        };
        match instr {
            // What carries the beat and the tune stands in the middle.
            Instr::Kick | Instr::Bass | Instr::Reese | Instr::Riser | Instr::SubDrop => 0.0,
            Instr::Snare | Instr::Clap | Instr::Lead | Instr::Bell | Instr::Pulse => 0.0,
            Instr::Crash => -0.2,
            Instr::Hat => step(|s| &mut s.hats, HAT),
            Instr::OpenHat => step(|s| &mut s.open, -HAT),
            Instr::Pluck => step(|s| &mut s.plucks, PLUCK),
            // Root left, third in the middle, fifth right.
            Instr::Pad => voice.map_or(0.0, |i| i as f32 * 0.4 - 0.4),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song::{Song, CATALOGUE};
    use crate::synth::Patch;

    #[test]
    fn hats_and_plucks_change_sides_and_the_tune_stays_in_the_middle() {
        for spec in CATALOGUE {
            let events = Song::generate(spec).compile(48_000);
            let pans = |i: Instr| events.iter().filter(|e| e.patch == Patch::Instr(i)).map(|e| e.pan).collect::<Vec<_>>();
            for i in [Instr::Hat, Instr::OpenHat, Instr::Pluck] {
                assert!(pans(i).windows(2).all(|w| w[0] == -w[1] && w[0] != 0.0), "{} {i:?}", spec.id);
            }
            for i in [Instr::Kick, Instr::Bass, Instr::Reese, Instr::Snare, Instr::Lead, Instr::Bell, Instr::Pulse] {
                assert!(pans(i).iter().all(|&p| p == 0.0), "{} {i:?}", spec.id);
            }
        }
    }
}
