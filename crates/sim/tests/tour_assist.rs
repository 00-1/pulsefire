//! TOUR with AIM ASSIST (GAME_DESIGN §7 Accessibility), through the real
//! menu. `tour.rs` plays tours without assist and `assist.rs` plays single
//! songs with it; no bot had played an assisted tour. The tour keeps the
//! flag of its songs, so an assisted best is shown with "AA", opens neither
//! the MINT tracer nor the HELIX blaster, is replaced by a plain run that
//! clears as many songs, and never replaces a plain best itself.

use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::chart::{Chart, Difficulty};
use pulsefire_core::geom::{Ray, Vec3};
use pulsefire_core::judge::Arena;
use pulsefire_core::score::Grade;
use pulsefire_game::catalogue::songs;
use pulsefire_game::menu::tour::tours;
use pulsefire_game::profile::{Key, BLASTER_TOUR, BLASTER_TOUR_LEAST, TRACER_TOUR};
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

    fn label(&self, text: &str) -> bool {
        self.fe.layout().labels.iter().any(|l| l.text == text)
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

    fn mint(&self) -> bool {
        progress::tracer_unlocked(&self.fe.profile, TRACER_TOUR)
    }

    fn helix(&self) -> bool {
        progress::blaster_unlocked(&self.fe.profile, BLASTER_TOUR)
    }
}

/// Every song's chart per difficulty, by catalogue index (None for the
/// tutorial).
fn charts() -> Vec<Option<[Chart; 4]>> {
    CATALOGUE
        .iter()
        .map(|spec| {
            let song = (!spec.tutorial).then(|| Song::generate(*spec))?;
            Some(Difficulty::ALL.map(|d| pulsefire_game::authored::chart(&song, d).chart))
        })
        .collect()
}

/// A player who has cleared every song on Hard without assist: every tour
/// is open, Expert included, and no tour has been played yet.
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

/// One tour run: whether it was over before its last song (a fail), the
/// sum of its scores, and whether the menu called it a new best.
struct Toured {
    cleared: usize,
    score: u64,
    new_best: bool,
}

/// Open tour `tour` on `d` (two-handed) and let `bot` play it through the
/// menu, with aim assist as the settings hold it, as the app reads it
/// into the judge's arena and the result. Ends on the tour page.
fn play_tour(m: &mut Menu, charts: &[Option<[Chart; 4]>], tour: usize, d: Difficulty, bot: Bot) -> Toured {
    let assist = m.fe.profile.settings.flag(Key::Assist);
    let tag = format!("tour {tour} {d:?} assist {assist} seed {}", bot.seed);
    if m.fe.screen() != Screen::Tour {
        m.click(Act::Tour);
    }
    assert_eq!(m.fe.screen(), Screen::Tour, "{tag}");
    let title = format!("TOUR {}", tour + 1);
    for _ in 0..=tours(&songs()).len() + 1 {
        if m.label(&title) {
            break;
        }
        m.click(Act::NextTour);
    }
    assert!(m.label(&title), "{tag}: no page");
    m.click(Act::Diff(d));
    m.started();
    m.click(Act::StartTour);
    assert!(m.fe.tour_run().is_some(), "{tag}: PLAY started no tour");
    let arena = Arena { assist, ..Arena::default() };
    let mut results = Vec::new();
    loop {
        let start = m.started();
        assert_eq!(start.len(), 1, "{tag}: one song at a time, {start:?}");
        let (song, diff, no_fail, speed, section) = start[0];
        assert_eq!((diff, no_fail, speed, section), (d, false, 100, None), "{tag}");
        let chart = &charts[song].as_ref().expect("no tutorial in a tour")[d as usize];
        let p = play_run(chart, bot, RATE, 90, 6, arena, RunRules { no_fail: false, modifier: m.fe.run_modifier() });
        let r = RunResult { assist, modifier: m.fe.run_modifier(), ..RunResult::from_score(song, d, 0, &p.score, RATE) };
        results.push(r.clone());
        let mut cmds = Vec::new();
        m.fe.song_finished(r, &mut cmds);
        m.cmds.extend(cmds);
        m.frame(MenuInput::default());
        if !m.has(Act::NextTourSong) {
            break;
        }
        m.click(Act::NextTourSong);
    }
    let run = m.fe.tour_run().unwrap().clone();
    assert!(run.over, "{tag}");
    let cleared = results.iter().take_while(|r| r.grade != Grade::F).count();
    let score = results.iter().map(|r| r.score).sum();
    assert_eq!((run.cleared() as usize, run.score()), (cleared, score), "{tag}");
    m.click(Act::EndTour);
    assert_eq!(m.fe.screen(), Screen::Tour, "{tag}");
    Toured { cleared, score, new_best: run.new_best }
}

fn key(tour: usize) -> String {
    let info = songs();
    tours(&info)[tour].iter().map(|&i| info[i].id).collect::<Vec<_>>().join(",")
}

