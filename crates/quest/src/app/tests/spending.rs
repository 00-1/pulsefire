//! When an Overdrive press counts, between the shots around it.
use super::*;
use crate::harness::{Driver, STEP};
use pulsefire_core::judge::Role;
use pulsefire_game::Act;

/// A bot in a song with a full charge it does not spend.
fn charged() -> Driver {
    let mut d = Driver::new(Profile { tutorial_done: true, calibrated: true, ..Profile::default() });
    d.spends = false;
    d.press(Act::Play);
    d.press(Act::Start);
    d.bot_until(90 * 120, |d| d.app.running().is_some_and(|(play, ..)| play.score.charged()));
    assert!(d.app.running().unwrap().0.score.charged());
    d
}

/// Plays on to the end. The score, and what its replay makes of it.
fn finish(mut d: Driver) -> (pulsefire_core::score::ScoreState, pulsefire_core::score::ScoreState) {
    d.bot_until(90 * 240, |d| d.app.running().is_none_or(|(play, ..)| play.finished()));
    let run = d.app.run.as_ref().expect("still on the last bars");
    let (replayed, _) = run.play.replay.play_back(run.prep.chart(run.diff)).unwrap();
    (run.play.score.clone(), replayed)
}

#[test]
fn a_press_as_the_clock_returns_leaves_the_shots_of_the_gap_alone() {
    for during in [false, true] {
        let mut d = charged();
        // Long enough to close the window of a target two to five frames in,
        // and short enough to play on.
        let w = d.app.running().unwrap().0.judge.windows;
        let gap = (w.good + w.late_grace) / STEP + 7;
        assert!(gap < (GAP_PAUSE_SECS * 90.0) as i64);
        // A target early in the gap, whose window has closed by its end,
        // and no hold: the bot cannot see one it has just begun.
        let due = |d: &Driver| {
            let (play, _, frame) = d.app.running().unwrap();
            let span = frame + 2 * STEP..frame + (gap + 2) * STEP;
            let early = frame + 2 * STEP..frame + 5 * STEP;
            let held = play.judge.holds().iter().any(|h| h.start < span.end + STEP && h.end > frame);
            !held && play.judge.targets().iter().filter(|t| early.contains(&t.frame) && t.role == Role::Note).count() > 0
        };
        assert!(d.bot_until(90 * 60, due) < 90 * 60, "a target to lose the clock at");
        let before = d.app.running().unwrap().0.score.clone();
        assert!(before.charged() && before.miss == 0);
        d.missing_anchors = gap as usize;
        for k in 0..=gap {
            // As the clock returns, or while it is away.
            d.confirm = k == if during { gap / 2 } else { gap };
            d.bot_step();
        }
        let after = d.app.running().unwrap().0.score.clone();
        assert_eq!((after.overdrives, after.miss, after.stray), (1, 0, 0), "pressed in the gap: {during}");
        assert!(after.combo > before.combo, "shots in the gap count");
        let (score, replayed) = finish(d);
        assert_eq!((score.miss, score.score), (0, replayed.score));
        assert_eq!((score.overdrives, replayed.overdrives), (1, 1));
    }
}

#[test]
fn a_press_with_the_shot_that_fills_the_charge_spends_it() {
    let mut d = Driver::new(Profile { tutorial_done: true, calibrated: true, ..Profile::default() });
    d.spends = false;
    d.press(Act::Play);
    d.press(Act::Start);
    // A/X goes down again and again until the first charge is gone.
    d.bot_until(90 * 120, |d| d.app.running().is_some_and(|(play, ..)| play.score.charge + 1 == pulsefire_core::score::CHARGE_NOTES));
    let mut full = false;
    for _ in 0..90 * 10 {
        d.confirm = true;
        d.bot_step();
        let score = &d.app.running().unwrap().0.score;
        full |= score.charged();
        if score.overdrives == 1 {
            break;
        }
    }
    assert!(!full && d.app.running().unwrap().0.score.overdrives == 1, "spent in the frame that filled it");
    let (score, replayed) = finish(d);
    assert_eq!((score.score, score.overdrives), (replayed.score, replayed.overdrives));
}
