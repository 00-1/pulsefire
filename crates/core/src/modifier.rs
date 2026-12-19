//! Run modifiers (GAME_DESIGN §7): one optional twist on a run. A clear at
//! full tempo without No-Fail or assist earns that modifier's medal.

use crate::chart::{cell_angles, Chart, Difficulty, Hand, Note, NoteKind, Shape, COLUMNS};
use crate::geom::length;
use crate::obstacle::Kind as ObstacleKind;
use crate::replay::{FLAG_FADE, FLAG_MIRROR, FLAG_ONE_HAND, FLAG_ONE_LIFE};
use crate::tempo::TempoMap;
use std::collections::BTreeMap;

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
    /// The whole chart for one hand ([`Chart::one_handed`]).
    OneHand,
}

impl Modifier {
    pub const ALL: [Modifier; 5] = [Modifier::None, Modifier::Mirror, Modifier::Fade, Modifier::OneLife, Modifier::OneHand];
    /// The ones with a medal, in display order.
    pub const MEDALS: [Modifier; 4] = [Modifier::Mirror, Modifier::Fade, Modifier::OneLife, Modifier::OneHand];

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
            Modifier::OneHand => 8,
        }
    }

    /// Replay header flag.
    pub fn flag(self) -> u32 {
        match self {
            Modifier::None => 0,
            Modifier::Mirror => FLAG_MIRROR,
            Modifier::Fade => FLAG_FADE,
            Modifier::OneLife => FLAG_ONE_LIFE,
            Modifier::OneHand => FLAG_ONE_HAND,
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

/// 1 HAND: the shortest time between two shots, seconds, and the fastest
/// swing from one target to the next, degrees per second.
fn one_hand_limits(d: Difficulty) -> (f64, f64) {
    match d {
        Difficulty::Easy => (0.50, 60.0),
        Difficulty::Normal => (0.34, 85.0),
        Difficulty::Hard => (0.25, 120.0),
        Difficulty::Expert => (0.18, 160.0),
    }
}

/// 1 HAND: the seven columns drawn in to the middle five, so one arm covers
/// 48 degrees instead of 72.
const ONE_HAND_WIDTH: f32 = 0.6;

fn one_hand_col(col: f32) -> f32 {
    let mid = f32::from(COLUMNS - 1) / 2.0;
    mid + ((col - mid) * ONE_HAND_WIDTH).round()
}

/// Where the hand is after a note's last part.
fn end_cell(n: &Note) -> (f32, f32) {
    match n.shape {
        Shape::Hold { path, len, .. } => path[usize::from(len).max(1) - 1],
        Shape::Burst { .. } | Shape::Split { .. } => n.pip_cell(n.pips().0),
        _ => (f32::from(n.col), n.row),
    }
}

/// One hand can finish `a` and still reach `b` in time.
pub fn one_hand_reaches(a: &Note, b: &Note, tempo: &TempoMap, d: Difficulty) -> bool {
    if b.tick <= a.end_tick() {
        return false;
    }
    let (gap, speed) = one_hand_limits(d);
    let secs = tempo.tick_to_seconds(b.tick) - tempo.tick_to_seconds(a.end_tick());
    let (from, to) = (end_cell(a), (f32::from(b.col), b.row));
    let (from, to) = (cell_angles(from.0, from.1, false), cell_angles(to.0, to.1, false));
    let degrees = f64::from(length(from.0 - to.0, from.1 - to.1));
    // A millisecond of slack, so rounding never splits equal rhythms.
    secs + 0.001 >= gap.max(degrees / speed)
}

/// How much a tick matters to the beat: bars, half bars, beats, eighths, rest.
fn beat_strength(tick: u64) -> u32 {
    [1920, 960, 480, 240].into_iter().filter(|s| tick % s == 0).count() as u32
}

impl Chart {
    /// The same chart for one hand alone. Every note is that hand's, a twin
    /// is its shell on that side, a burst too quick for one trigger is its
    /// head, lanes move in ([`ONE_HAND_WIDTH`]), and notes the hand cannot reach in time are left out, the ones
    /// off the beat first. Mines stay. Ids and ticks are unchanged.
    pub fn one_handed(&self, hand: Hand) -> Chart {
        let kind = if hand == Hand::Left { NoteKind::Left } else { NoteKind::Right };
        let (quickest, speed) = one_hand_limits(self.difficulty);
        let narrow = |n: &Note| {
            let mut n = *n;
            n.col = one_hand_col(f32::from(n.col)) as u8;
            match &mut n.shape {
                Shape::Tap | Shape::Armour { .. } | Shape::Guard { .. } => {}
                Shape::Split { dir, .. } => dir.0 *= ONE_HAND_WIDTH,
                Shape::Twin { col2, .. } => *col2 = one_hand_col(f32::from(*col2)) as u8,
                Shape::Hold { path, len, .. } => {
                    for p in &mut path[..usize::from(*len)] {
                        p.0 = one_hand_col(p.0);
                    }
                }
                Shape::Burst { dir, .. } => dir.0 *= ONE_HAND_WIDTH,
            }
            n
        };
        let (mines, mut shots): (Vec<Note>, Vec<Note>) = self.notes.iter().map(narrow).partition(|n| n.kind == NoteKind::Mine);
        for n in &mut shots {
            n.kind = kind;
            match n.shape {
                Shape::Twin { col2, row2 } => {
                    if hand == Hand::Right {
                        (n.col, n.row) = (col2, row2);
                    }
                    n.shape = Shape::Tap;
                }
                Shape::Burst { step, .. } | Shape::Armour { step, .. } | Shape::Split { step, .. } => {
                    let secs = self.tempo.tick_to_seconds(n.tick + step) - self.tempo.tick_to_seconds(n.tick);
                    // Between a splitter's two the hand crosses the whole way.
                    let across = if let Shape::Split { dir, .. } = n.shape { f64::from(24.0 * length(dir.0, dir.1)) / speed } else { 0.0 };
                    if secs + 0.001 < quickest.max(across) {
                        n.shape = Shape::Tap;
                    }
                }
                _ => {}
            }
        }
        shots.sort_by_key(|n| (std::cmp::Reverse(beat_strength(n.tick)), n.tick, n.id));
        let mut kept: BTreeMap<u64, Note> = BTreeMap::new();
        for n in shots {
            let before = kept.range(..=n.tick).next_back().is_none_or(|(_, p)| one_hand_reaches(p, &n, &self.tempo, self.difficulty));
            let after = kept.range(n.tick..).next().is_none_or(|(_, q)| one_hand_reaches(&n, q, &self.tempo, self.difficulty));
            if before && after {
                kept.insert(n.tick, n);
            }
        }
        let mut notes: Vec<Note> = kept.into_values().chain(mines).collect();
        notes.sort_by_key(|n| (n.tick, n.id));
        Chart { notes, ..self.clone() }
    }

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
                Shape::Tap | Shape::Armour { .. } => {}
                Shape::Guard { side } => *side = if *side == Hand::Left { Hand::Right } else { Hand::Left },
                Shape::Split { dir, .. } => dir.0 = 0.0 - dir.0,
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
        for (_, kind) in &mut out.obstacles {
            *kind = match *kind {
                ObstacleKind::WallLeft => ObstacleKind::WallRight,
                ObstacleKind::WallRight => ObstacleKind::WallLeft,
                ObstacleKind::Slug { az, el } => ObstacleKind::Slug { az: -az, el },
                ObstacleKind::Beam => ObstacleKind::Beam,
            };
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
    fn one_hand_takes_every_shape_and_drops_what_it_cannot_reach() {
        let mut path = [(0.0, 0.0); crate::chart::MAX_PATH];
        path[0] = (3.0, 2.0);
        path[1] = (4.0, 2.0);
        let note = |id, tick: u64, kind, col, shape| Note { id, tick, kind, col, row: 2.0, shape };
        // 120 BPM: a beat is 0.5 s. Hard: 0.25 s between shots, 120 deg/s.
        let c = Chart {
            song: "t".into(),
            title: "t".into(),
            difficulty: Difficulty::Hard,
            seed: 1,
            tempo: TempoMap::constant(120_000),
            lead: None,
            windows_ms: None,
            radius: None,
            notes: vec![
                note(1, 1920, NoteKind::Any, 2, Shape::Twin { col2: 4, row2: 3.0 }),
                note(2, 2040, NoteKind::Left, 3, Shape::Tap), // a sixteenth later: too soon
                note(3, 2400, NoteKind::Right, 3, Shape::Tap),
                Note { row: 4.0, ..note(4, 2640, NoteKind::Left, 0, Shape::Tap) }, // 34 degrees in 0.25 s: too far
                note(5, 2880, NoteKind::Left, 3, Shape::Hold { dur: 480, path, len: 2 }),
                note(6, 3120, NoteKind::Right, 3, Shape::Tap), // during the hold
                note(7, 3840, NoteKind::Any, 4, Shape::Burst { n: 2, step: 120, dir: (0.0, 0.5) }),
                note(8, 4320, NoteKind::Mine, 0, Shape::Tap),
                note(9, 4800, NoteKind::Any, 4, Shape::Burst { n: 2, step: 240, dir: (0.0, 0.5) }),
            ],
            obstacles: Vec::new(),
        };
        for (hand, kind, twin) in [(Hand::Left, NoteKind::Left, (2, 2.0)), (Hand::Right, NoteKind::Right, (4, 3.0))] {
            let o = c.one_handed(hand);
            o.validate().unwrap();
            assert_eq!(o.notes.iter().map(|n| n.id).collect::<Vec<_>>(), [1, 3, 5, 7, 8, 9]);
            assert!(o.notes.iter().all(|n| n.kind == if n.id == 8 { NoteKind::Mine } else { kind }));
            assert_eq!((o.notes[0].shape, o.notes[0].col, o.notes[0].row), (Shape::Tap, twin.0, twin.1));
            assert_eq!((o.notes[3].shape, o.notes[5].shape), (Shape::Tap, c.notes[8].shape), "only the slow burst stays");
            assert_eq!(o.notes[4].col, 1, "lanes move in");
            assert_eq!(Chart::parse(&o.to_text()).unwrap().notes, o.notes);
        }
        assert_ne!(c.one_handed(Hand::Left).hash(), c.one_handed(Hand::Right).hash());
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
            obstacles: Vec::new(),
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
