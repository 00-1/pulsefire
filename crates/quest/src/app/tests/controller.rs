//! Trigger ownership as live play gives way to a panel.
use super::*;
use pulsefire_game::Act;

const MS: i64 = 1_000_000;

fn point(rig: &Rig, act: Act) -> HandPose {
    let fe = &rig.app.fe;
    let b = fe.layout().buttons[fe.layout().find(act).unwrap()].rect;
    let p = fe.pose().to_world(Vec3 {
        x: b.x,
        y: b.y,
        z: 0.0,
    });
    let [x, y, z] = rig.hand_pos;
    HandPose {
        pos: rig.hand_pos,
        rot: math::quat_look([p.x - x, p.y - y, p.z - z]),
        valid: true,
    }
}

#[test]
fn pulls_before_the_first_pause_picture_cannot_quit() {
    for (menu, lead) in [(true, 11 * MS), (false, 11 * MS), (false, -2 * MS)] {
        let mut rig = Rig::new();
        rig.start_tutorial();
        if !menu {
            rig.app.pause(&mut rig.host);
        }
        let sync = rig.t_ns + 12 * MS;
        let display = sync + lead;
        let input = Input {
            t: display as f64 / 1e9,
            now_ns: sync,
            display_ns: display,
            head: [0.0, 1.6, 0.0],
            head_rot: math::QUAT_ID,
            aim_tracked: [true; 2],
            menu,
            ..Default::default()
        };
        rig.app.frame(&input, &mut rig.host, &mut rig.scene);
        let pose = point(&rig, Act::QuitSong);
        let cut = sync.max(display);
        // QUIT goes through once held: each pull keeps the trigger down
        // long enough, so only a press that counts can quit.
        let mut now = sync;
        for edge in [sync + lead / 2, cut, cut + 1] {
            let shot = Shot {
                hand: 1,
                pose,
                mono_ns: edge,
            };
            for k in 0..=crate::harness::hold_frames() {
                now += 12 * MS;
                let frame = Input {
                    t: (now + lead) as f64 / 1e9,
                    now_ns: now,
                    display_ns: now + lead,
                    hands: [HandPose::default(), pose],
                    shots: if k == 0 { std::slice::from_ref(&shot) } else { &[] },
                    held: [false, true],
                    menu: false,
                    ..input
                };
                rig.app.frame(&frame, &mut rig.host, &mut rig.scene);
            }
            assert_eq!(rig.app.run.is_some(), edge <= cut, "edge {edge}, cut {cut}");
        }
        assert_eq!(rig.app.screen(), Screen::SongSelect);
    }
}

#[test]
fn a_frozen_hand_cannot_keep_the_pause_laser_or_quit() {
    let mut rig = Rig::new();
    rig.start_tutorial();
    let fire = Shot {
        hand: 1,
        pose: HandPose {
            valid: true,
            rot: math::QUAT_ID,
            ..Default::default()
        },
        mono_ns: rig.t_ns + 1,
    };
    rig.step(&[fire], None, false);
    rig.tracked[1] = false;
    rig.inferred[1] = true;
    for _ in 0..110 {
        rig.step(&[], None, false);
    }
    assert_eq!(rig.app.fe.hand_lost(), Some(Hand::Right));
    let pose = point(&rig, Act::QuitSong);
    let shot = Shot {
        hand: 1,
        pose,
        mono_ns: rig.t_ns,
    };
    rig.step(&[shot], Some(pose.forward()), false);
    assert_eq!(rig.app.screen(), Screen::Paused);
    assert_eq!(rig.app.fe.pointers().map(|p| p.is_some()), [true, false]);
    rig.press(Act::Resume);
    assert!(rig.app.playing());
}

fn solo_easy(dominant: Hand) -> Rig {
    let mut rig = Rig::new();
    rig.app
        .fe
        .profile
        .settings
        .set(Key::DominantHand, dominant as i32);
    rig.press(Act::Play);
    rig.press(Act::Diff(Difficulty::Easy));
    for _ in 0..Modifier::ALL.len() {
        if rig.app.fe.chosen_modifier() == Modifier::OneHand {
            return rig;
        }
        rig.press(Act::Mods);
    }
    panic!("1 HAND unavailable");
}

fn check_solo(rig: &Rig, expected: Hand) {
    use pulsefire_core::chart::NoteKind;
    let r = rig.app.run.as_ref().unwrap();
    let j = &r.play.judge;
    assert_eq!(r.play.modifier(), Modifier::OneHand);
    assert_eq!(j.arena.lean, Some(expected));
    let kind = if expected == Hand::Left {
        NoteKind::Left
    } else {
        NoteKind::Right
    };
    assert!(j.targets().iter().any(|t| t.kind == kind));
    assert!(j
        .targets()
        .iter()
        .all(|t| t.kind == kind || t.kind == NoteKind::Mine));
}

