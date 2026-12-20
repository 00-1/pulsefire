use super::*;
use crate::menu::held::{DRAIN_SECS, HINT, HINT_SECS, HOLD_SECS};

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

fn paused() -> Driver {
    let mut d = Driver::new();
    d.click(Act::Play);
    d.click(Act::Start);
    assert_eq!(d.fe.screen(), Screen::Playing);
    d.fe.pause(&mut d.cmds);
    d.frame(MenuInput::default());
    assert_eq!(d.fe.screen(), Screen::Paused);
    d.take();
    d
}

#[test]
fn quit_on_pause_takes_a_hold_not_a_pull() {
    let mut d = paused();
    // A pull, even one held for most of the time, leaves the run paused.
    d.click(Act::QuitSong);
    let ray = d.ray_at(Act::QuitSong);
    let on = |down| MenuInput { rays: [None, Some(ray)], trigger_down: [false, down], trigger_held: [false, true], ..Default::default() };
    d.frame(on(true));
    for _ in 0..(0.9 * HOLD_SECS * 90.0) as usize {
        d.frame(on(false));
    }
    d.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
    assert_eq!((d.fe.screen(), d.take()), (Screen::Paused, vec![]));
    // While held, the button fills; then it quits once, at its time.
    let t0 = d.t;
    d.frame(on(true));
    for _ in 0..45 {
        d.frame(on(false));
    }
    let mut quads = Vec::new();
    d.fe.build_hold(&mut quads);
    // A third of a hold: two of the six blocks full, only a front block
    // after them may be dimmer (`fill_steps`).
    assert!((2..=3).contains(&quads.len()), "QUIT fills while held: {quads:?}");
    assert!(quads[..2].iter().all(|q| q.colour[..3] == crate::ui::WARN), "{quads:?}");
    while d.fe.screen() == Screen::Paused {
        d.frame(on(false));
        assert!(d.t - t0 < 2.0 * HOLD_SECS);
    }
    assert!((d.t - t0 - HOLD_SECS).abs() < 0.05, "{}", d.t - t0);
    assert_eq!(d.take(), vec![Command::QuitSong, Command::Preview(Some(d.fe.selected_song()))]);
    assert_eq!(d.fe.screen(), Screen::SongSelect);
}

#[test]
fn quit_on_pause_takes_a_held_confirm_too() {
    let mut d = paused();
    // The first push lands on RESUME, then down the column.
    for _ in 0..3 {
        d.frame(MenuInput { stick: [0.0, -1.0], ..Default::default() });
        d.frame(MenuInput::default());
    }
    assert_eq!(act_in_focus(&d), Act::QuitSong);
    d.frame(MenuInput { confirm: true, confirm_held: true, ..Default::default() });
    d.frame(MenuInput::default());
    assert_eq!(d.fe.screen(), Screen::Paused, "a tap of A/X does not quit");
    d.frame(MenuInput { confirm: true, confirm_held: true, ..Default::default() });
    for _ in 0..(HOLD_SECS * 90.0) as usize + 2 {
        d.frame(MenuInput { confirm_held: true, ..Default::default() });
    }
    assert_eq!(d.fe.screen(), Screen::SongSelect);
    assert!(d.take().contains(&Command::QuitSong));
}

#[test]
fn quit_with_the_head_lost_stays_one_pull() {
    // Headset off: no held trigger arrives, so the escape is a pull.
    let mut d = paused();
    d.fe.set_quit_only(true);
    let ray = d.ray_at(Act::QuitSong);
    d.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
    d.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
    d.fe.quit_if_pointed(1, &mut d.cmds);
    assert!(d.take().contains(&Command::QuitSong));
    assert_eq!(d.fe.screen(), Screen::SongSelect);
}

/// Song flips since the last take: each one asks for its preview (none
/// for a locked song).
fn flips(d: &mut Driver) -> usize {
    d.take().iter().filter(|c| matches!(c, Command::Preview(_))).count()
}

