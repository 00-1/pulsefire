//! ENDLESS through the real Quest `App`: the bot clears drops, each on the
//! score and life of the one before; a pause in mid-drop loses nothing; then
//! nobody shoots and the empty life bar ends the run on its totals.
//!
//! Release build only: `cargo test --release --features desktop --test endless`.

use pulsefire::harness::Driver;
use pulsefire_core::chart::Difficulty;
use pulsefire_game::{Act, Profile, Screen};

const S: usize = 90;

#[test]
fn an_endless_run_carries_its_life_from_drop_to_drop_until_it_is_empty() {
    let mut d = Driver::new(Profile::default());
    d.idle(10);
    d.press(Act::Tour);
    d.idle(S / 2);
    // The page before the first tour is the last one.
    d.press(Act::PrevTour);
    d.idle(S / 2);
    d.press(Act::Diff(Difficulty::Easy));
    d.press(Act::StartTour);
    d.idle(1);
    let cleared = |d: &Driver| d.app.fe.endless_run().expect("endless run").cleared;
    let mut last = (usize::MAX, 0u64);
    for n in 0..4u32 {
        assert_eq!((d.screen(), cleared(&d)), (Screen::Playing, n));
        let stage = d.app.fe.endless_run().unwrap().stage();
        assert_ne!(stage.song, last.0, "another song every drop");
        assert_eq!(d.app.fe.selected_song(), stage.song);
        assert_eq!(stage.difficulty, if n < 3 { Difficulty::Easy } else { Difficulty::Normal });
        let play = d.app.running().expect("running without a loading pause").0;
        assert_eq!((play.score.score, play.score.difficulty, play.score.no_fail), (last.1, stage.difficulty, false), "drop {n}");
        assert!(n == 0 || play.score.health > 99.0, "life carried over: {}", play.score.health);
        if n == 1 {
            d.bot_until(S * 12, |_| false);
            let before = d.app.running().unwrap().0.score.score;
            d.app.pause(&mut d.host);
            d.idle(S);
            assert_eq!(d.screen(), Screen::Paused);
            let p = &d.app.fe.profile;
            assert!(before > last.1 && p.tours[0].score == before && p.tours[0].cleared == 1, "a pause keeps the points so far");
            d.press(Act::Restart);
            assert_eq!(d.screen(), Screen::Paused, "one try");
            d.press(Act::Resume);
            assert_eq!(d.app.running().unwrap().0.score.score, before);
        }
        let frames = d.bot_until(S * 90, |d| cleared(d) > n);
        let run = d.app.fe.endless_run().unwrap();
        assert_eq!(run.cleared, n + 1, "after {frames} frames on {:?}", d.screen());
        assert!(run.score > last.1);
        last = (stage.song, run.score);
        let score = &d.app.running().unwrap().0.score;
        assert_eq!((score.miss, score.mine_hit), (0, 0), "the bot misses nothing across the change");
    }
    for _ in 0..S * 200 {
        if d.screen() != Screen::Playing {
            break;
        }
        d.idle(1);
    }
    assert_eq!(d.screen(), Screen::Tour);
    let run = d.app.fe.endless_run().unwrap().clone();
    assert!(run.over && run.new_best && run.cleared == 4 && run.score == last.1, "{run:?}");
    let p = &d.app.fe.profile;
    assert_eq!((p.tours.len(), p.tours[0].cleared, p.tours[0].score), (1, 4, last.1));
    assert!(p.records.is_empty() && p.practice.is_empty() && !p.tour_cleared(), "no song records, no tour reward");
    // The menu music is back under the totals.
    d.idle(S);
    let mut buf = vec![0.0; 2 * 48_000];
    d.host.deck.render(&mut buf);
    assert!(buf.iter().any(|v| v.abs() > 0.01), "silent page");
}

