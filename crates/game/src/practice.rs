//! Section practice (GAME_DESIGN §10): loop one section of a song.
//!
//! Song select offers the song's sections (INTRO, BUILD, DROP 1...). A
//! section run starts one bar before the section (the music before it is
//! the count-in), plays the section's notes, and wraps back to the count-in
//! one beat after the section ends, until the player pauses and quits.
//! Section runs are always No-Fail and never reach results: no records,
//! stars, unlocks or replays.

use pulsefire_audio::song::{Section, CATALOGUE};
use pulsefire_core::chart::Chart;
use pulsefire_core::tempo::{TempoChange, TempoMap, PPQ};

/// One section of a song, in whole 4/4 bars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PracticeSection {
    /// Menu label: the section name, numbered when it repeats (`DROP 2`).
    pub label: String,
    pub start_bar: u32,
    pub bars: u32,
}

impl PracticeSection {
    pub fn start_tick(&self) -> u64 {
        bar_tick(self.start_bar)
    }

    /// First tick after the section.
    pub fn end_tick(&self) -> u64 {
        bar_tick(self.start_bar + self.bars)
    }
}

/// Tick of the start of `bar` (songs are 4/4).
pub fn bar_tick(bar: u32) -> u64 {
    u64::from(bar) * 4 * u64::from(PPQ)
}

fn name(s: Section) -> &'static str {
    match s {
        Section::Intro => "INTRO",
        Section::Build => "BUILD",
        Section::Verse => "VERSE",
        Section::Drop => "DROP",
        Section::Break => "BREAK",
        Section::Outro => "OUTRO",
    }
}

/// Sections of a catalogue song in play order (empty for unknown ids and
/// the tutorial, whose lessons are timed).
pub fn sections(song_id: &str) -> Vec<PracticeSection> {
    let Some(spec) = CATALOGUE.iter().find(|s| s.id == song_id && !s.tutorial) else {
        return Vec::new();
    };
    // Merge back-to-back runs of one section kind into one practice section.
    let mut runs: Vec<(Section, u32, u32)> = Vec::new();
    let mut bar = 0;
    for &(s, n) in spec.sections {
        match runs.last_mut() {
            Some((last, _, len)) if *last == s => *len += n,
            _ => runs.push((s, bar, n)),
        }
        bar += n;
    }
    let mut seen = [0u32; 6];
    runs.iter()
        .map(|&(s, start_bar, bars)| {
            let total = runs.iter().filter(|r| r.0 == s).count();
            seen[s as usize] += 1;
            let label = if total > 1 { format!("{} {}", name(s), seen[s as usize]) } else { name(s).to_string() };
            PracticeSection { label, start_bar, bars }
        })
        .collect()
}

/// The notes of `chart` that start in the section and end before it does
/// (a hold or burst running into the next section is left out). Ids, ticks
/// and cells are unchanged, so the judge places them exactly as in the song.
pub fn section_chart(chart: &Chart, s: &PracticeSection) -> Chart {
    let (start, end) = (s.start_tick(), s.end_tick());
    let mut c = chart.clone();
    c.notes.retain(|n| n.tick >= start && n.end_tick() < end);
    c
}

/// Practice tempo (song select x0.90, x0.75): `tempo` with every segment at
/// `pct` percent of its bpm (ticks unchanged).
pub fn scaled_tempo(tempo: &TempoMap, pct: u32) -> TempoMap {
    let changes: Vec<TempoChange> = tempo
        .changes()
        .map(|c| TempoChange { tick: c.tick, bpm_milli: (u64::from(c.bpm_milli) * u64::from(pct) / 100) as u32 })
        .collect();
    TempoMap::new(&changes).expect("a scaled valid tempo map is valid")
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_audio::song::Song;
    use pulsefire_core::chart::Difficulty;

    #[test]
    fn every_song_lists_its_sections_back_to_back() {
        for spec in CATALOGUE.iter().filter(|s| !s.tutorial) {
            let secs = sections(spec.id);
            assert!(secs.len() >= 5, "{}: {secs:?}", spec.id);
            let song = Song::generate(*spec);
            let mut bar = 0;
            for s in &secs {
                assert_eq!(s.start_bar, bar, "{}: {} starts where the last ended", spec.id, s.label);
                assert!(s.bars > 0);
                bar += s.bars;
            }
            assert_eq!(bar, song.bars, "{}: sections cover the song", spec.id);
            // Labels are unique, and short enough for the song select chip.
            for (i, s) in secs.iter().enumerate() {
                assert!(s.label.len() <= 7, "{}", s.label);
                assert!(secs.iter().skip(i + 1).all(|o| o.label != s.label), "{}: {} twice", spec.id, s.label);
            }
        }
        let tut = CATALOGUE.iter().find(|s| s.tutorial).unwrap();
        assert!(sections(tut.id).is_empty(), "the tutorial has no section practice");
        assert!(sections("nope").is_empty());
    }

    #[test]
    fn repeated_sections_are_numbered() {
        let spec = CATALOGUE.iter().find(|s| !s.tutorial).unwrap();
        let labels: Vec<String> = sections(spec.id).into_iter().map(|s| s.label).collect();
        assert!(labels.contains(&"DROP 1".to_string()) && labels.contains(&"DROP 2".to_string()), "{labels:?}");
        assert!(labels.contains(&"INTRO".to_string()), "{labels:?}");
    }

    #[test]
    fn section_charts_keep_only_notes_inside_the_section() {
        for spec in CATALOGUE.iter().filter(|s| !s.tutorial) {
            let song = Song::generate(*spec);
            let chart = song.chart(Difficulty::Hard);
            let mut total = 0;
            for s in sections(spec.id) {
                let c = section_chart(&chart, &s);
                total += c.notes.len();
                for n in &c.notes {
                    assert!(n.tick >= s.start_tick() && n.end_tick() < s.end_tick(), "{} {}: note {}", spec.id, s.label, n.id);
                    assert!(chart.notes.contains(n), "unchanged note");
                }
                if s.label.starts_with("DROP") {
                    assert!(c.validate().is_ok(), "{} {} is playable", spec.id, s.label);
                }
            }
            // Only notes running past the end of their own section (or
            // starting on the downbeat after the last bar) are dropped.
            let secs = sections(spec.id);
            let crossing = chart.notes.iter().filter(|n| match secs.iter().find(|s| n.tick < s.end_tick()) {
                Some(own) => n.end_tick() >= own.end_tick(),
                None => {
                    eprintln!("{}: note {} at tick {} after the last section", spec.id, n.id, n.tick);
                    true
                }
            });
            assert_eq!(total + crossing.count(), chart.notes.len(), "{}", spec.id);
        }
    }
}
