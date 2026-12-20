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
        "moth-parade" => [0.74, 1.00, 0.36],
        "salt-radio" => [0.62, 0.58, 1.00],
        "second-wind" => [0.48, 1.00, 0.68],
        "night-courier" => [1.00, 0.36, 0.88],
        "tin-carousel" => [1.00, 0.76, 0.60],
        _ => [0.25, 0.90, 1.00],
    }
}

/// Arena base colour per song (GAME_DESIGN §6 arena palette backgrounds,
/// lifted so the land reads in the dark).
pub fn arena_colour(id: &str) -> [f32; 3] {
    match id.trim_end_matches("-practice") {
        "glasswork" => [0.14, 0.30, 0.72],
        "ember-relay" => [0.42, 0.30, 0.30],
        "static-bloom" => [0.16, 0.40, 0.18],
        "lantern-drift" => [0.10, 0.45, 0.34],
        "copper-circuit" => [0.58, 0.26, 0.14],
        "undertow" => [0.32, 0.16, 0.62],
        "parallax-engine" => [0.50, 0.50, 0.56],
        "moth-parade" => [0.30, 0.34, 0.16],
        "salt-radio" => [0.22, 0.36, 0.50],
        "second-wind" => [0.16, 0.42, 0.52],
        "night-courier" => [0.40, 0.14, 0.46],
        "tin-carousel" => [0.50, 0.16, 0.24],
        // First Light and anything else: deep navy.
        _ => [0.20, 0.30, 0.65],
    }
}

/// Arena scenery per song (`quest::scenery`): the setlist's order. Drawing
/// only. 0 is the moor, also behind MIDNIGHT.
pub fn theme(id: &str) -> u8 {
    match id.trim_end_matches("-practice") {
        "glasswork" => 1,
        "ember-relay" => 2,
        "static-bloom" => 3,
        "lantern-drift" => 4,
        "copper-circuit" => 5,
        "undertow" => 6,
        "parallax-engine" => 7,
        "moth-parade" => 8,
        "salt-radio" => 9,
        "second-wind" => 10,
        "night-courier" => 11,
        "tin-carousel" => 12,
        _ => 0,
    }
}

/// (arena base, accent) for arena choice `choice` (index into
/// `profile::ARENAS`) on song `id`. No grid is brighter than the brightest
/// stock song palette, so targets stay the brightest thing; PURE is a
/// single-hue arena: the song's accent, saturated, for both grid (dimmed)
/// and sun.
pub fn arena_palette(choice: usize, id: &str) -> ([f32; 3], [f32; 3]) {
    let (base, acc) = (arena_colour(id), accent(id));
    match choice {
        // DUSK: wine grid, coral sun.
        1 => ([0.40, 0.16, 0.34], [1.00, 0.56, 0.40]),
        // AURORA: deep teal grid, lime sun.
        2 => ([0.08, 0.40, 0.36], [0.62, 1.00, 0.50]),
        // MIDNIGHT: neutral grey grid, white sun: no hue competes with targets.
        3 => ([0.36, 0.38, 0.44], [0.95, 0.97, 1.00]),
        // REEF: deep blue grid, coral sun.
        5 => ([0.06, 0.26, 0.46], [1.00, 0.50, 0.46]),
        // ORCHID: violet grid, pink sun.
        6 => ([0.34, 0.14, 0.46], [1.00, 0.60, 0.92]),
        // VOID: near-black grid, violet sun.
        7 => ([0.11, 0.11, 0.16], [0.74, 0.52, 1.00]),
        crate::profile::ARENA_PURE => {
            let top = acc.iter().copied().fold(1e-3f32, f32::max);
            let lo = acc.iter().copied().fold(1.0f32, f32::min);
            // Stretch the accent to full brightness and away from grey.
            let sat = acc.map(|v| ((v - lo * 0.6) / (top - lo * 0.6)).clamp(0.0, 1.0));
            (sat.map(|v| v * 0.45), sat)
        }
        _ => (base, acc),
    }
}

