//! Run modifiers (GAME_DESIGN §7): one optional twist on a run. A clear at
//! full tempo without No-Fail or assist earns that modifier's medal.

use crate::chart::{Chart, NoteKind, Shape, COLUMNS};
use crate::replay::{FLAG_FADE, FLAG_MIRROR, FLAG_ONE_LIFE};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Modifier {
    #[default]
    None,
    /// Left and right swapped: lanes, hands, hold paths and bursts.
    Mirror,
    /// Targets vanish before they arrive ([`fade_visibility`]).
    Fade,
    /// The first miss, mine or broken hold fails the run.
    OneLife,
}

impl Modifier {
    pub const ALL: [Modifier; 4] = [Modifier::None, Modifier::Mirror, Modifier::Fade, Modifier::OneLife];
    /// The ones with a medal, in display order.
    pub const MEDALS: [Modifier; 3] = [Modifier::Mirror, Modifier::Fade, Modifier::OneLife];

    pub fn next(self) -> Modifier {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }

    /// Bit in a saved medal set; 0 for no modifier. Stored: never renumber.
    pub fn medal_bit(self) -> u8 {
        match self {
            Modifier::None => 0,
            Modifier::Mirror => 1,
            Modifier::Fade => 2,
            Modifier::OneLife => 4,
        }
    }

    /// Replay header flag.
    pub fn flag(self) -> u32 {
        match self {
            Modifier::None => 0,
            Modifier::Mirror => FLAG_MIRROR,
            Modifier::Fade => FLAG_FADE,
            Modifier::OneLife => FLAG_ONE_LIFE,
        }
    }

    pub fn from_flags(flags: u32) -> Modifier {
        Self::MEDALS.into_iter().find(|m| flags & m.flag() != 0).unwrap_or_default()
    }
}

/// FADE: how much of a target is left at approach progress `near`
/// (0 = just spawned, 1 = on its beat). Whole for the first 40 %, gone from
/// 72 % on, so the last 0.3 to 0.5 s are played from memory and the music.
pub fn fade_visibility(near: f32) -> f32 {
    let k = ((near - 0.40) / 0.32).clamp(0.0, 1.0);
    1.0 - k * k * (3.0 - 2.0 * k)
}

impl Chart {
    /// The same chart with left and right swapped. Its hash differs; ids,
    /// ticks and rows are unchanged. Mirroring twice gives the original.
    pub fn mirrored(&self) -> Chart {
        let flip = |c: u8| COLUMNS - 1 - c;
        let mut out = self.clone();
        for n in &mut out.notes {
            n.kind = match n.kind {
                NoteKind::Left => NoteKind::Right,
                NoteKind::Right => NoteKind::Left,
                k => k,
            };
            let (col, row) = (n.col, n.row);
            n.col = flip(col);
            match &mut n.shape {
                Shape::Tap => {}
                Shape::Twin { col2, row2 } => {
                    // The note's own cell is always the left-hand shell.
                    n.col = flip(*col2);
                    n.row = *row2;
                    *col2 = flip(col);
                    *row2 = row;
                }
                Shape::Hold { path, len, .. } => {
                    for p in &mut path[..usize::from(*len)] {
                        p.0 = f32::from(COLUMNS - 1) - p.0;
                    }
                }
                // `0.0 -` keeps a vertical burst's zero positive.
                Shape::Burst { dir, .. } => dir.0 = 0.0 - dir.0,
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_and_bits_are_distinct_and_round_trip() {
        let (mut bits, mut flags) = (0, 0);
        for m in Modifier::MEDALS {
            assert_eq!((bits & m.medal_bit(), flags & m.flag()), (0, 0), "{m:?}");
            bits |= m.medal_bit();
            flags |= m.flag();
            assert_eq!(Modifier::from_flags(m.flag() | crate::replay::FLAG_SEATED), m);
        }
        assert_eq!(Modifier::from_flags(crate::replay::FLAG_SEATED), Modifier::None);
        assert_eq!(Modifier::ALL.into_iter().fold(Modifier::None, |m, _| m.next()), Modifier::None);
    }

    #[test]
    fn fade_hides_targets_before_their_beat() {
        assert_eq!((fade_visibility(0.0), fade_visibility(0.4)), (1.0, 1.0));
        assert!(fade_visibility(0.72) < 1e-5 && fade_visibility(1.0) == 0.0);
        assert!((0..100).all(|i| fade_visibility(i as f32 / 100.0) >= fade_visibility((i + 1) as f32 / 100.0)));
    }

    #[test]
    fn mirror_swaps_hands_and_columns_of_every_shape() {
        let mut path = [(0.0, 0.0); crate::chart::MAX_PATH];
        path[0] = (1.0, 2.0);
        path[1] = (4.0, 3.0);
        let note = |id, tick: u64, kind, col, shape| crate::chart::Note { id, tick, kind, col, row: 2.0, shape };
        let c = Chart {
            song: "t".into(),
            title: "t".into(),
            difficulty: crate::chart::Difficulty::Hard,
            seed: 1,
            tempo: crate::tempo::TempoMap::constant(120_000),
            lead: None,
            windows_ms: None,
            radius: None,
            notes: vec![
                note(1, 480, NoteKind::Left, 0, Shape::Tap),
                note(2, 960, NoteKind::Any, 1, Shape::Twin { col2: 4, row2: 3.0 }),
                note(3, 1440, NoteKind::Right, 1, Shape::Hold { dur: 480, path, len: 2 }),
                note(4, 2400, NoteKind::Any, 2, Shape::Burst { n: 3, step: 120, dir: (1.0, 0.5) }),
                note(5, 3840, NoteKind::Mine, 3, Shape::Tap),
            ],
        };
        c.validate().unwrap();
        let m = c.mirrored();
        m.validate().unwrap();
        assert_ne!(m.hash(), c.hash());
        assert_eq!((m.notes[0].kind, m.notes[0].col), (NoteKind::Right, 6));
        // Left shell was b2, right e3: now left c3, right f2.
        assert_eq!((m.notes[1].col, m.notes[1].row, m.notes[1].shape), (2, 3.0, Shape::Twin { col2: 5, row2: 2.0 }));
        let Shape::Hold { path, .. } = m.notes[2].shape else { panic!() };
        assert_eq!((m.notes[2].kind, m.notes[2].col, path[0], path[1]), (NoteKind::Left, 5, (5.0, 2.0), (2.0, 3.0)));
        assert_eq!((m.notes[3].col, m.notes[3].shape), (4, Shape::Burst { n: 3, step: 120, dir: (-1.0, 0.5) }));
        assert_eq!((m.notes[4].col, m.notes[4].kind), (3, NoteKind::Mine));
        // What is written is what is played, and twice is the original.
        assert_eq!(Chart::parse(&m.to_text()).unwrap().notes, m.notes);
        assert_eq!(m.mirrored().notes, c.notes);
    }
}
