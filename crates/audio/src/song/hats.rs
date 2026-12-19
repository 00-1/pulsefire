//! Hats. Keep the same subdivision under the hands, but move the
//! accents around it. Levels in tenths, one pair of bars per groove.
use super::{Feel, Groove, SongSpec};

pub(super) fn velocity(spec: &SongSpec, bar: u32, step: u64, fill: bool) -> f32 {
    let answer = bar % 2 == 1;
    let pair = match (spec.groove, spec.feel) {
        // Long-short pairs, trading the emphasis between feet.
        (_, Feel::Shuffle) => [[9, 8, 5, 10, 8, 9, 6, 10], [6, 10, 8, 9, 5, 10, 9, 8]],
        // The middle third stays light until the pickup into the next bar.
        (_, Feel::Triple) => [[10, 7, 6, 9, 10, 7, 6, 9], [8, 9, 5, 10, 8, 9, 5, 10]],
        // Keep the four upbeats, alternating which two lean forward.
        (Groove::Straight | Groove::Carousel, _) => [[4, 8, 3, 5, 4, 8, 3, 6], [4, 5, 3, 8, 4, 6, 3, 8]],
        // Two broad swells around the lone snare on three.
        (Groove::HalfTime, _) => [[3, 4, 6, 9, 2, 4, 6, 8], [8, 6, 4, 3, 2, 4, 6, 9]],
        // Answer the pushed kicks with a displaced 3+3+2.
        (Groove::Broken, _) => [[8, 3, 4, 8, 3, 4, 8, 3], [3, 8, 3, 4, 8, 3, 4, 8]],
        // Leave room for the sixteenth pickups.
        (Groove::Funk, _) => [[7, 3, 3, 7, 6, 3, 3, 7], [3, 6, 3, 7, 3, 7, 3, 5]],
        // Step into the snare at 3 and 11, then answer it at 6 and 14.
        (Groove::Dembow, _) => [[4, 9, 3, 5, 4, 9, 3, 5], [4, 5, 3, 9, 4, 5, 3, 9]],
        // Two-step: pull back on both backbeats and drive across beat three.
        (Groove::Breakbeat, _) => [[8, 4, 2, 7, 4, 8, 2, 5], [4, 8, 2, 5, 8, 4, 2, 7]],
    };
    let level = if step % 2 == 0 {
        pair[answer as usize][step as usize / 2]
    } else {
        match (spec.feel, spec.groove, step) {
            (Feel::Triple, _, 13) if answer => 7,
            (Feel::Triple, _, _) => 4,
            (_, Groove::Funk, 3 | 11) => 6,
            (_, Groove::Funk, _) => 2,
            (_, _, 15) if answer => 6,
            _ => 3,
        }
    };
    // Give the snare fill the foreground on beat four.
    let gain = if fill && step >= 12 { 0.05 } else { 0.1 };
    level as f32 * gain
}

#[test]
fn accents_answer_in_pairs_and_leave_room_for_fills() {
    use super::{Instr, Section, Song, BAR, CATALOGUE, S16};

    for spec in CATALOGUE.into_iter().filter(|s| !s.tutorial) {
        let song = Song::generate(spec);
        let start = song.bar_sections.iter().position(|s| *s == Section::Drop).unwrap();
        let hats = |bar: usize| {
            song.events
                .iter()
                .filter(|e| e.instr == Instr::Hat && e.tick / BAR == (start + bar) as u64)
                .map(|e| (e.tick % BAR / S16, e.vel))
                .collect::<Vec<_>>()
        };
        let (call, answer, fill) = (hats(0), hats(1), hats(7));
        assert_eq!(call.len(), answer.len());
        assert_eq!(answer.len(), fill.len());
        let mut changes = 0;
        for ((&(step, a), (b_step, b)), (f_step, f)) in call.iter().zip(answer).zip(fill) {
            assert_eq!((b_step, f_step), (step, step));
            if (a - b).abs() > 0.15 {
                changes += 1;
            }
            assert_eq!(f, if step >= 12 { b * 0.5 } else { b });
        }
        assert!(changes >= 4, "{}", spec.id);
    }
}
