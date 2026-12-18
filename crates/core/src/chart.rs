//! Text chart format, parsing, validation and canonical serialisation.
//!
//! ```text
//! pulsefire-chart 1
//! id neon-drift
//! title Neon Drift
//! artist Pulsefire Synth
//! difficulty normal
//! seed 42
//! tempo 0 128000          # tick bpm*1000 (one line per change)
//! note 1 1920 L -20 5     # id tick kind azimuth_deg elevation_deg
//! ```
//! Kinds: `A` any hand, `L` left only, `R` right only, `X` avoid (do not shoot).

use crate::tempo::{TempoChange, TempoError, TempoMap};
use std::fmt::Write as _;

pub const FORMAT_VERSION: u32 = 1;
/// Upper bound on chart length (about 9 hours at 60 BPM); keeps maths in range.
pub const MAX_TICK: u64 = 1 << 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Hand {
    Left = 0,
    Right = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoteKind {
    Any,
    Left,
    Right,
    /// A decoy: shooting it is a penalty, letting it pass is fine.
    Avoid,
}

impl NoteKind {
    pub fn accepts(self, hand: Hand) -> bool {
        match self {
            NoteKind::Any | NoteKind::Avoid => true,
            NoteKind::Left => hand == Hand::Left,
            NoteKind::Right => hand == Hand::Right,
        }
    }
    fn code(self) -> char {
        match self {
            NoteKind::Any => 'A',
            NoteKind::Left => 'L',
            NoteKind::Right => 'R',
            NoteKind::Avoid => 'X',
        }
    }
    fn from_code(s: &str) -> Option<Self> {
        Some(match s {
            "A" => NoteKind::Any,
            "L" => NoteKind::Left,
            "R" => NoteKind::Right,
            "X" => NoteKind::Avoid,
            _ => return None,
        })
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
    /// Seconds a target is visible before its hit time.
    pub fn approach_secs(self) -> f32 {
        match self {
            Difficulty::Easy => 2.4,
            Difficulty::Normal => 2.0,
            Difficulty::Hard => 1.6,
            Difficulty::Expert => 1.3,
        }
    }
    /// Hit-sphere radius in metres at the hit distance (aim assist).
    pub fn target_radius(self) -> f32 {
        match self {
            Difficulty::Easy => 0.55,
            Difficulty::Normal => 0.45,
            Difficulty::Hard => 0.38,
            Difficulty::Expert => 0.32,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub id: u32,
    pub tick: u64,
    pub kind: NoteKind,
    /// Bearing of the hit position from the player, degrees.
    pub az: f32,
    pub el: f32,
}

#[derive(Clone, Debug)]
pub struct Chart {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub difficulty: Difficulty,
    pub seed: u64,
    pub tempo: TempoMap,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChartError {
    BadHeader,
    UnsupportedVersion(u32),
    Syntax { line: usize, msg: &'static str },
    Missing(&'static str),
    Tempo(TempoError),
    DuplicateId(u32),
    Unordered { id: u32 },
    TickRange { id: u32 },
    AngleRange { id: u32 },
    NoNotes,
}

fn parse_num<T: core::str::FromStr>(s: Option<&str>, line: usize, msg: &'static str) -> Result<T, ChartError> {
    s.and_then(|v| v.parse().ok()).ok_or(ChartError::Syntax { line, msg })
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
        let ver: u32 = parse_num(h.next(), 1, "version")?;
        if ver != FORMAT_VERSION {
            return Err(ChartError::UnsupportedVersion(ver));
        }
        let (mut id, mut title, mut artist, mut diff, mut seed) = (None, None, None, None, None);
        let mut tempo = Vec::new();
        let mut notes = Vec::new();
        for (ln, l) in lines {
            let (key, rest) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
            let rest = rest.trim();
            let mut f = rest.split_whitespace();
            match key {
                "id" => id = Some(rest.to_string()),
                "title" => title = Some(rest.to_string()),
                "artist" => artist = Some(rest.to_string()),
                "difficulty" => {
                    diff = Some(Difficulty::from_name(rest).ok_or(ChartError::Syntax { line: ln, msg: "difficulty" })?)
                }
                "seed" => seed = Some(parse_num(Some(rest), ln, "seed")?),
                "tempo" => tempo.push(TempoChange {
                    tick: parse_num(f.next(), ln, "tempo tick")?,
                    bpm_milli: parse_num(f.next(), ln, "tempo bpm")?,
                }),
                "note" => notes.push(Note {
                    id: parse_num(f.next(), ln, "note id")?,
                    tick: parse_num(f.next(), ln, "note tick")?,
                    kind: f.next().and_then(NoteKind::from_code).ok_or(ChartError::Syntax { line: ln, msg: "note kind" })?,
                    az: parse_num(f.next(), ln, "note azimuth")?,
                    el: parse_num(f.next(), ln, "note elevation")?,
                }),
                _ => return Err(ChartError::Syntax { line: ln, msg: "unknown key" }),
            }
        }
        let chart = Chart {
            id: id.filter(|s| !s.is_empty()).ok_or(ChartError::Missing("id"))?,
            title: title.ok_or(ChartError::Missing("title"))?,
            artist: artist.unwrap_or_default(),
            difficulty: diff.ok_or(ChartError::Missing("difficulty"))?,
            seed: seed.unwrap_or(0),
            tempo: TempoMap::new(&tempo).map_err(ChartError::Tempo)?,
            notes,
        };
        chart.validate()?;
        Ok(chart)
    }

    /// Checks invariants relied on by the judge: unique ids, non-decreasing
    /// ticks, sane ranges.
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
            if !(-180.0..=180.0).contains(&n.az) || !(-60.0..=80.0).contains(&n.el) {
                return Err(ChartError::AngleRange { id: n.id });
            }
            prev = n.tick;
        }
        Ok(())
    }

    /// Canonical text form; `parse(to_text())` round-trips.
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        let _ = writeln!(s, "pulsefire-chart {FORMAT_VERSION}");
        let _ = writeln!(s, "id {}", self.id);
        let _ = writeln!(s, "title {}", self.title);
        if !self.artist.is_empty() {
            let _ = writeln!(s, "artist {}", self.artist);
        }
        let _ = writeln!(s, "difficulty {}", self.difficulty.name());
        let _ = writeln!(s, "seed {}", self.seed);
        for t in self.tempo.changes() {
            let _ = writeln!(s, "tempo {} {}", t.tick, t.bpm_milli);
        }
        for n in &self.notes {
            let _ = writeln!(s, "note {} {} {} {} {}", n.id, n.tick, n.kind.code(), n.az, n.el);
        }
        s
    }

    /// FNV-1a 64 of the canonical text; recorded in replays and high scores.
    pub fn hash(&self) -> u64 {
        fnv1a(self.to_text().as_bytes())
    }

    pub fn last_tick(&self) -> u64 {
        self.notes.last().map_or(0, |n| n.tick)
    }
}

pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
# a comment
pulsefire-chart 1
id test-song
title Test Song
difficulty hard
seed 7
tempo 0 120000
tempo 1920 140000
note 1 960 L -20 5
note 2 960 R 20 5   # simultaneous
note 3 1440 A 0 10.5
note 4 2400 X 0 -5
";

    #[test]
    fn parse_and_round_trip() {
        let c = Chart::parse(SAMPLE).unwrap();
        assert_eq!(c.notes.len(), 4);
        assert_eq!(c.difficulty, Difficulty::Hard);
        assert_eq!(c.notes[2].el, 10.5);
        let again = Chart::parse(&c.to_text()).unwrap();
        assert_eq!(again.notes, c.notes);
        assert_eq!(again.hash(), c.hash());
    }

    #[test]
    fn rejects_invalid() {
        let dup = SAMPLE.replace("note 2 960", "note 1 960");
        assert_eq!(Chart::parse(&dup).unwrap_err(), ChartError::DuplicateId(1));
        let unordered = SAMPLE.replace("note 3 1440", "note 3 100");
        assert_eq!(Chart::parse(&unordered).unwrap_err(), ChartError::Unordered { id: 3 });
        let kind = SAMPLE.replace("A 0 10.5", "Q 0 10.5");
        assert!(matches!(Chart::parse(&kind).unwrap_err(), ChartError::Syntax { line: 11, .. }));
        assert_eq!(Chart::parse("nope 1").unwrap_err(), ChartError::BadHeader);
        assert_eq!(Chart::parse("pulsefire-chart 9").unwrap_err(), ChartError::UnsupportedVersion(9));
        let angle = SAMPLE.replace("-20 5", "-200 5");
        assert_eq!(Chart::parse(&angle).unwrap_err(), ChartError::AngleRange { id: 1 });
    }
}
