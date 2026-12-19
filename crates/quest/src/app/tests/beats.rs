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
        // Fifteen taps after warm-up are needed for ACCEPT. The last one
        // is 295 ms late, observed 10 ms later, just as the review opens.
        for &click in &clicks[4..4 + prior] {
            assert!(rig.app.fe.calibration_tap(click + 20 * 48));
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
            confirm,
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
            assert_eq!(rig.app.fe.profile.settings.get(Key::InputOffset), 20);
            assert_eq!(rig.app.screen(), Screen::Playing);
        }
    }
}
