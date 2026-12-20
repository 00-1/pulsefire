//! TOUR (GAME_DESIGN §7): about four songs back to back on one difficulty,
//! health on, no RETRY; one failed song ends it, and the tour keeps a best
//! (songs cleared, then total score). The bot gate plays songs one at a
//! time, so it never reached this. Here the real front end runs the tour:
//! the bot points at the buttons and pulls the trigger, each song is
//! started from the menu's own `StartSong` command with the menu's
//! modifier, played by a bot, and handed back as the app does
//! (`RunResult::from_score`, then the modifier).

use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::chart::{Chart, Difficulty};
use pulsefire_core::geom::{Ray, Vec3};
use pulsefire_core::judge::Arena;
use pulsefire_core::modifier::Modifier;
use pulsefire_core::score::Grade;
use pulsefire_game::catalogue::songs;
use pulsefire_game::menu::tour::tours;
use pulsefire_game::profile::TOUR_ONE_HAND_PREFIX;
use pulsefire_game::ui::ButtonLook;
use pulsefire_game::{progress, Act, Command, FrontEnd, MenuInput, Profile, RunResult, Screen};
use pulsefire_sim::{play_run, Bot, RunRules};

const RATE: u32 = 48_000;
const HEAD: Vec3 = Vec3 { x: 0.0, y: 1.6, z: 0.0 };

/// The front end as the app drives it, with a hand that presses buttons.
struct Menu {
    fe: FrontEnd,
    t: f64,
    cmds: Vec<Command>,
}

impl Menu {
    fn frame(&mut self, input: MenuInput) {
        self.t += 1.0 / 90.0;
        self.fe.update(self.t, HEAD, 0.0, &input, &mut self.cmds);
    }

    fn has(&self, act: Act) -> bool {
        self.fe.layout().find(act).is_some()
    }

