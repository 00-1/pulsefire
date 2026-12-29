//! Staged First Light tutorial (GAME_DESIGN §7 "Tutorial flow"), taught by
//! doing: each stage is a short hand-built chart of one note type, played
//! over a long First Light practice track. A stage repeats until passed,
//! at most [`MAX_TRIES`] times, then shows an example so nobody gets stuck.
//! The last stage is a scored mixed run that cannot fail.
//!
//! On screen there is only a one-word stage label (hand colours for L/R), a
//! row of progress pips and a short account of the last try.
//!
//! Platform-free: the host asks for the current stage's chart at a bar
//! boundary, plays it with the normal judge, and reports the score when the
//! attempt is over.

use pulsefire_audio::song::{Section, SongSpec, CATALOGUE};
use pulsefire_core::chart::{Chart, Difficulty, Hand, NoteKind, Shape, MAX_PATH};
use pulsefire_core::geom::{v3, Vec3};
use pulsefire_core::judge::Judge;
use pulsefire_core::obstacle::{Kind, Obstacle};
use pulsefire_core::score::ScoreState;
use pulsefire_core::tempo::PPQ;
use pulsefire_core::{Note, TempoMap};

use crate::ui::{text_quads, Align, Label, PanelPose, Quad};

const BEAT: u64 = PPQ as u64;
pub const BAR: u64 = 4 * BEAT;
/// Tries per stage before moving on regardless.
pub const MAX_TRIES: u8 = 3;
/// How long the verdict stays up, seconds.
pub const FLASH_SECS: f64 = 1.6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Pulse targets, either hand.
    Pulse,
    /// Hand colours: left-only and right-only targets.
    Colours,
    Holds,
    Twins,
    Bursts,
    /// Armoured, splitting and shielded targets.
    Tough,
    Mines,
    /// Walls to lean from and a beam to duck. Left out with OBSTACLES off.
    Dodge,
    /// Shots coming at the player, to shoot down. Left out with OBSTACLES off.
    Slug,
    /// Starts with a full charge: spend it with A or X, then shoot for
    /// double ([`overdrive`]).
    Overdrive,
    /// Scored mixed run, cannot fail.
    Mix,
}

/// What a stage shows before the player tries it (GAME_DESIGN §7: teach by
/// demonstration). Drawing and sound only: never judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Demo {
    /// The first left-only and first right-only target of each attempt take
    /// a ghost shot from the wrong blaster that passes through and fizzles.
    WrongHand,
    /// A ghost bead runs each approaching hold's path at the hold's pace,
    /// reaching the head exactly when the hold starts.
    HoldPath,
    /// A ghost shot from each blaster reaches its half of the first twins,
    /// both on the beat.
    TwinGhost,
    /// A ghost bead crosses the pips of each coming burst at their pace.
    BurstSweep,
    /// Show every pull on the first suit, splitter and guard.
    ToughShots,
    /// The first mine takes a ghost shot that fizzles with an X.
    MineShot,
    /// Ghost shots meet the first slug until the player brings it down.
    SlugShot,
}

pub const STAGES: [Stage; 11] = [
    Stage::Pulse,
    Stage::Colours,
    Stage::Holds,
    Stage::Twins,
    Stage::Bursts,
    Stage::Tough,
    Stage::Mines,
    Stage::Dodge,
    Stage::Slug,
    Stage::Overdrive,
    Stage::Mix,
];

/// The first launch teaches what Easy charts use. [`LATER`] comes just
/// before the first chart that needs it.
/// Its TOUGH has armour only; splitters and shields come later.
pub const FIRST: [Stage; 5] = [Stage::Pulse, Stage::Holds, Stage::Tough, Stage::Dodge, Stage::Mix];
/// In the order they are taught.
pub const LATER: [Stage; 7] = [Stage::Colours, Stage::Twins, Stage::Bursts, Stage::Tough, Stage::Mines, Stage::Slug, Stage::Overdrive];

/// A set of [`LATER`] stages as `Profile::untaught` keeps it: bit n is
/// `LATER[n]`. Saved, so only ever append to `LATER`.
pub fn later_bits(stages: impl IntoIterator<Item = Stage>) -> u8 {
    stages.into_iter().filter_map(|s| LATER.iter().position(|&l| l == s)).fold(0, |m, i| m | 1 << i)
}

/// The [`LATER`] stages `chart`'s notes take for granted. Slugs are not among
/// them: the run's obstacles say whether any come.
pub fn needs(chart: &Chart) -> u8 {
    overdrive::needs(chart) | later_bits(chart.notes.iter().flat_map(|n| {
        let hand = matches!(n.kind, NoteKind::Left | NoteKind::Right).then_some(Stage::Colours);
        let kind = match (n.kind, n.shape) {
            (NoteKind::Mine, _) => Some(Stage::Mines),
            (_, Shape::Twin { .. }) => Some(Stage::Twins),
            (_, Shape::Burst { .. }) => Some(Stage::Bursts),
            // Armour is in the first lessons.
            (_, Shape::Split { .. } | Shape::Guard { .. }) => Some(Stage::Tough),
            _ => None,
        };
        [hand, kind].into_iter().flatten()
    }))
}

impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Stage::Pulse => "ON BEAT",
            Stage::Colours => "L  R",
            Stage::Holds => "HOLD",
            Stage::Twins => "TOGETHER",
            Stage::Bursts => "BURST",
            Stage::Tough => "TOUGH",
            Stage::Mines => "MINE",
            Stage::Dodge => "DODGE",
            Stage::Slug => "SLUG",
            Stage::Overdrive => "OVERDRIVE",
            Stage::Mix => "MIX",
        }
    }

    pub fn demo(self) -> Option<Demo> {
        match self {
            Stage::Colours => Some(Demo::WrongHand),
            Stage::Holds => Some(Demo::HoldPath),
            Stage::Twins => Some(Demo::TwinGhost),
            Stage::Bursts => Some(Demo::BurstSweep),
            Stage::Tough => Some(Demo::ToughShots),
            Stage::Mines => Some(Demo::MineShot),
            Stage::Slug => Some(Demo::SlugShot),
            _ => None,
        }
    }

    /// Bars of targets in one attempt.
    pub fn bars(self) -> u64 {
        if self == Stage::Mix {
            12
        } else {
            4
        }
    }
}

// Practice track: First Light's sound, long enough for the worst case
// (ten stages x three tries plus the mixed run, with gaps).
const PRACTICE: &[(Section, u32)] = &[
    (Section::Intro, 2),
    (Section::Build, 2),
    (Section::Verse, 8),
    (Section::Drop, 8),
    (Section::Verse, 8),
    (Section::Drop, 8),
    (Section::Break, 4),
    (Section::Build, 4),
    (Section::Drop, 8),
    (Section::Verse, 8),
    (Section::Drop, 8),
    (Section::Break, 4),
    (Section::Build, 4),
    (Section::Drop, 8),
    (Section::Verse, 8),
    (Section::Drop, 8),
    (Section::Drop, 8),
    (Section::Break, 4),
    (Section::Drop, 8),
    (Section::Drop, 8),
    (Section::Verse, 4),
    (Section::Drop, 8),
    (Section::Verse, 8),
    (Section::Drop, 8),
    (Section::Break, 4),
    (Section::Verse, 8),
    (Section::Drop, 8),
    (Section::Break, 4),
    (Section::Build, 2),
    (Section::Drop, 8),
    (Section::Verse, 8),
    (Section::Outro, 4),
];

/// The tutorial's music: First Light's voices and tempo, 202 bars long.
pub fn practice_spec() -> SongSpec {
    let tut = CATALOGUE.iter().find(|s| s.tutorial).copied().unwrap_or(CATALOGUE[0]);
    SongSpec { id: "first-light-practice", sections: PRACTICE, ..tut }
}

/// Bars in the practice track.
pub fn practice_bars() -> u64 {
    PRACTICE.iter().map(|&(_, n)| u64::from(n)).sum()
}

struct Draft {
    notes: Vec<Note>,
    t0: u64,
}

impl Draft {
    fn at(&self, beats: f32) -> u64 {
        self.t0 + (beats * BEAT as f32) as u64
    }
    fn id(&self) -> u32 {
        self.notes.len() as u32 + 1
    }
    fn tap(&mut self, beat: f32, kind: NoteKind, col: u8, row: f32) {
        let n = Note::tap(self.id(), self.at(beat), kind, col, row);
        self.notes.push(n);
    }
    fn twin(&mut self, beat: f32, l: (u8, f32), r: (u8, f32)) {
        let n = Note { shape: Shape::Twin { col2: r.0, row2: r.1 }, ..Note::tap(self.id(), self.at(beat), NoteKind::Any, l.0, l.1) };
        self.notes.push(n);
    }
    fn hold(&mut self, beat: f32, kind: NoteKind, beats: f32, cells: &[(f32, f32)]) {
        let mut path = [(0.0, 0.0); MAX_PATH];
        path[..cells.len()].copy_from_slice(cells);
        let shape = Shape::Hold { dur: (beats * BEAT as f32) as u64, path, len: cells.len() as u8 };
        let n = Note { shape, ..Note::tap(self.id(), self.at(beat), kind, cells[0].0 as u8, cells[0].1) };
        self.notes.push(n);
    }
    fn shaped(&mut self, beat: f32, col: u8, row: f32, shape: Shape) {
        let note = Note { shape, ..Note::tap(self.id(), self.at(beat), NoteKind::Any, col, row) };
        self.notes.push(note);
    }
    fn burst(&mut self, beat: f32, col: u8, row: f32, n: u8, step: u64, dir: (f32, f32)) {
        let shape = Shape::Burst { n, step, dir };
        let note = Note { shape, ..Note::tap(self.id(), self.at(beat), NoteKind::Any, col, row) };
        self.notes.push(note);
    }
}

/// Notes of one attempt of `stage`, starting on the downbeat of `start_bar`.
pub fn stage_notes(stage: Stage, start_bar: u64) -> Vec<Note> {
    attempt_notes(stage, start_bar, HoldDrill::Intro, false)
}

#[derive(Clone, Copy, Debug)]
enum HoldDrill {
    Intro,
    Sustain,
    Turn,
}

