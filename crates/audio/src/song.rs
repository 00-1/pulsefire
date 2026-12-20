//! Original procedural songs. One seeded event schedule drives both the
//! music and every difficulty's chart, so targets always land on sounds.

mod hats;
mod hook;
pub(crate) mod mines;
mod moments;

use crate::mixer::FrameEvent;
use crate::rng::Rng;
use crate::synth;
use crate::synth::{midi_to_hz, Instr, Patch};
use pulsefire_core::chart::{Chart, Difficulty, Hand, Note, NoteKind, Shape, HOLD_TICK};
use pulsefire_core::tempo::{TempoChange, TempoMap, PPQ};
use std::collections::BTreeSet;

mod bursts;
mod ramp;
mod runs;
mod twins;
mod hand_off;
mod melody;
mod stage;
mod carousel;
mod courier;
mod lantern;
mod ember;
mod wind;
mod radio;
mod parade;
pub(crate) mod figures;

pub(crate) const BEAT: u64 = PPQ as u64;
pub(crate) const BAR: u64 = 4 * BEAT;
pub(crate) const S16: u64 = BEAT / 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    Minor,
    Dorian,
    Phrygian,
    Major,
    Mixolydian,
}

impl Scale {
    fn steps(self) -> [u8; 7] {
        match self {
            Scale::Minor => [0, 2, 3, 5, 7, 8, 10],
            Scale::Dorian => [0, 2, 3, 5, 7, 9, 10],
            Scale::Phrygian => [0, 1, 3, 5, 7, 8, 10],
            Scale::Major => [0, 2, 4, 5, 7, 9, 11],
            Scale::Mixolydian => [0, 2, 4, 5, 7, 9, 10],
        }
    }
    /// MIDI note for scale degree `d` (may be negative / beyond an octave).
    pub fn note(self, root: u8, d: i32) -> u8 {
        let o = d.div_euclid(7);
        let i = d.rem_euclid(7) as usize;
        (i32::from(root) + 12 * o + i32::from(self.steps()[i])).clamp(0, 127) as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Intro,
    Build,
    Verse,
    Drop,
    Break,
    Outro,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Groove {
    /// Four-on-the-floor kick, backbeat snare.
    Straight,
    /// Snare on beat 3 only, kick on 1 and the "and" of 2.
    HalfTime,
    /// Syncopated kick pattern.
    Broken,
    /// Both half-bar beats, with 16th pushes between them.
    Funk,
    /// Four-on-the-floor under an off-beat 3+3+2 snare.
    Dembow,
    /// Two-step break: kicks on 1 and the push after 3, ghosted snares.
    Breakbeat,
    /// For [`Feel::Triple`]: four on the floor, then two bars of kicks
    /// that skip into beats 3 and 1.
    Carousel,
}

/// How a beat divides. Every feel lives in the tempo map, so a beat is
/// always `PPQ` ticks and a bar four beats, whatever the player hears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feel {
    /// Even 16ths.
    Straight,
    /// Triplet shuffle: the first eighth of every beat lasts twice the
    /// second. Such a song has no 16ths and no tempo changes.
    Shuffle,
    /// 12/8: the shuffle with the middle third played too. 16th steps 0, 1
    /// and 2 of each beat are its even thirds; step 3 is never used.
    Triple,
}

impl Feel {
    /// The shuffle's tempo map.
    fn swung(self) -> bool {
        self != Feel::Straight
    }
    /// Whether the fast layers play 16th step `st`.
    pub(crate) fn has_step(self, st: u64) -> bool {
        match self {
            Feel::Straight => true,
            Feel::Shuffle => st % 2 == 0,
            Feel::Triple => st % 4 != 3,
        }
    }
}

/// A four-bar melody in scale degrees from the lead's root, written against
/// the song's `chords`: per bar (16th step 0..16, degree, length in 16ths).
#[derive(Clone, Copy, Debug)]
pub struct Hook(pub [&'static [(u8, i32, u8)]; 4]);

impl Hook {
    /// Lowest and highest degree.
    fn span(&self) -> (i32, i32) {
        self.0.iter().flat_map(|b| b.iter()).fold((i32::MAX, i32::MIN), |(lo, hi), n| (lo.min(n.1), hi.max(n.1)))
    }

    /// Emit one bar: `f(tick, degree, length, velocity)`.
    fn emit(&self, t0: u64, bar: u32, mut f: impl FnMut(u64, i32, u64, f32)) {
        for &(step, d, len) in self.0[bar as usize % 4] {
            let vel = if step % 4 == 0 { 0.95 } else { 0.75 };
            f(t0 + u64::from(step) * S16, d, u64::from(len) * S16, vel);
        }
    }
}

/// What makes a song itself: its chords, tune and bass line.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// Four-bar progression (scale degrees of the roots, 0 = tonic).
    pub chords: [i32; 4],
    /// The verse's contrasting progression.
    pub verse: [i32; 4],
    pub hook: Hook,
    /// One bar of the drop's bass: (16th step, degrees above the chord root,
    /// length in 16ths).
    pub bass: &'static [(u8, i32, u8)],
    /// The verse's own tune, over `verse`. It stays inside the hook's range,
    /// so targets map pitch to height the same way in both.
    pub tune: Hook,
    /// One bar of the verse's bass, like `bass`.
    pub verse_bass: &'static [(u8, i32, u8)],
    /// One bar of the break's plucked figure, like `bass`.
    pub rest: &'static [(u8, i32, u8)],
    /// One bar of the opening figure on the lead voice, like `bass`. Octaves
    /// are folded into the hook's range.
    pub intro: &'static [(u8, i32, u8)],
    /// Kick steps under the second half of the intro.
    pub pulse: &'static [u64],
    /// One bar of the build's bass, like `bass`.
    pub build_bass: &'static [(u8, i32, u8)],
    /// One bar of the build's plucks: (16th step, chord tone counted up from
    /// the root, length in 16ths). It climbs a tone with each quarter of the
    /// build.
    pub climb: &'static [(u8, u8, u8)],
    /// Snare steps of the last bar before a drop.
    pub roll: &'static [u64],
}

const FIRST_LIGHT: Style = Style {
    // I V vi IV: open and plain.
    chords: [0, 4, 5, 3],
    verse: [3, 0, 4, 0],
    hook: Hook([
        &[(0, 4, 4), (6, 2, 2), (8, 4, 4), (12, 7, 4)],
        &[(0, 6, 4), (6, 4, 2), (8, 1, 6)],
        &[(0, 5, 4), (6, 7, 2), (8, 7, 4), (12, 5, 4)],
        &[(0, 5, 4), (4, 4, 4), (8, 3, 6)],
    ]),
    bass: &[(0, 0, 6), (6, 0, 2), (8, 0, 4), (14, 4, 2)],
    // Long steps between the chords.
    tune: Hook([
        &[(0, 5, 8), (8, 3, 8)],
        &[(0, 4, 8), (8, 2, 8)],
        &[(0, 4, 8), (8, 6, 8)],
        &[(0, 4, 12)],
    ]),
    verse_bass: &[(0, 0, 8), (8, 0, 8)],
    rest: &[(0, 0, 2), (2, 2, 2), (4, 4, 2), (6, 0, 2), (8, 9, 2), (10, 11, 2), (12, 7, 2), (14, 9, 2)],
    // Opens on two slow notes, like a sunrise.
    intro: &[(0, 0, 8), (8, 4, 8)],
    pulse: &[0, 8],
    build_bass: &[(0, 0, 4), (4, 0, 4), (8, 0, 4), (12, 4, 4)],
    climb: &[(0, 0, 2), (4, 1, 2), (8, 2, 2), (12, 1, 2)],
    roll: &[8, 10, 12, 14],
};

// Dm Bb F C. Climb against the falling bells, then walk back down.
// The lift opens the first and third climbs out to octaves. Keep the
// E-to-D turnaround low, especially under the eight-bar snare fill.
fn glasswork_bass(bar: u32, step: u8, lift: bool) -> (i32, f32) {
    let degrees = if lift {
        [[0, 4, 7, 4], [5, 7, 5, 7], [2, 6, 9, 6], [6, 3, 6, 1]]
    } else {
        [[0, 2, 4, 4], [5, 2, 0, 0], [2, 4, 6, 4], [6, 3, 1, 1]]
    };
    let beat = usize::from(step / 4);
    let vel = if bar % 8 == 7 && beat >= 2 { 0.65 } else { [1.0, 0.8, 0.95, 0.82][beat] };
    (degrees[bar as usize % 4][beat], vel)
}

// Echo the bells' 0-3-6 rhythm a sixteenth late. Trade the accent
// between halves of the bar, then yield to the run and snare fill.
fn glasswork_pluck(bar: u32, step: u64) -> f32 {
    match step {
        8.. if bar % 8 == 7 => 0.24,
        // The fourth bar has a bell on 12. Answer it on 13.
        12 if bar % 4 == 3 => 0.28,
        13 if bar % 4 == 3 => 0.58,
        1 | 4 | 7 | 9 | 12 | 15 => {
            if (step < 8) == (bar % 2 == 0) { 0.58 } else { 0.44 }
        }
        _ => 0.28,
    }
}

const GLASSWORK: Style = Style {
    // i VI III VII, falling bell threes over four.
    chords: [0, 5, 2, 6],
    verse: [3, 5, 0, 4],
    hook: Hook([
        &[(0, 4, 3), (3, 2, 3), (6, 0, 2), (8, 2, 6), (14, 3, 2)],
        &[(0, 5, 3), (3, 2, 3), (6, 0, 2), (8, 2, 6)],
        &[(0, 4, 3), (3, 2, 3), (6, 6, 2), (8, 4, 6), (14, 5, 2)],
        &[(0, 6, 3), (3, 3, 3), (6, 1, 2), (8, 3, 4), (12, 1, 4)],
    ]),
    bass: &[(2, 0, 2), (6, 0, 2), (10, 0, 2), (14, 4, 2)],
    // Rises where the hook falls; the break rains down.
    tune: Hook([
        &[(0, 3, 6), (6, 4, 2), (8, 5, 8)],
        &[(0, 5, 6), (6, 4, 2), (8, 2, 8)],
        &[(0, 4, 6), (6, 3, 2), (8, 2, 4), (12, 0, 4)],
        &[(0, 1, 12)],
    ]),
    verse_bass: &[(0, 0, 6), (6, 4, 2), (8, 0, 8)],
    rest: &[(0, 9, 2), (2, 7, 2), (4, 4, 2), (6, 2, 2), (8, 7, 2), (10, 4, 2), (12, 2, 2), (14, 0, 2)],
    // Opens on three far-off bells.
    intro: &[(0, 4, 6), (6, 2, 6), (12, 4, 4)],
    pulse: &[0, 12],
    build_bass: &[(0, 0, 2), (4, 0, 2), (8, 0, 2), (10, 0, 2), (14, 4, 2)],
    climb: &[(0, 0, 1), (3, 1, 1), (6, 2, 1), (8, 1, 1), (11, 2, 1), (14, 0, 1)],
    roll: &[4, 8, 10, 12, 13, 14, 15],
};
// Ember Relay: plant each pair on the root and let the second note
// trace the chord. On the lift, answer the rising hook from above.
// Fold the F and G chord tones down to keep the line around A1–A2.
fn ember_gallop(bar: u32, step: u8, lift: bool) -> (i32, f32) {
    if step % 4 == 2 {
        return (0, 1.0);
    }
    let replies = if lift {
        [[7, 4, 2, 0], [2, 4, 7, 4], [-3, 0, -3, -5], [0, -3, -5, 0]]
    } else {
        [[0, 0, 2, 4], [0, 4, 2, 0], [0, -3, 0, -5], [-3, 0, -5, 0]]
    };
    // Every eight bars leave the last pickup under the snare fill.
    let vel = if bar % 8 == 7 && step == 15 { 0.55 } else { 0.78 };
    (replies[bar as usize % 4][step as usize / 4], vel)
}

const EMBER_RELAY: Style = Style {
    // i i VI VII with a galloping off-beat bass.
    chords: [0, 0, 5, 6],
    verse: [3, 5, 0, 6],
    hook: Hook([
        &[(0, 0, 2), (3, 0, 2), (6, 2, 2), (8, 4, 3), (11, 2, 1), (12, 3, 2), (14, 2, 2)],
        &[(0, 0, 2), (3, 0, 2), (6, 2, 2), (8, 4, 3), (11, 6, 1), (12, 4, 4)],
        &[(0, 5, 2), (3, 5, 2), (6, 4, 2), (8, 2, 3), (11, 4, 1), (12, 5, 2), (14, 4, 2)],
        &[(0, 6, 2), (3, 6, 2), (6, 5, 2), (8, 3, 4), (12, 1, 2), (14, 3, 2)],
    ]),
    bass: &[(2, 0, 1), (3, 0, 1), (6, 0, 1), (7, 0, 1), (10, 0, 1), (11, 0, 1), (14, 0, 1), (15, 0, 1)],
    // Leans on the second beat over a steady pulse.
    tune: Hook([
        &[(0, 3, 4), (4, 5, 6), (10, 4, 2), (12, 3, 4)],
        &[(0, 2, 8), (8, 0, 4), (12, 2, 4)],
        &[(0, 4, 4), (4, 2, 6), (10, 3, 2), (12, 4, 4)],
        &[(0, 3, 8), (8, 1, 8)],
    ]),
    verse_bass: &[(2, 0, 2), (6, 0, 2), (10, 0, 2), (14, 0, 2)],
    rest: &[(0, 0, 2), (2, 4, 2), (4, 7, 2), (6, 4, 2), (8, 0, 2), (10, 4, 2), (12, 7, 2), (14, 4, 2)],
    // Opens on a message passed along over a double heartbeat.
    intro: &[(0, 0, 2), (3, 0, 1), (4, 4, 4), (10, 2, 2)],
    pulse: &[0, 3],
    build_bass: &[(0, 0, 2), (3, 0, 1), (4, 0, 2), (6, 0, 2), (8, 0, 2), (11, 0, 1), (12, 0, 2), (14, 0, 2)],
    climb: &[(2, 0, 2), (6, 1, 2), (10, 2, 2), (14, 1, 2)],
    roll: &[0, 3, 4, 7, 8, 10, 11, 12, 14, 15],
};

// Static Bloom: group eight beats across the bar line as 3 + 3 + 2.
fn bloom_accent(bar: u32, beat: u64) -> bool {
    matches!(u64::from(bar % 2) * 4 + beat, 0 | 3 | 6)
}

// Walk down under the climbing hook, then up on I to turn back to IV.
// The upper notes keep bouncing to the root until the final drop,
// where they follow the moving line exactly an octave above.
fn bloom_bass(bar: u32, step: u8, up: i32, lift: bool) -> (i32, f32) {
    let beat = usize::from(step / 4);
    let walk = match bar % 4 {
        0 => [0, 0, -3, 0],
        1 => [0, -3, -5, -3],
        2 => [0, -3, -5, -7],
        _ => [0, 2, 4, 2],
    };
    let accent = bloom_accent(bar, beat as u64);
    if up == 0 {
        (walk[beat], if accent { 1.0 } else { 0.88 })
    } else {
        let up = if lift { walk[beat] + up } else { up };
        (up, if accent { 0.92 } else { 0.76 })
    }
}

// The arp shares the hook's pulse voice. Answer on the intervening
// sixteenths in pairs, leaving the bass accents and snare fill clear.
fn bloom_pulse(bar: u32, step: u64) -> f32 {
    if bar % 8 == 7 && step >= 12 {
        0.25
    } else if bloom_accent(bar, step / 4) {
        0.34
    } else {
        [0.31, 0.5, 0.31, 0.46][step as usize % 4]
    }
}

const STATIC_BLOOM: Style = Style {
    // IV V vi I: climbs a step a bar, with an octave-bouncing bass.
    chords: [3, 4, 5, 0],
    verse: [1, 4, 0, 5],
    hook: Hook([
        &[(0, 5, 2), (2, 3, 2), (4, 5, 2), (6, 7, 4), (10, 5, 2), (12, 3, 4)],
        &[(0, 6, 2), (2, 4, 2), (4, 6, 2), (6, 8, 4), (10, 6, 2), (12, 4, 4)],
        &[(0, 7, 2), (2, 5, 2), (4, 7, 2), (6, 9, 4), (10, 7, 2), (12, 5, 4)],
        &[(0, 4, 4), (4, 2, 2), (6, 4, 6), (12, 2, 2), (14, 4, 2)],
    ]),
    bass: &[(2, 0, 1), (3, 7, 1), (6, 0, 1), (7, 7, 1), (10, 0, 1), (11, 7, 1), (14, 0, 1), (15, 7, 1)],
    // Three quick steps and a held note, a step higher each time.
    tune: Hook([
        &[(0, 3, 2), (2, 4, 2), (4, 5, 8)],
        &[(0, 4, 2), (2, 5, 2), (4, 6, 8)],
        &[(0, 7, 6), (6, 6, 2), (8, 4, 8)],
        &[(0, 5, 4), (4, 4, 4), (8, 2, 8)],
    ]),
    verse_bass: &[(0, 0, 2), (6, 0, 2), (8, 0, 2), (14, 4, 2)],
    rest: &[(0, 0, 2), (2, 2, 2), (4, 4, 2), (6, 7, 2), (8, 9, 2), (10, 7, 2), (12, 4, 2), (14, 2, 2)],
    // Opens on pops and a held note; the build pumps in octaves.
    intro: &[(0, 4, 1), (2, 4, 1), (6, 2, 2), (8, 0, 4)],
    pulse: &[0, 6],
    build_bass: &[(0, 0, 1), (2, 7, 1), (4, 0, 1), (6, 7, 1), (8, 0, 1), (10, 7, 1), (12, 0, 1), (14, 7, 1)],
    climb: &[(0, 0, 1), (1, 1, 1), (4, 1, 1), (5, 2, 1), (8, 0, 1), (9, 1, 1), (12, 1, 1), (13, 2, 1)],
    roll: &[0, 4, 8, 10, 12, 13, 14, 15],
};
const LANTERN_DRIFT: Style = Style {
    // I iii vi IV in long notes.
    chords: [0, 2, 5, 3],
    verse: [3, 4, 2, 5],
    hook: Hook([
        &[(0, 4, 8), (8, 2, 6), (14, 3, 2)],
        &[(0, 4, 8), (8, 6, 8)],
        &[(0, 7, 8), (8, 5, 6), (14, 4, 2)],
        &[(0, 3, 12), (12, 2, 4)],
    ]),
    bass: &[(0, 0, 6), (6, 0, 4), (10, 4, 4), (14, 0, 2)],
    // Moves more than the hook does; the break barely moves.
    tune: Hook([
        &[(0, 5, 4), (4, 4, 2), (6, 5, 2), (8, 7, 8)],
        &[(0, 6, 4), (4, 5, 2), (6, 4, 2), (8, 6, 8)],
        &[(0, 4, 4), (4, 3, 2), (6, 2, 2), (8, 4, 8)],
        &[(0, 5, 6), (6, 3, 2), (8, 2, 8)],
    ]),
    verse_bass: &[(0, 0, 8), (10, 4, 6)],
    rest: &[(0, 0, 4), (4, 4, 4), (8, 7, 6), (14, 4, 2)],
    // Opens on one note and its answer.
    intro: &[(0, 4, 12), (12, 2, 4)],
    pulse: &[0, 14],
    build_bass: &[(0, 0, 12), (12, 4, 4)],
    climb: &[(0, 0, 4), (6, 1, 4), (12, 2, 4)],
    roll: &[8, 12, 14],
};
// Thumb on the root, a muted third into the octave pop, then a reply
// that changes with the bells. Gm C Gm F. Walk down under the rising
// eighth-bar run and let the snare take the last beat.
fn copper_bass(bar: u32, step: u8, up: i32) -> (i32, f32) {
    let i = (bar % 4) as usize;
    match step {
        0 => (up, 1.0),
        3 => (up, 0.75),
        4 => (up, 0.98),
        7 => (up, 0.8),
        10 => (if i < 2 { 0 } else { 4 }, 0.95),
        11 if bar % 8 == 7 => (2, 0.8),
        11 => ([7, 0, 2, 0][i], 0.93),
        _ if bar % 8 == 7 => (0, 0.7),
        _ => ([2, 2, 4, -5][i], 0.88),
    }
}

// Slip a pluck between each beat and the next offbeat. Shorten the
// reply as the bells fill the second half of bars three and four.
fn copper_pluck(bar: u32, step: u64) -> f32 {
    match (bar % 4, step) {
        (2 | 3, 8..) => 0.26,
        (_, 1 | 5 | 9 | 13) => 0.59,
        _ => 0.28,
    }
}

const COPPER_CIRCUIT: Style = Style {
    // Dorian i IV vamp: stabs around the beat, octave pops.
    chords: [0, 3, 0, 6],
    verse: [2, 3, 0, 4],
    hook: Hook([
        &[(0, 0, 1), (3, 2, 1), (6, 4, 2), (10, 3, 1), (11, 2, 1), (14, 0, 2)],
        &[(0, 3, 1), (3, 5, 1), (6, 7, 2), (10, 5, 1), (11, 3, 1), (14, 5, 2)],
        &[(0, 4, 1), (3, 2, 1), (6, 4, 2), (8, 6, 2), (10, 4, 1), (11, 2, 1), (14, 0, 2)],
        &[(0, 6, 1), (3, 3, 1), (6, 1, 2), (8, 3, 2), (10, 1, 1), (12, 6, 4)],
    ]),
    bass: &[(0, 0, 2), (3, 2, 1), (4, 7, 1), (7, 4, 1), (10, 0, 1), (11, 7, 1), (14, 2, 2)],
    // Cool and spare, with a flick of 16ths.
    tune: Hook([
        &[(0, 4, 2), (6, 4, 1), (7, 3, 1), (8, 2, 4)],
        &[(0, 3, 2), (6, 5, 1), (7, 4, 1), (8, 3, 4), (14, 2, 2)],
        &[(0, 0, 2), (4, 2, 2), (6, 4, 6)],
        &[(0, 4, 3), (3, 3, 3), (6, 1, 6)],
    ]),
    verse_bass: &[(0, 0, 2), (6, 0, 1), (7, 7, 1), (10, 0, 2), (14, 4, 2)],
    rest: &[(0, 0, 2), (3, 4, 2), (6, 7, 2), (8, 4, 2), (11, 2, 2), (14, 0, 2)],
    // Opens on stabs with a flick between them.
    intro: &[(0, 0, 1), (6, 4, 1), (7, 2, 1), (14, 4, 2)],
    pulse: &[0, 7, 10],
    build_bass: &[(0, 0, 2), (3, 7, 1), (6, 0, 1), (8, 0, 2), (11, 7, 1), (14, 0, 1)],
    climb: &[(0, 0, 1), (3, 1, 1), (6, 2, 1), (10, 1, 1), (13, 2, 1)],
    roll: &[2, 5, 8, 10, 11, 12, 14, 15],
};

// C#m A F#m G#m. Rise under the falling hook, then dive as it
// climbs. The late sixteenth (13) pulls towards the next root.
// Every eighth bar descend against the lead run and leave it space.
fn undertow_bass(bar: u32, step: u8) -> (i32, f32) {
    let line = match bar % 8 {
        0 | 4 => [0, 2, 7, 4],
        1 | 5 => [5, 2, 0, 2],
        2 | 6 => [3, 7, 5, 3],
        3 => [4, 1, 4, 1],
        _ => [4, 8, 6, 1],
    };
    let i = usize::from(step / 4);
    let vel = if bar % 8 == 7 && step >= 10 { 0.72 } else { [1.0, 0.81, 0.86, 0.98][i] };
    (line[i], vel)
}

// Pick out every third pluck in alternating octaves. Trade fifths
// for thirds one sixteenth earlier, then land on the root around
// the bass pickup. Duck the answer under the last lead run.
fn undertow_pluck(bar: u32, step: u64) -> f32 {
    match (bar % 2, step) {
        (_, 8..) if bar % 8 == 7 => 0.24,
        (0, 2 | 5 | 8 | 11 | 14) | (1, 1 | 4 | 7 | 12 | 15) => 0.56,
        _ => 0.28,
    }
}

const UNDERTOW: Style = Style {
    // i VI iv v, few notes over a broken beat.
    chords: [0, 5, 3, 4],
    verse: [5, 6, 0, 2],
    hook: Hook([
        &[(0, 4, 6), (6, 2, 2), (10, 0, 6)],
        &[(0, 2, 6), (6, 0, 2), (10, 5, 6)],
        &[(0, 3, 6), (6, 5, 2), (10, 7, 6)],
        &[(0, 6, 6), (6, 4, 2), (10, 1, 6)],
    ]),
    bass: &[(0, 0, 5), (6, 0, 4), (10, 4, 2), (13, 0, 3)],
    // Two long notes a bar over a drone.
    tune: Hook([
        &[(0, 5, 10), (10, 4, 6)],
        &[(0, 3, 10), (10, 4, 6)],
        &[(0, 4, 6), (6, 2, 4), (10, 0, 6)],
        &[(0, 2, 12), (12, 4, 4)],
    ]),
    verse_bass: &[(0, 0, 10), (10, 0, 6)],
    rest: &[(0, 0, 6), (6, 4, 4), (10, 7, 6)],
    // Opens on a pull to a long low note.
    intro: &[(0, 2, 6), (6, 0, 10)],
    pulse: &[0, 6],
    build_bass: &[(0, 0, 6), (6, 0, 4), (10, 0, 4), (14, 0, 2)],
    climb: &[(0, 0, 3), (3, 1, 3), (6, 2, 2), (8, 1, 3), (11, 2, 3)],
    roll: &[6, 8, 11, 12, 14, 15],
};

// Keep the outside of each three-note roll on the root. The middle
// notes trace a second tune, turning down against the lift's harmony.
// Finish on the two neighbours of the tonic, C then low A before the key change.
fn parallax_roll(bar: u32, step: u8, lift: bool) -> (i32, f32) {
    let row = (bar % 4) as usize;
    let root = if row == 3 {
        -1
    } else {
        PARALLAX_ENGINE.chords[row]
    };
    let beat = usize::from(step / 4);
    let line = if lift {
        [[7, 4, 2, 0], [4, 2, 0, 2], [7, 4, 7, 4], [7, 4, 2, 2]]
    } else {
        [[0, 2, 4, 7], [4, 2, 0, 4], [0, 4, 2, 7], [4, 7, 4, 2]]
    };
    match step % 4 {
        1 => (root, 0.78),
        2 => (root + line[row][beat], 1.0),
        _ => (root, 0.89),
    }
}

// Frame every other bass upbeat with two bright plucks. Swap sides
// with the straight hats each bar and duck under the snare turnaround.
fn parallax_pluck(bar: u32, step: u64) -> f32 {
    if bar % 8 == 7 && step >= 12 {
        0.2
    } else if step % 2 == 1 && step / 4 % 2 != u64::from(bar % 2) {
        if step % 4 == 1 {
            0.62
        } else {
            0.54
        }
    } else if step % 4 == 2 {
        0.22
    } else {
        0.33
    }
}

const PARALLAX_ENGINE: Style = Style {
    // Phrygian i II i vii over a rolling bass.
    chords: [0, 1, 0, 6],
    verse: [5, 6, 1, 0],
    hook: Hook([
        &[(0, 0, 1), (1, 0, 1), (2, 4, 2), (4, 0, 1), (5, 0, 1), (6, 3, 2), (8, 2, 2), (10, 4, 2), (12, 1, 2), (14, 2, 2)],
        &[(0, 1, 1), (1, 1, 1), (2, 5, 2), (4, 1, 1), (5, 1, 1), (6, 4, 2), (8, 3, 2), (10, 5, 2), (12, 2, 2), (14, 3, 2)],
        &[(0, 4, 1), (1, 4, 1), (2, 7, 2), (4, 4, 1), (5, 4, 1), (6, 5, 2), (8, 4, 2), (10, 2, 2), (12, 1, 2), (14, 2, 2)],
        &[(0, 6, 2), (2, 3, 2), (4, 1, 2), (6, 3, 2), (8, 6, 4), (12, 1, 4)],
    ]),
    bass: &[(1, 0, 1), (2, 0, 1), (3, 0, 1), (5, 0, 1), (6, 0, 1), (7, 0, 1), (9, 0, 1), (10, 0, 1), (11, 0, 1), (13, 0, 1), (14, 0, 1), (15, 7, 1)],
    // Slow and uneasy over straight eighths, ending on the flat second.
    tune: Hook([
        &[(0, 5, 8), (8, 2, 6), (14, 3, 2)],
        &[(0, 3, 8), (8, 6, 8)],
        &[(0, 5, 8), (8, 3, 4), (12, 1, 4)],
        &[(0, 0, 12), (12, 1, 4)],
    ]),
    verse_bass: &[(0, 0, 1), (2, 0, 1), (4, 0, 1), (6, 0, 1), (8, 0, 1), (10, 0, 1), (12, 0, 1), (14, 7, 1)],
    rest: &[(0, 0, 2), (2, 4, 2), (4, 7, 2), (6, 4, 2), (8, 9, 2), (10, 4, 2), (12, 7, 2), (14, 4, 2)],
    // Opens on an engine turning over, twice a bar.
    intro: &[(0, 0, 1), (1, 0, 1), (2, 4, 2), (8, 0, 1), (9, 0, 1), (10, 2, 2)],
    pulse: &[0, 8, 9],
    build_bass: &[(0, 0, 1), (2, 0, 1), (3, 0, 1), (4, 0, 1), (6, 0, 1), (7, 0, 1), (8, 0, 1), (10, 0, 1), (11, 0, 1), (12, 0, 1), (14, 0, 1), (15, 0, 1)],
    climb: &[(0, 0, 1), (2, 1, 1), (4, 2, 1), (6, 1, 1), (8, 0, 1), (10, 1, 1), (12, 2, 1), (14, 1, 1)],
    roll: &[0, 2, 4, 6, 8, 10, 12, 13, 14, 15],
};

// Walk to each new root by a scale step on the short side of the swing.
// Every eighth bar, come down against the lead's rising turnaround.
fn parade_walk(bar: u32, step: u8) -> (i32, f32) {
    let line = match bar % 8 {
        0 | 4 => [0, 2, 4, 7, 5],
        1 | 5 => [6, 3, 1, 3, 4],
        2 | 6 => [3, 5, 7, 3, 1],
        3 => [0, 2, 4, 2, 1],
        _ => [0, 4, 2, 0, -1],
    };
    let i = if step == 14 { 4 } else { usize::from(step / 4) };
    (line[i], [0.98, 0.82, 0.94, 0.83, 1.0][i])
}

// The lift's arp and hook use the same pulse. Answer sustained notes
// on swung eighths, expanding into a three-note climb in the fourth
// bar. Leave the last half of the turnaround to the lead and snare.
fn parade_pulse(bar: u32, step: u64) -> f32 {
    match (bar % 8, step) {
        (7, 8..) => 0.18,
        (3 | 7, 2) => 0.44,
        (3 | 7, 4) => 0.52,
        (_, 6) => 0.62,
        (2 | 6, 10) => 0.56,
        (_, 14) if bar % 4 != 2 => 0.48,
        _ => 0.26,
    }
}

const MOTH_PARADE: Style = Style {
    // Mixolydian I bVII IV I over a walking bass. Shuffled: even steps only.
    chords: [0, 6, 3, 0],
    verse: [3, 0, 6, 4],
    hook: Hook([
        &[(0, 4, 2), (2, 2, 2), (4, 4, 4), (8, 5, 2), (10, 4, 2), (12, 2, 4)],
        &[(0, 6, 2), (2, 3, 2), (4, 6, 4), (8, 5, 2), (10, 3, 2), (12, 1, 4)],
        &[(0, 5, 2), (2, 3, 2), (4, 5, 4), (8, 7, 4), (12, 5, 2), (14, 4, 2)],
        &[(0, 4, 6), (8, 2, 2), (10, 1, 2), (12, 0, 4)],
    ]),
    bass: &[(0, 0, 4), (4, 2, 4), (8, 4, 4), (12, 5, 2), (14, 4, 2)],
    // A stroll that stops to look around.
    tune: Hook([
        &[(0, 3, 2), (2, 4, 2), (4, 5, 4), (10, 5, 2), (12, 7, 4)],
        &[(0, 4, 4), (4, 2, 4), (10, 2, 2), (12, 4, 4)],
        &[(0, 3, 2), (2, 4, 2), (4, 6, 4), (10, 3, 2), (12, 1, 4)],
        &[(0, 1, 4), (4, 3, 4), (8, 4, 8)],
    ]),
    verse_bass: &[(0, 0, 4), (6, 0, 2), (8, 4, 4), (14, 4, 2)],
    rest: &[(0, 0, 4), (4, 4, 2), (6, 2, 2), (8, 7, 4), (12, 4, 2), (14, 2, 2)],
    // Opens on the parade heard from afar; the build is an oom-pah.
    intro: &[(0, 0, 4), (6, 4, 2), (8, 2, 4)],
    pulse: &[0, 4, 8, 12],
    build_bass: &[(0, 0, 4), (4, 4, 4), (8, 0, 4), (12, 4, 4)],
    climb: &[(0, 0, 2), (6, 1, 2), (8, 1, 2), (14, 2, 2)],
    roll: &[0, 6, 8, 10, 12, 14],
};

// Repeat the root like the opening call sign, then answer in the
// second 3+3+2. E minor, D, C, D. Descend under the eighth-bar run.
fn radio_bass(bar: u32, step: u8) -> (i32, f32) {
    let line = match bar % 8 {
        0 | 4 => [0, 0, 2, 7, 4, 7],
        1 | 5 => [6, 6, 3, 1, 3, 6],
        2 | 6 => [5, 5, 2, 0, 2, 5],
        3 => [6, 6, 3, 1, 3, 1],
        _ => [6, 6, 3, 6, 3, 1],
    };
    let i = usize::from(step / 8 * 3 + step % 8 / 3);
    let vel = if bar % 8 == 7 && step >= 8 { 0.74 } else { [1.0, 0.78, 0.94, 0.98, 0.8, 0.95][i] };
    (line[i], vel)
}

// In the last four bars echo both bass calls a sixteenth late.
// The arp alternates octaves on the third, then on the root.
// Leave the sustained D and the final hook ending room to ring.
fn radio_pulse(bar: u32, step: u64) -> f32 {
    match (bar % 4, step) {
        (1 | 3, 8..) => 0.25,
        (_, 1 | 4 | 9 | 12) => 0.52,
        (_, 7 | 15) => 0.6,
        _ => 0.28,
    }
}

const SALT_RADIO: Style = Style {
    // i VII VI VII, the tune on the drums' 3+3+2.
    chords: [0, 6, 5, 6],
    verse: [3, 0, 5, 4],
    hook: Hook([
        &[(0, 4, 3), (3, 4, 3), (6, 2, 2), (8, 0, 3), (11, 2, 3), (14, 4, 2)],
        &[(0, 3, 3), (3, 3, 3), (6, 1, 2), (8, -1, 6)],
        &[(0, 2, 3), (3, 5, 3), (6, 4, 2), (8, 2, 3), (11, 0, 3), (14, 2, 2)],
        &[(0, 3, 3), (3, 1, 3), (6, 3, 2), (8, 4, 3), (11, 6, 3)],
    ]),
    bass: &[(0, 0, 3), (3, 0, 3), (6, 4, 2), (8, 0, 3), (11, 0, 3), (14, 4, 2)],
    // Sighs down by steps; the break keeps the 3+3+2.
    tune: Hook([
        &[(0, 5, 4), (4, 4, 2), (6, 3, 6), (14, 2, 2)],
        &[(0, 4, 4), (4, 2, 2), (6, 0, 6), (14, 1, 2)],
        &[(0, 2, 4), (4, 3, 2), (6, 5, 6), (14, 4, 2)],
        &[(0, 4, 4), (4, 3, 2), (6, 1, 8)],
    ]),
    verse_bass: &[(0, 0, 6), (6, 0, 2), (8, 4, 6)],
    rest: &[(0, 0, 3), (3, 4, 3), (6, 7, 2), (8, 9, 3), (11, 7, 3), (14, 4, 2)],
    // Opens on a call sign, short short long.
    intro: &[(0, 4, 1), (3, 4, 1), (6, 4, 2), (11, 2, 3)],
    pulse: &[0, 8, 11],
    build_bass: &[(0, 0, 3), (3, 0, 3), (6, 0, 2), (8, 0, 3), (11, 0, 3), (14, 0, 2)],
    climb: &[(3, 0, 3), (6, 1, 2), (11, 1, 3), (14, 2, 2)],
    roll: &[0, 3, 6, 8, 11, 12, 14],
};
const SECOND_WIND: Style = Style {
    // IV I V vi, climbing.
    chords: [3, 0, 4, 5],
    verse: [5, 3, 0, 4],
    hook: Hook([
        &[(0, 5, 3), (3, 4, 1), (4, 3, 2), (6, 5, 2), (8, 7, 6), (14, 5, 2)],
        &[(0, 4, 3), (3, 2, 1), (4, 0, 2), (6, 2, 2), (8, 4, 8)],
        &[(0, 4, 3), (3, 6, 1), (4, 8, 4), (8, 6, 2), (10, 4, 2), (12, 6, 4)],
        &[(0, 7, 3), (3, 5, 1), (4, 7, 2), (6, 9, 4), (10, 8, 2), (12, 7, 4)],
    ]),
    bass: &[(0, 0, 3), (3, 0, 1), (6, 0, 2), (8, 4, 2), (10, 7, 2), (12, 4, 2), (14, 0, 2)],
    // Patient, a step higher each bar, saving its breath.
    tune: Hook([
        &[(0, 2, 8), (8, 0, 4), (12, 2, 4)],
        &[(0, 3, 8), (8, 5, 4), (12, 3, 4)],
        &[(0, 4, 8), (8, 2, 4), (12, 4, 4)],
        &[(0, 6, 6), (6, 5, 2), (8, 4, 8)],
    ]),
    verse_bass: &[(0, 0, 4), (8, 0, 4), (14, 4, 2)],
    rest: &[(0, 0, 2), (2, 4, 2), (4, 7, 2), (6, 9, 2), (8, 11, 4), (12, 9, 2), (14, 7, 2)],
    // Opens on a breath in; the build climbs its bass.
    intro: &[(0, 0, 6), (6, 2, 2), (8, 4, 8)],
    pulse: &[0, 4],
    build_bass: &[(0, 0, 4), (4, 0, 4), (8, 4, 4), (12, 7, 4)],
    climb: &[(0, 0, 2), (2, 1, 2), (4, 2, 2), (8, 0, 2), (10, 1, 2), (12, 2, 2)],
    roll: &[4, 6, 8, 10, 12, 13, 14, 15],
};
// i IV VII III, each a fourth above the last. Oom on each beat's first
// third, pah on its last; the fourth beat walks up (or down) by steps
// into the next chord. The eighth bar steps plainly home to start the
// next phrase, and the lift throws the second pah up an octave.
fn carousel_bass(bar: u32, step: u8, lift: bool) -> (i32, f32) {
    let (root, walk) = match bar % 4 {
        0 => (0, [0, 1, 2]),
        1 => (3, [3, 4, 5]),
        2 => (6, [5, 4, 3]),
        _ if bar % 8 == 7 => (2, [3, 2, 1]),
        _ => (2, [4, 3, 1]),
    };
    let pah = if lift { 7 } else { 4 };
    match step {
        0 => (root, 1.0),
        8 => (root, 0.9),
        4 => (root + 2, 0.75),
        6 => (root + pah, 0.7),
        12 => (walk[0], 0.85),
        13 => (walk[1], 0.72),
        14 => (walk[2], 0.8),
        _ => (root + 4, 0.7),
    }
}

const TIN_CAROUSEL: Style = Style {
    // Dorian i IV VII III over an oom-pah-pah, in thirds (`Feel::Triple`).
    chords: [0, 3, 6, 2],
    verse: [3, 0, 6, 4],
    hook: Hook([
        &[(0, 4, 2), (2, 5, 2), (4, 4, 2), (6, 2, 2), (8, 0, 1), (9, 2, 1), (10, 4, 2), (12, 7, 4)],
        &[(0, 7, 2), (2, 5, 2), (4, 3, 4), (8, 5, 1), (9, 4, 1), (10, 3, 2), (12, 5, 4)],
        &[(0, 6, 2), (2, 8, 2), (4, 6, 2), (6, 3, 2), (8, 1, 1), (9, 3, 1), (10, 6, 2), (12, 8, 4)],
        &[(0, 6, 4), (4, 4, 2), (6, 2, 2), (8, 4, 6), (14, 3, 2)],
    ]),
    bass: &[(0, 0, 2), (2, 4, 2), (4, 0, 2), (6, 7, 2), (8, 0, 2), (10, 4, 2), (12, 0, 1), (13, 4, 1), (14, 7, 2)],
    // The music box winds down, then up.
    tune: Hook([
        &[(0, 3, 4), (4, 5, 2), (6, 4, 2), (8, 3, 8)],
        &[(0, 2, 4), (4, 4, 2), (6, 3, 2), (8, 2, 8)],
        &[(0, 1, 4), (4, 3, 2), (6, 2, 2), (8, 1, 4), (12, 3, 4)],
        &[(0, 4, 6), (6, 5, 2), (8, 6, 8)],
    ]),
    verse_bass: &[(0, 0, 2), (4, 4, 2), (8, 0, 2), (12, 4, 2)],
    rest: &[(0, 0, 1), (1, 2, 1), (2, 4, 2), (4, 7, 1), (5, 4, 1), (6, 2, 2), (8, 0, 1), (9, 2, 1), (10, 4, 2), (12, 7, 1), (13, 9, 1), (14, 7, 2)],
    // Opens on the key being wound.
    intro: &[(0, 0, 1), (1, 2, 1), (2, 4, 2), (8, 0, 1), (9, 2, 1), (10, 4, 2)],
    pulse: &[0, 8],
    build_bass: &[(0, 0, 2), (4, 0, 1), (5, 4, 1), (6, 4, 2), (8, 0, 2), (12, 0, 1), (13, 4, 1), (14, 4, 2)],
    climb: &[(0, 0, 1), (1, 1, 1), (2, 2, 2), (8, 0, 1), (9, 1, 1), (10, 2, 2)],
    roll: &[0, 4, 6, 8, 9, 10, 12, 13, 14],
};
// VI VII i i under the break. The long note sits on the kick, the
// ghost before the second kick, a reply on it, and the last sixteenth
// steps towards the next root: down from VII into i, up from i into
// VI. The eighth bar climbs from the octave under the lead run. On
// the last drop the ghost jumps an octave, a reese yelp.
fn courier_bass(bar: u32, step: u8, lift: bool) -> (i32, f32) {
    let line = match bar % 8 {
        0 | 4 => [5, 5, 9, 7],
        1 | 5 => [6, 6, 3, 1],
        2 => [0, 0, 4, 2],
        3 => [0, 0, 2, 4],
        6 => [0, 0, 4, 6],
        _ => [7, 0, 2, 4],
    };
    let i = match step {
        0..=5 => 0,
        6..=9 => 1,
        10..=13 => 2,
        _ => 3,
    };
    let yelp = if lift && i == 1 { 7 } else { 0 };
    let vel = if bar % 8 == 7 && step >= 8 { 0.74 } else { [1.0, 0.72, 0.95, 0.82][i] };
    (line[i] + yelp, vel)
}

const NIGHT_COURIER: Style = Style {
    // VI VII i i: long bell notes over a fast break.
    chords: [5, 6, 0, 0],
    verse: [3, 3, 5, 6],
    hook: Hook([
        &[(0, 2, 6), (6, 0, 2), (8, 2, 4), (12, 4, 4)],
        &[(0, 3, 6), (6, 1, 2), (8, 3, 4), (12, 6, 4)],
        &[(0, 7, 6), (6, 4, 2), (8, 2, 4), (12, 4, 2), (14, 6, 2)],
        &[(0, 4, 10), (10, 2, 2), (12, 0, 4)],
    ]),
    bass: &[(0, 0, 6), (6, 0, 2), (10, 0, 4), (14, 4, 2)],
    // A signal tapped out on the beat.
    tune: Hook([
        &[(0, 3, 2), (4, 3, 2), (8, 5, 4), (12, 3, 4)],
        &[(0, 5, 2), (4, 5, 2), (8, 7, 8)],
        &[(0, 5, 2), (4, 5, 2), (8, 7, 4), (12, 5, 4)],
        &[(0, 6, 2), (4, 4, 2), (8, 3, 8)],
    ]),
    verse_bass: &[(0, 0, 8), (10, 0, 2), (12, 4, 4)],
    rest: &[(0, 7, 4), (4, 4, 4), (8, 2, 4), (12, 4, 4)],
    // Opens on empty streets and a quick reply; the roll is a broken beat.
    intro: &[(0, 0, 8), (10, 4, 2), (12, 2, 4)],
    pulse: &[0, 10],
    build_bass: &[(0, 0, 4), (6, 0, 2), (8, 0, 4), (14, 0, 2)],
    climb: &[(0, 0, 2), (4, 1, 2), (6, 2, 2), (10, 1, 2), (12, 2, 2)],
    roll: &[4, 7, 9, 10, 12, 14, 15],
};

#[derive(Clone, Copy, Debug)]
pub struct SongSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub bpm_milli: u32,
    pub seed: u64,
    /// MIDI root of the bass register (e.g. 33 = A1).
    pub root: u8,
    pub scale: Scale,
    pub sections: &'static [(Section, u32)],
    /// (bar, bpm*1000) tempo changes after bar 0. The echo time is fixed for
    /// a song, so pick tempi that keep it on the grid (see Second Wind).
    pub tempo_changes: &'static [(u32, u32)],
    pub feel: Feel,
    pub lead: Instr,
    /// Backbeat voice: `Snare` or `Clap`.
    pub snare: Instr,
    /// Bass voice: `Bass` or `Reese`.
    pub bass: Instr,
    /// 16th-note arpeggio layer in drops.
    pub arps: bool,
    pub groove: Groove,
    /// 16th-note hats in drops.
    pub hats16: bool,
    /// Stars required to unlock (GAME_DESIGN §7).
    pub unlock_stars: u32,
    /// Tutorial song (shorter, gentler).
    pub tutorial: bool,
    /// Semitones the key climbs at the last drop, kept to the end. Charts are
    /// made from the unshifted notes, so this never changes them.
    pub key_lift: u8,
    pub style: Style,
}

use Section::*;
const TUTORIAL: &[(Section, u32)] = &[(Intro, 4), (Build, 4), (Drop, 8), (Break, 4), (Drop, 8), (Outro, 4)];
// The first build of every song leads into its first drop.
const T60: &[(Section, u32)] = &[(Intro, 4), (Verse, 8), (Build, 4), (Drop, 16), (Break, 8), (Build, 4), (Drop, 12), (Outro, 4)];
const T72: &[(Section, u32)] = &[(Intro, 8), (Verse, 8), (Build, 8), (Drop, 16), (Break, 8), (Build, 4), (Drop, 16), (Outro, 4)];
const T84: &[(Section, u32)] = &[(Intro, 8), (Verse, 16), (Build, 8), (Drop, 16), (Break, 8), (Build, 4), (Drop, 16), (Outro, 8)];
const PARADE: &[(Section, u32)] = &[(Intro, 4), (Verse, 8), (Build, 4), (Drop, 16), (Break, 8), (Verse, 8), (Build, 4), (Drop, 16), (Outro, 4)];
const RADIO: &[(Section, u32)] = &[(Intro, 8), (Drop, 8), (Verse, 8), (Build, 4), (Drop, 16), (Break, 8), (Build, 4), (Drop, 12), (Outro, 4)];
/// Second Wind changes tempo where its last drop starts.
const WIND: &[(Section, u32)] = &[(Intro, 4), (Verse, 8), (Build, 4), (Drop, 12), (Break, 8), (Build, 4), (Drop, 24), (Outro, 8)];
const WIND_SHIFT: u32 = 40;
const COURIER: &[(Section, u32)] =
    &[(Intro, 8), (Build, 8), (Drop, 16), (Verse, 16), (Build, 4), (Drop, 16), (Break, 8), (Build, 4), (Drop, 16), (Outro, 8)];
const CAROUSEL: &[(Section, u32)] = &[(Intro, 8), (Verse, 8), (Build, 4), (Drop, 16), (Break, 8), (Build, 4), (Drop, 16), (Outro, 4)];

const fn spec(
    id: &'static str,
    title: &'static str,
    bpm: u32,
    n: u64,
    root: u8,
    scale: Scale,
    sections: &'static [(Section, u32)],
    voices: (Instr, Instr, Instr, bool),
    groove: Groove,
    hats16: bool,
    unlock_stars: u32,
    style: Style,
) -> SongSpec {
    let (lead, snare, bass, arps) = voices;
    SongSpec {
        id,
        title,
        bpm_milli: bpm * 1000,
        seed: 0x5EED_0000 + n,
        root,
        scale,
        sections,
        tempo_changes: &[],
        feel: Feel::Straight,
        lead,
        snare,
        bass,
        arps,
        groove,
        hats16,
        unlock_stars,
        tutorial: n == 0,
        key_lift: 0,
        style,
    }
}

/// Integrated loudness every song's music is trimmed to (BS.1770, LUFS) at
/// full music volume. Leaves feedback sounds room above the drops (the sim
/// `mix` report measures both; at the default 80% music volume the music
/// plays about 2 dB lower).
pub const MUSIC_LUFS: f64 = -15.0;

/// Per-song music trim in dB that brings each song to [`MUSIC_LUFS`],
/// measured offline by the sim (`crates/sim/src/mix.rs`), which fails CI if
/// a song drifts more than 0.5 LU from the target. Re-measure after changing
/// a generator or voice: the sim prints the trim each song needs.
const MUSIC_TRIM_DB: [(&str, f32); 13] = [
    ("first-light", -1.5),
    ("glasswork", -1.5),
    ("ember-relay", -1.8),
    ("static-bloom", -1.6),
    ("lantern-drift", -0.6),
    ("copper-circuit", -1.6),
    ("undertow", -1.4),
    ("parallax-engine", -1.9),
    ("moth-parade", -2.1),
    ("salt-radio", -1.8),
    ("second-wind", -1.8),
    ("night-courier", -2.5),
    ("tin-carousel", -3.2),
];

/// Songs whose last drop has too few notes for Normal to peak there.
const BUSY_LAST: [&str; 2] = ["glasswork", "lantern-drift"];
/// Songs whose last drop is too still with the next figures in their order,
/// and how many further on it starts.
const LAST_FIGURE: [(&str, usize); 4] = [("glasswork", 1), ("parallax-engine", 1), ("salt-radio", 4), ("night-courier", 3)];
/// [`SongSpec::early_share`] of each song from Easy to Expert: the most that
/// leaves the last drop 5% harder than the others by the chart rating.
/// Measure again after changing a song or the charter:
/// `cargo run --release -p pulsefire-audio --example early`.
const EARLY_SHARE: [(&str, [usize; 4]); 11] = [
    ("glasswork", [100, 100, 100, 100]),
    ("ember-relay", [85, 100, 100, 100]),
    ("static-bloom", [85, 100, 55, 95]),
    ("copper-circuit", [95, 90, 95, 95]),
    ("undertow", [85, 75, 100, 75]),
    ("parallax-engine", [100, 90, 95, 90]),
    ("moth-parade", [85, 75, 80, 100]),
    ("salt-radio", [95, 100, 100, 100]),
    ("second-wind", [100, 100, 100, 100]),
    ("night-courier", [85, 90, 95, 80]),
    ("tin-carousel", [85, 75, 85, 100]),
];

/// Level of every drop before the last, which plays in full (-0.9 dB).
const HELD_BACK: f32 = 0.9;
/// Level of a verse's kick and bass against the rest of the verse (-3 dB).
const VERSE_LOW: f32 = 0.7;
/// Level of a build's kicks in its last bar: they give way to the roll, so
/// the drop's first one lands on silence below.
const BUILD_KICK: f32 = 0.5;
/// Level of each song's verses, so that its first drop lands 2.5 LU above
/// them. The sim's `balance` report prints where it does and fails under 2.
const VERSE_LEVEL: [(&str, f32); 12] = [
    ("glasswork", 0.575),
    ("ember-relay", 0.700),
    ("static-bloom", 0.733),
    ("lantern-drift", 0.700),
    ("copper-circuit", 0.759),
    ("undertow", 0.676),
    ("parallax-engine", 0.708),
    ("moth-parade", 0.750),
    ("salt-radio", 0.716),
    ("second-wind", 0.733),
    ("night-courier", 0.700),
    ("tin-carousel", 0.776),
];

impl SongSpec {
    /// The same song with its key climbing `semis` at the last drop.
    const fn climbing(self, semis: u8) -> SongSpec {
        SongSpec { key_lift: semis, ..self }
    }

