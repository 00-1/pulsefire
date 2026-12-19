use super::*;

#[test]
fn offsets_follow_the_audio_route() {
    let mut d = Driver::new();
    d.fe.set_calibration_enabled(true, 48_000);
    d.fe.profile.settings.set(Key::InputOffset, 20);
    d.fe.profile.settings.set(Key::VisualOffset, 5);
    // The first route ever reported adopts the existing offsets, no prompt.
    d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
    assert_eq!(d.fe.profile.route, Some(AudioRoute::BuiltIn));
    assert!(!d.fe.route_prompt());
    // Unknown output: offsets kept as a guess, CALIBRATE flagged on title and song select.
    d.cmds.clear();
    d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut d.cmds);
    assert!(d.fe.route_prompt());
    assert!(d.cmds.contains(&Command::SaveProfile));
    assert_eq!(d.fe.profile.route_offsets(AudioRoute::BuiltIn), Some((20, 5)));
    assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 20);
    d.frame(MenuInput::default());
    assert!(d.fe.layout().labels.iter().any(|l| l.text == "NEW AUDIO"));
    d.click(Act::Play);
    assert!(d.fe.layout().labels.iter().any(|l| l.text == "NEW AUDIO"));
    d.click(Act::Back);
    // Unknown routes change nothing.
    d.fe.set_audio_route(None, &mut d.cmds);
    assert_eq!(d.fe.profile.route, Some(AudioRoute::Bluetooth));
    // Calibrating stores the new route's offsets and clears the prompt.
    d.click(Act::Calibrate);
    d.click(Act::CalStart);
    run_step(&mut d, 120, 3);
    d.click(Act::CalAccept);
    d.click(Act::CalSkip);
    d.click(Act::CalSkip);
    assert!(!d.fe.route_prompt());
    assert_eq!(d.fe.profile.route_offsets(AudioRoute::Bluetooth), Some((120, 5)));
    // Back on the speakers: their own offsets return, and the Bluetooth ones survive a save.
    d.cmds.clear();
    d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
    assert_eq!((d.fe.profile.settings.get(Key::InputOffset), d.fe.profile.settings.get(Key::VisualOffset)), (20, 5));
    assert!(d.cmds.contains(&Command::SettingChanged(Key::InputOffset)));
    let p = Profile::parse(&d.fe.profile.to_text()).unwrap();
    assert_eq!(p.route, Some(AudioRoute::BuiltIn));
    assert_eq!(p.route_offsets(AudioRoute::Bluetooth), Some((120, 5)));
    d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut d.cmds);
    assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 120);
    assert!(!d.fe.route_prompt());
    // B/Y out of the check (step 3) keeps steps 1-2 for the new output, as SKIP does.
    d.click(Act::CalDone);
    d.fe.set_audio_route(Some(AudioRoute::Usb), &mut d.cmds);
    assert!(d.fe.route_prompt());
    d.click(Act::Calibrate);
    d.click(Act::CalStart);
    run_step(&mut d, 60, 3);
    d.click(Act::CalAccept);
    d.click(Act::CalSkip);
    d.frame(MenuInput { back: true, ..Default::default() });
    assert_eq!(d.fe.screen(), Screen::Title);
    assert!(!d.fe.route_prompt(), "NEW AUDIO clears");
    assert_eq!(d.fe.profile.route_offsets(AudioRoute::Usb).map(|o| o.0), Some(60));
}