fn attempt_notes(stage: Stage, start_bar: u64, drill: HoldDrill, one_hand: bool) -> Vec<Note> {
    use NoteKind::{Any, Left as L, Mine as M, Right as R};
    let mut d = Draft { notes: Vec::with_capacity(32), t0: start_bar * BAR };
    match stage {
        Stage::Pulse => {
            let cells = [(3, 2.0), (2, 2.0), (4, 2.0), (3, 3.0), (2, 3.0), (4, 3.0), (3, 2.5), (3, 2.0)];
            for (k, &(c, r)) in cells.iter().enumerate() {
                d.tap(2.0 * k as f32, Any, c, r);
            }
        }
        Stage::Colours => {
            // After the two ghost shots, follow each hand out and back.
            // End with a bar of switches. Never stack approaching targets
            // on the same spot, even in the faster last bar.
            let shots = [
                (0, L, 2),
                (2, R, 4),
                (4, R, 5),
                (6, L, 1),
                (8, L, 2),
                (10, R, 4),
                (12, R, 5),
                (13, L, 2),
                (14, R, 4),
                (15, L, 1),
            ];
            for (beat, kind, col) in shots {
                let row = if matches!(col, 1 | 5) { 2.5 } else { 2.0 };
                d.tap(beat as f32, kind, col, row);
            }
        }
        Stage::Holds => {
            let turn = [(4.0, 3.0), (3.0, 2.0), (2.0, 3.0)];
            let (first, second): (&[_], &[_]) = match drill {
                HoldDrill::Intro => (&[(3.0, 2.0)], &[(2.0, 2.0), (4.0, 2.0)]),
                // No ticks yet. Repeat the same head for all three pulls,
                // adding one leg at a time.
                HoldDrill::Sustain => (&turn[..1], &turn[..2]),
                // Rehearse each leg at its actual speed, with a beat to
                // release and pick up again at the bend.
                HoldDrill::Turn => (&turn[..2], &turn[1..]),
            };
            d.hold(0.0, Any, 3.0, first);
            d.hold(4.0, Any, 3.0, second);
            d.hold(8.0, Any, 6.0, &turn);
        }
        Stage::Twins => {
            // Start on the opening L/R cells before asking either
            // hand to move. Reach out and back with one gun at a time,
            // then move both together like the twins in MIX.
            let home = (2, 4, 2.0);
            let pairs = [home, (1, 4, 2.0), home, (2, 5, 2.0), home, (1, 5, 2.0), (2, 4, 2.5), (1, 5, 3.0)];
            for (k, (l, r, row)) in pairs.into_iter().enumerate() {
                d.twin(2.0 * k as f32, (l, row), (r, row));
            }
        }
        Stage::Bursts => {
            // Trace three cells on the beat, then retrace at song speed
            // with one extra pip. Mirror the exercise after two bars.
            for (beat, col, dx) in [(0.0, 2, 1.0), (8.0, 4, -1.0)] {
                d.burst(beat, col, 2.0, 2, BEAT, (dx, 0.0));
                d.burst(beat + 4.0, col, 2.0, 3, BEAT / 2, (dx, 0.0));
            }
        }
        Stage::Tough => {
            d.shaped(0.0, 3, 2.0, Shape::Armour { n: 1, step: BEAT });
            d.shaped(3.0, 2, 2.5, Shape::Armour { n: 2, step: BEAT });
            // Keep the three-shot rhythm but move the follow-ups. Reverse
            // the crossing on the second splitter, one row higher.
            d.shaped(6.0, 3, 2.0, Shape::Split { step: BEAT, dir: (1.0, 0.0) });
            d.shaped(9.0, 3, 3.0, Shape::Split { step: BEAT, dir: (-1.0, 0.0) });
            d.shaped(12.0, 4, 2.0, Shape::Guard { side: Hand::Right });
            d.shaped(13.0, 3, 2.0, Shape::Guard { side: Hand::Left });
            d.shaped(15.0, 2, 2.0, Shape::Guard { side: Hand::Right });
        }
        Stage::Mines => {
            // Repeat the same diamond each bar, changing which corners
            // are safe. Start on the familiar pulse, then play pairs
            // before, around and after the mines.
            let cells = [(2, 2.0), (3, 3.0), (4, 2.0), (3, 1.0)];
            let rhythm = [Any, M, Any, M, Any, Any, M, M, Any, M, M, Any, M, Any, Any];
            for (beat, kind) in rhythm.into_iter().enumerate() {
                let (col, row) = cells[beat % cells.len()];
                d.tap(beat as f32, kind, col, row);
            }
            gate(&mut d);
        }
        Stage::Dodge => {
            // Easy shots between the obstacles ([`Tutorial::obstacles`]):
            // two beats to move, two to come back.
            for (b, c) in [(0.0, 3), (2.0, 3), (6.0, 2), (10.0, 4), (14.0, 3)] {
                d.tap(b, Any, c, 2.0);
            }
        }
        Stage::Slug => {
            // One shot before, between and after the slugs, low in the
            // middle and never while one is in the air.
            for b in [0.0, 7.0, 14.0] {
                d.tap(b, Any, 3, 2.0);
            }
        }
        Stage::Overdrive => {
            for (b, c, r) in overdrive::SHOTS {
                d.tap(b, Any, c, r);
            }
        }
        Stage::Mix => {
            d.tap(0.0, Any, 3, 2.0);
            d.tap(2.0, L, 2, 2.0);
            d.tap(3.0, R, 4, 2.0);
            d.twin(4.0, (2, 2.5), (4, 2.5));
            d.shaped(6.0, 3, 3.0, Shape::Guard { side: Hand::Right });
            d.tap(7.0, M, 3, 2.0);
            d.hold(8.0, Any, 3.0, &[(2.0, 2.0), (4.0, 2.0)]);
            // At Easy's one-hand spacing a sweep needs the whole bar.
            // Give it the answering taps too, or the song modifier turns
            // the half-beat run into a single shot.
            let step = if one_hand { BEAT } else { BEAT / 2 };
            d.burst(12.0, 1, 2.0, 3, step, (1.0, 0.0));
            if !one_hand {
                d.tap(14.0, L, 1, 3.0);
                d.tap(15.0, R, 5, 3.0);
            }
            d.twin(16.0, (1, 2.0), (5, 2.0));
            d.tap(18.0, Any, 3, 2.0);
            d.tap(19.0, M, 3, 3.0);
            d.tap(20.0, L, 2, 2.5);
            d.tap(21.0, R, 4, 2.5);
            d.twin(22.0, (2, 3.0), (4, 3.0));
            // Narrowing maps columns 4 and 5 to the same lane (and
            // 1 and 2 on the left). Keep a one-cell diagonal after it.
            let inward = if one_hand { 2.0 } else { 1.0 };
            d.hold(24.0, R, 3.0, &[(5.0, 2.0), (5.0 - inward, 3.0)]);
            d.burst(28.0, 5, 2.0, 3, step, (-1.0, 0.0));
            // Repeat at centre, then cross on the shards one row up.
            // One hand finishes the crossing in place of the twin.
            let armour = if one_hand { 32.0 } else { 30.0 };
            d.shaped(armour, 3, 2.0, Shape::Armour { n: 1, step: BEAT });
            d.shaped(armour + 2.0, 3, 3.0, Shape::Split { step: BEAT, dir: (-1.0, 0.0) });
            if !one_hand {
                d.twin(36.0, (2, 2.0), (4, 2.0));
            }
            d.tap(37.0, M, 3, 2.0);
            d.tap(38.0, Any, 3, 3.0);
            d.hold(40.0, L, 3.0, &[(1.0, 2.0), (1.0 + inward, 3.0)]);
            d.burst(44.0, 3, 1.0, if one_hand { 2 } else { 4 }, step, (0.0, 0.5));
            d.twin(47.0, (1, 3.0), (5, 3.0));
        }
    }
    d.notes
}

/// Beat of the MINE lesson's gate: the target on it, its mines half a beat on.
const GATE_BEAT: f32 = 15.0;

/// The last beat of the MINE lesson: a gate as Hard and Expert drops have
/// them (`audio/src/song/mines.rs`), a target with a mine on each side
/// just behind it, so one shot in the middle and no second. Aslant: the
/// cells beside and above it held targets a beat or two before.
fn gate(d: &mut Draft) {
    d.tap(GATE_BEAT, NoteKind::Any, 3, 2.0);
    for (col, row) in [(2, 3.0), (4, 1.0)] {
        d.tap(GATE_BEAT + 0.5, NoteKind::Mine, col, row);
    }
}

/// Four armoured targets a bar apart, each asking for one more shot.
fn first_armour(start_bar: u64) -> Vec<Note> {
    let mut d = Draft { notes: Vec::with_capacity(4), t0: start_bar * BAR };
    for (b, c, r) in [(0.0, 3, 2.0), (4.0, 2, 2.5), (8.0, 4, 2.5), (12.0, 3, 3.0)] {
        d.shaped(b, c, r, Shape::Armour { n: 1, step: BEAT });
    }
    d.notes
}

/// Six of the eight shots: single shots alone are not enough.
fn armour_passed(s: &ScoreState) -> bool {
    s.perfect + s.great + s.good >= 6
}

/// The first launch's mixed run: eight bars of pulses, holds and one
/// armoured target, reaching both ways.
fn first_mix(start_bar: u64) -> Vec<Note> {
    use NoteKind::Any;
    let mut d = Draft { notes: Vec::with_capacity(16), t0: start_bar * BAR };
    for (b, c, r) in [(0.0, 3, 2.0), (2.0, 2, 2.0), (4.0, 4, 2.0), (6.0, 3, 3.0)] {
        d.tap(b, Any, c, r);
    }
    d.hold(8.0, Any, 3.0, &[(2.0, 2.0), (4.0, 2.0)]);
    for (b, c, r) in [(12.0, 4, 3.0), (14.0, 2, 3.0), (16.0, 3, 2.0), (17.0, 4, 2.0), (18.0, 2, 2.0), (20.0, 4, 2.5)] {
        d.tap(b, Any, c, r);
    }
    d.shaped(22.0, 3, 3.0, Shape::Armour { n: 1, step: BEAT });
    d.hold(24.0, Any, 3.0, &[(4.0, 2.0), (3.0, 3.0), (2.0, 2.0)]);
    for (b, c, r) in [(28.0, 2, 3.0), (30.0, 3, 2.0), (31.0, 4, 3.0)] {
        d.tap(b, Any, c, r);
    }
    d.notes
}

/// A playable chart for one attempt (Easy windows, radius and approach).
pub fn stage_chart(stage: Stage, start_bar: u64) -> Chart {
    attempt_chart(stage, start_bar, HoldDrill::Intro, false)
}

fn attempt_chart(stage: Stage, start_bar: u64, drill: HoldDrill, one_hand: bool) -> Chart {
    let spec = practice_spec();
    Chart {
        song: spec.id.to_string(),
        title: "TUTORIAL".to_string(),
        difficulty: Difficulty::Easy,
        seed: spec.seed,
        tempo: TempoMap::constant(spec.bpm_milli),
        lead: None,
        windows_ms: None,
        radius: None,
        notes: attempt_notes(stage, start_bar, drill, one_hand),
        obstacles: Vec::new(),
    }
}

/// Whether an attempt's score passes its stage.
pub fn passed(stage: Stage, s: &ScoreState) -> bool {
    let hits = s.perfect + s.great + s.good;
    let judged = hits + s.miss;
    let ratio = |a: u32, b: u32| b > 0 && a * 4 >= b * 3;
    match stage {
        Stage::Mix => true,
        // TwinHalf gives feedback only. Only complete pairs score hits.
        Stage::Twins => hits >= 3 && ratio(hits, judged),
        Stage::Holds => {
            let ticks = s.ticks_held + s.ticks_dropped;
            hits > s.holds_broken && judged > 0 && hits * 3 >= judged * 2 && ticks > 0 && s.ticks_held * 5 >= ticks * 3
        }
        // Fourteen shots include three follow-up armour hits, four
        // shards and three weak spots. Two misses leave room for slips
        // without letting a player skip any of those skills entirely.
        Stage::Tough => hits >= 12,
        Stage::Mines => s.mine_hit == 0 && ratio(hits, judged),
        // Allow one missed shot on both the five-shot run and the
        // three-shot movement drill. Always require all three crossings.
        Stage::Dodge => s.obstacles_hit == 0 && s.obstacles_passed == 3 && hits >= 2 && s.miss <= 1,
        // Stepping aside is as good as a shot.
        Stage::Slug => s.obstacles_hit == 0 && s.obstacles_passed == 2 && hits >= 1,
        Stage::Overdrive => overdrive::passed(s) && ratio(hits, judged),
        _ => ratio(hits, judged),
    }
}

