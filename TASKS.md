# Tasks
## Todo
- [ ] AAudio — gate playback on lifecycle, move stream reopen and song generation off the XR thread, handle exclusive failure with shared fallback and test disconnect on Quest.
- [ ] Replay determinism — compare combo and score across syncs straddling miss deadlines and later hits. Define stable outcome ordering with late grace.
- [ ] Reconcile core and GAME_DESIGN timing windows, multiplier tiers, grades and health with boundary fixtures.
- [ ] Profile audio callback tails under simultaneous SFX refill and music load. Verify no schedule destruction on the callback thread.
- [ ] Quest Vulkan cleanup — own partial allocations and destroy handles on setup and frame errors. Test failed submit, loss and Activity recreation.
- [ ] Quest profiling — move swapchain setup before first frame wait, compare cold and steady 90 Hz pacing, verify tracking recovery and held triggers across pause on device.
- [ ] Audio clock tests — reject stale and discontinuous anchors, reset stream epoch and rebuild schedules on rate changes before scoring.
- [ ] Desktop flat debug mode: headless render to PNG screenshot artifact in CI.
- [ ] Auto-charter (GAME_DESIGN §5, M2): salience-tagged sequencer events -> Easy/Normal/Hard/Expert `.pfc` charts with spacing/density/lane/hand rules, seeded PCG, exact fixture tests.
- [ ] Song set (GAME_DESIGN §6, M2/M7): full synth voice set + section template; First Light and Glasswork first, then the other six; WAV renders as CI artifacts.
- [ ] Quest juice (GAME_DESIGN §8, M3): procedural shot/hit/miss SFX through bounded one-shot queue, haptic table, shell spring (w=60, z=0.75, 1 ms substep), 90 ms tracers, particle cap 512.
- [ ] Pause/resume (GAME_DESIGN §7, M4): rewind 2 beats + 4-beat count-in, gate reset, unjudged notes re-armed, clock epoch rebuild on stream recreation.
- [ ] Calibration + tutorial (GAME_DESIGN §7, M6): tap-along input offset (median, MAD<=25 ms), flash visual offset, per-audio-route storage; First Light tutorial steps.
- [ ] Performance HUD + logcat stats line (GAME_DESIGN §10, M8).
## In progress
- [ ] Astra (2026-12-18) — AAudio — select loop origin by presentation frame across queued audio. Test repeated anchors and count-in boundaries.
- [ ] Claude worker 4 (2026-12-18 11:45) — Core rules beyond taps (GAME_DESIGN §2-4, M1): twin, hold (ticks, tube, break), burst pips in chart v1 + judge + score; replay `.pfr` record/playback bit-exact test; auto-charter emitting them.
- [ ] Claude worker 3 (2026-12-18 12:00) — Front end, headless `pulsefire-game` crate (GAME_DESIGN §7, M5): menu state machine (title, song select, difficulty and No-Fail, pause, results, settings), laser-pointer panel UI as world-space quads with a built-in bitmap font, atomic profile save, stars and unlocks, Linux tests. Quest wiring after worker 1's gameplay lands.
- [ ] Claude worker 1 (2026-12-18) — Android APK skeleton: Gradle + NativeActivity cdylib (`uk.home.pulsefire`), Khronos OpenXR loader AAR, CI job building arm64 debug APK artifact; then OpenXR session + Vulkan stereo clear if time allows.
- [ ] Claude worker 2 (2026-12-18) — Cargo workspace + `pulsefire-core` crate (tempo map, text chart format + validation, judgement windows, multi-hand shot resolution, score/combo/grades) + `pulsefire-audio` crate (procedural synth/sequencer, song-derived charts, offline WAV render), with Linux CI tests and WAV artifact.
- [ ] Claude worker 1 (2026-12-18 11:30) — AAudio low-latency output stream in crates/quest with timestamp anchors, XR-time mapping, beat-locked visuals from the audio clock, procedural shot/hit clicks via SPSC queue.
- [ ] Claude worker 1 (2026-12-18 11:35) — Quest gameplay: GLSL shaders (NDK glslc in build.rs), instanced multiview renderer (targets, tracers, controllers, arena), aim poses, chart playback + core judgement/score on device.
## Done
- [x] Astra (2026-12-18 11:20) — [First review](docs/reviews/astra-20261218-1120.md), priority fixes and CI validation.
- [x] Claude worker 1 (2026-12-18) — Game design doc: docs/GAME_DESIGN.md (core loop, mechanics, note types, scoring, progression, levels, art + audio direction).
- [x] Astra (2026-12-18) — Research OpenXR trigger transitions across focus changes and test per-hand shot filtering.
- [x] Astra (2026-12-18) — Research: study 00-1/brickmap and 00-1/scraped (audio, visuals, engine reuse fit for Quest/OpenXR), Slime Void (feel, physics, sound), and the best native Rust stack for Quest 3 (OpenXR loader, Vulkan, AAudio, build tooling). Write docs/research/00-foundations.md and propose an architecture in docs/ARCHITECTURE.md.
