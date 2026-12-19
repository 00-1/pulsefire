//! Hold aim is sampled on the displayed bead, including through a rewind.
use super::*;
use pulsefire_core::judge::InputKind;
use pulsefire_game::Act;

const MS: i64 = 48;
const AWAY: [f32; 3] = [1.0, 0.0, 0.0];

fn pause_on_beam(rig: &mut Rig, chart: &pulsefire_core::chart::Chart, slipping: bool) -> i64 {
    rig.press(Act::Play);
    rig.press(Act::Start);
    let r = rig.app.run.as_mut().unwrap();
    r.play = Play::new(chart, RATE, [0.0, 1.6, 0.0]);
    let pause = r.play.judge.holds()[0].start + 450 * MS;
    for _ in 0..900 {
        let (shots, aim) = rig.bot();
        let next = rig.app.run.as_ref().unwrap().last_frame + crate::harness::STEP;
        let off = slipping && next >= pause - 100 * MS;
        rig.step(&shots, if off { Some(AWAY) } else { aim }, false);
        let r = rig.app.run.as_ref().unwrap();
        if r.last_frame >= pause {
            assert!(r.play.judge.active_hold(Hand::Right).is_some());
            let cut = r.last_frame;
            rig.app.pause(&mut rig.host);
            rig.held = [false; 2];
            return cut;
        }
    }
    panic!("hold never reached");
}

fn track(rig: &Rig, shown: i64) -> [f32; 3] {
    let j = &rig.app.run.as_ref().unwrap().play.judge;
    let c = j.hold_cursor(&j.holds()[0], shown);
    let [x, y, z] = rig.hand_pos;
    [c.x - x, c.y - y, c.z - z]
}

#[test]
fn leading_bead_counts_both_recovery_and_departure_across_an_audio_gap() {
    let chart = moving_hold_chart();
    for (input, visual) in [(200, 0), (250, 150)] {
        for recover in [true, false] {
            let mut rig = Rig::new();
            let cut = pause_on_beam(&mut rig, &chart, recover);
            // A different output restores its own calibration on pause.
            rig.app.fe.profile.settings.set(Key::InputOffset, input);
            rig.app.fe.profile.settings.set(Key::VisualOffset, visual);
            rig.press(Act::Resume);
            let r = rig.app.run.as_ref().unwrap();
            let (gen, end) = (r.gen, r.play.judge.holds()[0].end);
            let mut buffered = 0;
            for _ in 0..450 {
                let Some(music) = rig.song_now(gen) else {
                    rig.step(&[], None, false);
                    continue;
                };
                let shown = music + i64::from(visual) * MS;
                let elapsed = shown - cut;
                rig.held[1] = elapsed >= -500 * MS;
                let off = elapsed < 0 || (!recover && elapsed < 180 * MS);
                let aim = if off { AWAY } else { track(&rig, shown) };
                rig.no_clock = (-10 * MS..30 * MS).contains(&elapsed);
                buffered += usize::from(rig.no_clock);
                rig.step(&[], Some(aim), false);
                if music - i64::from(input) * MS > end + 60 * MS {
                    break;
                }
            }
            assert!(buffered >= 3);
            let p = &rig.app.run.as_ref().unwrap().play;
            assert!(p.finished());
            assert_eq!(p.score.holds_broken, u32::from(!recover));
            let rec = &p.replay;
            let mut file = Replay::from_bytes(&Replay::encode(&rec.header, &rec.inputs, &rec.poses)).unwrap();
            let first = file.inputs.iter().find(|i| i.kind == InputKind::Aim && i.frame > cut).unwrap();
            assert!(first.frame - cut <= crate::harness::STEP);
            file.verify_best(&chart, p.score.score).unwrap();
            let mut watch = Play::for_watch(&chart, file.header, true);
            let mut next = 0;
            // A spectator can receive the entire rewind in a single frame.
            watch.watch(&file.inputs, &mut next, end + 100 * MS, 6.0, &mut Vec::new());
            assert_eq!(next, file.inputs.len());
            assert_eq!(
                (watch.score.holds_broken, watch.score.ticks_held, watch.score.score),
                (p.score.holds_broken, p.score.ticks_held, p.score.score)
            );
        }
    }
}

#[test]
fn a_second_pause_or_a_released_trigger_discards_the_abandoned_trail() {
    let chart = moving_hold_chart();
    for pause_again in [false, true] {
        let mut rig = Rig::new();
        let cut = pause_on_beam(&mut rig, &chart, false);
        rig.app.fe.profile.settings.set(Key::InputOffset, 250);
        rig.press(Act::Resume);
        let mut abandoned = false;
        for _ in 0..800 {
            let r = rig.app.run.as_ref().unwrap();
            let Some(shown) = rig.song_now(r.gen) else {
                rig.step(&[], None, false);
                continue;
            };
            if !abandoned && shown > cut + 190 * MS {
                assert!(r.last_frame < cut && r.drawn > cut);
                rig.held[1] = false;
                if pause_again {
                    rig.app.suspend(&mut rig.host);
                    rig.app.foreground(&mut rig.host);
                    rig.press(Act::Resume);
                } else {
                    rig.step(&[], None, false);
                }
                abandoned = true;
                continue;
            }
            rig.held[1] = true;
            let aim = if abandoned { track(&rig, shown) } else { AWAY };
            rig.step(&[], Some(aim), false);
            if rig.app.run.as_ref().unwrap().play.finished() {
                break;
            }
        }
        let p = &rig.app.run.as_ref().unwrap().play;
        assert!(abandoned && p.finished());
        assert_eq!(p.score.holds_broken, 0);
        assert_eq!(p.score.ticks_held as usize, p.judge.holds()[0].ticks.len());
        assert_eq!(p.replay.play_back(&chart).unwrap().0.score, p.score.score);
    }
}
