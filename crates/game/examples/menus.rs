//! `cargo run -p pulsefire-game --example menus -- <out_dir>`: renders every
//! front-end screen to PNG for the CI artifact (visual review without a headset).

use pulsefire_core::chart::{Difficulty, Hand};
use pulsefire_core::geom::{v3, Ray, Vec3};
use pulsefire_core::score::Grade;
use pulsefire_game::menu::{Act, Command, FrontEnd, MenuInput, Screen, HOLD_SECS};
use pulsefire_game::profile::{Profile, Record};
use pulsefire_game::progress::{histogram, ChartStats, RunResult};
use pulsefire_game::{catalogue, snapshot};

const HEAD: Vec3 = v3(0.0, 1.6, 0.0);

struct Shots {
    fe: FrontEnd,
    t: f64,
    cmds: Vec<Command>,
    out: std::path::PathBuf,
}

impl Shots {
    fn frame(&mut self, input: MenuInput) {
        self.t += 1.0 / 90.0;
        self.fe.update(self.t, HEAD, 0.0, &input, &mut self.cmds);
    }
    fn aim(&mut self, act: Act) -> MenuInput {
        self.frame(MenuInput::default());
        let l = self.fe.layout();
        let b = &l.buttons[l.find(act).expect("button on screen")];
        let target = self.fe.pose().to_world(v3(b.rect.x, b.rect.y, 0.0));
        let origin = HEAD + v3(0.25, -0.35, -0.2);
        MenuInput { rays: [None, Some(Ray { origin, dir: target - origin })], ..Default::default() }
    }
    fn click(&mut self, act: Act) {
        let mut i = self.aim(act);
        self.frame(i);
        i.trigger_down = [false, true];
        i.trigger_held = [false, true];
        self.frame(i);
        if act.needs_hold() {
            i.trigger_down = [false, false];
            for _ in 0..=(HOLD_SECS * 90.0).ceil() as u32 {
                self.frame(i);
            }
        }
    }
    fn shot(&mut self, name: &str, hover: Option<Act>) {
        let input = match hover {
            Some(a) => self.aim(a),
            None => MenuInput::default(),
        };
        for _ in 0..120 {
            self.frame(input);
        }
        while self.fe.screen() == Screen::Results && !self.fe.results_settled() {
            self.frame(input);
        }
        self.snap(name);
    }
    fn snap(&self, name: &str) {
        let mut quads = Vec::new();
        self.fe.build(&mut quads);
        let l = self.fe.layout();
        let img = snapshot::rasterise(&self.fe.pose(), &quads, l.w + 0.2, l.h + 0.2, 700.0);
        let path = self.out.join(format!("{name}.png"));
        std::fs::write(&path, snapshot::png(&img)).expect("write png");
        println!("{} {:?}: {} quads, {}x{}", path.display(), self.fe.screen(), quads.len(), img.w, img.h);
    }
}

/// A steady left hand and a right hand that shoots a little high.
fn aim() -> pulsefire_game::aim::AimPlot {
    let mut p = pulsefire_game::aim::AimPlot::default();
    for i in 0..110u32 {
        let (a, r) = (i as f32 * 2.399_963, (i as f32 / 110.0).sqrt());
        p.add(Hand::Left, [0.6 * r * r * a.cos(), 0.6 * r * r * a.sin()]);
        p.add(Hand::Right, [0.2 + 0.9 * r * r * a.cos(), 0.5 + 0.9 * r * r * a.sin()]);
    }
    p
}

