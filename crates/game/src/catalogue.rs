//! Song cards for the front end, built from the audio crate's setlist.

use crate::progress::SongInfo;
use pulsefire_audio::song::{SongSpec, CATALOGUE};

/// Card accent per song (GAME_DESIGN §6 arena palette accents).
pub fn accent(id: &str) -> [f32; 3] {
    // The tutorial's practice track wears First Light's colours.
    match id.trim_end_matches("-practice") {
        "first-light" => [0.92, 0.94, 1.00],
        "glasswork" => [0.45, 0.95, 0.92],
        "ember-relay" => [1.00, 0.50, 0.18],
        "static-bloom" => [1.00, 0.62, 0.78],
        "lantern-drift" => [1.00, 0.86, 0.35],
        "copper-circuit" => [0.86, 0.52, 0.30],
        "undertow" => [0.35, 0.85, 1.00],
        "parallax-engine" => [1.00, 0.22, 0.25],
        _ => [0.25, 0.90, 1.00],
    }
}

/// Arena base colour per song (GAME_DESIGN §6 arena palette backgrounds,
/// lifted so the floor grid and monoliths read in the dark).
pub fn arena_colour(id: &str) -> [f32; 3] {
    match id.trim_end_matches("-practice") {
        "glasswork" => [0.14, 0.30, 0.72],
        "ember-relay" => [0.42, 0.30, 0.30],
        "static-bloom" => [0.48, 0.20, 0.58],
        "lantern-drift" => [0.10, 0.45, 0.34],
        "copper-circuit" => [0.58, 0.26, 0.14],
        "undertow" => [0.32, 0.16, 0.62],
        "parallax-engine" => [0.50, 0.50, 0.56],
        // First Light and anything else: deep navy.
        _ => [0.20, 0.30, 0.65],
    }
}

pub fn info(spec: &SongSpec) -> SongInfo {
    let bars: u32 = spec.sections.iter().map(|(_, b)| *b).sum();
    // 4/4 at the base tempo; songs in the catalogue have no tempo changes.
    let secs = (u64::from(bars) * 4 * 60_000 * 1000 / u64::from(spec.bpm_milli.max(1)) / 1000) as u32;
    SongInfo {
        id: spec.id,
        title: spec.title,
        bpm: spec.bpm_milli as f32 / 1000.0,
        secs,
        unlock_stars: spec.unlock_stars,
        tutorial: spec.tutorial,
        accent: accent(spec.id),
    }
}

pub fn songs() -> Vec<SongInfo> {
    CATALOGUE.iter().map(info).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_audio::song::Song;

    #[test]
    fn card_lengths_match_generated_songs_within_a_bar() {
        for spec in CATALOGUE {
            let card = info(&spec);
            let real = Song::generate(spec).duration_secs();
            let bar = 4.0 * 60.0 / f64::from(card.bpm);
            assert!((f64::from(card.secs) - real).abs() <= bar + 1.0, "{}: card {} s, song {real:.1} s", spec.id, card.secs);
            assert_ne!(accent(spec.id), accent("unknown"), "{} has no accent", spec.id);
        }
        assert_eq!(songs().iter().filter(|s| s.tutorial).count(), 1);
    }
}
