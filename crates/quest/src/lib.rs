//! Pulsefire Quest host.
//!
//! The pure modules (`beat`, `pulse`, `stats`, `trigger`) compile on every target and are unit
//! tested on Linux in CI. The OpenXR/Vulkan runtime only builds for Android.

pub mod anchor_source;
pub mod app;
pub mod audio_route;
pub mod beat;
pub mod buffer_tuner;
#[cfg(any(test, all(target_os = "android", feature = "fault-injection")))]
mod fault;
pub mod finale;
pub mod foveation;
pub mod game;
pub mod handloss;
pub mod haptics;
pub mod input_poll;
pub mod lifecycle;
#[cfg(any(test, feature = "desktop"))]
pub mod harness;
pub mod math;
pub mod mesh;
pub mod perf;
pub mod pulse;
pub mod runlog;
pub mod scenery;
pub mod show;
pub mod songbank;
pub mod stats;
pub mod transport;
pub mod trigger;

#[cfg(target_os = "android")]
mod audio_out;
#[cfg(any(target_os = "android", test))]
mod save_order;
#[cfg(any(target_os = "android", feature = "desktop"))]
pub mod render;
#[cfg(target_os = "android")]
mod xr_app;

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("pulsefire"),
    );
    std::panic::set_hook(Box::new(|info| {
        log::error!("panic: {info}");
    }));
    // The commit a CI build was made from; "local" elsewhere.
    log::info!("pulsefire {} ({}) starting", env!("CARGO_PKG_VERSION"), option_env!("GITHUB_SHA").map_or("local", |s| s.get(..9).unwrap_or(s)));
    if let Err(e) = xr_app::run(app) {
        log::error!("fatal: {e}");
    }
    log::info!("pulsefire exited");
}
