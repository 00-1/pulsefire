//! DAILY (GAME_DESIGN §7): one song and modifier a day, picked from the
//! songs the player has unlocked. A plain clear on any difficulty, full
//! tempo, with the day's modifier, completes the day; days completed in a
//! row make a streak, and a missed day ends it. The menu's unit tests hand
//! it made-up results. Here a bot plays every day for real: it presses
//! DAILY and PLAY on the real front end, plays the song the menu starts
//! on the chart the modifier makes (as `songbank::run_chart` does), and
//! hands the result back as the app does.

use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::chart::{Chart, Difficulty};
use pulsefire_core::geom::{Ray, Vec3};
use pulsefire_core::judge::Arena;
use pulsefire_core::modifier::Modifier;
use pulsefire_core::score::Grade;
use pulsefire_game::catalogue::songs;
use pulsefire_game::profile::Key;
use pulsefire_game::progress::Progress;
use pulsefire_game::{progress, Act, Command, FrontEnd, MenuInput, Profile, RunResult, Screen};
use pulsefire_sim::{play_run, Bot, RunRules};

const RATE: u32 = 48_000;
const HEAD: Vec3 = Vec3 { x: 0.0, y: 1.6, z: 0.0 };
/// A date after DAILY was released (`menu::daily::FIRST_DAY` is 20 800).
const DAY0: u32 = 20_900;

/// The front end as the app drives it, with a hand that presses buttons.
struct Menu {
    fe: FrontEnd,
    t: f64,
    cmds: Vec<Command>,
}

impl Menu {
    fn new(profile: Profile) -> Menu {
        let mut m = Menu { fe: FrontEnd::new(profile, songs()), t: 0.0, cmds: Vec::new() };
        m.frame(MenuInput::default());
        m
    }

    fn frame(&mut self, input: MenuInput) {
        self.t += 1.0 / 90.0;
        self.fe.update(self.t, HEAD, 0.0, &input, &mut self.cmds);
    }

    fn has(&self, act: Act) -> bool {
        self.fe.layout().find(act).is_some()
    }

    /// Point the right hand at `act` and pull the trigger.
    fn click(&mut self, act: Act) {
        self.frame(MenuInput::default());
        let l = self.fe.layout();
        let b = &l.buttons[l.find(act).unwrap_or_else(|| panic!("{act:?} not on {:?}", self.fe.screen()))];
        let origin = HEAD + Vec3 { x: 0.2, y: -0.3, z: 0.0 };
        let ray = Ray { origin, dir: self.fe.pose().to_world(Vec3 { x: b.rect.x, y: b.rect.y, z: 0.0 }) - origin };
        self.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
        self.frame(MenuInput { rays: [None, Some(ray)], trigger_down: [false, true], trigger_held: [false, true], ..Default::default() });
        self.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
    }

    /// The one song the menu asked the host to start since the last call.
    fn started(&mut self) -> (usize, Difficulty, bool, u32, Option<u8>) {
        let cmds = std::mem::take(&mut self.cmds);
        let s: Vec<_> = cmds
            .iter()
            .filter_map(|c| match *c {
                Command::StartSong { song, difficulty, no_fail, speed_pct, section } => Some((song, difficulty, no_fail, speed_pct, section)),
                _ => None,
            })
            .collect();
        assert_eq!(s.len(), 1, "one song started: {s:?}");
        s[0]
    }
}

/// Every song's chart per difficulty, as [`Difficulty::ALL`], by catalogue
/// index (None for the tutorial).
fn charts() -> Vec<Option<[Chart; 4]>> {
    CATALOGUE
        .iter()
        .map(|spec| {
            let song = (!spec.tutorial).then(|| Song::generate(*spec))?;
            Some(Difficulty::ALL.map(|d| pulsefire_game::authored::chart(&song, d).chart))
        })
        .collect()
}

/// What one try at the day did.
struct Try {
    result: RunResult,
    progress: Progress,
}

/// Play the song the menu just started, with `bot`, and hand it back.
fn play_started(m: &mut Menu, charts: &[Option<[Chart; 4]>], bot: Bot, tag: &str) -> Try {
    let (song, d, no_fail, speed, section) = m.started();
    // Health on, full tempo, the whole song.
    assert_eq!((no_fail, speed, section), (false, 100, None), "{tag}");
    let modifier = m.fe.run_modifier();
    let chart = &charts[song].as_ref().expect("no tutorial on a DAILY")[d as usize];
    let chart = match modifier {
        Modifier::Mirror => chart.mirrored(),
        Modifier::OneHand => chart.one_handed(m.fe.profile.settings.dominant_hand()),
        _ => chart.clone(),
    };
    let p = play_run(&chart, bot, RATE, 90, 6, Arena::default(), RunRules { no_fail, modifier });
    let mut r = RunResult::from_score(song, d, 0, &p.score, RATE);
    r.modifier = modifier;
    let mut cmds = Vec::new();
    m.fe.song_finished(r.clone(), &mut cmds);
    m.cmds.extend(cmds);
    assert_eq!(m.fe.screen(), Screen::Results, "{tag}");
    m.frame(MenuInput::default());
    let progress = m.fe.result().expect("results after a song").1.clone();
    Try { result: r, progress }
}

