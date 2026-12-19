use super::*;

#[test]
fn results_replay_button_watches_and_returns() {
    let mut d = Driver::new();
    d.fe.song_finished(run(1, Difficulty::Normal, Grade::A, 50_000, false), &mut d.cmds);
    d.frame(MenuInput::default());
    assert!(d.fe.layout().find(Act::WatchReplay).is_none(), "no REPLAY until the host has one");
    d.fe.set_replay_available(true);
    d.click(Act::WatchReplay);
    assert_eq!(d.fe.screen(), Screen::Replay);
    assert!(d.take().contains(&Command::WatchReplay));
    let mut out = Vec::new();
    d.fe.build(&mut out);
    assert!(out.is_empty() && d.fe.pointers().iter().all(|p| p.is_none()), "nothing drawn over the replay");
    // Any trigger cuts it short.
    d.frame(MenuInput { trigger_down: [true, false], trigger_held: [true, false], ..Default::default() });
    assert_eq!(d.fe.screen(), Screen::Results);
    assert!(d.take().contains(&Command::StopReplay));
    // Or it runs to its end.
    d.click(Act::WatchReplay);
    d.fe.replay_finished(&mut d.cmds);
    assert_eq!(d.fe.screen(), Screen::Results);
    let c = d.take();
    assert!(!c.contains(&Command::StopReplay));
    assert_eq!(c.last(), Some(&Command::Preview(Some(d.fe.result().unwrap().0.song))), "the outro loop returns");
    // Song select offers the saved best of the selected chart.
    d.click(Act::ToSongSelect);
    let song = d.fe.selected_song();
    let (id, diff) = (d.fe.songs[song].id, Difficulty::Normal);
    d.click(Act::Diff(diff));
    assert!(d.fe.layout().find(Act::WatchBest).is_none());
    d.fe.set_saved_replay(&crate::profile::replay_file(id, diff));
    d.take();
    d.click(Act::WatchBest);
    assert_eq!(d.fe.screen(), Screen::Replay);
    assert!(d.take().contains(&Command::WatchBest { song, difficulty: diff }));
    d.fe.replay_finished(&mut d.cmds);
    assert_eq!(d.fe.screen(), Screen::SongSelect, "back where it started");
    d.click(Act::Diff(Difficulty::Easy));
    assert!(d.fe.layout().find(Act::WatchBest).is_none(), "only the selected chart's replay");
    // AUTO watches a flawless bot on the selected chart, then comes back.
    d.take();
    d.click(Act::Autoplay);
    assert_eq!(d.fe.screen(), Screen::Replay);
    assert!(d.take().contains(&Command::Autoplay { song, difficulty: Difficulty::Easy }));
    d.fe.replay_finished(&mut d.cmds);
    assert_eq!(d.fe.screen(), Screen::SongSelect);
    // Not on the tutorial (it plays its own staged chart).
    if let Some(t) = d.fe.songs.iter().position(|s| s.tutorial) {
        d.fe.song = t;
        d.fe.dirty = true;
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::Autoplay).is_none(), "no AUTO on the tutorial");
    }
    // A new result hides the button until the host offers its replay.
    d.fe.song_finished(run(1, Difficulty::Normal, Grade::A, 40_000, false), &mut d.cmds);
    d.frame(MenuInput::default());
    assert!(d.fe.layout().find(Act::WatchReplay).is_none());
}

#[test]
fn interrupted_autoplay_stops_once_before_the_song_preview_returns() {
    let mut d = Driver::new();
    d.click(Act::Play);
    d.click(Act::Autoplay);
    d.take();

    d.fe.stop_replay(&mut d.cmds);
    assert_eq!(d.fe.screen(), Screen::SongSelect);
    assert_eq!(d.take(), vec![Command::StopReplay, Command::Preview(d.fe.preview())]);

    // A late completion or second interruption must leave the preview alone.
    d.fe.replay_finished(&mut d.cmds);
    d.fe.stop_replay(&mut d.cmds);
    assert!(d.take().is_empty());
}
