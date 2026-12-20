//! MIX ends on a boss, as a song's last drop does: the app gives the
//! attempt its fight and posts the growl on the running practice track.
use super::*;
use pulsefire_audio::synth::Patch;
use tutorial::Stage;

fn entrances(mixer: &Mixer) -> Vec<i64> {
    mixer.events().iter().filter(|e| e.patch == Patch::Sfx(Sfx::BossRise)).map(|e| e.frame).collect()
}

#[test]
fn the_tutorial_mix_rises_a_boss_that_the_bot_bursts() {
    let mut rig = Rig::new();
    rig.start_tutorial();
    let (mut rise, mut heard, mut outcome) = (None, false, None);
    for _ in 0..90 * 600 {
        let Some(r) = rig.app.run.as_ref() else { break };
        let Some(t) = r.tutorial.as_ref() else { break };
        if t.done() {
            // MIX is over; its play stays until the tutorial ends.
            outcome = r.play.boss_outcome().or(outcome);
        } else if t.stage() != Stage::Mix {
            assert_eq!(r.play.boss_entrance(), None, "{:?} has no boss", t.stage());
            assert!(entrances(&rig.host.deck.mixer).is_empty() || rise.is_some());
        } else {
            let at = r.play.boss_entrance().expect("MIX has a boss").frame;
            assert!(rise.is_none_or(|f| f == at), "one fight per MIX");
            rise = Some(at);
            heard |= entrances(&rig.host.deck.mixer) == [at];
            outcome = r.play.boss_outcome().or(outcome);
        }
        let (shots, aim) = rig.bot();
        rig.step(&shots, aim, false);
    }
    assert!(rise.is_some(), "the tutorial reached MIX");
    assert!(heard, "the growl is on the practice track");
    assert_eq!(outcome, Some(true), "every target hit: it bursts");
}

#[test]
fn the_first_launch_mix_has_its_boss_too() {
    let idle = pulsefire_core::score::ScoreState::new(Difficulty::Easy, true);
    let mut t = Tutorial::first(true);
    while t.stage() != Stage::Mix {
        assert!(super::super::lesson(&t, 40, RATE, Arena::default()).boss_entrance().is_none());
        t.finish(&idle, 0.0);
    }
    let mix = super::super::lesson(&t, 40, RATE, Arena::default());
    let rise = mix.boss_entrance().expect("a boss").frame;
    let fight = mix.judge.targets().iter().filter(|g| g.frame > rise).count();
    assert!(fight >= 6, "it throws the last bars' targets");
}