/// One date: the host sets the day, the player presses DAILY then PLAY,
/// and RETRY up to `tries` times until the day is done. Checks that the
/// menu starts the day's song with the day's challenge and that only a
/// clear completes the day, once. Ends back on the title.
fn play_day(m: &mut Menu, charts: &[Option<[Chart; 4]>], day: u32, bot: Bot, tries: usize) -> Vec<Try> {
    let tag = format!("day {} seed {}", day - DAY0, bot.seed);
    m.fe.set_day(day);
    m.frame(MenuInput::default());
    let pick = m.fe.profile.daily.clone().unwrap_or_else(|| panic!("{tag}: no DAILY"));
    assert_eq!(pick.day, day, "{tag}");
    assert!(!pick.done, "{tag}: a new day starts undone");
    assert!(m.has(Act::Daily), "{tag}: no DAILY on the title");
    let info = songs();
    let song = info.iter().position(|s| s.id == pick.song).unwrap();
    assert!(!info[song].tutorial && progress::song_unlocked(&m.fe.profile, &info[song]), "{tag}: {} is not open", pick.song);
    let challenge = if m.fe.profile.settings.flag(Key::OneHand) { Modifier::OneHand } else { pick.modifier };
    m.click(Act::Daily);
    assert_eq!(m.fe.screen(), Screen::SongSelect, "{tag}");
    assert_eq!((m.fe.selected_song(), m.fe.chosen_modifier()), (song, challenge), "{tag}");
    let d = m.fe.chosen_difficulty();
    assert!(progress::difficulty_unlocked(&m.fe.profile, &info[song], d), "{tag}: DAILY offers a locked {d:?}");
    m.cmds.clear();
    m.click(Act::Start);
    let streak = pick.streak;
    let mut out: Vec<Try> = Vec::new();
    loop {
        let x = play_started(m, charts, bot, &tag);
        assert_eq!((x.result.song, x.result.difficulty, x.result.modifier), (song, d, challenge), "{tag}");
        let first_clear = x.result.cleared() && !out.iter().any(|t| t.result.cleared());
        let expect = first_clear.then_some(streak + 1);
        assert_eq!(x.progress.daily, expect, "{tag}: try {} grade {:?}", out.len() + 1, x.result.grade);
        let now = m.fe.profile.daily.clone().unwrap();
        assert_eq!((now.day, now.done, now.streak), (day, x.result.cleared(), streak + u32::from(x.result.cleared())), "{tag}");
        assert!(now.best >= now.streak, "{tag}");
        out.push(x);
        if now.done || out.len() == tries {
            break;
        }
        m.click(Act::Retry);
    }
    m.click(Act::ToSongSelect);
    m.click(Act::Back);
    assert_eq!(m.fe.screen(), Screen::Title, "{tag}");
    out
}

fn new_player() -> Menu {
    Menu::new(Profile { tutorial_done: true, ..Profile::default() })
}

