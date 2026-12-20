use super::*;
use std::collections::VecDeque;

const DIRS: [(f32, f32); 4] = [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)];

/// One stick push along `dir`, then back to the centre.
fn push(d: &mut Driver, (x, y): (f32, f32)) {
    d.frame(MenuInput { stick: [x, y], ..Default::default() });
    d.frame(MenuInput::default());
}

fn in_focus(d: &Driver) -> Option<Act> {
    d.fe.focus.map(|i| d.fe.layout().buttons[i].act)
}

/// From where the first push lands, plain pushes reach every button the
/// stick can stand on.
fn all_reachable(d: &mut Driver, what: &str) {
    d.frame(MenuInput::default());
    d.fe.focus = None;
    push(d, (0.0, -1.0));
    let start = d.fe.focus.unwrap_or_else(|| panic!("{what}: the first push lands somewhere"));
    let l = d.fe.layout();
    let mut seen = vec![false; l.buttons.len()];
    let mut todo = VecDeque::from([start]);
    seen[start] = true;
    while let Some(i) = todo.pop_front() {
        for (dx, dy) in DIRS {
            if let Some(n) = l.neighbour(i, dx, dy).filter(|&n| !seen[n]) {
                seen[n] = true;
                todo.push_back(n);
            }
        }
    }
    for (b, seen) in l.buttons.iter().zip(seen) {
        assert!(seen || !(b.enabled || b.previewable), "{what}: {:?} cannot be reached by the stick", b.act);
    }
}

fn played() -> Driver {
    let mut d = Driver::new();
    d.fe.profile.tutorial_done = true;
    d.fe.dirty = true;
    d.frame(MenuInput::default());
    d
}

/// Nine stars: the test tour and ENDLESS are open.
fn toured() -> Driver {
    let mut d = played();
    for diff in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard] {
        let r = run(1, diff, Grade::S, 10, false);
        progress::record_result(&mut d.fe.profile, &songs(), &r);
    }
    d.fe.dirty = true;
    d
}

#[test]
fn every_button_is_reachable_from_where_the_stick_starts() {
    let mut d = Driver::new();
    all_reachable(&mut d, "first title");
    let mut d = played();
    all_reachable(&mut d, "title");
    d.click(Act::Play);
    all_reachable(&mut d, "song select");
    d.click(Act::Mods);
    d.click(Act::Section);
    all_reachable(&mut d, "song select, practice");
    d.click(Act::Start);
    d.fe.pause(&mut d.cmds);
    all_reachable(&mut d, "practice pause");
    d.fe.set_audio_fault(AudioFault::Off);
    all_reachable(&mut d, "pause, no audio");
    d.fe.set_audio_fault(AudioFault::None);
    d.fe.set_calibration_enabled(true, 48_000);
    d.fe.profile.route_guess = Some((0, 0));
    d.fe.dirty = true;
    all_reachable(&mut d, "pause, new audio");
    d.fe.profile.route_guess = None;
    d.click(Act::Resume);
    d.fe.song_finished(run(1, Difficulty::Normal, Grade::S, 9_000, false), &mut d.cmds);
    assert_eq!(d.fe.screen(), Screen::Results);
    all_reachable(&mut d, "results");
    d.frame(MenuInput { back: true, ..Default::default() });
    d.click(Act::Back);
    d.click(Act::Settings);
    for page in 0..d.fe.settings_pages() {
        d.click(Act::Page(page as u8));
        all_reachable(&mut d, &format!("settings page {page}"));
    }
    d.click(Act::Back);
    d.click(Act::Records);
    all_reachable(&mut d, "records");
    d.click(Act::Rewards);
    all_reachable(&mut d, "rewards");
    let mut d = toured();
    all_reachable(&mut d, "title with a tour");
    d.click(Act::Tour);
    all_reachable(&mut d, "tour");
    d.click(Act::NextTour);
    all_reachable(&mut d, "endless");
    let mut d = four_players();
    all_reachable(&mut d, "shared title");
    d.click(Act::Players);
    all_reachable(&mut d, "players");
    d.click(Act::Back);
    d.click(Act::Records);
    all_reachable(&mut d, "shared records");
}

/// A push from `from` along `dir` keeps focus there: nothing lies that way.
fn stays(d: &mut Driver, from: Act, dir: (f32, f32), what: &str) {
    d.frame(MenuInput::default());
    d.fe.focus = d.fe.layout().find(from);
    push(d, dir);
    assert_eq!(in_focus(d), Some(from), "{what}: {from:?} along {dir:?}");
}

#[test]
fn a_push_never_jumps_far_to_the_side() {
    // Left from BACK, the bottom left corner, used to climb to the < arrow
    // at the top of the panel.
    let mut d = played();
    d.click(Act::Play);
    stays(&mut d, Act::Back, (-1.0, 0.0), "song select");
    let mut d = toured();
    d.click(Act::Tour);
    stays(&mut d, Act::Back, (-1.0, 0.0), "tour");
    // Up from < still reaches RECORDS above and to its side.
    let mut d = played();
    d.click(Act::Play);
    d.frame(MenuInput::default());
    d.fe.focus = d.fe.layout().find(Act::PrevSong);
    push(&mut d, (0.0, 1.0));
    assert_eq!(in_focus(&d), Some(Act::Records));
}
