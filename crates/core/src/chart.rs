//! Chart format v1 (`.pfc`), parsing, validation and canonical text
//! (docs/GAME_DESIGN.md §5).
//!
//! ```text
//! pulsefire-chart 1
//! song ember-relay
//! title Ember Relay          # optional display title
//! seed 0x5EED0002
//! difficulty hard
//! ppq 480
//! tempo 0 112.0              # tick bpm (decimal, up to 3 places)
//! meter 0 4/4
//! lead 1.25                  # optional approach seconds override
//! windows 32 60 95           # optional ms override: perfect great good
//! radius 0.36                # optional hit radius override
//! # kind tick id hand cell
//! tap   1920 1 any d2
//! tap   2400 2 L   b1
//! twin  2880 3 -   b2,f2               # left-hand cell, right-hand cell
//! hold  3840 4 R   e3 dur=960 path=e3>f3>f2
//! burst 5760 5 any c2 n=4 step=120 dir=+1,0
//! mine  6720 6 -   d3
//! ```
//! Lock-point cells: columns `a`-`g` = -36..+36 degrees yaw in 12 degree
//! steps, rows `1`-`4` = -10..+26 degrees pitch in 12 degree steps;
//! fractional rows are allowed (`c2.5`).
//!
//! * `twin`: two shells, the first cell for the left hand and the second for
//!   the right; judged as one note.
//! * `hold`: a head plus a sustain of `dur` ticks. The optional `path` lists
//!   up to [`MAX_PATH`] cells (starting at the head cell) visited at equal time
//!   intervals. Ticks score every eighth note ([`HOLD_TICK`]).
//! * `burst`: a head plus `n` (2..=8) pips, `step` ticks apart (eighths or
//!   sixteenths), each offset by `dir` cells (column, row; fractions allowed)
//!   from the previous one.
//! * `armour`: takes `n` (1..=3) more hits in the same place, `step` ticks
//!   apart (an eighth to two beats).
//! * `split`: breaks into two, shot `step` ticks apart, the first `dir` cells
//!   away and the second as far on the other side.
//! * `guard`: a tap with a `shield=L` or `shield=R` beside its weak spot.
//!
//! Obstacles (GAME_DESIGN §2) are worked out from the notes unless the chart
//! places its own: `obstacle <tick> left|right|beam`, one per line, on a beat
//! and in order. `left` and `right` name the side the wall fills (lean the
//! other way), `beam` is overhead (duck). Seated players get a wall instead
//! of a beam, and OBSTACLES LOW keeps about every second one
//! ([`crate::obstacle`]).

use crate::obstacle::Kind as ObstacleKind;
use crate::sha256::{hex, Sha256};
use crate::tempo::{TempoChange, TempoError, TempoMap, PPQ};

pub const FORMAT_VERSION: u32 = 1;
/// Upper bound on chart length; keeps maths comfortably in range.
pub const MAX_TICK: u64 = 1 << 32;
pub const COLUMNS: u8 = 7;
/// Most cells in a hold path (head cell included).
pub const MAX_PATH: usize = 8;
/// Hold tick spacing in ticks: an eighth note at PPQ 480.
pub const HOLD_TICK: u64 = PPQ as u64 / 2;
/// Longest hold, in ticks: 64 beats. The judge keeps one frame per
/// [`HOLD_TICK`] of every hold, so a hold to the end of time was millions of
/// them (gigabytes for a few). Songs and lessons hold for 6 beats at most.
pub const MAX_HOLD_TICKS: u64 = 64 * PPQ as u64;
/// Pip count limits for bursts.
pub const MIN_PIPS: u8 = 2;
pub const MAX_PIPS: u8 = 8;
/// Most hits after the first on an armoured target.
pub const MAX_PLATES: u8 = 3;

