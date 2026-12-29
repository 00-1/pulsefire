use super::*;

#[test]
fn calibration_flow_sets_input_then_visual_offset() {
    let mut d = Driver::new();
    let l = d.fe.layout();
    assert!(l.find(Act::Calibrate).is_none(), "hidden until the host enables it");
    d.fe.set_calibration_enabled(true, 48_000);
    d.click(Act::Calibrate);
    assert_eq!(d.fe.screen(), Screen::Calibrate);
    d.click(Act::CalStart);
    run_step(&mut d, 30, 4);
    d.click(Act::CalAccept);
    assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 30);
    // Visual: the ring already runs; the player moves it onto the click.
    assert_eq!(nudge_to(&mut d, 12), 12);
    d.click(Act::CalAccept);
    assert_eq!(d.fe.profile.settings.get(Key::VisualOffset), 12);
    assert!(d.fe.profile.calibrated);
    // Step 3: the host runs eight targets with the new offsets.
    d.cmds.clear();
    d.click(Act::CalStart);
    assert!(d.take().contains(&Command::Calibration(CalCommand::Verify { period: 28_800, count: 16 })));
    assert!(d.fe.verifying() && !d.fe.calibration_running());
    let mut out = Vec::new();
    d.fe.build(&mut out);
    assert!(out.is_empty(), "no panel in front of the targets");
    // Triggers during the check do not press anything.
    d.frame(MenuInput { trigger_down: [true, true], ..Default::default() });
    assert!(d.fe.pointers().iter().all(Option::is_none));
    d.fe.verify_finished(VerifyResult { errors_ms: vec![4.0, 7.0, 6.0, 5.0, 8.0, 6.0, 6.0], misses: 1 }, &mut d.cmds);
    assert_eq!(d.cmds.last(), Some(&Command::Calibration(CalCommand::Stop)));
    assert!(!d.fe.verifying());
    d.click(Act::CalShift);
    assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 36);
    // Applied once only.
    d.frame(MenuInput::default());
    assert!(!d.fe.layout().buttons[d.fe.layout().find(Act::CalShift).unwrap()].enabled);
    d.click(Act::CalNudge(-1));
    assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 34);
    assert!(d.take().contains(&Command::SettingChanged(Key::InputOffset)));
    d.click(Act::CalAccept);
    d.cmds.clear();
    d.click(Act::CalDone);
    assert_eq!(d.fe.screen(), Screen::Title);
    assert!(d.take().contains(&Command::SaveProfile));
}

#[test]
fn verify_can_be_cancelled_interrupted_and_skipped() {
    let mut d = Driver::new();
    d.fe.set_calibration_enabled(true, 48_000);
    d.click(Act::Calibrate);
    d.click(Act::CalStart);
    run_step(&mut d, 10, 2);
    d.click(Act::CalAccept);
    // Skipping the visual step still offers the check.
    d.click(Act::CalSkip);
    d.click(Act::CalStart);
    assert!(d.fe.verifying());
    // Focus loss: back to the step 3 intro with the stream stopped.
    d.cmds.clear();
    d.fe.interrupt_calibration(&mut d.cmds);
    assert!(!d.fe.verifying());
    assert_eq!(d.cmds, [Command::Calibration(CalCommand::Stop)]);
    d.click(Act::CalStart);
    assert!(d.fe.verifying());
    // B/Y cancels to the title, stops the stream and keeps step 1.
    d.cmds.clear();
    d.frame(MenuInput { back: true, ..Default::default() });
    assert_eq!(d.fe.screen(), Screen::Title);
    assert!(d.cmds.contains(&Command::Calibration(CalCommand::Stop)));
    assert!(d.cmds.contains(&Command::SaveProfile));
    assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 10);
    // A stale report after cancelling is ignored.
    d.cmds.clear();
    d.fe.verify_finished(VerifyResult::default(), &mut d.cmds);
    assert!(d.cmds.is_empty());
    assert_eq!(d.fe.screen(), Screen::Title);
    // Skip at step 3 finishes.
    d.click(Act::Calibrate);
    d.click(Act::CalStart);
    run_step(&mut d, 10, 2);
    d.click(Act::CalAccept);
    d.click(Act::CalSkip);
    d.click(Act::CalSkip);
    assert!(d.fe.layout().find(Act::CalDone).is_some());
}

#[test]
fn taps_far_ahead_of_the_clicks_are_tried_again_and_change_nothing() {
    let mut d = Driver::new();
    d.fe.set_calibration_enabled(true, 48_000);
    d.click(Act::Calibrate);
    d.click(Act::CalStart);
    run_step(&mut d, -160, 4);
    let l = d.fe.layout();
    assert!(l.find(Act::CalAccept).is_none(), "nothing to accept");
    assert!(l.labels.iter().any(|l| l.text == "TOO EARLY"));
    d.click(Act::CalRetry);
    run_step(&mut d, -70, 4);
    d.click(Act::CalAccept);
    assert_eq!(d.fe.profile.settings.get(Key::InputOffset), -70);
    assert_eq!(d.fe.profile.settings.get(Key::VisualOffset), 0, "early taps never move the picture");
}
