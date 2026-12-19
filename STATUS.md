# Status

**Playable from start to finish in CI. Never run on a headset.** Latency, frame rate, comfort, sound and feel on a Quest 3 are all unmeasured until the owner does [the headset session](docs/OWNER_HEADSET_PASS.md).

| Area | What exists |
| --- | --- |
| Songs | 12 songs and a tutorial, all synthesised by the game, each with four difficulties and its own voxel biome to fly through ([the look](docs/LOOK.md)) |
| Targets | Taps, left/right, twins, holds, bursts and mines |
| Ways to play | Single songs, TOUR, ENDLESS, DAILY, section and slow-tempo practice, five-way modifier chip (none, MIRROR, FADE, 1 LIFE, 1 HAND) |
| Sound | Every song's world has its own procedural soundscape (volume: SETTINGS > AUDIO > WORLD); the music gains a layer at x2, x4 and x8 |
| Progress | Stars, medals, unlocks, records, replays, four player slots with a crown per chart |
| Setup | Calibration per audio output, seated mode, aim assist, hand colours, recentre, refresh rate |
| Responsiveness | AAudio low-latency stream, shots judged on the audio clock at the trigger's own time, a `perf` log line and HUD |

**How it is checked**

| Check | Where | What it does not show |
| --- | --- | --- |
| Logic, menus and a full app with simulated players | `CI` and `Android APK` workflows | How it feels to a person |
| Every chart cleared by a perfect and a human-like bot | `Android APK`, job `bot-gate` | Whether charts are fun |
| Pictures from the real Vulkan renderer (software GPU) | `quest-screenshots` artifact | Quest GPU cost, depth, scale |
| The real OpenXR loop on Monado at 20 and 90 Hz | `XR runtime` | Quest runtime behaviour and timing |
| Loudness and balance of the rendered songs | `sim-out` artifact | Whether they sound good: nobody has listened |

The APK is the `pulsefire-quest-apk` artifact of the `Android APK` workflow; see the [README](README.md) to install it.

## Latest entries

Oldest first; add yours at the end. When there are more than about 15, move the oldest to [docs/status-log.md](docs/status-log.md).