/// Note shape beyond a single shell. The hand restriction lives in
/// [`NoteKind`]; for `Twin` it is always `Any` (each half has its own hand).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Tap,
    /// Second shell (right hand); the note's own cell is the left-hand shell.
    Twin { col2: u8, row2: f32 },
    /// Path cells as (column, row); `path[0]` is the head cell.
    Hold { dur: u64, path: [(f32, f32); MAX_PATH], len: u8 },
    /// `n` pips after the head, `step` ticks apart, moving `dir` cells each.
    Burst { n: u8, step: u64, dir: (f32, f32) },
    /// Armoured: stays at the lock point and takes `n` more hits after the
    /// first, `step` ticks apart.
    Armour { n: u8, step: u64 },
    /// Splitter: the first hit leaves two small ones, shot `step` and twice
    /// `step` ticks later at `dir` cells from it and at the mirrored place.
    Split { step: u64, dir: (f32, f32) },
    /// Shielded: only the weak spot, on the cell itself, can be hit. The rest
    /// is behind a shield to its left or right.
    Guard { side: Hand },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Hand {
    Left = 0,
    Right = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoteKind {
    /// Pulse: either hand.
    Any,
    Left,
    Right,
    /// Void mine: do not shoot.
    Mine,
}

impl NoteKind {
    pub fn accepts(self, hand: Hand) -> bool {
        match self {
            NoteKind::Any | NoteKind::Mine => true,
            NoteKind::Left => hand == Hand::Left,
            NoteKind::Right => hand == Hand::Right,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Difficulty {
    Easy,
    Normal,
    Hard,
    Expert,
}

impl Difficulty {
    pub const ALL: [Difficulty; 4] = [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard, Difficulty::Expert];
    pub fn name(self) -> &'static str {
        match self {
            Difficulty::Easy => "easy",
            Difficulty::Normal => "normal",
            Difficulty::Hard => "hard",
            Difficulty::Expert => "expert",
        }
    }
    pub fn from_name(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.name() == s)
    }
    /// Approach time (spawn lead) in seconds.
    pub fn approach_secs(self) -> f32 {
        match self {
            Difficulty::Easy => 1.80,
            Difficulty::Normal => 1.50,
            Difficulty::Hard => 1.25,
            Difficulty::Expert => 1.05,
        }
    }
    /// Hit-volume radius in metres at the 7 m strike shell.
    pub fn target_radius(self) -> f32 {
        match self {
            Difficulty::Easy => 0.50,
            Difficulty::Normal => 0.42,
            Difficulty::Hard => 0.36,
            Difficulty::Expert => 0.30,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub id: u32,
    pub tick: u64,
    pub kind: NoteKind,
    /// Column index 0..7 (`a`..`g`).
    pub col: u8,
    /// Row 1.0..=4.0 (fractional allowed).
    pub row: f32,
    pub shape: Shape,
}

/// (yaw, pitch) in degrees of a (possibly fractional) cell.
pub fn cell_angles(col: f32, row: f32, seated: bool) -> (f32, f32) {
    let c = col - 3.0;
    let r = row - 1.0;
    if seated {
        (c * 8.0, -14.0 + r * 28.0 / 3.0)
    } else {
        (c * 12.0, -10.0 + r * 12.0)
    }
}

fn fmt_cell(col: f32, row: f32) -> String {
    CellText(col, row).to_string()
}

/// A cell as chart text (`c2`, `d2.5`), without a heap string.
struct CellText(f32, f32);

impl std::fmt::Display for CellText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (col, row) = (self.0, self.1);
        if col.fract() == 0.0 && (0.0..7.0).contains(&col) {
            write!(f, "{}{}", (b'a' + col as u8) as char, row)
        } else {
            // Fractional columns only arise inside bursts and are never written.
            write!(f, "{col}:{row}")
        }
    }
}

/// A burst direction component with an explicit sign (`+1`, `-0.5`).
struct Signed(f32);

impl std::fmt::Display for Signed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0 >= 0.0 {
            write!(f, "+{}", self.0)
        } else {
            write!(f, "{}", self.0)
        }
    }
}

/// A milli value as `format_milli` writes it, without a heap string.
struct Milli(u32);

impl std::fmt::Display for Milli {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (int, mut frac, mut width) = (self.0 / 1000, self.0 % 1000, 3);
        if frac == 0 {
            return write!(f, "{int}.0");
        }
        while frac % 10 == 0 {
            frac /= 10;
            width -= 1;
        }
        write!(f, "{int}.{frac:0width$}")
    }
}

