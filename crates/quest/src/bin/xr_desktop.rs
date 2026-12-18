//! Runs the Quest host (`xr_app`) on Linux against Monado with a scripted
//! player, and fails if the session does not go as a player would expect.
//! Start it with `tools/xr_desktop.sh`.

use pulsefire::desktop::android::{AndroidApp, MainEvent};
use pulsefire::desktop::player::{Player, AIM_ANGLE_DEG, HEAD_YAW_DEG};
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
    let data = std::path::PathBuf::from(std::env::args().nth(1).expect("usage: xr_desktop DATA_DIR"));
    log::set_logger(&Stderr).unwrap();
    log::set_max_level(log::LevelFilter::Info);

    // A player past the first session, who stands off-centre.
    let mut p = Profile { calibrated: true, tutorial_done: true, ..Default::default() };
    p.settings.set(Key::RecentreOnStart, 1);
    p.settings.set(Key::AimAngle, AIM_ANGLE_DEG as i32);
    std::fs::create_dir_all(&data).expect("data dir");
    pulsefire_game::profile::save(&data.join("profile.txt"), &p).expect("write profile");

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
                if polled {
                    need(r.median_ms.abs() < 8.0, "median timing error under 8 ms");
                } else {
                    need((0.0..60.0).contains(&r.median_ms), "median timing error within one 20 Hz frame");
                }
            }
            Err(e) => bad.push(e),
        }
    }
    for b in &bad {
        eprintln!("ERROR xr_desktop: FAILED {b}");
    }
    std::process::exit(i32::from(!bad.is_empty()));
}
