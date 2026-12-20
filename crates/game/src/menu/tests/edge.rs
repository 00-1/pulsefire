use super::*;

fn down() -> MenuInput {
    MenuInput { stick: [0.0, -1.0], ..Default::default() }
}

fn kinds(d: &Driver) -> Vec<Feedback> {
    d.cmds.iter().filter_map(|c| match c { Command::Feedback { kind, .. } => Some(*kind), _ => None }).collect()
}

fn count(d: &Driver, kind: Feedback) -> usize {
    kinds(d).iter().filter(|&&k| k == kind).count()
}

fn title() -> Driver {
    let mut d = Driver::new();
    d.fe.profile.tutorial_done = true;
    d.fe.dirty = true;
    d.frame(MenuInput::default());
    d.cmds.clear();
    d
}

#[test]
fn a_held_stick_walks_to_the_end_of_a_list_and_bumps_it_once() {
    let mut d = title();
    // Three seconds down: enough repeats to reach the bottom and stay.
    for _ in 0..270 {
        d.frame(down());
    }
    let bottom = d.fe.focus;
    assert!(bottom.is_some());
    assert!(count(&d, Feedback::Hover) >= 2, "the walk moved: {:?}", kinds(&d));
    assert_eq!(count(&d, Feedback::Edge), 1, "one bump however long it is held: {:?}", kinds(&d));
    assert_eq!(kinds(&d).last(), Some(&Feedback::Edge), "the bump comes after the last move");
    // Let go and push again: focus stays, and the bump is heard again.
    d.cmds.clear();
    d.frame(MenuInput::default());
    d.frame(down());
    assert_eq!(d.fe.focus, bottom);
    assert_eq!(kinds(&d), [Feedback::Edge]);
    // Up leaves the bottom: a move, no bump.
    d.cmds.clear();
    d.frame(MenuInput::default());
    d.frame(MenuInput { stick: [0.0, 1.0], ..Default::default() });
    assert_ne!(d.fe.focus, bottom, "up leaves the bottom");
    assert_eq!(kinds(&d), [Feedback::Hover]);
}

/// From every button, a push either moves focus without a bump or keeps
/// it and bumps once. Returns how many pushes bumped.
fn dead_ends(d: &mut Driver, what: &str) -> usize {
    d.frame(MenuInput::default());
    let acts: Vec<Act> = d.fe.layout().buttons.iter().filter(|b| b.enabled || b.previewable).map(|b| b.act).collect();
    let mut bumps = 0;
    for act in acts {
        for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let song = d.fe.song;
            let here = d.fe.layout().find(act);
            d.fe.focus = here;
            d.cmds.clear();
            d.frame(MenuInput { stick: [x, y], ..Default::default() });
            d.frame(MenuInput::default());
            // Out past a song arrow the stick flips the song (`flip.rs`).
            let flip = (act == Act::PrevSong && x < 0.0) || (act == Act::NextSong && x > 0.0);
            if flip {
                assert_eq!(kinds(d), [Feedback::Select], "{what}: {act:?} along ({x}, {y}) flips");
                d.fe.song = song;
                d.fe.dirty = true;
                d.frame(MenuInput::default());
            } else if d.fe.focus == here {
                assert_eq!(kinds(d), [Feedback::Edge], "{what}: {act:?} along ({x}, {y})");
                bumps += 1;
            } else {
                assert!(!kinds(d).contains(&Feedback::Edge), "{what}: {act:?} along ({x}, {y}) moved and bumped");
            }
        }
    }
    bumps
}

#[test]
fn every_dead_end_bumps_and_keeps_focus() {
    let mut d = title();
    assert!(dead_ends(&mut d, "title") > 0, "the title has edges");
    d.click(Act::Play);
    assert!(dead_ends(&mut d, "song select") > 0, "song select has edges");
    d.click(Act::Start);
    d.fe.pause(&mut d.cmds);
    assert!(dead_ends(&mut d, "pause") > 0, "pause has edges");
}

#[test]
fn the_first_push_with_nothing_in_focus_never_bumps() {
    let mut d = title();
    assert_eq!(d.fe.focus, None);
    d.frame(MenuInput { stick: [0.0, 1.0], ..Default::default() });
    assert!(d.fe.focus.is_some());
    assert_eq!(kinds(&d), [Feedback::Hover]);
}
