//! Exercise actual drop selection, playback and resets. Inspect the giant
//! drawn behind the targets without exposing private fight state to tests.
use super::*;
use crate::{boss, enemies, harness::Driver};
use pulsefire_audio::synth::Patch;
use pulsefire_game::Act;

fn entrances(mixer: &Mixer) -> Vec<i64> {
    mixer.events().iter().filter(|e| e.patch == Patch::Sfx(Sfx::BossRise)).map(|e| e.frame).collect()
}

#[test]
fn entrance_survives_missing_polls_and_is_not_replayed_on_rewind() {
    for (offset, recover) in [(-250, true), (250, true), (250, false)] {
        let mut rig = Rig::new();
        rig.app.fe.profile.settings.set(Key::InputOffset, offset);
        rig.app.fe.profile.settings.set(Key::VisualOffset, -offset);
        rig.app.fe.profile.settings.set(Key::Obstacles, 0);
        rig.press(Act::Play);
        rig.press(Act::NoFail);
        rig.press(Act::Start);
        rig.step(&[], None, false);
        let r = rig.app.run.as_mut().unwrap();
        let at = song_boss(&r.prep, RATE)[0] - 86_400;
        assert_eq!(entrances(&rig.host.deck.mixer), [at]);
        assert!(!r.prep.events.iter().any(|e| e.patch == Patch::Sfx(Sfx::BossRise)));
        // Seek this real schedule close to the entrance. Stop reporting
        // anchors for 18 polls (~200 ms) with the cue halfway through.
        let step = crate::harness::STEP;
        r.gen = rig.host.post(Request { start: at - 10 * step, playing: true, ..Default::default() });
        rig.step(&[], None, false);
        rig.host.cues.clear();
        rig.no_clock = true;
        for i in 1..=18 {
            rig.step(&[], None, false);
            // The callback ending exactly at the cue has not played it.
            assert_eq!(rig.app.run.as_ref().unwrap().entrance.as_ref().unwrap().reached(), i > 9);
        }
        if recover {
            rig.no_clock = false;
            rig.step(&[], None, false);
        }
        rig.app.pause(&mut rig.host);
        if !recover {
            // An output change can lose the old mixer as well as the
            // anchor. Its last entrance must survive on the paused run.
            rig.host.transport = Arc::new(Transport::default());
            rig.host.deck = Deck::new(Mixer::new(RATE, Arc::new(SfxQueue::new())), rig.host.transport.clone());
        }
        rig.no_clock = false;
        rig.press(Act::Resume);
        rig.step(&[], None, false);
        assert_eq!(rig.app.screen(), Screen::Playing);
        assert!((1..at).contains(&rig.host.deck.mixer.frame()));
        assert!(!rig.host.deck.mixer.events().is_empty());
        assert!(entrances(&rig.host.deck.mixer).is_empty(), "offset {offset}, recovered {recover}");
        assert!(!rig.host.cues.iter().any(|c| matches!(c, Cue::Sfx(cmd) if cmd.sfx == Sfx::BossRise)));
    }
}

#[test]
fn pausing_before_the_rise_keeps_the_future_cue() {
    let mut rig = Rig::new();
    rig.press(Act::Play);
    rig.press(Act::Start);
    rig.step(&[], None, false);
    let original = entrances(&rig.host.deck.mixer);
    assert_eq!(original.len(), 1);
    rig.app.pause(&mut rig.host);
    rig.press(Act::Resume);
    rig.step(&[], None, false);
    assert_eq!(entrances(&rig.host.deck.mixer), original);
}

fn giant(scene: &Scene) -> bool {
    enemies::bodies(scene).any(|b| b.scale[2] == boss::SIZE && b.pos[..3] == boss::CENTRE)
}

fn pause_and_resume(d: &mut Driver) {
    d.app.pause(&mut d.host);
    d.held = [false; 2];
    d.idle(5);
    assert_eq!(d.screen(), Screen::Paused);
    d.press(Act::Resume);
    d.idle(2);
    assert_eq!(d.screen(), Screen::Playing);
}