    fn lit(&self, act: Act) -> bool {
        let l = self.fe.layout();
        l.find(act).is_some_and(|i| l.buttons[i].look == ButtonLook::Selected)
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

    /// The songs the menu asked the host to start since the last call.
    fn started(&mut self) -> Vec<(usize, Difficulty, bool, u32, Option<u8>)> {
        let cmds = std::mem::take(&mut self.cmds);
        cmds.iter()
            .filter_map(|c| match *c {
                Command::StartSong { song, difficulty, no_fail, speed_pct, section } => Some((song, difficulty, no_fail, speed_pct, section)),
                _ => None,
            })
            .collect()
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

/// A player who has cleared every song on Hard: every song and every
/// tour is open, Expert included.
fn veteran(charts: &[Option<[Chart; 4]>]) -> Menu {
    let info = songs();
    let mut profile = Profile { tutorial_done: true, ..Profile::default() };
    for (i, c) in charts.iter().enumerate() {
        let Some(c) = c else { continue };
        let d = Difficulty::Hard;
        let p = play_run(&c[d as usize], Bot::PERFECT, RATE, 90, 6, Arena::default(), RunRules::FAIL_ON);
        progress::record_result(&mut profile, &info, &RunResult::from_score(i, d, 0, &p.score, RATE));
    }
    let mut m = Menu { fe: FrontEnd::new(profile, info), t: 0.0, cmds: Vec::new() };
    m.frame(MenuInput::default());
    m
}

/// What one tour run did: the songs it started and each one's result.
struct Toured {
    started: Vec<usize>,
    results: Vec<RunResult>,
}

/// From the title, open tour `tour`, pick `d` (and 1 HAND), and let `bot`
/// play it to its end through the menu.
fn play_tour(m: &mut Menu, charts: &[Option<[Chart; 4]>], tour: usize, d: Difficulty, one_hand: bool, bot: Bot) -> Toured {
    let tag = format!("tour {tour} {d:?} 1 HAND {one_hand} seed {}", bot.seed);
    m.click(Act::Tour);
    assert_eq!(m.fe.screen(), Screen::Tour, "{tag}");
    // The screen opens on the tour shown last; page to the one wanted.
    let title = format!("TOUR {}", tour + 1);
    for _ in 0..=tours(&songs()).len() {
        if m.fe.layout().labels.iter().any(|l| l.text == title) {
            break;
        }
        m.click(Act::NextTour);
    }
    m.click(Act::Diff(d));
    // The 1 HAND button is lit while tours are for one hand.
    if m.lit(Act::OneHandRuns) != one_hand {
        m.click(Act::OneHandRuns);
    }
    assert_eq!(m.lit(Act::OneHandRuns), one_hand, "{tag}");
    m.started();
    m.click(Act::StartTour);
    let run = m.fe.tour_run().expect("PLAY starts a tour").clone();
    assert_eq!((run.tour, run.difficulty, run.one_hand), (tour, d, one_hand), "{tag}");
    assert_eq!(run.songs, tours(&songs())[tour], "{tag}");
    let mut out = Toured { started: Vec::new(), results: Vec::new() };
    loop {
        let start = m.started();
        assert_eq!(start.len(), 1, "{tag}: one song at a time, {start:?}");
        let (song, diff, no_fail, speed, section) = start[0];
        // Health on, full tempo, the whole song, on the tour's difficulty.
        assert_eq!((diff, no_fail, speed, section), (d, false, 100, None), "{tag}");
        let modifier = m.fe.run_modifier();
        assert_eq!(modifier == Modifier::OneHand, one_hand, "{tag}: {modifier:?}");
        out.started.push(song);
        let chart = &charts[song].as_ref().expect("no tutorial in a tour")[d as usize];
        let hand = m.fe.profile.settings.dominant_hand();
        let chart = if one_hand { chart.one_handed(hand) } else { chart.clone() };
        let p = play_run(&chart, bot, RATE, 90, 6, Arena::default(), RunRules { no_fail: false, modifier });
        let mut r = RunResult::from_score(song, d, 0, &p.score, RATE);
        r.modifier = modifier;
        out.results.push(r.clone());
        let mut cmds = Vec::new();
        m.fe.song_finished(r, &mut cmds);
        m.cmds.extend(cmds);
        assert_eq!(m.fe.screen(), Screen::Results, "{tag}");
        m.frame(MenuInput::default());
        // No RETRY inside a tour: NEXT while songs are left, else TOUR.
        assert!(!m.has(Act::Retry), "{tag}: RETRY offered");
        if !m.has(Act::NextTourSong) {
            break;
        }
        m.click(Act::NextTourSong);
    }
    m.click(Act::EndTour);
    assert_eq!(m.fe.screen(), Screen::Tour, "{tag}");
    m.click(Act::Back);
    out
}

fn key(tour: usize, one_hand: bool) -> String {
    let info = songs();
    let ids: Vec<&str> = tours(&info)[tour].iter().map(|&i| info[i].id).collect();
    format!("{}{}", if one_hand { TOUR_ONE_HAND_PREFIX } else { "" }, ids.join(","))
}

/// A perfect player clears every tour on every difficulty, two-handed
/// and with 1 HAND: the songs come in the tour's order, each one S+ with
/// health on, the tour ends after its last song with every song cleared,
/// and its best holds them all and the sum of their scores. Each song
/// also keeps its own record, and the first full tour opens the tracer.
#[test]
fn perfect_bot_clears_every_tour_through_the_menu() {
    let charts = charts();
    let mut m = veteran(&charts);
    let all = tours(&songs());
    assert!(all.len() >= 2 && all.iter().all(|t| t.len() >= 4), "{all:?}");
    assert!(!m.fe.profile.tour_cleared());
    for (t, list) in all.iter().enumerate() {
        for d in Difficulty::ALL {
            for one_hand in [false, true] {
                let tag = format!("tour {t} {d:?} 1 HAND {one_hand}");
                let r = play_tour(&mut m, &charts, t, d, one_hand, Bot::PERFECT);
                assert_eq!(&r.started, list, "{tag}");
                assert!(r.results.iter().all(|x| x.perfect_run && x.grade == Grade::SPlus), "{tag}");
                let run = m.fe.tour_run().unwrap();
                assert!(run.over && run.new_best, "{tag}");
                assert_eq!(run.cleared() as usize, list.len(), "{tag}");
                let sum: u64 = r.results.iter().map(|x| x.score).sum();
                assert_eq!(run.score(), sum, "{tag}");
                let best = m.fe.profile.tour_best(&key(t, one_hand), d).unwrap_or_else(|| panic!("{tag}: no best"));
                assert_eq!((best.cleared as usize, best.score, best.assist), (list.len(), sum, false), "{tag}");
                for &s in list {
                    let rec = m.fe.profile.record(songs()[s].id, d);
                    assert!(one_hand || rec.is_some_and(|x| x.grade == Grade::SPlus), "{tag}: song {s} kept no record");
                }
                assert!(m.fe.profile.tour_cleared(), "{tag}");
            }
        }
    }
}

/// Players who fail: a tour ends on the first song failed and starts no
/// more, its numbers count the songs before it, and a best is kept only
/// with a song cleared, never replacing a better one (the good bot plays
/// each tour twice: the same run again is not a new best). A perfect run
/// then takes the best over. The novice fails the first Expert song, so
/// its Expert tours end at once and keep nothing. Measured: the good bot
/// (about 90 % on Hard) clears every Easy to Hard tour and fails the
/// first or second Expert song; the novice fails the first song of
/// every tour.
#[test]
fn a_failed_song_ends_the_tour_and_the_best_is_kept() {
    let charts = charts();
    let mut m = veteran(&charts);
    let all = tours(&songs());
    let mut ended_early = 0;
    for (t, list) in all.iter().enumerate() {
        for d in Difficulty::ALL {
            let mut best: Option<(u32, u64)> = None;
            for bot in [Bot::GOOD, Bot::NOVICE, Bot::GOOD, Bot::PERFECT] {
                let tag = format!("tour {t} {d:?} seed {}", bot.seed);
                let r = play_tour(&mut m, &charts, t, d, false, bot);
                assert_eq!(r.started, list[..r.started.len()], "{tag}: out of order");
                let first_fail = r.results.iter().position(|x| x.grade == Grade::F);
                match first_fail {
                    Some(k) => {
                        assert_eq!(r.results.len(), k + 1, "{tag}: a song started after a fail");
                        ended_early += usize::from(k + 1 < list.len());
                    }
                    None => assert_eq!(r.results.len(), list.len(), "{tag}: ended with no fail"),
                }
                let run = m.fe.tour_run().unwrap();
                let cleared = first_fail.unwrap_or(list.len()) as u32;
                let score: u64 = r.results.iter().map(|x| x.score).sum();
                assert_eq!((run.cleared(), run.score()), (cleared, score), "{tag}");
                let this = (cleared > 0).then_some((cleared, score));
                let better = this > best;
                assert_eq!(run.new_best, better, "{tag}: {this:?} against {best:?}");
                if better {
                    best = this;
                }
                let kept = m.fe.profile.tour_best(&key(t, false), d).map(|b| (b.cleared, b.score));
                assert_eq!(kept, best, "{tag}");
                if bot.seed == Bot::NOVICE.seed && d == Difficulty::Expert {
                    assert_eq!(r.results.len(), 1, "{tag}: the novice cleared an Expert song");
                }
            }
            assert_eq!(best.map(|b| b.0 as usize), Some(list.len()), "tour {t} {d:?}: the perfect run did not take the best");
        }
    }
    assert!(ended_early > 0, "no tour ended before its last song");
}
