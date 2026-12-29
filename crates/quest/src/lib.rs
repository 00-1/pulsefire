//! Pulsefire Quest host.
//!
//! The pure modules (`beat`, `pulse`, `stats`, `trigger`) compile on every target and are unit
//! tested on Linux in CI. The OpenXR/Vulkan runtime builds for Android, and with
//! `xr-desktop` for Linux so that it can run against Monado.

pub mod air_tone;
pub mod anchor_source;
pub mod app;
#[cfg(any(test, target_os = "android", feature = "xr-desktop"))]
mod audio_recovery;
pub mod audio_route;
pub mod beat;
pub mod blaster;
pub mod boss;
pub mod buffer_tuner;
pub mod danger;
pub mod debris;
pub mod enemies;
#[cfg(any(test, all(any(target_os = "android", feature = "xr-desktop"), feature = "fault-injection")))]
mod fault;
pub mod finale;
pub mod finale_tone;
pub mod fireworks;
pub mod foveation;
pub mod frame_graph;
pub mod game;
pub mod handloss;
pub mod haptics;
pub mod beat_tone;
pub mod break_tone;
pub mod charge_tone;
pub mod count_tone;
pub mod fall_tone;
pub mod ghost_tone;
pub mod hold_tone;
pub mod life_tone;
pub mod lost_tone;
pub mod mark_tone;
pub mod ms_tone;
pub mod shock_tone;
pub mod spark_tone;
pub mod input_poll;
pub mod latch;
pub mod lifecycle;
#[cfg(any(test, feature = "desktop"))]
pub mod harness;
pub mod math;
pub mod mesh;
#[cfg(any(test, target_os = "android", feature = "desktop"))]
mod ride_cull;
mod obstacle_audio;
pub mod obstacles;
pub mod perf;
pub mod platform;
pub mod progress_tone;
pub mod pulse;
pub mod quality;
pub mod reward_preview;
pub mod runlog;
pub mod scenery;
pub mod show;
pub mod song_perf;
pub mod songbank;
pub mod stats;
pub mod terrain;
pub mod title;
pub mod title_tone;
pub mod torn_tone;
pub mod tracer_tone;
pub mod wave_tone;
pub mod transport;
pub mod trigger;
mod xr_clock;
#[cfg(any(target_os = "android", feature = "xr-desktop", test))]
mod pipeline_cache;

#[cfg(any(target_os = "android", feature = "xr-desktop"))]
mod audio_out;
#[cfg(all(not(target_os = "android"), feature = "xr-desktop"))]
pub mod desktop;
#[cfg(any(target_os = "android", feature = "xr-desktop", test))]
mod save_order;
#[cfg(any(target_os = "android", feature = "xr-desktop", test))]
mod slots;
mod spread;
#[cfg(test)]
mod steady_alloc;
#[cfg(test)]
mod monkey;
#[cfg(test)]
mod gpu_budget;
#[cfg(any(target_os = "android", feature = "desktop"))]
pub mod render;
#[cfg(any(target_os = "android", feature = "xr-desktop"))]
pub mod xr_app;
#[cfg(any(test, target_os = "android", feature = "xr-desktop"))]
mod xr_exit;
#[cfg(any(test, target_os = "android", feature = "xr-desktop"))]
mod reference_space;

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("pulsefire"),
    );
    let dir = app.internal_data_path();
    std::panic::set_hook(Box::new(move |panic| {
        use std::io::Write;
        // Never print the payload. It may include user data.
        let info = panic.location().map_or_else(|| "unknown".to_owned(), |loc| {
            let file = loc.file().rsplit('/').next().unwrap_or("unknown");
            format!("{file}:{}", loc.line())
        });
        log::error!("panic: {info}");
        let trace = std::backtrace::Backtrace::force_capture();
        let report = format!("panic: {info}\n{trace}\n");
        for line in report.lines().skip(1).take(80) {
            log::error!("trace {line}");
        }
        if let Some(dir) = &dir {
            if let Ok(mut file) = std::fs::File::create(dir.join("last-panic.txt")) {
                let _ = file.write_all(report.as_bytes()).and_then(|_| file.sync_all());
            }
        }
    }));
    // The commit a CI build was made from; "local" elsewhere.
    log::info!("pulsefire {} ({}) starting", env!("CARGO_PKG_VERSION"), option_env!("GITHUB_SHA").map_or("local", |s| s.get(..9).unwrap_or(s)));
    if let Err(e) = xr_app::run(app) {
        log::error!("fatal: {e}");
    }
    log::info!("pulsefire exited");
}
