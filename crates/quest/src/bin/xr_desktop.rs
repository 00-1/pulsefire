//! Runs the Quest host (`xr_app`) on Linux against Monado with a scripted
//! player, and fails if the session does not go as a player would expect.
//! Start it with `tools/xr_desktop.sh`.

use pulsefire::desktop::android::{AndroidApp, MainEvent};
use pulsefire::desktop::player::{Pace, Player, AIM_ANGLE_DEG, HEAD_YAW_DEG};
use pulsefire_core::chart::Difficulty;
use pulsefire_game::{Key, Profile};

struct Stderr;
impl log::Log for Stderr {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, r: &log::Record) {
        eprintln!("{} pulsefire: {}", r.level(), r.args());
    }
    fn flush(&self) {}
}

fn main() {
    let data = std::path::PathBuf::from(std::env::args().nth(1).expect("usage: xr_desktop DATA_DIR [first|90hz|first-90hz|lost]"));
    let mode = std::env::args().nth(2).unwrap_or_default();
    let (first, fast) = (mode.starts_with("first"), mode.ends_with("90hz"));
    log::set_logger(&Stderr).unwrap();
    log::set_max_level(log::LevelFilter::Info);

    if first {
        finish(first_launch(data, fast));
    }

    // A player past the first session, who stands off-centre.
    let mut p = Profile { calibrated: true, tutorial_done: true, ..Default::default() };
    p.settings.set(Key::RecentreOnStart, 1);
    p.settings.set(Key::AimAngle, AIM_ANGLE_DEG as i32);
    std::fs::create_dir_all(&data).expect("data dir");
    pulsefire_game::profile::save(&data.join("profile.txt"), &p).expect("write profile");

    if mode == "lost" {
        finish(lost(data));
    }

    // Synced every 4 ms the trigger is timed to a few ms; once per 20 Hz
    // frame (Monado's null compositor) it is up to 50 ms late.
    let polled = std::env::var("debug.pulsefire.input").is_ok_and(|v| v.starts_with("poll"));
    // Normal has holds in the part played, Hard has the closer shots.
    let diff = if polled { Difficulty::Normal } else { Difficulty::Hard };
    let app = AndroidApp::new(data);
    let activity = app.clone();
    let player = std::thread::spawn(move || {
        let r = Player::connect(activity.clone()).and_then(|mut p| p.session(diff));
        activity.post(MainEvent::Pause);
        activity.post(MainEvent::Destroy);
        r
    });
    let host = pulsefire::xr_app::run(app);
    eprintln!("INFO xr_desktop: host returned {host:?}");

    let mut bad: Vec<String> = host.err().into_iter().collect();
    if bad.is_empty() {
        match player.join().expect("player thread") {
            Ok(r) => {
                eprintln!("INFO xr_desktop: {r:?}");
                let mut need = |ok: bool, what: &str| {
                    if !ok {
                        bad.push(what.into());
                    }
                };
                need(r.hits >= 12, "at least 12 hits");
                // A 20 Hz aim sample can fall between two close shots.
                let per_miss = if polled { 20 } else { 10 };
                need(r.misses * per_miss <= r.hits as u32, "hardly any misses");
                need(!polled || r.ticks[0] > r.ticks[1], "holds held");
                need((r.yaw_deg - HEAD_YAW_DEG).abs() < 1.0, "song start turned the arena to the player");
                need(r.clock_step_ms < 2.0, "steady song clock");
                if fast {
                    // At the Quest's rate. First seen in CI: 23 of 3579 frames
                    // late, all at launch; 4.2 ms and 13.5 ms. The room left is
                    // for a busy runner: its GPU is software.
                    need(paced(&r.pace), PACED);
                    need((0.0..12.0).contains(&r.median_ms), "median timing error within one 90 Hz frame");
                    need(prompt(&r.pace), PROMPT);
                } else if polled {
                    need(r.median_ms.abs() < 8.0, "median timing error under 8 ms");
                } else {
                    need((0.0..60.0).contains(&r.median_ms), "median timing error within one 20 Hz frame");
                }
            }
            Err(e) => bad.push(e),
        }
    }
    finish(bad);
}

/// Where in a frame the scripted pulls fall decides up to 11 ms of trigger to
/// display, so each part has its own limit instead of the sum.
const PROMPT: &str = "triggers seen within a frame, shown by the next one, 16 ms of display lead";
fn prompt(p: &Pace) -> bool {
    let wait = p.frame_wait_ms;
    eprintln!("INFO xr_desktop: trigger medians (ms) to display {:.1}, to sync {:.1}, to frame start {wait:.1}, frame lead {:.1}", p.edge_ms, p.sync_ms, p.lead_ms);
    p.edge_ms > 0.0 && p.sync_ms < 12.0 && wait < 14.0 && p.lead_ms > 0.0 && p.lead_ms < 16.0
}

const PACED: &str = "a frame every 11.1 ms nine seconds in ten, 19 frames in 20 on time";
fn paced(p: &Pace) -> bool {
    p.secs > 0 && p.secs_at_90 * 10 >= p.secs * 9 && p.missed * 20 < p.frames
}