    fn verse_level(&self) -> f32 {
        VERSE_LEVEL.iter().find(|(id, _)| *id == self.id).map_or(0.8, |(_, v)| *v)
    }

    /// Figures passed over before the last drop.
    fn last_figure(&self) -> usize {
        LAST_FIGURE.iter().find(|(id, _)| *id == self.id).map_or(0, |(_, n)| *n)
    }

    /// Percent of the last drop's notes and reach that the earlier drops may
    /// use on `d`, so that the last one is the hardest.
    pub fn early_share(&self, d: pulsefire_core::chart::Difficulty) -> usize {
        let row = EARLY_SHARE.iter().find(|(id, _)| *id == self.id);
        row.map_or(100, |(_, s)| s[d as usize])
    }

    /// The bars the song's boss is out: the last eight of the last drop.
    /// Empty without a drop.
    pub fn boss_bars(&self) -> std::ops::Range<u64> {
        let Some(last) = self.sections.iter().rposition(|s| s.0 == Drop) else { return 0..0 };
        let end: u32 = self.sections[..=last].iter().map(|s| s.1).sum();
        u64::from(end - self.sections[last].1.min(8))..u64::from(end)
    }

    /// Music trim in dB (0 for a song without a measured trim).
    pub fn music_trim_db(&self) -> f32 {
        MUSIC_TRIM_DB.iter().find(|(id, _)| *id == self.id).map_or(0.0, |t| t.1)
    }

