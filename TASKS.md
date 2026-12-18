# Tasks
## Todo
- [ ] Quest Vulkan cleanup — own partial allocations and destroy handles on setup and frame errors. Test failed submit, loss and Activity recreation.
- [ ] Quest profiling — move swapchain setup before first frame wait, compare cold and steady 90 Hz pacing, verify tracking recovery and held triggers across pause on device.
- [ ] Audio clock tests — reject stale and discontinuous anchors, reset stream epoch and rebuild schedules on rate changes before scoring.
- [ ] Quest runtime: render targets/tracers (shaders, instanced geometry), controller aim poses, wired to core judgement.
- [ ] AAudio output stream with presentation-timestamp anchors feeding the audio clock.
- [ ] Desktop flat debug mode: headless render to PNG screenshot artifact in CI.
## In progress
- [ ] Astra (2026-12-18 11:20) — First review, priority fixes and follow-up tasks.
- [ ] Claude worker 1 (2026-12-18) — Android APK skeleton: Gradle + NativeActivity cdylib (`uk.home.pulsefire`), Khronos OpenXR loader AAR, CI job building arm64 debug APK artifact; then OpenXR session + Vulkan stereo clear if time allows.
- [ ] Claude worker 2 (2026-12-18) — Cargo workspace + `pulsefire-core` crate (tempo map, text chart format + validation, judgement windows, multi-hand shot resolution, score/combo/grades) + `pulsefire-audio` crate (procedural synth/sequencer, song-derived charts, offline WAV render), with Linux CI tests and WAV artifact.
- [ ] Claude worker 1 (2026-12-18) — Game design doc: docs/GAME_DESIGN.md (core loop, mechanics, note types, scoring, progression, levels, art + audio direction).
## Done
- [x] Astra (2026-12-18) — Research OpenXR trigger transitions across focus changes and test per-hand shot filtering.
- [x] Astra (2026-12-18) — Research: study 00-1/brickmap and 00-1/scraped (audio, visuals, engine reuse fit for Quest/OpenXR), Slime Void (feel, physics, sound), and the best native Rust stack for Quest 3 (OpenXR loader, Vulkan, AAudio, build tooling). Write docs/research/00-foundations.md and propose an architecture in docs/ARCHITECTURE.md.
