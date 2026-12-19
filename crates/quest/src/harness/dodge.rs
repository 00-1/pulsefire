//! The player's ghost and judged rays should move together through a dodge.
use super::*;
use crate::game::{ghost_hands, ghost_head};
use pulsefire_core::{chart::Difficulty, judge::InputKind, replay::Replay};

pub(super) fn check_rays(d: &Driver, replay: &Replay) -> usize {
    // Compare each ray to WATCH at the same physical instant. Aims
    // already use display time. Presses use corrected trigger time.
    let ms = replay.header.input_offset_ms + replay.header.visual_offset_ms;
    let offset = i64::from(ms) * i64::from(RATE) / 1000;
    let mut presses = 0;
    for input in &replay.inputs {
        let frame = match input.kind {
            InputKind::Press => input.frame + offset,
            InputKind::Aim => input.frame,
            _ => continue,
        };
        let Some(head) = ghost_head(&replay.poses, frame, RATE) else {
            continue;
        };
        let dx = head.pos[0] - d.head[0];
        let dy = head.pos[1] - d.head[1];
        if input.kind == InputKind::Press && dx.abs() + dy.abs() > 0.01 {
            presses += 1;
        }
        let hands = ghost_hands(&replay.poses, frame, RATE).unwrap();
        for (h, pose) in hands.iter().enumerate() {
            assert_eq!(pose.valid, d.tracked[h]);
            if pose.valid {
                assert!((pose.pos[0] - d.hands[h][0] - dx).abs() < 0.001);
                assert!((pose.pos[1] - d.hands[h][1] - dy).abs() < 0.001);
            }
        }
        // Allow interpolation between recorded poses (~22 ms apart).
        let hand = hands[input.hand as usize];
        let origin = input.ray.origin;
        assert!(
            hand.valid
                && (origin.x - hand.pos[0]).abs() < 0.001
                && (origin.y - hand.pos[1]).abs() < 0.001,
            "frame {frame}: {input:?} vs {:?}",
            hand.pos
        );
    }
    presses
}

#[test]
fn moving_hold_samples_survive_a_clock_gap() {
    let mut d = Driver::new(Profile {
        tutorial_done: true,
        calibrated: true,
        ..Profile::default()
    });
    // Enough walls for one to meet a hold.
    d.app.fe.profile.settings.set(pulsefire_game::Key::Obstacles, 2);
    d.idle(5);
    d.press(Act::Play);
    // Find a hold during a dodge without pinning a note or bar to
    // today's charter. Only play the overlapping chart.
    'search: for diff in [Difficulty::Hard, Difficulty::Normal] {
        d.press(Act::Diff(diff));
        for _ in 0..d.app.fe.songs.len() {
            let song = &d.app.fe.songs[d.app.fe.selected_song()];
            if !song.tutorial && pulsefire_game::progress::song_unlocked(&d.app.fe.profile, song) {
                d.press(Act::Start);
                let j = &d.app.running().unwrap().0.judge;
                let overlap = j.obstacles().list().iter().find_map(|o| {
                    j.holds().iter().find_map(|h| {
                        // Start on the way back, past both the head hit and obstacle contact.
                        let start = o.frame.max(h.start) + 6 * STEP;
                        (start + 12 * STEP < h.end.min(o.frame + 35 * STEP)).then_some(start)
                    })
                });
                if let Some(start) = overlap {
                    d.bot_until((start / STEP) as usize + 90 * 15, |d| {
                        d.app.running().unwrap().2 >= start
                    });
                    break 'search;
                }
                d.app.pause(&mut d.host);
                d.idle(2);
                d.press(Act::QuitSong);
            }
            d.press(Act::NextSong);
        }
    }
    let (p, _, at) = d.app.running().expect("no hold during a dodge");
    let hand = [Hand::Left, Hand::Right]
        .into_iter()
        .find(|&h| p.judge.active_hold(h).is_some())
        .unwrap();
    d.missing_anchors = 8;
    for _ in 0..8 {
        d.bot_step();
        assert_eq!(d.app.running().unwrap().2, at);
    }
    // Allow the late-edge queue to drain, then round-trip the live track.
    for _ in 0..45 {
        d.bot_step();
    }
    let p = d.app.running().unwrap().0;
    assert!(p.score.perfect_run());
    let replay = Replay::from_bytes(&p.replay.to_bytes()).unwrap();
    check_rays(&d, &replay);
    let mut last = None;
    for poll in 1..=8 {
        let frame = at + poll * STEP;
        let ray = replay
            .inputs
            .iter()
            .find(|i| i.kind == InputKind::Aim && i.hand == hand && i.frame == frame)
            .unwrap()
            .ray;
        assert!(ghost_head(&replay.poses, frame, RATE).is_some());
        assert_ne!(last, Some(ray.origin), "frozen hand at {frame}");
        last = Some(ray.origin);
    }
}
