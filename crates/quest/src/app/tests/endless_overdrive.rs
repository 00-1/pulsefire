//! An Overdrive that runs as an ENDLESS drop clears is not lost: its last
//! beats pay in the next drop.
use super::*;
use pulsefire_core::judge::OVERDRIVE_BEATS;
use pulsefire_game::Act;

/// Plays a first drop in which an Overdrive ends `beats` after its last bar,
/// and gives the rig on the first frame of the second drop.
fn into_the_second_drop(beats: i64) -> Rig {
    let mut rig = Rig::new();
    rig.press(Act::Tour);
    rig.press(Act::PrevTour);
    rig.press(Act::StartTour);
    rig.step(&[], None, false);
    let r = rig.app.run.as_mut().expect("a drop");
    r.play.set_no_fail(true);
    let cut = r.prep.beat_index(r.endless.as_ref().unwrap().cut, RATE);
    let end = cut + beats;
    r.play.score.overdrive = r.prep.beat_frame(end - OVERDRIVE_BEATS as i64, RATE)..r.prep.beat_frame(end, RATE);
    for _ in 0..90 * 90 {
        rig.step(&[], None, false);
        if rig.app.fe.endless_run().unwrap().cleared == 1 && rig.app.run.is_some() {
            return rig;
        }
    }
    panic!("the drop never cleared");
}

#[test]
fn what_is_left_of_an_overdrive_pays_in_the_next_drop() {
    // Spent in the tail beat or on the clearing frame, it ends 17 or 18
    // beats after the last bar, but was paid for 16.
    let whole = OVERDRIVE_BEATS as i64;
    for ends in [1, 5, whole, whole + 1, whole + 2] {
        let beats = ends.min(whole);
        let rig = into_the_second_drop(ends);
        let r = rig.app.run.as_ref().unwrap();
        let first = r.play.judge.targets()[0].frame;
        let span = r.play.score.overdrive.clone();
        // The section opens on a bar; its first target is in that bar.
        let bar = r.prep.beat_index(first, RATE) / 4 * 4;
        assert_eq!(span.end, r.prep.beat_frame(bar + beats, RATE), "{ends} beats");
        assert_eq!(r.prep.beat_index(span.end, RATE) - r.prep.beat_index(span.start, RATE), OVERDRIVE_BEATS as i64);
        let m = r.play.score.multiplier();
        assert_eq!(r.play.score.factor_at(r.prep.beat_frame(bar, RATE)), 2 * m);
        assert_eq!(r.play.score.factor_at(span.end), m);
    }
}

#[test]
fn an_overdrive_that_ended_with_its_drop_does_not_come_back() {
    for beats in [-3, 0] {
        let rig = into_the_second_drop(beats);
        assert!(rig.app.run.as_ref().unwrap().play.score.overdrive.is_empty(), "{beats}");
    }
}