// Show the first unmet condition. Count successes towards the
// minimum for this attempt, including shorter drills and the first TOUGH.
fn report(stage: Stage, first: bool, s: &ScoreState, verdict: Verdict) -> [u8; 64] {
    use std::io::Write;
    let hits = s.perfect + s.great + s.good;
    let total = hits + s.miss;
    let mut buf = [0; 64];
    let mut line = &mut buf[..];
    let (unit, got, need) = match stage {
        Stage::Mines if s.mine_hit > 0 => ("MINES SHOT", s.mine_hit, 0),
        Stage::Dodge if s.obstacles_passed < 3 => ("DODGED", s.obstacles_passed, 3),
        Stage::Slug if s.obstacles_passed < 2 => ("SLUGS SAFE", s.obstacles_passed, 2),
        Stage::Overdrive if s.overdrives == 0 => ("A OR X", 0, 1),
        Stage::Holds if hits * 3 >= total * 2 && total > 0 => {
            let ticks = s.ticks_held + s.ticks_dropped;
            ("HELD %", 100 * s.ticks_held / ticks.max(1), 60)
        }
        Stage::Holds => ("STARTS", hits, (total * 2).div_ceil(3).max(1)),
        Stage::Tough => ("HITS", hits, if first { 6 } else { 12 }),
        Stage::Dodge => ("HITS", hits, total.saturating_sub(1).max(2)),
        Stage::Slug => ("HITS", hits, 1),
        _ => ("HITS", hits, (total * 3).div_ceil(4).max(1)),
    };
    write!(line, "{unit} {got} NEED {need}").unwrap();
    if matches!(verdict, Verdict::Retry | Verdict::MovedOn) {
        write!(line, "  NO PENALTY").unwrap();
    }
    buf
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Stage passed; on to the next.
    Passed,
    /// Try the same stage again.
    Retry,
    /// Out of tries: demonstrate during the changeover.
    MovedOn,
    /// The mixed run is over: show results.
    Done,
}

#[derive(Clone, Debug)]
pub struct Tutorial {
    /// This player's lessons, in order.
    stages: Vec<Stage>,
    /// Only [`FIRST`]: the mixed run keeps to what they taught.
    first: bool,
    /// Lessons on the way into a song: up to three tries each, no mixed run.
    warm_up: bool,
    hand: Option<Hand>,
    stage: usize,
    tries: u8,
    hold_drill: HoldDrill,
    stationary_twins: bool,
    isolate_dodges: bool,
    /// The crossings the DODGE attempt being played has hit, as the host
    /// reports them ([`Tutorial::crossed`]).
    dodge_hits: dodge::Hits,
    /// The DODGE retry's crossings: what the last try hit ([`dodge`]).
    dodge_drill: Option<[Kind; 3]>,
    /// The last SLUG attempt was hit: slower slugs ([`slug`]).
    slow_slugs: bool,
    /// The last OVERDRIVE attempt kept its charge: a bar to look first,
    /// and a charge in MIX if that was the last try.
    charge_kept: bool,
    /// What the attempt being played missed, once the host has
    /// [`Tutorial::review`]ed it.
    reviewed: Option<tough::Misses>,
    /// What the last TOUGH attempt missed: its retry eases that ([`tough`]).
    tough_misses: Option<tough::Misses>,
    /// Result of each finished stage (true = passed).
    pub results: Vec<bool>,
    flash: Option<(Verdict, f64)>,
    report: [u8; 64],
}

impl Tutorial {
    /// `dodge`: with the obstacle lessons (OBSTACLES is not off).
    pub fn new(dodge: bool) -> Tutorial {
        let stages = STAGES
            .into_iter()
            .filter(|&s| dodge || !matches!(s, Stage::Dodge | Stage::Slug))
            .collect();
        Tutorial {
            stages,
            first: false,
            warm_up: false,
            hand: None,
            stage: 0,
            tries: 0,
            hold_drill: HoldDrill::Intro,
            stationary_twins: false,
            isolate_dodges: false,
            dodge_hits: dodge::Hits::default(),
            dodge_drill: None,
            slow_slugs: false,
            charge_kept: false,
            reviewed: None,
            tough_misses: None,
            results: Vec::new(),
            flash: None,
            report: [0; 64],
        }
    }

    /// The first launch: only what Easy charts use.
    pub fn first(dodge: bool) -> Tutorial {
        let mut t = Tutorial::new(dodge);
        t.stages.retain(|s| FIRST.contains(s));
        t.first = true;
        t
    }

    /// The [`LATER`] stages in `bits`, once each, before a song. None if
    /// nothing is left to teach (1 HAND has no colours or twins).
    pub fn warm_up(bits: u8, solo: Option<Hand>) -> Option<Tutorial> {
        let mut t = Tutorial::new(true);
        t.stages = LATER.into_iter().filter(|&s| bits & later_bits([s]) != 0).collect();
        t.warm_up = true;
        let mut t = match solo {
            Some(h) => t.one_handed(h),
            None => t,
        };
        // One new thing per song (GAME_DESIGN §5, The first hour): OVERDRIVE
        // waits for a chart that brings nothing else.
        if t.stages.len() > 1 {
            t.stages.retain(|&s| s != Stage::Overdrive);
        }
        (!t.stages.is_empty()).then_some(t)
    }

    /// Leads into a song instead of to results.
    pub fn is_warm_up(&self) -> bool {
        self.warm_up
    }

    /// Stages of this run as [`later_bits`].
    pub fn teaches(&self) -> u8 {
        later_bits(self.stages.iter().copied())
    }

    /// The regular 1 HAND transform replaces twins with taps and assigns
    /// every shot to one hand. Neither two-controller drill applies.
    pub fn one_handed(mut self, hand: Hand) -> Self {
        self.stages
            .retain(|s| !matches!(s, Stage::Colours | Stage::Twins));
        self.hand = Some(hand);
        self
    }

    pub fn stage(&self) -> Stage {
        self.stages[self.stage.min(self.stages.len() - 1)]
    }
    pub fn stage_index(&self) -> usize {
        self.stage
    }
    /// 1-based try number of the current attempt.
    pub fn try_no(&self) -> u8 {
        self.tries + 1
    }
    pub fn done(&self) -> bool {
        self.stage >= self.stages.len()
    }
    /// The current attempt starts with a full Overdrive charge: the
    /// OVERDRIVE lesson, and MIX after its last try kept the charge
    /// ([`overdrive`]).
    pub fn starts_charged(&self) -> bool {
        !self.done()
            && match self.stage() {
                Stage::Overdrive => true,
                Stage::Mix => self.ran_out(Stage::Overdrive) && self.charge_kept,
                _ => false,
            }
    }

    /// `lesson` was played and ran out of tries. Matched by lesson: solo
    /// skips two stages and DODGE is optional.
    fn ran_out(&self, lesson: Stage) -> bool {
        self.stages.iter().zip(&self.results).any(|(&stage, &passed)| stage == lesson && !passed)
    }

    /// Chart for the current stage's next attempt starting at `start_bar`.
    pub fn chart(&self, start_bar: u64) -> Chart {
        let mut chart = attempt_chart(self.stage(), start_bar, self.hold_drill, self.hand.is_some());
        match self.stage() {
            Stage::Tough if self.first => chart.notes = first_armour(start_bar),
            Stage::Mix if self.first => chart.notes = first_mix(start_bar),
            _ => {}
        }
        if self.stage() == Stage::Pulse && self.tries > 0 {
            // Keep the familiar downbeats, but give a struggling player
            // a full bar to read the timing meter and line up the next shot.
            chart.notes.retain(|n| n.tick % BAR == 0);
        }
        if self.stage() == Stage::Colours && self.tries > 0 {
            // Replay the same hand sequence without the fast ending or
            // the reaches. Three beats between pulls on the same gun
            // clears Easy's 1.8 s approach before that spot is reused.
            let beats = [0, 2, 5, 6, 9, 10, 13, 15];
            chart.notes.truncate(beats.len());
            for (note, beat) in chart.notes.iter_mut().zip(beats) {
                note.tick = start_bar * BAR + beat * BEAT;
                note.col = if note.kind == NoteKind::Left { 2 } else { 4 };
                note.row = 2.0;
            }
        }
        if self.stage() == Stage::Twins && self.tries > 0 {
            // No complete pair yet: isolate the trigger gap. Otherwise
            // repeat the single-hand reaches instead of moving both guns.
            if self.stationary_twins {
                // Give identical pairs a full bar so their chains never
                // overlap during Easy's 1.8 s approach at 90 BPM.
                chart.notes.retain(|n| n.tick % BAR == 0);
            }
            let home = (2, 4);
            let reaches = [home, (1, 4), home, (2, 5)];
            for (i, note) in chart.notes.iter_mut().enumerate() {
                let (left, right) = if self.stationary_twins { home } else { reaches[i % reaches.len()] };
                note.col = left;
                note.row = 2.0;
                note.shape = Shape::Twin { col2: right, row2: 2.0 };
            }
        }
        if self.stage() == Stage::Mines && self.tries > 0 {
            // Leave every shot in place. Isolate one mine per bar,
            // walking it a beat earlier each time around the diamond. The
            // gate stays: it is the one place mines and a shot share a beat.
            chart.notes.retain(|n| {
                let beat = (n.tick - start_bar * BAR) / BEAT;
                n.kind != NoteKind::Mine || [3, 6, 9, 12, GATE_BEAT as u64].contains(&beat)
            });
        }
        if self.stage() == Stage::Tough && self.tries > 0 {
            tough::retry(&mut chart.notes, self.tough_misses);
        }
        if self.stage() == Stage::Dodge && self.tries > 0 {
            // Keep the opening pulse and the return shot after the last
            // crossing. After a collision, leave the whole sequence free
            // for movement. Otherwise practise returning to the same aim
            // point between crossings without chasing it across the grid.
            if self.isolate_dodges {
                chart.notes.retain(|n| n.col == 3);
            } else {
                for note in &mut chart.notes {
                    note.col = 3;
                }
            }
        }
        if self.stage() == Stage::Slug && self.slow_slugs {
            slug::retry(&mut chart, start_bar);
        }
        if self.stage() == Stage::Overdrive && self.charge_kept {
            overdrive::retry(&mut chart, start_bar);
        }
        if self.stage() == Stage::Bursts {
            for note in &mut chart.notes {
                if let Shape::Burst { n, dir, step } = &mut note.shape {
                    // At 90 BPM half beats fall below Easy's one-hand
                    // trigger gap. Keep all four sweeps inside their bars.
                    if self.hand.is_some() {
                        *step = BEAT;
                    }
                    // On retries end both sweeps at the familiar cell.
                    // Keep all pips so two-hand play still needs offbeats.
                    if self.tries > 0 {
                        dir.0 *= 2.0 / f32::from(*n);
                    }
                }
            }
        }
        if self.stage() == Stage::Mix {
            let missed = |lesson| self.ran_out(lesson);
            let holds = missed(Stage::Holds);
            let twins = missed(Stage::Twins);
            mix::revisit(&mut chart.notes, start_bar, missed);
            for note in &mut chart.notes {
                match &mut note.shape {
                    // Rebuild tracking one axis at a time. Keep the final
                    // left-hand diagonal and every release on the beat.
                    Shape::Hold { path, len, .. } if holds => match note.kind {
                        NoteKind::Any => *len = 1,
                        NoteKind::Right => path[1].0 = path[0].0,
                        _ => {}
                    },
                    // Repeat one pair above the preceding L/R shots so
                    // players can line up early and focus on synchrony.
                    Shape::Twin { col2, row2 } if twins => {
                        (note.col, note.row) = (2, 3.0);
                        (*col2, *row2) = (4, 3.0);
                    }
                    _ => {}
                }
            }
        }
        match self.hand {
            Some(h) => chart.one_handed(h),
            None => chart,
        }
    }

