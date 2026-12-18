//! Linux stand-ins that let the Quest host (`xr_app`, `audio_out`) run
//! unchanged against a desktop OpenXR runtime (feature `xr-desktop`).
//!
//! * [`android`]: the few `android-activity` types the XR loop uses; the
//!   activity's life cycle is scripted.
//! * [`audio`]: the few `ndk::audio` types `audio_out` uses; a thread plays
//!   the part of the AAudio device in real time.
//! * [`player`]: a scripted player that holds Monado's simulated headset and
//!   controllers over its `remote` driver.
//!
//! `bin/xr_desktop.rs` puts them together and `tools/xr_desktop.sh` runs it
//! against Monado, in CI too. Nothing here is in the Android build.

pub mod android;
pub mod audio;
pub mod player;
