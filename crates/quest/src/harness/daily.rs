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

#[test]
fn a_left_only_streak_crosses_midnight_and_unlocks_cobalt() {
    // A returning player with five clears. Let the app deal both remaining days.
    let mut p = Profile::parse("pulsefire-profile 1\nbest glasswork easy 0 900000 9612 S 1 0 5 3\ndaily 20804 glasswork 0 1 5 5\n").unwrap();
    p.settings.set(Key::OneHand, 1);
    p.settings.set(Key::DominantHand, 0);
    p.settings.set(Key::Seated, 1);
    for (day, streak) in [(20805, 6), (20806, 7)] {
        let previous = p.daily.as_ref().unwrap().song.clone();
        let mut d = launch(p, day);
        d.press(Act::Daily);
        let pick = d.app.fe.profile.daily.as_ref().unwrap().clone();
        assert_ne!(pick.song, previous);
        assert!(!pick.done);
        if streak == 7 {
            // A plain draw still offers a medal with 1 HAND enabled.
            assert_eq!(pick.modifier, Modifier::None);
        }
        assert_eq!(d.app.fe.songs[d.app.fe.selected_song()].id, pick.song);
        assert_eq!(d.app.fe.chosen_modifier(), Modifier::OneHand);
        d.press(Act::Start);
        if streak == 6 {
            d.bot_until(90 * 30, |d| d.app.running().unwrap().0.score.combo > 0);
            assert!(d.app.running().unwrap().0.score.combo > 0);
            d.app.pause(&mut d.host);
            d.host.day += 1;
            d.idle(90);
            d.press(Act::Resume);
        }
        d.bot_until(90 * 400, |d| d.screen() == Screen::Results);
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
    }
    let mut d = launch(p, 20808);
    let daily = d.app.fe.profile.daily.as_ref().unwrap();
    assert_eq!((daily.streak, daily.best), (0, 7));
    d.press(Act::Rewards);
    d.press(Act::Equip(Key::TracerColour, TRACER_STREAK as u8));
    assert_eq!(
        d.app.fe.profile.settings.get(Key::TracerColour) as usize,
        TRACER_STREAK
    );
}
