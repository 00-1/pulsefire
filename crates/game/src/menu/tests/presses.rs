use super::*;

#[test]
fn settings_adjust_with_repeat_and_save_on_back() {
    let mut d = Driver::new();
    d.click(Act::Settings);
    assert_eq!(d.fe.screen(), Screen::Settings);
    let ray = d.ray_at(Act::Inc(Key::InputOffset));
    d.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
    d.frame(MenuInput { rays: [None, Some(ray)], trigger_down: [false, true], trigger_held: [false, true], ..Default::default() });
    assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 1);
    // Hold for one second at 90 Hz: 0.4 s delay then every 60 ms.
    for _ in 0..90 {
        d.frame(MenuInput { rays: [None, Some(ray)], trigger_held: [false, true], ..Default::default() });
    }
    let v = d.fe.profile.settings.get(Key::InputOffset);
    assert!((10..=12).contains(&v), "repeat gave {v}");
    d.click(Act::Toggle(Key::Seated));
    assert!(d.fe.profile.settings.flag(Key::Seated));
    // Tracer colours are locked at 0 stars: + does nothing.
    d.click(Act::Inc(Key::TracerColour));
    assert_eq!(d.fe.profile.settings.get(Key::TracerColour), 0);
    d.take();
    d.click(Act::Back);
    assert_eq!(d.take(), vec![Command::SaveProfile]);
    assert_eq!(d.fe.screen(), Screen::Title);
}

#[test]
fn confirm_keeps_the_visible_action_when_the_title_changes() {
    let mut d = Driver::new();
    d.fe.focus = d.fe.layout().find(Act::Settings);
    d.fe.set_calibration_enabled(true, 48_000);
    d.frame(MenuInput { confirm: true, stick: [0.0, 1.0], ..Default::default() });
    assert_eq!(d.fe.screen(), Screen::Settings);
    d.frame(MenuInput { stick: [0.0, 1.0], ..Default::default() });
    assert_eq!(d.fe.focus, None, "the held stick must not navigate the new panel");
}

#[test]
fn losing_focus_does_not_confirm_the_default_in_the_same_frame() {
    let mut d = Driver::new();
    d.fe.set_audio_fault(AudioFault::Off);
    d.frame(MenuInput::default());
    d.fe.focus = d.fe.layout().find(Act::RetryAudio);
    d.fe.set_audio_fault(AudioFault::None);
    d.frame(MenuInput { confirm: true, ..Default::default() });
    assert_eq!(d.fe.screen(), Screen::Title);
    assert_eq!(d.fe.focus, None);
    assert_eq!(d.cmds.last(), Some(&Command::Feedback { hand: None, kind: Feedback::Denied, source: None }));
    d.frame(MenuInput::default());
    d.frame(MenuInput { confirm: true, ..Default::default() });
    assert_eq!(d.fe.screen(), Screen::Playing);
}

#[test]
fn simultaneous_presses_commit_only_the_visible_choice() {
    let mut d = Driver::new();
    let source = d.fe.button_source(d.fe.layout().find(Act::Play)).unwrap();
    let rays = [Some(d.ray_at(Act::Tutorial)), Some(d.ray_at(Act::Play))];
    d.frame(MenuInput {
        rays,
        trigger_down: [true; 2],
        confirm: true,
        ..Default::default()
    });
    assert_eq!(d.fe.screen(), Screen::SongSelect);
    let cues: Vec<_> = d.cmds.iter().filter(|c| matches!(c, Command::Feedback { .. })).collect();
    assert_eq!(cues, [&Command::Feedback { hand: Some(Hand::Right), kind: Feedback::Select, source: Some(source) }]);
    assert!(matches!(d.take().as_slice(), [Command::Preview(Some(_))]));
    d.frame(MenuInput::default());
    let mods = Some(d.ray_at(Act::Mods));
    d.frame(MenuInput {
        rays: [mods; 2],
        trigger_down: [true; 2],
        ..Default::default()
    });
    assert_eq!(d.fe.chosen_modifier(), Modifier::None.next());
    d.frame(MenuInput::default());
    let start = Some(d.ray_at(Act::Start));
    d.frame(MenuInput {
        rays: [start; 2],
        trigger_down: [true; 2],
        back: true,
        ..Default::default()
    });
    assert_eq!(d.fe.screen(), Screen::Title);
    assert!(matches!(d.take().as_slice(), [Command::Preview(None)]));
}
