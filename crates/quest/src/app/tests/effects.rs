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
        d.style = BotStyle::human(7);
        d.idle(5);
        d.press(Act::Play);
        d.press(Act::Diff(Difficulty::Hard));
        d.press(Act::Start);
        let (mut verdicts, mut drawn) = (Vec::new(), 0);
        for _ in 0..50 * 90 {
            d.bot_step();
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
    assert!(full.2 > plain.2, "the settings changed nothing on screen");
    assert_eq!(plain.0, full.0);
    assert_eq!(format!("{:?}", plain.1), format!("{:?}", full.1));
}
