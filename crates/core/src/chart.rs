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
//! tap  1920 1 any d2
//! tap  2400 2 L   b1
//! mine 6720 6 -   d3
//! ```
//! Lock-point cells: columns `a`-`g` = -36..+36 degrees yaw in 12 degree
//! steps, rows `1`-`4` = -10..+26 degrees pitch in 12 degree steps;
//! fractional rows are allowed (`c2.5`). `twin`, `hold` and `burst` are
//! reserved and currently rejected as unsupported.

use crate::sha256::{hex, sha256};
use crate::tempo::{TempoChange, TempoError, TempoMap, PPQ};
use std::fmt::Write as _;

pub const FORMAT_VERSION: u32 = 1;
/// Upper bound on chart length; keeps maths comfortably in range.
pub const MAX_TICK: u64 = 1 << 32;
pub const COLUMNS: u8 = 7;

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
}

impl Note {
    /// (yaw, pitch) in degrees of the lock point; seated mode compresses to
    /// +-24 degrees yaw and -14..+14 pitch.
    pub fn angles(&self, seated: bool) -> (f32, f32) {
        let c = f32::from(self.col) - 3.0;
        let r = self.row - 1.0;
        if seated {
            (c * 8.0, -14.0 + r * 28.0 / 3.0)
        } else {
            (c * 12.0, -10.0 + r * 12.0)
        }
    }
    pub fn cell(&self) -> String {
        format!("{}{}", (b'a' + self.col) as char, self.row)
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
    NoNotes,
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
    if v % 1000 == 0 {
        format!("{}.0", v / 1000)
    } else {
        format!("{}.{:03}", v / 1000, v % 1000).trim_end_matches('0').to_string()
    }
}

fn parse_seed(s: &str) -> Option<u64> {
    match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(h) => u64::from_str_radix(h, 16).ok(),
        None => s.parse().ok(),
    }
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
                    tick: num(f.next(), ln, "tempo tick")?,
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
                "tap" | "mine" => {
                    let tick = num(f.next(), ln, "note tick")?;
                    let id = num(f.next(), ln, "note id")?;
                    let hand = f.next().ok_or(ChartError::Syntax { line: ln, msg: "note hand" })?;
                    let kind = match (key, hand) {
                        ("tap", "any") => NoteKind::Any,
                        ("tap", "L") => NoteKind::Left,
                        ("tap", "R") => NoteKind::Right,
                        ("mine", "-") => NoteKind::Mine,
                        _ => return Err(ChartError::Syntax { line: ln, msg: "note hand" }),
                    };
                    let (col, row) = f.next().and_then(parse_cell).ok_or(ChartError::Syntax { line: ln, msg: "note cell" })?;
                    notes.push(Note { id, tick, kind, col, row });
                }
                "twin" | "hold" | "burst" => return Err(ChartError::Unsupported { line: ln, kind: key.into() }),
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
        };
        chart.validate()?;
        Ok(chart)
    }

    /// Invariants relied on by the judge: unique ids, non-decreasing ticks,
    /// cells on the grid.
    pub fn validate(&self) -> Result<(), ChartError> {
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
            if n.col >= COLUMNS || !(1.0..=4.0).contains(&n.row) {
                return Err(ChartError::CellRange { id: n.id });
            }
            prev = n.tick;
        }
        Ok(())
    }

    /// Canonical (normalised) text; `parse(to_text())` round-trips.
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        let _ = writeln!(s, "pulsefire-chart {FORMAT_VERSION}");
        let _ = writeln!(s, "song {}", self.song);
        let _ = writeln!(s, "title {}", self.title);
        let _ = writeln!(s, "seed 0x{:08X}", self.seed);
        let _ = writeln!(s, "difficulty {}", self.difficulty.name());
        let _ = writeln!(s, "ppq {PPQ}");
        for t in self.tempo.changes() {
            let _ = writeln!(s, "tempo {} {}", t.tick, format_milli(t.bpm_milli));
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
            let (kind, hand) = match n.kind {
                NoteKind::Any => ("tap", "any"),
                NoteKind::Left => ("tap", "L"),
                NoteKind::Right => ("tap", "R"),
                NoteKind::Mine => ("mine", "-"),
            };
            let _ = writeln!(s, "{kind} {} {} {hand} {}", n.tick, n.id, n.cell());
        }
        s
    }

    /// SHA-256 of the canonical text; stored with scores and replays.
    pub fn hash(&self) -> [u8; 32] {
        sha256(self.to_text().as_bytes())
    }
    pub fn hash_hex(&self) -> String {
        hex(&self.hash())
    }

    pub fn last_tick(&self) -> u64 {
        self.notes.last().map_or(0, |n| n.tick)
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
    fn cell_angles() {
        let n = |col, row| Note { id: 0, tick: 0, kind: NoteKind::Any, col, row };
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
        let twin = format!("{SAMPLE}twin 2880 9 - b2,f2\n");
        assert!(matches!(Chart::parse(&twin).unwrap_err(), ChartError::Unsupported { .. }));
        let ppq = SAMPLE.replace("ppq 480", "ppq 96");
        assert!(matches!(Chart::parse(&ppq).unwrap_err(), ChartError::Syntax { line: 6, .. }));
    }
}
