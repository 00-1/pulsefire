use super::*;

fn act_in_focus(d: &Driver) -> Act {
    d.fe.layout().buttons[d.fe.focus.expect("focus")].act
}

fn song_select() -> Driver {
    let mut d = Driver::new();
    d.fe.profile.tutorial_done = true;
    d.fe.dirty = true;
    d.frame(MenuInput::default());
    d.frame(MenuInput { confirm: true, ..Default::default() });
    assert_eq!(d.fe.screen(), Screen::SongSelect);
    d.frame(MenuInput::default());
    d.frame(MenuInput { stick: [0.0, -1.0], ..Default::default() });
    d.frame(MenuInput::default());
    assert_eq!(act_in_focus(&d), Act::Start);
    d
}

#[test]
fn a_held_stick_keeps_moving_focus_after_a_pause() {
    let mut d = song_select();
    let left = MenuInput { stick: [-1.0, 0.0], ..Default::default() };
    // 90 Hz: one step at once, the next after 0.45 s, then every 0.16 s.
    for _ in 0..30 {
        d.frame(left);
    }
    assert_eq!(act_in_focus(&d), Act::Section, "one step before the delay");
    for _ in 30..45 {
        d.frame(left);
    }
    assert_eq!(act_in_focus(&d), Act::Tempo, "the hold repeats");
    for _ in 45..60 {
        d.frame(left);
    }
    assert_eq!(act_in_focus(&d), Act::NoFail);
    // Half way back to centre the repeat stops, and pushing again from
    // there is no fresh push: the stick must come back to centre.
    for _ in 0..60 {
        d.frame(MenuInput { stick: [-0.5, 0.0], ..Default::default() });
    }
    d.frame(left);
    assert_eq!(act_in_focus(&d), Act::NoFail, "a half release neither repeats nor re-arms");
    d.frame(MenuInput::default());
    d.frame(MenuInput { stick: [1.0, 0.0], ..Default::default() });
    assert_eq!(act_in_focus(&d), Act::Tempo, "centred, a push moves at once");
}

#[test]
fn a_stick_held_through_a_screen_change_stays_still_on_the_new_panel() {
    let mut d = song_select();
    d.frame(MenuInput { back: true, stick: [0.0, 1.0], ..Default::default() });
    assert_eq!(d.fe.screen(), Screen::Title);
    for _ in 0..90 {
        d.frame(MenuInput { stick: [0.0, 1.0], ..Default::default() });
    }
    assert_eq!(d.fe.focus, None, "no repeat on a panel the stick never pushed");
}

#[test]
fn a_held_a_on_a_focused_plus_repeats_until_focus_leaves() {
    let mut d = Driver::new();
    d.click(Act::Settings);
    d.fe.focus = d.fe.layout().find(Act::Inc(Key::InputOffset));
    d.frame(MenuInput { confirm: true, confirm_held: true, ..Default::default() });
    assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 1);
    // Same pace as a held trigger: 0.4 s delay, then every 60 ms.
    for _ in 0..90 {
        d.frame(MenuInput { confirm_held: true, ..Default::default() });
    }
    let v = d.fe.profile.settings.get(Key::InputOffset);
    assert!((10..=12).contains(&v), "repeat gave {v}");
    // Moving focus away ends it, even with A/X still down.
    d.frame(MenuInput { confirm_held: true, stick: [0.0, -1.0], ..Default::default() });
    assert_ne!(act_in_focus(&d), Act::Inc(Key::InputOffset));
    let v = d.fe.profile.settings.get(Key::InputOffset);
    for _ in 0..90 {
        d.frame(MenuInput { confirm_held: true, ..Default::default() });
    }
    assert_eq!(d.fe.profile.settings.get(Key::InputOffset), v);
    // Released, nothing repeats.
    d.frame(MenuInput::default());
    assert_eq!(d.fe.profile.settings.get(Key::InputOffset), v);
}

#[test]
fn a_held_a_on_an_ordinary_button_does_not_repeat() {
    let mut d = Driver::new();
    d.click(Act::Settings);
    if let Some(p) = d.fe.settings_page_of(Key::Seated) {
        d.click(Act::Page(p as u8));
    }
    d.fe.focus = d.fe.layout().find(Act::Toggle(Key::Seated));
    assert!(d.fe.focus.is_some());
    d.frame(MenuInput { confirm: true, confirm_held: true, ..Default::default() });
    assert!(d.fe.profile.settings.flag(Key::Seated));
    for _ in 0..90 {
        d.frame(MenuInput { confirm_held: true, ..Default::default() });
    }
    assert!(d.fe.profile.settings.flag(Key::Seated), "a toggle flips once per press");
}