#[test]
fn a_held_trigger_on_a_song_arrow_flips_through_the_songs() {
    let mut d = song_select();
    let n = d.fe.songs.len();
    let first = d.fe.selected_song();
    d.take();
    let ray = d.ray_at(Act::NextSong);
    let on = |down| MenuInput { rays: [None, Some(ray)], trigger_down: [false, down], trigger_held: [false, true], ..Default::default() };
    d.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
    d.frame(on(true));
    assert_eq!(flips(&mut d), 1, "the pull moves at once");
    // 0.4 s delay, then one song every 0.3 s: by 1.05 s, three more.
    for _ in 0..95 {
        d.frame(on(false));
    }
    assert_eq!(flips(&mut d), 3, "slower than a held +, one card at a time");
    assert_eq!(d.fe.selected_song(), (first + 4) % n);
    // Released, it stops.
    for _ in 0..90 {
        d.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
    }
    assert_eq!(flips(&mut d), 0);
    // Sliding off the arrow with the trigger still down stops it too.
    d.frame(on(true));
    d.frame(MenuInput { trigger_held: [false, true], ..Default::default() });
    for _ in 0..90 {
        d.frame(MenuInput { trigger_held: [false, true], ..Default::default() });
    }
    assert_eq!(flips(&mut d), 1);
}

#[test]
fn a_held_a_on_a_song_arrow_flips_and_a_hitch_gives_no_burst() {
    let mut d = song_select();
    let n = d.fe.songs.len();
    d.fe.focus = d.fe.layout().find(Act::PrevSong);
    let first = d.fe.selected_song();
    d.take();
    d.frame(MenuInput { confirm: true, confirm_held: true, ..Default::default() });
    assert_eq!(d.fe.selected_song(), (first + n - 1) % n);
    for _ in 0..45 {
        d.frame(MenuInput { confirm_held: true, ..Default::default() });
    }
    assert_eq!(flips(&mut d), 2, "the press, then one after the delay");
    // A two-second stall, then the hold goes on: one step, not seven.
    d.t += 2.0;
    d.frame(MenuInput { confirm_held: true, ..Default::default() });
    assert_eq!(flips(&mut d), 1);
    for _ in 0..20 {
        d.frame(MenuInput { confirm_held: true, ..Default::default() });
    }
    assert_eq!(flips(&mut d), 0, "a fresh interval after the stall");
}

fn text_of(d: &Driver, act: Act) -> String {
    d.fe.layout().buttons[d.fe.layout().find(act).expect("on screen")].text.clone()
}

/// The light of the fill blocks drawn over a held or let-go button, if any:
/// each block's width times its tone.
fn fill_width(d: &Driver) -> Option<f32> {
    let mut quads = Vec::new();
    d.fe.build_hold(&mut quads);
    assert!(quads.len() <= crate::menu::fill_steps::BLOCKS);
    (!quads.is_empty()).then(|| quads.iter().map(|q| q.size[0] * q.colour[1] / crate::ui::WARN[1]).sum())
}

#[test]
fn a_quit_let_go_too_soon_says_hold_and_drains_back() {
    let mut d = paused();
    let ray = d.ray_at(Act::QuitSong);
    let on = |down, held| MenuInput { rays: [None, Some(ray)], trigger_down: [false, down], trigger_held: [false, held], ..Default::default() };
    d.frame(on(false, false));
    d.frame(on(true, true));
    for _ in 0..45 {
        d.frame(on(false, true));
    }
    let held = fill_width(&d).expect("fills while held");
    assert_eq!(text_of(&d, Act::QuitSong), "QUIT", "no hint while the first hold runs");
    // Let go at a third: the run stays, the button says HOLD (icon kept)
    // and the fill drains back from where it was.
    d.frame(on(false, false));
    assert_eq!((d.fe.screen(), d.take()), (Screen::Paused, vec![]));
    d.frame(on(false, false));
    assert_eq!(text_of(&d, Act::QuitSong), HINT);
    let b = &d.fe.layout().buttons[d.fe.layout().find(Act::QuitSong).unwrap()];
    assert_eq!(b.icon, Some(Icon::Quit));
    // A frame later the fill has stepped down at least one flat tone.
    d.frame(on(false, false));
    let draining = fill_width(&d).expect("drains back");
    assert!(draining < held, "{draining} < {held}");
    let t0 = d.t;
    while d.t - t0 < DRAIN_SECS {
        d.frame(on(false, false));
    }
    assert_eq!(fill_width(&d), None, "drained within {DRAIN_SECS} s");
    assert_eq!(text_of(&d, Act::QuitSong), HINT);
    // Then the word goes back.
    while d.t - t0 < HINT_SECS {
        d.frame(on(false, false));
    }
    assert_eq!(text_of(&d, Act::QuitSong), "QUIT");
    assert_eq!(d.fe.screen(), Screen::Paused);
}

