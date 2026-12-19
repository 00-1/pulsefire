use super::*;
use crate::input_poll::Press;
use pulsefire_audio::{Mixer, SfxQueue};

#[test]
fn callback_between_sync_and_pose_gets_the_click_one_burst_sooner() {
    let mut rig = Rig::new();
    rig.start_tutorial();
    for _ in 0..1080 {
        let (shots, aim) = rig.shots_for_due_notes();
        let Some(s) = shots.first() else {
            rig.step(&[], aim, false);
            continue;
        };
        let mut presses = [None; 2];
        presses[s.hand] = Some(Press { edge: 0, seen_ns: s.mono_ns, clicked: false, xr_to_mono: None });
        let q = Arc::new(SfxQueue::new());
        let mut mixer = Mixer::new(48_000, q.clone());
        let mut early = rig.app.early_clicks(presses, false, None, |cmd| q.push(cmd));
        let mut pcm = [0.0; 768];
        mixer.render(&mut pcm[..384]);

        // Even if this frame lost its anchor, match the actual App cue.
        rig.host.cues.clear();
        rig.no_clock = true;
        rig.step(&shots, aim, false);
        let mut normal = [0.0; 768];
        let late = Arc::new(SfxQueue::new());
        let mut baseline = Mixer::new(48_000, late.clone());
        baseline.render(&mut normal[..384]);
        for &cue in &rig.host.cues {
            if let Cue::Sfx(cmd) = cue {
                assert!(late.push(cmd));
                if !early.consumed(cmd) {
                    assert!(q.push(cmd));
                }
            }
        }
        mixer.render(&mut pcm[384..]);
        baseline.render(&mut normal[384..]);
        let onset = |buf: &[f32]| buf.iter().position(|x| x.abs() > 0.001).unwrap() / 2;
        assert_eq!(onset(&normal) - onset(&pcm), 192);
        assert_eq!(&pcm[..384], &normal[384..]);
        // No second attack: compare the tail against uninterrupted playback.
        let mut tail = [0.0; 384];
        baseline.render(&mut tail);
        assert_eq!(&pcm[384..], &tail);
        return;
    }
    panic!("no tutorial shot");
}

#[test]
fn only_accepted_live_clicks_suppress_a_matching_hand_once() {
    let mut rig = Rig::new();
    rig.start_tutorial();
    for _ in 0..90 {
        rig.step(&[], None, false);
        if rig.app.shot_live() { break; }
    }
    let armed = rig.app.run.as_ref().unwrap().gap.armed_ns.unwrap();
    let mut p = Press { edge: 1, seen_ns: armed + 5, clicked: false, xr_to_mono: Some(armed - 1) };
    rig.app.early_clicks([Some(p); 2], false, None, |_| panic!("stale"));
    p.edge += 1;
    rig.app.early_clicks([Some(p); 2], true, None, |_| panic!("pause"));
    // Use the converted edge, matching generation and calibrated song
    // frame for timbre. A stale generation must fall back to monotonic time.
    rig.app.fe.profile.settings.set(Key::InputOffset, 80);
    let gen = rig.app.run.as_ref().unwrap().gen;
    let a = Anchor { epoch: 1, frame: 5000, ns: armed + 1, origin: 100, rate: RATE };
    for (g, seed) in [(gen, 4900 - 3840), (gen.wrapping_sub(1), armed + 1)] {
        let mut pair = Vec::new();
        rig.app.early_clicks([Some(p); 2], false, Some((a, g)), |cmd| {
            pair.push(cmd);
            true
        });
        assert_eq!(pair, [0, 1].map(|h| game::shot_click(h, seed)));
    }
    let mut already = p;
    already.clicked = true;
    let mut attempts = 0;
    let mut early = rig.app.early_clicks([Some(p), Some(already)], false, None, |cmd| {
        attempts += 1;
        assert!(cmd.pan < 0.0);
        false
    });
    assert_eq!(attempts, 1);
    assert!(!early.consumed(game::shot_click(0, 0)));
    let right = game::shot_click(1, 0);
    assert!(!early.consumed(SfxCmd { sfx: Sfx::HitPerfect, ..right }));
    assert!(early.consumed(right));
    assert!(!early.consumed(right));
}