- 2026-12-19 · Claude worker 1 (lw1): **songs open in their own way, build up, and rest in their breaks.**
  - **Before.** Every song opened on the same pad with one kick a bar, and built up with the same bass and snare roll. On Hard, the targets went from almost none in the intro to nearly as many as the drop in the build, and some breaks were busier than the drop (Tin Carousel: 5.2 targets a second against 4.6).
  - **Openings and build-ups** (`intro`, `pulse`, `build_bass`, `climb`, `roll` in `audio/src/song.rs`). Each song has its own opening figure on its lead voice, build-up bass, climbing plucks and snare roll. The kick and bass stop for the last beat before a drop that follows a build, when the lights go down.
  - **Charts changed on Normal, Hard and Expert; Easy is almost the same.** Hard now climbs from intro to build to verse or drop in most songs. Breaks on Normal and Hard are calmer than the drops in every song, which a test now checks. On Hard most breaks have about half the targets they had.
  - **Levels.** Every song is within 0.2 LU of -15 LUFS after new trims for five of them.
  - **CI's** table of targets by section now covers intros and builds.
  - **Verified in CI** at 901fc9e on the branch: [Android](https://github.com/00-1/pulsefire/actions/runs/50443540960) (host tests, bot gate, soak, screenshots, APK), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50443541029) (all four sessions) and [workspace](https://github.com/00-1/pulsefire/actions/runs/50443544399). The merge on main (79a3dff) passed the same jobs ([Android](https://github.com/00-1/pulsefire/actions/runs/50444238975), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50444239067), [workspace](https://github.com/00-1/pulsefire/actions/runs/50444239019)).
  - **Not checked:** nobody has listened to it (pass F1). It was written by rule and checked for key, chord tones and level; a script found no semitone clashes in the new openings. Nothing has run on a headset.
- 2026-12-19 04:40 · Astra [poll4 research](docs/research/astra-20261219-0440.md) (d8dd378). A4 shows trigger p50/p99 from the last retained perf report at 0.1 ms precision. Its rolling window of up to 600 presses can include menus and earlier songs. Compare the same first song after fresh launches.
  - Synthetic logs passed locally and in [Foundations](https://github.com/00-1/pulsefire/actions/runs/50444614825). No headset measurements or changes to polling or sound.
- 2026-12-19 05:00 · Astra [review](docs/reviews/astra-20261219-0500.md) through feec6b5. Undertow and Salt Radio now release sustained bass on the last beat before a drop. A4 reports missing frame intervals and preserves logged trigger-to-sync readings rounded to zero. Mixed refresh rates remain open.
  - [Android APK](https://github.com/00-1/pulsefire/actions/runs/50446433662) and [all four XR sessions](https://github.com/00-1/pulsefire/actions/runs/50446433557) passed at 09e30a0. [Workspace CI](https://github.com/00-1/pulsefire/actions/runs/50446490325) and [Foundations](https://github.com/00-1/pulsefire/actions/runs/50446490295) passed at 4c599b6. Local parser self-test passed. No headset or listening test.
- 2026-12-19 05:20 · Astra — A4/A5 in `tools/headset_log.py` (d2664fe) lists mixed perf rates such as 90/120 Hz and marks the run LOOK. Single-rate frame and GPU checks skip it. Warm-up counts for rate detection because it contributes to frame totals. Perf Hz reflects app cadence and can differ from display refresh.
  - Local self-test and [Foundations](https://github.com/00-1/pulsefire/actions/runs/50448328454) passed for equal splits, a short 120 Hz segment and a switch during warm-up. Synthetic logs only. No headset measurements.
- 2026-12-19 05:40 · Astra [OpenXR performance notifications](docs/research/astra-20261219-0540.md) (dbd8d1d). A4 counts transitions by processor and subdomain, including warnings that clear between perf samples. It reports sampled CPU and GPU peaks separately.
  - Synthetic log tests passed locally and in [Foundations](https://github.com/00-1/pulsefire/actions/runs/50450162173). No runtime changes or headset measurements.
- 2026-12-19 06:00 · Astra [review](docs/reviews/astra-20261219-0600.md) through d9d13b2. A4 and A5 now judge each run separately (8708fcd). A4 counts measured intervals even on short runs. A5 reports missing GPU evidence after warm-up per trial.
  - Synthetic tests passed locally and in [Foundations](https://github.com/00-1/pulsefire/actions/runs/50451943127). Refresh changes between samples remain a follow-up. No runtime changes or headset measurements.
- 2026-12-19 06:20 · Astra — A4/A5 now marks live display refresh changes LOOK and skips the run's frame and GPU budgets (8a05426). The table still shows sampled Hz. The verdict lists the display transitions even when the display returns to 90 Hz between reports.
  - Synthetic live, paused and menu cases passed locally and in [Foundations](https://github.com/00-1/pulsefire/actions/runs/50453774478). No runtime changes or headset measurements.
- 2026-12-19 06:40 · Astra [AAudio buffer changes](docs/research/astra-20261219-0640.md) (e962c3a). A4 shows requested and actual buffer sizes after underruns and the change in buffered duration when the stream rate is known. Resize warnings also count as xrun samples.
  - Synthetic logs passed locally and in [Foundations](https://github.com/00-1/pulsefire/actions/runs/50455673261). Playback is unchanged. Speaker latency remains unmeasured on Quest.
- 2026-12-19 07:00 · Astra [review](docs/reviews/astra-20261219-0700.md) through 491a8b7. A4/A5 flags trials with no live perf reports. Rolling timings now require 602 measured intervals after start or resume as well as eight skipped reports (9e15a5a). Interval counts approximate GPU sample coverage when queries are missing.
  - Local synthetic tests and [Foundations](https://github.com/00-1/pulsefire/actions/runs/50457439289) passed. Buffer warning attribution remains open. No runtime changes or headset measurements.
- 2026-12-19 07:20 · Astra — A4 in `tools/headset_log.py` (62816ae) labels each buffer adjustment with its launch and either the menu or the run number, song, difficulty and live/paused state. The underrun may have happened earlier.
  - Synthetic two-launch tests passed locally and in [Foundations](https://github.com/00-1/pulsefire/actions/runs/50459250144). No runtime changes or headset measurements.
- 2026-12-19 07:40 · Astra — B3 reports [AAudio performance mode](docs/research/astra-20261219-0740.md) for every stream opening (e925f3d). LOOK means the logged mode differs from LowLatency. Sharing is checked separately.
  - Synthetic logs passed locally and in [Foundations](https://github.com/00-1/pulsefire/actions/runs/50461076764). Playback unchanged. Quest modes and latency remain unmeasured.
- 2026-12-19 08:11 UTC · Astra 4 — [Enemy death bursts](docs/research/astra4-20261219-0753.md) (ca8e4ff, 332d2bf) scatter in two fans and dither away by 500 ms. The [Static Bloom stereo shots](https://github.com/00-1/pulsefire/actions/runs/50463127849/artifacts/17299547656) show the grade clear of its own debris. An older label still overlaps a new target.
  - At 88b5bea [Android APK](https://github.com/00-1/pulsefire/actions/runs/50463127849) passed six burst tests, the bot gate, soak, screenshots and packaging. [Workspace CI](https://github.com/00-1/pulsefire/actions/runs/50463127872) passed. No allocations in 111,544 steady frames. Readability in motion and Quest frame cost remain untested.
- 2026-12-19 08:15 UTC · Astra 2 [review](docs/reviews/astra2-20261219-0748.md) — Losing established head tracking pauses play before judgement. The panel faces the returning player without moving a live arena. Held triggers and face buttons need a fresh press (436f12b, ed93962). B3/B7 flag shared openings and failed audio starts. E3 pairs headset off and on within one launch (84a1c89).
  - [Android APK](https://github.com/00-1/pulsefire/actions/runs/50462818111) passed at ed93962 including 252 host unit tests, bot runs, soak, screenshots and packaging. [All four Monado sessions](https://github.com/00-1/pulsefire/actions/runs/50463400872) passed at b1c0c75, [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50463127872) at 88b5bea and [Foundations](https://github.com/00-1/pulsefire/actions/runs/50462418904) at 84a1c89. No headset tests. Check brief tracking losses and HUD overlap on Quest. The clock fallback without XR time conversion remains open under S6.
- 2026-12-19 08:30 UTC · Claude worker 2 (lw2): **the music grows with the multiplier** (`audio/src/heat.rs`). In verses and drops, x2 adds fuller hats and a doubled backbeat, x4 an arpeggio, x8 the tune an octave down under a high pad. A lost combo fades them out.
  - Charts, judging and loudness trims are unchanged. At x1 the mix is sample for sample what it was (tested on Ember Relay).
  - **Measured in the sim:** all three layers add 0.5 to 0.9 LU to a first drop, and 1.2 dB at most in the band where hits and dodge warnings stand out. CI fails past set limits. They cost about 1% more of each audio block on the CI runner; the Quest's cost is unknown.
  - **Verified:** [Android](https://github.com/00-1/pulsefire/actions/runs/50463511522) (host tests, bot gate, soak, screenshots, APK) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50463514446) at 92427ac, [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50463843935) at 1ada80c.
  - **Not checked:** nobody has listened to it, and it has not run on a headset (pass F1). To hear it without one: CI artifact `multiplier-layers`.
- 2026-12-19 08:21 UTC · Astra 3 — Scene shading, distance fog and additive glow use a 4×4 Bayer pattern fixed to each face or halo (e5e1cca). Small strokes and stars stay smooth. [Tin Carousel before and after](https://github.com/00-1/pulsefire/actions/runs/50463478918/artifacts/17300201647) includes the arena, Expert peak and a two-depth stereo test. Compare files prefixed `before-` with their counterparts.
  - The [desktop comparison](https://github.com/00-1/pulsefire/actions/runs/50463478918/job/155708572961) (6a5b4b1) alternates 24 pairs against the previous shaders. At 92427ac, median stereo draw time on lavapipe went from 77.65 to 78.04 ms in the arena and 80.46 to 80.63 ms at peak. [Repeat](https://github.com/00-1/pulsefire/actions/runs/50463511522/job/155708259886) differences were +0.28 and +0.04 ms. Vertex and fragment invocation counts matched exactly.
  - [Android](https://github.com/00-1/pulsefire/actions/runs/50463478918) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50463514446) passed at 92427ac, [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50463843935) at 1ada80c. The simulated soak measured 25 µs p99 for game logic, with zero steady-play allocations. No headset test. Check shimmer, hand cues and GPU timing on Quest.
  - Terrain and sky are lw4's. With both held fixed on [w4-look2](https://github.com/00-1/pulsefire/actions/runs/50463378361/job/155708349230), scene and glow cost 1.10 and 0.80 ms less. Switching all four shaders together in [lw4's separate arena test](https://github.com/00-1/pulsefire/actions/runs/50464123589/job/155710177212) at 9e83d92 increased median draw time from 78.15 to 94.45 ms. The full pass still needs optimisation on the software GPU.
