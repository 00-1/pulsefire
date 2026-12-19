//! Drive the same tracking grace, suspend and foreground sequence as xr_app.
use super::*;
use crate::lifecycle::{FrameCall, Lifecycle, XrState, HEAD_GRACE_NS};
use crate::songbank::Prepared;
use pulsefire_audio::song::CATALOGUE;
use pulsefire_core::{
    chart::Difficulty, judge::Part, modifier::Modifier, replay::Replay, score::Grade,
};

fn lose_view(d: &mut Driver, lc: &mut Lifecycle) -> i64 {
    let start = d.t_ns + STEP * NS_PER_FRAME;
    d.frozen_head = Some(shifted(d.head, d.motion()));
    loop {
        let next = d.t_ns + STEP * NS_PER_FRAME;
        let live = lc.view_input(true, false, next, d.app.playing());
        assert!(lc.head_lost());
        if next - start >= HEAD_GRACE_NS {
            assert!(!live && lc.take_pause());
            d.app.suspend(&mut d.host);
            break;
        }
        assert!(live && !lc.take_pause());
        d.bot_step();
        assert_eq!(d.screen(), Screen::Playing);
    }
    let at = d.app.running().unwrap().2;
    d.held = [false; 2];
    d.idle(20);
    assert_eq!(d.app.running().unwrap().2, at);
    d.frozen_head = None;
    assert!(lc.view_input(true, true, d.t_ns + STEP * NS_PER_FRAME, d.app.playing()));
    assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: true });
    d.app.foreground(&mut d.host);
    d.idle(2);
    assert_eq!(d.screen(), Screen::Paused);
    d.press(Act::Resume);
    at
}

fn interrupted() -> (Driver, i64, u32) {
    let mut d = Driver::new(Profile {
        tutorial_done: true,
        calibrated: true,
        ..Profile::default()
    });
    d.idle(5);
    d.press(Act::Play);
    d.press(Act::Diff(Difficulty::Hard));
    for _ in Modifier::ALL {
        if d.app.fe.chosen_modifier() == Modifier::OneLife {
            break;
        }
        d.press(Act::Mods);
    }
    assert_eq!(d.app.fe.chosen_modifier(), Modifier::OneLife);
    d.press(Act::Start);
    let beam = |d: &Driver| {
        let (p, _, at) = d.app.running().unwrap();
        [Hand::Left, Hand::Right].into_iter().find_map(|hand| {
            let h = &p.judge.holds()[p.judge.active_hold(hand)?];
            (h.start > 4 * i64::from(RATE) && at + 25 * STEP < h.release_ok).then_some(h.id)
        })
    };
    d.bot_until(90 * 60, |d| beam(d).is_some());
    let id = beam(&d).unwrap();
    let mut lc = Lifecycle::default();
    lc.resume();
    lc.session(XrState::Ready);
    lc.session(XrState::Focused);
    assert!(lc.view_input(true, true, d.t_ns, true));
    lc.frame(true, true);
    let cut = lose_view(&mut d, &mut lc);
    let rewind = d.app.running().unwrap().2;
    d.idle(20);
    let second = lose_view(&mut d, &mut lc);
    assert!(rewind < second && second < cut);
    assert_eq!(d.app.running().unwrap().2, rewind);
    (d, cut, id)
}

#[test]
fn missing_the_regrip_costs_one_life_at_the_original_cut() {
    let (mut d, cut, id) = interrupted();
    let mut live = None;
    for _ in 0..540 {
        d.step(&[], None);
        if d.screen() == Screen::Results {
            break;
        }
        let (p, _, at) = d.app.running().unwrap();
        if let Some(o) = p.outcomes().iter().find(|o| o.part == Part::Break) {
            live = Some((o.note_id, o.frame));
        }
        if at < cut {
            assert!(!p.score.failed);
        }
    }
    assert_eq!(live, Some((Some(id), cut)));
    let (r, progress) = d.app.fe.result().unwrap();
    assert_eq!(r.grade, Grade::F);
    assert!(progress.medal.is_none());
    let replay = Replay::from_bytes(&d.host.replays[0].1).unwrap();
    let prep = Prepared::build(CATALOGUE[r.song], RATE);
    let chart = prep.replay_chart(r.difficulty, &replay.header);
    let (score, outcomes) = replay.play_back(&chart).unwrap();
    assert!(score.failed && score.one_life);
    assert_eq!(
        (score.score, score.max_combo, score.holds_broken),
        (r.score, r.max_combo, 1)
    );
    // Offline playback also drains the unplayed chart for pace.
    let fatal = outcomes.iter().find(|o| o.part == Part::Break).unwrap();
    assert_eq!(
        (fatal.note_id, fatal.part, fatal.frame),
        (Some(id), Part::Break, cut)
    );

    let points = r.score;
    d.press(Act::WatchReplay);
    assert_eq!(d.screen(), Screen::Replay);
    let mut watched = None;
    for _ in 0..90 * 65 {
        d.step(&[], None);
        let Some((p, _, _)) = d.app.running() else {
            break;
        };
        if p.score.failed {
            watched = Some((p.score.score, p.score.holds_broken));
        }
    }
    assert_eq!(watched, Some((points, 1)));
    assert_eq!(d.screen(), Screen::Results);
}