    /// Root of the lead's register (MIDI): at most C5, so hooks of about an
    /// octave and a half stay clear of the shrill top.
    pub fn lead_root(&self) -> u8 {
        if self.root + 36 <= 72 { self.root + 36 } else { self.root + 24 }
    }

    pub fn bars(&self) -> u32 {
        self.sections.iter().map(|s| s.1).sum()
    }

    /// The song's tempo map at full speed, through its ending bar.
    pub fn tempo_map(&self) -> TempoMap {
        let mut changes = vec![TempoChange { tick: 0, bpm_milli: self.bpm_milli }];
        if self.feel.swung() {
            // 2:1 eighths: three quarters of the tempo, then one and a half.
            let eighths = u64::from(self.bars() + 1) * 8;
            changes = (0..eighths)
                .map(|i| TempoChange { tick: i * BEAT / 2, bpm_milli: if i % 2 == 0 { self.bpm_milli * 3 / 4 } else { self.bpm_milli * 3 / 2 } })
                .chain([TempoChange { tick: eighths * BEAT / 2, bpm_milli: self.bpm_milli }])
                .collect();
        }
        changes.extend(self.tempo_changes.iter().map(|&(bar, bpm)| TempoChange { tick: u64::from(bar) * BAR, bpm_milli: bpm }));
        TempoMap::new(&changes).expect("catalogue tempo map is valid")
    }

    /// Fastest tempo the song reaches, BPM * 1000.
    pub fn top_bpm_milli(&self) -> u32 {
        self.tempo_changes.iter().map(|c| c.1).fold(self.bpm_milli, u32::max)
    }

    /// Linear music gain for [`Self::music_trim_db`].
    pub fn music_trim(&self) -> f32 {
        10f32.powf(self.music_trim_db() / 20.0)
    }
}

/// The built-in setlist (GAME_DESIGN §6), tutorial first, then unlock order.
pub const CATALOGUE: [SongSpec; 13] = [
    // (lead, backbeat, bass, arps)
    spec("first-light", "First Light", 90, 0, 36, Scale::Major, TUTORIAL, (Instr::Pluck, Instr::Clap, Instr::Bass, false), Groove::Straight, false, 0, FIRST_LIGHT),
    spec("glasswork", "Glasswork", 100, 1, 38, Scale::Minor, T60, (Instr::Bell, Instr::Snare, Instr::Bass, true), Groove::Straight, false, 0, GLASSWORK),
    spec("ember-relay", "Ember Relay", 112, 2, 33, Scale::Minor, T72, (Instr::Pulse, Instr::Snare, Instr::Bass, false), Groove::Straight, false, 0, EMBER_RELAY),
    spec("static-bloom", "Static Bloom", 120, 3, 41, Scale::Major, T72, (Instr::Pulse, Instr::Clap, Instr::Bass, true), Groove::Straight, true, 0, STATIC_BLOOM).climbing(2),
    spec("lantern-drift", "Lantern Drift", 96, 4, 39, Scale::Major, T60, (Instr::Bell, Instr::Clap, Instr::Reese, false), Groove::HalfTime, false, 3, LANTERN_DRIFT).climbing(2),
    spec("copper-circuit", "Copper Circuit", 132, 5, 31, Scale::Dorian, T84, (Instr::Bell, Instr::Clap, Instr::Bass, false), Groove::Funk, true, 6, COPPER_CIRCUIT),
    spec("undertow", "Undertow", 145, 6, 37, Scale::Minor, T84, (Instr::Lead, Instr::Snare, Instr::Reese, false), Groove::Broken, false, 9, UNDERTOW),
    spec("parallax-engine", "Parallax Engine", 160, 7, 35, Scale::Phrygian, T84, (Instr::Lead, Instr::Snare, Instr::Bass, true), Groove::Straight, true, 12, PARALLAX_ENGINE).climbing(1),
    SongSpec { feel: Feel::Shuffle, key_lift: 1, ..spec("moth-parade", "Moth Parade", 118, 8, 34, Scale::Mixolydian, PARADE, (Instr::Pulse, Instr::Clap, Instr::Bass, false), Groove::Straight, false, 14, MOTH_PARADE) },
    spec("salt-radio", "Salt Radio", 104, 9, 40, Scale::Minor, RADIO, (Instr::Pluck, Instr::Snare, Instr::Bass, false), Groove::Dembow, false, 16, SALT_RADIO),
    // 105 to 140 is 3:4, so the echo (a dotted eighth of the first tempo)
    // is exactly a beat of the second: it carries the old pulse into the new.
    SongSpec { tempo_changes: &[(WIND_SHIFT, 140_000)], key_lift: 2, ..spec("second-wind", "Second Wind", 105, 10, 38, Scale::Major, WIND, (Instr::Lead, Instr::Clap, Instr::Bass, true), Groove::Straight, true, 18, SECOND_WIND) },
    spec("night-courier", "Night Courier", 174, 11, 30, Scale::Minor, COURIER, (Instr::Bell, Instr::Snare, Instr::Reese, false), Groove::Breakbeat, false, 20, NIGHT_COURIER),
    SongSpec { feel: Feel::Triple, key_lift: 1, ..spec("tin-carousel", "Tin Carousel", 124, 12, 32, Scale::Dorian, CAROUSEL, (Instr::Bell, Instr::Snare, Instr::Bass, true), Groove::Carousel, true, 22, TIN_CAROUSEL) },
];

/// Metronome clicks for calibration (`pulsefire_core::calibration`): one
/// every `period` frames from `first`, accenting every `accent_every`th.
pub fn click_track(first: i64, period: i64, count: usize, accent_every: usize) -> Vec<FrameEvent> {
    (0..count)
        .map(|i| FrameEvent {
            frame: first + i as i64 * period,
            patch: Patch::Sfx(crate::synth::Sfx::Metronome),
            freq: 0.0,
            vel: 0.9,
            gate: 0.0,
            pan: 0.0,
            var: if accent_every > 0 && i % accent_every == 0 { 1.0 } else { 0.0 },
            layer: 0,
        })
        .collect()
}

pub fn find(id: &str) -> Option<SongSpec> {
    CATALOGUE.iter().copied().find(|s| s.id == id)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeqEvent {
    pub tick: u64,
    pub instr: Instr,
    pub note: u8,
    pub vel: f32,
    pub len: u64,
    pub section: Section,
    /// Charting salience 0..=3 (GAME_DESIGN §5): 3 bar/half-bar downbeat
    /// kicks and chord changes, 2 backbeats and accented lead, 1 other kicks,
    /// off-beat bass and lead, 0 hats and ghosts.
    pub salience: u8,
    /// Octaves it sounds away from `note`, which is where charts place it.
    pub octave: i8,
}

impl SeqEvent {
    /// The note the mixer plays, before any change of key.
    pub(crate) fn sounding(&self) -> u8 {
        (i32::from(self.note) + 12 * i32::from(self.octave)).clamp(0, 127) as u8
    }
}

#[derive(Clone, Debug)]
pub struct Song {
    pub spec: SongSpec,
    pub tempo: TempoMap,
    /// Sorted by tick.
    pub events: Vec<SeqEvent>,
    pub bars: u32,
    /// Section of each bar.
    pub bar_sections: Vec<Section>,
    /// Root, third and fifth of each bar's chord (MIDI, bass register).
    pub bar_chords: Vec<[u8; 3]>,
}

/// The note each moment of a song answers a hit with (GAME_DESIGN §1 "every
/// hit adds a note", §8): the melody note on that tick if there is one, else
/// a tone of the bar's chord. Built with the song, off the frame thread.
#[derive(Clone, Debug, Default)]
pub struct HitNotes {
    /// (song frame, MIDI note), one per melodic tick, by frame.
    melody: Vec<(i64, u8)>,
    /// (song frame, MIDI note) per eighth: root, fifth, third, fifth.
    chords: Vec<(i64, u8)>,
    /// Frames a lookup may be off by (5 ms).
    slack: i64,
    /// Where the key climbs, and by how many semitones.
    climb: Option<(i64, u8)>,
}

impl HitNotes {
    /// Hits ring in this register (MIDI), above the bass and the pads.
    pub const RANGE: std::ops::RangeInclusive<u8> = 70..=86;

    fn fold(mut n: u8) -> u8 {
        while n < *Self::RANGE.start() {
            n += 12;
        }
        while n > *Self::RANGE.end() {
            n -= 12;
        }
        n
    }

    /// `key` (`SfxCmd::milestone_key`) as it stands at song `frame`, so chimes
    /// follow the last drop's key change.
    pub fn key_at(&self, key: u32, frame: i64) -> u32 {
        let up = self.climb.filter(|c| frame >= c.0).map_or(0, |c| u32::from(c.1));
        (key & !15) | ((key & 15) + up) % 12
    }

    /// MIDI note for a target due at song `frame`; None before the song.
    pub fn at(&self, frame: i64) -> Option<u8> {
        let i = self.melody.partition_point(|m| m.0 < frame - self.slack);
        if let Some(m) = self.melody.get(i).filter(|m| m.0 <= frame + self.slack) {
            return Some(m.1);
        }
        let j = self.chords.partition_point(|c| c.0 <= frame + self.slack);
        self.chords.get(j.checked_sub(1)?).map(|c| c.1)
    }
}

fn last_drop_tick(sections: &[Section]) -> Option<u64> {
    let last = sections.iter().rposition(|&s| s == Drop)?;
    let before = sections[..last].iter().rposition(|&s| s != Drop);
    Some(before.map_or(0, |b| b as u64 + 1) * BAR)
}

/// Velocity of the roll under a build, at its middle and at the drop.
const ROLL_VEL: (f32, f32) = (0.12, 0.6);

/// Where the moment before the last drop starts.
fn moment_tick(sections: &[Section]) -> Option<u64> {
    last_drop_tick(sections)?.checked_sub(moments::SPAN)
}

/// Kick steps (16ths) per groove.
fn kick_steps(g: Groove, variant: u32) -> &'static [u64] {
    match (g, variant % 2) {
        (Groove::Straight, _) => &[0, 4, 8, 12],
        (Groove::HalfTime, _) => &[0, 6, 10],
        (Groove::Broken, 0) => &[0, 6, 10, 14],
        (Groove::Broken, _) => &[0, 3, 8, 11],
        (Groove::Funk, 0) => &[0, 6, 8, 14],
        (Groove::Funk, _) => &[0, 3, 8, 10],
        (Groove::Dembow, _) => &[0, 4, 8, 12],
        (Groove::Breakbeat, 0) => &[0, 10],
        (Groove::Breakbeat, _) => &[0, 2, 10],
        (Groove::Carousel, 0) => &[0, 4, 8, 12],
        (Groove::Carousel, _) => &[0, 6, 8, 14],
    }
}

fn snare_steps(g: Groove) -> &'static [u64] {
    match g {
        Groove::HalfTime => &[8],
        Groove::Dembow => &[3, 6, 11, 14],
        _ => &[4, 12],
    }
}

