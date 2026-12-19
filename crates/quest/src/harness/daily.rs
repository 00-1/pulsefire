use super::*;
use pulsefire_core::modifier::Modifier;
use pulsefire_game::{profile::TRACER_STREAK, Key};

fn launch(profile: Profile, day: u32) -> Driver {
    let mut d = Driver::new(profile);
    d.host.day = day;
    d.host.saved_profile = Some(String::new());
    d.seat_player(true);
    d.idle(10);
    d
}

fn saved(d: &Driver) -> Profile {
    Profile::parse(d.host.saved_profile.as_deref().unwrap()).unwrap()
}

fn five_days() -> Profile {
    let mut p = Profile::parse("pulsefire-profile 1\nbest glasswork easy 0 900000 9612 S 1 0 5 3\ndaily 20804 glasswork 0 1 5 5\n").unwrap();
    p.settings.set(Key::OneHand, 1);
    p.settings.set(Key::DominantHand, 0);
    p.settings.set(Key::Seated, 1);
    p
}

fn pause_on_new_date(d: &mut Driver, day: u32) {
    let scored = |d: &Driver| d.app.running().unwrap().0.score.combo > 0;
    d.bot_until(90 * 30, scored);
    assert!(scored(d));
    d.app.pause(&mut d.host);
    d.host.day = day;
    d.idle(90);
    assert_eq!(d.screen(), Screen::Paused);
}

fn retry(d: &mut Driver) {
    d.idle(270);
    d.press(Act::Retry);
    assert_eq!(d.screen(), Screen::Playing);
}

fn finish(d: &mut Driver) {
    // Require a fresh save from this clear, even on a tied score.
    d.host.saved_profile.as_mut().unwrap().clear();
    d.bot_until(90 * 400, |d| d.screen() == Screen::Results);
    assert_eq!(d.screen(), Screen::Results);
}

#[test]
fn a_left_only_streak_crosses_midnight_and_unlocks_cobalt() {
    let mut p = five_days();
    for (day, streak) in [(20805, 6), (20806, 7)] {
        let previous = p.daily.clone().unwrap();
        let mut d = launch(p, day);
        d.press(Act::Daily);
        let pick = d.app.fe.profile.daily.as_ref().unwrap().clone();
        if previous.day == day {
            assert_eq!(pick, previous, "reload rerolled the offer");
        } else {
            assert_ne!(pick.song, previous.song);
        }
        assert!(!pick.done);
        if streak == 7 {
            // A plain draw still offers a medal with 1 HAND enabled.
            assert_eq!(pick.modifier, Modifier::None);
        }
        assert_eq!(d.app.fe.songs[d.app.fe.selected_song()].id, pick.song);
        assert_eq!(d.app.fe.chosen_modifier(), Modifier::OneHand);
        d.press(Act::Start);
        if streak == 6 {
            pause_on_new_date(&mut d, day + 1);
            d.press(Act::Resume);
        }
        finish(&mut d);
        let (r, progress) = d.app.fe.result().unwrap();
        assert!(r.perfect_run && r.modifier == Modifier::OneHand);
        assert_eq!(progress.daily, Some(streak));
        assert_eq!(
            progress.tracers_unlocked.contains(&TRACER_STREAK),
            streak == 7
        );
        p = saved(&d);
        let daily = p.daily.as_ref().unwrap();
        assert_eq!(
            (daily.day, daily.done, daily.streak, daily.best),
            (day, true, streak, streak)
        );
        assert_eq!((&daily.song, daily.modifier), (&pick.song, pick.modifier));
        assert_eq!(
            p.medals(&pick.song, r.difficulty),
            Modifier::OneHand.medal_bit()
        );

        if streak == 6 {
            // RETRY bypasses song select. It must refresh the date but
            // keep playing yesterday's song, leaving today's pick open.
            let song = r.song;
            retry(&mut d);
            let next = d.app.fe.profile.daily.clone().unwrap();
            assert_eq!((next.day, next.done, next.streak), (day + 1, false, streak));
            assert_ne!(next.song, pick.song);
            finish(&mut d);
            let (retry, progress) = d.app.fe.result().unwrap();
            assert!(retry.perfect_run && retry.song == song);
            assert_eq!((progress.daily, progress.medal), (None, None));
            assert!(!progress.tracers_unlocked.contains(&TRACER_STREAK));
            p = saved(&d);
            assert_eq!(p.daily.as_ref(), Some(&next));
        }
    }
    let mut d = launch(p, 20808);
    let daily = d.app.fe.profile.daily.as_ref().unwrap();
    assert_eq!((daily.streak, daily.best), (0, 7));
    d.press(Act::Records);
    d.press(Act::Rewards);
    d.press(Act::Equip(Key::TracerColour, TRACER_STREAK as u8));
    assert_eq!(
        d.app.fe.profile.settings.get(Key::TracerColour) as usize,
        TRACER_STREAK
    );
}

#[test]
fn an_undated_restart_earns_the_medal_but_only_a_dated_retry_counts() {
    let mut d = launch(five_days(), 20805);
    d.press(Act::Daily);
    let pick = d.app.fe.profile.daily.clone().unwrap();
    d.press(Act::Start);
    pause_on_new_date(&mut d, 0);
    d.press(Act::Restart);
    assert_eq!(d.screen(), Screen::Playing);

    // The date returns during play. Only the next start can use it.
    d.host.day = pick.day;
    finish(&mut d);
    let (r, progress) = d.app.fe.result().unwrap();
    assert!(r.perfect_run);
    assert_eq!(
        (progress.daily, progress.medal),
        (None, Some(Modifier::OneHand))
    );
    let p = saved(&d);
    assert_eq!(p.daily.as_ref(), Some(&pick));
    assert_eq!(
        p.medals(&pick.song, r.difficulty),
        Modifier::OneHand.medal_bit()
    );

    // Matching the perfect score pays no new medal, but does save the streak.
    let score = r.score;
    retry(&mut d);
    finish(&mut d);
    let (retry, progress) = d.app.fe.result().unwrap();
    assert_eq!(retry.score, score);
    assert_eq!((progress.daily, progress.medal), (Some(6), None));
    let daily = saved(&d).daily.unwrap();
    assert_eq!((daily.day, daily.done, daily.streak), (pick.day, true, 6));
}
