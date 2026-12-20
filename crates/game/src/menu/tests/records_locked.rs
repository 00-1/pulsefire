use super::*;

fn push(d: &mut Driver, x: f32, y: f32) {
    d.frame(MenuInput { stick: [x, y], ..Default::default() });
    d.frame(MenuInput::default());
}

fn in_focus(d: &Driver) -> Act {
    d.fe.layout().buttons[d.fe.focus.expect("focus")].act
}

fn has_label(d: &Driver, text: &str) -> bool {
    d.fe.layout().labels.iter().any(|m| m.text == text)
}

/// RECORDS on a fresh profile, focus on the first song's cell in `col`.
fn records(col: Difficulty) -> Driver {
    let mut d = Driver::new();
    d.click(Act::Records);
    d.frame(MenuInput::default());
    let first = d.fe.layout().buttons.iter().position(|b| matches!(b.act, Act::Record(_, c) if c == col)).expect("a cell");
    d.fe.focus = Some(first);
    d.frame(MenuInput::default());
    d.cmds.clear();
    d
}

#[test]
fn the_stick_stops_on_a_locked_song_and_the_footer_says_how_many_stars_open_it() {
    let mut d = records(Difficulty::Easy);
    // Down the EASY column to the first song still locked by stars.
    let mut steps = 0;
    while d.fe.layout().buttons[d.fe.focus.unwrap()].enabled {
        push(&mut d, 0.0, -1.0);
        steps += 1;
        assert!(steps < 40, "a locked song is reached by the stick");
    }
    let Act::Record(song, Difficulty::Easy) = in_focus(&d) else { panic!("still in the EASY column: {:?}", in_focus(&d)) };
    let need = d.fe.songs[song].unlock_stars - d.fe.profile.total_stars();
    assert!(has_label(&d, &format!("@  +{need} *")), "the footer gives the stars still needed");
    let title = d.fe.songs[song].title.to_uppercase();
    assert!(d.fe.layout().labels.iter().any(|m| m.text == title && m.colour == ui::WARN), "its row is marked");
    // A press there is refused: no chart opens.
    d.cmds.clear();
    d.frame(MenuInput { confirm: true, ..Default::default() });
    assert_eq!(d.fe.screen(), Screen::Records);
    assert!(d.cmds.iter().any(|c| matches!(c, Command::Feedback { kind: Feedback::Denied, .. })));
    // And the stick comes back up the way it went.
    push(&mut d, 0.0, 1.0);
    assert!(d.fe.layout().buttons[d.fe.focus.unwrap()].enabled, "back on an open chart");
}

#[test]
fn the_stick_steps_onto_a_locked_expert_and_the_footer_asks_for_a_hard_clear() {
    let mut d = records(Difficulty::Hard);
    push(&mut d, 1.0, 0.0);
    let Act::Record(song, Difficulty::Expert) = in_focus(&d) else { panic!("right of HARD is EXPERT: {:?}", in_focus(&d)) };
    assert!(progress::song_unlocked(&d.fe.profile, &d.fe.songs[song]), "the song itself is open");
    assert!(has_label(&d, "@ HARD  C"), "the footer asks for a HARD clear");
    push(&mut d, -1.0, 0.0);
    assert_eq!(in_focus(&d), Act::Record(song, Difficulty::Hard));
    assert!(!has_label(&d, "@ HARD  C"), "an open chart's footer replaces it");
}