/// The same for one hand: the dominant one alone clears drops across a step
/// of the ramp, and the run's best is kept apart.
#[test]
fn an_endless_run_for_one_hand_chains_drops_too() {
    use pulsefire_core::modifier::Modifier;
    use pulsefire_game::profile::ENDLESS_ONE_HAND_KEY;
    let mut d = Driver::new(Profile::default());
    d.host.saved_profile = Some(String::new());
    d.idle(10);
    d.press(Act::Tour);
    d.press(Act::PrevTour);
    d.press(Act::Diff(Difficulty::Easy));
    d.press(Act::OneHandRuns);
    d.press(Act::StartTour);
    d.idle(1);
    let cleared = |d: &Driver| d.app.fe.endless_run().expect("endless run").cleared;
    for n in 0..4u32 {
        assert_eq!((d.screen(), cleared(&d)), (Screen::Playing, n));
        assert_eq!(d.app.running().unwrap().0.modifier(), Modifier::OneHand, "drop {n}");
        d.bot_until(S * 90, |d| cleared(d) > n);
    }
    let score = &d.app.running().unwrap().0.score;
    assert_eq!((cleared(&d), score.miss, score.mine_hit), (4, 0, 0));
    let best = &d.app.fe.profile.tours;
    assert_eq!((best.len(), best[0].songs.as_str(), best[0].cleared), (1, ENDLESS_ONE_HAND_KEY, 4));

    // Bank part of the fifth drop on the starting difficulty, even
    // though play has already stepped up to Normal.
    let banked = best[0].score;
    d.bot_until(S * 12, |d| d.app.running().unwrap().0.score.score > banked);
    let score = &d.app.running().unwrap().0.score;
    assert!(score.score > banked);
    let points = score.score;
    let hits = u64::from(score.perfect + score.great + score.good);
    let combo = score.max_combo;
    d.app.pause(&mut d.host);
    d.idle(S);
    assert_eq!(d.screen(), Screen::Paused);
    let saved = Profile::parse(d.host.saved_profile.as_deref().unwrap()).unwrap();
    let best = saved.tour_best(ENDLESS_ONE_HAND_KEY, Difficulty::Easy).unwrap();
    assert_eq!((best.cleared, best.score), (4, points));
    assert_eq!((saved.career.hits, saved.career.combo), (hits, combo));
    d.press(Act::QuitSong);
    d.idle(S);
    assert_eq!(d.screen(), Screen::Tour);
    let run = d.app.fe.endless_run().unwrap();
    assert!(run.over && run.one_hand);
    assert_eq!((run.cleared, run.score), (4, points));
    assert_eq!(d.app.fe.profile.career.hits, hits);
    assert!(d.host.replays.is_empty() && saved.records.is_empty() && saved.medals.is_empty());
}

/// Where the ramp stops two simulated players starting on Normal with the
/// whole setlist open. Prints the numbers behind `menu::endless`'s ramp.
#[test]
fn the_ramp_lets_a_steady_player_reach_expert_and_then_ends() {
    use pulsefire::harness::BotStyle;
    let run = |style: BotStyle, seed: u64| {
        let mut profile = Profile::default();
        for s in pulsefire_game::catalogue::songs().iter().filter(|s| !s.tutorial) {
            for difficulty in Difficulty::ALL {
                let r = pulsefire_game::profile::Record { difficulty, chart_hash: 0, score: 1, acc_bp: 9_600, grade: pulsefire_core::score::Grade::S, full_combo: false, no_fail: false, plays: 1, stars: 3, assist: false };
                profile.insert(s.id, r);
            }
        }
        let mut d = Driver::new(profile);
        d.host.day = 0; // No weekly pick: TOUR opens on the first page.
        d.silence();
        // The moment of the press picks the songs.
        d.idle(10 + seed as usize);
        d.press(Act::Tour);
        d.press(Act::PrevTour);
        d.press(Act::Diff(Difficulty::Normal));
        d.press(Act::StartTour);
        d.style = style;
        let mut life = Vec::new();
        while d.screen() == Screen::Playing && life.len() < 40 {
            let n = d.app.fe.endless_run().unwrap().cleared;
            d.bot_until(S * 120, |d| d.screen() != Screen::Playing || d.app.fe.endless_run().unwrap().cleared > n);
            life.push(d.app.running().map_or(0, |r| r.0.score.health as u32));
        }
        (d.app.fe.endless_run().unwrap().cleared, life)
    };
    let loose = |seed| BotStyle { jitter_ms: 30.0, jitter_max_ms: 90.0, aim_deg: 1.5, ..BotStyle::human(seed) };
    std::thread::scope(|s| {
        // Two threads: the machines this runs on are shared.
        let a = s.spawn(|| (1..=3).map(|k| run(BotStyle::human(k), k)).collect::<Vec<_>>());
        let b = s.spawn(|| (1..=3).map(|k| run(loose(k), k)).collect::<Vec<_>>());
        let (steady, loose) = (a.join().unwrap(), b.join().unwrap());
        for (name, v) in [("steady", &steady), ("loose", &loose)] {
            for (n, life) in v {
                println!("{name}: {n} drops, life after each {life:?}");
            }
        }
        // Expert starts at drop 7; the life bar shrinks from drop 10 on.
        assert!(steady.iter().all(|r| (9..40).contains(&r.0)), "steady: {steady:?}");
        let sum = |v: &[(u32, Vec<u32>)]| v.iter().map(|r| r.0).sum::<u32>();
        assert!(sum(&loose) < sum(&steady), "a looser player ends sooner");
    });
}


