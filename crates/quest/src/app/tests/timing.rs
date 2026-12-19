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
        // Pulses leave this many frames before their beat is heard.
        let ahead = 533 + crate::haptics::ahead_ns() * i64::from(RATE) / 1_000_000_000;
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
            if f >= end - ahead {
                break;
            }
            if !paused && f >= land - 2400 {
                rig.app.pause(&mut rig.host);
                rig.press(Act::Resume);
                paused = true;
                continue;
            }
            // Lose one anchor, then a longer gap beyond the 25 ms grace.
            rig.no_clock = (first - ahead..first - ahead + 533).contains(&f) || (third - ahead..third + 1300).contains(&f);
            let shot = (second - ahead..second - ahead + 533)
                .contains(&f)
                .then(|| rig.shot_at(f, f, [0.0, 0.0, -1.0]));
            if f >= warning - 3000 {
                rig.app.run.as_mut().unwrap().play.score.health = 15.0;
            }
            rig.host.cues.clear();
            rig.step(shot.as_slice(), None, false);
            for cue in &rig.host.cues {
                if let Cue::Pulse {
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
                (delay..delay + 533).contains(&(f + ahead - beat)),
                "INPUT {offset}: {f} vs {beat}"
            );
        }
    }
}

#[test]
fn watch_reaches_the_last_replay_batch_after_a_dropped_final_poll() {
    use pulsefire_core::{
        judge::{InputKind, Judge},
        replay::FLAG_NO_FAIL,
    };

    let (mut rig, name, mut replay) = rig_with_saved_replay();
    replay.header.flags |= FLAG_NO_FAIL;
    let prep = rig.app.bank.get(rig.app.fe.selected_song()).unwrap();
    let chart = prep.chart(Difficulty::Normal);
    let last = Judge::new(chart, RATE, replay.arena()).last_frame();
    let tail = last + (TAIL_SECS * f64::from(RATE)) as i64;
    // A late final poll delivered a shot after the normal results cut.
    // Its release leaves a poll in which to inspect the watched score.
    replay.record_pause(tail + 1600);
    replay.inputs[0].kind = InputKind::Press;
    replay.record_pause(tail + 3600);
    replay.inputs[1].kind = InputKind::Release;
    // The final timestamp alone cannot tell us when WATCH is done.
    replay.record_pause(tail - 1000);
    let (expected, _) = replay.play_back(chart).unwrap();
    assert_eq!(expected.stray, 1);
    rig.host.replays.push((name, replay.to_bytes()));
    rig.press(Act::WatchBest);
    for _ in 0..2000 {
        if rig.app.run.is_some() {
            break;
        }
        rig.step(&[], None, false);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    for _ in 0..90 * 240 {
        let run = rig.app.run.as_ref().expect("WATCH ended before the shot");
        if run.last_frame >= tail + 1600 {
            assert_eq!(run.play.replay.inputs.capacity(), 0);
            assert_eq!(run.play.replay.poses.capacity(), 0);
            assert_eq!(run.play.score.stray, expected.stray);
            assert_eq!(run.play.score.health, expected.health);
            assert_eq!(run.play.score.score, expected.score);
            break;
        }
        rig.step(&[], None, false);
    }
    for _ in 0..5 {
        rig.step(&[], None, false);
    }
    assert_eq!(rig.app.screen(), Screen::SongSelect);
}

#[test]
fn legacy_practice_claim_saves_once_without_awarding_a_best() {
    let mut rig = Rig::new();
    rig.press(Act::Play);
    rig.press(Act::Section);
    rig.press(Act::Start);
    let r = rig.app.run.as_ref().unwrap();
    let l = r.section.as_ref().unwrap();
    let (id, diff, bar, bars) = (rig.app.fe.songs[r.song].id, r.diff, l.start_bar, l.bars);
    rig.app.fe.profile.record_practice(id, diff, bar, 0, 10_000, true);
    let before = rig.host.saves;
    for _ in 0..(l.loop_end - l.loop_start) * 2 / 533 + 60 {
        rig.step(&[], None, false);
        assert!(!rig.app.run.as_ref().unwrap().section.as_ref().unwrap().last_best);
    }
    let l = rig.app.run.as_ref().unwrap().section.as_ref().unwrap();
    assert_eq!(l.passes, 2);
    assert!(l.last.is_some() && !l.last_best);
    assert_eq!(rig.host.saves, before + 1);
    let saved = &rig.host.saved.as_ref().unwrap().1;
    assert_eq!(saved.practice_best(id, diff, bar, bars), Some((10_000, true)));
    assert_eq!(saved.practice_best(id, diff, bar, bars + 1), None);
}

#[test]
fn a_narrow_clear_releases_the_music_and_stops_the_heartbeat() {
    let mut rig = Rig::new();
    rig.press(Act::Play);
    rig.press(Act::Start);
    let r = rig.app.run.as_mut().unwrap();
    r.play = Play::new(&moving_hold_chart(), RATE, [0.0, 1.6, 0.0]);
    r.play.progress_end = Some(5 * i64::from(RATE));
    r.play.set_no_fail(false);
    r.play.score.health = 19.0;
    let mut warned = false;
    let mut tail = 0;
    for _ in 0..1200 {
        rig.host.cues.clear();
        rig.step(&[], None, false);
        let pulse = rig.host.cues.iter().any(|c| matches!(c, Cue::Pulse { ms: 30, .. }));
        let play = &rig.app.run.as_ref().unwrap().play;
        if play.finale.is_none() {
            warned |= pulse && rig.host.lowpass < 18_000.0;
        } else {
            assert!(play.score.health < danger::CRITICAL);
            assert_eq!(rig.host.lowpass, 20_000.0);
            assert!(!pulse);
            tail += 1;
            if tail == 120 {
                break;
            }
        }
    }
    assert!(warned);
    assert_eq!(tail, 120);
}
