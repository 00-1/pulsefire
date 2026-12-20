//! The tune in the targets (GAME_DESIGN §5): one hand carries it through a
//! phrase while the other plays the drums, and the lowest and highest
//! notes of a kind of section are its lowest and highest targets.

use super::{Instr, Song, BAR};
use std::collections::BTreeMap;

/// Voices that can carry a tune.
pub(crate) fn sings(i: Instr) -> bool {
    matches!(i, Instr::Lead | Instr::Bell | Instr::Pluck | Instr::Pulse)
}

/// Semitones a range is taken to span at least, so that a tune on two
/// neighbouring notes does not leap from the floor to the top.
const LEAST_SPAN: f32 = 9.0;

/// Columns from the lowest note to the highest.
const LEAN: f32 = 3.0;

/// Lowest and highest note of each kind of section, so that a hook heard again
/// is placed as before, the lead's own and the other
/// tuneful voices' together.
pub(crate) struct Ranges(BTreeMap<(u64, bool), (f32, f32)>);

impl Ranges {
    /// `kind`: what a bar shares its range with.
    pub fn of(song: &Song, kind: impl Fn(usize) -> u64) -> Ranges {
        let mut out: BTreeMap<(u64, bool), (f32, f32)> = BTreeMap::new();
        for e in song.events.iter().filter(|e| sings(e.instr)) {
            let lead = e.instr == song.spec.lead;
            if lead && e.salience == 0 {
                continue;
            }
            let note = f32::from(e.note);
            let r = out.entry((kind((e.tick / BAR) as usize), lead)).or_insert((note, note));
            *r = (r.0.min(note), r.1.max(note));
        }
        for r in out.values_mut() {
            let short = (LEAST_SPAN - (r.1 - r.0)).max(0.0) * 0.5;
            *r = (r.0 - short, r.1 + short);
        }
        Ranges(out)
    }

    /// Where `note` lies in its kind of section: 0 at the bottom, 1 at the top.
    pub fn at(&self, kind: u64, lead: bool, note: u8) -> f32 {
        let Some((lo, hi)) = self.0.get(&(kind, lead)) else { return 0.5 };
        ((f32::from(note) - lo) / (hi - lo)).clamp(0.0, 1.0)
    }
}

/// Columns a note leans to the right for its `pitch` (0 to 1), as on a
/// keyboard. A phrase that mirrors the one before leans the other way.
pub(crate) fn lean(pitch: f32, mirror: bool) -> f32 {
    (pitch - 0.5) * if mirror { -LEAN } else { LEAN }
}