#[test]
fn every_third_endless_drop_has_a_fight_on_its_own_last_eight_bars() {
    let mut d = Driver::new(Profile::default());
    // The score below is the chart's, without Overdrive.
    d.spends = false;
    d.press(Act::Tour);
    d.press(Act::PrevTour);
    d.press(Act::Diff(Difficulty::Easy));
    d.press(Act::OneHandRuns);
    d.press(Act::StartTour);
    let cleared = |d: &Driver| d.app.fe.endless_run().unwrap().cleared;
    for drop in 1..=6 {
        let run = d.app.run.as_ref().unwrap();
        let cut = run.endless.as_ref().unwrap().cut;
        let beat = run.prep.beat_index(cut, RATE) - 8 * 4;
        let from = run.prep.beat_frame(beat, RATE);
        let cue = d.host.deck.mixer.controls().next_entrance();
        // The chart's own points at the carried multiplier, including dodges.
        let mut expected = run.play.score.clone();
        for o in run.play.judge.perfect_outcomes() {
            expected.apply(&o);
        }
        let mut appeared = None;
        d.bot_until(90 * 90, |d| {
            let (play, _, frame) = d.app.running().unwrap();
            if giant(&d.scene) {
                appeared.get_or_insert(frame);
            }
            play.finished() || cleared(d) == drop
        });
        assert_eq!(cleared(&d), drop - 1);
        let (play, _, tail) = d.app.running().unwrap();
        assert!(play.finished() && play.score.perfect_run());
        assert!(!giant(&d.scene), "drop {drop}: defeated before the change");
        assert_eq!(cue.reached(), matches!(drop, 3 | 6), "drop {drop}");
        if matches!(drop, 3 | 6) {
            let first = appeared.expect("boss rises on the last drop of the step");
            assert!((first - from).abs() < crate::harness::STEP, "drop {drop}: {first} vs {from}");
        } else {
            assert_eq!(appeared, None, "drop {drop}");
        }
        if drop == 3 {
            pause_and_resume(&mut d);
            assert!(entrances(&d.host.deck.mixer).is_empty());
            assert!(d.app.running().unwrap().2 < tail, "rewound into the fight");
        }
        d.bot_until(90 * 15, |d| {
            assert!(!giant(&d.scene), "no second boss during the count-in or tail");
            cleared(d) == drop
        });
        assert_eq!(cleared(&d), drop);
        let score = &d.app.running().unwrap().0.score;
        assert_eq!(
            (score.score, score.combo, score.stray),
            (expected.score, expected.combo, 0),
            "drop {drop}"
        );
    }
}

#[test]
fn the_final_drop_rearms_the_boss_on_both_practice_resets() {
    let mut d = Driver::new(Profile::default());
    d.press(Act::Play);
    let song = d.app.fe.selected_song();
    let sections = d.app.fe.sections(song);
    let last = sections.iter().rposition(|s| s.label.starts_with("DROP")).unwrap();
    for _ in 0..=last {
        d.press(Act::Section);
    }
    d.press(Act::Tempo);
    d.press(Act::Tempo);
    d.app.bank.request(song, 75);
    let prep = d.app.bank.wait_at(song, 75);
    d.press(Act::Start);
    d.idle(2);
    let from = prep.beat_frame(prep.spec.boss_bars().start as i64 * 4, RATE);
    for pass in 0..3 {
        let cue = d.host.deck.mixer.controls().next_entrance();
        d.bot_until(90 * 100, |d| giant(&d.scene));
        assert_eq!(entrances(&d.host.deck.mixer), [from - 86_400]);
        assert!(cue.reached(), "pass {pass}");
        let run = d.app.run.as_ref().unwrap();
        assert!(giant(&d.scene), "pass {pass}");
        assert!((run.last_frame - from).abs() < crate::harness::STEP);
        let l = run.section.as_ref().unwrap();
        assert_eq!(l.passes, pass.min(1));
        assert!(run.play.score.no_fail);
        // Every pass knows where its targets swoop, at this tempo.
        let end = prep.beat_frame(prep.spec.boss_bars().end as i64 * 4, RATE);
        assert_eq!(run.play.drops().last().map(|d| d.to), Some(end), "pass {pass}");
        if pass == 1 {
            // Resume starts a new attempt, without counting the partial one.
            pause_and_resume(&mut d);
            assert!(!giant(&d.scene));
        } else {
            d.bot_until(90 * 60, |d| d.app.running().unwrap().0.finished());
            let play = d.app.running().unwrap().0;
            assert!(play.finished() && play.score.full_combo());
            assert!(!giant(&d.scene), "the last hit ends the fight");
        }
    }
    assert!(d.app.fe.profile.practice.is_empty(), "slow practice");
    assert!(d.host.replays.is_empty());
}

#[test]
fn results_say_whether_the_boss_burst_or_got_away() {
    for fight in [true, false] {
        let mut d = Driver::new(Profile { tutorial_done: true, calibrated: true, ..Profile::default() });
        d.app.fe.profile.settings.set(Key::Obstacles, 0);
        d.press(Act::Play);
        d.press(Act::NoFail);
        d.press(Act::Start);
        d.idle(2);
        let from = song_boss(&d.app.run.as_ref().unwrap().prep, RATE)[0];
        // Play everything up to the fight; then either play on or put the
        // controllers down until the song ends.
        d.bot_until(90 * 400, |d| d.app.running().is_none_or(|(_, _, frame)| frame >= from - 3 * i64::from(RATE)));
        assert_eq!(d.app.running().unwrap().0.boss_outcome(), None, "undecided before it rises");
        if fight {
            d.bot_until(90 * 400, |d| d.screen() == Screen::Results);
        } else {
            for _ in 0..90 * 400 {
                if d.screen() == Screen::Results {
                    break;
                }
                d.step(&[], None);
            }
        }
        assert_eq!(d.screen(), Screen::Results);
        let (r, _) = d.app.fe.result().unwrap();
        assert_eq!(r.boss, Some(fight), "fight {fight}");
        assert_eq!(r.full_combo, fight);
    }
}
