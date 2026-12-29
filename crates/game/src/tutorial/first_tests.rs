use super::*;
use pulsefire_audio::song::Song;

#[test]
fn the_first_lessons_keep_to_what_easy_charts_use() {
    assert_eq!(Tutorial::first(true).stages, FIRST);
    let mut t = Tutorial::first(false);
    assert_eq!(t.stages, [Stage::Pulse, Stage::Holds, Stage::Tough, Stage::Mix]);
    t.stage = 2;
    let armour = t.chart(8);
    armour.validate().unwrap();
    assert_eq!(needs(&armour), 0);
    // One shot at each is not enough; one slip is fine.
    let hits = |n| {
        let mut s = ScoreState::new(Difficulty::Easy, true);
        s.perfect = n;
        s
    };
    assert_eq!(t.clone().finish(&hits(4), 0.0), Verdict::Retry);
    assert_eq!(t.clone().finish(&hits(7), 0.0), Verdict::Passed);
    t.stage = 3;
    let mix = t.chart(8);
    mix.validate().unwrap();
    assert_eq!(needs(&mix), 0);
    assert!(mix.notes.iter().any(|n| matches!(n.shape, Shape::Hold { .. })));
    // No two targets on the same spot during Easy's approach (under 3 beats).
    for (i, a) in mix.notes.iter().enumerate() {
        for b in &mix.notes[i + 1..] {
            assert!((a.col, a.row) != (b.col, b.row) || b.tick - a.tick > 3 * BEAT, "{a:?} {b:?}");
        }
    }
    for spec in CATALOGUE.into_iter().filter(|s| !s.tutorial) {
        assert_eq!(needs(&Song::generate(spec).chart(Difficulty::Easy)), 0, "{}", spec.id);
    }
}

#[test]
fn every_later_lesson_is_called_for_by_its_own_notes() {
    // Slugs come from the run's obstacles, not its notes, and OVERDRIVE from
    // a chart long enough to fill a charge (`overdrive.rs`).
    for s in LATER.into_iter().filter(|&s| !matches!(s, Stage::Slug | Stage::Overdrive)) {
        assert_ne!(needs(&stage_chart(s, 4)) & later_bits([s]), 0, "{s:?}");
    }
    assert!(STAGES.iter().all(|s| FIRST.contains(s) || LATER.contains(s)));
}

#[test]
fn a_warm_up_gives_each_lesson_three_tries_and_then_ends() {
    let bits = later_bits([Stage::Mines, Stage::Twins]);
    let mut t = Tutorial::warm_up(bits, None).unwrap();
    assert_eq!(t.stages, [Stage::Twins, Stage::Mines]);
    assert_eq!(t.teaches(), bits);
    let nothing_hit = ScoreState::new(Difficulty::Easy, true);
    for _ in 0..2 {
        assert_eq!(t.finish(&nothing_hit, 0.0), Verdict::Retry);
    }
    assert_eq!(t.finish(&nothing_hit, 0.0), Verdict::MovedOn);
    assert_eq!(t.stage(), Stage::Mines);
    assert_eq!(t.example(0.0), Some((Stage::Twins, 0.0)));
    for _ in 0..2 {
        assert_eq!(t.finish(&nothing_hit, 1.0), Verdict::Retry);
    }
    assert_eq!(t.finish(&nothing_hit, 1.0), Verdict::Done);
    assert!(Tutorial::warm_up(0, None).is_none());
    assert!(Tutorial::warm_up(later_bits([Stage::Twins, Stage::Colours]), Some(Hand::Left)).is_none());
}

#[test]
fn lessons_still_to_come_survive_a_save() {
    use crate::Profile;
    let p = Profile { untaught: later_bits(LATER), tutorial_done: true, ..Default::default() };
    assert_eq!(Profile::parse(&p.to_text()).unwrap().untaught, p.untaught);
    // Players from before the short tutorial have seen every lesson.
    assert_eq!(Profile::parse("pulsefire-profile 1\ntutorial 1\n").unwrap().untaught, 0);
}

/// A player going through the setlist on Normal is taught one thing at a
/// time, slugs last (GAME_DESIGN §5, The first hour).
#[test]
fn each_normal_song_brings_at_most_one_lesson() {
    use pulsefire_core::{judge::{Arena, Judge}, obstacle};
    let songs: Vec<_> = CATALOGUE.into_iter().filter(|s| !s.tutorial).collect();
    assert_eq!(songs[..obstacle::NORMAL_WITHOUT_SLUGS.len()].iter().map(|s| s.id).collect::<Vec<_>>(), obstacle::NORMAL_WITHOUT_SLUGS);
    let mut left = later_bits(LATER);
    for spec in songs {
        let chart = Song::generate(spec).chart(Difficulty::Normal);
        let arena = Arena { obstacles: obstacle::Level::Full, ..Arena::default() };
        let slugs = Judge::new(&chart, 48_000, arena).obstacles().list().iter().any(|o| o.is_slug());
        let wanted = (needs(&chart) | if slugs { later_bits([Stage::Slug]) } else { 0 }) & left;
        let new = Tutorial::warm_up(wanted, None).map_or(0, |t| t.teaches());
        assert!(new.count_ones() <= 1, "{}: {new:#b}", spec.id);
        left &= !new;
    }
    assert_eq!(left, later_bits([Stage::Mines]), "only mines wait for Hard");
}