impl Song {
    pub fn generate(spec: SongSpec) -> Song {
        let tempo = spec.tempo_map();

        let bar_sections: Vec<Section> = spec.sections.iter().flat_map(|&(s, n)| std::iter::repeat(s).take(n as usize)).collect();
        let bars = bar_sections.len() as u32;

        let style = spec.style;
        let open_hat_beat = spec.seed % 4;
        let lead = spec.lead;
        let lead_root = spec.lead_root();
        let snare = spec.snare;
        let bass = spec.bass;
        let total_drops = spec.sections.iter().filter(|s| s.0 == Drop).count() as u32;
        let triple = spec.feel == Feel::Triple;
        // 16th steps of a bar for the fast layers (a shuffle's are eighths).
        let fast_steps: Vec<u64> = (0..BAR / S16).filter(|&st| spec.feel.has_step(st)).collect();
        let eighths: Vec<u64> = (0..BAR / S16).filter(|st| st % 2 == 0).collect();
        // Arps never share the lead's voice unless both are pulses.
        let arp_voice = if matches!(lead, Instr::Pulse | Instr::Pluck) && !spec.tutorial { Instr::Pulse } else { Instr::Pluck };

        let (hook_lo, hook_hi) = style.hook.span();

        // The band steps back for the moment before the last drop.
        let moment = moments::of(spec.id).zip(moment_tick(&bar_sections));
        // Octaves the tune's bar is moved by.
        let octave = std::cell::Cell::new(0);
        let mut ev = Vec::new();
        let mut push = |tick: u64, instr: Instr, note: u8, vel: f32, len: u64, section: Section, salience: u8| {
            if let Some((m, t0)) = moment.filter(|(_, t0)| (*t0..t0 + moments::SPAN).contains(&tick)) {
                // Hats would count the silence out.
                if instr != Instr::Riser && (m.silent(tick - t0) || instr == Instr::Hat) {
                    return;
                }
            }
            ev.push(SeqEvent { tick, instr, note, vel, len, section, salience, octave: octave.get() });
        };
        let mut section_start = 0u32;
        let mut drops = 0u32;
        let mut bar_chords = Vec::with_capacity(bars as usize + 1);
        for b in 0..bars {
            let sec = bar_sections[b as usize];
            if b > 0 && bar_sections[b as usize - 1] != sec {
                section_start = b;
            }
            let bar_in_sec = b - section_start;
            if sec == Drop && bar_in_sec == 0 {
                drops += 1;
            }
            let sec_len = bar_sections[b as usize..].iter().take_while(|&&s| s == sec).count() as u32 + bar_in_sec;
            let last_bar_of_sec = bar_in_sec + 1 == sec_len;
            let phrase_start = bar_in_sec % 4 == 0;
            // The last bar of every eight in a verse or drop ends in a fill.
            let fill = matches!(sec, Drop | Verse) && bar_in_sec % 8 == 7;
            // The last drop is the lift: harmony, fuller hats and arps.
            let lift = sec == Drop && drops > 1 && drops == total_drops;
            let t0 = u64::from(b) * BAR;
            // Phrases count from their section, so every section opens on its
            // progression's first chord.
            let prog = if sec == Verse { style.verse } else { style.chords };
            let degree = prog[(bar_in_sec % 4) as usize];
            let next_degree = prog[((bar_in_sec + 1) % 4) as usize];
            let chord = [degree, degree + 2, degree + 4];
            bar_chords.push(chord.map(|d| spec.scale.note(spec.root, d)));
            let fade = if sec == Outro { 1.0 - bar_in_sec as f32 / sec_len.max(1) as f32 * 0.7 } else { 1.0 };
            let pad_sal = if matches!(sec, Intro | Break | Outro) { 3 } else { 0 };

            // Pad: the bar's chord in its closest inversion, so the voices
            // move by steps instead of jumping with the root.
            for (i, &d) in chord.iter().enumerate() {
                push(t0, Instr::Pad, spec.scale.note(spec.root + 24, d.rem_euclid(7)), 0.8 * fade, BAR, sec, if i == 0 { pad_sal } else { 0 });
            }
            let drums = !matches!(sec, Intro | Break);
            if sec == Intro {
                push(t0, Instr::Kick, 0, 0.8, S16, sec, if phrase_start { 3 } else { 1 });
                if bar_in_sec >= 2 {
                    for i in 0..4 {
                        push(t0 + i * BEAT + BEAT / 2, Instr::Hat, 0, 0.5, S16, sec, 0);
                    }
                }
                let second_half = 2 * bar_in_sec >= sec_len;
                if second_half {
                    for &st in style.pulse.iter().filter(|&&st| st != 0) {
                        push(t0 + st * S16, Instr::Kick, 0, 0.6, S16, sec, u8::from(st % 2 == 0));
                    }
                }
                // The song's own opening figure. It steps back when the hint
                // of the hook comes in.
                let level = if second_half && sec_len >= 8 { 0.4 } else { 0.6 };
                for &(st, up, len) in style.intro {
                    let mut d = degree + up;
                    while d > hook_hi {
                        d -= 7;
                    }
                    while d < hook_lo {
                        d += 7;
                    }
                    // Its 16ths are for Expert: Hard opens easier than it goes on.
                    let sal = if st % 8 == 0 { 2 } else { u8::from(st % 2 == 0) };
                    push(t0 + u64::from(st) * S16, lead, spec.scale.note(lead_root, d), level, u64::from(len) * S16, sec, sal);
                }
                // The second half of a long intro hints at the hook.
                if sec_len >= 8 && bar_in_sec >= 4 {
                    style.hook.emit(t0, bar_in_sec % 4, |tick, d, len, vel| {
                        if (tick - t0) % BEAT == 0 {
                            push(tick, Instr::Pluck, spec.scale.note(lead_root, d), vel * 0.6, len, sec, 2)
                        }
                    });
                }
            }
            if drums {
                // A build starts on the half bars. Its last beat belongs to
                // the roll alone, with the lights down.
                let early = sec == Build && 2 * bar_in_sec < sec_len;
                let hush = sec == Build && last_bar_of_sec;
                let give = if early || sec != Build || spec.tutorial {
                    1.0
                } else {
                    let half = sec_len / 2;
                    1.0 - (1.0 - BUILD_KICK) * (bar_in_sec + 1 - half) as f32 / (sec_len - half) as f32
                };
                for &st in kick_steps(spec.groove, b / 2) {
                    if (early && st % 8 != 0) || (hush && st >= 12) {
                        continue;
                    }
                    // A fill's last beat belongs to the snare.
                    if fill && st >= 12 {
                        continue;
                    }
                    let sal = if st == 0 || st == 8 { 3 } else { 1 };
                    push(t0 + st * S16, Instr::Kick, 0, if st == 0 { 1.0 } else { 0.9 } * fade * give, S16, sec, sal);
                }
                if sec != Outro {
                    let sixteenths = sec == Drop && (spec.hats16 || (lift && bar_in_sec >= 8));
                    // 12/8 is told by its thirds: the hats always play them.
                    for &st in if sixteenths || triple { &fast_steps } else { &eighths } {
                        let accent = st % 4 == 2;
                        // The hats carry a shuffle: both eighths speak up.
                        let vel = match (accent, spec.feel) {
                            _ if matches!(sec, Verse | Drop) && !spec.tutorial => hats::velocity(&spec, bar_in_sec, st, fill),
                            (true, Feel::Straight) => 0.7,
                            (false, Feel::Straight) => 0.35,
                            (true, _) => 1.0,
                            (false, _) if st % 4 == 1 => 0.4,
                            (false, _) => 0.7,
                        };
                        push(t0 + st * S16, Instr::Hat, 0, vel, S16, sec, 0);
                    }
                }
                if matches!(sec, Drop | Verse) {
                    for &st in snare_steps(spec.groove) {
                        push(t0 + st * S16, snare, 0, 0.95, S16, sec, 2);
                    }
                    if spec.groove == Groove::Breakbeat {
                        // One ghost fewer every other bar, so the loop breathes
                        // (and 16th charts do not open every bar on one hand).
                        let ghosts: &[u64] = if b % 2 == 0 { &[7, 9] } else { &[7] };
                        for &st in ghosts {
                            push(t0 + st * S16, snare, 0, 0.3, S16, sec, 0);
                        }
                    }
                    if fill {
                        for i in (1..4u64).filter(|i| spec.feel.has_step(*i) && !snare_steps(spec.groove).contains(&(12 + i))) {
                            push(t0 + 3 * BEAT + i * S16, Instr::Snare, 0, 0.45 + 0.12 * i as f32, S16, sec, if i == 2 { 1 } else { 0 });
                        }
                    }
                    if sec == Drop {
                        for beat in 0..4 {
                            if beat == open_hat_beat || lift {
                                // On the lift, let the longer wash follow the closed accents.
                                let vel = if lift && !spec.tutorial {
                                    let accent = |bar| hats::velocity(&spec, bar, beat * 4 + 2, false);
                                    let vel = 0.5 + 0.2 * (accent(bar_in_sec) - accent(bar_in_sec ^ 1));
                                    if fill && beat == 3 { vel * 0.5 } else { vel }
                                } else {
                                    0.5
                                };
                                push(t0 + beat * BEAT + BEAT / 2, Instr::OpenHat, 0, vel, S16, sec, 0);
                            }
                        }
                    }
                }
                // Phrase marks: a crash on every drop, verse and eighth drop bar.
                if matches!(sec, Drop | Verse) && bar_in_sec % 8 == 0 && (sec == Drop || bar_in_sec == 0) {
                    push(t0, Instr::Crash, 0, if sec == Drop && bar_in_sec == 0 { 1.0 } else { 0.6 }, BAR, sec, 0);
                }
                if sec == Build && bar_in_sec + 2 == sec_len.max(2) {
                    push(t0, Instr::Riser, 0, 0.9, 2 * BAR, sec, 0);
                }
                if sec == Drop && bar_in_sec == 0 {
                    push(t0, Instr::SubDrop, 0, 1.0, BAR, sec, 0);
                }
                // A long drop lands a second time half way.
                if sec == Drop && bar_in_sec > 0 && bar_in_sec % 8 == 0 && !spec.tutorial {
                    push(t0, Instr::SubDrop, 0, 0.7, BAR, sec, 0);
                }
                if sec == Build {
                    if bar_in_sec >= sec_len / 2 && !last_bar_of_sec {
                        push(t0 + 3 * BEAT, Instr::Snare, 0, 0.8, S16, sec, 2);
                    }
                    if last_bar_of_sec {
                        // The song's own snare roll, louder towards the drop.
                        for &st in style.roll {
                            let sal = if st % 4 == 0 { 2 } else { u8::from(st % 2 == 0) };
                            push(t0 + st * S16, Instr::Snare, 0, 0.4 + 0.035 * st as f32, S16, sec, sal);
                        }
                    }
                    // Plucks climb through the chord and swell.
                    let rise = (4 * bar_in_sec / sec_len) as i32;
                    for &(st, tone, len) in style.climb {
                        let k = i32::from(tone) + rise;
                        let d = degree.rem_euclid(7) + 2 * (k % 3) + 7 * (k / 3);
                        push(t0 + u64::from(st) * S16, Instr::Pluck, spec.scale.note(lead_root, d), 0.35 + 0.1 * rise as f32, u64::from(len) * S16, sec, 0);
                    }
                }
                // Bass: the song's own line for each kind of section.
                if sec != Outro {
                    let line = match sec {
                        Drop => style.bass,
                        Verse => style.verse_bass,
                        _ => style.build_bass,
                    };
                    for &(st, up, len) in line.iter().filter(|n| !hush || n.0 < 12) {
                        // Release sustained notes on the last beat too.
                        let len = if hush { len.min(12 - st) } else { len };
                        let (d, vel) = if sec == Drop && spec.id == "glasswork" {
                            glasswork_bass(bar_in_sec, st, lift)
                        } else if sec == Drop && spec.id == "ember-relay" {
                            let (interval, vel) = ember_gallop(bar_in_sec, st, lift);
                            (degree + interval, vel)
                        } else if sec == Drop && spec.id == "static-bloom" {
                            let (interval, vel) = bloom_bass(bar_in_sec, st, up, lift);
                            (degree + interval, vel)
                        } else if sec == Drop && spec.id == "parallax-engine" {
                            parallax_roll(bar_in_sec, st, lift)
                        } else if sec == Drop && spec.id == "moth-parade" {
                            parade_walk(bar_in_sec, st)
                        } else if sec == Drop && spec.id == "undertow" {
                            undertow_bass(bar_in_sec, st)
                        } else if sec == Drop && spec.id == "salt-radio" {
                            radio_bass(bar_in_sec, st)
                        } else if sec == Drop && spec.id == "tin-carousel" {
                            carousel_bass(bar_in_sec, st, lift)
                        } else if sec == Drop && spec.id == "night-courier" {
                            courier_bass(bar_in_sec, st, lift)
                        } else if sec == Drop && spec.id == "second-wind" {
                            wind::bass(bar_in_sec, st, lift)
                        } else if sec == Drop && spec.id == "copper-circuit" {
                            let (interval, vel) = copper_bass(bar_in_sec, st, up);
                            (degree + interval, vel)
                        } else if bar_in_sec % 4 == 3 && st >= 14 {
                            // Lean into the next chord at the phrase end.
                            (next_degree + 1, 0.9)
                        } else {
                            (degree + up, 0.9)
                        };
                        let sal = if st % 4 == 2 { 1 } else { 0 };
                        push(t0 + u64::from(st) * S16, bass, spec.scale.note(spec.root, d), vel, u64::from(len) * S16, sec, sal);
                    }
                }
                if sec == Drop {
                    // Every other phrase answers the hook with a run up the chord.
                    let answer = (bar_in_sec / 4) % 2 == 1;
                    let turn = hook::turn(&spec, sec, bar_in_sec, (drops - 1, total_drops));
                    octave.set(turn.octave);
                    let voice = std::cell::Cell::new(turn.level());
                    let mut lead_note = |tick: u64, d: i32, len: u64, vel: f32| {
                        let sal = if vel > 0.9 || tick % (BEAT / 2) == 0 { 2 } else { 1 };
                        push(tick, lead, spec.scale.note(lead_root, d), vel * voice.get(), len, sec, sal);
                        if lift {
                            // A third below, behind the tune.
                            push(tick, lead, spec.scale.note(lead_root, d - 2), vel * 0.5 * voice.get(), len, sec, 0);
                        }
                    };
                    let run_from = if answer && bar_in_sec % 4 == 3 { t0 + BAR / 2 } else { u64::MAX };
                    style.hook.emit(t0, bar_in_sec % 4, |tick, d, len, vel| {
                        if tick < run_from {
                            lead_note(tick, d, len.min(run_from - tick), vel);
                        }
                    });
                    octave.set(0);
                    voice.set(1.0);
                    if run_from != u64::MAX {
                        let base = degree.rem_euclid(7);
                        if triple {
                            for (st, up) in [(0, 0), (1, 2), (2, 4), (4, 2), (5, 4), (6, 7)] {
                                lead_note(run_from + st * S16, base + up, S16, if st % 4 == 0 { 0.95 } else { 0.8 });
                            }
                        } else {
                            for (i, up) in [0, 2, 4, 7].into_iter().enumerate() {
                                lead_note(run_from + i as u64 * BEAT / 2, base + up, BEAT / 2, if i % 2 == 0 { 0.95 } else { 0.8 });
                            }
                        }
                    }
                    if (spec.arps && bar_in_sec >= 4) || (lift && bar_in_sec >= 8) {
                        // In 12/8 the chord's three notes fall one to a third.
                        let round = if triple { 3 } else { 4 };
                        for (i, &st) in fast_steps.iter().enumerate() {
                            let d = chord[i % 3] + 7 * ((i / 3) % 2) as i32;
                            let sal = if if triple { st % 4 != 1 } else { i % 2 == 0 } { 1 } else { 0 };
                            let vel = if spec.id == "glasswork" {
                                glasswork_pluck(bar_in_sec, st)
                            } else if spec.id == "static-bloom" {
                                bloom_pulse(bar_in_sec, st)
                            } else if spec.id == "parallax-engine" {
                                parallax_pluck(bar_in_sec, st)
                            } else if spec.id == "moth-parade" {
                                parade_pulse(bar_in_sec, st)
                            } else if spec.id == "undertow" {
                                undertow_pluck(bar_in_sec, st)
                            } else if spec.id == "salt-radio" {
                                radio_pulse(bar_in_sec, st)
                            } else if spec.id == "copper-circuit" {
                                copper_pluck(bar_in_sec, st)
                            } else if spec.id == "night-courier" {
                                courier::pulse(bar_in_sec, st)
                            } else if spec.id == "tin-carousel" {
                                carousel::whirl(bar_in_sec, st)
                            } else if spec.id == "second-wind" {
                                wind::gust(bar_in_sec, st)
                            } else if i % round == 0 {
                                0.5
                            } else {
                                0.35
                            };
                            push(t0 + st * S16, arp_voice, spec.scale.note(lead_root, d), vel, S16, sec, sal);
                        }
                    }
                    if spec.id == "ember-relay" && bar_in_sec >= 4 && !(lift && bar_in_sec >= 8) {
                        // A pluck above the hook, until the last drop's arp takes over.
                        for (st, d, len, vel) in ember::relay(bar_in_sec, fill || last_bar_of_sec) {
                            push(t0 + u64::from(st) * S16, Instr::Pluck, spec.scale.note(lead_root, d + 7), vel, u64::from(len) * S16, sec, 0);
                        }
                    }
                    if spec.id == "night-courier" && bar_in_sec >= 4 && !(lift && bar_in_sec >= 8) {
                        // A call sign tapped above the hook, until the last drop's arp.
                        for (st, d, len, vel) in courier::signal(bar_in_sec, fill || last_bar_of_sec) {
                            push(t0 + u64::from(st) * S16, Instr::Pluck, spec.scale.note(lead_root, d), vel, u64::from(len) * S16, sec, 0);
                        }
                    }
                    if spec.id == "salt-radio" && bar_in_sec >= 4 && !(lift && bar_in_sec >= 8) {
                        // A bell beacon on the lone kicks, until the last drop's arp.
                        for (st, d, len, vel) in radio::beacon(bar_in_sec, fill || last_bar_of_sec, turn) {
                            push(t0 + u64::from(st) * S16, Instr::Bell, spec.scale.note(lead_root, d), vel, u64::from(len) * S16, sec, 0);
                        }
                    }
                    if spec.id == "moth-parade" && !(lift && bar_in_sec >= 8) {
                        // The band's reply in the phrases whose tune takes no turn.
                        for (st, d, len, vel) in parade::reply(bar_in_sec, turn) {
                            push(t0 + u64::from(st) * S16, Instr::Pluck, spec.scale.note(lead_root, d), vel, u64::from(len) * S16, sec, 0);
                        }
                    }
                    if spec.id == "lantern-drift" && bar_in_sec >= 4 && !(lift && bar_in_sec >= 8) {
                        // Until the last drop's arp takes over.
                        for &(st, k, len, vel) in lantern::descant(bar_in_sec) {
                            let d = chord[k].rem_euclid(7) + 7;
                            push(t0 + u64::from(st) * S16, Instr::Pluck, spec.scale.note(lead_root, d), vel, u64::from(len) * S16, sec, 0);
                        }
                    }
                }
                if sec == Verse {
                    // The verse's tune, softer than a hook. On the beat it
                    // meets the drums, so Normal charts follow it without
                    // getting busier; its off-beats are for Hard.
                    let voice = hook::turn(&spec, sec, bar_in_sec, (drops, total_drops)).level();
                    style.tune.emit(t0, bar_in_sec % 4, |tick, d, len, vel| {
                        let vel = vel * voice;
                        let sal = if tick % BEAT == 0 { 2 } else { 1 };
                        push(tick, lead, spec.scale.note(lead_root, d), vel * 0.75, len, sec, sal);
                        if bar_in_sec >= 8 {
                            // The second half of a long verse adds a third below.
                            push(tick, lead, spec.scale.note(lead_root, d - 2), vel * 0.35, len, sec, 0);
                        }
                    });
                    // Tresillo plucks: sparse bars, then full ones.
                    let hits: &[u64] = if bar_in_sec % 2 == 1 { &[0, 3, 6] } else { &[3, 6] };
                    for &i in hits {
                        let d = chord[(i as usize / 3) % 3].rem_euclid(7) + 7;
                        push(t0 + i * S16 * 2, Instr::Pluck, spec.scale.note(lead_root, d), 0.45, BEAT / 2, sec, 0);
                    }
                }
            }
            if sec == Break {
                // Half-time snare and the song's own figure over the chord.
                push(t0 + 2 * BEAT, snare, 0, 0.6, S16, sec, 2);
                for &(st, up, len) in style.rest {
                    // Breaks rest the hands: half bars for Normal, beats and
                    // syncopated notes for Hard, all of it for Expert.
                    // Easy has no hand colours and few columns to lean over; on Expert
            // the figures are too quick for it to show.
            let leans = len >= 3 || (st % 2 == 1 && !triple);
                    let sal = if st % 8 == 0 { 2 } else { u8::from(st % 4 == 0 || leans) };
                    push(t0 + u64::from(st) * S16, Instr::Pluck, spec.scale.note(lead_root, degree + up), 0.8, u64::from(len) * S16, sec, sal);
                }
                // The hook comes back in outline over the second phrase.
                if bar_in_sec >= sec_len / 2 {
                    style.hook.emit(t0, bar_in_sec % 4, |tick, d, len, vel| {
                        if (tick - t0) % BEAT == 0 {
                            push(tick, lead, spec.scale.note(lead_root, d), vel * 0.8, len, sec, 2)
                        }
                    });
                }
            }
        }
        if let Some((m, t0)) = moment {
            m.solo(|off, row, len| {
                // Higher targets ring higher: up the bar's chord by thirds.
                let bar = (t0 + off) / BAR;
                let k = ((row - 1.0) * 2.0) as i32;
                let first = (0..bar as usize).rev().take_while(|&b| bar_sections[b] == Build).count();
                let degree = style.chords[first % 4].rem_euclid(7);
                let d = degree + [0, 2, 4][(k % 3) as usize] + 7 * (k / 3);
                push(t0 + off, lead, spec.scale.note(lead_root, d), 0.8, len, Build, 0);
            });
        }
        // Final hit on the downbeat after the last bar, with the home chord.
        let end = u64::from(bars) * BAR;
        bar_chords.push([0, 2, 4].map(|d| spec.scale.note(spec.root, d)));
        push(end, Instr::Kick, 0, 1.0, S16, Outro, 3);
        push(end, Instr::Crash, 0, 0.8, BAR, Outro, 0);
        for d in [0, 2, 4] {
            push(end, Instr::Pluck, spec.scale.note(lead_root, d), 0.8, BAR / 2, Outro, 0);
        }
        ev.sort_by_key(|e| e.tick);
        Song { spec, tempo, events: ev, bars, bar_sections, bar_chords }
    }

    /// Tick of the last drop's first bar, where the key may climb.
    pub fn last_drop_tick(&self) -> Option<u64> {
        last_drop_tick(&self.bar_sections)
    }

    /// The song's signature moment: the two bars before its last drop.
    pub(crate) fn moment(&self) -> Option<(moments::Moment, u64)> {
        moments::of(self.spec.id).zip(moment_tick(&self.bar_sections))
    }

    /// Semitones every pitch sounding from `tick` is raised by.
    pub fn key_lift_at(&self, tick: u64) -> u8 {
        if self.last_drop_tick().is_some_and(|t| tick >= t) { self.spec.key_lift } else { 0 }
    }

    pub fn end_tick(&self) -> u64 {
        u64::from(self.bars) * BAR + BAR
    }

    pub fn duration_secs(&self) -> f64 {
        self.tempo.tick_to_seconds(self.end_tick())
    }

    /// Delay time for the mixer's echo send: a dotted eighth at the
    /// opening tempo, or two thirds of a beat in a shuffle or 12/8, so the
    /// echo falls on the song's own off-beats.
    pub fn delay_secs(&self) -> f32 {
        let beats = if self.spec.feel.swung() { 2.0 / 3.0 } else { 0.75 };
        (beats * 60_000.0 / self.spec.bpm_milli as f64) as f32
    }

    /// Pitches for the hit sounds at `rate` (allocates).
    pub fn hit_notes(&self, rate: u32) -> HitNotes {
        let climb_tick = self.last_drop_tick().filter(|_| self.spec.key_lift > 0);
        let lift = |tick: u64| if climb_tick.is_some_and(|t| tick >= t) { self.spec.key_lift } else { 0 };
        let mut melody: Vec<(i64, u8)> = Vec::new();
        let mut best = (u64::MAX, 0u8, 0u8, 0.0f32);
        for e in &self.events {
            // The lead over arps and plucks, then the loudest.
            // The tune may be played softly: it is told from an arp on its voice
            // by salience, or by coming first.
            let (rank, vel) = match e.instr {
                i if i == self.spec.lead => (2, 0.0),
                Instr::Lead | Instr::Bell | Instr::Pulse | Instr::Pluck => (1, e.vel),
                _ => continue,
            };
            let place = (rank, if rank == 2 { e.salience } else { 0 }, vel);
            let hit = (self.tempo.tick_to_frame(e.tick, rate), HitNotes::fold(e.note + lift(e.tick)));
            if e.tick != best.0 {
                best = (e.tick, place.0, place.1, place.2);
                melody.push(hit);
            } else if place > (best.1, best.2, best.3) {
                best = (e.tick, place.0, place.1, place.2);
                *melody.last_mut().expect("a note on this tick") = hit;
            }
        }
        let chords = self
            .bar_chords
            .iter()
            .enumerate()
            .flat_map(|(b, c)| [c[0], c[2], c[1], c[2], c[0], c[2], c[1], c[2]].into_iter().enumerate().map(move |(i, n)| (b as u64 * BAR + i as u64 * BEAT / 2, n)))
            .map(|(t, n)| (self.tempo.tick_to_frame(t, rate), HitNotes::fold(n + lift(t))))
            .collect();
        let climb = climb_tick.map(|t| (self.tempo.tick_to_frame(t, rate), self.spec.key_lift));
        HitNotes { melody, chords, slack: i64::from(rate) / 200, climb }
    }

    /// Compile to mixer events at `rate`. Allocates: call off the audio thread.
    pub fn compile(&self, rate: u32) -> Vec<FrameEvent> {
        let mut rng = Rng::new(self.spec.seed ^ 0xA5A5);
        let climb = self.last_drop_tick().unwrap_or(u64::MAX);
        let kit = crate::kit::number(self.spec.id) as f32;
        let builds = self.builds();
        // How far each build has come, 0..1, at the start of a pad's bar.
        let risen = |tick: u64| {
            let (from, to) = builds.iter().find(|(from, to)| (*from..*to).contains(&tick))?;
            Some((tick - from) as f32 / (to - from).saturating_sub(BAR).max(1) as f32)
        };
        let mut stage = stage::Stage::default();
        let extras = self.extras();
        // In the order they are played, for the voices that change sides.
        let mut played: Vec<&SeqEvent> = self.events.iter().chain(&extras).collect();
        played.sort_by_key(|e| e.tick);
        let mut out: Vec<FrameEvent> = played
            .into_iter()
            .map(|e| {
                let chord = self.bar_chords.get((e.tick / BAR) as usize);
                let pan = stage.pan(e.instr, chord.and_then(|c| c.iter().position(|n| n % 12 == e.note % 12)));
                let start = self.tempo.tick_to_seconds(e.tick);
                let gate = (self.tempo.tick_to_seconds(e.tick + e.len) - start) as f32;
                FrameEvent {
                    frame: self.tempo.tick_to_frame(e.tick, rate),
                    patch: Patch::Instr(e.instr),
                    freq: if crate::kit::is_drum(e.instr) {
                        kit
                    } else {
                        midi_to_hz(f32::from(e.sounding() + if e.tick >= climb && e.note != 0 { self.spec.key_lift } else { 0 }))
                    },
                    vel: match e.section {
                        Drop if e.tick < climb && !self.spec.tutorial => e.vel * HELD_BACK,
                        // Low voices step further back: the drop brings the floor.
                        Verse if matches!(e.instr, Instr::Kick | Instr::Bass | Instr::Reese) && !self.spec.tutorial => e.vel * self.spec.verse_level() * VERSE_LOW,
                        Verse => e.vel * self.spec.verse_level(),
                        _ => e.vel,
                    },
                    gate,
                    pan,
                    var: {
                        let r = rng.f32();
                        match risen(e.tick) {
                            Some(k) if e.instr == Instr::Pad && !self.spec.tutorial => synth::opening(r, k),
                            _ => r,
                        }
                    },
                    layer: 0,
                }
            })
            .collect();
        out.extend(self.build_rolls().into_iter().map(|(tick, vel)| FrameEvent {
            frame: self.tempo.tick_to_frame(tick, rate),
            patch: Patch::Instr(Instr::Snare),
            freq: kit,
            vel,
            gate: 0.05,
            pan: 0.0,
            var: 0.5,
            layer: 0,
        }));
        out.sort_by_key(|e| e.frame);
        out
    }

    /// Ticks each build starts and ends on.
    fn builds(&self) -> Vec<(u64, u64)> {
        let mut at = 0;
        let runs = self.bar_sections.chunk_by(|a, b| a == b).map(|run| {
            let from = at;
            at += run.len() as u64 * BAR;
            (run[0], from, at)
        });
        runs.filter(|r| r.0 == Build).map(|r| (r.1, r.2)).collect()
    }

    /// The snare under the second half of every build: eighths, sixteenths,
    /// then thirty-seconds on the last beat, growing all the way. (tick,
    /// velocity). Only the mixer hears of it: charts come from `events`.
    fn build_rolls(&self) -> Vec<(u64, f32)> {
        if self.spec.tutorial {
            return Vec::new();
        }
        let taken: std::collections::BTreeSet<u64> =
            self.events.iter().filter(|e| e.section == Build && matches!(e.instr, Instr::Snare | Instr::Clap)).map(|e| e.tick).collect();
        let moment = moments::of(self.spec.id).zip(moment_tick(&self.bar_sections));
        let silent = |t: u64| moment.is_some_and(|(m, t0)| (t0..t0 + moments::SPAN).contains(&t) && m.silent(t - t0));
        let mut out = Vec::new();
        for (from, to) in self.builds() {
            let mid = from + (to - from) / 2;
            for tick in (mid..to).step_by(S16 as usize / 2) {
                let (st, half) = (tick % BAR / S16, tick % S16 != 0);
                let k = (tick - mid) as f32 / (to - mid) as f32;
                let plays = if half {
                    self.spec.feel == Feel::Straight && tick + BEAT >= to
                } else {
                    self.spec.feel.has_step(st) && (k >= 0.25 || st % 2 == 0)
                };
                if plays && !taken.contains(&tick) && !silent(tick) {
                    out.push((tick, ROLL_VEL.0 + (ROLL_VEL.1 - ROLL_VEL.0) * k * k));
                }
            }
        }
        out
    }

    /// The hook and a quieter arpeggio can share a voice and tick.
    /// Placement and flow measurement must follow the same pitch.
    pub(crate) fn lead_notes(&self) -> std::collections::BTreeMap<u64, &SeqEvent> {
        let mut tune_at: std::collections::BTreeMap<u64, &SeqEvent> = std::collections::BTreeMap::new();
        for e in self.events.iter().filter(|e| e.instr == self.spec.lead && e.salience >= 1) {
            let best = tune_at.entry(e.tick).or_insert(e);
            if e.salience > best.salience {
                *best = e;
            }
        }
        tune_at
    }

    /// The four-bar phrase a tick is in, and whether it mirrors the one before.
    pub(crate) fn phrase_at(&self, tick: u64) -> (u32, bool) {
        let p = self.places()[((tick / BAR) as usize).min(self.bars as usize)];
        (p.phrase, p.answer)
    }

    /// The auto-charter (GAME_DESIGN §5): a deterministic function of the
    /// song seed and difficulty that thins the one event schedule.
    pub fn chart(&self, diff: Difficulty) -> Chart {
        self.chart_with(diff, self.spec.early_share(diff))
    }

