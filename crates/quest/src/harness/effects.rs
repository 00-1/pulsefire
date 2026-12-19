//! Effects are drawing only.
use super::{BotStyle, Driver};
use pulsefire_core::judge::Judgement;
use pulsefire_game::{Act, Key, Profile, Screen};

/// Hits hang, flash and throw shards unless REDUCE MOTION is on. None of it
/// may reach the judge: the same shots score the same either way.
#[test]
fn hit_effects_never_change_the_judging() {
    let run = |calm: i32| {
        let mut p = Profile { tutorial_done: true, calibrated: true, ..Default::default() };
        p.settings.set(Key::ReduceMotion, calm);
        let mut d = Driver::new(p);
        // Misses, strays and every grade, the same ones both times.
        d.style = BotStyle::human(0x0dd5);
        d.idle(30);
        d.press(Act::Play);
        while d.app.fe.songs[d.app.fe.selected_song()].id != "glasswork" {
            d.press(Act::NextSong);
        }
        d.press(Act::Diff(pulsefire_core::chart::Difficulty::Normal));
        d.press(Act::Start);
        d.bot_step();
        let mut seen = Vec::new();
        for _ in 0..90 * 70 {
            d.bot_step();
            let Some((play, _, _)) = d.app.running() else { break };
            seen.extend_from_slice(play.outcomes());
        }
        assert_eq!(d.screen(), Screen::Playing);
        let (play, _, _) = d.app.running().expect("still playing");
        (seen, play.score.score, play.score.health, play.score.combo)
    };
    let (full, calm) = std::thread::scope(|s| {
        let full = s.spawn(|| run(0));
        (full.join().unwrap(), run(1))
    });
    assert!(full.0.len() > 60, "{} outcomes", full.0.len());
    let perfect = full.0.iter().filter(|o| o.judgement == Judgement::Perfect).count();
    assert!(perfect > 20 && perfect < full.0.len(), "{perfect} Perfect");
    for (a, b) in full.0.iter().zip(&calm.0) {
        assert_eq!(a, b);
    }
    assert_eq!(full, calm);
}
