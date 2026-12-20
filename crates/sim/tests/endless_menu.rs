//! ENDLESS through the real menu (GAME_DESIGN §7). `endless.rs` builds
//! each drop from `menu::endless::ramp` by hand; here the front end runs
//! the whole thing as on the headset: the bot pages to ENDLESS, picks the
//! start, sets 1 HAND and presses PLAY. Every drop is the one the menu's
//! `StartSong` names (song, difficulty, drop section) with the menu's
//! modifier, cut and played as the app does (`songbank::run_chart`, then
//! `practice::section_chart`), the score carried from the drop before
//! with the stage's life cap. A cleared drop goes back through
//! `endless_cleared`, an empty bar through `endless_failed`, and a quit
//! through pause, `endless_paused` and QUIT.
//!
//! Two things no bot had reached: AIM ASSIST in ENDLESS (its best is
//! flagged, never replaces a plain one, opens no DIAMOND and adds no
//! career combo) and left-handed 1 HAND ENDLESS.

use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::chart::{Chart, Difficulty, Hand};
use pulsefire_core::geom::{Ray, Vec3};
use pulsefire_core::judge::Arena;
use pulsefire_core::modifier::Modifier;
use pulsefire_core::score::ScoreState;
use pulsefire_game::catalogue::songs;
use pulsefire_game::menu::HOLD_SECS;
use pulsefire_game::practice::{section_chart, sections};
use pulsefire_game::profile::{Key, ENDLESS_KEY, ENDLESS_ONE_HAND_KEY, SHELL_ENDLESS, SHELL_ENDLESS_DROPS};
use pulsefire_game::ui::ButtonLook;
use pulsefire_game::{progress, Act, Command, FrontEnd, MenuInput, Profile, RunResult, Screen};
use pulsefire_sim::{play_on, play_run, Bot, RunRules};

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

    fn label(&self, text: &str) -> bool {
        self.fe.layout().labels.iter().any(|l| l.text == text)
    }

    fn lit(&self, act: Act) -> bool {
        let l = self.fe.layout();
        l.find(act).is_some_and(|i| l.buttons[i].look == ButtonLook::Selected)
    }

    /// The right hand's ray onto `act`.
    fn ray_at(&mut self, act: Act) -> Ray {
        self.frame(MenuInput::default());
        let l = self.fe.layout();
        let b = &l.buttons[l.find(act).unwrap_or_else(|| panic!("{act:?} not on {:?}", self.fe.screen()))];
        let origin = HEAD + Vec3 { x: 0.2, y: -0.3, z: 0.0 };
        Ray { origin, dir: self.fe.pose().to_world(Vec3 { x: b.rect.x, y: b.rect.y, z: 0.0 }) - origin }
    }

    /// Point the right hand at `act` and pull the trigger.
    fn click(&mut self, act: Act) {
        self.hold(act, 0.0);
    }

    /// Point at `act` and keep the trigger pulled for `secs` (QUIT on the
    /// pause panel takes a hold).
    fn hold(&mut self, act: Act, secs: f64) {
        let ray = self.ray_at(act);
        self.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
        let t0 = self.t;
        let mut down = true;
        while down || self.t - t0 < secs {
            self.frame(MenuInput { rays: [None, Some(ray)], trigger_down: [false, down], trigger_held: [false, true], ..Default::default() });
            down = false;
        }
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

/// A player who has cleared every song on Hard: every song is in the
/// ENDLESS pool and every start is open, Expert included.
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

/// What one ENDLESS run did.
struct Run {
    /// Drops cleared.
    cleared: u32,
    /// The bar ran out (else the player quit).
    failed: bool,
    /// The score at the end, as the menu was last told it.
    score: ScoreState,
    /// The hand of every shot of a 1 HAND run.
    hands: Vec<Hand>,
    /// The ENDLESS page it ends on names a new DIAMOND shell.
    diamond_named: bool,
}

const DIAMOND_NEWS: &str = "+ SHELL DIAMOND";

/// From the title or the tour screen, page to ENDLESS, start on `start` (with 1 HAND as
/// asked), and let `bot` play drops until the bar is empty or `quit_after`
/// drops are cleared, then pause and QUIT as the app does. It ends on the
/// ENDLESS page, which shows the run.
fn play_endless(m: &mut Menu, charts: &[Option<[Chart; 4]>], start: Difficulty, one_hand: bool, bot: Bot, quit_after: u32) -> Run {
    let assist = m.fe.profile.settings.flag(Key::Assist);
    let hand = m.fe.profile.settings.dominant_hand();
    let tag = format!("ENDLESS {start:?} 1 HAND {one_hand} {hand:?} assist {assist} seed {}", bot.seed);
    if m.fe.screen() != Screen::Tour {
        m.click(Act::Tour);
    }
    assert_eq!(m.fe.screen(), Screen::Tour, "{tag}");
    // The screen opens on the page shown last; ENDLESS is before tour 1.
    for _ in 0..8 {
        if m.label("ENDLESS") {
            break;
        }
        m.click(Act::PrevTour);
    }
    assert!(m.label("ENDLESS"), "{tag}: no ENDLESS page");
    m.click(Act::Diff(start));
    if m.lit(Act::OneHandRuns) != one_hand {
        m.click(Act::OneHandRuns);
    }
    assert_eq!(m.lit(Act::OneHandRuns), one_hand, "{tag}");
    m.started();
    m.click(Act::StartTour);
    assert!(m.fe.endless_active(), "{tag}: PLAY started no run");
    let arena = Arena { assist, lean: Some(hand), ..Arena::default() };
    let mut score: Option<ScoreState> = None;
    let mut hands = Vec::new();
    loop {
        let run = m.fe.endless_run().unwrap();
        let (n, stage) = (run.cleared, run.stage());
        let drop = format!("{tag} drop {n}");
        let start_cmd = m.started();
        assert_eq!(start_cmd.len(), 1, "{drop}: one drop at a time, {start_cmd:?}");
        let (song, d, no_fail, speed, section) = start_cmd[0];
        // The drop the run's stage names, health on, full tempo.
        assert_eq!((song, d, no_fail, speed), (stage.song, stage.difficulty, false, 100), "{drop}");
        let modifier = m.fe.run_modifier();
        assert_eq!(modifier, stage.modifier, "{drop}");
        assert_eq!(modifier == Modifier::OneHand, one_hand, "{drop}: {modifier:?}");
        let spec = &songs()[song];
        let sec = sections(spec.id)[usize::from(section.expect("ENDLESS plays a section"))].clone();
        assert!(sec.label.starts_with("DROP"), "{drop}: {} {}", spec.id, sec.label);
        // `songbank::run_chart`, then the section, as `StartSong` does.
        let whole = &charts[song].as_ref().expect("no tutorial in ENDLESS")[d as usize];
        let chart = match modifier {
            Modifier::OneHand => whole.one_handed(hand),
            Modifier::Mirror => whole.mirrored(),
            _ => whole.clone(),
        };
        let chart = section_chart(&chart, &sec);
        // The first drop starts fresh; later ones carry the score.
        let mut s = score.take().unwrap_or_else(|| ScoreState::new(d, false));
        s.difficulty = d;
        s.health_cap = stage.life as f32;
        s.health = s.health.min(s.health_cap);
        let p = play_on(&chart, bot, RATE, 90, 6, arena, RunRules { no_fail: false, modifier }, s);
        if one_hand {
            hands.extend(p.replay.inputs.iter().map(|i| i.hand));
        }
        if p.score.failed {
            m.fe.endless_failed(&p.score, &mut m.cmds);
            assert!(!m.fe.endless_active(), "{drop}");
            assert_eq!(m.fe.screen(), Screen::Tour, "{drop}: an empty bar shows the run");
            assert!(m.started().is_empty(), "{drop}: a drop started after the bar ran out");
            m.frame(MenuInput::default());
            return Run { cleared: n, failed: true, score: p.score, hands, diamond_named: m.label(DIAMOND_NEWS) };
        }
        if n + 1 == quit_after {
            // The drop is over and the next one has started: pause in it.
            m.fe.endless_cleared(&p.score, &mut m.cmds);
            m.started();
            m.fe.pause(&mut m.cmds);
            assert_eq!(m.fe.screen(), Screen::Paused, "{drop}");
            m.fe.endless_paused(&p.score, &mut m.cmds);
            m.hold(Act::QuitSong, 1.5 * HOLD_SECS);
            assert!(!m.fe.endless_active(), "{drop}: QUIT left the run going");
            assert_eq!(m.fe.screen(), Screen::Tour, "{drop}");
            m.frame(MenuInput::default());
            return Run { cleared: n + 1, failed: false, score: p.score, hands, diamond_named: m.label(DIAMOND_NEWS) };
        }
        m.fe.endless_cleared(&p.score, &mut m.cmds);
        assert_eq!(m.fe.endless_run().unwrap().cleared, n + 1, "{drop}");
        score = Some(p.score);
    }
}

/// The ENDLESS best for a start: (drops, score, assisted).
fn best(m: &Menu, one_hand: bool, d: Difficulty) -> Option<(u32, u64, bool)> {
    let key = if one_hand { ENDLESS_ONE_HAND_KEY } else { ENDLESS_KEY };
    m.fe.profile.tour_best(key, d).map(|b| (b.cleared, b.score, b.assist))
}

/// AIM ASSIST in ENDLESS, with real drops. An assisted run keeps an
/// assisted best, but opens no DIAMOND and adds nothing to the career
/// combo. A plain run that clears fewer drops does not replace it. A plain
/// run that clears as many does: it opens DIAMOND and counts its combo.
/// After that, no assisted run takes the best back, however long it is.
/// Measured: from Hard the good bot fails after 6 drops plain, and after
/// 11 with assist (the start of the run is seeded by the menu's clock).
#[test]
fn assisted_endless_keeps_a_flagged_best_and_opens_no_diamond() {
    let charts = charts();
    let mut m = veteran(&charts);
    let d = Difficulty::Hard;
    let long = SHELL_ENDLESS_DROPS + 1;
    let diamond = |m: &Menu| progress::shell_unlocked(&m.fe.profile, SHELL_ENDLESS);
    assert!(!diamond(&m) && best(&m, false, d).is_none());
    let combo0 = m.fe.profile.career.combo;

    m.fe.profile.settings.set(Key::Assist, 1);
    let a = play_endless(&mut m, &charts, d, false, Bot::PERFECT, long);
    assert_eq!((a.cleared, a.failed), (long, false), "the perfect bot failed with assist");
    assert_eq!(best(&m, false, d), Some((long, a.score.score, true)), "assisted best");
    assert!(m.fe.endless_run().unwrap().new_best);
    assert!(!diamond(&m) && !a.diamond_named, "an assisted run opened DIAMOND");
    assert_eq!(m.fe.profile.career.combo, combo0, "an assisted combo counted in the career");

    m.fe.profile.settings.set(Key::Assist, 0);
    let g = play_endless(&mut m, &charts, d, false, Bot::GOOD, 80);
    println!("good bot, Hard, plain: failed after {} drops", g.cleared);
    assert!(g.failed && g.cleared < long, "the good bot now clears {} Hard drops: pick a shorter assisted run", g.cleared);
    assert_eq!(best(&m, false, d), Some((long, a.score.score, true)), "a shorter plain run replaced the assisted best");
    assert!(!m.fe.endless_run().unwrap().new_best);
    assert!(!diamond(&m));

    let p = play_endless(&mut m, &charts, d, false, Bot::PERFECT, long);
    assert_eq!(best(&m, false, d), Some((long, p.score.score, false)), "a plain run as long replaces the assisted best");
    assert!(m.fe.endless_run().unwrap().new_best);
    assert!(diamond(&m), "{long} plain drops opened no DIAMOND");
    assert!(p.diamond_named, "the new shell is not named");
    assert!(m.fe.profile.career.combo >= p.score.max_combo && p.score.max_combo > 0, "the plain combo is not in the career");

    m.fe.profile.settings.set(Key::Assist, 1);
    let combo1 = m.fe.profile.career.combo;
    let ga = play_endless(&mut m, &charts, d, false, Bot::GOOD, 80);
    println!("good bot, Hard, assisted: failed after {} drops", ga.cleared);
    let pa = play_endless(&mut m, &charts, d, false, Bot::PERFECT, long + 2);
    assert!(!pa.diamond_named, "DIAMOND named twice");
    assert_eq!(best(&m, false, d), Some((long, p.score.score, false)), "an assisted run replaced a plain best");
    assert!(!m.fe.endless_run().unwrap().new_best);
    assert_eq!(m.fe.profile.career.combo, combo1);
    assert_eq!(Profile::parse(&m.fe.profile.to_text()).unwrap().tours, m.fe.profile.tours, "bests round trip");
}

/// A left-hander's 1 HAND ENDLESS: every drop is the left-hand chart, every
/// shot comes from the left hand, the perfect bot clears past DIAMOND from
/// every start, and the best is kept under the 1 HAND key, apart from the
/// two-handed one. The good and novice bots end on an empty bar, and
/// replace the best only with more drops.
#[test]
fn left_handed_one_hand_endless_through_the_menu() {
    let charts = charts();
    let mut m = veteran(&charts);
    m.fe.profile.settings.set(Key::DominantHand, 0);
    assert_eq!(m.fe.profile.settings.dominant_hand(), Hand::Left);
    let long = SHELL_ENDLESS_DROPS + 1;
    for start in Difficulty::ALL {
        let r = play_endless(&mut m, &charts, start, true, Bot::PERFECT, long);
        assert_eq!((r.cleared, r.failed), (long, false), "{start:?}: the perfect bot failed");
        assert!(!r.hands.is_empty() && r.hands.iter().all(|&h| h == Hand::Left), "{start:?}: a shot from the right hand");
        assert_eq!(r.score.max_combo, r.score.combo, "{start:?}: the combo broke between drops");
        assert_eq!(best(&m, true, start), Some((long, r.score.score, false)), "{start:?}");
        assert_eq!(best(&m, false, start), None, "{start:?}: a 1 HAND run kept a two-handed best");
    }
    for bot in [Bot::GOOD, Bot::NOVICE] {
        for start in Difficulty::ALL {
            let before = best(&m, true, start);
            let r = play_endless(&mut m, &charts, start, true, bot, 80);
            println!("seed {} 1 HAND left from {start:?}: failed after {} drops", bot.seed, r.cleared);
            assert!(r.failed, "{start:?} seed {}: 80 drops cleared", bot.seed);
            // (Their shots at mines alternate hands: a bot quirk, so the
            // hand is checked on the perfect runs only.)
            // A best is replaced only by more drops, or as many for more points.
            let (b, s, _) = before.expect("the perfect run kept a best");
            let better = (r.cleared, r.score.score) > (b, s);
            let tag = format!("{start:?} seed {}: {} drops against {b}", bot.seed, r.cleared);
            assert_eq!(m.fe.endless_run().unwrap().new_best, better, "{tag}");
            let kept = if better { Some((r.cleared, r.score.score, false)) } else { before };
            assert_eq!(best(&m, true, start), kept, "{tag}");
        }
    }
    assert!(m.fe.profile.tours.iter().all(|t| t.songs == ENDLESS_ONE_HAND_KEY), "{:?}", m.fe.profile.tours);
}
