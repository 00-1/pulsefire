use super::*;
use pulsefire_game::{practice, progress, Act};

#[test]
fn estimated_section_scores_the_pass_but_cannot_save_a_best_on_recovery() {
    let mut rig = Rig::new();
    rig.app.fe.set_xr_clock_available(false);
    rig.press(Act::Play);
    let song = rig.app.fe.selected_song();
    let prep = rig.app.bank.get(song).unwrap();
    let idx = rig
        .app
        .fe
        .sections(song)
        .iter()
        .position(|s| {
            practice::section_chart(prep.chart(Difficulty::Normal), s)
                .notes
                .len()
                >= 8
        })
        .unwrap();
    for _ in 0..=idx {
        rig.press(Act::Section);
    }
    rig.press(Act::Start);
    rig.app.fe.set_xr_clock_available(true);
    let l = rig.app.run.as_ref().unwrap().section.as_ref().unwrap();
    for _ in 0..(l.loop_end - l.loop_start) / 533 + 30 {
        let (shots, aim) = rig.bot();
        rig.step(&shots, aim, false);
    }
    let l = rig.app.run.as_ref().unwrap().section.as_ref().unwrap();
    assert!(l.passes >= 1 && l.last.is_some());
    assert!(!l.last_best);
    assert!(rig.app.fe.profile.practice.is_empty());
}

#[test]
fn estimated_song_allows_instant_replay_but_never_supplies_best_pace() {
    let mut rig = Rig::new();
    rig.app.fe.set_xr_clock_available(false);
    rig.press(Act::Play);
    rig.press(Act::Start);
    for _ in 0..90 * 240 {
        if rig.app.run.is_none() {
            break;
        }
        let (shots, aim) = rig.bot();
        rig.step(&shots, aim, false);
    }
    assert_eq!(rig.app.screen(), Screen::Results);
    let result = rig.app.fe.result().unwrap().0.clone();
    assert!(result.score > 0);
    assert!(rig.app.fe.profile.records.is_empty());
    assert!(rig.host.replays.is_empty());

    // A saved best with exactly this score but no readable replay.
    rig.app.fe.set_xr_clock_available(true);
    let fe = &mut rig.app.fe;
    assert!(progress::record_result(&mut fe.profile, &fe.songs, &result).new_best);
    let prep = rig.app.last_run.as_ref().unwrap().prep.clone();
    rig.app
        .load_pace(result.song, result.difficulty, false, &prep, &mut rig.host);
    let rx = rig.app.pace_load.take().unwrap();
    assert!(rx
        .recv_timeout(std::time::Duration::from_secs(60))
        .unwrap()
        .is_none());
    rig.held = [false; 2];
    rig.press(Act::WatchReplay);
    assert_eq!(rig.app.screen(), Screen::Replay);
}
