//! Pausing between a splitter's break and its shards (GAME_DESIGN §2,
//! pause and resume): the rewind into the count-in must keep the broken
//! head judged, leave both shards waiting and hittable, and not shoot the
//! head again. Plain and MIRROR, on a real Hard chart through the app.
use super::*;
use crate::harness::Driver;
use pulsefire_core::judge::{Form, TargetState};
use pulsefire_game::Act;

/// Index of the first splitter in the chart.
fn first_splitter(play: &Play) -> usize {
    let t = play.judge.targets();
    t.iter().position(|t| t.form == Form::Splitter).expect("Hard charts break splitters")
}

fn states(d: &Driver, head: usize) -> [TargetState; 3] {
    let j = &d.app.running().unwrap().0.judge;
    [j.state(head), j.state(head + 1), j.state(head + 2)]
}

#[test]
fn a_pause_between_break_and_shards_keeps_both_shards_live() {
    for mirror in [false, true] {
        let mut d = Driver::new(Profile::default());
        d.press(Act::Play);
        d.press(Act::Diff(Difficulty::Hard));
        d.press(Act::NoFail);
        if mirror {
            d.press(Act::Mods);
            assert_eq!(d.app.fe.chosen_modifier(), Modifier::Mirror);
        }
        d.press(Act::Start);
        let head = first_splitter(&d.app.running().unwrap().0);
        {
            let t = d.app.running().unwrap().0.judge.targets();
            assert!(matches!(t[head + 1].form, Form::Shard { first: true }) && matches!(t[head + 2].form, Form::Shard { first: false }));
            assert_eq!((t[head + 1].id, t[head + 2].id), (t[head].id, t[head].id));
        }
        // Play up to the break, and stop while both shards still wait.
        d.bot_until(90 * 240, |d| states(d, head)[0] != TargetState::Pending);
        let [broken, a, b] = states(&d, head);
        assert!(matches!(broken, TargetState::Done(j) if j != Judgement::Miss), "mirror {mirror}: {broken:?}");
        assert_eq!((a, b), (TargetState::Pending, TargetState::Pending), "mirror {mirror}");
        let paused_at = d.app.running().unwrap().2;

        d.app.pause(&mut d.host);
        d.held = [false; 2];
        d.idle(5);
        assert_eq!(d.screen(), Screen::Paused);
        d.press(Act::Resume);
        d.idle(2);
        assert_eq!(d.screen(), Screen::Playing);
        let (play, _, resumed_at) = d.app.running().unwrap();
        assert!(resumed_at < play.judge.targets()[head].frame && resumed_at < paused_at, "rewound before the break");
        let (strays, misses) = (play.score.stray, play.score.miss);

        // Through the count-in and both shards: the head is not shot
        // again and each shard is hit where it waits.
        let last = play.judge.targets()[head + 2].frame;
        d.bot_until(90 * 15, |d| d.app.running().unwrap().2 > last + i64::from(RATE) / 2);
        let [again, a, b] = states(&d, head);
        assert_eq!(again, broken, "mirror {mirror}: the break stands");
        for (k, s) in [a, b].into_iter().enumerate() {
            assert!(matches!(s, TargetState::Done(j) if j != Judgement::Miss), "mirror {mirror}: shard {} {s:?}", k + 1);
        }
        let score = &d.app.running().unwrap().0.score;
        assert_eq!((score.stray, score.miss), (strays, misses), "mirror {mirror}: nothing lost across the pause");
        assert!(d.strays.is_empty(), "{:?}", d.strays);
    }
}
