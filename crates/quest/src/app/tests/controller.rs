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
        for (i, edge) in [sync + lead / 2, cut, cut + 1].into_iter().enumerate() {
            let now = sync + (i as i64 + 1) * 12 * MS;
            let shot = Shot {
                hand: 1,
                pose,
                mono_ns: edge,
            };
            let frame = Input {
                t: (now + lead) as f64 / 1e9,
                now_ns: now,
                display_ns: now + lead,
                hands: [HandPose::default(), pose],
                shots: &[shot],
                menu: false,
                ..input
            };
            rig.app.frame(&frame, &mut rig.host, &mut rig.scene);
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