#[test]
fn a_new_output_moves_the_picture_with_the_sound_when_the_flash_step_is_skipped() {
    for calibrated in [true, false] {
        let mut d = Driver::new();
        d.fe.set_calibration_enabled(true, 48_000);
        d.fe.profile.calibrated = calibrated;
        d.fe.profile.settings.set(Key::InputOffset, 20);
        d.fe.profile.settings.set(Key::VisualOffset, 5);
        d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
        d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut d.cmds);
        // Sound 180 ms later than on the speakers.
        d.click(Act::Calibrate);
        d.click(Act::CalStart);
        run_step(&mut d, 200, 2);
        let texts: Vec<&str> = d.fe.layout().labels.iter().map(|l| l.text.as_str()).collect();
        assert!(["+140", "+200", "+260"].iter().all(|t| texts.contains(t)), "{texts:?}");
        assert_no_collisions(d.fe.layout(), "late output review");
        d.click(Act::CalAccept);
        d.click(Act::CalSkip);
        d.click(Act::CalSkip);
        let want = if calibrated { (200, -175) } else { (200, 5) };
        assert_eq!(d.fe.profile.route_offsets(AudioRoute::Bluetooth), Some(want));
        // Calibrating the same output again is not a new delay.
        d.click(Act::CalDone);
        d.click(Act::Calibrate);
        d.click(Act::CalStart);
        run_step(&mut d, 210, 2);
        d.click(Act::CalAccept);
        assert_eq!(d.fe.profile.settings.get(Key::VisualOffset), want.1);
    }
}

#[test]
fn uncalibrated_route_keeps_its_prompt_when_left_and_relaunched() {
    let mut d = Driver::new();
    d.fe.set_calibration_enabled(true, 48_000);
    d.fe.profile.settings.set(Key::InputOffset, 20);
    d.fe.profile.settings.set(Key::VisualOffset, 5);
    d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
    d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut d.cmds);
    assert!(d.fe.route_prompt());
    // Away and back without calibrating: the speaker's offsets were only a guess.
    d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
    assert_eq!(d.fe.profile.route_offsets(AudioRoute::Bluetooth), None);
    d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut d.cmds);
    assert!(d.fe.route_prompt(), "NEW AUDIO again");
    // Relaunch on the uncalibrated output: the prompt survives.
    let p = Profile::parse(&d.fe.profile.to_text()).unwrap();
    let mut fe = FrontEnd::new(p, songs());
    fe.set_calibration_enabled(true, 48_000);
    assert!(fe.route_prompt());
    // A hand-set offset on the new output is kept when leaving it.
    fe.profile.settings.set(Key::InputOffset, 90);
    let mut cmds = Vec::new();
    fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut cmds);
    assert_eq!(fe.profile.route_offsets(AudioRoute::Bluetooth), Some((90, 5)));
    assert_eq!(fe.profile.settings.get(Key::InputOffset), 20);
    // A fresh profile on its first output never prompts at launch.
    let mut fresh = Profile::default();
    fresh.route = Some(AudioRoute::BuiltIn);
    let mut fe = FrontEnd::new(fresh, songs());
    fe.set_calibration_enabled(true, 48_000);
    assert!(!fe.route_prompt());
}

/// ACCEPT on the click step, Back on the flash step, then a relaunch: the
/// accepted offset is the new output's own, not the guess it started from.
#[test]
fn offsets_accepted_before_a_relaunch_belong_to_the_new_output() {
    let mut d = Driver::new();
    d.fe.set_calibration_enabled(true, 48_000);
    d.fe.profile.settings.set(Key::InputOffset, 20);
    d.fe.profile.settings.set(Key::VisualOffset, 5);
    d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
    d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut d.cmds);
    d.click(Act::Calibrate);
    d.click(Act::CalStart);
    run_step(&mut d, 200, 2);
    d.click(Act::CalAccept);
    d.frame(MenuInput { back: true, ..Default::default() });
    let mut fe = FrontEnd::new(Profile::parse(&d.fe.profile.to_text()).unwrap(), songs());
    fe.set_calibration_enabled(true, 48_000);
    assert!(fe.route_prompt(), "the flash step is still to do");
    fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut Vec::new());
    assert_eq!(fe.profile.route_offsets(AudioRoute::Bluetooth), Some((200, 5)));
    assert_eq!(fe.profile.settings.get(Key::InputOffset), 20);
    // Nothing accepted: still only a guess after a relaunch.
    fe.set_audio_route(Some(AudioRoute::Usb), &mut Vec::new());
    let mut fe = FrontEnd::new(Profile::parse(&fe.profile.to_text()).unwrap(), songs());
    fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut Vec::new());
    assert_eq!(fe.profile.route_offsets(AudioRoute::Usb), None);
}

