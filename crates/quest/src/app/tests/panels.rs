//! A/X, B/Y and trigger pulls made while a song, a timing test or WATCH was still on screen
//! must not press the panel that follows it. Pauses are in `controller`.
use super::*;
use pulsefire_game::Act;

#[derive(Clone, Copy, Debug)]
enum Ends {
    Song,
    Taps,
    Check,
    Watch,
}

/// The last frame of `ends`: the next picture is the first with its panel.
fn reach(ends: Ends) -> Rig {
    let mut rig = match ends {
        Ends::Song => {
            let mut rig = Rig::new();
            rig.press(Act::Play);
            rig.press(Act::Start);
            rig
        }
        Ends::Taps => {
            let mut rig = Rig::cold();
            rig.press(Act::Calibrate);
            rig.press(Act::CalStart);
            rig
        }
        Ends::Check => {
            let mut rig = Rig::cold();
            rig.press(Act::Calibrate);
            rig.press(Act::CalStart);
            rig.step(&[], None, false);
            for click in rig.app.tap_step().unwrap().0 {
                rig.app.fe.calibration_tap(click);
            }
            while rig.app.fe.calibration_running() {
                rig.step(&[], None, false);
            }
            for act in [Act::CalAccept, Act::CalSkip, Act::CalStart] {
                rig.press(act);
            }
            rig
        }
        Ends::Watch => {
            let (mut rig, ..) = rig_with_saved_replay();
            rig.press(Act::WatchBest);
            // The file is read on a worker thread.
            for _ in 0..2000 {
                if rig.app.run.is_some() {
                    break;
                }
                rig.step(&[], None, false);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            rig
        }
    };
    assert!(rig.app.input_capture().is_some(), "{ends:?} runs");
    rig.ahead_ns = AHEAD_NS;
    for _ in 0..90 * 240 {
        rig.step(&[], None, false);
        if rig.app.input_capture().is_none() {
            return rig;
        }
    }
    panic!("{ends:?} never ended");
}

/// What is on screen, as far as a press can change it.
fn shown(rig: &Rig) -> (Screen, Option<Screen>, bool) {
    let done = rig.app.fe.layout().find(Act::CalDone).is_some();
    (rig.app.screen(), rig.app.input_capture(), done)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Back,
    Confirm,
    Trigger,
}

/// The picture is seen this long after its frame is worked out.
const AHEAD_NS: i64 = 2 * 533 * NS_PER_FRAME;

/// One frame with a press at `edge`, a trigger pull at the panel's main button.
fn button(rig: &mut Rig, by: By, edge: i64) {
    rig.t_ns += 533 * NS_PER_FRAME;
    let fe = &rig.app.fe;
    let main = fe.layout().buttons.iter().find(|b| b.enabled && b.look == pulsefire_game::ui::ButtonLook::Primary);
    let aim = main.or(fe.layout().buttons.first()).map(|b| fe.pose().to_world(Vec3 { x: b.rect.x, y: b.rect.y, z: 0.0 }));
    let o = [0.2, 1.3, -0.3];
    let dir = aim.map_or([0.0, 0.0, -1.0], |w| [w.x - o[0], w.y - o[1], w.z - o[2]]);
    let pose = HandPose { pos: o, rot: math::quat_look(dir), valid: true };
    let shot = [Shot { hand: 1, pose, mono_ns: edge }];
    let input = Input {
        t: rig.t_ns as f64 / 1e9,
        now_ns: rig.t_ns,
        display_ns: rig.t_ns + rig.ahead_ns,
        head: [0.0, 1.6, 0.0],
        hands: [HandPose { valid: false, ..pose }, pose],
        aim_tracked: [false, true],
        back: (by == By::Back).then_some(edge),
        confirm: (by == By::Confirm).then_some(edge),
        shots: if by == By::Trigger { &shot } else { &[] },
        ..Default::default()
    };
    rig.app.frame(&input, &mut rig.host, &mut rig.scene);
    rig.step(&[], None, false); // the panel as it is afterwards
}

#[test]
fn a_press_from_before_a_panel_presses_nothing_on_it() {
    std::thread::scope(|s| {
        for ends in [Ends::Song, Ends::Taps, Ends::Check, Ends::Watch] {
            s.spawn(move || {
                for by in [By::Back, By::Confirm, By::Trigger] {
                    let mut rig = reach(ends);
                    let panel = shown(&rig);
                    // Reported a frame late: made during the last picture.
                    let last = rig.t_ns;
                    button(&mut rig, by, last - 3_000_000);
                    assert_eq!(shown(&rig), panel, "{ends:?}, {by:?}: a late press");
                    // The panel is drawn, but nobody has seen it yet.
                    let seen = last + AHEAD_NS;
                    for edge in [last, last + 1, seen] {
                        button(&mut rig, by, edge);
                        assert_eq!(shown(&rig), panel, "{ends:?}, {by:?}: {} ns before it is seen", seen - edge);
                    }
                    let now = rig.t_ns + 1;
                    assert!(now > seen);
                    button(&mut rig, by, now);
                    assert_ne!(shown(&rig), panel, "{ends:?}, {by:?}: a fresh press");
                }
            });
        }
    });
}
