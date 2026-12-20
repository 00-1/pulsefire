use super::*;

fn push(d: &mut Driver, x: f32, y: f32) {
    d.frame(MenuInput { stick: [x, y], ..Default::default() });
    d.frame(MenuInput::default());
}

fn act_in_focus(d: &Driver) -> Act {
    d.fe.layout().buttons[d.fe.focus.expect("focus")].act
}

fn presses(d: &Driver) -> usize {
    d.cmds.iter().filter(|c| matches!(c, Command::Feedback { kind: Feedback::Select, .. })).count()
}

/// SETTINGS with focus on the first tab.
fn settings() -> Driver {
    let mut d = Driver::new();
    d.click(Act::Settings);
    assert!(d.fe.settings_pages() >= 3, "enough tabs to walk");
    d.fe.focus = d.fe.layout().find(Act::Page(0));
    d.frame(MenuInput::default());
    d.cmds.clear();
    d
}

#[test]
fn a_sideways_push_along_the_tabs_opens_each_tab_without_a_press() {
    let mut d = settings();
    let n = d.fe.settings_pages();
    for p in 1..n {
        push(&mut d, 1.0, 0.0);
        assert_eq!(d.fe.settings_page, p, "right opens tab {p}");
        assert_eq!(act_in_focus(&d), Act::Page(p as u8), "focus stays on the tab");
    }
    // Past the last tab: the edge, the page stays.
    push(&mut d, 1.0, 0.0);
    assert_eq!(d.fe.settings_page, n - 1);
    push(&mut d, -1.0, 0.0);
    assert_eq!(d.fe.settings_page, n - 2, "left goes back a tab");
    assert_eq!(presses(&d), 0, "a hover tick each step, never a press click");
}

#[test]
fn a_held_stick_walks_every_tab() {
    let mut d = settings();
    for _ in 0..360 {
        d.frame(MenuInput { stick: [1.0, 0.0], ..Default::default() });
    }
    assert_eq!(d.fe.settings_page, d.fe.settings_pages() - 1);
    assert_eq!(act_in_focus(&d), Act::Page(d.fe.settings_page as u8));
}

#[test]
fn up_from_the_rows_lands_on_the_open_tab_and_keeps_the_page() {
    let mut d = settings();
    let last = d.fe.settings_pages() - 1;
    d.click(Act::Page(last as u8));
    // Focus on a row put there by the laser, not by the stick: no trail back.
    let row = d.fe.layout().buttons.iter().position(|b| b.enabled && !matches!(b.act, Act::Page(_) | Act::Back | Act::Lab)).expect("a row");
    d.fe.focus = Some(row);
    d.frame(MenuInput::default());
    for _ in 0..SETTINGS_ROWS + 1 {
        if matches!(act_in_focus(&d), Act::Page(_)) {
            break;
        }
        push(&mut d, 0.0, 1.0);
    }
    assert_eq!(act_in_focus(&d), Act::Page(last as u8), "the open tab, not the one above the row");
    assert_eq!(d.fe.settings_page, last, "going up never swaps the page");
    // And down from the tab goes back into the rows of the same page.
    push(&mut d, 0.0, -1.0);
    assert!(!matches!(act_in_focus(&d), Act::Page(_)));
    assert_eq!(d.fe.settings_page, last);
}

#[test]
fn a_laser_over_a_tab_does_not_open_it() {
    let mut d = settings();
    d.fe.focus = d.fe.layout().find(Act::Page(2));
    d.frame(MenuInput::default());
    assert_eq!(d.fe.settings_page, 0, "focus alone opens nothing; only the stick's step does");
}
