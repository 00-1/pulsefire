//! The OVERDRIVE lesson before a first Normal chart: it starts with a full
//! charge, and only spending it passes.
use super::*;
use pulsefire_game::tutorial::{later_bits, Stage};
use pulsefire_game::Act;

/// A player with only OVERDRIVE left to learn, on Glasswork Normal. Plays
/// the lesson with the bot and returns its result and the charge it spent.
fn lesson(spends: bool) -> (Rig, bool, u32) {
    let mut rig = Rig::new();
    rig.spends = spends;
    let p = &mut rig.app.fe.profile;
    (p.tutorial_done, p.untaught) = (true, later_bits([Stage::Overdrive]));
    rig.press(Act::Play);
    rig.press(Act::Diff(Difficulty::Normal));
    rig.press(Act::Start);
    let r = rig.app.run.as_ref().unwrap();
    assert_eq!(r.tutorial.as_ref().map(|t| t.stage()), Some(Stage::Overdrive));
    assert!(r.play.score.charged(), "the lesson hands over a full charge");
    let (mut passed, mut spent) = (None, 0);
    for _ in 0..90 * 60 {
        let Some(r) = rig.app.run.as_ref() else { break };
        let Some(t) = r.tutorial.as_ref() else { break };
        spent = spent.max(r.play.score.overdrives);
        if let Some(&ok) = t.results.first() {
            passed = Some(ok);
        }
        let (shots, aim) = rig.bot();
        rig.step(&shots, aim, false);
    }
    (rig, passed.expect("the lesson ended"), spent)
}

#[test]
fn pressing_a_passes_the_overdrive_lesson_and_the_song_follows() {
    let (rig, passed, spent) = lesson(true);
    assert!(passed);
    assert_eq!(spent, 1);
    let r = rig.app.run.as_ref().expect("the song follows");
    assert!(r.tutorial.is_none());
    assert!(!r.play.score.charged() && r.play.score.overdrives == 0, "the song starts with nothing in hand");
    assert_eq!(rig.app.fe.profile.untaught, 0);
}

#[test]
fn a_perfect_run_that_keeps_the_charge_does_not_pass() {
    let (_, passed, spent) = lesson(false);
    assert!(!passed);
    assert_eq!(spent, 0);
}

/// The full tutorial with every lesson run out of tries, nothing pressed.
fn mix_after(mut t: Tutorial) -> Tutorial {
    let idle = pulsefire_core::score::ScoreState::new(Difficulty::Easy, true);
    while t.stage() != Stage::Mix {
        t.finish(&idle, 0.0);
    }
    t
}

#[test]
fn the_mix_after_a_kept_charge_starts_with_one_and_the_first_launch_without() {
    let arena = Arena::default();
    let full = super::super::lesson(&mix_after(Tutorial::new(true)), 40, 48_000, arena);
    assert!(full.score.charged(), "OVERDRIVE ran out holding its charge");
    let first = super::super::lesson(&mix_after(Tutorial::first(true)), 40, 48_000, arena);
    assert!(!first.score.charged(), "the first launch never taught OVERDRIVE");
}
