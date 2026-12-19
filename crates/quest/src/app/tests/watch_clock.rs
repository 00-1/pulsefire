//! WATCH has no live trigger to calibrate. Its inputs and poses are in song time.
use super::*;
use pulsefire_core::judge::InputKind;
use pulsefire_game::Act;

fn start(action: Act, input: i32, visual: i32) -> Rig {
    let (mut rig, name, _) = rig_with_saved_replay();
    rig.app.fe.profile.settings.set(Key::InputOffset, input);
    rig.app.fe.profile.settings.set(Key::VisualOffset, visual);
    if action == Act::WatchBest {
        let prep = rig.app.bank.get(rig.app.fe.selected_song()).unwrap();
        let mut file = pulsefire_core::autoplay::replay(
            prep.chart(Difficulty::Normal),
            RATE,
            Arena::default(),
        );
        // A previous output's offsets describe the recording only.
        file.header.input_offset_ms = 180;
        file.header.visual_offset_ms = -160;
        rig.host.replays.push((name, file.to_bytes()));
    }
    rig.press(action);
    for _ in 0..2000 {
        if rig.app.run.is_some() {
            break;
        }
        rig.step(&[], None, false);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(rig.app.screen(), Screen::Replay);
    assert_eq!(
        rig.app.run.as_ref().unwrap().watch.as_ref().unwrap().auto,
        action == Act::Autoplay
    );
    rig
}

// A 10 ms display prediction. Move the audio clock in 10 ms polls.
const POLL_NS: i64 = 10_000_000;
const STEP: i64 = 480;

fn poll(rig: &mut Rig, music: i64, anchored: bool) {
    rig.t_ns += POLL_NS;
    let gen = rig.app.run.as_ref().unwrap().gen;
    let display_ns = rig.t_ns + POLL_NS;
    let anchor = Anchor {
        frame: music,
        ns: rig.t_ns,
        origin: 0,
        rate: RATE,
        epoch: 1,
    };
    let input = Input {
        now_ns: rig.t_ns,
        display_ns,
        t: display_ns as f64 / 1e9,
        head: [0.0, 1.6, 0.0],
        head_rot: math::QUAT_ID,
        clock: anchored.then_some((anchor, gen)),
        ..Default::default()
    };
    rig.host.cues.clear();
    rig.app.frame(&input, &mut rig.host, &mut rig.scene);
}

#[test]
fn replay_shots_cross_the_ring_with_the_ghost_hand() {
    for (action, input, visual, gap) in [
        (Act::WatchBest, 250, 150, false),
        (Act::WatchBest, -150, -250, false),
        (Act::Autoplay, 0, 0, false),
        (Act::Autoplay, 250, -190, true),
    ] {
        let mut rig = start(action, input, visual);
        let w = rig.app.run.as_ref().unwrap().watch.as_ref().unwrap();
        let first = w
            .inputs
            .iter()
            .find(|i| i.kind == InputKind::Press)
            .unwrap()
            .frame;
        let count = w
            .inputs
            .iter()
            .take_while(|i| i.frame <= first)
            .filter(|i| i.kind == InputKind::Press)
            .count();
        let music = first - STEP - i64::from(visual) * 48;
        let mut clicks = 0;
        for k in -1..=2 {
            let anchored = !gap || k != 0;
            poll(&mut rig, music + k * STEP, anchored);
            let r = rig.app.run.as_ref().unwrap();
            assert_eq!(r.drawn, first + k * STEP);
            if anchored {
                assert_eq!(r.presented, music + k * STEP);
                assert_eq!(r.last_frame, r.drawn);
            }
            let due = k == i64::from(gap);
            clicks += rig
                .host
                .cues
                .iter()
                .filter(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Shot))
                .count();
            assert_eq!(clicks, if k >= i64::from(gap) { count } else { 0 });
            let hits = r
                .play
                .outcomes()
                .iter()
                .filter(|o| o.hand.is_some())
                .collect::<Vec<_>>();
            assert_eq!(hits.len(), if due { count } else { 0 });
            assert!(hits.iter().all(|o| o.frame == first && o.error == 0));
            assert!(!rig
                .host
                .cues
                .iter()
                .any(|c| matches!(c, Cue::Haptic { .. } | Cue::Hold { .. } | Cue::Accent { .. })));
        }
    }
}

#[test]
fn autoplay_shows_the_last_drop_fight_without_asking_the_viewer_to_move() {
    use crate::{boss, enemies};
    use pulsefire_audio::synth::Patch;

    let mut rig = start(Act::Autoplay, 180, -160);
    rig.step(&[], None, false);
    let r = rig.app.run.as_ref().unwrap();
    let [from, to] = song_boss(&r.prep, RATE);
    let events = rig.host.deck.mixer.events();
    let rises: Vec<_> = events
        .iter()
        .filter(|e| e.patch == Patch::Sfx(Sfx::BossRise))
        .map(|e| e.frame)
        .collect();
    assert_eq!(rises, [from - 86_400]);
    assert!(!events
        .iter()
        .any(|e| matches!(e.patch, Patch::Sfx(Sfx::Obstacle(_)))));
    let mut first = None;
    let mut burst = false;
    for _ in 0..90 * 240 {
        rig.host.cues.clear();
        rig.step(&[], None, false);
        let run = rig
            .app
            .run
            .as_ref()
            .expect("AUTO ended before the last drop");
        let giant = enemies::bodies(&rig.scene)
            .any(|b| b.scale[2] == boss::SIZE && b.pos[..3] == boss::CENTRE);
        if giant {
            first.get_or_insert(run.drawn);
        }
        if first.is_some() && !giant {
            assert!(run.play.score.perfect_run());
            assert!(!rig
                .host
                .cues
                .iter()
                .any(|c| matches!(c, Cue::Haptic { .. } | Cue::Hold { .. } | Cue::Accent { .. })));
            burst = true;
            break;
        }
        assert!(run.drawn < to + i64::from(RATE));
    }
    assert!(burst);
    // The rising body's f32 position can round to the top just before the beat.
    assert!(first.unwrap().abs_diff(from) <= crate::harness::STEP as u64);
}
