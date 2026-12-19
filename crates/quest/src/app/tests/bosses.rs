//! Exercise actual drop selection, playback and resets. Inspect the giant
//! drawn behind the targets without exposing private fight state to tests.
use super::*;
use crate::{boss, enemies, harness::Driver};
use pulsefire_game::Act;

fn giant(scene: &Scene) -> bool {
    enemies::bodies(scene).any(|b| b.scale[2] == boss::SIZE && b.pos[..3] == boss::CENTRE)
}

#[test]
fn every_third_endless_drop_has_a_fight_on_its_own_last_eight_bars() {
    let mut d = Driver::new(Profile::default());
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
        let mut appeared = None;
        let mut defeated = false;
        d.bot_until(90 * 90, |d| {
            if cleared(d) == drop {
                return true;
            }
            let (play, _, frame) = d.app.running().unwrap();
            if giant(&d.scene) {
                appeared.get_or_insert(frame);
            } else if appeared.is_some() && play.finished() {
                defeated = true;
            }
            false
        });
        assert_eq!(cleared(&d), drop);
        if matches!(drop, 3 | 6) {
            let first = appeared.expect("boss rises on the last drop of the step");
            assert!((first - from).abs() < crate::harness::STEP, "drop {drop}: {first} vs {from}");
            assert!(defeated, "drop {drop}: defeated before the change");
        } else {
            assert_eq!(appeared, None, "drop {drop}");
        }
        let score = &d.app.running().unwrap().0.score;
        assert_eq!((score.miss, score.mine_hit, score.stray), (0, 0, 0));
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
        d.bot_until(90 * 100, |d| giant(&d.scene));
        let run = d.app.run.as_ref().unwrap();
        assert!(giant(&d.scene), "pass {pass}");
        assert!((run.last_frame - from).abs() < crate::harness::STEP);
        let l = run.section.as_ref().unwrap();
        assert_eq!(l.passes, pass.min(1));
        assert!(run.play.score.no_fail);
        if pass == 1 {
            // Resume starts a new attempt, without counting the partial one.
            d.app.pause(&mut d.host);
            d.held = [false; 2];
            d.idle(5);
            d.press(Act::Resume);
            d.idle(2);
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
