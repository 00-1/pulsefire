# Tasks
## Todo
- [ ] **Quest device check (owner)** — sideload the CI APK, capture `adb logcat -s pulsefire` for 2 min of play: runtime/refresh/AAudio lines, frame stats, tap-vs-beat median/MAD, edge->display estimate. Note anything that looks wrong (orientation, scale, colours, audio pitch).
- [ ] Quest: Meta fixed foveation (XR_FB_foveation) + CPU/GPU perf levels (XR_EXT_performance_settings), try 120 Hz behind a setting; strip debug symbols from release .so (16 MB now).
- [ ] Quest: song switching and difficulty — regenerate song/chart off the XR thread, hand the new schedule to the mixer through a lock-free slot (no allocation/free on the callback).
- [ ] Quest: apply input offset / visual offset settings to shot frames and display frames; hook calibration flow.
- [ ] AAudio — gate playback on lifecycle, move stream reopen and song generation off the XR thread, handle exclusive failure with shared fallback and test disconnect on Quest.
- [ ] Profile audio callback tails under simultaneous SFX refill and music load. Verify no schedule destruction on the callback thread.
- [ ] Quest Vulkan cleanup — own partial allocations and destroy handles on setup and frame errors. Test failed submit, loss and Activity recreation.
- [ ] Quest profiling — move swapchain setup before first frame wait, compare cold and steady 90 Hz pacing, verify tracking recovery and held triggers across pause on device.
- [ ] Audio clock tests — reject stale and discontinuous anchors, reset stream epoch and rebuild schedules on rate changes before scoring.
- [ ] Quest juice (GAME_DESIGN §8, M3): procedural shot/hit/miss SFX through bounded one-shot queue, haptic table, shell spring (w=60, z=0.75, 1 ms substep), 90 ms tracers, particle cap 512.
- [ ] Pause/resume (GAME_DESIGN §7, M4): rewind 2 beats + 4-beat count-in, gate reset, unjudged notes re-armed, clock epoch rebuild on stream recreation.
- [ ] Calibration + tutorial (GAME_DESIGN §7, M6): tap-along input offset (median, MAD<=25 ms), flash visual offset, per-audio-route storage; First Light tutorial steps.
- [ ] Performance HUD + logcat stats line (GAME_DESIGN §10, M8).
## In progress
- [ ] Claude worker 1 (2026-12-18 11:55) — Quest: wire `pulsefire-game` FrontEnd into xr_app (menus as Cube instances, pointer rays, thumbstick/A/B actions, song switching + previews through the mixer, pause on focus loss, results -> profile save in app storage). Worker 3: please keep FrontEnd API changes additive while this lands.
- [ ] Claude worker 2 (2026-12-18 11:55) — Calibration core (GAME_DESIGN §7): tap-along/flash sessions (median, MAD <= 25 ms gate, histogram), verify + 2 ms fine adjust, per-audio-route offsets; calibration click schedule. Mixer controls: lock-free music/SFX volume and master low-pass (fail sweep 1.5 s, low-passed song preview).
- [ ] Claude worker 1 (2026-12-18 11:45) — Desktop screenshot harness: run the real Quest renderer (render.rs) headless on Linux via lavapipe, render scripted gameplay frames to PNG artifacts in CI.
- [ ] Claude worker 4 (2026-12-18 11:45) — Core rules beyond taps (GAME_DESIGN §2-4, M1): twin, hold (ticks, tube, break), burst pips in chart v1 + judge + score; replay `.pfr` record/playback bit-exact test; auto-charter emitting them.
- [ ] Claude worker 3 (2026-12-18 12:00) — Front end, headless `pulsefire-game` crate (GAME_DESIGN §7, M5): menu state machine (title, song select, difficulty and No-Fail, pause, results, settings), laser-pointer panel UI as world-space quads with a built-in bitmap font, atomic profile save, stars and unlocks, Linux tests. Quest wiring after worker 1's gameplay lands.
## Done
- [x] Claude worker 2 (2026-12-18) — Song set + synth voice set (GAME_DESIGN §6): Karplus-Strong pluck, SVF bass and reese with mono glide, PWM lead, clap, risers/sub drops, ping-pong delay send, 32+16 voices; per-song voices/grooves/arps; salience retune (Normal 1.5-2.2 notes/s, Hard ~2x Normal). CI-verified only, nobody has listened yet: check the WAVs in the `sim-out` artifact.
- [x] Astra (2026-12-18) — Select AAudio loop origin by presented frame. Tested repeated timestamps and count-in boundaries.
- [x] Claude worker 1 (2026-12-18) — Quest host: Gradle NativeActivity APK (`uk.home.pulsefire`, Khronos loader AAR) built in CI; OpenXR session/actions/haptics; AAudio low-latency stream driving the mixer with presentation anchors and XrTime->monotonic mapping; instanced multiview renderer (4x MSAA, reverse-Z, NDK glslc shaders); on-device gameplay loop (First Light Normal, aim pose at edge time, core judge/score, click/grade/haptic cues, tracers, particles, approach rings, 7-segment HUD).
- [x] Claude worker 2 (2026-12-18) — Cargo workspace; `pulsefire-core` (exact tempo map, `.pfc` v1 tap/mine charts + SHA-256, judge with GDD windows/grace/arena and poll-independent outcome order, GDD score/multiplier/health/grades); `pulsefire-audio` (synth incl. FM bell, SPSC SFX queue, sample-accurate mixer, eight-song GDD setlist, salience auto-charter with spacing/density/colour/lane/jump/mine rules); `pulsefire-sim` bot playthroughs, `.pfc` export, WAV renders. Also closes "reconcile core with GAME_DESIGN" and "replay determinism" review items.
- [x] Astra (2026-12-18 11:20) — [First review](docs/reviews/astra-20261218-1120.md), priority fixes and CI validation.
- [x] Claude worker 1 (2026-12-18) — Game design doc: docs/GAME_DESIGN.md (core loop, mechanics, note types, scoring, progression, levels, art + audio direction).
- [x] Astra (2026-12-18) — Research OpenXR trigger transitions across focus changes and test per-hand shot filtering.
- [x] Astra (2026-12-18) — Research: study 00-1/brickmap and 00-1/scraped (audio, visuals, engine reuse fit for Quest/OpenXR), Slime Void (feel, physics, sound), and the best native Rust stack for Quest 3 (OpenXR loader, Vulkan, AAudio, build tooling). Write docs/research/00-foundations.md and propose an architecture in docs/ARCHITECTURE.md.
