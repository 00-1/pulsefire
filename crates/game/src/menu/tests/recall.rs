use super::*;

fn push_down() -> MenuInput {
    MenuInput { stick: [0.0, -1.0], ..Default::default() }
}

fn act_in_focus(d: &Driver) -> Option<Act> {
    d.fe.focus.map(|i| d.fe.layout().buttons[i].act)
}

/// B/Y, then a first stick push from the centre.
fn back_and_push(d: &mut Driver) {
    d.frame(MenuInput { back: true, ..Default::default() });
    d.frame(MenuInput::default());
    assert_eq!(d.fe.focus, None, "BACK shows no focus by itself");
    d.frame(push_down());
    d.frame(MenuInput::default());
}

#[test]
fn back_to_the_title_puts_the_stick_on_the_entry_left() {
    for act in [Act::Settings, Act::Records] {
        let mut d = Driver::new();
        d.click(act);
        back_and_push(&mut d);
        assert_eq!(d.fe.screen(), Screen::Title);
        assert_eq!(act_in_focus(&d), Some(act), "{act:?}");
    }
    // The BACK button under the laser counts as BACK too.
    let mut d = Driver::new();
    d.click(Act::Settings);
    d.click(Act::Back);
    d.frame(push_down());
    assert_eq!(act_in_focus(&d), Some(Act::Settings));
}

/// Past the tutorial, so PLAY is the main entry.
fn played() -> Driver {
    let mut d = Driver::new();
    d.fe.profile.tutorial_done = true;
    d.fe.dirty = true;
    d.frame(MenuInput::default());
    d
}

#[test]
fn a_x_after_back_still_presses_play() {
    let mut d = played();
    d.click(Act::Settings);
    d.frame(MenuInput { back: true, ..Default::default() });
    d.frame(MenuInput::default());
    d.frame(MenuInput { confirm: true, ..Default::default() });
    assert_eq!(d.fe.screen(), Screen::SongSelect);
}

#[test]
fn back_from_rewards_and_from_records_on_song_select() {
    let mut d = Driver::new();
    d.click(Act::Records);
    d.click(Act::Rewards);
    assert_eq!(d.fe.screen(), Screen::Rewards);
    back_and_push(&mut d);
    assert_eq!(d.fe.screen(), Screen::Records);
    assert_eq!(act_in_focus(&d), Some(Act::Rewards));

    let mut d = Driver::new();
    d.click(Act::Play);
    d.click(Act::Records);
    back_and_push(&mut d);
    assert_eq!(d.fe.screen(), Screen::SongSelect);
    assert_eq!(act_in_focus(&d), Some(Act::Records));
}

#[test]
fn only_back_from_the_screen_it_opened_recalls() {
    // RECORDS, then a chart: song select opens, and BACK from there is
    // not BACK from RECORDS. The title starts on PLAY as before.
    let mut d = played();
    d.click(Act::Records);
    let chart = d.fe.layout().buttons.iter().find(|b| b.enabled && matches!(b.act, Act::Record(..))).unwrap().act;
    d.click(chart);
    assert_eq!(d.fe.screen(), Screen::SongSelect);
    back_and_push(&mut d);
    assert_eq!(d.fe.screen(), Screen::Title);
    assert_eq!(d.fe.focus, d.fe.default_focus());
    assert_eq!(act_in_focus(&d), Some(Act::Play));

    // Pause is not a hub: its stick always starts on RESUME.
    let mut d = Driver::new();
    d.click(Act::Play);
    d.click(Act::Start);
    d.fe.pause(&mut d.cmds);
    d.frame(MenuInput::default());
    d.frame(push_down());
    assert_eq!(act_in_focus(&d), Some(Act::Resume));
}

/// The open tab's rows: every enabled button but the tabs and BACK.
fn rows(d: &Driver) -> Vec<(Act, Rect)> {
    d.fe.layout().buttons.iter().filter(|b| b.enabled && !matches!(b.act, Act::Page(_) | Act::Back)).map(|b| (b.act, b.rect)).collect()
}

#[test]
fn settings_starts_the_stick_on_the_top_row_of_the_open_tab() {
    let mut d = played();
    d.click(Act::Settings);
    d.frame(push_down());
    assert_eq!(act_in_focus(&d), Some(Act::Dec(Key::InputOffset)), "the first row's -, not BACK under the last row");
    // Every tab, opened from the title: one push reaches its top row.
    for page in 0..d.fe.settings_pages() {
        d.frame(MenuInput::default());
        d.click(Act::Page(page as u8));
        back_and_push(&mut d);
        assert_eq!(d.fe.screen(), Screen::Title);
        d.click(Act::Settings);
        d.frame(MenuInput::default());
        assert_eq!(d.fe.focus, None);
        d.frame(MenuInput { stick: [0.0, 1.0], ..Default::default() });
        let rows = rows(&d);
        let (act, at) = rows.iter().copied().find(|&(a, _)| Some(a) == act_in_focus(&d)).unwrap_or_else(|| panic!("page {page}: {:?} is no row", act_in_focus(&d)));
        for (other, r) in rows {
            assert!(r.y < at.y + 1e-4 && (r.y < at.y - 1e-4 || r.x >= at.x), "page {page}: {other:?} sits above or left of {act:?}");
        }
    }
}

#[test]
fn a_x_on_settings_with_nothing_in_focus_still_goes_back() {
    let mut d = played();
    d.click(Act::Settings);
    d.frame(MenuInput::default());
    d.frame(MenuInput { confirm: true, ..Default::default() });
    assert_eq!(d.fe.screen(), Screen::Title);
}

#[test]
fn lab_over_settings_keeps_the_usual_start() {
    let mut d = played();
    d.fe.enable_lab();
    d.click(Act::Settings);
    d.click(Act::Lab);
    assert!(d.fe.lab_open());
    d.fe.focus = None;
    d.frame(push_down());
    assert_eq!(d.fe.focus, d.fe.default_focus());
}
