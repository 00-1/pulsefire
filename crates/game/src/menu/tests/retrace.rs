use super::*;

const DIRS: [(f32, f32); 4] = [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)];

/// One stick push along `dir`, then back to the centre.
fn push(d: &mut Driver, (x, y): (f32, f32)) {
    d.frame(MenuInput { stick: [x, y], ..Default::default() });
    d.frame(MenuInput::default());
}

fn in_focus(d: &Driver) -> Option<Act> {
    d.fe.focus.map(|i| d.fe.layout().buttons[i].act)
}

/// From every button the stick can stand on, a push and the opposite push
/// come back to it.
fn round_trips(d: &mut Driver, what: &str) {
    d.frame(MenuInput::default());
    let acts: Vec<Act> = d.fe.layout().buttons.iter().filter(|b| b.enabled || b.previewable).map(|b| b.act).collect();
    assert!(acts.len() > 1, "{what}: a panel to walk");
    for act in acts {
        for dir in DIRS {
            let chart = (d.fe.song, d.fe.difficulty, d.fe.section);
            let page = d.fe.settings_page;
            d.fe.focus = d.fe.layout().find(act);
            push(d, dir);
            let to = in_focus(d);
            if d.fe.settings_page != page {
                // Along the settings tabs the stick opens the tab it lands
                // on (`tabs.rs`): the way back opens the tab it started on.
                push(d, (-dir.0, -dir.1));
                let Act::Page(back) = act else { panic!("{what}: {act:?} along {dir:?} changed the tab") };
                assert_eq!((in_focus(d), d.fe.settings_page), (Some(act), usize::from(back)), "{what}: {act:?} along {dir:?} went to {to:?} and did not come back");
            } else if d.fe.song != chart.0 {
                // Out past a song arrow the stick flips songs (`flip.rs`),
                // not focus: put the chart back for the next push.
                (d.fe.song, d.fe.difficulty, d.fe.section) = chart;
                d.fe.dirty = true;
                d.frame(MenuInput::default());
            } else if to != Some(act) {
                push(d, (-dir.0, -dir.1));
                assert_eq!(in_focus(d), Some(act), "{what}: {act:?} along {dir:?} went to {to:?} and did not come back");
            }
            if d.fe.settings_page != page {
                // The way back along the tabs opened another: the page the
                // walk is on comes back for the next push.
                d.fe.settings_page = page;
                d.fe.dirty = true;
                d.frame(MenuInput::default());
            }
        }
    }
}

fn played() -> Driver {
    let mut d = Driver::new();
    d.fe.profile.tutorial_done = true;
    d.fe.dirty = true;
    d.frame(MenuInput::default());
    d
}

#[test]
fn every_push_and_its_opposite_come_back_on_each_screen() {
    // A first launch's title offers TUTORIAL beside the main entries.
    let mut d = Driver::new();
    round_trips(&mut d, "first title");
    let mut d = played();
    round_trips(&mut d, "title");
    d.click(Act::Play);
    round_trips(&mut d, "song select");
    d.click(Act::Mods);
    d.click(Act::Section);
    round_trips(&mut d, "song select, practice");
    d.click(Act::Start);
    d.fe.pause(&mut d.cmds);
    round_trips(&mut d, "practice pause");
    d.click(Act::Resume);
    d.fe.song_finished(run(1, Difficulty::Normal, Grade::S, 9_000, false), &mut d.cmds);
    assert_eq!(d.fe.screen(), Screen::Results);
    round_trips(&mut d, "results");
    d.frame(MenuInput { back: true, ..Default::default() });
    d.click(Act::Back);
    d.click(Act::Settings);
    for page in 0..d.fe.settings_pages() {
        d.click(Act::Page(page as u8));
        round_trips(&mut d, &format!("settings page {page}"));
    }
    d.click(Act::Back);
    d.click(Act::Records);
    round_trips(&mut d, "records");
    d.click(Act::Rewards);
    round_trips(&mut d, "rewards");
    // A shared headset: the player chip, the slots and their bins, CROWNS.
    let mut d = four_players();
    round_trips(&mut d, "shared title");
    d.click(Act::Players);
    round_trips(&mut d, "players");
    d.click(Act::Back);
    d.click(Act::Records);
    round_trips(&mut d, "shared records");
}

#[test]
fn a_held_stick_walks_back_the_way_it_came() {
    let mut d = played();
    d.click(Act::Settings);
    d.frame(MenuInput::default());
    let start = d.fe.layout().find(Act::Back);
    d.fe.focus = start;
    // Up four, right two, then the same back: the lefts undo the rights
    // first, then the downs undo the ups. A push at an edge moves nothing
    // and leaves nothing to undo.
    let path = [(0.0, 1.0), (0.0, 1.0), (0.0, 1.0), (0.0, 1.0), (1.0, 0.0), (1.0, 0.0)];
    let mut walked = Vec::new();
    for dir in path {
        let before = in_focus(&d);
        push(&mut d, dir);
        if in_focus(&d) != before {
            walked.push((dir, before));
        }
    }
    assert!(walked.len() >= 4, "a walk on SETTINGS: {walked:?}");
    for &(dir, before) in walked.iter().rev() {
        push(&mut d, (-dir.0, -dir.1));
        assert_eq!(in_focus(&d), before, "back along {dir:?}");
    }
    assert_eq!(d.fe.focus, start);
}

#[test]
fn focus_put_elsewhere_starts_a_new_trail() {
    let mut d = played();
    d.fe.focus = d.fe.layout().find(Act::Settings);
    push(&mut d, (0.0, 1.0));
    let up = in_focus(&d).expect("a button above SETTINGS");
    assert_ne!(up, Act::Settings);
    // The laser puts focus on another button; down from there goes to
    // whatever is below it, not to SETTINGS by the old trail.
    let other = d.fe.layout().buttons.iter().map(|b| b.act).find(|&a| a != up && a != Act::Settings && d.fe.layout().buttons[d.fe.layout().find(a).unwrap()].enabled).unwrap();
    let from = d.fe.layout().find(other).unwrap();
    d.fe.focus = Some(from);
    push(&mut d, (0.0, -1.0));
    let expected = d.fe.layout().neighbour(from, 0.0, -1.0).or(Some(from));
    assert_eq!(d.fe.focus, expected);
}