#[test]
fn seated_left_only_endless_rotates_drops_until_one_miss_ends_it() {
    use pulsefire::harness::RATE;
    use pulsefire_core::{chart::Hand, modifier::Modifier, score::ScoreState};
    use pulsefire_game::profile::{ENDLESS_ONE_HAND_KEY, SHELL_ENDLESS};
    use pulsefire_game::{progress, Key};

    let mut p = Profile::default();
    p.settings.set(Key::Seated, 1);
    p.settings.set(Key::DominantHand, 0);
    let mut d = Driver::new(p);
    d.seat_player(true);
    d.host.saved_profile = Some(String::new());
    // The scores below are the charts', without Overdrive.
    d.spends = false;
    d.idle(10);
    d.press(Act::Tour);
    d.press(Act::PrevTour);
    d.press(Act::Diff(Difficulty::Hard));
    d.press(Act::OneHandRuns);
    d.press(Act::StartTour);

    // Identify the drop from the chart actually loaded, independently of
    // the menu's shuffle. Each visit must advance that song's own cycle.
    let mut previous = vec![None; d.app.fe.songs.len()];
    let mut expected = ScoreState::new(Difficulty::Hard, false);
    let mut paused = false;
    for n in 0..=13 {
        let run = d.app.fe.endless_run().unwrap();
        assert_eq!(run.cleared, n);
        let i = d.app.fe.selected_song();
        let id = d.app.fe.songs[i].id;
        let tempo = pulsefire_audio::song::find(id).unwrap().tempo_map();
        let drops: Vec<_> = d.app.fe.sections(i).into_iter().filter(|s| s.label.starts_with("DROP")).collect();
        let play = d.app.running().unwrap().0;
        let first = play.judge.targets()[0].frame;
        let index = drops.iter().position(|s| (tempo.tick_to_frame(s.start_tick(), RATE)..tempo.tick_to_frame(s.end_tick(), RATE)).contains(&first)).unwrap();
        if let Some(last) = previous[i].replace(index) {
            assert_eq!(index, (last + 1) % drops.len(), "{id} after {n} drops");
        }
        let sc = &play.score;
        assert_eq!(play.modifier(), Modifier::OneHand);
        assert_eq!(sc.difficulty, if n < 3 { Difficulty::Hard } else { Difficulty::Expert });
        let cap = [100, 100, 100, 100, 100, 100, 88, 76, 64, 52, 40, 28, 16, 10][n as usize] as f32;
        assert_eq!((sc.health_cap, sc.health), (cap, expected.health.min(cap)));
        assert_eq!((sc.score, sc.combo, sc.multiplier()), (expected.score, expected.combo, expected.multiplier()));
        if n > 0 {
            assert!(sc.perfect_run());
            let profile = Profile::parse(d.host.saved_profile.as_deref().unwrap()).unwrap();
            assert_eq!(progress::shell_unlocked(&profile, SHELL_ENDLESS), n >= 10);
            assert_eq!(run.new_shell, n >= 10);
            let best = profile.tour_best(ENDLESS_ONE_HAND_KEY, Difficulty::Hard).unwrap();
            assert_eq!((best.cleared, best.score), (n, expected.score));
            assert_eq!(profile.career.hits, u64::from(expected.perfect));
        }
        if n == 13 {
            break;
        }
        expected = sc.clone();
        for outcome in play.judge.perfect_outcomes() {
            expected.apply(&outcome);
        }
        // Bank a partial drop while the cap is shrinking. Resuming the
        // beam must neither break combo nor count its head twice.
        if !paused && cap < 100.0 && !play.judge.holds().is_empty() {
            let hold = &play.judge.holds()[0];
            let mid = (hold.start + hold.release_ok) / 2;
            d.bot_until(S * 90, |d| d.app.running().unwrap().2 >= mid);
            let play = d.app.running().unwrap().0;
            assert!(play.judge.active_hold(Hand::Left).is_some());
            let points = play.score.score;
            d.app.pause(&mut d.host);
            d.held = [false; 2];
            d.idle(S);
            assert_eq!(d.screen(), Screen::Paused);
            let saved = Profile::parse(d.host.saved_profile.as_deref().unwrap()).unwrap();
            let best = saved.tour_best(ENDLESS_ONE_HAND_KEY, Difficulty::Hard).unwrap();
            assert_eq!((best.cleared, best.score), (n, points));
            d.press(Act::Resume);
            paused = true;
        }
        d.bot_until(S * 90, |d| d.screen() != Screen::Playing || d.app.fe.endless_run().unwrap().cleared > n);
        assert_eq!(d.screen(), Screen::Playing);
    }
    assert!(paused);
    // At the floor, stop shooting and inspect the fatal frame before
    // the fail sweep hands control back to the TOUR page.
    for _ in 0..S * 10 {
        if d.app.running().unwrap().0.score.failed {
            break;
        }
        d.idle(1);
    }
    let sc = &d.app.running().unwrap().0.score;
    assert_eq!((sc.failed, sc.miss, sc.health), (true, 1, 0.0));
    d.idle(S * 3);
    assert_eq!(d.screen(), Screen::Tour);
    let run = d.app.fe.endless_run().unwrap();
    assert!(run.over && run.one_hand && run.new_shell);
    assert_eq!(run.cleared, 13);
}