    /// [`Song::chart`] with `early` percent of the cap and of the hands'
    /// reach in the drops before the last.
    pub fn chart_with(&self, diff: Difficulty, early: usize) -> Chart {
        let mut rules = Rules::for_difficulty(diff);
        ramp::of(self.spec.id, diff).ease(&mut rules);
        let finale = self.finale_bars();
        let first = |tick: u64, sec: Section| sec == Drop && !finale.is_empty() && !finale.contains(&((tick / BAR) as usize));
        let places: Vec<Place> = self.places();
        let cap = |e: &SeqEvent| {
            let most = rules.cap_at(e.section, places[(e.tick / BAR) as usize].through);
            if first(e.tick, e.section) { (most * early + 50) / 100 } else { most }
        };
        let seed = self.spec.seed ^ ((diff as u64 + 1) << 40);

        // 1-2. Events at or above the threshold, one per tick (highest
        // salience, then instrument priority).
        let mut by_tick: Vec<&SeqEvent> = Vec::new();
        let thin = diff != Difficulty::Easy && self.drop_is_thin();
        // In drops Easy also takes the tune's beats, and every other bar the
        // drums', or they feel like verses.
        let extra = |e: &SeqEvent| e.instr == self.spec.lead || (e.tick / BAR) % 2 == 1;
        let easy_drop = |e: &SeqEvent| diff == Difficulty::Easy && e.section == Section::Drop && e.salience >= 1 && e.tick % BEAT == 0 && extra(e);
        // Where drops have no more to shoot at than verses, their quieter
        // events count as well.
        let thin_drop = |e: &SeqEvent| thin && e.section == Section::Drop && e.salience + 1 == rules.salience;
        // Where Normal finds too little in the last drop, it takes the quieter
        // notes on the eighths as well.
        let last_drop = |e: &SeqEvent| diff == Difficulty::Normal && BUSY_LAST.contains(&self.spec.id) && e.salience >= 1 && e.tick % HALF_BEAT == 0 && finale.contains(&((e.tick / BAR) as usize));
        let heard = |e: &SeqEvent| e.salience >= rules.salience || easy_drop(e) || thin_drop(e) || last_drop(e);
        for e in self.events.iter().filter(|e| heard(e) && e.tick < self.end_tick() && chartable(e.instr)) {
            match by_tick.last_mut() {
                Some(last) if last.tick == e.tick => {
                    if (e.salience, instr_priority(e.instr)) > (last.salience, instr_priority(last.instr)) {
                        *last = e;
                    }
                }
                _ => by_tick.push(e),
            }
        }

        // Where the tune plays too, the target is the tune's.
        let tune_at = self.lead_notes();
        let by_tick: Vec<SeqEvent> =
            by_tick.into_iter().map(|e| tune_at.get(&e.tick).map_or(*e, |t| SeqEvent { salience: e.salience, ..**t })).collect();

        // The place of each event in its phrase: the same bar of the same
        // kind of section has the same key, so a repeated hook is thinned,
        // coloured, placed and shaped the same way every time.
        let key = |tick: u64| places[(tick / BAR) as usize].key + tick % BAR;

        // 3. Spacing and density caps. A whole set of like-placed events is
        // kept or dropped together: higher salience first, then the stronger
        // beat, then the earlier one.
        let mut groups: std::collections::BTreeMap<u64, Vec<usize>> = std::collections::BTreeMap::new();
        for (i, e) in by_tick.iter().enumerate() {
            groups.entry(key(e.tick)).or_default().push(i);
        }
        let mut order: Vec<(u64, Vec<usize>)> = groups.into_iter().collect();
        order.sort_by_key(|(k, g)| {
            let off = k % BAR;
            let beat = [BAR, 2 * BEAT, BEAT, BEAT / 2].iter().position(|d| off % d == 0).unwrap_or(4);
            (std::cmp::Reverse(g.iter().map(|&i| by_tick[i].salience).max()), beat, off, *k)
        });
        let secs: Vec<f64> = by_tick.iter().map(|e| self.tempo.tick_to_seconds(e.tick)).collect();
        let mut accepted: std::collections::BTreeMap<u64, usize> = std::collections::BTreeMap::new();
        for (_, group) in order {
            let mut added: Vec<usize> = Vec::new();
            for &i in &group {
                let t = by_tick[i].tick;
                // Beats are short in fast songs: hands need the time as well.
                let near = |j: usize| (secs[j] - secs[i]).abs() < rules.any_secs - 1e-9;
                let (before, after) = (accepted.range(..t).next_back(), accepted.range(t..).next());
                let clear = |n: Option<(&u64, &usize)>| n.map_or(true, |(&u, &j)| u.abs_diff(t) >= rules.any_gap && !near(j));
                if clear(before) && clear(after) {
                    accepted.insert(t, i);
                    added.push(i);
                }
            }
            // Over the cap in some 2 s window: the set goes, unless only the
            // odd one out (a section's edge) is over.
            let over: Vec<usize> = added.iter().copied().filter(|&i| densest_2s(&accepted, &secs, i) > cap(&by_tick[i])).collect();
            let drop = if 4 * over.len() > added.len() { &added } else { &over };
            for &i in drop {
                accepted.remove(&by_tick[i].tick);
            }
        }

        self.breathe(diff, &mut accepted);

        let mut doubles = self.doubles(diff, &rules, &places, &accepted.keys().copied().collect::<Vec<_>>());
        // A drop opens with both arms wide, where its first shot has room.
        let openings = self.openings(diff, &accepted);
        doubles.extend(&openings);

        // 4. Hands and lanes, a four-bar phrase at a time. Hands take
        // turns, snares go to their own hand when there is time, and answers
        // mirror calls. Where they go is the phrase's figure (`figures`).
        // With time between shots, one hand has the tune and the other the drums.
        let tune = melody::sings;
        let ranges = melody::Ranges::of(self, |bar| places[bar.min(places.len() - 1)].kind());
        let dance = figures::dance(self.spec.id);
        let mut notes: Vec<Note> = Vec::new();
        let mut srcs: Vec<Src> = Vec::new();
        // Each hand's last cell, and the last shot's time and hand (0, 1).
        let mut last_cell: [Option<(f32, f32)>; 2] = [None; 2];
        let mut last: Option<(f64, usize)> = None;
        let mut phrase = u32::MAX;
        let mut mirror = false;
        for (&tick, &i) in &accepted {
            let ev = by_tick[i];
            let place = places[(tick / BAR) as usize];
            let k = key(tick);
            let drum = match ev.instr {
                Instr::Snare | Instr::Clap => 1,
                _ => 0,
            };
            let quick = last.map_or(false, |(t, _)| secs[i] - t < RUN_SECS);
            let hand = if place.phrase != phrase {
                phrase = place.phrase;
                mirror = place.answer;
                // Never open a phrase on the hand that just fired.
                if quick && last.map_or(false, |(_, h)| h == drum ^ usize::from(mirror)) {
                    mirror = !mirror;
                }
                drum ^ usize::from(mirror)
            } else {
                match (ev.instr, last) {
                    (Instr::Snare | Instr::Clap, _) if !quick => drum ^ usize::from(mirror),
                    (i, _) if !quick && tune(i) => usize::from(mirror),
                    (_, Some((_, h))) => 1 - h,
                    _ => usize::from(mirror),
                }
            };
            // The phrase's figure sets the column, and how far a drum's row is
            // from its own height; the tune's rows follow its pitch.
            let fig_off = u64::from(place.bar % 2) * BAR + tick % BAR;
            let (across, up, crossed) = figures::place(place.fig, diff, fig_off, hand, mirror);
            let leans = if tune(ev.instr) && matches!(diff, Difficulty::Normal | Difficulty::Hard) { melody::lean(ranges.at(place.kind(), ev.instr == self.spec.lead, ev.note), mirror) } else { 0.0 };
            let (across, up) = (across * dance.width + leans, up + if diff == Difficulty::Easy { 0.0 } else { dance.lift });
            let row = match ev.instr {
                Instr::Kick => 1.5 + up,
                Instr::Snare | Instr::Clap => 2.25 + up,
                Instr::Bass | Instr::Reese => 1.75 + up,
                i if tune(i) => {
                    let pitch = ranges.at(place.kind(), i == self.spec.lead, ev.note);
                    // Low songs keep it low, and the last drop moves it. All
                    // of the tune's range stays on the grid.
                    let low = dance.lift < 0.0;
                    1.5 + (pitch * 5.0).round() * 0.5 - if place.finale != low { 0.5 } else { 0.0 }
                }
                Instr::Pad => 2.25 + up,
                _ => 3.0 + up,
            };
            let row = (row * 2.0).round() / 2.0;
            let (low, high) = if diff == Difficulty::Easy { (1.5, 3.0) } else { (1.0, 4.0) };
            let row = row.clamp(low, high);
            let (mut col, mut row) = (3.0 + across.round().clamp(-3.0, 3.0), row);
            // Preserve small lead steps lost to half-row rounding. Stay
            // within a half row of the pitch map, even on long runs.
            if tune_at.contains_key(&tick) {
                if let Some(prev) = notes.last().filter(|n| tick - n.tick <= BEAT) {
                    if let Some(prior) = tune_at.get(&prev.tick) {
                        let dir = (i16::from(ev.note) - i16::from(prior.note)).signum() as f32;
                        if (row - prev.row) * dir <= 0.0 {
                            row = (row + 0.5 * dir).clamp(low, high);
                        }
                    }
                }
            }
            // Max angular jump between consecutive same-hand notes.
            if let Some((pc, pr)) = last_cell[hand] {
                let dist = cell_sweep_deg((pc, pr), (col, row));
                let max_jump = rules.jump(ev.section) * if first(tick, ev.section) { early as f32 / 100.0 } else { 1.0 };
                if dist > max_jump {
                    let k = max_jump / dist;
                    col = pc + ((col - pc) * k).trunc();
                    row = pr + ((row - pr) * k * 2.0).trunc() / 2.0;
                }
            }
            last_cell[hand] = Some((col, row));
            // Both hands take a double, so it is nobody's turn.
            last = Some((secs[i], if doubles.contains(&tick) { 1 - hand } else { hand }));
            // Past the middle, a target says whose it is. Below Hard nobody
            // reaches that far.
            if diff < Difficulty::Hard {
                col = if hand == 0 { col.min(3.0) } else { col.max(3.0) };
                last_cell[hand] = Some((col, row));
            }
            let far = if hand == 0 { col > 3.0 } else { col < 3.0 };
            let kind = match crossed || far || unit(hash3(seed, k, 1)) < rules.coloured {
                false => NoteKind::Any,
                true if hand == 0 => NoteKind::Left,
                true => NoteKind::Right,
            };
            notes.push(Note::tap(0, tick, kind, col as u8, row));
            srcs.push(Src { ev, key: k, hand });
        }

        // 5. Shapes: sustains -> holds, even runs -> bursts, salient
        // downbeats with both hands free -> twins.
        // Keep the sorted shot ticks before bursts fold their pips into
        // the head. A pip is still an occupied tick for mine clearance.
        let shots: Vec<_> = notes.iter().map(|n| n.tick).collect();
        let mut notes = self.shape_pass(diff, seed, &rules, notes, srcs, &doubles, &openings);
        let moment: Vec<Note> = self.moment().map_or(Vec::new(), |(m, t0)| {
            let mut new = m.notes(t0, diff);
            ramp::of(self.spec.id, diff).plain(&mut new);
            if !new.is_empty() {
                moments::place(&mut notes, &new, t0);
            }
            new
        });
        self.break_up(diff, &mut notes);
        self.fill_in(diff, &mut notes);
        // A burst right after a shot of its hand goes to the rested one, before
        // hands are checked for reach and mines are laid.
        {
            let (own, mut rest): (Vec<Note>, Vec<Note>) = notes.iter().partition(|n| moment.iter().any(|m| m.tick == n.tick));
            hand_off::hand_off(&mut rest, &self.tempo, rules.max_jump);
            rest.extend(own);
            rest.sort_by_key(|n| (n.tick, kind_order(n.kind)));
            notes = rest;
        }
        // Bursts are aimed at what follows them (7, below), and what follows
        // them has to be within reach of where they end.
        let solo = |n: &Note| moment.iter().any(|m| m.tick == n.tick);
        for _ in 0..8 {
            let (own, mut aimed): (Vec<Note>, Vec<Note>) = notes.iter().partition(|n| solo(n));
            bursts::steer(&mut aimed);
            aimed.extend(own);
            aimed.sort_by_key(|n| (n.tick, kind_order(n.kind)));
            let mut near = aimed.clone();
            self.no_snaps(diff, &rules, &mut near);
            if near == aimed {
                break;
            }
            // Back to the plain way inward, to be aimed afresh.
            for n in near.iter_mut().filter(|n| !solo(n)) {
                match &mut n.shape {
                    Shape::Burst { dir, .. } => *dir = (if n.col <= 3 { 0.5 } else { -0.5 }, 0.0),
                    Shape::Split { dir, .. } => *dir = notes.iter().find_map(|o| if let (true, Shape::Split { dir, .. }) = (o.tick == n.tick, o.shape) { Some(dir) } else { None }).unwrap_or(*dir),
                    _ => {}
                }
            }
            notes = near;
        }

        // 6. Mines on rests, in the way of the hands but clear of every shot.
        let mines = self.mines(diff, rules.mine_chance, &shots, &notes, &|t| moment.iter().any(|m| m.tick == t));
        if matches!(diff, Difficulty::Easy | Difficulty::Normal) {
            figures::introduce(&mut notes);
        }
        notes.extend(mines);
        notes.sort_by_key(|n| (n.tick, kind_order(n.kind)));
        // A moment's runs go the way they are written: the rest are aimed
        // without them.
        let (solo, mut notes): (Vec<Note>, Vec<Note>) = notes.into_iter().partition(|n| moment.iter().any(|m| m.tick == n.tick));
        let plain = notes.clone();
        bursts::steer(&mut notes);
        // Where a run goes round a mine and throws the hand, the mine goes.
        let shots = |v: &[Note]| -> Vec<Note> { v.iter().chain(&solo).filter(|n| n.kind != NoteKind::Mine).copied().collect() };
        let mut aimed = shots(&notes);
        aimed.sort_by_key(|n| n.tick);
        let mut near = aimed.clone();
        self.no_snaps(diff, &rules, &mut near);
        let thrown: Vec<u64> = aimed.iter().filter(|n| !near.contains(n)).map(|n| n.tick).collect();
        if !thrown.is_empty() {
            notes = plain;
            notes.retain(|n| n.kind != NoteKind::Mine || !thrown.iter().any(|t| (t.saturating_sub(BAR + BEAT)..t + BEAT).contains(&n.tick)));
            bursts::steer(&mut notes);
        }
        notes.extend(solo);
        notes.sort_by_key(|n| (n.tick, kind_order(n.kind)));
        if let Some((_, t0)) = self.moment() {
            moments::lead_in(&mut notes, t0, &self.tempo, Rules::for_difficulty(diff).max_jump);
        }
        for (i, n) in notes.iter_mut().enumerate() {
            n.id = i as u32 + 1;
        }
        Chart {
            song: self.spec.id.to_string(),
            title: self.spec.title.to_string(),
            difficulty: diff,
            seed: self.spec.seed,
            tempo: self.tempo.clone(),
            lead: None,
            windows_ms: None,
            radius: None,
            notes,
            obstacles: Vec::new(),
        }
    }

    /// A rest at the end of every phrase, so that the arms can drop: four bars
    /// on Easy and Normal, eight on Hard and Expert, and the end of every
    /// section. The phrase's last sounds play on alone. A break opens with a
    /// whole bar of it.
    fn breathe(&self, diff: Difficulty, accepted: &mut std::collections::BTreeMap<u64, usize>) {
        if self.spec.tutorial {
            return;
        }
        let every = if diff < Difficulty::Hard { 4 } else { 8 };
        let mut bar = 0;
        for run in self.bar_sections.chunk_by(|a, b| a == b) {
            for n in 0..run.len() as u64 {
                let t0 = (bar + n) * BAR;
                let beat = self.tempo.tick_to_seconds(t0 + BAR) - self.tempo.tick_to_seconds(t0 + BAR - BEAT);
                let rest = (2..=3).find(|&b| b as f64 * beat >= BREATH_SECS).unwrap_or(3) * BEAT;
                // A build runs on into its drop.
                let ends = run[0] != Build && ((n + 1) % every == 0 || n + 1 == run.len() as u64);
                accepted.retain(|&t, _| !(t0..t0 + BAR).contains(&t) || !(run[0] == Break && n == 0) && !(ends && t > t0 + BAR - rest));
            }
            bar += run.len() as u64;
        }
    }

    /// First ticks of the drops, where both hands can shoot at once.
    fn openings(&self, diff: Difficulty, accepted: &std::collections::BTreeMap<u64, usize>) -> BTreeSet<u64> {
        if diff < Difficulty::Normal || self.spec.tutorial || !ramp::of(self.spec.id, diff).twins {
            return BTreeSet::new();
        }
        let first = (1..self.bar_sections.len()).filter(|&b| self.bar_sections[b] == Drop && self.bar_sections[b - 1] != Drop).map(|b| b as u64 * BAR);
        let room = |t: u64| accepted.range(t.saturating_sub(HALF_BEAT - 1)..t + HALF_BEAT).count() == 1;
        first.filter(|t| accepted.contains_key(t) && room(*t)).collect()
    }

    /// Takes out what throws a hand: a target further from that hand's last
    /// one than it can travel in the time comes nearer to it, or goes.
    fn no_snaps(&self, diff: Difficulty, rules: &Rules, notes: &mut Vec<Note>) {
        let secs = |t: u64| self.tempo.tick_to_seconds(t);
        let solo = self.moment().filter(|_| diff > Difficulty::Easy).map(|(_, t0)| t0..t0 + moments::SPAN);
        let mut last: [Option<(u64, (f32, f32))>; 2] = [None; 2];
        let mut turn = 0;
        let mut i = 0;
        while i < notes.len() {
            let n = notes[i];
            let own = solo.as_ref().is_some_and(|s| s.contains(&n.tick));
            let section = self.bar_sections.get((n.tick / BAR) as usize).copied().unwrap_or(Outro);
            let reach = |hand: usize, to: (f32, f32), jump: f32| {
                last[hand].map_or(true, |(t, at)| cell_sweep_deg(at, to) <= jump.min(top_dps(diff) * (secs(n.tick) - secs(t)) as f32))
            };
            if let Shape::Twin { col2, row2 } = n.shape {
                // Arms nearer together, then level, as little as it takes.
                let nearer = |by: u8, flat: bool| {
                    let row2 = if flat { n.row } else { row2 };
                    (n.col + by < 3 && col2 > 3 + by).then(|| Note { col: n.col + by, shape: Shape::Twin { col2: col2 - by, row2 }, ..n })
                };
                let over = |m: &Note| {
                    let Shape::Twin { col2, row2 } = m.shape else { return 0 };
                    let dps = [m.pip_cell(0), (f32::from(col2), row2)].into_iter().zip(last).filter_map(|(to, l)| l.map(|(t, at)| cell_sweep_deg(at, to) / (secs(n.tick) - secs(t)) as f32));
                    (dps.fold(0.0, f32::max) - top_dps(diff)).max(0.0) as u32
                };
                let ways = [(0, false), (1, false), (0, true), (1, true), (2, false), (2, true)];
                if let (Some(m), false) = (ways.iter().filter_map(|&(by, flat)| nearer(by, flat)).min_by_key(over), own) {
                    notes[i] = m;
                }
                if let Shape::Twin { col2, row2 } = notes[i].shape {
                    last = [Some((n.tick, notes[i].pip_cell(0))), Some((n.tick, (f32::from(col2), row2)))];
                }
                i += 1;
                continue;
            }
            let hand = match n.kind {
                NoteKind::Left => 0,
                NoteKind::Right => 1,
                _ if n.col == 3 => 1 - turn,
                _ => usize::from(n.col > 3),
            };
            let jump = rules.jump(section);
            if !own && !reach(hand, n.pip_cell(0), jump) {
                // The nearest place to the old one within reach, its height
                // kept before its column. A neutral one stays on its side.
                let side = |c: u8| match n.shape {
                    Shape::Burst { .. } => true,
                    Shape::Split { .. } => c.cmp(&3) == n.col.cmp(&3),
                    _ => n.kind != NoteKind::Any || n.col == 3 || c.cmp(&3) == n.col.cmp(&3),
                };
                let moved = |c: u8, r: f32| {
                    let mut m = Note { col: c, row: r, ..n };
                    if let Shape::Burst { dir, .. } = &mut m.shape {
                        *dir = (if c <= 3 { 0.5 } else { -0.5 }, 0.0);
                    }
                    if let Shape::Hold { path, len, .. } = &mut m.shape {
                        let by = (f32::from(c) - path[0].0, r - path[0].1);
                        for p in &mut path[..usize::from(*len)] {
                            *p = (p.0 + by.0, p.1 + by.1);
                        }
                    }
                    m
                };
                let inside = |m: &Note| {
                    let ok = |(c, r): (f32, f32)| (0.0..=6.0).contains(&c) && (1.0..=4.0).contains(&r);
                    (0..=m.pips().0).all(|k| ok(m.pip_cell(k))) && match m.shape {
                        Shape::Hold { path, len, .. } => path[..usize::from(len)].iter().all(|&p| ok(p) && if hand == 0 { p.0 <= 3.0 } else { p.0 >= 3.0 }),
                        Shape::Split { .. } => (1..=5).contains(&m.col),
                        _ => true,
                    }
                };
                let free = |m: &Note| notes[i + 1..].iter().take_while(|o| o.tick <= m.tick + BEAT).all(|o| (o.col, o.row) != (m.col, m.row));
                let cells = (0..7u8).flat_map(|c| (2..=8u8).map(move |r| (c, f32::from(r) * 0.5)));
                let cost = |m: &Note| {
                    let (x, y) = (f32::from(m.col) - f32::from(n.col), 2.0 * (m.row - n.row));
                    (4.0 * (x * x + 2.0 * y * y)) as u32
                };
                let short = |m: &Note| if reach(hand, m.pip_cell(0), jump) { 0 } else { (8.0 * cell_sweep_deg(last[hand].map_or((3.0, 2.0), |l| l.1), m.pip_cell(0))) as u32 };
                let best = cells.filter(|&(c, _)| side(c)).map(|(c, r)| moved(c, r)).filter(inside).min_by_key(|m| (short(m), !free(m), cost(m)));
                match best {
                    // A plain shot out of reach goes; another comes as near as it can.
                    Some(m) if n.shape != Shape::Tap || short(&m) == 0 => notes[i] = m,
                    _ if n.shape == Shape::Tap => {
                        notes.remove(i);
                        continue;
                    }
                    _ => {}
                }
            }
            for (hand, t, cell) in leaves(&notes[i], hand) {
                last[hand] = Some((t, cell));
                turn = hand;
            }
            i += 1;
        }
    }

    /// True if the drops sound no more often than the busiest verse or
    /// build (within a tenth): their weight is in the sound, not the rhythm.
    fn drop_is_thin(&self) -> bool {
        let per_bar = |kind: Section| {
            let mut ticks: Vec<u64> = self.events.iter().filter(|e| e.salience >= 1 && chartable(e.instr) && e.section == kind).map(|e| e.tick).collect();
            ticks.dedup();
            let bars = self.bar_sections.iter().filter(|&&s| s == kind).count();
            1000 * ticks.len() / bars.max(1)
        };
        10 * per_bar(Section::Drop) <= 11 * per_bar(Section::Verse).max(per_bar(Section::Build))
    }

    /// Beats that both hands shoot at once, in drops with few sounds to shoot
    /// at: on Hard the backbeats in the second half of each phrase, on Expert
    /// there every beat but the downbeats, and in the last drop every beat.
    /// `ticks`: every shot of the chart.
    fn doubles(&self, diff: Difficulty, rules: &Rules, places: &[Place], ticks: &[u64]) -> BTreeSet<u64> {
        let in_drop = |t: u64| self.bar_sections.get((t / BAR) as usize) == Some(&Section::Drop);
        let roomy = || {
            let bars = self.bar_sections.iter().filter(|&&s| s == Section::Drop).count() as u64;
            let cap = self.tempo.tick_to_seconds(bars * BAR) * rules.per_2s as f64 / 2.0;
            (ticks.iter().filter(|&&t| in_drop(t)).count() as f64) < 0.75 * cap
        };
        let wanted = match diff {
            Difficulty::Hard => self.drop_is_thin() || roomy(),
            Difficulty::Expert => self.drop_is_thin(),
            _ => false,
        };
        let expert = diff == Difficulty::Expert;
        let on = |t: u64| in_drop(t) && (places[(t / BAR) as usize].bar >= 2 || expert && places[(t / BAR) as usize].finale) && t % BEAT == 0 && (t % TWO_BEATS == BEAT || expert && (t % BAR == TWO_BEATS || places[(t / BAR) as usize].finale));
        let alone = |i: usize| (i == 0 || ticks[i] - ticks[i - 1] >= HALF_BEAT) && ticks.get(i + 1).map_or(true, |t| t - ticks[i] >= HALF_BEAT);
        (0..ticks.len()).filter(|&i| wanted && on(ticks[i]) && alone(i)).map(|i| ticks[i]).collect()
    }

    /// Bars of the last of several drops, which is charted on its own (none
    /// in the tutorial's song, where hearing it again helps).
    pub(crate) fn finale_bars(&self) -> std::ops::Range<usize> {
        let drops: Vec<std::ops::Range<usize>> = (0..self.bar_sections.len())
            .filter(|&b| self.bar_sections[b] == Section::Drop && (b == 0 || self.bar_sections[b - 1] != Section::Drop))
            .map(|b| b..b + self.bar_sections[b..].iter().take_while(|&&s| s == Section::Drop).count())
            .collect();
        drops.last().filter(|_| drops.len() > 1 && !self.spec.tutorial).cloned().unwrap_or(0..0)
    }

    /// Each bar's place in its phrase, the ending bar included.
    fn places(&self) -> Vec<Place> {
        let mut out: Vec<Place> = Vec::with_capacity(self.bars as usize + 1);
        let (mut start, mut phrase, mut drops) = (0, 0, 0u64);
        // Every two bars of the same kind and place in a section keep their
        // figure, so a verse or a drop heard again moves the same way, while
        // its second eight bars move differently from its first.
        let mut figs: Vec<(u64, u32, u32)> = Vec::new();
        let finale_bars = self.finale_bars();
        for (b, &sec) in self.bar_sections.iter().enumerate() {
            if b > 0 && self.bar_sections[b - 1] != sec {
                start = b;
            }
            let n = (b - start) as u32;
            if b > 0 && n % 4 == 0 {
                phrase += 1;
            }
            let finale = finale_bars.contains(&b);
            if sec == Section::Drop && n == 0 {
                drops += 1;
            }
            // The first drop teaches the song. The ones between it and the
            // last bring the same music in another shape.
            let kind = match sec {
                _ if finale => FINALE_KEY,
                Section::Drop if drops > 1 && !self.spec.tutorial => FINALE_KEY + drops - 1,
                _ => sec as u64,
            };
            let slot = (kind, n / 8, n % 4 / 2);
            let i = figs.iter().position(|s| *s == slot).unwrap_or_else(|| {
                figs.push(slot);
                figs.len() - 1
            });
            let len = n + self.bar_sections[b..].iter().take_while(|&&s| s == sec).count() as u32;
            let fig = match sec {
                // The hands close in on the drop.
                Section::Build if n + 2 >= len && !self.spec.tutorial => figures::Figure::Converge,
                _ => figures::nth(self.spec.id, self.spec.seed, i + if finale { self.spec.last_figure() } else { 0 }),
            };
            let through = (n, len);
            out.push(Place { through, key: (kind * 4 + u64::from(n % 4)) * BAR, phrase, bar: n % 4, answer: n / 4 % 2 == 1, finale, fig });
        }
        // Every song swaps the hands in its first drop.
        let drop = |p: &Place| p.key / BAR / 4 == Section::Drop as u64;
        if !out.iter().any(|p| drop(p) && p.fig == figures::Figure::Cross) {
            for (n, p) in out.iter_mut().enumerate() {
                let first_eight = (0..n as u32 + 1).rev().take_while(|&b| self.bar_sections[b as usize] == Section::Drop).count() <= 8;
                if drop(p) && first_eight && p.bar >= 2 {
                    p.fig = figures::Figure::Cross;
                }
            }
        }
        out.push(Place { through: (0, 1), key: 64 * BAR, phrase: phrase + 1, bar: 0, answer: false, finale: false, fig: figures::Figure::Fan });
        out
    }

    /// Holds allowed by the end of each bar's section: `max` shared out by
    /// the bars gone by, so verses cannot use up the drops' holds. What a
    /// section leaves over, the next ones may use.
    fn hold_budget(&self, max: usize) -> Vec<usize> {
        let total = self.bars.max(1) as usize;
        let mut out = Vec::with_capacity(total + 1);
        for run in self.bar_sections.chunk_by(|a, b| a == b) {
            let end = out.len() + run.len();
            out.resize(end, (max * end + total / 2) / total);
        }
        out.push(max);
        out
    }

