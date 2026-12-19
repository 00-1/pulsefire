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

#[test]
fn drop_and_heartbeat_follow_presented_music_across_calibration() {
    for offset in [0, 250, -150] {
        let mut rig = Rig::new();
        rig.app.fe.profile.settings.set(Key::InputOffset, offset);
        rig.press(Act::Play);
        rig.press(Act::Start);
        let r = rig.app.run.as_mut().unwrap();
        // Leave the transport and show intact but keep scoring quiet through the drop.
        let mut chart = moving_hold_chart();
        chart.notes[0].tick = 480 * 400;
        r.play = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        r.play.set_no_fail(false);
        let drop = r.prep.beat_index(r.prep.preview_frame, RATE);
        let [first, second, third, land, warning, end] =
            [-4, -3, -2, 0, 1, 2].map(|i| r.prep.beat_frame(drop + i, RATE));
        r.gen = rig.host.post(Request {
            events: Some(r.prep.events.clone()),
            start: first - 4800,
            playing: true,
            loop_end: None,
            loop_fade: 0,
            delay_secs: None,
            music_trim: None,
        });
        let mut paused = false;
        let mut felt = Vec::new();
        for _ in 0..1200 {
            let gen = rig.app.run.as_ref().unwrap().gen;
            let Some(f) = rig.song_now(gen) else {
                rig.step(&[], None, false);
                continue;
            };
            if f >= end {
                break;
            }
            if !paused && f >= land - 2400 {
                rig.app.pause(&mut rig.host);
                rig.press(Act::Resume);
                paused = true;
                continue;
            }
            // Lose one anchor, then a longer gap beyond the 25 ms grace.
            rig.no_clock = (first..first + 533).contains(&f) || (third..third + 1300).contains(&f);
            let shot = (second..second + 533)
                .contains(&f)
                .then(|| rig.shot_at(f, f, [0.0, 0.0, -1.0]));
            if f >= warning - 3000 {
                rig.app.run.as_mut().unwrap().play.score.health = 15.0;
            }
            rig.host.cues.clear();
            rig.step(shot.as_slice(), None, false);
            for cue in &rig.host.cues {
                if let Cue::Haptic {
                    hand,
                    ms: ms @ (12 | 42 | 30),
                    ..
                } = *cue
                {
                    felt.push((f, hand, ms));
                }
            }
        }
        assert!(paused);
        let expected = [
            (first, 0, 12),
            (first, 1, 12),
            (second, 0, 12),
            (land, 0, 42),
            (land, 1, 42),
            (warning, 0, 30),
            (warning, 1, 30),
        ];
        assert_eq!(felt.len(), expected.len(), "INPUT {offset}: {felt:?}");
        for ((f, h, ms), (beat, hand, duration)) in felt.into_iter().zip(expected) {
            let delay = if beat == first { 533 } else { 0 };
            assert_eq!((h, ms), (hand, duration));
            assert!(
                (delay..delay + 533).contains(&(f - beat)),
                "INPUT {offset}: {f} vs {beat}"
            );
        }
    }
}