fn finish(bad: Vec<String>) -> ! {
    for b in &bad {
        eprintln!("ERROR xr_desktop: FAILED {b}");
    }
    std::process::exit(i32::from(!bad.is_empty()));
}

/// The session is lost in a song, right after a picture went to the GPU
/// (`debug.pulsefire.fail`, set by the script): the game leaves in good order.
/// The validation layers say whether anything in use was destroyed.
fn lost(data: std::path::PathBuf) -> Vec<String> {
    let app = AndroidApp::new(data);
    let activity = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = Player::connect(activity).and_then(|mut p| p.start_song()) {
            eprintln!("INFO xr_desktop: player stopped: {e}");
        }
    });
    let host = pulsefire::xr_app::run(app);
    eprintln!("INFO xr_desktop: host returned {host:?}");
    host.err().into_iter().collect()
}

/// Sound and the player's own lag, then the picture after the sound, ms. Late enough
/// that nothing would be Perfect on Normal without the calibration.
const INPUT_MS: i64 = 70;
const PICTURE_MS: i32 = 30;

/// No profile at all: calibrate, learn, play a song, and find it on disk.
fn first_launch(data: std::path::PathBuf, fast: bool) -> Vec<String> {
    let app = AndroidApp::new(data.clone());
    let activity = app.clone();
    let player = std::thread::spawn(move || {
        let r = Player::connect(activity.clone()).and_then(|mut p| p.first_session(INPUT_MS, PICTURE_MS));
        activity.post(MainEvent::Pause);
        activity.post(MainEvent::Destroy);
        r
    });
    let host = pulsefire::xr_app::run(app);
    eprintln!("INFO xr_desktop: host returned {host:?}");
    if let Err(e) = host {
        return vec![e];
    }
    let r = match player.join().expect("player thread") {
        Ok(r) => r,
        Err(e) => return vec![e],
    };
    eprintln!("INFO xr_desktop: {r:?}");
    let mut bad = Vec::new();
    let mut need = |ok: bool, what: &str| {
        if !ok {
            bad.push(what.to_string());
        }
    };
    need(r.check.hits == 8 && r.check.misses == 0, "calibration check: 8 of 8 hit");
    need(r.check.median_ms.abs() < 8.0, "calibration check centred");
    need(r.tutorial.hits >= 60 && r.tutorial.misses * 20 <= r.tutorial.hits as u32, "tutorial: every lesson hit");
    need((r.yaw_deg - HEAD_YAW_DEG).abs() < 1.0, "the first target turned the arena to the player");
    need(r.run.hits >= 100 && r.run.misses * 20 <= r.run.hits as u32, "song: hardly any misses");
    need(r.run.median_ms.abs() < 8.0, "song: median timing error under 8 ms");
    need(r.clock_step_ms < 2.0, "steady song clock");
    if fast {
        need(paced(&r.pace), PACED);
        need(prompt(&r.pace), PROMPT);
    }

    // What the next launch would load.
    let (p, note) = pulsefire_game::profile::load(&data.join("profile.txt"));
    eprintln!("INFO xr_desktop: profile {note:?}");
    let near = |k: Key, want: i64| (i64::from(p.settings.get(k)) - want).abs() <= 6;
    need(p.calibrated && p.tutorial_done, "profile: calibrated and tutorial done");
    need(near(Key::InputOffset, INPUT_MS), "profile: input offset is the player's lag");
    need(near(Key::VisualOffset, i64::from(PICTURE_MS)), "profile: visual offset");
    need(p.settings.get(Key::FireButton) == 1, "profile: FIRE = GRIP");
    need(p.settings.get(Key::FirePoint) == 4, "profile: PULL = 70%");
    match p.record(&r.song, Difficulty::Normal) {
        None => need(false, "profile: the song's record"),
        Some(rec) => {
            eprintln!("INFO xr_desktop: record {rec:?}");
            need(Some(rec.grade) == r.grade && rec.stars > 0 && rec.plays == 1, "profile: the grade shown, with stars");
            match replayed(&data, &r.song) {
                Ok(score) => need(score == rec.score, "replay: plays back to the recorded score"),
                Err(e) => need(false, &format!("replay: {e}")),
            }
        }
    }
    bad
}

/// Score of the song's saved Normal replay, judged again from its inputs.
fn replayed(data: &std::path::Path, song: &str) -> Result<u64, String> {
    let file = data.join(pulsefire_game::profile::replay_file(song, Difficulty::Normal));
    let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let replay = pulsefire_core::replay::Replay::from_bytes(&bytes).map_err(|e| format!("{e:?}"))?;
    let spec = *pulsefire_audio::song::CATALOGUE.iter().find(|s| s.id == song).ok_or("unknown song")?;
    let prep = pulsefire::songbank::Prepared::build(spec, pulsefire::harness::RATE);
    let (score, _) = replay.play_back(prep.chart(Difficulty::Normal)).map_err(|e| format!("{e:?}"))?;
    Ok(score.score)
}
