# Quest 3 foundations · 2026-12-18

Start with a small native stereo renderer and an independently testable sequencer. The highest-risk integration is relating a controller edge to the sound reaching the player. Prove that with a metronome and one target before committing to an engine. See the [proposed architecture](../ARCHITECTURE.md).

## What can transfer from the owner's games

Source review only. Links pin the revisions inspected. No code, music or assets imported.

* [Brickmap graphics](https://github.com/00-1/brickmap/blob/925a1e9c9a31a9a5f5ef35998346ff1a92d55510/crates/bm-render/src/gfx.rs) selects a wgpu adapter compatible with a window surface and owns presentation. XR hands us a device choice and swapchain images with explicit lifetimes. Keeping that renderer would require splitting presentation, adapting shaders for stereo and profiling the full-screen passes twice. A bounded arena of instanced targets gives little reason to pay for voxel world simulation or chunk meshing yet.
* Scraped Again lives **inside Brickmap**. Its [survey beam](https://github.com/00-1/brickmap/blob/925a1e9c9a31a9a5f5ef35998346ff1a92d55510/crates/scraped-again/src/beam.rs) separates intersection and fade math from a bright overlay after [palette mapping](https://github.com/00-1/brickmap/blob/925a1e9c9a31a9a5f5ef35998346ff1a92d55510/crates/scraped-again/src/palettes.rs). Use a muted arena material and reserve bright values for imminent targets and short, depth-tested tracers. Start with vertex colours to avoid a full-screen palette pass. Keep a tracer's lifetime independent of the one-shot hit query.
* Its [seeded drone](https://github.com/00-1/brickmap/blob/925a1e9c9a31a9a5f5ef35998346ff1a92d55510/crates/scraped-again/src/audio.rs) produces stereo frames with no device dependency. The [cpal adapter](https://github.com/00-1/brickmap/blob/925a1e9c9a31a9a5f5ef35998346ff1a92d55510/crates/scraped-again/src/audio_native.rs) reads atomic controls per block. Keep this split for offline renders and gain changes. Silent fallback is useful for screenshots but would invalidate scored play.
* [Goblin Gold's score generator](https://github.com/00-1/brickmap/blob/925a1e9c9a31a9a5f5ef35998346ff1a92d55510/crates/goblin-gold/src/synth.rs) checks seeded sixteenth-note events against fixtures. Adopt event fixtures for original patterns. Derive drum events and target times from one schedule, then thin the targets for easier charts. Compare integer events exactly and test DSP separately for finite output, peaks and silence.
* The separate [scraped Android bridge](https://github.com/00-1/scraped/blob/44ecbc38889c3c4f89412e286779c9b7ab67de94/crates/android/src/lib.rs) dispatches JSON to a text game. Its [animated backdrop](https://github.com/00-1/scraped/blob/44ecbc38889c3c4f89412e286779c9b7ab67de94/crates/android/src/atmosphere.rs) scales tiny frames of subtle light behind text. Borrow the contrast discipline for song selection. I found no dedicated audio implementation in that tree. Keep JSON at load/save boundaries.

## Slime Void

The likely match is Brento's [Steam listing](https://store.steampowered.com/app/4937140/Slime_Void/) and linked [browser playtest by Brentoo](https://brentoo.itch.io/slimevoid). The developer describes a top-down action roguelite. The credits distinguish movement swooshes, weapon changes, bow release, metal impacts, splatter and level-up sounds. That suggests distinct cues for action, material and reward. These are credited recordings. The sources establish neither procedural synthesis nor a physics model. I did not play or audition the build.

Test the following original response on a repeatable burst of eight shots at 120 BPM, first spaced a beat apart and then a sixteenth apart (125 ms).

1. On every edge, give the cosmetic barrel a short backward impulse and play a dry noise click. Keep the tracked ray and camera stable. On hit, displace the target shell along the impact vector, leaving its hit volume unchanged.
2. Compare a critically damped return with a lightly underdamped one. Integrate by elapsed time, cap stacked displacement and require the shell to settle within 5% by the next rapid shot. Replay at 90 and 120 Hz and compare the displacement at equal times.
3. Add a falling sine plus filtered noise for soft hits, two short inharmonic resonances for hard hits and a separate pitched accent for streak milestones. Bound voices and trim tails before masking the next beat. Randomise timbre from the event ID while keeping onset fixed. Blind-test hit versus miss with visuals off, then check that players can still follow the kick in a dense burst.

## Native stack decision

| Boundary | First choice and evidence | Tradeoff to revisit |
| --- | --- | --- |
| Android | Gradle wrapper, NativeActivity via android-activity, cargo-ndk producing arm64-v8a JNI libraries. [cargo-ndk](https://github.com/bbqsrc/cargo-ndk) supports Android output directories. | More scaffolding than cargo-apk, but direct control over merged manifest, loader AAR, assets and signing. Pin NDK, Rust, Gradle and dependencies after the first working build. |
| XR | Rust openxr with the [Khronos Android loader AAR](https://github.com/KhronosGroup/OpenXR-SDK/blob/main/CHANGELOG.SDK.md). Load one loader, initialise with VM and Android context before extension enumeration. | Verify runtime discovery on Quest after inspecting the merged manifest and APK. Avoid mixing static and packaged loaders. |
| Graphics | ash and XR_KHR_vulkan_enable2 following the [openxrs stereo example](https://github.com/Ralith/openxrs/blob/master/openxr/examples/vulkan.rs). | Explicit barriers and resource retirement cost engineering time. Reconsider wgpu if importing runtime images and selecting the XR device prove straightforward in a pinned version. |
| Audio | Direct NDK AAudio to expose [frame timestamps](https://developer.android.com/ndk/reference/group/audio) and stream configuration. Follow [Android low latency guidance](https://developer.android.com/games/sdk/oboe/low-latency-audio). | Own stream recovery in Rust. Consider Oboe for device quirks if measurements justify a C++ bridge. |

These are integration hypotheses. No runtime support, latency, thermals or refresh rates were measured.