#[test]
fn a_hold_after_the_hint_fills_from_empty_and_still_quits_on_time() {
    let mut d = paused();
    d.click(Act::QuitSong);
    d.frame(MenuInput::default());
    assert_eq!(text_of(&d, Act::QuitSong), HINT, "a tap says HOLD");
    // A/X this time: the hint stays up while held, the fill starts at 0.
    let ray = d.ray_at(Act::QuitSong);
    let t0 = d.t;
    d.frame(MenuInput { rays: [None, Some(ray)], trigger_down: [false, true], trigger_held: [false, true], ..Default::default() });
    let start = fill_width(&d).unwrap_or(0.0);
    assert!(start < 0.05, "a new hold starts empty: {start}");
    d.frame(MenuInput { rays: [None, Some(ray)], trigger_held: [false, true], ..Default::default() });
    let first = fill_width(&d).expect("fills");
    assert!(first > start && first < 0.05, "then its first block shows dim: {first}");
    while d.fe.screen() == Screen::Paused {
        assert_eq!(text_of(&d, Act::QuitSong), HINT, "the word stays while held");
        d.frame(MenuInput { rays: [None, Some(ray)], trigger_held: [false, true], ..Default::default() });
        assert!(d.t - t0 < 2.0 * HOLD_SECS);
    }
    assert!((d.t - t0 - HOLD_SECS).abs() < 0.05, "{}", d.t - t0);
    assert!(d.take().contains(&Command::QuitSong));
    // The next pause starts plain.
    d.click(Act::Start);
    d.fe.pause(&mut d.cmds);
    d.frame(MenuInput::default());
    assert_eq!(text_of(&d, Act::QuitSong), "QUIT");
    assert_eq!(fill_width(&d), None);
}

#[test]
fn a_tapped_bin_shows_the_word_in_place_of_its_icon() {
    let mut d = super::four_players();
    d.click(Act::Players);
    d.frame(MenuInput::default());
    d.click(Act::ClearPlayer(1));
    d.frame(MenuInput::default());
    assert!(!d.take().contains(&Command::ClearPlayer(1)));
    let l = d.fe.layout();
    let b = &l.buttons[l.find(Act::ClearPlayer(1)).unwrap()];
    assert_eq!((b.text.as_str(), b.icon), (HINT, None));
    let w = crate::font::text_width(HINT) as f32 * crate::ui::SMALL_PX;
    assert!(b.small);
    assert!(w < 2.0 * b.rect.hw - 0.02, "HOLD fits the bin: {w} in {}", 2.0 * b.rect.hw);
    // Other bins keep their icon.
    let other = l.buttons.iter().find(|b| matches!(b.act, Act::ClearPlayer(n) if n != 1)).expect("another bin");
    assert_eq!(other.icon, Some(Icon::Bin));
    // Left alone, the hint runs out and the icon comes back.
    let t0 = d.t;
    while d.t - t0 < HINT_SECS + 0.05 {
        d.frame(MenuInput::default());
    }
    let l = d.fe.layout();
    assert_eq!(l.buttons[l.find(Act::ClearPlayer(1)).unwrap()].icon, Some(Icon::Bin));
}