#[test]
fn inherited_offsets_survive_repeated_saves_without_growing_the_profile() {
    for suffix in ["", " future data"] {
        let row = format!("guess 20 -5{suffix}");
        let mut p = Profile::parse(&format!("pulsefire-profile 1\n{row}")).unwrap();
        for _ in 0..3 {
            let text = p.to_text();
            assert_eq!(text.lines().find(|l| l.starts_with("guess ")), Some(row.as_str()));
            p = Profile::parse(&text).unwrap();
        }
    }
}

#[test]
fn damaged_duplicate_guess_preserves_manual_edits_on_route_change() {
    for bad in ["guess x", "guess 20 999 stale", "guess 2 x"] {
        let text = format!("pulsefire-profile 1\nguess 20 5 ext\n{bad}");
        let mut p = Profile::parse(&text).unwrap();
        assert!(p.to_text().lines().any(|l| l == "guess 20 5 ext"));
        let updated = Profile::parse(&format!("{text}\nguess 10 2")).unwrap();
        assert!(updated.to_text().lines().any(|l| l == "guess 10 2"));
        p.route = Some(AudioRoute::Bluetooth);
        p.route_offsets.push((AudioRoute::BuiltIn, 0, 0));
        p.settings.set(Key::InputOffset, 30);
        p.settings.set(Key::VisualOffset, 5);
        let mut fe = FrontEnd::new(Profile::parse(&p.to_text()).unwrap(), songs());
        fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut Vec::new());
        assert_eq!(fe.profile.route_offsets(AudioRoute::Bluetooth), Some((30, 5)), "{bad}");
        assert!(!fe.profile.to_text().contains("guess "));
    }
}

#[test]
fn damaged_guesses_do_not_claim_a_new_output_or_survive_calibration() {
    for row in ["guess 10", "guess", "guess 999 0", "guess 0 -999", "guess x 0"] {
        let mut p = Profile::parse(&format!("pulsefire-profile 1\n{row}")).unwrap();
        p.route = Some(AudioRoute::Bluetooth);
        p.route_offsets.push((AudioRoute::BuiltIn, 0, 0));
        let mut fe = FrontEnd::new(p, songs());
        fe.set_calibration_enabled(true, 48_000);
        fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut Vec::new());
        fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut Vec::new());
        assert!(fe.route_prompt(), "{row}");
        fe.calibration_done();
        assert!(!fe.profile.to_text().lines().any(|l| l.starts_with("guess")), "{row}");
    }
}

#[test]
fn guess_extensions_stay_with_the_output_that_wrote_them() {
    let mut p = Profile::parse("pulsefire-profile 1\nguess 0 0 bt-data").unwrap();
    p.route = Some(AudioRoute::Bluetooth);
    p.route_offsets.push((AudioRoute::BuiltIn, 0, 0));
    let mut fe = FrontEnd::new(p, songs());
    fe.set_audio_route(Some(AudioRoute::Usb), &mut Vec::new());
    assert!(!fe.profile.to_text().contains("bt-data"));
}

fn finish_late(d: &mut Driver) {
    let r = run(1, Difficulty::Normal, Grade::S, 9_000, false);
    assert_eq!(r.offset_hint(), Some(15));
    d.fe.song_finished(r, &mut d.cmds);
    d.frame(Default::default());
    assert_eq!(d.fe.profile.total_stars(), 3);
}

fn no_offset(d: &mut Driver, expected: i32) {
    d.frame(Default::default());
    assert!(d.fe.layout().find(Act::ApplyOffset).is_none());
    d.take();
    // Even an action from the previous layout must leave this output alone.
    d.fe.activate_quiet(Act::ApplyOffset, &mut d.cmds);
    assert_eq!(d.fe.profile.settings.get(Key::InputOffset), expected);
    assert!(d.take().is_empty());
}

#[test]
fn silent_hits_cannot_calibrate_a_late_stream() {
    let mut d = Driver::new();
    d.fe.set_audio_fault(AudioFault::Off);
    d.click(Act::Play);
    d.click(Act::Start);
    finish_late(&mut d);
    no_offset(&mut d, 0);
    d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
    d.fe.set_audio_fault(AudioFault::None);
    no_offset(&mut d, 0);

    d.click(Act::Retry);
    finish_late(&mut d);
    d.click(Act::ApplyOffset);
    assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 15);
    d.fe.activate_quiet(Act::ApplyOffset, &mut d.cmds);
    assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 15);
}