pub fn info(spec: &SongSpec) -> SongInfo {
    let end = u64::from(spec.bars()) * 4 * u64::from(pulsefire_core::tempo::PPQ);
    let secs = spec.tempo_map().tick_to_seconds(end) as u32;
    SongInfo {
        id: spec.id,
        title: spec.title,
        bpm: spec.bpm_milli as f32 / 1000.0,
        top_bpm: spec.top_bpm_milli() as f32 / 1000.0,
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

    #[test]
    fn every_song_has_its_own_scenery() {
        let mut t: Vec<u8> = CATALOGUE.iter().map(|s| theme(s.id)).collect();
        t.sort_unstable();
        assert_eq!(t, (0..CATALOGUE.len() as u8).collect::<Vec<_>>());
        assert_eq!(theme("first-light-practice"), theme("first-light"));
    }

    /// The violet of a mine's thorns (`MINE_RIM` in the Quest crate) is the
    /// land's hue in two songs at most. How far mines stand out once drawn
    /// is measured by the screenshots' `targets` set.
    #[test]
    fn few_songs_wear_the_mines_violet() {
        // The angle of a and b in OKLab.
        let hue = |[r, g, b]: [f32; 3]| {
            let l = (0.4122 * r + 0.5363 * g + 0.0514 * b).cbrt();
            let m = (0.2119 * r + 0.6807 * g + 0.1074 * b).cbrt();
            let s = (0.0883 * r + 0.2817 * g + 0.6300 * b).cbrt();
            (0.0259 * l + 0.7828 * m - 0.8087 * s).atan2(1.9780 * l - 2.4286 * m + 0.4506 * s).to_degrees()
        };
        let thorns = hue([0.72, 0.34, 1.00]);
        let near = |c| ((hue(c) - thorns + 540.0).rem_euclid(360.0) - 180.0).abs() < 25.0;
        // Static Bloom's land until 20 December, hard to tell from Night Courier's.
        assert!(near([0.48, 0.20, 0.58]));
        let violet: Vec<&str> = CATALOGUE.iter().map(|s| s.id).filter(|id| near(arena_colour(id))).collect();
        assert_eq!(violet, ["undertow", "night-courier"]);
    }

    #[test]
    fn arena_palettes_stay_below_hand_colours() {
        use crate::profile::{ARENAS, ARENA_PURE, HAND_COLOURS};
        let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let stock_max = CATALOGUE.iter().map(|s| luma(arena_colour(s.id))).fold(0.0, f32::max);
        let dimmest_hand = HAND_COLOURS.iter().flat_map(|h| [h.1, h.2]).map(luma).fold(1.0, f32::min);
        for spec in CATALOGUE {
            assert_eq!(arena_palette(0, spec.id), (arena_colour(spec.id), accent(spec.id)));
            for i in 0..ARENAS.len() {
                let (base, acc) = arena_palette(i, spec.id);
                assert!(base.iter().chain(&acc).all(|v| (0.0..=1.0).contains(v)), "{} {i}", spec.id);
                assert!(luma(base) <= stock_max + 1e-6, "{} {}: grid {base:?} brighter than any stock arena", spec.id, ARENAS[i].0);
                if i != 0 {
                    assert!(luma(base) < dimmest_hand, "{} {}: grid {base:?} outshines a hand colour", spec.id, ARENAS[i].0);
                }
            }
            let (pure, pure_acc) = arena_palette(ARENA_PURE, spec.id);
            assert_ne!(pure, arena_colour(spec.id));
            assert!(pure_acc.iter().copied().fold(0.0, f32::max) > 0.99, "{} pure accent at full brightness", spec.id);
        }
        // The practice track wears First Light's palettes.
        assert_eq!(arena_palette(ARENA_PURE, "first-light-practice"), arena_palette(ARENA_PURE, "first-light"));
    }

    /// 1 HAND (`Chart::one_handed`) on the real charts: playable, and still
    /// a song's worth of notes.
    #[test]
    fn every_chart_has_a_one_handed_version() {
        use pulsefire_core::chart::{Difficulty, Hand, NoteKind};
        use pulsefire_core::modifier::one_hand_reaches;
        std::thread::scope(|s| {
            for spec in pulsefire_audio::song::CATALOGUE.iter().filter(|s| !s.tutorial) {
                s.spawn(move || {
                    let song = pulsefire_audio::song::Song::generate(*spec);
                    for d in Difficulty::ALL {
                        let full = song.chart(d);
                        for hand in [Hand::Left, Hand::Right] {
                            let o = full.one_handed(hand);
                            o.validate().unwrap();
                            let shots: Vec<_> = o.notes.iter().filter(|n| n.kind != NoteKind::Mine).collect();
                            assert!(shots.iter().all(|n| n.kind.accepts(hand) && n.kind != NoteKind::Any));
                            assert!(shots.windows(2).all(|w| one_hand_reaches(w[0], w[1], &o.tempo, d)), "{} {d:?}", spec.id);
                            let of = full.notes.iter().filter(|n| n.kind != NoteKind::Mine).count();
                            println!("{:16} {d:?} {hand:?}: {} of {of}", spec.id, shots.len());
                            assert!(shots.len() * 10 >= of * 3, "{} {d:?} keeps {} of {of}", spec.id, shots.len());
                        }
                    }
                });
            }
        });
    }
}