#[test]
fn restarting_as_soon_as_loss_is_reported_uses_the_remaining_hand() {
    for (lost, live) in [(Hand::Left, Hand::Right), (Hand::Right, Hand::Left)] {
        let mut rig = solo_easy(lost);
        rig.press(Act::Start);
        check_solo(&rig, lost);
        let start = rig.t_ns;
        rig.tracked[lost as usize] = false;
        rig.inferred[lost as usize] = true;
        for _ in 0..110 {
            rig.step(&[], None, false);
            if rig.app.screen() == Screen::Paused {
                break;
            }
        }
        assert_eq!(rig.app.fe.hand_lost(), Some(lost));
        rig.press(Act::Restart);
        assert!(rig.t_ns - start < 1500 * MS);
        check_solo(&rig, live);
        assert_eq!(rig.app.fe.profile.settings.dominant_hand(), lost);
        rig.tracked[lost as usize] = true;
        rig.step(&[], None, false);
        check_solo(&rig, live);
        rig.app.pause(&mut rig.host);
        rig.press(Act::Restart);
        check_solo(&rig, lost);
    }
}

#[test]
fn autoplay_teaches_the_hand_and_lane_bias_of_start() {
    for (lost, live) in [(Hand::Left, Hand::Right), (Hand::Right, Hand::Left)] {
        let mut rig = solo_easy(lost);
        rig.tracked[lost as usize] = false;
        for _ in 0..200 {
            rig.step(&[], None, false);
        }
        assert_eq!(rig.app.run_hand(Modifier::None), lost);
        rig.press(Act::Autoplay);
        for _ in 0..2000 {
            if rig.app.run.is_some() {
                break;
            }
            rig.step(&[], None, false);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(rig.app.screen(), Screen::Replay);
        check_solo(&rig, live);
        rig.app.pause(&mut rig.host);
        rig.press(Act::Start);
        check_solo(&rig, live);
        assert_eq!(rig.app.fe.profile.settings.dominant_hand(), lost);
    }
}

/// Both controllers are on and tracked; `down` lies still while the other one
/// moves as a hand does, for `secs`.
fn lay_down(rig: &mut Rig, down: usize, secs: f64) {
    let start = rig.t_ns;
    while ((rig.t_ns - start) as f64) < secs * 1e9 {
        let t = rig.t_ns as f64 / 1e9;
        let mut hands = [HandPose { pos: [0.3, 0.7, -0.4], rot: math::QUAT_ID, valid: true }; 2];
        hands[1 - down].pos[0] += 0.02 * (t * 3.0).sin() as f32;
        // Tracking noise on the desk.
        hands[down].pos[1] += 0.001 * (t * 40.0).sin() as f32;
        rig.t_ns += 11 * MS;
        rig.app.resting.track(rig.t_ns as f64 / 1e9, &hands, [true; 2]);
    }
    rig.app.t = rig.t_ns as f64 / 1e9;
    rig.app.aim_seen = Some([rig.app.t; 2]);
}

#[test]
fn one_hand_is_for_the_controller_held_not_the_one_on_the_desk() {
    for (down, held) in [(Hand::Left, Hand::Right), (Hand::Right, Hand::Left)] {
        let mut rig = solo_easy(down);
        lay_down(&mut rig, down as usize, 3.0);
        assert_eq!(rig.app.run_hand(Modifier::OneHand), down, "a short rest is not putting it down");
        lay_down(&mut rig, down as usize, 3.0);
        assert_eq!(rig.app.run_hand(Modifier::OneHand), held);
        assert_eq!(rig.app.run_hand(Modifier::None), down, "two hands keep the setting");
        // START may recentre first: every pose jumps at once.
        rig.app.recentred();
        let moved = HandPose { pos: [2.0, 0.7, 1.0], rot: math::quat_look([1.0, 0.0, 0.0]), valid: true };
        rig.app.resting.track(rig.app.t, &[moved; 2], [true; 2]);
        assert_eq!(rig.app.run_hand(Modifier::OneHand), held, "still down after a recentre");
        // Picked up again.
        lay_down(&mut rig, held as usize, 1.0);
        assert_eq!(rig.app.run_hand(Modifier::OneHand), down);
        // Both put down: the setting decides.
        rig.app.t += 60.0;
        rig.app.aim_seen = Some([rig.app.t; 2]);
        assert_eq!(rig.app.run_hand(Modifier::OneHand), down);
    }
}