    /// Turn suitable taps into holds, bursts and twins. Every shape is kept
    /// physically playable: a hold's hand has no coloured notes from its
    /// head until half a beat after its end, holds never overlap, and
    /// bursts and twins stay clear of hold windows.
    fn shape_pass(&self, diff: Difficulty, seed: u64, rules: &Rules, mut notes: Vec<Note>, mut srcs: Vec<Src>, doubles: &BTreeSet<u64>, openings: &BTreeSet<u64>) -> Vec<Note> {
        let mut sr = ShapeRules::for_difficulty(diff);
        ramp::of(self.spec.id, diff).limit(&mut sr);
        figures::dance(self.spec.id).favour(&mut sr);
        // Holds.
        let mut holds: Vec<(u64, u64)> = Vec::new();
        let budget = self.hold_budget(sr.max_holds);
        for i in 0..notes.len() {
            if holds.len() >= budget[((notes[i].tick / BAR) as usize).min(budget.len() - 1)] {
                continue;
            }
            let (Src { ev, key, hand }, tick) = (srcs[i], notes[i].tick);
            if !matches!(ev.instr, Instr::Pad | Instr::Lead | Instr::Bell | Instr::Pulse) || ev.len < BEAT || unit(hash3(seed, key, 6)) >= sr.hold_chance {
                continue;
            }
            let room = self.end_tick().saturating_sub(tick + BEAT);
            let dur = ev.len.min(2 * BAR).min(room) / HOLD_TICK * HOLD_TICK;
            let end = tick + dur;
            if dur < BEAT || openings.contains(&tick) || holds.last().map_or(false, |&(_, e)| e + BEAT / 2 >= tick) {
                continue;
            }
            // The free hand plays everything inside the window alone, then
            // has time for the first note after it.
            let solo_gap = rules.hand_gap.max(BEAT / 4);
            let n_in = notes[i + 1..].iter().take_while(|n| n.tick <= end + BEAT / 2).count();
            let solo = &notes[i + 1..(i + 2 + n_in).min(notes.len())];
            let slow = |a: u64, b: u64| b - a >= solo_gap && self.tempo.tick_to_seconds(b) - self.tempo.tick_to_seconds(a) >= SOLO_SECS;
            if solo.windows(2).any(|w| !slow(w[0].tick, w[1].tick)) {
                continue;
            }
            let (kind, free) = if hand == 0 { (NoteKind::Left, NoteKind::Right) } else { (NoteKind::Right, NoteKind::Left) };
            if notes[..i].iter().rev().take_while(|n| tick - n.tick < rules.hand_gap).any(|n| n.kind == kind) {
                continue;
            }
            for j in i + 1..i + 1 + n_in {
                if srcs[j].hand == hand {
                    srcs[j].hand = 1 - hand;
                    notes[j].col = 6 - notes[j].col;
                }
                // Nothing crosses the beam: the free hand stays on its side.
                let (a, b) = (notes[j].col, 6 - notes[j].col);
                notes[j].col = if hand == 0 { a.max(b) } else { a.min(b) };
                if notes[j].kind == kind {
                    notes[j].kind = free;
                }
            }
            let (a, b) = (notes[i].col, 6 - notes[i].col);
            notes[i].col = if hand == 0 { a.min(b) } else { a.max(b) };
            let secs = (self.tempo.tick_to_seconds(end) - self.tempo.tick_to_seconds(tick)) as f32;
            let from = (f32::from(notes[i].col), notes[i].row);
            let (path, len) = figures::hold_path(hash3(seed, key, 7), diff, hand, from, dur / BEAT, secs, sr.max_hold_dps);
            // Keep the free-hand layout even when either hand may start the hold.
            if rules.coloured > 0.0 {
                notes[i].kind = kind;
            }
            notes[i].shape = Shape::Hold { dur, path, len };
            holds.push((tick, end));
        }
        let fewest = if self.spec.tutorial { 0 } else { sr.min_holds };
        self.add_holds((fewest, sr.max_holds), rules, &mut notes, &mut srcs, &mut holds, |k| hash3(seed, k, 7), diff, sr.max_hold_dps);
        let in_hold = |t: u64| holds.iter().any(|&(a, e)| t + BEAT / 2 >= a && t <= e + BEAT / 2);

        // Crossovers at eighths or slower are worth shooting one by one.
        let crossover: std::collections::HashSet<u64> = (0..notes.len())
            .filter(|&i| {
                let (n, next) = (&notes[i], notes.get(i + 1).map_or(u64::MAX, |m| m.tick));
                let far = (n.kind == NoteKind::Left && n.col > 3) || (n.kind == NoteKind::Right && n.col < 3);
                far && next - n.tick >= HALF_BEAT && (i == 0 || n.tick - notes[i - 1].tick >= HALF_BEAT)
            })
            .map(|i| notes[i].tick)
            .collect();

        let boss = self.spec.boss_bars();
        // Bursts: runs of evenly spaced taps inside a bar.
        let mut out: Vec<Note> = Vec::with_capacity(notes.len());
        let mut keys: Vec<u64> = Vec::with_capacity(notes.len());
        let mut hands: Vec<usize> = Vec::with_capacity(notes.len());
        let mut split_at: Option<u64> = None;
        let mut i = 0;
        while i < notes.len() {
            let n0 = notes[i];
            let plain = |n: &Note| n.shape == Shape::Tap && n.kind != NoteKind::Mine && !in_hold(n.tick) && !crossover.contains(&n.tick) && !doubles.contains(&n.tick);
            if sr.max_pips >= 2 && i + 1 < notes.len() && plain(&n0) {
                let step = notes[i + 1].tick - n0.tick;
                let mut j = i + 1;
                while j < notes.len() && notes[j].tick / BAR == n0.tick / BAR && j - i <= usize::from(sr.max_pips) && notes[j].tick - notes[j - 1].tick == step && plain(&notes[j]) {
                    j += 1;
                }
                let pips = j - i - 1;
                // Armoured ones and splitters fold the next notes into one
                // enemy: the same shots on the same sounds.
                // Swung eighths are long and short: every step must be in range.
                let paced = |n: usize, (low, high): (f64, f64)| {
                    let at = |k: usize| self.tempo.tick_to_seconds(n0.tick + k as u64 * step);
                    (0..n).all(|k| (low..=high).contains(&(at(k + 1) - at(k))))
                };
                let more = {
                    let mut k = i + 1;
                    while k < notes.len() && k - i <= usize::from(sr.max_plates).max(2) && notes[k].tick / BAR == n0.tick / BAR && notes[k].tick - notes[k - 1].tick == step && plain(&notes[k]) {
                        k += 1;
                    }
                    k - i - 1
                };
                let eager = if boss.contains(&(n0.tick / BAR)) { 1.6 } else { 1.0 };
                let key = srcs[i].key;
                let tune_led = |run: &[Src]| 2 * run.iter().filter(|s| s.ev.instr == self.spec.lead).count() > run.len();
                let plates = more.min(usize::from(sr.max_plates));
                // The hand that shot it needs a moment before its next target.
                let rested = notes.get(i + plates + 1).map_or(true, |n| {
                    srcs[i + plates + 1].hand != srcs[i].hand || self.tempo.tick_to_seconds(n.tick) - self.tempo.tick_to_seconds(notes[i + plates].tick) >= RUN_SECS
                });
                if plates >= 1
                    && rested
                    && matches!(step, HALF_BEAT | BEAT | TWO_BEATS)
                    && paced(plates, ARMOUR_STEP_SECS)
                    && unit(hash3(seed, key, 11)) < sr.armour_chance * eager
                    && !tune_led(&srcs[i..=i + plates])
                {
                    // In the first one's colour: slow enough for that hand alone.
                    out.push(Note { shape: Shape::Armour { n: plates as u8, step }, ..n0 });
                    keys.push(key);
                    hands.push(srcs[i].hand);
                    i += plates + 1;
                    continue;
                }
                // Normal meets them now and then, not on every downbeat.
                let another = diff > Difficulty::Normal || split_at.map_or(true, |t: u64| n0.tick - t >= 4 * BAR);
                if more >= 2 && another && matches!(step, HALF_BEAT | BEAT) && paced(2, SPLIT_STEP_SECS) && unit(hash3(seed, key, 12)) < sr.split_chance * eager {
                    split_at = Some(n0.tick);
                    // The first goes to the side the next note was on.
                    let dir = if notes[i + 1].col < n0.col || (notes[i + 1].col == n0.col && n0.col > 3) { -1.0 } else { 1.0 };
                    out.push(Note { col: n0.col.clamp(1, 5), shape: Shape::Split { step, dir: (dir, 0.0) }, ..n0 });
                    keys.push(key);
                    hands.push(srcs[i].hand);
                    i += 3;
                    continue;
                }
                // A run of the tune itself keeps its shape as taps.
                let tune = 2 * srcs[i..j].iter().filter(|s| s.ev.instr == self.spec.lead).count() > j - i;
                // At 100 BPM every eighth is exactly 300 ms. Allow a
                // nanosecond for cancellation when subtracting song times.
                let brisk = self.tempo.tick_to_seconds(n0.tick + step) - self.tempo.tick_to_seconds(n0.tick) <= BURST_STEP_SECS + 1e-9;
                if sr.steps.contains(&step) && brisk && pips >= 2 && unit(hash3(seed, srcs[i].key, 8)) < sr.burst_chance && !tune {
                    let run = &notes[i..j];
                    let kind = if run.iter().all(|n| n.kind == n0.kind) { n0.kind } else { NoteKind::Any };
                    // Sweep half a column per pip towards (and past) the centre.
                    let span = 0.5 * pips as f32;
                    let (dir, col) = if n0.col <= 3 { (0.5, f32::from(n0.col).min(6.0 - span)) } else { (-0.5, f32::from(n0.col).max(span)) };
                    let mut b = Note::tap(0, n0.tick, kind, col.floor() as u8, n0.row);
                    if dir < 0.0 {
                        b.col = col.ceil() as u8;
                    }
                    b.shape = Shape::Burst { n: pips as u8, step, dir: (dir, 0.0) };
                    out.push(b);
                    keys.push(srcs[i].key);
            hands.push(srcs[i].hand);
                    i = j;
                    continue;
                }
            }
            out.push(n0);
            keys.push(srcs[i].key);
            hands.push(srcs[i].hand);
            i += 1;
        }

        // Easy has no runs to fold: a lone target may take a second hit on the
        // next beat, where something sounds there.
        if diff == Difficulty::Easy {
            for i in 0..out.len() {
                let (n, next) = (out[i], out.get(i + 1).map_or(u64::MAX, |n| n.tick));
                let eager = if boss.contains(&(n.tick / BAR)) { 1.6 } else { 1.0 };
                let sounds = self.events.binary_search_by_key(&(n.tick + BEAT), |e| e.tick).is_ok();
                if n.shape == Shape::Tap && !in_hold(n.tick) && !in_hold(n.tick + BEAT) && sounds && next >= n.tick + TWO_BEATS && unit(hash3(seed, keys[i], 11)) < sr.armour_chance * eager {
                    out[i].shape = Shape::Armour { n: 1, step: BEAT };
                }
            }
        }

        // Shields on some of what is left, one side or the other.
        for (n, &key) in out.iter_mut().zip(&keys) {
            let eager = if boss.contains(&(n.tick / BAR)) { 1.6 } else { 1.0 };
            let alone = n.shape == Shape::Tap && n.kind != NoteKind::Mine && !in_hold(n.tick) && n.tick % BAR != 0 && !doubles.contains(&n.tick);
            if alone && unit(hash3(seed, key, 13)) < sr.guard_chance * eager {
                n.shape = Shape::Guard { side: if hash3(seed, key, 14) % 2 == 0 { Hand::Left } else { Hand::Right } };
            }
        }

        // Twins on bar downbeats with both hands free around them, and the
        // doubles of a drop.
        let mut accents = Vec::new();
        let mut pairs = Vec::new();
        for (i, n) in out.iter().enumerate() {
            let t = n.tick;
            let clear = (i == 0 || out[i - 1].end_tick() + HALF_BEAT <= t) && out.get(i + 1).map_or(true, |n| n.tick >= t + HALF_BEAT);
            if n.shape == Shape::Tap && n.kind != NoteKind::Mine && clear && !in_hold(t) {
                if doubles.contains(&t) {
                    pairs.push(i);
                } else if t % BAR == 0 && unit(hash3(seed, keys[i], 9)) < sr.twin_chance {
                    accents.push(i);
                }
            }
        }
        // Save runs of three nearby twins for Expert when possible.
        let opened: Vec<usize> = pairs.iter().copied().filter(|&i| openings.contains(&out[i].tick)).collect();
        twins::spread(&out, if diff == Difficulty::Expert { &[] } else { &pairs }, &opened, &mut accents, sr.max_twins);
        for i in pairs.into_iter().chain(accents) {
            let drop = self.bar_sections.get((out[i].tick / BAR) as usize) == Some(&Section::Drop);
            // Arms wide is for drops.
            let spread = if drop { sr.twin_spread } else { sr.twin_spread.min(2) };
            let wide = openings.contains(&out[i].tick);
            let k = if wide { spread } else { 1 + (hash3(seed, keys[i], 10) % u64::from(spread)) as u8 };
            out[i].kind = NoteKind::Any;
            out[i].col = 3 - k;
            // Hard and Expert: often one hand higher, the one whose turn it was.
            let lift = if diff < Difficulty::Hard { 0.0 } else { [0.0, 0.5, 1.0][(hash3(seed, keys[i], 15) % 3) as usize] };
            let (low, high) = (out[i].row.min(4.0 - lift), out[i].row.min(4.0 - lift) + lift);
            let left_high = hands[i] == 0;
            out[i].row = if left_high { high } else { low };
            out[i].shape = Shape::Twin { col2: 3 + k, row2: if left_high { low } else { high } };
        }
        out
    }

    /// Long notes for a chart that found fewer than `min`, where its music
    /// holds one under busier instruments: at most one a section, drops first.
    /// From Normal on every drop gets one, up to `most` in all. The other
    /// hand keeps the shots it has time for.
    #[allow(clippy::too_many_arguments)]
    fn add_holds(&self, (min, most): (usize, usize), rules: &Rules, notes: &mut Vec<Note>, srcs: &mut Vec<Src>, holds: &mut Vec<(u64, u64)>, bend: impl Fn(u64) -> u64, diff: Difficulty, dps: f32) {
        let mut long: std::collections::BTreeMap<u64, u64> = std::collections::BTreeMap::new();
        for e in self.events.iter().filter(|e| matches!(e.instr, Instr::Pad | Instr::Lead | Instr::Bell | Instr::Pulse) && e.len >= 2 * BEAT) {
            let len = long.entry(e.tick).or_insert(0);
            *len = e.len.max(*len);
        }
        let secs = |t: u64| self.tempo.tick_to_seconds(t);
        for pass in [Section::Drop, Section::Verse, Section::Break, Section::Drop] {
            let mut bar = 0;
            for run in self.bar_sections.chunk_by(|a, b| a == b) {
                let bars = bar..bar + run.len() as u64;
                bar = bars.end;
                let in_run = |&(a, _): &(u64, u64)| bars.contains(&(a / BAR));
                let bare = pass == Section::Drop && diff >= Difficulty::Normal && min > 0 && !holds.iter().any(in_run);
                if run[0] != pass || holds.len() >= if bare { most } else { min } {
                    continue;
                }
                // Not where the section opens: its first bars set the beat.
                for i in 0..notes.len() {
                    let tick = notes[i].tick;
                    let Some(&len) = long.get(&tick) else { continue };
                    if !(bars.start + 2..bars.end).contains(&(tick / BAR)) || tick % BAR != 0 {
                        continue;
                    }
                    let end = tick + len.min(BAR - BEAT) / HOLD_TICK * HOLD_TICK;
                    let free = |&(a, e): &(u64, u64)| e + BEAT < tick || end + BEAT < a;
                    let hand = srcs[i].hand;
                    let (kind, other) = if hand == 0 { (NoteKind::Left, NoteKind::Right) } else { (NoteKind::Right, NoteKind::Left) };
                    let busy = notes[..i].iter().rev().take_while(|n| tick - n.tick < rules.hand_gap).any(|n| n.kind == kind);
                    if !holds.iter().all(free) || busy {
                        continue;
                    }
                    let side = |col: u8, hand: usize| if hand == 0 { col.min(6 - col) } else { col.max(6 - col) };
                    notes[i].col = side(notes[i].col, hand);
                    let from = (f32::from(notes[i].col), notes[i].row);
                    let (path, len) = figures::hold_path(bend(srcs[i].key), diff, hand, from, (end - tick) / BEAT, (secs(end) - secs(tick)) as f32, dps);
                    notes[i].shape = Shape::Hold { dur: end - tick, path, len };
                    if rules.coloured > 0.0 {
                        notes[i].kind = kind;
                    }
                    let gap = rules.hand_gap.max(BEAT / 2);
                    let mut last = tick;
                    let mut gone = Vec::new();
                    for j in i + 1..notes.len() {
                        let t = notes[j].tick;
                        // The first shot after it needs its time as well.
                        if t - last < gap || secs(t) - secs(last) < SOLO_SECS {
                            gone.push(j);
                            continue;
                        }
                        if t > end + BEAT / 2 {
                            break;
                        }
                        srcs[j].hand = 1 - hand;
                        notes[j].col = side(notes[j].col, 1 - hand);
                        if notes[j].kind == kind {
                            notes[j].kind = other;
                        }
                        last = t;
                    }
                    for j in gone.into_iter().rev() {
                        notes.remove(j);
                        srcs.remove(j);
                    }
                    holds.push((tick, end));
                    holds.sort_unstable();
                    break;
                }
            }
        }
    }

    /// GAME_DESIGN §5: authored charts must name this song and seed.
    pub fn check_chart(&self, c: &Chart) -> Result<(), &'static str> {
        if c.song != self.spec.id {
            return Err("chart song id does not match");
        }
        if c.seed != self.spec.seed {
            return Err("chart seed does not match");
        }
        Ok(())
    }
}

/// Shortest rest at the end of a phrase, seconds.
const BREATH_SECS: f64 = 0.9;

/// Fastest a hand has to travel from one target to its next, degrees a second.
pub fn top_dps(d: Difficulty) -> f32 {
    match d {
        Difficulty::Easy => 90.0,
        Difficulty::Normal => 120.0,
        Difficulty::Hard => 180.0,
        Difficulty::Expert => 240.0,
    }
}

/// Where `n` leaves the hands when `hand` starts it, the last one to shoot
/// last: (hand, tick, cell). Both share a neutral burst, pip by pip.
pub(crate) fn leaves(n: &Note, hand: usize) -> impl Iterator<Item = (usize, u64, (f32, f32))> {
    let (more, step) = n.pips();
    let shared = matches!(n.shape, Shape::Burst { .. }) && n.kind == NoteKind::Any;
    let end = match n.shape {
        Shape::Hold { path, len, .. } => path[usize::from(len) - 1],
        _ => n.pip_cell(more),
    };
    let by = |k: u8| if shared { (hand + usize::from(k)) % 2 } else { hand };
    let before = (shared && more > 0).then(|| (by(more - 1), n.tick + u64::from(more - 1) * step, n.pip_cell(more - 1)));
    before.into_iter().chain([(by(more), n.end_tick(), end)])
}

/// Shots closer than this are a run: hands alternate, seconds.
pub(crate) const RUN_SECS: f64 = 0.42;
/// Fastest the free hand is asked to shoot alone during a hold, seconds.
const SOLO_SECS: f64 = 0.2;

/// True if `mine` would fly through armour that waits for its next hit, or
/// where a splitter's halves wait.
fn in_the_way(mine: &Note, n: &Note) -> bool {
    matches!(n.shape, Shape::Armour { .. } | Shape::Split { .. })
        && mine.tick + BEAT >= n.tick
        && mine.tick <= n.end_tick() + BEAT
        && (0..=n.pips().0).any(|k| {
            let (col, row) = n.pip_cell(k);
            (col - f32::from(mine.col)).abs() < 1.0 && (row - mine.row).abs() < 1.0
        })
}

/// Nearer than this to a shot's cell, a slightly wide shot hits the mine.
const MINE_CELLS: f32 = 0.75;
const MINE_SECS: f64 = 0.5;

/// True if one of `n`'s shots, or its beam, is due close to `mine` in both
/// place and time.
fn grazed(mine: &Note, n: &Note, tempo: &TempoMap) -> bool {
    let at = tempo.tick_to_seconds(mine.tick);
    let near = |t: u64| (tempo.tick_to_seconds(t) - at).abs() < MINE_SECS;
    let close = |(col, row): (f32, f32)| {
        let (x, y) = (col - f32::from(mine.col), row - mine.row);
        x * x + y * y < MINE_CELLS * MINE_CELLS
    };
    let (more, step) = n.pips();
    if (0..=more).any(|k| near(n.tick + u64::from(k) * step) && close(n.pip_cell(k))) {
        return true;
    }
    match n.shape {
        Shape::Twin { col2, row2 } => near(n.tick) && close((f32::from(col2), row2)),
        Shape::Hold { path, len, .. } => (near(n.tick) || near(n.end_tick()) || (n.tick..n.end_tick()).contains(&mine.tick)) && path[..usize::from(len)].iter().any(|&p| close(p)),
        _ => false,
    }
}

/// Pips further apart than this are separate shots, not a burst, seconds.
const BURST_STEP_SECS: f64 = 0.3;

const HALF_BEAT: u64 = BEAT / 2;
const TWO_BEATS: u64 = 2 * BEAT;
/// Time between hits on an armoured target, seconds: one hand can do it, and
/// it still feels like one enemy.
const ARMOUR_STEP_SECS: (f64, f64) = (0.26, 1.15);
/// Time for a splitter's two to part, seconds.
const SPLIT_STEP_SECS: (f64, f64) = (0.26, 0.60);

/// Stands for the last drop among the section kinds in [`Place::key`].
const FINALE_KEY: u64 = 8;

/// Where a bar sits in its section's four-bar phrases.
#[derive(Clone, Copy, Debug)]
struct Place {
    /// Equal for like-placed bars: same kind of section, same bar of the
    /// phrase. Add the offset in the bar for an event's key.
    key: u64,
    /// Bars into the section, and its length in bars.
    through: (u32, u32),
    /// Phrases counted through the whole song.
    phrase: u32,
    /// Bar of the phrase, 0..4.
    bar: u32,
    /// Every other phrase of a section answers the one before.
    answer: bool,
    /// In the last of the song's drops.
    finale: bool,
    /// How the hands move in these two bars.
    fig: figures::Figure,
}

impl Place {
    /// The same for every phrase of one kind of section.
    fn kind(&self) -> u64 {
        self.key / (4 * BAR)
    }
}

/// What a charted note came from.
#[derive(Clone, Copy, Debug)]
struct Src {
    ev: SeqEvent,
    key: u64,
    /// 0 left, 1 right: whose side the note is on.
    hand: usize,
}

/// Most accepted notes in any 2 s window containing candidate `i`.
fn densest_2s(accepted: &std::collections::BTreeMap<u64, usize>, secs: &[f64], i: usize) -> usize {
    let near: Vec<f64> = accepted.values().map(|&j| secs[j]).filter(|s| (s - secs[i]).abs() < 2.0).collect();
    let mut lo = 0;
    let mut most = 0;
    for hi in 0..near.len() {
        while near[hi] - near[lo] >= 2.0 {
            lo += 1;
        }
        if near[lo] <= secs[i] && secs[i] <= near[hi] {
            most = most.max(hi - lo + 1);
        }
    }
    most
}

/// Per-difficulty charting rules (GAME_DESIGN §5 table).
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub salience: u8,
    pub hand_gap: u64,
    pub any_gap: u64,
    /// The least time between any two shots, seconds: 1/4 beats are quick in
    /// a fast song.
    pub any_secs: f64,
    /// Max notes in any 2-second window (2x the notes/sec cap) of a drop;
    /// [`Rules::cap`] has the others.
    pub per_2s: usize,
    pub coloured: f32,
    pub max_jump: f32,
    pub mine_chance: f32,
}

impl Rules {
    pub fn for_difficulty(d: Difficulty) -> Rules {
        match d {
            Difficulty::Easy => Rules { salience: 3, hand_gap: BEAT, any_gap: BEAT / 2, any_secs: 0.25, per_2s: 4, coloured: 0.0, max_jump: 24.0, mine_chance: 0.0 },
            Difficulty::Normal => Rules { salience: 2, hand_gap: BEAT / 2, any_gap: BEAT / 4, any_secs: 0.16, per_2s: 7, coloured: 0.3, max_jump: 36.0, mine_chance: 0.0 },
            Difficulty::Hard => Rules { salience: 1, hand_gap: BEAT / 4, any_gap: BEAT / 8, any_secs: 0.075, per_2s: 11, coloured: 0.6, max_jump: 60.0, mine_chance: 0.15 },
            Difficulty::Expert => Rules { salience: 0, hand_gap: BEAT / 8, any_gap: BEAT / 16, any_secs: 0.055, per_2s: 16, coloured: 0.8, max_jump: 72.0, mine_chance: 0.35 },
        }
    }
}

impl Rules {
    /// Drops are the peak of a song: what leads up to them asks for less.
    fn share(section: Section) -> usize {
        match section {
            Section::Drop => 100,
            Section::Verse | Section::Build => 65,
            Section::Intro | Section::Outro => 60,
            Section::Break => 30,
        }
    }