    /// Obstacles of the attempt starting at `start_bar`, none but in the
    /// DODGE lesson, a wall each way, then a beam (seated: a wall again), or
    /// on a retry what the last try hit ([`dodge`]),
    /// the SLUG lesson, one from each side with time to aim, and MIX, walls
    /// among its targets ([`mix_walls`]) when DODGE was taught and a slug
    /// ([`mix_slug`]) when SLUG was.
    pub fn obstacles(&self, start_bar: u64, rate: u32, seated: bool) -> Vec<Obstacle> {
        let tempo = TempoMap::constant(practice_spec().bpm_milli);
        if self.stage() == Stage::Mix && self.stages.contains(&Stage::Dodge) {
            let mut out = mix_walls::obstacles(start_bar, self.first, self.ran_out(Stage::Dodge), &tempo, rate, seated);
            if self.stages.contains(&Stage::Slug) {
                out.push(mix_slug::slug(start_bar, self.ran_out(Stage::Slug), &tempo, rate, seated));
                out.sort_by_key(|o| o.frame);
            }
            return out;
        }
        if self.stage() == Stage::Slug {
            return slug::obstacles(start_bar, self.slow_slugs, &tempo, rate, seated);
        }
        if self.stage() != Stage::Dodge {
            return Vec::new();
        }
        dodge::crossings(seated, self.dodge_drill)
            .into_iter()
            .zip(1..)
            .map(|(kind, bar)| Obstacle::at(kind, (start_bar + bar) * BAR, &tempo, rate, seated))
            .collect()
    }

    /// Ticks of the attempt starting at `start_bar` whose targets the boss
    /// throws, as a song's last drop does: MIX's last bars ([`mix_boss`]).
    pub fn boss(&self, start_bar: u64) -> Option<std::ops::Range<u64>> {
        (!self.done() && self.stage() == Stage::Mix).then(|| mix_boss::ticks(start_bar, self.first))
    }

    /// Ticks of the attempt starting at `start_bar` whose targets swoop in,
    /// as in a song's drops: the MIX bars just before its boss
    /// ([`mix_swoop`]).
    pub fn swoop(&self, start_bar: u64) -> Option<std::ops::Range<u64>> {
        (!self.done() && self.stage() == Stage::Mix).then(|| mix_swoop::ticks(start_bar, self.first))
    }

    /// The attempt is over: what its judge says was missed, called just
    /// before [`Tutorial::finish`]. Only TOUGH uses it, to retry what
    /// slipped ([`tough`]); without it the retry eases plates and shards.
    pub fn review(&mut self, judge: &Judge) {
        if !self.done() && self.stage() == Stage::Tough {
            self.review_misses(tough::Misses::of(judge));
        }
    }

    /// The judge has decided a crossing of the attempt being played: `hit`
    /// if the head stayed in its way. Only DODGE keeps it, for its retry
    /// ([`dodge`]). Runs once per crossing.
    pub fn crossed(&mut self, kind: Kind, hit: bool) {
        if hit && !self.done() && self.stage() == Stage::Dodge {
            self.dodge_hits.add(kind);
        }
    }

    fn review_misses(&mut self, misses: tough::Misses) {
        if !self.done() && self.stage() == Stage::Tough {
            self.reviewed = Some(misses);
        }
    }

    /// The attempt is over (all its notes judged). `t` is the effects clock.
    pub fn finish(&mut self, score: &ScoreState, t: f64) -> Verdict {
        let reviewed = self.reviewed.take();
        let dodge_hits = std::mem::take(&mut self.dodge_hits);
        if self.done() {
            return Verdict::Done;
        }
        let stage = self.stage();
        let v = if stage == Stage::Mix {
            Verdict::Done
        } else if if self.first && stage == Stage::Tough { armour_passed(score) } else { passed(stage, score) } {
            Verdict::Passed
        } else if self.tries + 1 >= MAX_TRIES {
            Verdict::MovedOn
        } else {
            Verdict::Retry
        };
        if stage == Stage::Overdrive && v != Verdict::Passed {
            self.charge_kept = score.overdrives == 0;
        }
        if v == Verdict::Retry {
            if stage == Stage::Holds {
                self.hold_drill = if score.ticks_held == 0 { HoldDrill::Sustain } else { HoldDrill::Turn };
            }
            if stage == Stage::Twins {
                self.stationary_twins = score.perfect + score.great + score.good == 0;
            }
            if stage == Stage::Dodge {
                self.isolate_dodges = score.obstacles_passed < 3;
                self.dodge_drill = dodge::drill(dodge_hits);
            }
            if stage == Stage::Slug {
                self.slow_slugs = score.obstacles_hit > 0;
            }
            if stage == Stage::Tough {
                self.tough_misses = reviewed;
            }
            self.tries += 1;
        } else {
            self.results.push(v != Verdict::MovedOn);
            self.stage += 1;
            self.tries = 0;
        }
        self.report = report(stage, self.first, score, v);
        self.flash = Some((v, t));
        // A warm-up has no mixed run to end on.
        if self.done() { Verdict::Done } else { v }
    }

    /// The last warm-up returns Done for routing. Keep its actual result for sound.
    pub fn last_verdict(&self) -> Option<Verdict> {
        self.flash.map(|(v, _)| v)
    }

    pub fn example(&self, t: f64) -> Option<(Stage, f32)> {
        let (Verdict::MovedOn, start) = self.flash? else { return None };
        let u = (t - start) / FLASH_SECS;
        (0.0..1.0).contains(&u).then(|| (self.stages[self.stage - 1], u as f32))
    }

    /// Stage label, progress pips and the verdict flash on a panel below
    /// the strike shell. `head`/`yaw` place it; `below` is the angle (radians
    /// down from eye level) of the gameplay HUD's lowest edge, so the label
    /// starts just under the life bar. `t` is the effects clock. `hands` are
    /// the player's left/right colours (SETTINGS > HAND COLOURS), so the L/R
    /// lesson matches the targets.
    pub fn overlay(&self, head: Vec3, yaw: f32, below: f32, t: f64, hands: [[f32; 3]; 2], out: &mut Vec<Quad>) {
        // Retry flash and used-try ticks: a warning red, not a hand colour.
        const WARN: [f32; 3] = [1.00, 0.35, 0.30];
        const DIM: [f32; 3] = [0.25, 0.3, 0.45];
        const WHITE: [f32; 3] = [0.9, 0.93, 1.0];
        const GOOD: [f32; 3] = [0.3, 1.0, 0.55];
        // Under the gameplay HUD: the label's top edge 0.035 rad below the
        // life bar, pips ~0.1 rad lower. Higher, it sat on the combo digits
        // and life bar (CI screenshot).
        const DIST: f32 = 6.5;
        let pose = PanelPose::in_front(head, yaw, DIST, DIST * (below + 0.035).tan() + 0.22);
        let px = 0.045;
        let label = |text: &'static str, x: f32, y: f32, px: f32, colour: [f32; 3]| Label {
            text,
            x,
            y,
            px,
            align: Align::Centre,
            colour,
            scale: 1.0,
        };
        let flash = self.flash.filter(|&(_, t0)| t - t0 < FLASH_SECS && t >= t0);
        if let Some((v, _)) = flash {
            let (title, c) = match v {
                Verdict::Passed => ("✓ PASSED", GOOD),
                Verdict::Retry => ("X RETRY", WARN),
                Verdict::MovedOn => ("> WATCH", WHITE),
                Verdict::Done => ("> MIX DONE", WHITE),
            };
            // Keep the moving floor lights out of both lines.
            let mut row = |text: &str, y: f32, px: f32| {
                let p = pose.to_world(v3(0.0, y - 3.5 * px, -0.012));
                let width = crate::font::text_width(text) as f32 * px + 0.12;
                out.push(Quad { pos: [p.x, p.y, p.z], size: [width, 7.0 * px + 0.032, 0.004], rot: pose.quat(), colour: [0.008, 0.01, 0.02, 1.0] });
                text_quads(&pose, &Label { text, ..label("", 0.0, y, px, c) }, 0.0, out);
            };
            row(title, 0.22, px);
            if v != Verdict::Done {
                let line = std::str::from_utf8(&self.report).unwrap().trim_end_matches('\0');
                row(line, -0.115, 0.031);
            }
        } else if !self.done() {
            if self.stage() == Stage::Colours {
                text_quads(&pose, &label("L", -0.3, 0.22, px * 1.4, hands[0]), 0.0, out);
                text_quads(&pose, &label("R", 0.3, 0.22, px * 1.4, hands[1]), 0.0, out);
            } else {
                let cue = if self.first && self.stage() == Stage::Tough { "2 SHOTS" } else { self.stage().label() };
                text_quads(&pose, &label(cue, 0.0, 0.22, px * 1.4, WHITE), 0.0, out);
            }
        }
        // Progress pips: passed green, moved-on white, current pulsing, rest dim.
        let n = self.stages.len();
        let pitch = 0.32;
        // Clear of the label's foot (-0.22), also while the report is shown.
        const PIPS_Y: f32 = -0.44;
        let q = pose.quat();
        for i in 0..n {
            let x = (i as f32 - (n as f32 - 1.0) / 2.0) * pitch;
            let (c, e, s) = match self.results.get(i) {
                Some(true) => (GOOD, 1.0, 0.14),
                Some(false) => (WHITE, 0.6, 0.12),
                None if i == self.stage => (WHITE, 0.6 + 0.4 * (t * 4.0).sin().abs() as f32, 0.16),
                None => (DIM, 0.3, 0.1),
            };
            let p = pose.to_world(v3(x, PIPS_Y, 0.0));
            out.push(Quad { pos: [p.x, p.y, p.z], size: [s, s, 0.02], rot: q, colour: [c[0], c[1], c[2], e] });
        }
        // Tries used on the current stage: small ticks under its pip.
        if !self.done() && self.tries > 0 {
            let x = (self.stage as f32 - (n as f32 - 1.0) / 2.0) * pitch;
            for k in 0..self.tries {
                let p = pose.to_world(v3(x + (f32::from(k) - (f32::from(self.tries) - 1.0) / 2.0) * 0.07, PIPS_Y - 0.13, 0.0));
                out.push(Quad { pos: [p.x, p.y, p.z], size: [0.04, 0.04, 0.02], rot: q, colour: [WARN[0], WARN[1], WARN[2], 0.8] });
            }
        }
    }
}

#[path = "tutorial/dodge.rs"]
mod dodge;
#[path = "tutorial/mix.rs"]
mod mix;
#[path = "tutorial/mix_boss.rs"]
mod mix_boss;
#[path = "tutorial/mix_swoop.rs"]
mod mix_swoop;
#[path = "tutorial/mix_slug.rs"]
mod mix_slug;
#[path = "tutorial/mix_walls.rs"]
mod mix_walls;
#[path = "tutorial/overdrive.rs"]
mod overdrive;
#[path = "tutorial/slug.rs"]
mod slug;
#[path = "tutorial/tough.rs"]
mod tough;

