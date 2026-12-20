//! A head pose the runtime calls tracked but whose position or turn is not a
//! number counts as untracked: it must not move the resting place walls
//! and beams are measured from, place a run that starts on it, pass the
//! rest of the song's obstacles, or spoil the saved replay.
use super::*;
use crate::songbank::Prepared;
use pulsefire_audio::song::CATALOGUE;
use pulsefire_core::{chart::Difficulty, obstacle::VIEW_M, replay::Replay};

#[test]
fn a_head_at_no_place_changes_nothing_after_it() {
    glitch_between_walls(|d, on| d.glitched_head = on);
}

#[test]
fn a_head_turned_no_way_changes_nothing_after_it() {
    glitch_between_walls(|d, on| d.glitched_turn = on);
}

fn glitch_between_walls(set: fn(&mut Driver, bool)) {
    let mut d = Driver::new(Profile { tutorial_done: true, calibrated: true, ..Profile::default() });
    d.app.fe.profile.settings.set(pulsefire_game::Key::Obstacles, 2);
    d.idle(5);
    d.press(Act::Play);
    d.press(Act::Diff(Difficulty::Hard));
    d.press(Act::Start);
    let song = d.app.fe.selected_song();
    let limit = 90 * (d.app.fe.songs[song].secs as usize + 15);
    // Two walls or beams in a row with a second between them where
    // neither is in view, so the resting place would follow the glitch.
    let list = d.app.running().unwrap().0.judge.obstacles().list().to_vec();
    let sec = i64::from(RATE);
    let i = (0..list.len() - 1)
        .find(|&i| {
            let (a, b) = (list[i], list[i + 1]);
            !a.is_slug() && !b.is_slug() && b.frame - (VIEW_M / b.speed * RATE as f32) as i64 - a.frame > 2 * sec
        })
        .expect("a quiet gap between two walls");
    let (passed, wall) = (list[i], list[i + 1]);

    d.bot_until(limit, |d| d.app.running().is_none_or(|(_, _, f)| f >= passed.frame + sec / 2));
    assert_eq!(d.app.running().unwrap().0.score.obstacles_hit, 0);
    set(&mut d, true);
    for _ in 0..45 {
        d.bot_step();
        assert!(wall.distance(d.app.running().unwrap().2, RATE) > VIEW_M, "the glitch ends before the next wall is in view");
    }
    set(&mut d, false);
    d.dodges = false;
    let after = wall.frame + 20 * STEP;
    d.bot_until(limit, |d| d.app.running().is_none_or(|(_, _, f)| f >= after));
    let s = &d.app.running().unwrap().0.score;
    assert_eq!((s.obstacles_passed, s.obstacles_hit), (i as u32 + 1, 1), "standing still hits the wall after a glitch");

    d.dodges = true;
    d.bot_until(limit, |d| d.screen() == Screen::Results);
    let (r, _) = d.app.fe.result().unwrap();
    let replay = Replay::from_bytes(&d.host.replays[0].1).expect("the run's replay loads");
    let prep = Prepared::build(CATALOGUE[song], RATE);
    let (s, _) = replay.play_back(&prep.replay_chart(r.difficulty, &replay.header)).unwrap();
    // Passed of all, and the one stood in: the bot dodged the rest.
    assert_eq!((s.obstacles_passed, s.obstacles_hit), (r.obstacles.0, 1));
    assert_eq!(r.obstacles.0 + 1, r.obstacles.1, "{:?}", r.obstacles);
}

/// A run started while the head is not a number is placed where the head
/// last was: a NaN arena centre would pass every wall and beam, draw them
/// nowhere and leave a replay that does not load.
#[test]
fn a_run_started_on_a_glitched_head_is_placed_where_the_head_last_was() {
    let mut d = Driver::new(Profile { tutorial_done: true, calibrated: true, ..Profile::default() });
    d.app.fe.profile.settings.set(pulsefire_game::Key::Obstacles, 2);
    d.idle(5);
    d.press(Act::Play);
    d.press(Act::Diff(Difficulty::Hard));
    d.glitched_head = true;
    d.press(Act::Start);
    d.idle(30);
    d.glitched_head = false;
    let song = d.app.fe.selected_song();
    let limit = 90 * (d.app.fe.songs[song].secs as usize + 15);
    d.bot_until(limit, |d| d.app.running().is_some());
    let centre = d.app.running().expect("the run started").0.judge.arena.head;
    assert_eq!([centre.x, centre.y, centre.z], d.head, "the arena sits on the last real head");
    assert!(!d.app.running().unwrap().0.judge.obstacles().list().is_empty());

    d.bot_until(limit, |d| d.screen() == Screen::Results);
    let (r, _) = d.app.fe.result().unwrap();
    assert_eq!(r.obstacles.0, r.obstacles.1, "the bot passes every obstacle: {:?}", r.obstacles);
    let replay = Replay::from_bytes(&d.host.replays[0].1).expect("the run's replay loads");
    let prep = Prepared::build(CATALOGUE[song], RATE);
    let (s, _) = replay.play_back(&prep.replay_chart(r.difficulty, &replay.header)).unwrap();
    assert_eq!((s.obstacles_passed, s.obstacles_hit), (r.obstacles.0, 0));
}