/// The perfect bot plays every tour on every difficulty with assist on:
/// every song is S+, every best is kept with its flag and shown "AA",
/// and nothing a tour opens is opened. Then without assist: the good bot
/// (about 90 %) takes over each assisted best exactly when it clears as
/// many songs, a plain perfect run takes over what is left, MINT opens
/// with the first plain tour and HELIX with the first plain one on Hard,
/// and a later perfect assisted run never takes a plain best back.
/// Measured, not enforced: which plain Expert tours the good bot fails.
#[test]
fn an_assisted_tour_is_flagged_and_gives_way_to_a_plain_one() {
    let charts = charts();
    let mut m = veteran(&charts);
    let all = tours(&songs());
    let hard_before: Vec<_> = songs().iter().map(|s| m.fe.profile.record(s.id, Difficulty::Hard).cloned()).collect();

    m.fe.profile.settings.set(Key::Assist, 1);
    for d in Difficulty::ALL {
        for (t, list) in all.iter().enumerate() {
            let tag = format!("assisted tour {t} {d:?}");
            let r = play_tour(&mut m, &charts, t, d, Bot::PERFECT);
            assert!(r.new_best && r.cleared == list.len(), "{tag}: cleared {}", r.cleared);
            let best = m.fe.profile.tour_best(&key(t), d).unwrap_or_else(|| panic!("{tag}: no best"));
            assert_eq!((best.cleared as usize, best.score, best.assist), (list.len(), r.score, true), "{tag}");
            assert!(m.label(&format!("{0}/{0} AA", list.len())), "{tag}: the page does not show the best as assisted");
            assert!(!m.mint() && !m.helix() && !m.fe.profile.tour_cleared(), "{tag}: an assisted tour opened a reward");
            // Each song's record is flagged too, and the plain Hard ones
            // from before keep their result (only the play count grows).
            for &s in list {
                let rec = m.fe.profile.record(songs()[s].id, d).unwrap_or_else(|| panic!("{tag}: song {s} kept no record"));
                if d == Difficulty::Hard {
                    let was = hard_before[s].as_ref().unwrap();
                    let kept = |r: &pulsefire_game::profile::Record| (r.score, r.grade, r.stars, r.full_combo, r.assist);
                    assert_eq!(kept(rec), kept(was), "{tag}: an assisted run replaced a plain Hard record");
                } else {
                    assert!(rec.assist && rec.stars == 1 && !rec.full_combo, "{tag}: song {s}: {rec:?}");
                }
            }
            // The same assisted run again is not a new best.
            assert!(!play_tour(&mut m, &charts, t, d, Bot::PERFECT).new_best, "{tag}: the same run was a new best");
        }
    }

    m.fe.profile.settings.set(Key::Assist, 0);
    let mut good_failed = Vec::new();
    for d in Difficulty::ALL {
        for (t, list) in all.iter().enumerate() {
            let tag = format!("plain tour {t} {d:?}");
            let good = play_tour(&mut m, &charts, t, d, Bot::GOOD);
            let full = good.cleared == list.len();
            // Assisted and full: only a plain run clearing as many songs
            // replaces it, whatever the points.
            assert_eq!(good.new_best, full, "{tag}: good bot cleared {} of {}", good.cleared, list.len());
            if !full {
                good_failed.push((t, d, good.cleared));
                assert!(m.fe.profile.tour_best(&key(t), d).unwrap().assist, "{tag}: a shorter plain run replaced the assisted best");
            }
            let perfect = play_tour(&mut m, &charts, t, d, Bot::PERFECT);
            assert_eq!(perfect.new_best, !full || perfect.score > good.score, "{tag}");
            let best = m.fe.profile.tour_best(&key(t), d).unwrap();
            assert_eq!((best.cleared as usize, best.score, best.assist), (list.len(), perfect.score.max(if full { good.score } else { 0 }), false), "{tag}");
            assert!(m.label(&format!("{0}/{0}", list.len())) && m.fe.profile.tour_cleared() && m.mint(), "{tag}: a plain tour opened no MINT");
            assert_eq!(m.helix(), d >= BLASTER_TOUR_LEAST, "{tag}: HELIX");
            // Assist on again: the best perfect run with assist scores
            // less (no bullseyes, GAME_DESIGN §3) and never takes it back.
            m.fe.profile.settings.set(Key::Assist, 1);
            assert!(!play_tour(&mut m, &charts, t, d, Bot::PERFECT).new_best, "{tag}: an assisted run replaced a plain best");
            assert!(!m.fe.profile.tour_best(&key(t), d).unwrap().assist, "{tag}");
            m.fe.profile.settings.set(Key::Assist, 0);
        }
    }
    println!("good bot without assist failed (tour, difficulty, songs cleared): {good_failed:?}");
}