#[cfg(test)]
#[path = "tutorial/first_tests.rs"]
mod first_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_core::judge::{Arena, Judge};

    fn play_mines(
        chart: &Chart,
        seated: bool,
        hand: Hand,
        mut fire: impl FnMut(&Note) -> bool,
    ) -> ScoreState {
        play_taps(chart, seated, |_, n| fire(n).then_some(hand))
    }

    fn play_taps(
        chart: &Chart,
        seated: bool,
        mut fire: impl FnMut(usize, &Note) -> Option<Hand>,
    ) -> ScoreState {
        use pulsefire_core::{geom::Ray, judge::Shot};

        chart.validate().unwrap();
        let arena = Arena {
            seated,
            ..Arena::default()
        };
        let mut judge = Judge::new(chart, 48_000, arena);
        let mut shots = Vec::new();
        for (i, (note, t)) in chart.notes.iter().zip(judge.targets()).enumerate() {
            if let Some(hand) = fire(i, note) {
                let origin =
                    arena.head + v3(if hand == Hand::Left { -0.2 } else { 0.2 }, -0.3, -0.3);
                let dir = judge.position(t, t.frame) - origin;
                shots.push(Shot {
                    frame: t.frame,
                    hand,
                    ray: Ray { origin, dir },
                });
            }
        }
        let mut out = Vec::new();
        judge.update(&shots, judge.last_frame() + 48_000, &mut out);
        let mut score = ScoreState::new(chart.difficulty, true);
        for o in &out {
            score.apply(o);
        }
        score
    }

    #[test]
    fn colours_require_reading_both_hands() {
        let chart = stage_chart(Stage::Colours, 4);
        for seated in [false, true] {
            for [hand, other] in [[Hand::Left, Hand::Right], [Hand::Right, Hand::Left]] {
                for alternate in [false, true] {
                    let score = play_taps(&chart, seated, |i, _| {
                        Some(if alternate && i % 2 == 1 { other } else { hand })
                    });
                    assert!(!passed(Stage::Colours, &score));
                }
            }
            let score = play_taps(&chart, seated, |_, n| {
                Some(if n.col < 3 { Hand::Left } else { Hand::Right })
            });
            assert_eq!(score.perfect, 10);
        }
    }

    #[test]
    fn colours_retry_keeps_the_hand_changes_at_two_fixed_spots() {
        for seated in [false, true] {
            for hand in [Hand::Left, Hand::Right] {
                let mut t = Tutorial::new(true);
                let pulse = play_taps(&t.chart(1), seated, |_, _| Some(hand));
                let mut solo = t.clone().one_handed(hand);
                assert_eq!(solo.finish(&pulse, 0.0), Verdict::Passed);
                assert_eq!(solo.stage(), Stage::Holds);

                assert_eq!(t.finish(&pulse, 0.0), Verdict::Passed);
                let first = t.chart(6);
                let stuck = play_taps(&first, seated, |_, _| Some(hand));
                assert_eq!(t.finish(&stuck, 1.0), Verdict::Retry);
                for (bar, misses, verdict) in [(11, 3, Verdict::Retry), (16, 2, Verdict::Passed)] {
                    let retry = t.chart(bar);
                    assert_eq!(retry.notes.len(), 8);
                    for (i, n) in retry.notes.iter().enumerate() {
                        assert_eq!(n.kind, first.notes[i].kind);
                        assert_eq!((n.col, n.row), (if n.kind == NoteKind::Left { 2 } else { 4 }, 2.0));
                        assert!((bar * BAR..(bar + 4) * BAR).contains(&n.tick));
                        for prev in &retry.notes[..i] {
                            assert!(prev.col != n.col || n.tick >= prev.tick + 3 * BEAT);
                        }
                    }
                    let score = play_taps(&retry, seated, |i, n| {
                        (i >= misses).then_some(if n.col == 2 { Hand::Left } else { Hand::Right })
                    });
                    assert_eq!(t.finish(&score, bar as f64), verdict);
                }
                assert_eq!(t.stage(), Stage::Holds);
            }
        }
    }

    #[test]
    fn mines_need_target_recognition_even_with_perfect_timing() {
        let chart = stage_chart(Stage::Mines, 2);
        let safe = |n: &Note| n.kind != NoteKind::Mine;
        let clean = play_mines(&chart, false, Hand::Right, safe);
        assert_eq!((clean.perfect, clean.mine_passed), (9, 9));
        assert!(passed(Stage::Mines, &clean));

        let all = play_mines(&chart, false, Hand::Right, |_| true);
        assert_eq!((all.perfect, all.mine_hit), (9, 9));
        assert!(!passed(Stage::Mines, &all));
        for phase in [0, 1] {
            // Even a player who avoids all mines needs to break cadence.
            let rigid = play_mines(&chart, false, Hand::Right, |n| safe(n) && n.tick / BEAT % 2 == phase);
            assert!(!passed(Stage::Mines, &rigid));
        }
    }

    #[test]
    fn the_mine_lesson_ends_on_a_gate_to_shoot_once_through() {
        let bar = 3;
        let at = |beat: f32| bar * BAR + (beat * BEAT as f32) as u64;
        for hand in [None, Some(Hand::Left), Some(Hand::Right)] {
            let chart = stage_chart(Stage::Mines, bar);
            let chart = match hand {
                Some(h) => chart.one_handed(h),
                None => chart,
            };
            let gate: Vec<&Note> = chart.notes.iter().filter(|n| n.tick == at(GATE_BEAT + 0.5)).collect();
            let target = chart.notes.iter().find(|n| n.tick == at(GATE_BEAT)).unwrap();
            assert!(target.kind != NoteKind::Mine && gate.len() == 2 && gate.iter().all(|m| m.kind == NoteKind::Mine));
            // The target is in the middle, as in a song's gate, and a shot
            // on it is clear of both mines (MINE_CELLS is 0.75).
            let mid = |i: fn(&Note) -> f32| (i(gate[0]) + i(gate[1])) / 2.0;
            assert_eq!((mid(|n| f32::from(n.col)), mid(|n| n.row)), (f32::from(target.col), target.row), "{hand:?}");
            for m in &gate {
                let (dc, dr) = (f32::from(m.col) - f32::from(target.col), m.row - target.row);
                assert!(dc * dc + dr * dr >= 1.0, "{hand:?} {m:?}");
            }
            // Nothing else stands on a gate cell in the two bars before.
            for m in &gate {
                let near = chart.notes.iter().find(|n| n.id != m.id && n.tick + 2 * BAR > m.tick && (n.col, n.row) == (m.col, m.row));
                assert!(near.is_none(), "{hand:?} {m:?} {near:?}");
            }
        }
        // One shot through passes; a second into either side fails.
        let chart = stage_chart(Stage::Mines, bar);
        assert!(passed(Stage::Mines, &play_mines(&chart, false, Hand::Right, |n| n.kind != NoteKind::Mine)));
        let late = play_mines(&chart, false, Hand::Right, |n| n.kind != NoteKind::Mine || n.tick == at(GATE_BEAT + 0.5) && n.col == 4);
        assert_eq!(late.mine_hit, 1);
        assert!(!passed(Stage::Mines, &late));
    }

    #[test]
    fn mine_retries_isolate_each_corner_without_moving_one_hand_shots() {
        for seated in [false, true] {
            for hand in [Hand::Left, Hand::Right] {
                let mut tut = Tutorial::new(true).one_handed(hand);
                tut.stage = tut.stages.iter().position(|&s| s == Stage::Mines).unwrap();
                let taps = |c: &Chart| {
                    c.notes.iter().filter(|n| n.kind != NoteKind::Mine)
                        .map(|n| (n.tick, n.col, n.row)).collect::<Vec<_>>()
                };
                let first = tut.chart(1);
                let reckless = play_mines(&first, seated, hand, |_| true);
                assert_eq!((reckless.perfect, reckless.mine_hit), (9, 9));
                assert_eq!(tut.finish(&reckless, 12.0), Verdict::Retry);

                for (bar, hits, verdict) in [(6, 6, Verdict::Retry), (11, 7, Verdict::Passed)] {
                    let retry = tut.chart(bar);
                    assert_eq!(taps(&retry), taps(&stage_chart(Stage::Mines, bar).one_handed(hand)));
                    let mines: Vec<_> = retry.notes.iter().filter(|n| n.kind == NoteKind::Mine)
                        .map(|n| (n.tick - bar * BAR) / BEAT).collect();
                    assert_eq!(mines, [3, 6, 9, 12, 15, 15]);
                    let mut remaining = hits;
                    let score = play_mines(&retry, seated, hand, |n| {
                        if n.kind == NoteKind::Mine || remaining == 0 {
                            return false;
                        }
                        remaining -= 1;
                        true
                    });
                    assert_eq!((score.perfect, score.mine_passed), (hits, 6));
                    assert_eq!(tut.finish(&score, bar as f64 * 3.0), verdict);
                }
                assert_eq!(tut.stage(), Stage::Dodge);
            }
        }
    }

    fn perfect_score(c: &Chart) -> ScoreState {
        let j = Judge::new(c, 48_000, Arena::default());
        let mut s = ScoreState::new(c.difficulty, true);
        for o in j.perfect_outcomes() {
            s.apply(&o);
        }
        // A perfect player spends the charge the OVERDRIVE lesson hands them;
        // no other lesson has one.
        s.overdrives = 1;
        s
    }

    #[test]
    fn every_stage_chart_is_valid_and_fits_its_bars() {
        for (k, &st) in STAGES.iter().enumerate() {
            let start = 3 + 5 * k as u64;
            let c = stage_chart(st, start);
            c.validate().unwrap_or_else(|e| panic!("{st:?}: {e:?}"));
            let first = c.notes.first().unwrap().tick;
            let last = c.notes.iter().map(Note::end_tick).max().unwrap();
            assert_eq!(first, start * BAR, "{st:?} starts on the downbeat");
            assert!(last < (start + st.bars()) * BAR, "{st:?} ends inside its {} bars", st.bars());
            // Round-trips through the text format, so it is a normal chart.
            assert_eq!(Chart::parse(&c.to_text()).unwrap().notes, c.notes, "{st:?}");
        }
    }

    #[test]
    fn stages_teach_one_thing_each() {
        let kinds = |st| stage_notes(st, 0);
        assert!(kinds(Stage::Pulse).iter().all(|n| n.kind == NoteKind::Any && n.shape == Shape::Tap));
        let col = kinds(Stage::Colours);
        assert!(col.iter().all(|n| matches!(n.kind, NoteKind::Left | NoteKind::Right)));
        assert!(col.iter().filter(|n| n.kind == NoteKind::Left).all(|n| n.col < 3));
        assert!(col.iter().filter(|n| n.kind == NoteKind::Right).all(|n| n.col > 3));
        assert!(kinds(Stage::Holds).iter().all(|n| matches!(n.shape, Shape::Hold { .. })));
        assert!(kinds(Stage::Twins).iter().all(|n| matches!(n.shape, Shape::Twin { .. })));
        assert!(kinds(Stage::Bursts).iter().all(|n| matches!(n.shape, Shape::Burst { .. })));
        assert!(kinds(Stage::Tough).iter().all(|n| matches!(n.shape, Shape::Armour { .. } | Shape::Split { .. } | Shape::Guard { .. })));
        assert!(kinds(Stage::Mines).iter().any(|n| n.kind == NoteKind::Mine));
        let mix = kinds(Stage::Mix);
        let wants: [fn(&Note) -> bool; 7] = [
            |n| matches!(n.shape, Shape::Armour { .. }),
            |n| matches!(n.shape, Shape::Split { .. }),
            |n| matches!(n.shape, Shape::Guard { .. }),
            |n| matches!(n.shape, Shape::Hold { .. }),
            |n| matches!(n.shape, Shape::Twin { .. }),
            |n| matches!(n.shape, Shape::Burst { .. }),
            |n| n.kind == NoteKind::Mine,
        ];
        for want in wants {
            assert!(mix.iter().any(want));
        }
    }

    #[test]
    fn perfect_play_passes_every_stage_and_doing_nothing_passes_none() {
        for st in STAGES {
            let c = stage_chart(st, 2);
            let mut s = perfect_score(&c);
            s.obstacles_passed = match st {
                Stage::Dodge => 3,
                Stage::Slug => 2,
                _ => 0,
            };
            assert!(passed(st, &s), "{st:?} perfect");
            if st != Stage::Mix {
                // Nothing shot: every note (and hold tick) missed.
                let mut judge = Judge::new(&c, 48_000, Arena::default());
                let mut s = ScoreState::new(c.difficulty, true);
                let mut out = Vec::new();
                judge.update(&[], 1_000_000_000, &mut out);
                for o in &out {
                    s.apply(o);
                }
                assert!(!passed(st, &s), "{st:?} idle");
            }
        }
        // Holds need the ticks too, not just the heads.
        let c = stage_chart(Stage::Holds, 0);
        let mut s = perfect_score(&c);
        s.holds_broken = 3;
        assert!(!passed(Stage::Holds, &s));
        s.holds_broken = 0;
        s.ticks_dropped = s.ticks_held;
        assert!(!passed(Stage::Holds, &s));
        // Mines: one mine hit fails an otherwise perfect attempt.
        let mut s = perfect_score(&stage_chart(Stage::Mines, 0));
        s.mine_hit = 1;
        assert!(!passed(Stage::Mines, &s));
    }

    #[test]
    fn pulse_one_hand_retries_then_passes_on_three_downbeats() {
        use pulsefire_core::{chart::Hand, geom::Ray, judge::Shot};

        for seated in [false, true] {
            for hand in [Hand::Left, Hand::Right] {
                let mut tut = Tutorial::new(true);
                for (bar, hits, verdict) in [(1, 5, Verdict::Retry), (6, 2, Verdict::Retry), (11, 3, Verdict::Passed)] {
                    let chart = tut.chart(bar);
                    let ticks: Vec<_> = chart.notes.iter().map(|n| n.tick).collect();
                    if bar == 1 {
                        assert_eq!(ticks.len(), 8);
                    } else {
                        assert_eq!(ticks, [0, 1, 2, 3].map(|i| (bar + i) * BAR));
                        chart.validate().unwrap();
                    }

                    let arena = Arena { seated, ..Arena::default() };
                    let mut judge = Judge::new(&chart, 48_000, arena);
                    // Miss the opening beat(s), then catch up with one controller.
                    let x = if hand == Hand::Left { -0.2 } else { 0.2 };
                    let origin = arena.head + v3(x, -0.3, -0.3);
                    let mut shots = Vec::new();
                    for t in &judge.targets()[ticks.len() - hits..] {
                        let dir = judge.position(t, t.frame) - origin;
                        shots.push(Shot { frame: t.frame, hand, ray: Ray { origin, dir } });
                    }
                    let mut out = Vec::new();
                    judge.update(&shots, judge.last_frame() + 48_000, &mut out);
                    let mut score = ScoreState::new(chart.difficulty, true);
                    for o in &out {
                        score.apply(o);
                    }
                    assert_eq!(score.perfect as usize, hits);
                    assert_eq!(tut.finish(&score, bar as f64 * 4.0), verdict);
                }
                assert_eq!(tut.stage(), Stage::Colours);
            }
        }
    }

    #[test]
    fn hold_retries_rehearse_both_legs_then_require_sustained_tracking() {
        use pulsefire_core::{geom::Ray, judge::{Input, InputKind}};

        for seated in [false, true] {
            for mode in [None, Some(Hand::Left), Some(Hand::Right)] {
                let mut tut = Tutorial::new(true);
                if let Some(hand) = mode {
                    tut = tut.one_handed(hand);
                }
                while tut.stage() != Stage::Holds {
                    assert_eq!(tut.finish(&perfect_score(&tut.chart(1)), 0.0), Verdict::Passed);
                }
                let hand = mode.unwrap_or(Hand::Right);
                let arena = Arena { seated, ..Arena::default() };
                let x = if hand == Hand::Left { -0.2 } else { 0.2 };
                let origin = arena.head + v3(x, -0.3, -0.3);
                // Tap every head, then sustain just the drills, then join them.
                for (bar, sustain, ticks, verdict) in [(10, 0, 0, Verdict::Retry), (15, 2, 12, Verdict::Retry), (20, 3, 24, Verdict::Passed)] {
                    let chart = tut.chart(bar);
                    chart.validate().unwrap();
                    let mut j = Judge::new(&chart, 48_000, arena);
                    let [a, b, turn] = j.holds() else { panic!("expected three holds") };
                    if bar == 15 {
                        assert_eq!(a.path, turn.path[..1]);
                        assert_eq!(b.path, turn.path[..2]);
                    } else if bar == 20 {
                        assert_eq!(a.path, turn.path[..2]);
                        assert_eq!(b.path, turn.path[1..]);
                        for leg in [a, b] {
                            assert_eq!(2 * (leg.end - leg.start), turn.end - turn.start);
                        }
                    }
                    let mut inputs = Vec::new();
                    for (i, h) in j.holds().iter().enumerate() {
                        let sample = |frame, kind| Input {
                            frame, hand, kind,
                            ray: Ray { origin, dir: j.hold_cursor(h, frame) - origin },
                        };
                        inputs.push(sample(h.start, InputKind::Press));
                        let release = if i < sustain { h.end + 480 } else { h.start + 480 };
                        for frame in (h.start + 480..release).step_by(480) {
                            inputs.push(sample(frame, InputKind::Aim));
                        }
                        inputs.push(sample(release, InputKind::Release));
                    }
                    let mut out = Vec::new();
                    j.update_inputs(&inputs, j.last_frame() + 48_000, &mut out);
                    let mut score = ScoreState::new(chart.difficulty, true);
                    for o in &out {
                        score.apply(o);
                    }
                    assert_eq!(score.perfect, 3);
                    assert_eq!(score.ticks_held, ticks);
                    assert_eq!(tut.finish(&score, bar as f64 * 4.0), verdict);
                }
            }
        }
    }

    #[test]
    fn twins_retry_the_gap_then_the_reach() {
        use pulsefire_core::{
            geom::Ray,
            judge::{Shot, TWIN_GAP_MS},
        };

        let intro = [0, 1, 1, 1, 1, 2, 2, 2];
        let still = [0; 4];
        let reach = [0, 1, 1, 1, 1, 1, 1, 1];
        for (seated, second) in [(false, 2), (true, 3)] {
            let mut tut = Tutorial::new(true);
            tut.stage = tut.stages.iter().position(|s| *s == Stage::Twins).unwrap();
            for (bar, together, motion) in [(2, 0, &intro[..]), (7, second, &still[..]), (12, 6, &reach[..])] {
                let chart = tut.chart(bar);
                chart.validate().unwrap();
                let arena = Arena { seated, ..Arena::default() };
                let mut judge = Judge::new(&chart, 48_000, arena);
                let mut shots = Vec::new();
                if motion.len() == 4 {
                    assert!(chart.notes.iter().all(|n| n.tick % BAR == 0));
                }
                let mut moves = [0; 2];
                for (i, pair) in judge.targets().chunks_exact(2).enumerate() {
                    let mut moving = 0;
                    for (side, t) in pair.iter().enumerate() {
                        if i > 0 && t.bearing != judge.targets()[2 * (i - 1) + side].bearing {
                            moves[side] += 1;
                            moving += 1;
                        }
                        let hand = [Hand::Left, Hand::Right][side];
                        let origin = arena.head + v3([-0.2, 0.2][side], -0.3, -0.3);
                        // Both on target and in the note window, but the
                        // last pairs land just outside the pairing gap.
                        let gap = i64::from(TWIN_GAP_MS) + i64::from(i >= together);
                        let frame = t.frame + if side == 0 { 0 } else { gap * 48 };
                        let dir = judge.position(t, frame) - origin;
                        shots.push(Shot { frame, hand, ray: Ray { origin, dir } });
                    }
                    assert_eq!(moving, motion[i]);
                }
                if bar == 12 {
                    assert!(moves.into_iter().all(|n| n >= 3));
                }
                let mut out = Vec::new();
                judge.update(&shots, judge.last_frame() + 48_000, &mut out);
                let mut score = ScoreState::new(chart.difficulty, true);
                for o in &out {
                    score.apply(o);
                }
                assert_eq!(chart.notes.len(), motion.len());
                assert_eq!(score.miss as usize, motion.len() - together);
                if together == 3 || together == 6 {
                    assert_eq!(tut.finish(&score, 0.0), Verdict::Passed);
                    break;
                }
                assert_eq!(tut.finish(&score, 0.0), Verdict::Retry);
            }
            assert_eq!(tut.stage(), Stage::Bursts);
        }
    }

    #[test]
    fn one_hand_keeps_four_burst_sweeps_even_on_retries() {
        for hand in [Hand::Left, Hand::Right] {
            let mut t = Tutorial::new(false).one_handed(hand);
            while t.stage() != Stage::Bursts {
                assert_eq!(t.finish(&perfect_score(&t.chart(1)), 0.0), Verdict::Passed);
            }
            for bar in [12, 17] {
                let c = t.chart(bar);
                c.validate().unwrap();
                assert_eq!(perfect_score(&c).perfect, 14);
                assert!(c.notes.iter().all(|n| n.end_tick() < (bar + 4) * BAR));
                for pair in c.notes.chunks_exact(2) {
                    assert_eq!(pair[0].pip_cell(2) == pair[1].pip_cell(3), bar == 17);
                }
                assert_eq!(t.finish(&ScoreState::new(Difficulty::Easy, true), 0.0), Verdict::Retry);
            }
        }
    }

    #[test]
    fn bursts_need_offbeats_even_on_the_shorter_sweep() {
        use pulsefire_core::{chart::Hand, geom::Ray, judge::Shot};

        for seated in [false, true] {
            for hand in [Hand::Left, Hand::Right] {
                let mut tut = Tutorial::new(true);
                while tut.stage() != Stage::Bursts {
                    assert_eq!(tut.finish(&perfect_score(&tut.chart(1)), 0.0), Verdict::Passed);
                }
                for (bar, offbeats) in [(21, false), (26, false), (31, true)] {
                    let chart = tut.chart(bar);
                    chart.validate().unwrap();
                    for pair in chart.notes.chunks_exact(2) {
                        let end = pair[1].pip_cell(3);
                        assert_eq!(end == pair[0].pip_cell(2), bar != 21);
                    }
                    let arena = Arena { seated, ..Arena::default() };
                    let mut judge = Judge::new(&chart, 48_000, arena);
                    let x = if hand == Hand::Left { -0.2 } else { 0.2 };
                    let origin = arena.head + v3(x, -0.3, -0.3);
                    let mut shots = Vec::new();
                    let beat = chart.tempo.tick_to_frame(BEAT, 48_000);
                    for t in judge.targets() {
                        if offbeats || t.frame % beat == 0 {
                            let dir = judge.position(t, t.frame) - origin;
                            shots.push(Shot { frame: t.frame, hand, ray: Ray { origin, dir } });
                        }
                    }
                    let mut out = Vec::new();
                    judge.update(&shots, judge.last_frame() + 48_000, &mut out);
                    let mut score = ScoreState::new(chart.difficulty, true);
                    for o in &out {
                        score.apply(o);
                    }
                    assert_eq!(score.perfect, if offbeats { 14 } else { 10 });
                    assert_eq!(tut.finish(&score, bar as f64), if offbeats { Verdict::Passed } else { Verdict::Retry });
                }
            }
        }
    }

    #[test]
    fn tough_needs_plate_followups_shards_and_weak_spots() {
        use pulsefire_core::geom::Ray;
        use pulsefire_core::judge::{Form, Shot};

        for seated in [false, true] {
            for mode in [None, Some(Hand::Left), Some(Hand::Right)] {
                let mut tut = Tutorial::new(true);
                if let Some(hand) = mode {
                    tut = tut.one_handed(hand);
                }
                while tut.stage() != Stage::Tough {
                    assert_eq!(tut.finish(&perfect_score(&tut.chart(1)), 0.0), Verdict::Passed);
                }
                for bar in [26, 32] {
                    let chart = tut.chart(bar);
                    chart.validate().unwrap();
                    let arena = Arena { seated, ..Arena::default() };
                    let notes = &chart.notes;
                    let retry = bar == 32;
                    assert_eq!(notes[0].pip_cell(0) == notes[1].pip_cell(0), retry);
                    assert_ne!(notes[1].pip_cell(0), notes[2].pip_cell(0));
                    let first_right = |n: &Note| n.pip_cell(1).0 > f32::from(n.col);
                    assert_eq!(first_right(&notes[2]), !retry);
                    assert!(!first_right(&notes[3]));
                    assert!(notes[3].pip_cell(2).0 > 3.0 && notes[4].col > 3);
                    let play = |skip: fn(Form, u8) -> bool| {
                        let mut judge = Judge::new(&chart, 48_000, arena);
                        let mut shots = Vec::new();
                        for t in judge.targets() {
                            if skip(t.form, t.sub) {
                                continue;
                            }
                            let hand = mode.unwrap_or(if t.az < 0.0 { Hand::Left } else { Hand::Right });
                            let x = if hand == Hand::Left { -0.2 } else { 0.2 };
                            let origin = arena.head + v3(x, -0.3, -0.3);
                            let dir = judge.position(t, t.frame) - origin;
                            shots.push(Shot { frame: t.frame, hand, ray: Ray { origin, dir } });
                        }
                        let mut out = Vec::new();
                        judge.update(&shots, judge.last_frame() + 48_000, &mut out);
                        let mut score = ScoreState::new(chart.difficulty, true);
                        for o in &out {
                            score.apply(o);
                        }
                        score
                    };
                    assert_eq!(play(|_, _| false).perfect, 14);
                    let plates = play(|f, k| matches!(f, Form::Armour { .. }) && k > 0);
                    let shards = play(|f, _| matches!(f, Form::Shard { .. }));
                    let guards = play(|f, _| matches!(f, Form::Guard { .. }));
                    assert_eq!([plates.miss, shards.miss, guards.miss], [3, 4, 3]);
                    for score in [&plates, &shards, &guards] {
                        assert!(!passed(Stage::Tough, score));
                    }
                    let slips = play(|f, _| matches!(f, Form::Shard { first: false }));
                    assert_eq!(slips.perfect, 12);
                    assert!(passed(Stage::Tough, &slips));
                    if bar == 26 {
                        assert_eq!(tut.finish(&guards, 0.0), Verdict::Retry);
                    } else {
                        assert_eq!(tut.finish(&slips, 1.0), Verdict::Passed);
                    }
                }
            }
        }
    }

    #[test]
    fn one_hand_mix_keeps_the_sweeps_and_crossing() {
        use pulsefire_core::{geom::Ray, judge::{Input, InputKind}};

        for hand in [Hand::Left, Hand::Right] {
            let mut tut = Tutorial::new(false).one_handed(hand);
            while tut.stage() != Stage::Mix {
                assert_eq!(tut.finish(&perfect_score(&tut.chart(1)), 0.0), Verdict::Passed);
            }
            let chart = tut.chart(42);
            chart.validate().unwrap();
            let moves: Vec<_> = chart.notes.iter().filter_map(|n| match n.shape {
                Shape::Hold { path, len: 2, .. } => Some((path[1].0 - path[0].0, path[1].1 - path[0].1)),
                _ => None,
            }).collect();
            assert_eq!(moves, [(2.0, 0.0), (-1.0, 1.0), (1.0, 1.0)]);
            let sweeps: Vec<_> = chart.notes.iter().filter_map(|n| match n.shape {
                Shape::Burst { n, step, .. } => Some((n, step)),
                _ => None,
            }).collect();
            assert_eq!(sweeps, [(3, BEAT), (3, BEAT), (2, BEAT)]);
            assert!(chart.notes.iter().any(|n| matches!(n.shape, Shape::Split { .. })));
            assert!(chart.notes.iter().any(|n| matches!(n.shape, Shape::Armour { .. })));
            let play = |seated, heads_only| {
                let arena = Arena { seated, ..Arena::default() };
                let mut j = Judge::new(&chart, 48_000, arena);
                let origin = arena.head + v3(if hand == Hand::Left { -0.2 } else { 0.2 }, -0.3, -0.3);
                let mut inputs = Vec::new();
                let mut ready = 0;
                for t in j.targets().iter().filter(|t| t.kind != NoteKind::Mine) {
                    if heads_only && t.sub > 0 {
                        continue;
                    }
                    assert!(t.frame >= ready);
                    let ray = Ray { origin, dir: j.position(t, t.frame) - origin };
                    inputs.push(Input { hand, frame: t.frame, kind: InputKind::Press, ray });
                    let mut end = t.frame;
                    if let Some(h) = j.holds().iter().find(|h| h.id == t.id) {
                        end = h.end;
                        for frame in (h.start + 480..=end).step_by(480) {
                            let ray = Ray { origin, dir: j.hold_cursor(h, frame) - origin };
                            inputs.push(Input { hand, frame, kind: InputKind::Aim, ray });
                        }
                    }
                    inputs.push(Input { hand, frame: end + 480, kind: InputKind::Release, ray });
                    ready = end + 24_000;
                }
                let mut out = Vec::new();
                j.update_inputs(&inputs, j.last_frame() + 48_000, &mut out);
                let mut score = ScoreState::new(chart.difficulty, true);
                for o in &out {
                    score.apply(o);
                }
                score
            };
            for seated in [false, true] {
                let score = play(seated, false);
                assert_eq!(score.perfect, perfect_score(&chart).perfect);
                assert_eq!((score.mine_hit, score.ticks_dropped), (0, 0));
                assert_eq!(tut.clone().finish(&score, 0.0), Verdict::Done);

                // Eight pips, one plate follow-up and two shards.
                let missed = play(seated, true);
                assert_eq!(missed.miss, 11);
                assert_eq!(tut.clone().finish(&missed, 0.0), Verdict::Done);
            }
        }
    }

    #[test]
    fn mix_revisits_only_exhausted_lessons() {
        use pulsefire_core::{geom::Ray, judge::{Input, InputKind, Role}};

        for hand in [None, Some(Hand::Left), Some(Hand::Right)] {
            for (holds, twins) in [(false, false), (true, false), (false, true), (true, true)] {
                let mut tut = Tutorial::new(hand.is_some());
                if let Some(h) = hand {
                    tut = tut.one_handed(h);
                }
                let idle = ScoreState::new(Difficulty::Easy, true);
                while tut.stage() != Stage::Mix {
                    let fail = match tut.stage() {
                        Stage::Holds => holds,
                        Stage::Twins => twins,
                        _ => false,
                    };
                    if fail {
                        for v in [Verdict::Retry, Verdict::Retry, Verdict::MovedOn] {
                            assert_eq!(tut.finish(&idle, 0.0), v);
                        }
                    } else {
                        let mut score = perfect_score(&tut.chart(1));
                        score.obstacles_passed = if tut.stage() == Stage::Slug { 2 } else { 3 };
                        assert_eq!(tut.finish(&score, 0.0), Verdict::Passed);
                    }
                }
                let chart = tut.chart(57);
                chart.validate().unwrap();
                let mut clean = tut.clone();
                clean.results.fill(true);
                let original = clean.chart(57);
                assert_eq!(chart.notes.len(), original.notes.len());
                for (a, b) in chart.notes.iter().zip(&original.notes) {
                    assert_eq!((a.id, a.tick, a.end_tick(), a.kind), (b.id, b.tick, b.end_tick(), b.kind));
                    match a.shape {
                        Shape::Twin { col2, row2 } if twins => {
                            assert_eq!((a.col, a.row, col2, row2), (2, 3.0, 4, 3.0));
                        }
                        Shape::Hold { path, len, .. } if holds => match (a.tick - 57 * BAR) / BEAT {
                            8 => assert_eq!(len, 1),
                            24 => {
                                assert_eq!(len, 2);
                                assert_eq!(path[0].0, path[1].0);
                                assert_ne!(path[0].1, path[1].1);
                            }
                            _ => assert_eq!(a, b),
                        },
                        _ => assert_eq!(a, b),
                    }
                }
                if !holds || !twins {
                    continue;
                }
                for seated in [false, true] {
                    let arena = Arena { seated, ..Arena::default() };
                    let mut j = Judge::new(&chart, 48_000, arena);
                    let mut inputs = Vec::new();
                    // Keep both guns on the first pair for every twin.
                    // Sustain the opening hold without moving the ray.
                    let mut pair = [None; 2];
                    for t in j.targets() {
                        let (gun, end) = match t.role {
                            Role::TwinHalf { .. } => ([Hand::Left, Hand::Right][t.sub as usize], t.frame),
                            Role::HoldHead { hold: 0 } => (hand.unwrap_or(Hand::Right), j.holds()[0].end),
                            _ => continue,
                        };
                        let origin = arena.head + v3(if gun == Hand::Left { -0.2 } else { 0.2 }, -0.3, -0.3);
                        let mut ray = Ray { origin, dir: j.position(t, t.frame) - origin };
                        if matches!(t.role, Role::TwinHalf { .. }) {
                            ray = *pair[t.sub as usize].get_or_insert(ray);
                        }
                        inputs.push(Input { frame: t.frame, hand: gun, kind: InputKind::Press, ray });
                        inputs.push(Input { frame: end + 480, hand: gun, kind: InputKind::Release, ray });
                    }
                    inputs.sort_by_key(|i| i.frame);
                    let mut out = Vec::new();
                    j.update_inputs(&inputs, j.last_frame() + 48_000, &mut out);
                    let mut score = idle.clone();
                    for o in &out {
                        score.apply(o);
                    }
                    assert_eq!(score.perfect, if hand.is_some() { 1 } else { 6 });
                    assert_eq!(score.ticks_held, 6);
                    assert_eq!(tut.clone().finish(&score, 0.0), Verdict::Done);
                }
            }
        }
    }

    #[test]
    fn retries_then_moves_on_and_ends_after_the_mix() {
        let idle = ScoreState::new(Difficulty::Easy, true);
        let mut t = Tutorial::new(true);
        assert_eq!(t.stage(), Stage::Pulse);
        assert_eq!(t.finish(&idle, 0.0), Verdict::Retry);
        assert_eq!(t.try_no(), 2);
        assert_eq!(t.finish(&idle, 1.0), Verdict::Retry);
        assert_eq!(t.finish(&idle, 2.0), Verdict::MovedOn);
        assert_eq!((t.stage(), t.try_no()), (Stage::Colours, 1));
        for st in &STAGES[1..STAGES.len() - 1] {
            let mut s = perfect_score(&stage_chart(*st, 0));
            s.obstacles_passed = if *st == Stage::Slug { 2 } else { 3 };
            assert_eq!(t.finish(&s, 3.0), Verdict::Passed, "{st:?}");
        }
        assert_eq!(t.stage(), Stage::Mix);
        assert!(!t.done());
        assert_eq!(t.finish(&idle, 4.0), Verdict::Done);
        assert!(t.done());
        assert_eq!(t.results, vec![false, true, true, true, true, true, true, true, true, true, true]);
    }

    #[test]
    fn dodge_lesson_has_a_wall_each_way_then_a_beam_and_needs_all_three() {
        let mut t = Tutorial::new(true);
        assert!(t.obstacles(4, 48_000, false).is_empty(), "only in its lesson");
        t.stage = STAGES.iter().position(|&s| s == Stage::Dodge).unwrap();
        let kinds = |seated| t.obstacles(4, 48_000, seated).iter().map(|o| o.kind).collect::<Vec<_>>();
        assert_eq!(kinds(false), [Kind::WallLeft, Kind::WallRight, Kind::Beam]);
        assert_eq!(kinds(true), [Kind::WallLeft, Kind::WallRight, Kind::WallLeft]);
        // Each on a downbeat, two beats from any shot.
        let shots: Vec<i64> = Judge::new(&t.chart(4), 48_000, Arena::default()).targets().iter().map(|t| t.frame).collect();
        for o in t.obstacles(4, 48_000, false) {
            assert_eq!(o.frame % 128_000, 0);
            assert!(shots.iter().all(|f| (f - o.frame).abs() >= 64_000));
        }
        let mut s = perfect_score(&t.chart(4));
        s.obstacles_passed = 3;
        assert!(passed(Stage::Dodge, &s));
        s.obstacles_passed = 2;
        assert!(!passed(Stage::Dodge, &s));
        (s.obstacles_passed, s.obstacles_hit) = (2, 1);
        assert!(!passed(Stage::Dodge, &s));
        // OBSTACLES off: no such lesson, and the tutorial still ends.
        let mut off = Tutorial::new(false);
        let mut seen = Vec::new();
        while !off.done() {
            seen.push(off.stage());
            off.finish(&perfect_score(&off.chart(1)), 0.0);
        }
        assert_eq!(seen.len(), STAGES.len() - 2);
        assert!(!seen.contains(&Stage::Dodge) && !seen.contains(&Stage::Slug) && seen.last() == Some(&Stage::Mix));
    }

    #[test]
    fn slug_lesson_sends_one_from_each_side_with_nothing_else_to_shoot() {
        let t = Tutorial::warm_up(later_bits([Stage::Slug]), None).unwrap();
        for seated in [false, true] {
            let slugs = t.obstacles(4, 48_000, seated);
            let side = |o: &Obstacle| match o.kind {
                Kind::Slug { az, .. } => az.signum(),
                _ => panic!("{o:?}"),
            };
            assert_eq!(slugs.iter().map(side).collect::<Vec<_>>(), [1, -1]);
            let judge = Judge::new(&t.chart(4), 48_000, Arena { seated, ..Arena::default() });
            for o in &slugs {
                // Two seconds and more to see it, aim and shoot.
                assert!(o.frame - o.fired(48_000) > 2 * 48_000);
                assert!(judge.targets().iter().all(|t| t.frame < o.fired(48_000) || t.frame > o.frame));
            }
        }
        let mut s = perfect_score(&t.chart(4));
        (s.obstacles_passed, s.obstacles_hit) = (2, 0);
        assert!(passed(Stage::Slug, &s));
        (s.obstacles_passed, s.obstacles_hit) = (1, 1);
        assert!(!passed(Stage::Slug, &s));
    }

    #[test]
    fn dodge_retries_follow_the_last_failure() {
        use pulsefire_core::{
            geom::Ray,
            judge::{Input, Shot},
        };

        for seated in [false, true] {
            for mode in [None, Some(Hand::Left), Some(Hand::Right)] {
                let mut tut = Tutorial::new(true);
                if let Some(h) = mode {
                    tut = tut.one_handed(h);
                }
                tut.stage = tut.stages.iter().position(|&s| s == Stage::Dodge).unwrap();
                let play = |t: &Tutorial, bar, collide: bool, misses: usize| {
                    let chart = t.chart(bar);
                    chart.validate().unwrap();
                    let arena = Arena {
                        seated,
                        ..Arena::default()
                    };
                    let mut judge = Judge::new(&chart, 48_000, arena);
                    judge.set_obstacles(t.obstacles(bar, 48_000, seated));
                    let mut inputs = Vec::new();
                    for (i, o) in judge.obstacles().list().iter().enumerate() {
                        let at = if collide && i == 2 {
                            arena.head
                        } else {
                            arena.head + o.way_out()
                        };
                        inputs.push(Input::head(o.frame, at));
                    }
                    for (i, target) in judge.targets().iter().enumerate().skip(misses) {
                        let hand =
                            mode.unwrap_or(if i % 2 == 0 { Hand::Left } else { Hand::Right });
                        let origin = arena.head
                            + v3(if hand == Hand::Left { -0.2 } else { 0.2 }, -0.3, -0.3);
                        let dir = judge.position(target, target.frame) - origin;
                        inputs.push(
                            Shot {
                                frame: target.frame,
                                hand,
                                ray: Ray { origin, dir },
                            }
                            .into(),
                        );
                    }
                    let mut out = Vec::new();
                    judge.update_inputs(&inputs, judge.last_frame() + 48_000, &mut out);
                    let mut score = ScoreState::new(chart.difficulty, true);
                    for o in &out {
                        score.apply(o);
                    }
                    assert_eq!(score.miss as usize, misses);
                    assert_eq!(score.obstacles_hit, u32::from(collide));
                    score
                };

                let collision = play(&tut, 32, true, 0);
                assert_eq!(tut.finish(&collision, 0.0), Verdict::Retry);
                let beats = |bar, t: &Tutorial| {
                    t.chart(bar)
                        .notes
                        .iter()
                        .map(|n| (n.tick - bar * BAR) / BEAT)
                        .collect::<Vec<_>>()
                };
                assert_eq!(beats(38, &tut), [0, 2, 14]);
                assert!(passed(Stage::Dodge, &play(&tut, 38, false, 1)));
                let aim = play(&tut, 38, false, 2);
                assert_eq!(tut.finish(&aim, 1.0), Verdict::Retry);
                assert_eq!(beats(44, &tut), [0, 2, 6, 10, 14]);
                assert!(tut.chart(44).notes.iter().all(|n| n.col == 3));
                assert!(!passed(Stage::Dodge, &play(&tut, 44, false, 2)));
                let clear = play(&tut, 44, false, 1);
                assert_eq!(tut.finish(&clear, 2.0), Verdict::Passed);
                assert_eq!(tut.stage(), Stage::Slug);
            }
        }
    }

    #[test]
    fn practice_track_outlasts_the_worst_case() {
        // Each attempt plus up to two bars of lead-in/gap.
        let worst: u64 = STAGES.iter().map(|s| if *s == Stage::Mix { s.bars() + 2 } else { u64::from(MAX_TRIES) * (s.bars() + 2) }).sum();
        assert!(practice_bars() >= worst + 2, "{} bars < {}", practice_bars(), worst + 2);
        let spec = practice_spec();
        assert_eq!(spec.bpm_milli, CATALOGUE[0].bpm_milli);
        assert_eq!(TempoMap::constant(spec.bpm_milli).tick_to_frame(BAR, 48_000), 128_000);
    }

    const HANDS: [[f32; 3]; 2] = [[0.10, 0.85, 1.00], [1.00, 0.62, 0.12]];

    #[test]
    fn colours_lesson_draws_l_and_r_in_the_chosen_hand_colours() {
        let mut t = Tutorial::new(true);
        t.stage = STAGES.iter().position(|&s| s == Stage::Colours).expect("colours stage");
        let (mag, grn) = ([1.00, 0.36, 0.90], [0.20, 0.95, 0.40]);
        let mut q = Vec::new();
        t.overlay(v3(0.0, 1.6, 0.0), 0.0, 0.29, 0.0, [mag, grn], &mut q);
        let has = |c: [f32; 3]| q.iter().any(|q| q.colour == [c[0], c[1], c[2], 1.0]);
        assert!(has(mag) && has(grn), "L/R follow HAND COLOURS");
        assert!(!has(HANDS[0]), "no default cyan left over");
    }

    #[test]
    fn warm_up_keeps_the_actual_result_and_reason() {
        let mut s = ScoreState::new(Difficulty::Easy, true);
        s.perfect = 8;
        for shot in [0, 1] {
            let mut t = Tutorial::warm_up(later_bits([Stage::Mines]), None).unwrap();
            s.mine_hit = shot;
            // A warm-up may be tried again before it moves on.
            for _ in 1..MAX_TRIES {
                if shot == 1 {
                    assert_eq!(t.finish(&s, 1.0), Verdict::Retry);
                }
            }
            assert_eq!(t.finish(&s, 1.0), Verdict::Done);
            assert_eq!(t.last_verdict(), Some(if shot == 0 { Verdict::Passed } else { Verdict::MovedOn }));
            assert_eq!(t.report.starts_with(b"MINES SHOT 1 NEED 0  NO PENALTY"), shot == 1);
        }
    }

    #[test]
    fn overlay_draws_label_pips_and_flash() {
        let mut t = Tutorial::new(true);
        let head = v3(0.0, 1.6, 0.0);
        let mut q = Vec::new();
        t.overlay(head, 0.0, 0.29, 0.0, HANDS, &mut q);
        assert!(q.len() > STAGES.len());
        assert!(q.iter().all(|q| q.pos[2] < -6.0 && q.pos[1] < 0.5), "panel sits low and ahead");
        // The label and the report end above the row of pips.
        let gap = |q: &[Quad]| {
            let (text, pips) = q.split_at(q.len() - STAGES.len());
            let foot = text.iter().map(|q| q.pos[1] - q.size[1] / 2.0).fold(f32::INFINITY, f32::min);
            foot - pips.iter().map(|q| q.pos[1] + q.size[1] / 2.0).fold(f32::NEG_INFINITY, f32::max)
        };
        assert!(gap(&q) > 0.08, "label to pips {:.3} m", gap(&q));
        let mut passed = Tutorial::new(true);
        passed.flash = Some((Verdict::Passed, 5.0));
        q.clear();
        passed.overlay(head, 0.0, 0.29, 5.0, HANDS, &mut q);
        assert!(gap(&q) > 0.0, "flash to pips {:.3} m", gap(&q));
        let idle = ScoreState::new(Difficulty::Easy, true);
        t.finish(&idle, 10.0);
        let mut a = Vec::new();
        t.overlay(head, 0.0, 0.29, 10.1, HANDS, &mut a);
        let mut b = Vec::new();
        t.overlay(head, 0.0, 0.29, 10.0 + FLASH_SECS + 0.1, HANDS, &mut b);
        // RETRY (red text) replaces the label, then the white label returns.
        let red = [1.0, 0.35, 0.30, 1.0];
        let white = [0.9, 0.93, 1.0, 1.0];
        assert!(a.iter().any(|q| q.colour == red) && !a.iter().any(|q| q.colour == white));
        assert!(b.iter().any(|q| q.colour == white) && !b.iter().any(|q| q.colour == red));
    }
}
