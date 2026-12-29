use pulsefire_core::{
    chart::{Difficulty, Hand},
    score::ScoreState,
};
use pulsefire_game::tutorial::{Stage, Tutorial};

#[test]
fn missed_lessons_always_advance() {
    let mut seed = 17u32;
    for i in 0..10_000 {
        let hand = [None, Some(Hand::Left), Some(Hand::Right)][i % 3];
        let mut t = match i % 5 {
            0..=2 => {
                let lessons = if i % 5 == 2 { Tutorial::new(i % 2 == 0) } else { Tutorial::first(i % 2 == 0) };
                if let Some(h) = hand { lessons.one_handed(h) } else { lessons }
            }
            _ => {
                let Some(lessons) = Tutorial::warm_up((i / 5) as u8, hand) else { continue };
                lessons
            }
        };
        let mut attempts = 0;
        while !t.done() {
            assert!(t.try_no() <= 3);
            if hand.is_some() {
                assert!(!matches!(t.stage(), Stage::Twins | Stage::Colours));
            }
            let chart = t.chart(1 + attempts * 6);
            assert!(!chart.notes.is_empty());
            // Exercise the stage decisions directly, including empty scores.
            let mut score = ScoreState::new(Difficulty::Easy, true);
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            if i % 7 != 0 {
                score.good = seed % (1 + chart.notes.len() as u32);
                score.miss = chart.notes.len() as u32 - score.good;
            }
            let stage = t.stage();
            let third = t.try_no() == 3;
            let now = attempts as f64;
            t.finish(&score, now);
            if third && i % 7 == 0 {
                assert_eq!(t.example(now), Some((stage, 0.0)));
                assert_eq!(t.example(now + 2.0), None);
            }
            attempts += 1;
            assert!(attempts <= 31, "case {i}");
        }
    }
}
