//! Lessons between PLAY and the first chart that needs them.
use super::*;
use pulsefire_game::tutorial::{later_bits, needs, Stage, LATER};
use pulsefire_game::Act;

/// A player straight from the short first tutorial, on Glasswork Normal.
fn rig() -> Rig {
    let mut rig = Rig::new();
    let p = &mut rig.app.fe.profile;
    (p.tutorial_done, p.untaught) = (true, later_bits(LATER));
    rig.press(Act::Play);
    rig.press(Act::Diff(Difficulty::Normal));
    rig
}

fn in_lesson(rig: &Rig) -> Option<Stage> {
    rig.app.run.as_ref().and_then(|r| r.tutorial.as_ref()).map(|t| t.stage())
}

#[test]
fn a_chart_with_something_new_teaches_it_once_and_then_starts() {
    let mut rig = rig();
    rig.press(Act::Start);
    let song = rig.app.fe.selected_song();
    // OVERDRIVE waits for a song with nothing else new.
    let new = needs(rig.app.bank.get(song).unwrap().chart(Difficulty::Normal)) & !later_bits([Stage::Overdrive]);
    assert_eq!(new, later_bits([Stage::Colours]), "the first Normal song has one thing to teach");
    let mut seen = Vec::new();
    for _ in 0..90 * 120 {
        let Some(s) = in_lesson(&rig) else { break };
        if seen.last() != Some(&s) {
            seen.push(s);
        }
        let (shots, aim) = rig.bot();
        rig.step(&shots, aim, false);
    }
    assert_eq!(later_bits(seen), new);
    assert_eq!(rig.app.screen(), Screen::Playing);
    let r = rig.app.run.as_ref().expect("the song follows without a press");
    assert_eq!((r.song, r.diff, r.prep.spec.id), (song, Difficulty::Normal, rig.app.fe.songs[song].id));
    assert_eq!(r.play.score.score, 0);
    assert_eq!(rig.app.fe.profile.untaught, later_bits(LATER) & !new);
    // Not twice.
    rig.app.pause(&mut rig.host);
    rig.press(Act::QuitSong);
    rig.press(Act::Start);
    assert_eq!(in_lesson(&rig), None);
    assert!(rig.app.run.is_some());
}

/// Skipping the first launch does not skip the lesson before a first mine.
#[test]
fn a_player_who_skipped_the_tutorial_is_taught_before_a_harder_chart() {
    let mut rig = rig();
    rig.app.fe.profile.tutorial_done = false;
    rig.press(Act::Start);
    assert!(in_lesson(&rig).is_some());
}

/// Slugs depend on the settings, not just the chart.
#[test]
fn the_slug_lesson_comes_only_when_slugs_do() {
    use pulsefire_core::obstacle::Level;
    for (level, some) in [(Level::Off, false), (Level::Low, true), (Level::Full, true)] {
        let mut rig = rig();
        rig.app.fe.profile.settings.set(pulsefire_game::Key::Obstacles, level as i32);
        assert_eq!(rig.app.fe.profile.settings.obstacles(), level);
        // The first Normal songs have none.
        rig.press(Act::Diff(Difficulty::Hard));
        rig.app.fe.profile.untaught = later_bits([Stage::Slug]);
        rig.press(Act::Start);
        assert_eq!(in_lesson(&rig), some.then_some(Stage::Slug), "{level:?}");
        if some {
            let r = rig.app.run.as_ref().unwrap();
            assert_eq!(r.play.judge.obstacles().list().len(), 2);
            assert_eq!(rig.app.fe.profile.untaught, 0);
        }
    }
}

#[test]
fn restart_skips_the_lessons_and_easy_has_none() {
    let mut rig = rig();
    rig.press(Act::Diff(Difficulty::Easy));
    rig.press(Act::Start);
    assert!(rig.app.run.is_some() && in_lesson(&rig).is_none());
    rig.app.pause(&mut rig.host);
    rig.press(Act::QuitSong);
    rig.press(Act::Diff(Difficulty::Normal));
    rig.press(Act::Start);
    assert!(in_lesson(&rig).is_some());
    rig.app.pause(&mut rig.host);
    rig.press(Act::Restart);
    assert!(rig.app.run.is_some() && in_lesson(&rig).is_none());
}