    /// Max notes in any 2-second window of a section.
    pub fn cap(&self, section: Section) -> usize {
        (self.per_2s * Rules::share(section) + 50) / 100
    }

    /// [`Rules::cap`] at a place in the section (bars into it, its bars). A
    /// build grows into its drop.
    pub fn cap_at(&self, section: Section, (bar, bars): (u32, u32)) -> usize {
        let share = match section {
            Section::Build => 50 + 50 * bar as usize / (bars.max(2) as usize - 1),
            _ => return self.cap(section),
        };
        (self.per_2s * share + 50) / 100
    }

    /// Furthest one hand moves between two shots in a section, degrees. Easy
    /// and Normal have little to take away.
    pub fn jump(&self, section: Section) -> f32 {
        match section {
            Section::Drop => self.max_jump,
            _ if self.max_jump <= 36.0 => self.max_jump,
            _ => self.max_jump * Rules::share(section).max(60) as f32 / 100.0,
        }
    }
}

/// Per-difficulty shape limits (GAME_DESIGN §5 table).
#[derive(Clone, Copy, Debug)]
pub struct ShapeRules {
    pub max_holds: usize,
    /// Fewest, where the music has long notes at all.
    pub min_holds: usize,
    pub hold_chance: f32,
    /// Most pips per burst (0 = no bursts).
    pub max_pips: u8,
    /// Allowed burst spacings in ticks.
    pub steps: &'static [u64],
    pub burst_chance: f32,
    pub max_twins: usize,
    pub twin_chance: f32,
    /// Most hits an armoured target takes after the first (0 = none).
    pub max_plates: u8,
    pub armour_chance: f32,
    pub split_chance: f32,
    pub guard_chance: f32,
    /// Twin halves sit 1..=spread columns either side of centre.
    pub twin_spread: u8,
    /// Fastest a moving hold's cursor may sweep, degrees per second (on the
    /// standing grid, 12 degrees per cell), so it stays trackable: a hand
    /// trailing it by `TUBE_RADIUS / speed` leaves the tube. Hard is 32
    /// (3.9 m/s on the 7 m shell): at 40, Glasswork and Lantern Drift Hard
    /// had 4.7-4.8 m/s holds, faster than any Expert chart, and the bot
    /// gate's slow reactor (200 ms onset, 60 ms trail) broke one of them.
    pub max_hold_dps: f32,
}

/// Degrees between two standing-grid cells (12 per column and per row).
pub fn cell_sweep_deg(a: (f32, f32), b: (f32, f32)) -> f32 {
    12.0 * pulsefire_core::geom::length(b.0 - a.0, b.1 - a.1)
}

impl ShapeRules {
    pub fn for_difficulty(d: Difficulty) -> ShapeRules {
        match d {
            Difficulty::Easy => ShapeRules { max_holds: 4, min_holds: 2, hold_chance: 0.6, max_pips: 0, steps: &[], burst_chance: 0.0, max_twins: 0, twin_chance: 0.0, max_plates: 1, armour_chance: 0.14, split_chance: 0.0, guard_chance: 0.0, twin_spread: 1, max_hold_dps: 0.0 },
            Difficulty::Normal => ShapeRules { max_holds: 8, min_holds: 3, hold_chance: 0.5, max_pips: 3, steps: &[BEAT / 2], burst_chance: 0.5, max_twins: 4, twin_chance: 0.4, max_plates: 1, armour_chance: 0.18, split_chance: 0.3, guard_chance: 0.08, twin_spread: 2, max_hold_dps: 24.0 },
            Difficulty::Hard => ShapeRules { max_holds: 10, min_holds: 4, hold_chance: 0.5, max_pips: 5, steps: &[S16, BEAT / 2], burst_chance: 0.5, max_twins: 8, twin_chance: 0.5, max_plates: 2, armour_chance: 0.3, split_chance: 0.3, guard_chance: 0.14, twin_spread: 3, max_hold_dps: 32.0 },
            Difficulty::Expert => ShapeRules { max_holds: 12, min_holds: 4, hold_chance: 0.5, max_pips: 8, steps: &[S16, BEAT / 2], burst_chance: 0.6, max_twins: 12, twin_chance: 0.5, max_plates: 2, armour_chance: 0.3, split_chance: 0.3, guard_chance: 0.16, twin_spread: 3, max_hold_dps: 56.0 },
        }
    }
}

fn instr_priority(i: Instr) -> u8 {
    match i {
        Instr::Kick => 7,
        Instr::Snare | Instr::Clap => 6,
        Instr::Lead | Instr::Bell | Instr::Pulse => 5,
        Instr::Bass | Instr::Reese => 4,
        Instr::Pluck => 3,
        Instr::Pad => 2,
        Instr::OpenHat => 1,
        Instr::Hat | Instr::Riser | Instr::SubDrop | Instr::Crash => 0,
    }
}

/// Transition effects are never charted.
fn chartable(i: Instr) -> bool {
    !matches!(i, Instr::Riser | Instr::SubDrop | Instr::Crash)
}

fn kind_order(k: NoteKind) -> u8 {
    match k {
        NoteKind::Left => 0,
        NoteKind::Right => 1,
        NoteKind::Any => 2,
        NoteKind::Mine => 3,
    }
}