#[test]
fn a_regrip_survives_a_clock_gap_across_the_original_cut() {
    let (mut d, cut, id) = interrupted();
    // Reacquire the beam during the second countdown, then lose audio
    // timestamps across re-entry while poses and music keep advancing.
    d.bot_until(540, |d| d.app.running().unwrap().2 >= cut - 4 * STEP);
    let (p, _, before) = d.app.running().unwrap();
    assert!((cut - 4 * STEP..cut).contains(&before));
    let h = p.judge.holds().iter().find(|h| h.id == id).unwrap();
    let end = h.end;
    let expected = h.ticks[h.next_tick..].to_vec();
    assert!(!expected.is_empty());
    d.missing_anchors = 10;
    for _ in 0..10 {
        d.bot_step();
        assert_eq!(d.app.running().unwrap().2, before);
    }
    let mut ticks = Vec::new();
    for poll in 0..900 {
        d.bot_step();
        let (p, _, at) = d.app.running().unwrap();
        if poll == 0 {
            assert!(at > cut);
        }
        for o in p.outcomes() {
            if o.note_id == Some(id) && matches!(o.part, Part::Tick(_)) {
                assert_eq!(o.judgement, pulsefire_core::judge::Judgement::Perfect);
                ticks.push(o.frame);
            }
        }
        if at > end + 6 * STEP {
            assert!(p.score.perfect_run());
            assert_eq!(ticks, expected);
            return;
        }
    }
    panic!("hold never finished");
}

/// A or X on the frame the clock comes back, or while it is away, spends the
/// charge at the moment of the press and costs none of the shots made on
/// time during the gap.
#[test]
fn an_overdrive_press_around_a_clock_gap_costs_no_hits() {
    // Just short of a pause, so that the first shots are older than the late
    // window when the clock is back: settling before judging them is a miss.
    const GAP: usize = 25;
    let play = |press: Option<usize>| {
        let mut d = Driver::new(Profile { tutorial_done: true, calibrated: true, ..Profile::default() });
        d.spends = false;
        d.idle(5);
        d.press(Act::Play);
        d.press(Act::Diff(Difficulty::Hard));
        d.press(Act::Start);
        // A full charge, and two notes to shoot early in the gap.
        let ready = |d: &Driver| {
            let (p, _, at) = d.app.running().unwrap();
            let soon = |g: &&pulsefire_core::judge::Target| (at + 2 * STEP..at + 9 * STEP).contains(&g.frame);
            p.score.charged() && p.judge.targets().iter().filter(soon).count() >= 2
        };
        d.bot_until(90 * 150, ready);
        assert!(ready(&d));
        let before = d.app.running().unwrap().0.score.perfect;
        d.missing_anchors = GAP;
        let mut pressed = None;
        for i in 0..=GAP {
            if press == Some(i) {
                d.confirm = true;
            }
            d.bot_step();
            if press == Some(i) {
                pressed = Some(d.t_ns);
            }
        }
        let (p, _, at) = d.app.running().unwrap();
        if let Some(ns) = pressed {
            let frame = at - (d.t_ns - ns) / NS_PER_FRAME;
            assert_eq!(p.score.overdrives, 1, "pressed {press:?} frames into the gap");
            assert!((p.score.overdrive.start - frame).abs() <= 2, "{:?}, pressed at {frame}", p.score.overdrive);
        }
        assert!(p.score.perfect > before, "shots in the gap count");
        d.bot_until(45, |_| false);
        let s = &d.app.running().unwrap().0.score;
        (s.perfect, s.great, s.good, s.miss, s.holds_broken)
    };
    let without = play(None);
    for press in [GAP, 4] {
        assert_eq!(play(Some(press)), without, "pressed {press} frames into the gap");
    }
}
