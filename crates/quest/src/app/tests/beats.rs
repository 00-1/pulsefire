//! Calibration boundaries in the live app, with a controlled audio clock.
use super::*;
use pulsefire_game::Act;

#[test]
fn the_last_tap_counts_without_pressing_the_new_buttons() {
    for (prior, x, y, confirm, next) in [
        (14, -0.17, -0.24, false, Act::CalAccept),
        (14, 0.0, 0.0, true, Act::CalAccept),
        (0, 0.17, -0.10, false, Act::CalSkip),
        (0, -0.17, -0.10, false, Act::CalRetry),
    ] {
        let mut rig = Rig::cold();
        rig.app.fe.set_guided(true);
        rig.press(Act::Posture(false));
        rig.press(Act::CalStart);
        rig.step(&[], None, false);
        assert_eq!(rig.app.input_capture(), Some(Screen::Calibrate));
        let (clicks, gen) = rig.app.tap_step().unwrap();
        // Late enough that the guide leaves ACCEPT to the player.
        // Fifteen taps after warm-up are needed for ACCEPT. The last one
        // is 295 ms late, observed 10 ms later, just as the review opens.
        for &click in &clicks[4..4 + prior] {
            assert!(rig.app.fe.calibration_tap(click + 70 * 48));
        }
        let frame = clicks.last().unwrap() + 305 * 48;
        let ns = rig.t_ns + frame * NS_PER_FRAME;
        let p = rig.app.fe.pose().to_world(Vec3 { x, y, z: 0.0 });
        let [a, b, c] = rig.hand_pos;
        let pose = HandPose { pos: rig.hand_pos, rot: math::quat_look([p.x - a, p.y - b, p.z - c]), valid: true };
        let shot = Shot { hand: 1, pose, mono_ns: ns - 10_000_000 };
        let input = Input {
            now_ns: ns,
            display_ns: ns,
            t: ns as f64 / 1e9,
            clock: Some((Anchor { frame, ns, rate: RATE, origin: 0, epoch: 1 }, gen)),
            head: [0.0, 1.6, 0.0],
            head_rot: math::QUAT_ID,
            hands: [HandPose::default(), pose],
            shots: &[shot],
            confirm: confirm.then_some(ns),
            ..Default::default()
        };
        rig.app.frame(&input, &mut rig.host, &mut rig.scene);
        rig.t_ns = ns;

        assert_eq!(rig.app.screen(), Screen::Calibrate);
        assert_eq!(rig.app.input_capture(), None);
        assert!(!rig.app.fe.profile.calibrated);
        assert!(rig.app.fe.layout().find(next).is_some());
        if !confirm {
            assert!(rig.app.fe.pointers()[1].is_some_and(|(_, _, over)| over));
        }
        rig.press(next);
        assert_eq!(rig.app.fe.calibration_running(), next == Act::CalRetry);
        assert_eq!(rig.app.fe.profile.calibrated, next == Act::CalAccept);
        if next == Act::CalAccept {
            assert_eq!(rig.app.fe.profile.settings.get(Key::InputOffset), 70);
            assert_eq!(rig.app.screen(), Screen::Playing);
        }
    }
}

#[test]
fn pause_keeps_music_picture_and_judgement_on_their_own_clocks() {
    use crate::harness::STEP;
    use pulsefire_core::judge::InputKind;

    for (input, visual, delta_ms) in [(250, -190, 100), (-150, 80, -100), (0, 0, 100)] {
        let mut rig = Rig::new();
        rig.app.fe.profile.settings.set(Key::InputOffset, input);
        rig.app.fe.profile.settings.set(Key::VisualOffset, visual);
        rig.press(Act::Play);
        rig.press(Act::NoFail);
        rig.press(Act::Start);

        // Land one poll 100 ms either side of the drop. INPUT crosses
        // the downbeat in both directions. Use the real deck and tempo.
        let r = rig.app.run.as_mut().unwrap();
        let drop = r.prep.beat_index(r.prep.preview_frame, RATE);
        let music = r.prep.beat_frame(drop, RATE) + delta_ms * 48;
        let judged = music - i64::from(input) * 48;
        let drawn = music + i64::from(visual) * 48;
        let end = r.prep.beat_frame(if delta_ms < 0 { drop - 1 } else { drop }, RATE);
        r.gen = rig.host.post(Request {
            events: Some(r.prep.events.clone()),
            start: music - STEP,
            playing: true,
            ..Default::default()
        });
        rig.step(&[], None, false);
        assert_eq!(rig.host.ambience.1, if delta_ms < 0 { 0.5 } else { 0.0 });
        let r = rig.app.run.as_ref().unwrap();
        assert_eq!((r.presented, r.last_frame, r.drawn), (music, judged, drawn));

        // The picture can coast while judgement and the musical cursor
        // wait. Pausing in the gap must not snap the arena backwards.
        rig.no_clock = true;
        rig.step(&[], None, false);
        let shown = rig.app.run.as_ref().unwrap().drawn;
        assert!((shown - drawn - STEP).abs() <= 1);
        rig.app.pause(&mut rig.host);
        rig.no_clock = false;
        for _ in 0..12 {
            rig.step(&[], None, false);
        }
        assert_eq!(rig.host.deck.mixer.frame(), music, "parked after the fade");
        let r = rig.app.run.as_ref().unwrap();
        assert_eq!(r.drawn, shown);
        let sync = r.play.replay.inputs.last().unwrap();
        assert_eq!((sync.kind, sync.frame), (InputKind::Sync, judged));

        // An output swap during pause must not reinterpret the old poll.
        rig.app.fe.profile.settings.set(Key::InputOffset, 0);
        rig.app.fe.profile.settings.set(Key::VisualOffset, 0);
        for _ in 0..2 {
            rig.press(Act::Resume);
            rig.step(&[], None, false);
            let r = rig.app.run.as_ref().unwrap();
            assert_eq!(r.resume_from, judged, "hold re-entry");
            assert_eq!(r.count_in.end(), end, "INPUT {input}");
            assert_eq!(r.presented, r.count_in.start() + STEP);
            rig.app.pause(&mut rig.host);
        }
    }
}