#[test]
fn a_route_change_retires_the_suggestion_even_during_watch() {
    for when in [Screen::Paused, Screen::Results, Screen::Replay] {
        let mut d = Driver::new();
        d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
        d.fe.profile.route_offsets.push((AudioRoute::Bluetooth, 140, -130));
        d.click(Act::Play);
        d.click(Act::Start);
        if when == Screen::Paused {
            d.fe.pause(&mut d.cmds);
        } else {
            finish_late(&mut d);
            assert!(d.fe.layout().find(Act::ApplyOffset).is_some());
            if when == Screen::Replay {
                d.fe.set_replay_available(true);
                d.click(Act::WatchReplay);
            }
        }
        assert_eq!(d.fe.screen(), when);
        d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut d.cmds);
        if when == Screen::Paused {
            d.click(Act::Resume);
            finish_late(&mut d);
        } else if when == Screen::Replay {
            d.fe.replay_finished(&mut d.cmds);
        }
        no_offset(&mut d, 140);
        d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
        no_offset(&mut d, 0);
    }
}

#[test]
fn only_a_confirmed_return_to_the_same_output_keeps_the_hint() {
    for route in [Some(AudioRoute::BuiltIn), None] {
        let mut d = Driver::new();
        d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
        d.click(Act::Play);
        d.click(Act::Start);
        d.fe.pause(&mut d.cmds);
        d.fe.set_audio_route(route, &mut d.cmds);
        d.click(Act::Resume);
        finish_late(&mut d);
        if route.is_some() {
            d.click(Act::ApplyOffset);
            assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 15);
        } else {
            no_offset(&mut d, 0);
            d.click(Act::Retry);
            finish_late(&mut d);
            no_offset(&mut d, 0);
            assert_eq!(d.fe.profile.route, Some(AudioRoute::BuiltIn));
        }
    }
}

#[test]
fn guided_clicks_replace_an_inherited_guess_only_on_the_active_output() {
    use AudioRoute::{Bluetooth, BuiltIn};
    for guess in ["", "guess 0 broken"] {
        let text = format!("pulsefire-profile 1\nroute bluetooth\noffsets builtin 12 -4\n{guess}");
        let mut d = Driver::new();
        d.fe = FrontEnd::new(Profile::parse(&text).unwrap(), songs());
        d.fe.set_calibration_enabled(true, 44_100);
        d.fe.set_guided(true);
        d.fe.set_audio_route(Some(Bluetooth), &mut d.cmds);
        assert!(d.fe.route_prompt());
        d.click(Act::Posture(false));
        d.click(Act::CalStart);
        let mut last = 0;
        for click in d.fe.calibration_stimuli() {
            last = click + 11_025;
            d.fe.calibration_frame(Some(last), Some(last), &mut d.cmds);
            assert!(d.fe.calibration_tap(last));
            // Missing and rewound polls cannot count the same click twice.
            d.fe.calibration_frame(None, None, &mut d.cmds);
            d.fe.calibration_frame(Some(click), Some(click), &mut d.cmds);
            assert!(!d.fe.calibration_tap(click));
        }
        d.fe.calibration_frame(Some(last + 44_100), None, &mut d.cmds);
        d.take();
        d.click(Act::CalAccept);
        assert!(d.take().contains(&Command::SaveProfile));
        let saved = Profile::parse(&d.fe.profile.to_text()).unwrap();
        assert!(saved.calibrated && saved.route_guess.is_none());
        let mut fe = FrontEnd::new(saved, songs());
        for (route, expected) in [(BuiltIn, (12, -4)), (Bluetooth, (250, -250))] {
            fe.set_audio_route(Some(route), &mut d.cmds);
            let s = &fe.profile.settings;
            assert_eq!((s.get(Key::InputOffset), s.get(Key::VisualOffset)), expected);
        }
    }
}