/// Section accuracies, the rest of `n` not reached.
fn sections(acc: &[u32], n: usize) -> Vec<pulsefire_game::progress::SectionAcc> {
    let at = |i: usize| acc.get(i).map_or(Default::default(), |&acc_bp| pulsefire_game::progress::SectionAcc { acc_bp, judged: 20 });
    (0..n).map(at).collect()
}

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "target/menus".into()));
    std::fs::create_dir_all(&out).expect("out dir");
    let songs = catalogue::songs();
    // A first launch: posture, clicks, and the results of the lessons.
    let mut g = Shots { fe: FrontEnd::new(Profile::default(), catalogue::songs()), t: 0.0, cmds: Vec::new(), out: out.clone() };
    g.fe.set_calibration_enabled(true, 48_000);
    g.fe.set_guided(true);
    g.shot("00-guide-1", Some(Act::Posture(false)));
    g.click(Act::Posture(false));
    g.shot("00-guide-2", None);
    g.frame(MenuInput { back: true, ..Default::default() });
    g.click(Act::Back);
    g.shot("00-title-new", None);
    g.fe.set_guided(true);
    g.click(Act::Posture(false));
    g.click(Act::CalSkip);
    // Past the guide, before a first song: the short title and song select.
    let mut n = Shots { fe: FrontEnd::new(Profile { tutorial_done: true, calibrated: true, ..Profile::default() }, catalogue::songs()), t: 0.0, cmds: Vec::new(), out: out.clone() };
    n.fe.set_calibration_enabled(true, 48_000);
    n.fe.set_guided(true);
    n.shot("00-title-ready", Some(Act::Play));
    n.click(Act::Play);
    n.shot("00-select-new", Some(Act::Start));
    // A mid-progress profile: a few stars, some records.
    let mut profile = Profile::default();
    let rec = |d, score, acc_bp, grade, fc, stars| Record {
        difficulty: d,
        chart_hash: 1,
        score,
        acc_bp,
        grade,
        full_combo: fc,
        no_fail: false,
        plays: 2,
        stars,
        assist: false,
    };
    profile.insert("glasswork", rec(Difficulty::Easy, 41_200, 9_871, Grade::SPlus, true, 3));
    profile.insert("glasswork", rec(Difficulty::Normal, 63_900, 9_120, Grade::A, false, 2));
    profile.insert("glasswork", rec(Difficulty::Hard, 52_100, 7_440, Grade::C, false, 1));
    profile.add_medals("glasswork", Difficulty::Normal, 1);
    let mut s = Shots { fe: FrontEnd::new(profile, songs), t: 0.0, cmds: Vec::new(), out };
    // Chart stats as the Quest song bank supplies them (only the first two
    // non-tutorial songs: generating every chart here is slow in debug).
    for (i, spec) in pulsefire_audio::song::CATALOGUE.iter().enumerate().filter(|(_, s)| !s.tutorial).take(2) {
        let song = pulsefire_audio::song::Song::generate(*spec);
        let stats = Difficulty::ALL.map(|d| ChartStats::of(&song.chart(d)));
        s.fe.set_chart_stats(i, stats, stats);
    }
    s.fe.set_day(20_805);
    s.frame(MenuInput::default());
    s.shot("01-title", Some(Act::Play));
    s.click(Act::Records);
    let glass = s.fe.songs.iter().position(|x| x.id == "glasswork").unwrap();
    let ember = s.fe.songs.iter().position(|x| x.id == "ember-relay").unwrap();
    s.shot("24-records-lock", Some(Act::Record(ember, Difficulty::Expert)));
    s.shot("24-records-chart", Some(Act::Record(glass, Difficulty::Expert)));
    s.click(Act::Back);
    // DAILY: its song select, then the title a day later with a streak.
    s.click(Act::Daily);
    s.shot("22-daily-select", None);
    s.click(Act::Back);
    if let Some(d) = &mut s.fe.profile.daily {
        (d.done, d.streak) = (true, 12);
    }
    for id in ["glasswork", "undertow", "ember-relay", "static-bloom"] {
        s.fe.profile.add_medals(id, Difficulty::Normal, 7);
    }
    s.click(Act::Settings);
    s.click(Act::Back);
    s.shot("23-title-daily-done", None);
    s.click(Act::Daily);
    while s.fe.chosen_modifier() != pulsefire_core::modifier::Modifier::None {
        s.click(Act::Mods);
    }
    s.click(Act::Back);
    s.click(Act::Play);
    s.shot("02-song-select", Some(Act::Start));
    s.click(Act::NextSong);
    s.click(Act::NextSong);
    s.click(Act::NextSong);
    s.shot("03-song-select-locked", Some(Act::NextSong));
    s.click(Act::PrevSong);
    s.click(Act::PrevSong);
    s.click(Act::PrevSong);
    s.click(Act::Back);
    s.click(Act::Settings);
    s.fe.profile.settings.set(pulsefire_game::Key::FirePoint, 3);
    s.fe.set_pull([0.28, 0.72]);
    s.shot("04-settings", Some(Act::Inc(pulsefire_game::Key::InputOffset)));
    // Last page (ARENA): the Glasswork FC above opens PURE.
    s.fe.profile.settings.set(pulsefire_game::Key::Arena, pulsefire_game::profile::ARENA_PURE as i32);
    let page = s.fe.settings_page_of(pulsefire_game::Key::Arena).expect("ARENA row");
    s.click(Act::Page(page as u8));
    s.shot("04b-settings-last-page", Some(Act::Inc(pulsefire_game::Key::Arena)));
    for (name, k) in [("04c-settings-comfort", pulsefire_game::Key::Seated), ("04d-settings-audio", pulsefire_game::Key::MusicVolume), ("04e-settings-system", pulsefire_game::Key::RefreshRate)] {
        let page = s.fe.settings_page_of(k).expect("row");
        s.click(Act::Page(page as u8));
        s.shot(name, None);
    }
    s.click(Act::Back);
    s.click(Act::Play);
    s.click(Act::Start);
    assert_eq!(s.fe.screen(), Screen::Playing);
    s.fe.pause(&mut s.cmds);
    s.shot("05-pause", Some(Act::Resume));
    s.fe.enable_lab();
    s.shot("05b-pause-lab", Some(Act::Lab));
    s.click(Act::Lab);
    s.click(Act::LabTurn(pulsefire_core::knobs::Knob::HitStop, true));
    s.shot("05c-lab", Some(Act::LabTurn(pulsefire_core::knobs::Knob::HitStop, true)));
    s.click(Act::Lab);
    s.click(Act::Resume);
    let r = RunResult {
        song: 1,
        difficulty: Difficulty::Normal,
        chart_hash: 1,
        no_fail: false,
        assist: false,
        score: 88_450,
        acc_bp: 9_634,
        grade: Grade::S,
        full_combo: true,
        perfect_run: false,
        max_combo: 212,
        counts: [180, 28, 4, 0, 0, 2],
        obstacles: (12, 12),
        timing_ms: Some((14.6, 21.3)),
        // A slightly late player: ~N(+14.6 ms, 21 ms) over 212 hits.
        hist: histogram(&late_errors(212, 14.6, 21.3), 48_000),
        speed_pct: 100,
        modifier: pulsefire_core::modifier::Modifier::Fade,
        sections: sections(&[9_900, 9_700, 8_900, 9_800, 9_600, 9_900, 9_750, 9_400, 9_900], s.fe.sections(1).len()),
        aim: aim(),
        boss: Some(true),
        bullseyes: (118, 196),
        overdrives: 3,
    };
    g.fe.song_finished(RunResult { song: 0, difficulty: Difficulty::Easy, ..r.clone() }, &mut Vec::new());
    g.shot("00-guide-3", None);
    s.fe.song_finished(r, &mut s.cmds);
    for _ in 0..110 {
        s.frame(MenuInput::default());
    }
    s.snap("06-results-count");
    s.shot("06-results", Some(Act::ToSongSelect));
    s.click(Act::Details);
    s.shot("06-results-details", None);
    s.click(Act::Details);
    let mut fail = RunResult { grade: Grade::F, full_combo: false, score: 12_300, acc_bp: 5_120, timing_ms: Some((-4.0, 38.0)), hist: histogram(&late_errors(72, -4.0, 38.0), 48_000), ..s.fe.result().unwrap().0.clone() };
    fail.counts = [40, 22, 10, 31, 2, 9];
    fail.sections = sections(&[9_000, 8_200, 3_900], s.fe.sections(1).len());
    s.click(Act::Retry);
    s.fe.song_finished(fail, &mut s.cmds);
    s.shot("07-results-failed", None);

    // Calibration: intro, a review, and the ring half way in.
    s.click(Act::ToSongSelect);
    s.click(Act::Back);
    s.fe.set_calibration_enabled(true, 48_000);
    s.shot("08-title-calibrate", Some(Act::Calibrate));
    s.click(Act::Calibrate);
    s.shot("09-calibrate-intro", Some(Act::CalStart));
    s.click(Act::CalStart);
    let (first, period, count) = s
        .cmds
        .iter()
        .rev()
        .find_map(|c| match c {
            Command::Calibration(pulsefire_game::calib::CalCommand::Start { first, period, count, .. }) => Some((*first, *period, *count)),
            _ => None,
        })
        .expect("calibration start");
    for i in 0..count as i64 {
        let f = first + i * period + 48 * (18 + [0, 7, -5, 3][(i % 4) as usize]);
        s.fe.calibration_frame(Some(f), Some(f), &mut s.cmds);
        s.fe.calibration_tap(f);
    }
    let end = first + count as i64 * period;
    s.fe.calibration_frame(Some(end), Some(end), &mut s.cmds);
    s.shot("10-calibrate-review", Some(Act::CalAccept));
    s.click(Act::CalAccept);
    s.frame(MenuInput::default());
    let f = first + 3 * period + period / 2;
    s.fe.calibration_frame(Some(f), Some(f), &mut s.cmds);
    let mut quads = Vec::new();
    s.fe.build(&mut quads);
    let l = s.fe.layout();
    let img = snapshot::rasterise(&s.fe.pose(), &quads, l.w + 0.2, l.h + 0.2, 700.0);
    std::fs::write(s.out.join("11-calibrate-ring.png"), snapshot::png(&img)).expect("write png");

    // Step 3 (check): intro and a review with a late cluster; the gameplay
    // run itself is the Quest host's (see the quest-screenshots artifact).
    s.click(Act::CalSkip);
    s.shot("12-calibrate-check", Some(Act::CalStart));
    s.click(Act::CalStart);
    let errors_ms = vec![9.0, 14.0, 6.0, 11.0, -3.0, 12.0, 8.0];
    s.fe.verify_finished(pulsefire_game::calib::VerifyResult { errors_ms, misses: 1 }, &mut s.cmds);
    s.shot("13-calibrate-check-review", Some(Act::CalShift));
    s.click(Act::CalAccept);
    s.click(Act::CalDone);
    // A new audio output flags CALIBRATE.
    s.fe.set_audio_route(Some(pulsefire_core::calibration::AudioRoute::BuiltIn), &mut s.cmds);
    s.fe.set_audio_route(Some(pulsefire_core::calibration::AudioRoute::Bluetooth), &mut s.cmds);
    s.shot("14-title-new-audio", None);
    // Mid-song: the route changes while paused, CALIBRATE beside the menu.
    s.fe.set_audio_route(Some(pulsefire_core::calibration::AudioRoute::BuiltIn), &mut s.cmds);
    s.click(Act::Play);
    s.click(Act::Start);
    s.fe.pause(&mut s.cmds);
    s.fe.set_audio_route(Some(pulsefire_core::calibration::AudioRoute::Usb), &mut s.cmds);
    s.shot("15-pause-new-audio", Some(Act::Calibrate));
    s.click(Act::Calibrate);
    s.shot("16-calibrate-intro-route", None);
    // Section practice: DROP 1 at X0.90 on song select, then paused in it.
    for _ in 0..6 {
        match s.fe.screen() {
            Screen::SongSelect => break,
            Screen::Title => s.click(Act::Play),
            _ => s.click(Act::Back),
        }
    }
    let song = s.fe.selected_song();
    let drop = s.fe.sections(song).iter().position(|x| x.label == "DROP 1").expect("a DROP 1");
    s.click(Act::Section);
    s.click(Act::JumpSection(drop));
    s.click(Act::Tempo);
    for _ in 0..3 {
        s.click(Act::Mods);
    }
    s.shot("17-song-select-section", Some(Act::Start));
    s.click(Act::Start);
    s.fe.pause(&mut s.cmds);
    s.shot("18-pause-section", Some(Act::Resume));
    s.fe.set_audio_route(Some(pulsefire_core::calibration::AudioRoute::BuiltIn), &mut s.cmds);
    s.shot("18-pause-practice", Some(Act::FullSong));
    s.fe.set_audio_route(Some(pulsefire_core::calibration::AudioRoute::Usb), &mut s.cmds);
    // TOUR: the first tour opened, then its totals after a fail on song 3.
    s.click(Act::QuitSong);
    s.click(Act::Back);
    s.click(Act::Tour);
    s.shot("19-tour", Some(Act::StartTour));
    s.click(Act::StartTour);
    let base = s.fe.result().expect("an earlier result").0.clone();
    let list = s.fe.tour_run().expect("tour started").songs.clone();
    for (i, (grade, score)) in [(Grade::S, 526_680), (Grade::A, 488_120), (Grade::F, 61_300)].into_iter().enumerate() {
        let r = RunResult { song: list[i], grade, score, full_combo: false, perfect_run: false, ..base.clone() };
        s.fe.song_finished(r, &mut s.cmds);
        if grade == Grade::F {
            s.click(Act::EndTour);
        } else {
            if i == 0 {
                s.shot("20-tour-results", Some(Act::NextTourSong));
            }
            s.click(Act::NextTourSong);
        }
    }
    s.shot("21-tour-totals", Some(Act::StartTour));
    // WEEKLY, between the tours and ENDLESS.
    s.click(Act::PrevTour);
    s.click(Act::PrevTour);
    s.shot("21-weekly", Some(Act::StartTour));
    s.click(Act::NextTour);
    s.click(Act::NextTour);
    // ENDLESS, the page before the first: new, then after a run of eight drops.
    s.click(Act::PrevTour);
    s.shot("26-endless", Some(Act::StartTour));
    s.click(Act::StartTour);
    let mut score = pulsefire_core::score::ScoreState::new(Difficulty::Normal, false);
    for k in 1..=8 {
        (score.score, score.perfect, score.max_combo) = (k * 61_300, k as u32 * 40, 212);
        s.fe.endless_cleared(&score, &mut s.cmds);
    }
    s.fe.endless_failed(&score, &mut s.cmds);
    s.shot("27-endless-totals", Some(Act::StartTour));
    // RECORDS: a profile half way through the setlist.
    s.click(Act::Back);
    let songs = catalogue::songs();
    let grades = [Grade::SPlus, Grade::S, Grade::A, Grade::B, Grade::C, Grade::D, Grade::F];
    for (i, song) in songs.iter().filter(|x| !x.tutorial).enumerate().take(7) {
        for (k, d) in Difficulty::ALL.into_iter().enumerate().take(4 - i / 2) {
            let g = (i + 2 * k) % grades.len();
            s.fe.profile.insert(song.id, rec(d, 400_000, 9_000, grades[g], g == 0, [3, 3, 2, 1, 1, 1, 0][g]));
        }
    }
    s.fe.profile.career.add(18_402, 356);
    s.click(Act::Records);
    s.fe.profile.career.secs = 15_000;
    s.shot("24-records", None);
    s.shot("24-records-best", Some(Act::Record(3, Difficulty::Hard)));
    s.click(Act::RecordFilter);
    s.shot("24-records-missions", Some(Act::Record(1, Difficulty::Normal)));
    s.click(Act::Back);
    s.click(Act::Records);
    s.click(Act::Rewards);
    s.shot("25-rewards", Some(Act::Equip(pulsefire_game::Key::TracerColour, 2)));
    s.frame(MenuInput { stick: [1., 0.], ..Default::default() });
    s.shot("25-rewards-locked", Some(Act::Equip(pulsefire_game::Key::Arena, 2)));
    // PLAYERS: two who have played, then song select with a crown to beat.
    let mut slots = [(); pulsefire_game::menu::players::PLAYERS].map(|_| Profile::default());
    slots[1].insert("glasswork", rec(Difficulty::Normal, 971_200, 9_320, Grade::S, false, 3));
    s.fe.set_players(0, slots);
    // Back on a calibrated output: the prompt would sit where the crown goes.
    let cmds = &mut s.cmds;
    s.fe.set_audio_route(Some(pulsefire_core::calibration::AudioRoute::BuiltIn), cmds);
    s.click(Act::Back);
    s.click(Act::Back);
    s.shot("26-title-players", Some(Act::Players));
    s.click(Act::Players);
    s.shot("27-players", Some(Act::Player(1)));
    // Its bin, two thirds of the way through the hold.
    let mut hold = s.aim(Act::ClearPlayer(1));
    (hold.trigger_down[1], hold.trigger_held[1]) = (true, true);
    s.frame(hold);
    hold.trigger_down[1] = false;
    (0..89).for_each(|_| s.frame(hold));
    s.snap("27-players-hold");
    s.frame(MenuInput::default());
    s.click(Act::Back);
    s.click(Act::Records);
    let glasswork = s.fe.songs.iter().position(|x| x.id == "glasswork").expect("glasswork");
    s.click(Act::Crowns);
    s.shot("27-crowns", Some(Act::Record(glasswork, Difficulty::Normal)));
    s.click(Act::Record(glasswork, Difficulty::Normal));
    s.shot("28-select-crown", Some(Act::Start));
}

/// Deterministic, roughly normal hit errors (frames at 48 kHz) for the
/// results histogram screenshots.
fn late_errors(n: usize, mean_ms: f64, sd_ms: f64) -> Vec<i32> {
    let mut x = 0x2545_f491_4f6c_dd1du64;
    let mut uniform = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as f64 / (1u64 << 53) as f64
    };
    (0..n)
        .map(|_| {
            // Irwin-Hall: the sum of 12 uniforms minus 6 is close to N(0, 1).
            let z: f64 = (0..12).map(|_| uniform()).sum::<f64>() - 6.0;
            ((mean_ms + sd_ms * z) * 48.0).round() as i32
        })
        .collect()
}