/// Order-independent integer hash (SplitMix64 finaliser).
fn hash3(seed: u64, a: u64, b: u64) -> u64 {
    let mut z = seed ^ a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b.wrapping_mul(0xD1B5_4A32_D192_ED03);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn unit(h: u64) -> f32 {
    (h >> 40) as f32 / (1u64 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_core::chart::Chart as C;

    #[test]
    fn every_song_has_a_measured_music_trim() {
        for spec in CATALOGUE {
            assert!(MUSIC_TRIM_DB.iter().any(|(id, _)| *id == spec.id), "{} has no trim (run the sim)", spec.id);
            assert!(spec.music_trim_db().abs() <= 6.0, "{}", spec.id);
        }
        assert_eq!(MUSIC_TRIM_DB.len(), CATALOGUE.len());
    }

    #[test]
    fn catalogue_lengths_match_design() {
        for spec in CATALOGUE {
            let d = Song::generate(spec).duration_secs();
            let (lo, hi) = if spec.tutorial { (60.0, 100.0) } else { (120.0, 170.0) };
            assert!(d >= lo && d <= hi, "{} lasts {d:.1}s", spec.id);
        }
    }

    #[test]
    fn catalogue_generates_valid_charts_for_every_difficulty() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            let mut prev = 0;
            for d in Difficulty::ALL {
                let c = song.chart(d);
                c.validate().unwrap_or_else(|e| panic!("{} {:?}: {e:?}", spec.id, d));
                let again = C::parse(&c.to_text()).unwrap();
                assert_eq!(again.hash(), c.hash());
                assert_eq!(again.notes, c.notes);
                song.check_chart(&again).unwrap();
                let judged = judged_count(&c);
                assert!(judged > prev, "{} {:?} not denser than previous ({judged} <= {prev})", spec.id, d);
                prev = judged;
            }
        }
    }

    #[test]
    fn the_shuffle_swings_its_eighths_and_keeps_its_beats() {
        let spec = find("moth-parade").unwrap();
        let song = Song::generate(spec);
        let beat = 60.0 / 118.0;
        for b in [0u64, 1, 77, u64::from(song.bars) * 4 + 3] {
            let at = song.tempo.tick_to_seconds(b * BEAT);
            assert!((at - b as f64 * beat).abs() < 1e-9, "beat {b} at {at}");
            assert!((song.tempo.tick_to_seconds(b * BEAT + BEAT / 2) - at - beat * 2.0 / 3.0).abs() < 1e-9, "off-beat {b}");
        }
        assert!(song.events.iter().all(|e| e.tick % (BEAT / 2) == 0), "no 16ths in a shuffle");
        assert!(spec.tempo_changes.is_empty());
    }

    #[test]
    fn the_carousel_plays_even_thirds_and_charts_them() {
        let song = Song::generate(find("tin-carousel").unwrap());
        let third = 60.0 / 124.0 / 3.0;
        assert!((f64::from(song.delay_secs()) - 2.0 * third).abs() < 1e-6, "the echo is two thirds of a beat");
        let (mut middle, mut mines) = ([0; 4], 0);
        for e in &song.events {
            let n = song.tempo.tick_to_seconds(e.tick) / third;
            assert!((n - n.round()).abs() < 1e-6, "{e:?} is off the thirds");
        }
        for d in Difficulty::ALL {
            for n in song.chart(d).notes {
                assert_ne!(n.tick % BEAT, 3 * S16, "{d:?}: {n:?}");
                if n.kind == NoteKind::Mine {
                    mines += 1;
                    continue;
                }
                // A pip sits its step in ticks after its head, so it is on a
                // third only if the burst stays inside its beat.
                if let Shape::Burst { n: pips, step, .. } = n.shape {
                    for k in 1..=u64::from(pips) {
                        let t = song.tempo.tick_to_seconds(n.tick + k * step) / third;
                        assert!((t - t.round()).abs() < 1e-6, "{d:?}: pip {k} of {} off the thirds", n.id);
                    }
                }
                middle[d as usize] += usize::from(n.tick % BEAT == S16);
            }
        }
        assert!(mines > 0);
        assert!(middle[0] == 0 && middle[2] >= 10 && middle[3] > middle[2], "middle thirds: {middle:?}");
    }

    #[test]
    fn the_courier_bass_steps_from_bar_to_bar_through_its_drops() {
        let spec = find("night-courier").unwrap();
        let song = Song::generate(spec);
        let degree = |n: u8| (0..21).find(|&d| spec.scale.note(spec.root, d) == n).expect("bass note in key");
        let bass = |b: usize| -> Vec<(u64, i32)> {
            let bar = b as u64 * BAR..(b as u64 + 1) * BAR;
            song.events.iter().filter(|e| e.instr == spec.bass && bar.contains(&e.tick)).map(|e| ((e.tick - bar.start) / S16, degree(e.note))).collect()
        };
        let (mut links, mut yelps, mut moving) = (0, 0, 0);
        for b in 0..song.bars as usize - 1 {
            if song.bar_sections[b] != Drop || song.bar_sections[b + 1] != Drop {
                continue;
            }
            let (this, next) = (bass(b), bass(b + 1));
            assert_eq!(this.iter().map(|n| n.0).collect::<Vec<_>>(), [0, 6, 10, 14], "bar {b}: {this:?}");
            // Each bar opens on its chord's root (or its octave) ...
            let root = degree(song.bar_chords[b][0]);
            assert_eq!((this[0].1 - root).rem_euclid(7), 0, "bar {b}: {this:?} over {root}");
            // ... and its last sixteenth steps into the next one.
            assert!((next[0].1 - this[3].1).abs() <= 2, "bar {b} leaps into {}: {this:?}", next[0].1);
            links += 1;
            yelps += usize::from(this[1].1 == this[0].1 + 7);
            // The reply moves off the root: no bar is one held pitch.
            moving += usize::from(this[2].1 != this[0].1);
        }
        assert!(links >= 15, "{links} drop bars");
        assert_eq!(moving, links, "every reply moves");
        // Only the last drop yelps, and on most of its bars.
        assert!(yelps >= 6 && yelps * 2 <= links + 2, "{yelps} yelps in {links} bars");
    }

    #[test]
    fn the_carousel_bass_walks_by_steps_into_every_chord_of_its_drops() {
        let spec = find("tin-carousel").unwrap();
        let song = Song::generate(spec);
        let degree = |n: u8| (0..21).find(|&d| spec.scale.note(spec.root, d) == n).expect("bass note in key");
        let bass = |b: usize| -> Vec<(u64, i32)> {
            let bar = b as u64 * BAR..(b as u64 + 1) * BAR;
            song.events.iter().filter(|e| e.instr == spec.bass && bar.contains(&e.tick)).map(|e| ((e.tick - bar.start) / S16, degree(e.note))).collect()
        };
        let (mut walks, mut octaves) = (0, 0);
        for b in 0..song.bars as usize - 1 {
            if song.bar_sections[b] != Drop || song.bar_sections[b + 1] != Drop {
                continue;
            }
            let (this, next) = (bass(b), bass(b + 1));
            // Oom on the bar's chord root, a walk of steps into the next one.
            let root = song.bar_chords[b][0];
            assert_eq!(this[0], (0, degree(root)), "bar {b}");
            let tail: Vec<i32> = this.iter().filter(|n| n.0 >= 12).map(|n| n.1).chain([next[0].1]).collect();
            assert_eq!(tail.len(), 4, "bar {b}: {this:?}");
            assert!(tail.windows(2).all(|w| (w[1] - w[0]).abs() <= 2), "bar {b} leaps: {tail:?}");
            walks += 1;
            octaves += usize::from(this.iter().any(|n| n.0 == 6 && n.1 == this[0].1 + 7));
        }
        assert_eq!(walks, 30, "two drops of sixteen bars");
        // Only the lift's second pah leaps an octave.
        assert!((10..=16).contains(&octaves), "{octaves} octave pahs");
    }

    #[test]
    fn second_wind_shifts_gear_on_its_last_drop_with_the_echo_on_the_beat() {
        let spec = find("second-wind").unwrap();
        let song = Song::generate(spec);
        let shift = song.bar_sections.iter().rposition(|s| *s == Build).unwrap() + 1;
        assert_eq!(spec.tempo_changes, &[(shift as u32, 140_000)]);
        let t = |b: usize| song.tempo.tick_to_seconds(b as u64 * BAR);
        assert!((t(shift) - t(shift - 1) - 240.0 / 105.0).abs() < 1e-9);
        assert!((t(shift + 1) - t(shift) - 240.0 / 140.0).abs() < 1e-9);
        assert!((song.delay_secs() - 60.0 / 140.0).abs() < 1e-6);
    }

    /// Notes the player is judged on: burst pips count, a Twin counts once.
    fn judged_count(c: &Chart) -> usize {
        c.notes
            .iter()
            .map(|n| 1 + usize::from(n.pips().0))
            .sum()
    }

    fn in_moment(song: &Song, tick: u64) -> bool {
        song.moment().is_some_and(|(_, t0)| (t0..t0 + moments::SPAN).contains(&tick))
    }

    #[test]
    fn shapes_follow_difficulty_rules_and_stay_playable() {
        let mut totals = [[0usize; 6]; 4]; // [holds, bursts, twins, armoured, splitters, shields] per difficulty
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            let ticks: std::collections::HashSet<u64> = song.events.iter().map(|e| e.tick).collect();
            for d in Difficulty::ALL {
                let sr = ShapeRules::for_difficulty(d);
                let c = song.chart(d);
                for m in c.notes.iter().filter(|n| n.kind == NoteKind::Mine) {
                    if let Some(n) = c.notes.iter().find(|n| n.kind != NoteKind::Mine && grazed(m, n, &c.tempo)) {
                        panic!("{} {d:?}: a wide shot at {n:?} hits mine {m:?}", spec.id);
                    }
                    if let Some(n) = c.notes.iter().find(|n| in_the_way(m, n)) {
                        panic!("{} {d:?}: mine {} in the way of {}", spec.id, m.id, n.id);
                    }
                }
                let mut holds = Vec::new();
                if d == Difficulty::Easy {
                    assert!(c.notes.iter().all(|n| n.kind == NoteKind::Any), "{}: Easy requires a specific hand", spec.id);
                }
                for n in &c.notes {
                    match n.shape {
                        Shape::Hold { dur, path, len } => {
                            totals[d as usize][0] += 1;
                            let secs = song.tempo.tick_to_seconds(n.tick + dur) - song.tempo.tick_to_seconds(n.tick);
                            let sweep: f32 = path[..usize::from(len)].windows(2).map(|w| cell_sweep_deg(w[0], w[1])).sum();
                            assert!(f64::from(sweep) <= f64::from(sr.max_hold_dps) * secs + 1e-3, "{} {d:?}: hold {} sweeps {sweep} deg in {secs} s", spec.id, n.id);
                            if len > 1 {
                                let first = f64::from(cell_sweep_deg(path[0], path[1]));
                                let limit = f64::from(figures::first_dps(d, sr.max_hold_dps));
                                assert!(first <= limit * secs / f64::from(len - 1) + 1e-3, "{} {d:?}: hold {} starts with a jerk", spec.id, n.id);
                            }
                            assert!(dur >= BEAT && dur % HOLD_TICK == 0);
                            holds.push((n.tick, n.tick + dur, n.kind));
                        }
                        Shape::Burst { n: pips, step, .. } => {
                            totals[d as usize][1] += 1;
                            assert!(pips <= sr.max_pips && sr.steps.contains(&step), "{} {d:?}", spec.id);
                            for k in 1..=u64::from(pips) {
                                for mine in c.notes.iter().filter(|m| m.kind == NoteKind::Mine) {
                                    assert!(mine.tick.abs_diff(n.tick + k * step) >= BEAT / 4, "{} {d:?}: mine {} too close to burst {} pip {k}", spec.id, mine.id, n.id);
                                }
                                assert!(ticks.contains(&(n.tick + k * step)), "{} {d:?}: pip without a sound", spec.id);
                            }
                        }
                        Shape::Twin { .. } => {
                            totals[d as usize][2] += 1;
                            let backbeat = d >= Difficulty::Hard && n.tick % BEAT == 0 && song.bar_sections.get((n.tick / BAR) as usize) == Some(&Drop);
                            assert!(n.tick % BAR == 0 || backbeat || in_moment(&song, n.tick), "{} {d:?}: twin at {}", spec.id, n.tick);
                        }
                        Shape::Armour { n: more, step } => {
                            totals[d as usize][3] += 1;
                            assert!(more <= sr.max_plates && step % (BEAT / 2) == 0, "{} {d:?}", spec.id);
                        }
                        Shape::Split { .. } => totals[d as usize][4] += 1,
                        Shape::Guard { .. } => totals[d as usize][5] += 1,
                        Shape::Tap => {}
                    }
                    let (more, step) = n.pips();
                    for k in 1..=u64::from(more) {
                        let t = n.tick + k * step;
                        assert!(ticks.contains(&t), "{} {d:?}: a shot without a sound", spec.id);
                        assert!(c.notes.iter().all(|m| m.kind != NoteKind::Mine || m.tick.abs_diff(t) >= BEAT / 4), "{} {d:?}: a mine too close to shot {k} of {}", spec.id, n.id);
                        if !matches!(n.shape, Shape::Burst { .. }) {
                            let secs = song.tempo.tick_to_seconds(t) - song.tempo.tick_to_seconds(t - step);
                            assert!(secs >= 0.26, "{} {d:?}: note {} is too fast for one hand", spec.id, n.id);
                        }
                    }
                }
                assert!(holds.len() <= sr.max_holds, "{} {d:?}", spec.id);
                for w in holds.windows(2) {
                    assert!(w[1].0 > w[0].1 + BEAT / 2, "{} {d:?}: overlapping holds", spec.id);
                }
                for &(a, e, k) in &holds {
                    for n in c.notes.iter().filter(|n| n.tick > a && n.tick <= e + BEAT / 2) {
                        assert!(k == NoteKind::Any || n.kind != k, "{} {d:?}: note {} needs the holding hand", spec.id, n.id);
                        assert!(matches!(n.shape, Shape::Tap), "{} {d:?}: shape {} inside a hold", spec.id, n.id);
                        if k == NoteKind::Any {
                            assert!(!matches!(n.kind, NoteKind::Left | NoteKind::Right), "{} {d:?}: coloured note in an any-hand hold", spec.id);
                        }
                    }
                }
            }
        }
        println!("[holds, bursts, twins, armoured, splitters, shields] {totals:?}");
        // Easy: only a few holds and armoured ones. Harder difficulties use every shape.
        assert!(totals[0][0] > 0 && totals[0][3] > 0 && [1, 2, 4, 5].iter().all(|&k| totals[0][k] == 0), "{totals:?}");
        for d in 1..4 {
            assert!(totals[d].iter().all(|&n| n > 0), "{totals:?}");
        }
    }

    #[test]
    fn holds_are_shared_between_verses_and_drops() {
        for spec in CATALOGUE.into_iter().filter(|s| !s.tutorial) {
            let song = Song::generate(spec);
            let budget = song.hold_budget(10);
            assert_eq!(budget.len(), song.bars as usize + 1);
            assert!(budget.windows(2).all(|w| w[0] <= w[1]) && budget.last() == Some(&10), "{}: {budget:?}", spec.id);
        }
        // Long notes in both: the verse must leave some for the drops.
        for id in ["glasswork", "lantern-drift", "undertow", "second-wind"] {
            let song = Song::generate(find(id).unwrap());
            for d in [Difficulty::Normal, Difficulty::Hard] {
                let c = song.chart(d);
                let count = |s: Section| {
                    let held = c.notes.iter().filter(|n| matches!(n.shape, Shape::Hold { .. }));
                    held.filter(|n| song.bar_sections.get((n.tick / BAR) as usize) == Some(&s)).count()
                };
                assert!(count(Verse) > 0 && count(Drop) >= count(Verse), "{id} {d:?}: {} in verses, {} in drops", count(Verse), count(Drop));
            }
        }
    }

    #[test]
    fn builds_grow_and_leave_their_last_beat_to_the_roll() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            let of = |b: usize| {
                let t0 = b as u64 * BAR;
                song.events.iter().filter(move |e| (t0..t0 + BAR).contains(&e.tick))
            };
            for b in (1..song.bar_sections.len()).filter(|&b| song.bar_sections[b - 1] == Build && song.bar_sections[b] == Drop) {
                let last = b - 1;
                let first = (0..b).rev().take_while(|&i| song.bar_sections[i] == Build).last().unwrap();
                let low = |e: &&SeqEvent| e.instr == Instr::Kick || e.instr == spec.bass;
                assert!(of(last).filter(low).all(|e| e.tick % BAR + e.len <= 3 * BEAT), "{} bar {last}", spec.id);
                assert!(of(last).any(|e| e.instr == Instr::Snare && e.tick % BAR >= 3 * BEAT), "{} bar {last}", spec.id);
                let top = |b: usize| of(b).filter(|e| e.instr == Instr::Pluck).map(|e| e.note).max().unwrap();
                assert!(top(last) > top(first), "{}: no climb", spec.id);
            }
        }
    }

    #[test]
    fn builds_roll_faster_and_open_up_without_changing_a_chart() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            let compiled = song.compile(48_000);
            assert!(compiled.windows(2).all(|w| w[0].frame <= w[1].frame), "{}: out of order", spec.id);
            let rolls = song.build_rolls();
            assert_eq!(compiled.len(), song.events.len() + rolls.len() + song.extras().len());
            let pads = |t: u64| {
                let at = song.tempo.tick_to_frame(t, 48_000);
                compiled.iter().find(|e| e.frame == at && e.patch == Patch::Instr(Instr::Pad)).map(|e| e.var)
            };
            for (from, to) in song.builds() {
                let want = if spec.tutorial { [1800.0; 3] } else { [600.0, 4000.0, 1800.0] };
                for (t, want) in [from, to - BAR, to].into_iter().zip(want) {
                    // Only a signature moment may silence a bar's pads.
                    let Some(var) = pads(t) else {
                        assert!(t == to - BAR && Some(to) == song.last_drop_tick(), "{}: no pads", spec.id);
                        continue;
                    };
                    assert!((synth::pad_hz(var) - want).abs() < 1.0, "{}: {}", spec.id, synth::pad_hz(var));
                }
                let within = |a: u64, b: u64| rolls.iter().filter(move |r| (a..b).contains(&r.0)).map(|r| r.1);
                assert_eq!(within(from, from + (to - from) / 2).count(), 0);
                if !spec.tutorial {
                    let v: Vec<f32> = within(from, to).collect();
                    assert!(!v.is_empty() && v.windows(2).all(|w| w[0] < w[1]), "{}", spec.id);
                }
            }
            let last = song.last_drop_tick().unwrap();
            if let Some((m, t0)) = moments::of(spec.id).zip(moment_tick(&song.bar_sections)) {
                assert!(rolls.iter().filter(|r| (t0..last).contains(&r.0)).all(|r| !m.silent(r.0 - t0)), "{}", spec.id);
            }
        }
    }

    #[test]
    fn breaks_are_calmer_than_drops() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            for d in [Difficulty::Normal, Difficulty::Hard] {
                let c = song.chart(d);
                let per_bar = |s: Section| {
                    let bars = song.bar_sections.iter().filter(|&&x| x == s).count();
                    let at = |n: &&Note| n.kind != NoteKind::Mine && song.bar_sections.get((n.tick / BAR) as usize) == Some(&s);
                    let shots: usize = c.notes.iter().filter(at).map(|n| 1 + usize::from(n.pips().0)).sum();
                    shots as f32 / bars as f32
                };
                assert!(per_bar(Break) < per_bar(Drop), "{} {d:?}: {} in breaks, {} in drops", spec.id, per_bar(Break), per_bar(Drop));
            }
        }
    }

    #[test]
    fn generation_is_deterministic() {
        let a = Song::generate(CATALOGUE[2]);
        let b = Song::generate(CATALOGUE[2]);
        assert_eq!(a.events, b.events);
        assert_eq!(a.chart(Difficulty::Expert).to_text(), b.chart(Difficulty::Expert).to_text());
    }

    /// Notes of the drop starting at bar `b`, from its start, with the place,
    /// colour and shape a player would recognise (mirrored counts as the same).
    fn drop_figures(song: &Song, c: &Chart, b: usize) -> Vec<(u64, i32, i32, u8)> {
        let end = (b..song.bar_sections.len()).find(|&x| song.bar_sections[x] != Section::Drop).unwrap_or(song.bar_sections.len());
        let t0 = b as u64 * BAR;
        let shape = |s: &Shape| match s {
            Shape::Tap => 0,
            Shape::Hold { .. } => 1,
            Shape::Burst { .. } => 2,
            _ => 3,
        };
        let real = c.notes.iter().filter(|n| n.kind != NoteKind::Mine && (t0..end as u64 * BAR).contains(&n.tick));
        real.map(|n| (n.tick - t0, (i32::from(n.col) - 3).abs(), (n.row * 2.0) as i32, shape(&n.shape))).collect()
    }

    #[test]
    fn the_last_drop_is_not_the_first_again_and_easy_drops_lift() {
        let mut misses = Vec::new();
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            let first = song.bar_sections.iter().position(|&s| s == Section::Drop).unwrap();
            for d in Difficulty::ALL {
                let c = song.chart(d);
                if !song.finale_bars().is_empty() {
                    let (a, b) = (drop_figures(&song, &c, first), drop_figures(&song, &c, song.finale_bars().start));
                    let same = b.iter().filter(|n| a.contains(n)).count() as f32 / b.len() as f32;
                    println!("{} {d:?}: {:.0}% of the last drop as in the first, {} and {} notes", spec.id, same * 100.0, a.len(), b.len());
                    if same > 0.6 {
                        misses.push(format!("{} {d:?} repeats {same}", spec.id));
                    }
                }
                if d == Difficulty::Easy && song.bar_sections.contains(&Section::Verse) {
                    let rate = |s: Section| {
                        let bars = song.bar_sections.iter().filter(|&&x| x == s).count();
                        c.notes.iter().filter(|n| song.bar_sections.get((n.tick / BAR) as usize) == Some(&s)).count() as f32 / bars as f32
                    };
                    println!("{}: per bar, verse {:.2}, drop {:.2}", spec.id, rate(Section::Verse), rate(Section::Drop));
                    if rate(Section::Drop) < 1.2 * rate(Section::Verse) {
                        misses.push(format!("{} Easy drop is flat", spec.id));
                    }
                }
            }
        }
        assert!(misses.is_empty(), "{misses:#?}");
    }

    #[test]
    fn every_drop_has_a_long_note_from_normal_on() {
        for spec in CATALOGUE.into_iter().filter(|s| !s.tutorial) {
            let song = Song::generate(spec);
            for d in [Difficulty::Normal, Difficulty::Hard, Difficulty::Expert] {
                let c = song.chart(d);
                let mut bar = 0;
                for run in song.bar_sections.chunk_by(|a, b| a == b) {
                    let ticks = bar * BAR..(bar + run.len() as u64) * BAR;
                    bar += run.len() as u64;
                    let held = c.notes.iter().any(|n| matches!(n.shape, Shape::Hold { .. }) && ticks.contains(&n.tick));
                    assert!(run[0] != Drop || held, "{} {d:?}: none in the drop from bar {}", spec.id, ticks.start / BAR);
                }
            }
        }
    }

    /// Whether two hands can take every shot, each half of a twin with its own
    /// hand, coloured shots with theirs and the rest with whichever can: no
    /// hand turns more than `max_deg` or fires twice within `min_secs`.
    /// Otherwise the first shot neither hand gets to.
    fn two_hands_reach(notes: &[Note], tempo: &TempoMap, max_deg: f32, min_secs: f64) -> Result<(), Note> {
        // (hand, first tick, first cell, last tick, last cell, note)
        let mut shots = Vec::new();
        for n in notes {
            let hand = match n.kind {
                NoteKind::Left => Some(0),
                NoteKind::Right => Some(1),
                _ => None,
            };
            let at = n.pip_cell(0);
            match n.shape {
                Shape::Twin { col2, row2 } => {
                    let right = (f32::from(col2), row2);
                    shots.push((Some(0), n.tick, at, n.tick, at, *n));
                    shots.push((Some(1), n.tick, right, n.tick, right, *n));
                }
                Shape::Hold { path, len, .. } => shots.push((hand, n.tick, at, n.end_tick(), path[usize::from(len) - 1], *n)),
                _ => {
                    let (more, step) = n.pips();
                    for k in 0..=more {
                        let (t, cell) = (n.tick + u64::from(k) * step, n.pip_cell(k));
                        shots.push((hand, t, cell, t, cell, *n));
                    }
                }
            }
        }
        shots.sort_by_key(|s| s.1);
        // Every pair of last shots the hands can have had so far.
        let mut states: BTreeSet<[Option<usize>; 2]> = BTreeSet::from([[None; 2]]);
        for (i, shot) in shots.iter().enumerate() {
            let mut next = BTreeSet::new();
            for state in &states {
                for h in [0, 1].into_iter().filter(|&h| shot.0.map_or(true, |own| own == h)) {
                    let reach = state[h].map_or(true, |j| {
                        let last = &shots[j];
                        let secs = tempo.tick_to_seconds(shot.1) - tempo.tick_to_seconds(last.3);
                        secs >= min_secs && cell_sweep_deg(last.4, shot.2) <= max_deg
                    });
                    if reach {
                        let mut s = *state;
                        s[h] = Some(i);
                        next.insert(s);
                    }
                }
            }
            if next.is_empty() {
                return Err(shot.5);
            }
            states = next;
        }
        Ok(())
    }

    #[test]
    fn the_reach_check_gives_twins_and_neutral_shots_to_real_hands() {
        let tempo = TempoMap::constant(120_000);
        let tap = |tick, kind, col| Note::tap(0, tick, kind, col, 2.0);
        let twin = |tick, a, b| Note { shape: Shape::Twin { col2: b, row2: 2.0 }, ..tap(tick, NoteKind::Any, a) };
        let ok = |notes: &[Note]| two_hands_reach(notes, &tempo, 36.0, 0.26).is_ok();
        assert!(ok(&[twin(0, 1, 5), twin(BEAT, 2, 4)]));
        assert!(!ok(&[twin(0, 0, 5), twin(BEAT, 4, 5)]), "the left half turns too far");
        assert!(!ok(&[twin(0, 1, 2), twin(BEAT, 1, 6)]), "the right half turns too far");
        assert!(!ok(&[twin(0, 1, 5), twin(BEAT / 2 - 10, 1, 5)]), "too soon for both");
        // Neutral shots alternate where one hand could not take them all.
        let run = |n: u64| (0..n).map(|k| tap(k * BEAT / 4, NoteKind::Any, 3)).collect::<Vec<_>>();
        assert!(!ok(&run(3)), "three 16ths are too many for two hands");
        assert!(ok(&[tap(0, NoteKind::Any, 3), tap(BEAT / 4, NoteKind::Any, 3), tap(BEAT * 3 / 4, NoteKind::Any, 3)]));
        assert!(!ok(&[tap(0, NoteKind::Left, 3), tap(BEAT / 4, NoteKind::Left, 3)]));
    }

    /// Two bars of its own for every song, with the lead on every shot and the
    /// hands given the time other charts give them.
    #[test]
    fn every_song_has_its_own_moment_before_the_last_drop() {
        let mut late = Vec::new();
        let mut seen: Vec<Vec<(u64, u8, i32)>> = Vec::new();
        assert!(Song::generate(CATALOGUE[0]).moment().is_none(), "the tutorial's song keeps to its lessons");
        for spec in CATALOGUE.into_iter().filter(|s| !s.tutorial) {
            let song = Song::generate(spec);
            let (_, t0) = song.moment().expect(spec.id);
            assert_eq!(t0 + moments::SPAN, song.last_drop_tick().unwrap());
            let lead: BTreeSet<u64> = song.events.iter().filter(|e| e.instr == spec.lead).map(|e| e.tick).collect();
            for d in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard, Difficulty::Expert] {
                let c = song.chart(d);
                let notes: Vec<&Note> = c.notes.iter().filter(|n| (t0..t0 + moments::SPAN).contains(&n.tick)).collect();
                let tag = format!("{} {d:?}", spec.id);
                assert!(notes.len() >= 3, "{tag}: {notes:?}");
                for n in &notes {
                    assert!(n.kind != NoteKind::Mine && spec.feel.has_step(n.tick % BAR / S16), "{tag}: {n:?}");
                    let (more, step) = n.pips();
                    for k in 0..=more {
                        let (col, row) = n.pip_cell(k);
                        assert!((0.0..=6.0).contains(&col) && (1.0..=4.0).contains(&row), "{tag}: {n:?} leaves the grid");
                        assert!(lead.contains(&(n.tick + u64::from(k) * step)), "{tag}: {n:?} without the lead");
                    }
                    assert!(n.end_tick() + BEAT / 2 <= t0 + moments::SPAN, "{tag}: {n:?} runs into the drop");
                }
                // Through to the first shot of the drop itself (the rest of it
                // follows the drop's own rules).
                let drop = c.notes.iter().filter(|n| n.tick >= t0 + moments::SPAN && n.kind != NoteKind::Mine);
                let opening = drop.clone().map(|n| n.tick).min();
                let opening = drop.filter(|n| Some(n.tick) == opening).map(|n| match n.shape {
                    Shape::Twin { .. } => *n,
                    _ => Note { shape: Shape::Tap, ..*n },
                });
                let with_drop: Vec<Note> = notes.iter().map(|n| **n).chain(opening).collect();
                if let Err(stuck) = two_hands_reach(&with_drop, &song.tempo, Rules::for_difficulty(d).max_jump, 0.26) {
                    late.push(format!("{tag}: no hand gets to {stuck:?}"));
                }
                if d == Difficulty::Hard {
                    let figure = notes.iter().map(|n| (n.tick - t0, n.col, (n.row * 2.0) as i32)).collect();
                    assert!(!seen.contains(&figure), "{tag}: heard before");
                    seen.push(figure);
                }
            }
        }
        assert!(late.is_empty(), "{late:#?}");
    }

    #[test]
    fn hands_cross_on_hard_and_expert_only_and_nobody_is_thrown_about() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            for d in Difficulty::ALL {
                let c = song.chart(d);
                let m = figures::moves(&c.notes, &c.tempo);
                let tag = format!("{} {d:?}: {m:?}", spec.id);
                assert_eq!(m.crossed > 0, d >= Difficulty::Hard, "{tag}");
                assert!(m.crossed * 4 <= c.notes.len(), "too many crossovers: {tag}");
                assert_eq!(m.jerks, 0, "{tag}");
                assert!(m.row <= 0.5, "{tag}");
                assert!(m.turn >= 12.0, "nobody has to turn: {tag}");
                // A crossover names its hand, and no beam is in its way.
                let held = |t: u64| c.notes.iter().any(|h| matches!(h.shape, Shape::Hold { .. }) && h.tick <= t && t <= h.end_tick());
                let far = |n: &&Note| (n.kind == NoteKind::Left && n.col > 3) || (n.kind == NoteKind::Right && n.col < 3);
                assert!(!c.notes.iter().filter(far).any(|n| held(n.tick)), "{tag}");
            }
        }
    }

    #[test]
    fn long_notes_are_in_every_song_and_bend() {
        let (mut bent, mut charts) = (0, 0);
        for spec in CATALOGUE.into_iter().filter(|s| !s.tutorial) {
            let song = Song::generate(spec);
            for d in Difficulty::ALL {
                let c = song.chart(d);
                let lens: Vec<u8> = c.notes.iter().filter_map(|n| if let Shape::Hold { len, .. } = n.shape { Some(len) } else { None }).collect();
                assert!(lens.len() >= ShapeRules::for_difficulty(d).min_holds, "{} {d:?}: {lens:?}", spec.id);
                if d >= Difficulty::Hard {
                    assert!(lens.iter().any(|&l| l > 1), "{} {d:?}: none moves: {lens:?}", spec.id);
                    charts += 1;
                    bent += usize::from(lens.iter().any(|&l| l > 2));
                }
            }
        }
        println!("{bent} of {charts} Hard and Expert charts have a beam with a bend");
        assert!(bent * 4 >= charts * 3, "{bent} of {charts}");
    }

    #[test]
    fn the_first_of_each_kind_comes_alone_on_easy_and_normal() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            for d in [Difficulty::Easy, Difficulty::Normal] {
                let c = song.chart(d);
                for t in figures::firsts(&c.notes) {
                    let n = c.notes.iter().find(|n| n.tick == t).unwrap();
                    let near = c.notes.iter().filter(|m| m.id != n.id && m.shape == Shape::Tap);
                    assert!(near.clone().all(|m| m.tick + figures::ALONE <= t || m.tick >= n.end_tick() + figures::ALONE), "{} {d:?}: {n:?}", spec.id);
                }
            }
        }
    }

    #[test]
    fn every_note_lands_on_a_sound() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            let ticks: std::collections::HashSet<u64> = song.events.iter().map(|e| e.tick).collect();
            for d in Difficulty::ALL {
                for n in song.chart(d).notes.iter().filter(|n| n.kind != NoteKind::Mine) {
                    assert!(ticks.contains(&n.tick), "{} {d:?} note {} at {} has no sound", spec.id, n.id, n.tick);
                }
            }
        }
    }

    #[test]
    fn spacing_density_and_colour_rules_hold() {
        let mut total_mines = [0usize; 4];
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            for d in Difficulty::ALL {
                let r = Rules::for_difficulty(d);
                let c = song.chart(d);
                let real: Vec<&Note> = c.notes.iter().filter(|n| n.kind != NoteKind::Mine).collect();
                for w in real.windows(2) {
                    assert!(w[1].tick - w[0].tick >= r.any_gap, "{} {d:?}: any-hand gap at {}", spec.id, w[1].tick);
                }
                for kind in [NoteKind::Left, NoteKind::Right] {
                    let same: Vec<u64> = real.iter().filter(|n| n.kind == kind).map(|n| n.tick).collect();
                    assert!(same.windows(2).all(|w| w[1] - w[0] >= r.hand_gap), "{} {d:?}: same-hand gap", spec.id);
                }
                let secs: Vec<f64> = real.iter().map(|n| c.tempo.tick_to_seconds(n.tick)).collect();
                let through: Vec<(u32, u32)> = song.places().iter().map(|p| p.through).collect();
                let mut lo = 0;
                for hi in 0..secs.len() {
                    while secs[hi] - secs[lo] >= 2.0 {
                        lo += 1;
                    }
                    // A window inside one section has that section's cap.
                    let sec = |n: &Note| song.bar_sections.get((n.tick / BAR) as usize).copied().unwrap_or(Outro);
                    let cap = if (lo..=hi).all(|i| sec(real[i]) == sec(real[hi])) { r.cap_at(sec(real[hi]), through[(real[hi].tick / BAR) as usize]) } else { r.per_2s };
                    let cap = if in_moment(&song, real[hi].tick) { r.per_2s } else { cap };
                    assert!(hi - lo + 1 <= cap, "{} {d:?}: density at {:.2}s", spec.id, secs[hi]);
                    assert!(hi == 0 || secs[hi] - secs[hi - 1] >= r.any_secs - 1e-6, "{} {d:?}: too quick at {:.2}s", spec.id, secs[hi]);
                }
                // Share over single enemies: twins and mixed bursts are hand-neutral by design.
                let taps: Vec<&&Note> = real.iter().filter(|n| !matches!(n.shape, Shape::Twin { .. } | Shape::Burst { .. } | Shape::Hold { .. })).collect();
                let coloured = taps.iter().filter(|n| n.kind != NoteKind::Any).count() as f32 / taps.len() as f32;
                assert!((coloured - r.coloured).abs() < 0.2, "{} {d:?}: coloured share {coloured}", spec.id);
                let mines = c.notes.len() - real.len();
                if r.mine_chance == 0.0 {
                    assert_eq!(mines, 0, "{} {d:?}", spec.id);
                } else {
                    total_mines[d as usize] += mines;
                }
            }
        }
        assert!(total_mines[2] > 0 && total_mines[3] > total_mines[2], "mines: {total_mines:?}");
    }

    #[test]
    fn hooks_fit_their_chords_and_every_song_has_its_own() {
        let tones = |d: i32| [0, 2, 4].map(|k| (d + k).rem_euclid(7));
        for spec in CATALOGUE {
            let st = spec.style;
            // No diminished triad in either progression.
            for d in st.chords.into_iter().chain(st.verse) {
                let [r, _, f] = [0, 2, 4].map(|k| spec.scale.note(spec.root, d + k));
                assert_eq!(f - r, 7, "{}: degree {d} has no perfect fifth", spec.id);
            }
            for (bar, (notes, chord)) in st.hook.0.iter().zip(st.chords).enumerate() {
                // Bars open on a chord tone; notes never overlap or leave the bar.
                assert!(notes[0].0 == 0 && tones(chord).contains(&notes[0].1.rem_euclid(7)), "{} bar {bar}", spec.id);
                assert!(notes.windows(2).all(|w| w[0].0 + w[0].2 <= w[1].0), "{} bar {bar}", spec.id);
                assert!(notes.iter().all(|n| n.0 + n.2 <= 16 && (-2..=9).contains(&n.1)), "{} bar {bar}", spec.id);
            }
            let hook = || st.hook.0.iter().flat_map(|b| b.iter()).map(|n| n.1);
            let (lo, hi) = (hook().min().unwrap(), hook().max().unwrap());
            for (bar, (notes, chord)) in st.tune.0.iter().zip(st.verse).enumerate() {
                // Both halves of a verse bar rest on the chord, inside the hook's range.
                assert_eq!(notes[0].0, 0, "{} verse bar {bar}", spec.id);
                assert!(notes.iter().all(|n| n.0 % 8 != 0 || tones(chord).contains(&n.1.rem_euclid(7))), "{} verse bar {bar}", spec.id);
                assert!(notes.iter().all(|n| (lo..=hi).contains(&n.1)), "{} verse bar {bar}", spec.id);
            }
            let fits = |d: i32| (-3..3).any(|o| (lo..=hi).contains(&(d + 7 * o)));
            assert!(st.chords.iter().all(|c| st.intro.iter().all(|n| fits(c + n.1))), "{}: no octave for the intro", spec.id);
            assert_eq!(st.hook.span(), (lo, hi), "{}", spec.id);
            assert!(st.intro.iter().chain(st.build_bass).all(|n| [0, 2, 4].contains(&n.1.rem_euclid(7))), "{}: off the chord", spec.id);
            assert!(st.pulse.iter().chain(st.roll).all(|&s| s < 16 && spec.feel.has_step(s)), "{}", spec.id);
            assert!(st.climb.iter().all(|n| n.0 + n.2 <= 16 && n.1 < 3 && spec.feel.has_step(u64::from(n.0))), "{}", spec.id);
            for line in st.tune.0.into_iter().chain([st.bass, st.verse_bass, st.rest, st.intro, st.build_bass]) {
                assert!(line.windows(2).all(|w| w[0].0 + w[0].2 <= w[1].0), "{} {line:?}", spec.id);
                assert!(line.iter().all(|n| n.0 + n.2 <= 16 && spec.feel.has_step(u64::from(n.0))), "{} {line:?}", spec.id);
            }
        }
        for (i, a) in CATALOGUE.iter().enumerate() {
            for b in &CATALOGUE[i + 1..] {
                assert_ne!(a.style.bass, b.style.bass, "{} / {}", a.id, b.id);
                assert_ne!(a.style.verse_bass, b.style.verse_bass, "{} / {}", a.id, b.id);
                assert_ne!(a.style.rest, b.style.rest, "{} / {}", a.id, b.id);
                assert_ne!(a.style.intro, b.style.intro, "{} / {}", a.id, b.id);
                assert_ne!(a.style.build_bass, b.style.build_bass, "{} / {}", a.id, b.id);
                assert_ne!(a.style.climb, b.style.climb, "{} / {}", a.id, b.id);
                assert_ne!(a.style.roll, b.style.roll, "{} / {}", a.id, b.id);
                assert_ne!(a.style.tune.0, b.style.tune.0, "{} / {}", a.id, b.id);
                assert_ne!(a.style.hook.0, b.style.hook.0, "{} / {}", a.id, b.id);
                assert_ne!((a.style.chords, a.scale), (b.style.chords, b.scale), "{} / {}", a.id, b.id);
            }
        }
    }

    #[test]
    fn all_pitched_events_stay_in_the_key_and_the_last_drop_lifts() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            let scale: Vec<u8> = (0..7).map(|d| spec.scale.note(spec.root, d) % 12).collect();
            for e in song.events.iter().filter(|e| e.note != 0) {
                assert!(scale.contains(&(e.note % 12)), "{}: {e:?}", spec.id);
            }
            // Events per bar of the first and last drops.
            let mut drops: Vec<(u32, u32)> = Vec::new();
            for (b, s) in song.bar_sections.iter().enumerate().filter(|(_, s)| **s == Drop) {
                let _ = s;
                match drops.last_mut() {
                    Some(d) if d.1 == b as u32 => d.1 += 1,
                    _ => drops.push((b as u32, b as u32 + 1)),
                }
            }
            let density = |&(a, b): &(u32, u32)| {
                let n = song.events.iter().filter(|e| (u64::from(a) * BAR..u64::from(b) * BAR).contains(&e.tick)).count();
                n as f32 / (b - a) as f32
            };
            assert!(density(drops.last().unwrap()) > density(&drops[0]), "{}", spec.id);
        }
    }

    #[test]
    fn hits_ring_in_the_songs_key_and_follow_its_melody() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            let notes = song.hit_notes(48_000);
            let scale: Vec<u8> = (0..7).map(|d| spec.scale.note(spec.root, d) % 12).collect();
            let mut on_melody = 0;
            for d in Difficulty::ALL {
                for n in song.chart(d).notes {
                    let hit = notes.at(song.tempo.tick_to_frame(n.tick, 48_000)).expect("a pitch for every note");
                    assert!(HitNotes::RANGE.contains(&hit) && scale.contains(&((hit - song.key_lift_at(n.tick)) % 12)), "{} {d:?} tick {}: {hit}", spec.id, n.tick);
                    let mut lead = song.events.iter().filter(|e| e.tick == n.tick && e.instr == spec.lead).peekable();
                    if lead.peek().is_some() {
                        assert!(lead.any(|e| (e.note + song.key_lift_at(e.tick)) % 12 == hit % 12), "{} tick {}: not the lead's note", spec.id, n.tick);
                        on_melody += 1;
                    }
                }
            }
            assert!(on_melody > 50, "{}: {on_melody} targets on the lead", spec.id);
            assert_eq!(notes.at(-48_000), None, "{}: nothing before the song", spec.id);
        }
    }

    #[test]
    fn the_key_climbs_at_the_last_drop_and_charts_do_not_notice() {
        let climbing = CATALOGUE.iter().filter(|s| s.key_lift > 0).count();
        assert!((4..=8).contains(&climbing), "{climbing} songs: a treat, not a habit");
        assert_eq!(CATALOGUE[0].key_lift, 0, "the tutorial stays put");
        for spec in CATALOGUE {
            let (song, flat) = (Song::generate(spec), Song::generate(SongSpec { key_lift: 0, ..spec }));
            for d in Difficulty::ALL {
                assert_eq!(song.chart(d).hash(), flat.chart(d).hash(), "{} {}", spec.id, d.name());
            }
            let drop = song.last_drop_tick().unwrap();
            let bar = (drop / BAR) as usize;
            assert!(song.bar_sections[bar] == Drop && song.bar_sections[bar - 1] != Drop, "{}", spec.id);
            let at = song.tempo.tick_to_frame(drop, 48_000);
            let ratio = 2f32.powf(f32::from(spec.key_lift) / 12.0);
            for (a, b) in song.compile(48_000).iter().zip(flat.compile(48_000)) {
                // Kit numbers and unpitched voices sit below any note.
                let want = if a.frame >= at && b.freq > 20.0 { b.freq * ratio } else { b.freq };
                assert!((a.freq - want).abs() <= want * 1e-4, "{} {a:?}", spec.id);
            }
            // The chimes' root climbs with it and keeps the chord's colour.
            let (notes, key) = (song.hit_notes(48_000), crate::SfxCmd::milestone_key(spec.id));
            assert_eq!(notes.key_at(key, at - 1), key, "{}", spec.id);
            let up = notes.key_at(key, at);
            assert_eq!(up & !15, key & !15);
            assert_eq!(up & 15, u32::from((spec.root + spec.key_lift) % 12), "{}", spec.id);
        }
    }

    #[test]
    fn click_track_matches_calibration_session() {
        let s = pulsefire_core::calibration::TapSession::audio(48_000, 9_600);
        let clicks = click_track(9_600, s.period_frames(), pulsefire_core::calibration::TAP_CLICKS, 4);
        assert!(clicks.iter().map(|c| c.frame).eq(s.stimuli()));
        assert_eq!(clicks.iter().filter(|c| c.var > 0.5).count(), 6);
    }

    #[test]
    fn compiled_frames_are_ordered_and_exact() {
        let song = Song::generate(find("parallax-engine").unwrap());
        let ev = song.compile(48_000);
        assert!(ev.windows(2).all(|w| w[0].frame <= w[1].frame));
        // Bar 40 at 160 BPM: 40 * 4 * 60 / 160 s.
        assert_eq!(song.tempo.tick_to_frame(40 * BAR, 48_000), 40 * 4 * 60 * 48_000 / 160);
    }
}
