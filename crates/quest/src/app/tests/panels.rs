//! A/X and B/Y made while a song, a timing test or WATCH was still on screen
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

/// One frame with an A/X or B/Y edge at `edge`.
fn button(rig: &mut Rig, back: bool, edge: i64) {
    rig.t_ns += 533 * NS_PER_FRAME;
    let input = Input {
        t: rig.t_ns as f64 / 1e9,
        now_ns: rig.t_ns,
        display_ns: rig.t_ns,
        head: [0.0, 1.6, 0.0],
        back: back.then_some(edge),
        confirm: (!back).then_some(edge),
        ..Default::default()
    };
    rig.app.frame(&input, &mut rig.host, &mut rig.scene);
    rig.step(&[], None, false); // the panel as it is afterwards
}

#[test]
fn a_button_from_before_a_panel_presses_nothing_on_it() {
    std::thread::scope(|s| {
        for ends in [Ends::Song, Ends::Taps, Ends::Check, Ends::Watch] {
            s.spawn(move || {
                for back in [true, false] {
                    let mut rig = reach(ends);
                    let panel = shown(&rig);
                    // Reported a frame late: made during the last picture.
                    let last = rig.t_ns;
                    button(&mut rig, back, last - 3_000_000);
                    assert_eq!(shown(&rig), panel, "{ends:?}, back {back}: a late press");
                    button(&mut rig, back, last);
                    assert_eq!(shown(&rig), panel, "{ends:?}, back {back}: at the last picture");
                    let now = rig.t_ns + 1;
                    button(&mut rig, back, now);
                    assert_ne!(shown(&rig), panel, "{ends:?}, back {back}: a fresh press");
                }
            });
        }
    });
}