/// A perfect player who comes back every day: from a new profile, every
/// day offers an open song on an open difficulty with the day's
/// modifier, the one try clears it and the streak grows by one, with the
/// best beside it. The pool grows with the songs unlocked on the way,
/// every modifier comes up, and each modifier's first clear of a chart
/// gives its medal. Then the player turns 1 HAND on in settings: every
/// day becomes a 1 HAND day on the one-handed chart and the streak goes
/// on. A missed day then starts it again from nothing, keeping the best.
/// A player who only plays DAILY still climbs: the first day is Easy,
/// and once a chart is mastered (an S, every star) the offers step up.
#[test]
fn a_perfect_player_keeps_the_daily_streak_every_day() {
    let charts = charts();
    let mut m = new_player();
    let open_at_start = songs().iter().filter(|s| !s.tutorial && progress::song_unlocked(&m.fe.profile, s)).count();
    let (mut seen_songs, mut seen_mods, mut medals, mut levels) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let days = 40;
    for n in 0..days {
        let tries = play_day(&mut m, &charts, DAY0 + n, Bot::PERFECT, 1);
        let x = &tries[0];
        let tag = format!("day {n}");
        assert!(x.result.perfect_run && x.result.grade == Grade::SPlus, "{tag}");
        let daily = m.fe.profile.daily.clone().unwrap();
        assert_eq!((daily.done, daily.streak, daily.best), (true, n + 1, n + 1), "{tag}");
        if !seen_songs.contains(&x.result.song) {
            seen_songs.push(x.result.song);
        }
        levels.push(x.result.difficulty);
        if !seen_mods.contains(&x.result.modifier) {
            seen_mods.push(x.result.modifier);
        }
        if let Some(md) = x.progress.medal {
            assert_eq!(md, x.result.modifier, "{tag}");
            medals.push(md);
        }
    }
    assert!(seen_songs.len() > open_at_start, "the pool never grew: {seen_songs:?}, {open_at_start} open at the start");
    assert_eq!(seen_mods.len(), Modifier::ALL.len(), "{seen_mods:?}");
    assert_eq!(levels[0], Difficulty::Easy, "a new player starts on Easy");
    assert!(levels.contains(&Difficulty::Normal) && levels.contains(&Difficulty::Hard), "DAILY never climbed: {levels:?}");
    for md in Modifier::MEDALS {
        assert!(medals.contains(&md), "no {md:?} medal in {days} days: {medals:?}");
    }
    // 1 HAND turned on: every day is a 1 HAND day and the streak goes on.
    m.fe.profile.settings.set(Key::OneHand, 1);
    for n in days..days + 10 {
        let tries = play_day(&mut m, &charts, DAY0 + n, Bot::PERFECT, 1);
        assert_eq!(tries[0].result.modifier, Modifier::OneHand, "day {n}");
        assert!(tries[0].result.perfect_run, "day {n}");
        assert_eq!(m.fe.profile.daily.as_ref().map(|d| d.streak), Some(n + 1), "day {n}");
    }
    // A day missed: the streak starts again, the best stays.
    play_day(&mut m, &charts, DAY0 + days + 11, Bot::PERFECT, 1);
    let d = m.fe.profile.daily.clone().unwrap();
    assert_eq!((d.streak, d.best), (1, days + 10));
}

/// Players who miss: a failed try leaves the day open and the streak as
/// it was, a RETRY with the same song, difficulty and modifier can still
/// complete it, a clear completes it once, and a day left open ends the
/// streak the next day while the best stays. The good and novice bots
/// take over a profile a perfect player built up over 20 days, with up to
/// two tries a day (the printout, `--nocapture`, lists each day).
/// Measured, not enforced: DAILY offers Normal and Hard, as the
/// profile's clears are the perfect player's S+ runs. The good bot (about
/// 90 %) keeps 18 of 20 days; the novice, on a profile far above its
/// level, keeps none, and RETRY rescued no day.
#[test]
fn a_failed_day_stays_open_and_a_day_left_open_ends_the_streak() {
    let charts = charts();
    let mut m = new_player();
    for n in 0..20 {
        play_day(&mut m, &charts, DAY0 + n, Bot::PERFECT, 1);
    }
    let mut day = DAY0 + 20;
    let mut failed_days = 0;
    let mut retried_clears = 0;
    for bot in [Bot::GOOD, Bot::NOVICE] {
        let mut kept = 0;
        for k in 0..20u64 {
            let bot = Bot { seed: bot.seed + 100 * k, ..bot };
            let before = m.fe.profile.daily.clone().unwrap();
            let tries = play_day(&mut m, &charts, day, bot, 2);
            let after = m.fe.profile.daily.clone().unwrap();
            let tag = format!("day {} seed {}", day - DAY0, bot.seed);
            // Yesterday was done (it carries) or not (it is gone).
            let carried = if before.done { before.streak } else { 0 };
            let x = tries.last().unwrap();
            if after.done {
                assert!(x.result.cleared(), "{tag}");
                assert_eq!(after.streak, carried + 1, "{tag}");
                retried_clears += usize::from(tries.len() > 1);
                kept += 1;
            } else {
                assert!(tries.iter().all(|t| !t.result.cleared()), "{tag}");
                assert_eq!(after.streak, carried, "{tag}: a failed day moved the streak");
                failed_days += 1;
            }
            assert_eq!(after.best, before.best.max(after.streak), "{tag}");
            println!("{tag}: {:?} {:?} {:?}, tries {:?}, streak {}", songs()[x.result.song].id, x.result.difficulty, x.result.modifier, tries.iter().map(|t| t.result.grade).collect::<Vec<_>>(), after.streak);
            day += 1;
        }
        println!("seed {}: {kept} of 20 days kept", bot.seed);
    }
    println!("{failed_days} days left open, {retried_clears} cleared on the RETRY");
    assert!(failed_days > 0, "no bot ever left a day open");
    // A missed date after an open day: still nothing, the best stays.
    let best = m.fe.profile.daily.as_ref().unwrap().best;
    assert!(best >= 20, "the perfect player's 20 days are the best");
    m.fe.set_day(day + 3);
    assert_eq!(m.fe.profile.daily.as_ref().map(|d| (d.done, d.streak, d.best)), Some((false, 0, best)));
}
