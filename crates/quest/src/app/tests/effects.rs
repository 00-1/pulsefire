//! What is drawn must never reach the judge.
use super::*;
use crate::harness::{BotStyle, Driver};
use pulsefire_game::Act;

/// The same player for 50 seconds of a Hard song, with every effect and
/// readout on or off: the same verdicts at the same times, the same score.
#[test]
fn effects_and_readouts_never_change_a_verdict() {
    let run = |settings: [i32; 3]| {
        let mut profile = Profile::default();
        for (key, v) in [Key::ReduceMotion, Key::ShowMs, Key::JudgeOverlay].into_iter().zip(settings) {
            profile.settings.set(key, v);
        }
        let mut d = Driver::new(profile);
        // Loose enough for every grade.
        d.style = BotStyle { jitter_ms: 34.0, jitter_max_ms: 110.0, ..BotStyle::human(7) };
        d.idle(5);
        d.press(Act::Play);
        let mut tries = 0;
        while d.app.fe.songs[d.app.fe.selected_song()].id != "glasswork" {
            tries += 1;
            assert!(tries < 20, "glasswork is not offered");
            d.press(Act::NextSong);
        }
        d.press(Act::Diff(Difficulty::Hard));
        d.press(Act::Start);
        let (mut verdicts, mut drawn) = (Vec::new(), 0);
        for n in 0..50 * 90 {
            d.bot_step();
            // Two shots into the sky: strays have effects of their own.
            if n % (20 * 90) == 12 * 90 {
                let pose = HandPose { pos: [0.2, 1.3, -0.3], rot: math::quat_look([0.0, 1.0, -0.1]), valid: true };
                let shot = Shot { hand: 1, pose, mono_ns: d.t_ns };
                d.step(&[shot], None);
            }
            if let Some((play, _, _)) = d.app.running() {
                verdicts.extend(play.outcomes().iter().map(|o| format!("{o:?}")));
                drawn += d.scene.len();
            }
        }
        let (play, _, _) = d.app.running().expect("still playing");
        (verdicts, play.score.clone(), drawn)
    };
    let plain = run([1, 0, 0]);
    let full = run([0, 1, 1]);
    assert!(plain.0.len() > 60, "too little was judged: {}", plain.0.len());
    let (s, strays) = (&plain.1, plain.0.iter().filter(|o| o.contains("Stray")).count());
    assert!(s.perfect > 20 && s.great + s.good > 0 && s.miss > 0 && strays > 0, "a mixed run: {s:?}, {strays} strays");
    assert!(full.2 > plain.2, "the settings changed nothing on screen");
    assert_eq!(plain.0, full.0);
    assert_eq!(format!("{:?}", plain.1), format!("{:?}", full.1));
}
