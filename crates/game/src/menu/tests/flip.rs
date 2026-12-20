use super::*;

fn left() -> MenuInput {
    MenuInput { stick: [-1.0, 0.0], ..Default::default() }
}

fn right() -> MenuInput {
    MenuInput { stick: [1.0, 0.0], ..Default::default() }
}

fn kinds(d: &Driver) -> Vec<Feedback> {
    d.cmds.iter().filter_map(|c| match c { Command::Feedback { kind, .. } => Some(*kind), _ => None }).collect()
}

fn previews(d: &Driver) -> usize {
    d.cmds.iter().filter(|c| matches!(c, Command::Preview(_))).count()
}

fn act_in_focus(d: &Driver) -> Act {
    d.fe.layout().buttons[d.fe.focus.expect("focus")].act
}

/// Song select with focus on `arrow`, the commands so far cleared.
fn on(arrow: Act) -> Driver {
    let mut d = Driver::new();
    d.fe.profile.tutorial_done = true;
    d.click(Act::Play);
    assert_eq!(d.fe.screen(), Screen::SongSelect);
    d.fe.focus = d.fe.layout().find(arrow);
    d.frame(MenuInput::default());
    d.cmds.clear();
    d
}

#[test]
fn the_stick_pushed_out_past_an_arrow_flips_the_song_and_keeps_focus() {
    let n = songs().len();
    let mut d = on(Act::PrevSong);
    let first = d.fe.song;
    d.frame(left());
    assert_eq!(d.fe.song, (first + n - 1) % n, "left from < goes back one song");
    assert_eq!(act_in_focus(&d), Act::PrevSong);
    assert_eq!(kinds(&d), [Feedback::Select], "a press tick, not the edge bump");
    assert_eq!(previews(&d), 1, "the new song's preview starts");
    // Let go and push again: one more song.
    d.frame(MenuInput::default());
    d.frame(left());
    assert_eq!(d.fe.song, (first + n - 2) % n);

    let mut d = on(Act::NextSong);
    let first = d.fe.song;
    d.frame(right());
    assert_eq!(d.fe.song, (first + 1) % n, "right from > goes on one song");
    assert_eq!(act_in_focus(&d), Act::NextSong);
    assert!(!kinds(&d).contains(&Feedback::Edge));
}

#[test]
fn a_held_stick_flips_at_the_pace_of_a_held_arrow_and_stops_on_release() {
    let mut d = on(Act::NextSong);
    // The setlist wraps round: count the flips, not the songs.
    let flips = |d: &Driver| kinds(d).iter().filter(|&&k| k == Feedback::Select).count();
    // 90 Hz: one flip at once, the next after the stick's 0.45 s wait,
    // then one every 0.3 s (not the 0.16 s of a focus walk).
    for _ in 0..40 {
        d.frame(right());
    }
    assert_eq!(flips(&d), 1, "one flip before the wait is over");
    for _ in 40..45 {
        d.frame(right());
    }
    assert_eq!(flips(&d), 2, "the hold repeats after 0.45 s");
    for _ in 45..65 {
        d.frame(right());
    }
    assert_eq!(flips(&d), 2, "not again within 0.2 s");
    for _ in 65..75 {
        d.frame(right());
    }
    assert_eq!(flips(&d), 3, "then about one every 0.3 s");
    for _ in 75..135 {
        d.frame(right());
    }
    assert_eq!(flips(&d), 5, "two more in the next 0.67 s");
    d.frame(MenuInput::default());
    for _ in 0..90 {
        d.frame(MenuInput::default());
    }
    assert_eq!(flips(&d), 5, "letting go stops it");
    assert_eq!(previews(&d), 5, "a preview per flip");
    assert_eq!(act_in_focus(&d), Act::NextSong);
}

#[test]
fn other_pushes_from_the_arrows_still_move_focus() {
    let mut d = on(Act::NextSong);
    let song = d.fe.song;
    // Inward from >: focus leaves it, the song stays.
    d.frame(left());
    assert_ne!(act_in_focus(&d), Act::NextSong);
    assert_eq!(d.fe.song, song);
    d.frame(MenuInput::default());
    let mut d = on(Act::PrevSong);
    d.frame(MenuInput { stick: [0.0, -1.0], ..Default::default() });
    assert_ne!(act_in_focus(&d), Act::PrevSong, "down from < moves focus");
    assert_eq!(d.fe.song, song);
    // Away from the arrows a push at the panel's side is still an edge.
    d.fe.focus = d.fe.layout().find(Act::Back);
    d.frame(MenuInput::default());
    d.cmds.clear();
    d.frame(left());
    assert_eq!(act_in_focus(&d), Act::Back);
    assert_eq!(kinds(&d), [Feedback::Edge]);
    assert_eq!(d.fe.song, song);
}