impl Note {
    /// (yaw, pitch) in degrees of the lock point; seated mode compresses to
    /// +-24 degrees yaw and -14..+14 pitch.
    pub fn angles(&self, seated: bool) -> (f32, f32) {
        cell_angles(f32::from(self.col), self.row, seated)
    }
    pub fn cell(&self) -> String {
        fmt_cell(f32::from(self.col), self.row)
    }
    /// A plain single-shell note.
    pub fn tap(id: u32, tick: u64, kind: NoteKind, col: u8, row: f32) -> Note {
        Note { id, tick, kind, col, row, shape: Shape::Tap }
    }
    /// Last tick this note occupies (hold end, last pip).
    pub fn end_tick(&self) -> u64 {
        match self.shape {
            Shape::Tap | Shape::Twin { .. } => self.tick,
            Shape::Hold { dur, .. } => self.tick.saturating_add(dur),
            Shape::Burst { n, step, .. } | Shape::Armour { n, step } => self.tick.saturating_add(u64::from(n) * step),
            Shape::Split { step, .. } => self.tick.saturating_add(2 * step),
            Shape::Guard { .. } => self.tick,
        }
    }
    /// Further shots after the head, and the ticks between them.
    pub fn pips(&self) -> (u8, u64) {
        match self.shape {
            Shape::Burst { n, step, .. } | Shape::Armour { n, step } => (n, step),
            Shape::Split { step, .. } => (2, step),
            _ => (0, 0),
        }
    }
    /// Cell (column, row) of pip `k` (0 = head).
    pub fn pip_cell(&self, k: u8) -> (f32, f32) {
        match self.shape {
            Shape::Burst { dir, .. } => (f32::from(self.col) + dir.0 * f32::from(k), self.row + dir.1 * f32::from(k)),
            Shape::Split { dir, .. } if k > 0 => {
                let sign = if k == 1 { 1.0 } else { -1.0 };
                (f32::from(self.col) + dir.0 * sign, self.row + dir.1 * sign)
            }
            _ => (f32::from(self.col), self.row),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Chart {
    pub song: String,
    pub title: String,
    pub difficulty: Difficulty,
    pub seed: u64,
    pub tempo: TempoMap,
    pub lead: Option<f32>,
    pub windows_ms: Option<(u32, u32, u32)>,
    pub radius: Option<f32>,
    pub notes: Vec<Note>,
    /// Hand-placed obstacles: (tick it passes the player on, kind), in tick
    /// order. Empty: they are worked out from the notes.
    pub obstacles: Vec<(u64, ObstacleKind)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChartError {
    BadHeader,
    UnsupportedVersion(u32),
    Syntax { line: usize, msg: &'static str },
    Unsupported { line: usize, kind: String },
    Missing(&'static str),
    Tempo(TempoError),
    DuplicateId(u32),
    Unordered { id: u32 },
    TickRange { id: u32 },
    CellRange { id: u32 },
    /// Hold duration (0 or past [`MAX_HOLD_TICKS`]), burst count/step or
    /// path length out of range, a hold path that does not start on the
    /// note's own cell, a mine with a shape, or a twin for one hand.
    ShapeRange { id: u32 },
    NoNotes,
    /// An `obstacle` line off the beat, past [`MAX_TICK`], or not after the
    /// one before it.
    ObstacleTick { tick: u64 },
    /// A `lead`, `radius` or `windows` value the judge cannot use: not
    /// positive and finite, or past [`MAX_LEAD_S`], [`MAX_RADIUS_M`] or
    /// [`MAX_WINDOW_MS`]. Tighter limits (authored charts) are the caller's.
    Tuning(&'static str),
    /// Something built in code that chart text cannot say, so `parse` would
    /// read its text back as another chart or refuse it: a `song` or `title`
    /// with a `#`, a control character or space at either end, or a slug
    /// among the placed obstacles (`"slug"`).
    Unwritable(&'static str),
}

/// Longest approach time a chart may ask for, seconds.
pub const MAX_LEAD_S: f32 = 60.0;
/// Largest hit radius a chart may ask for, metres.
pub const MAX_RADIUS_M: f32 = 10.0;
/// Widest timing window a chart may ask for, milliseconds.
pub const MAX_WINDOW_MS: u32 = 10_000;

impl ObstacleKind {
    /// Its word in an `obstacle` line: the side a wall fills, or `beam`.
    pub fn word(self) -> &'static str {
        match self {
            ObstacleKind::WallLeft => "left",
            ObstacleKind::WallRight => "right",
            ObstacleKind::Beam => "beam",
            // Worked out, never written in a chart.
            ObstacleKind::Slug { .. } => "slug",
        }
    }
    pub fn from_word(s: &str) -> Option<ObstacleKind> {
        [ObstacleKind::WallLeft, ObstacleKind::WallRight, ObstacleKind::Beam].into_iter().find(|k| k.word() == s)
    }
}

fn num<T: core::str::FromStr>(s: Option<&str>, line: usize, msg: &'static str) -> Result<T, ChartError> {
    s.and_then(|v| v.parse().ok()).ok_or(ChartError::Syntax { line, msg })
}

/// Parses "112", "112.5", "112.125" to thousandths exactly.
pub fn parse_milli(s: &str) -> Option<u32> {
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    if frac.len() > 3 || !frac.bytes().all(|b| b.is_ascii_digit()) || int.is_empty() {
        return None;
    }
    let i: u32 = int.parse().ok()?;
    let f: u32 = if frac.is_empty() { 0 } else { format!("{frac:0<3}").parse().ok()? };
    i.checked_mul(1000)?.checked_add(f)
}

pub fn format_milli(v: u32) -> String {
    Milli(v).to_string()
}

fn parse_seed(s: &str) -> Option<u64> {
    match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(h) => u64::from_str_radix(h, 16).ok(),
        None => s.parse().ok(),
    }
}

fn parse_signed(s: &str) -> Option<f32> {
    let v: f32 = s.strip_prefix('+').unwrap_or(s).parse().ok()?;
    v.is_finite().then_some(v)
}

fn parse_dir(s: &str) -> Option<(f32, f32)> {
    let (a, b) = s.split_once(',')?;
    Some((parse_signed(a)?, parse_signed(b)?))
}

/// `key=value` arguments after the cell.
fn take_arg<'a>(args: &mut Vec<&'a str>, key: &str) -> Option<&'a str> {
    let i = args.iter().position(|a| a.split_once('=').is_some_and(|(k, _)| k == key))?;
    Some(args.swap_remove(i).split_once('=')?.1)
}

fn parse_cell(s: &str) -> Option<(u8, f32)> {
    let mut ch = s.chars();
    let c = ch.next()?;
    if !('a'..='g').contains(&c) {
        return None;
    }
    let row: f32 = ch.as_str().parse().ok()?;
    Some((c as u8 - b'a', row))
}

impl Chart {
    pub fn parse(text: &str) -> Result<Chart, ChartError> {
        let mut lines = text
            .lines()
            .enumerate()
            .map(|(i, l)| (i + 1, l.split('#').next().unwrap_or("").trim()))
            .filter(|(_, l)| !l.is_empty());
        let (_, header) = lines.next().ok_or(ChartError::BadHeader)?;
        let mut h = header.split_whitespace();
        if h.next() != Some("pulsefire-chart") {
            return Err(ChartError::BadHeader);
        }
        let ver: u32 = num(h.next(), 1, "version")?;
        if ver != FORMAT_VERSION {
            return Err(ChartError::UnsupportedVersion(ver));
        }
        let (mut song, mut title, mut diff, mut seed) = (None, None, None, None);
        let (mut lead, mut windows, mut radius) = (None, None, None);
        let mut tempo = Vec::new();
        let mut notes = Vec::new();
        let mut obstacles = Vec::new();
        for (ln, l) in lines {
            let (key, rest) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
            let rest = rest.trim();
            let mut f = rest.split_whitespace();
            match key {
                "song" => song = Some(rest.to_string()),
                "title" => title = Some(rest.to_string()),
                "difficulty" => diff = Some(Difficulty::from_name(rest).ok_or(ChartError::Syntax { line: ln, msg: "difficulty" })?),
                "seed" => seed = Some(parse_seed(rest).ok_or(ChartError::Syntax { line: ln, msg: "seed" })?),
                "ppq" => {
                    if num::<u32>(Some(rest), ln, "ppq")? != PPQ {
                        return Err(ChartError::Syntax { line: ln, msg: "ppq must be 480" });
                    }
                }
                "tempo" => tempo.push(TempoChange {
                    tick: {
                        let tick = num(f.next(), ln, "tempo tick")?;
                        // Bound segment lengths before exact tempo arithmetic.
                        if tick > MAX_TICK {
                            return Err(ChartError::Syntax { line: ln, msg: "tempo tick" });
                        }
                        tick
                    },
                    bpm_milli: f.next().and_then(parse_milli).ok_or(ChartError::Syntax { line: ln, msg: "tempo bpm" })?,
                }),
                "meter" => {
                    if f.nth(1) != Some("4/4") {
                        return Err(ChartError::Unsupported { line: ln, kind: "meter other than 4/4".into() });
                    }
                }
                "lead" => lead = Some(num::<f32>(Some(rest), ln, "lead")?),
                "windows" => {
                    windows = Some((num(f.next(), ln, "windows")?, num(f.next(), ln, "windows")?, num(f.next(), ln, "windows")?))
                }
                "radius" => radius = Some(num::<f32>(Some(rest), ln, "radius")?),
                "obstacle" => {
                    let tick = num(f.next(), ln, "obstacle tick")?;
                    let kind = f.next().and_then(ObstacleKind::from_word).ok_or(ChartError::Syntax { line: ln, msg: "obstacle kind" })?;
                    if f.next().is_some() {
                        return Err(ChartError::Syntax { line: ln, msg: "unexpected obstacle arguments" });
                    }
                    obstacles.push((tick, kind));
                }
                "tap" | "mine" | "twin" | "hold" | "burst" | "armour" | "split" | "guard" => {
                    let syn = |msg| ChartError::Syntax { line: ln, msg };
                    let tick = num(f.next(), ln, "note tick")?;
                    let id = num(f.next(), ln, "note id")?;
                    let hand = f.next().ok_or(syn("note hand"))?;
                    let kind = match (key, hand) {
                        ("tap" | "hold" | "burst" | "armour" | "split" | "guard", "any") => NoteKind::Any,
                        ("tap" | "hold" | "burst" | "armour" | "split" | "guard", "L") => NoteKind::Left,
                        ("tap" | "hold" | "burst" | "armour" | "split" | "guard", "R") => NoteKind::Right,
                        ("mine", "-") => NoteKind::Mine,
                        ("twin", "-") => NoteKind::Any,
                        _ => return Err(syn("note hand")),
                    };
                    let cell = f.next().ok_or(syn("note cell"))?;
                    let mut args: Vec<&str> = f.collect();
                    let (cell, second) = match key {
                        "twin" => {
                            let (a, b) = cell.split_once(',').ok_or(syn("twin cells"))?;
                            (a, Some(parse_cell(b).ok_or(syn("note cell"))?))
                        }
                        _ => (cell, None),
                    };
                    let (col, row) = parse_cell(cell).ok_or(syn("note cell"))?;
                    let shape = match key {
                        "twin" => {
                            let (col2, row2) = second.expect("twin has two cells");
                            Shape::Twin { col2, row2 }
                        }
                        "hold" => {
                            let dur = take_arg(&mut args, "dur").and_then(|v| v.parse().ok()).ok_or(syn("hold dur"))?;
                            let mut path = [(0.0, 0.0); MAX_PATH];
                            path[0] = (f32::from(col), row);
                            let mut len = 1usize;
                            if let Some(p) = take_arg(&mut args, "path") {
                                for (i, c) in p.split('>').enumerate() {
                                    let (pc, pr) = parse_cell(c).ok_or(syn("hold path"))?;
                                    let cell = (f32::from(pc), pr);
                                    if i == 0 && cell == path[0] {
                                        continue;
                                    }
                                    if len == MAX_PATH {
                                        return Err(ChartError::ShapeRange { id });
                                    }
                                    path[len] = cell;
                                    len += 1;
                                }
                            }
                            Shape::Hold { dur, path, len: len as u8 }
                        }
                        "burst" => {
                            let n = take_arg(&mut args, "n").and_then(|v| v.parse().ok()).ok_or(syn("burst n"))?;
                            let step = take_arg(&mut args, "step").and_then(|v| v.parse().ok()).ok_or(syn("burst step"))?;
                            let dir = take_arg(&mut args, "dir").and_then(parse_dir).ok_or(syn("burst dir"))?;
                            Shape::Burst { n, step, dir }
                        }
                        "armour" => {
                            let n = take_arg(&mut args, "n").and_then(|v| v.parse().ok()).ok_or(syn("armour n"))?;
                            let step = take_arg(&mut args, "step").and_then(|v| v.parse().ok()).ok_or(syn("armour step"))?;
                            Shape::Armour { n, step }
                        }
                        "split" => {
                            let step = take_arg(&mut args, "step").and_then(|v| v.parse().ok()).ok_or(syn("split step"))?;
                            let dir = take_arg(&mut args, "dir").and_then(parse_dir).ok_or(syn("split dir"))?;
                            Shape::Split { step, dir }
                        }
                        "guard" => Shape::Guard {
                            side: match take_arg(&mut args, "shield") {
                                Some("L") => Hand::Left,
                                Some("R") => Hand::Right,
                                _ => return Err(syn("guard shield")),
                            },
                        },
                        _ => Shape::Tap,
                    };
                    if !args.is_empty() {
                        return Err(syn("unexpected note arguments"));
                    }
                    notes.push(Note { id, tick, kind, col, row, shape });
                }
                _ => return Err(ChartError::Syntax { line: ln, msg: "unknown key" }),
            }
        }
        let song = song.filter(|s| !s.is_empty()).ok_or(ChartError::Missing("song"))?;
        let chart = Chart {
            title: title.unwrap_or_else(|| song.clone()),
            song,
            difficulty: diff.ok_or(ChartError::Missing("difficulty"))?,
            seed: seed.ok_or(ChartError::Missing("seed"))?,
            tempo: TempoMap::new(&tempo).map_err(ChartError::Tempo)?,
            lead,
            windows_ms: windows,
            radius,
            notes,
            obstacles,
        };
        chart.validate()?;
        Ok(chart)
    }

    /// Invariants relied on by the judge: unique ids, non-decreasing ticks,
    /// cells on the grid, usable lead, radius and windows.
    pub fn validate(&self) -> Result<(), ChartError> {
        if self.song.is_empty() {
            return Err(ChartError::Missing("song"));
        }
        // `parse` cuts a line at `#` and trims it, and a line ends at a newline.
        let writable = |s: &str| !s.contains(|c: char| c == '#' || c.is_control()) && s.trim() == s;
        if !writable(&self.song) {
            return Err(ChartError::Unwritable("song"));
        }
        if !writable(&self.title) {
            return Err(ChartError::Unwritable("title"));
        }
        // A NaN radius can never be hit; a NaN, zero or huge lead gives no
        // approach or saturates it to `i64::MAX` frames.
        let usable = |v: f32, max: f32| v > 0.0 && v <= max;
        if self.lead.is_some_and(|l| !usable(l, MAX_LEAD_S)) {
            return Err(ChartError::Tuning("lead"));
        }
        if self.radius.is_some_and(|r| !usable(r, MAX_RADIUS_M)) {
            return Err(ChartError::Tuning("radius"));
        }
        if self.windows_ms.is_some_and(|(p, g, o)| [p, g, o].iter().any(|&w| w == 0 || w > MAX_WINDOW_MS)) {
            return Err(ChartError::Tuning("windows"));
        }
        if self.notes.is_empty() {
            return Err(ChartError::NoNotes);
        }
        let mut ids: Vec<u32> = self.notes.iter().map(|n| n.id).collect();
        ids.sort_unstable();
        if let Some(w) = ids.windows(2).find(|w| w[0] == w[1]) {
            return Err(ChartError::DuplicateId(w[0]));
        }
        let mut prev = 0;
        for n in &self.notes {
            if n.tick < prev {
                return Err(ChartError::Unordered { id: n.id });
            }
            if n.tick > MAX_TICK {
                return Err(ChartError::TickRange { id: n.id });
            }
            let on_grid = |c: f32, r: f32| (0.0..=f32::from(COLUMNS - 1)).contains(&c) && (1.0..=4.0).contains(&r);
            if !on_grid(f32::from(n.col), n.row) {
                return Err(ChartError::CellRange { id: n.id });
            }
            // The text has no hand for a mine's shape, and a twin's is `-`.
            let hand_fits = match n.shape {
                Shape::Tap => true,
                Shape::Twin { .. } => n.kind == NoteKind::Any,
                _ => n.kind != NoteKind::Mine,
            };
            if !hand_fits {
                return Err(ChartError::ShapeRange { id: n.id });
            }
            match n.shape {
                Shape::Tap | Shape::Guard { .. } => {}
                Shape::Twin { col2, row2 } => {
                    if !on_grid(f32::from(col2), row2) {
                        return Err(ChartError::CellRange { id: n.id });
                    }
                }
                Shape::Hold { dur, path, len } => {
                    // The text writes the path from the note's own cell.
                    if dur == 0 || dur > MAX_HOLD_TICKS || len == 0 || usize::from(len) > MAX_PATH || n.end_tick() > MAX_TICK || path[0] != (f32::from(n.col), n.row) {
                        return Err(ChartError::ShapeRange { id: n.id });
                    }
                    // Path cells are written as whole columns.
                    if path[..usize::from(len)].iter().any(|&(c, r)| !on_grid(c, r) || c.fract() != 0.0) {
                        return Err(ChartError::CellRange { id: n.id });
                    }
                }
                Shape::Burst { .. } | Shape::Armour { .. } | Shape::Split { .. } => {
                    let (pips, step) = n.pips();
                    let beat = PPQ as u64;
                    let (count, steps) = match n.shape {
                        Shape::Burst { .. } => (MIN_PIPS..=MAX_PIPS, beat / 4..=beat),
                        Shape::Armour { .. } => (1..=MAX_PLATES, beat / 2..=2 * beat),
                        _ => (2..=2, beat / 4..=beat),
                    };
                    if !count.contains(&pips) || !steps.contains(&step) || n.end_tick() > MAX_TICK {
                        return Err(ChartError::ShapeRange { id: n.id });
                    }
                    if (1..=pips).any(|k| {
                        let (c, r) = n.pip_cell(k);
                        !on_grid(c, r)
                    }) {
                        return Err(ChartError::CellRange { id: n.id });
                    }
                }
            }
            prev = n.tick;
        }
        let mut after = None;
        for &(tick, kind) in &self.obstacles {
            // Slugs are worked out at load and have no word of their own.
            if ObstacleKind::from_word(kind.word()) != Some(kind) {
                return Err(ChartError::Unwritable("slug"));
            }
            if tick % u64::from(PPQ) != 0 || tick > MAX_TICK || after.is_some_and(|a| tick <= a) {
                return Err(ChartError::ObstacleTick { tick });
            }
            after = Some(tick);
        }
        Ok(())
    }

    /// Canonical (normalised) text; `parse(to_text())` round-trips.
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        self.write_text(&mut s);
        s
    }

    /// Writes the canonical text into `s` without heap strings of its own
    /// (`hash` streams it into SHA-256 on the frame thread).
    pub fn write_text(&self, s: &mut impl std::fmt::Write) {
        let _ = writeln!(s, "pulsefire-chart {FORMAT_VERSION}");
        let _ = writeln!(s, "song {}", self.song);
        let _ = writeln!(s, "title {}", self.title);
        let _ = writeln!(s, "seed 0x{:08X}", self.seed);
        let _ = writeln!(s, "difficulty {}", self.difficulty.name());
        let _ = writeln!(s, "ppq {PPQ}");
        for t in self.tempo.changes() {
            let _ = writeln!(s, "tempo {} {}", t.tick, Milli(t.bpm_milli));
        }
        let _ = writeln!(s, "meter 0 4/4");
        if let Some(l) = self.lead {
            let _ = writeln!(s, "lead {l}");
        }
        if let Some((p, g, o)) = self.windows_ms {
            let _ = writeln!(s, "windows {p} {g} {o}");
        }
        if let Some(r) = self.radius {
            let _ = writeln!(s, "radius {r}");
        }
        for n in &self.notes {
            let hand = match n.kind {
                NoteKind::Any => "any",
                NoteKind::Left => "L",
                NoteKind::Right => "R",
                NoteKind::Mine => "-",
            };
            let (id, tick, cell) = (n.id, n.tick, CellText(f32::from(n.col), n.row));
            let _ = match n.shape {
                Shape::Tap if n.kind == NoteKind::Mine => writeln!(s, "mine {tick} {id} - {cell}"),
                Shape::Tap => writeln!(s, "tap {tick} {id} {hand} {cell}"),
                Shape::Twin { col2, row2 } => writeln!(s, "twin {tick} {id} - {cell},{}", CellText(f32::from(col2), row2)),
                Shape::Hold { dur, path, len } => {
                    let _ = write!(s, "hold {tick} {id} {hand} {cell} dur={dur}");
                    if len > 1 {
                        let _ = write!(s, " path=");
                        for (i, &(c, r)) in path[..usize::from(len)].iter().enumerate() {
                            let _ = write!(s, "{}{}", if i > 0 { ">" } else { "" }, CellText(c, r));
                        }
                    }
                    writeln!(s)
                }
                Shape::Armour { n: hits, step } => writeln!(s, "armour {tick} {id} {hand} {cell} n={hits} step={step}"),
                Shape::Split { step, dir } => writeln!(s, "split {tick} {id} {hand} {cell} step={step} dir={},{}", Signed(dir.0), Signed(dir.1)),
                Shape::Guard { side } => writeln!(s, "guard {tick} {id} {hand} {cell} shield={}", if side == Hand::Left { "L" } else { "R" }),
                Shape::Burst { n: pips, step, dir } => {
                    writeln!(s, "burst {tick} {id} {hand} {cell} n={pips} step={step} dir={},{}", Signed(dir.0), Signed(dir.1))
                }
            };
        }
        // Only charts that place their own write any, so every other
        // chart's text and hash are as before.
        for &(tick, kind) in &self.obstacles {
            let _ = writeln!(s, "obstacle {tick} {}", kind.word());
        }
    }

    /// SHA-256 of the canonical text; stored with scores and replays.
    pub fn hash(&self) -> [u8; 32] {
        let mut h = Sha256::default();
        self.write_text(&mut h);
        h.finish()
    }
    pub fn hash_hex(&self) -> String {
        hex(&self.hash())
    }

    /// Last tick any note occupies (hold ends and burst pips included).
    pub fn last_tick(&self) -> u64 {
        self.notes.iter().map(Note::end_tick).max().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
# a comment
pulsefire-chart 1
song test-song
seed 0x5EED0002
difficulty hard
ppq 480
tempo 0 112.0
tempo 1920 116.5
meter 0 4/4
tap 960 1 L b1
tap 960 2 R f1   # simultaneous
tap 1440 3 any d2.5
mine 2400 4 - d3
";

    #[test]
    fn hold_end_matches_wide_arithmetic() {
        let mut seed = 17u32;
        for _ in 0..64 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            // Anywhere, and within one longest hold of the end.
            let near_end = MAX_TICK - u64::from(seed) % MAX_HOLD_TICKS - 1;
            for tick in [u64::from(seed).max(2400), near_end] {
                let room = MAX_TICK - tick;
                for dur in [1, room, room + 1, MAX_HOLD_TICKS, u64::MAX - tick + 1, u64::MAX] {
                    let text = format!("{SAMPLE}hold {tick} 5 L b2 dur={dur} path=b2>c2.5");
                    let end = u128::from(tick) + u128::from(dur);
                    if end > u128::from(MAX_TICK) || dur > MAX_HOLD_TICKS {
                        assert_eq!(Chart::parse(&text).unwrap_err(), ChartError::ShapeRange { id: 5 });
                    } else {
                        let c = Chart::parse(&text).unwrap();
                        assert_eq!(c.last_tick(), end as u64);
                        let copy = Chart::parse(&c.to_text()).unwrap();
                        assert_eq!(copy.notes, c.notes);
                        assert_eq!(copy.hash(), c.hash());
                    }
                }
            }
        }
    }

    #[test]
    fn shape_arguments_are_consumed_exactly_once() {
        for (note, extra) in [
            ("hold 2880 5 L b2 dur=480", "pth=c3"),
            ("hold 2880 5 L b2 path=c3 dur=480", "path=d4"),
            ("burst 2880 5 R c2 step=120 dir=+1,0 n=2", "step=240"),
            ("armour 2880 5 R c2 step=240 n=2", "n=3"),
        ] {
            let text = format!("{SAMPLE}{note}");
            let c = Chart::parse(&text).unwrap();
            assert_eq!(Chart::parse(&c.to_text()).unwrap().notes, c.notes);
            let bad = format!("{text} {extra}");
            assert!(matches!(Chart::parse(&bad), Err(ChartError::Syntax { line: 14, .. })), "{bad}");
        }
    }

    #[test]
    fn parse_and_round_trip() {
        let c = Chart::parse(SAMPLE).unwrap();
        assert_eq!(c.notes.len(), 4);
        assert_eq!(c.difficulty, Difficulty::Hard);
        assert_eq!(c.seed, 0x5EED0002);
        assert_eq!(c.title, "test-song");
        assert_eq!(c.notes[2].row, 2.5);
        assert_eq!(c.notes[3].kind, NoteKind::Mine);
        assert_eq!(c.tempo.bpm_at(2000), 116.5);
        let again = Chart::parse(&c.to_text()).unwrap();
        assert_eq!(again.notes, c.notes);
        assert_eq!(again.hash(), c.hash());
        assert_eq!(again.hash_hex().len(), 64);
    }

    #[test]
    fn shapes_parse_validate_and_round_trip() {
        let text = format!(
            "{SAMPLE}twin 2880 5 - b2,f2\nhold 3840 6 R e3 dur=960 path=e3>f3>f2\nhold 4800 7 any d1 dur=480\nburst 5760 8 any c2 n=4 step=120 dir=+1,-0.25\n"
        );
        let c = Chart::parse(&text).unwrap();
        assert_eq!(c.notes[4].shape, Shape::Twin { col2: 5, row2: 2.0 });
        match c.notes[5].shape {
            Shape::Hold { dur, path, len } => {
                assert_eq!((dur, len), (960, 3));
                assert_eq!(&path[..3], &[(4.0, 3.0), (5.0, 3.0), (5.0, 2.0)]);
            }
            s => panic!("{s:?}"),
        }
        assert_eq!(c.notes[5].kind, NoteKind::Right);
        assert!(matches!(c.notes[6].shape, Shape::Hold { len: 1, dur: 480, .. }));
        assert_eq!(c.notes[7].shape, Shape::Burst { n: 4, step: 120, dir: (1.0, -0.25) });
        assert_eq!(c.notes[7].pip_cell(4), (6.0, 1.0));
        assert_eq!(c.notes[7].end_tick(), 6240);
        assert_eq!(c.last_tick(), 6240);
        let again = Chart::parse(&c.to_text()).unwrap();
        assert_eq!(again.notes, c.notes);
        assert_eq!(again.hash(), c.hash());
        assert!(c.to_text().contains("hold 3840 6 R e3 dur=960 path=e3>f3>f2\n"), "{}", c.to_text());
        assert!(c.to_text().contains("burst 5760 8 any c2 n=4 step=120 dir=+1,-0.25\n"), "{}", c.to_text());
        assert!(c.to_text().contains("twin 2880 5 - b2,f2\n"));
        // The streamed hash is the hash of the canonical text.
        assert_eq!(c.hash(), crate::sha256::sha256(c.to_text().as_bytes()));
        for (v, t) in [(120_000, "120.0"), (116_500, "116.5"), (100_050, "100.05"), (1, "0.001"), (99_999, "99.999")] {
            assert_eq!(format_milli(v), t);
        }
    }

    #[test]
    fn enemy_shapes_parse_validate_and_round_trip() {
        let head = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\n";
        let text = format!("{head}armour 480 1 any d2 n=2 step=240\nsplit 1920 2 L c3 step=240 dir=-1,+0.5\nguard 3840 3 R e2.5 shield=L\n");
        let c = Chart::parse(&text).unwrap();
        assert_eq!(c.notes[0].shape, Shape::Armour { n: 2, step: 240 });
        assert_eq!((c.notes[0].end_tick(), c.notes[0].pip_cell(2)), (960, (3.0, 2.0)));
        assert_eq!((c.notes[1].pip_cell(1), c.notes[1].pip_cell(2), c.notes[1].end_tick()), ((1.0, 3.5), (3.0, 2.5), 2400));
        assert_eq!(c.notes[2].shape, Shape::Guard { side: Hand::Left });
        assert_eq!(Chart::parse(&c.to_text()).unwrap().notes, c.notes);
        assert_eq!(c.mirrored().notes[2].shape, Shape::Guard { side: Hand::Right });
        assert_eq!(c.mirrored().mirrored().notes, c.notes);
        for bad in [
            "armour 480 1 any d2 n=4 step=240",
            "armour 480 1 any d2 n=1 step=120",
            "split 480 1 any a2 step=240 dir=+1,+0",
            "guard 480 1 any d2",
            "guard 480 1 any d2 shield=U",
        ] {
            assert!(Chart::parse(&format!("{head}{bad}\n")).is_err(), "{bad}");
        }
    }

    #[test]
    fn cell_angles() {
        let n = |col, row| Note::tap(0, 0, NoteKind::Any, col, row);
        assert_eq!(n(0, 1.0).angles(false), (-36.0, -10.0));
        assert_eq!(n(6, 4.0).angles(false), (36.0, 26.0));
        assert_eq!(n(3, 2.0).angles(false), (0.0, 2.0));
        assert_eq!(n(6, 4.0).angles(true), (24.0, 14.0));
        assert_eq!(n(2, 2.5).cell(), "c2.5");
    }

    #[test]
    fn decimal_bpm() {
        assert_eq!(parse_milli("112"), Some(112_000));
        assert_eq!(parse_milli("116.5"), Some(116_500));
        assert_eq!(parse_milli("128.125"), Some(128_125));
        assert_eq!(parse_milli("1.2345"), None);
        assert_eq!(parse_milli("-5"), None);
        for v in [112_000, 116_500, 128_125, 99_050] {
            assert_eq!(parse_milli(&format_milli(v)), Some(v));
        }
    }

    #[test]
    fn rejects_invalid() {
        let dup = SAMPLE.replace("960 2 R", "960 1 R");
        assert_eq!(Chart::parse(&dup).unwrap_err(), ChartError::DuplicateId(1));
        let unordered = SAMPLE.replace("tap 1440 3", "tap 100 3");
        assert_eq!(Chart::parse(&unordered).unwrap_err(), ChartError::Unordered { id: 3 });
        let hand = SAMPLE.replace("3 any d2.5", "3 Q d2.5");
        assert!(matches!(Chart::parse(&hand).unwrap_err(), ChartError::Syntax { line: 12, .. }));
        assert_eq!(Chart::parse("nope 1").unwrap_err(), ChartError::BadHeader);
        assert_eq!(Chart::parse("pulsefire-chart 9").unwrap_err(), ChartError::UnsupportedVersion(9));
        let cell = SAMPLE.replace("L b1", "L h1");
        assert!(matches!(Chart::parse(&cell).unwrap_err(), ChartError::Syntax { line: 10, .. }));
        let row = SAMPLE.replace("L b1", "L b5");
        assert_eq!(Chart::parse(&row).unwrap_err(), ChartError::CellRange { id: 1 });
        let twin = format!("{SAMPLE}twin 2880 9 L b2,f2\n");
        assert!(matches!(Chart::parse(&twin).unwrap_err(), ChartError::Syntax { msg: "note hand", .. }));
        let twin1 = format!("{SAMPLE}twin 2880 9 - b2\n");
        assert!(matches!(Chart::parse(&twin1).unwrap_err(), ChartError::Syntax { msg: "twin cells", .. }));
        let hold0 = format!("{SAMPLE}hold 2880 9 any d2 dur=0\n");
        assert_eq!(Chart::parse(&hold0).unwrap_err(), ChartError::ShapeRange { id: 9 });
        let hold_nodur = format!("{SAMPLE}hold 2880 9 any d2\n");
        assert!(matches!(Chart::parse(&hold_nodur).unwrap_err(), ChartError::Syntax { msg: "hold dur", .. }));
        let off = format!("{SAMPLE}burst 2880 9 any f2 n=4 step=120 dir=+1,0\n");
        assert_eq!(Chart::parse(&off).unwrap_err(), ChartError::CellRange { id: 9 });
        let pips = format!("{SAMPLE}burst 2880 9 any a2 n=9 step=120 dir=+0.5,0\n");
        assert_eq!(Chart::parse(&pips).unwrap_err(), ChartError::ShapeRange { id: 9 });
        let args = format!("{SAMPLE}tap 2880 9 any a2 dur=5\n");
        assert!(matches!(Chart::parse(&args).unwrap_err(), ChartError::Syntax { .. }));
        let ppq = SAMPLE.replace("ppq 480", "ppq 96");
        assert!(matches!(Chart::parse(&ppq).unwrap_err(), ChartError::Syntax { line: 6, .. }));
    }
}
