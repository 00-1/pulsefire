# Pulsefire — project brief (read first, every session)

A **VR rhythm shooting game for Meta Quest 3**, built native. A fully fleshed-out game, not a tech demo.

## Owner's goals
- Target **Quest 3 hardware** (Snapdragon XR2 Gen 2, Android, OpenXR). Native code: **Rust** preferred (OpenXR via `openxr` crate, Vulkan via `ash`/`wgpu`, Android NativeActivity via `cargo-apk`/`xbuild` or a hand-rolled Gradle wrapper). No web app / WebXR.
- **Responsiveness first**: low input-to-photon latency, stable 90 Hz (try 120 Hz), audio latency minimised (AAudio low-latency / Oboe-style exclusive mode), hit-judgement timing measured against the audio clock, not frame time. Measure and log it.
- Inspiration / possible engine: the owner's repos **00-1/brickmap** (Rust voxel engine, WGSL) and **00-1/scraped** ("Scraped Again", Rust game) — study their audio and visuals; reuse code or the engine directly if appropriate, and change the engine where needed (work in this repo; vendor or depend by git). Also study the game **"Slime Void"** (find it; its physics and sounds are very good) for feel, juice and procedural sound ideas.
- Full game: menus, song select, several levels/songs with charts, difficulty levels, scoring/combo/grades, progression and unlocks, settings (handedness, offsets, comfort), calibration (audio/visual offset), tutorial, saving, polish (haptics, particles, screen-space feedback, procedural SFX), performance HUD.
- Music: only content we can legally ship — original/procedurally generated music (a built-in synth/sequencer is ideal and fits "procedural sound"), or CC0/CC-BY tracks with attribution recorded in CREDITS.md. Charts can be authored in a text format and/or auto-generated from the sequencer.

## Owner rule: minimal text, no prose (18 Dec)
- In-game text is minimal: numbers, short labels, icons and symbols. No prose, no story text, no paragraphs, no dialogue, no lore, no long tutorial text.
- Teach by doing (show, don't tell): the tutorial uses demonstration, highlighting and feedback, not instructions to read.
- Menus: icon-led, a word or two per item at most. Results screens: numbers and grades.

## Rules for agents
- Work in small, reviewed steps. Keep `STATUS.md` (what exists, what works, what's verified on device vs only in CI) and `TASKS.md` (claimable task list) current. Claim a task by moving it to "In progress" with your session date before starting; push often to avoid clashes (rebase on conflicts, never force-push main).
- **Builds and tests run in GitHub Actions** (APK artifact for arm64 Quest + desktop build/tests for logic). Keep CI green. Desktop (Linux) build of the non-XR core so logic, audio and timing can be tested headless.
- Nothing has been tested on a headset until the owner sideloads an APK; say so honestly in STATUS.md. Build a desktop "flat" debug mode for screenshots in CI where possible.
- No secrets in the repo. Package id `uk.home.pulsefire`. Licence: keep code under the owner's control (MIT unless told otherwise).
- Research and review passes are expected regularly: write them to `docs/research/` and `docs/reviews/`.
- Calibrate claims: separate verified from guessed.
