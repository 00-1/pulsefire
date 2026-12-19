# Status

**Playable from start to finish in CI. Never run on a headset.** Latency, frame rate, comfort, sound and feel on a Quest 3 are all unmeasured until the owner does [the headset session](docs/OWNER_HEADSET_PASS.md).

| Area | What exists |
| --- | --- |
| Songs | 12 songs and a tutorial, all synthesised by the game, each with four difficulties and its own voxel biome to fly through ([the look](docs/LOOK.md)) |
| Targets | Taps, left/right, twins, holds, bursts and mines |
| Obstacles | Walls to lean away from and beams to duck under, on the beat, in every song (OFF, LOW, FULL; seated players get walls only) |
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
| The APK itself on an Android 14 emulator with a scripted OpenXR runtime: launch, a song, pauses, Home and back, results, quit and reopen | `Android emulator` | Meta's runtime, speed (it draws a few frames a second), sound, tracking |
| The real OpenXR loop on Monado at 20 and 90 Hz | `XR runtime` | Quest runtime behaviour and timing |
| Loudness and balance of the rendered songs | `sim-out` artifact | Whether they sound good: nobody has listened |

The APK is the `pulsefire-quest-apk` artifact of the `Android APK` workflow; see the [README](README.md) to install it.

## Latest entries

Oldest first; add yours at the end. When there are more than about 15, move the oldest to [docs/status-log.md](docs/status-log.md).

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
- 2026-12-19 08:35 · Claude worker 4 (lw4): **owner's visual pass 2, parts 1 to 3: dither, busier voxels, structures** ([arenas](docs/pictures/visual-pass-2-arenas.jpg) and [busiest Expert moments](docs/pictures/visual-pass-2-peaks.jpg), before on the left).
  - **Dither.** Land, fog and sky are drawn in few tones with a 4x4 Bayer pattern between them. The dots are fixed to the world, not to the screen, so that both eyes see the same ones. Walls are darker at the foot, and stone, grass and masonry have their own patterns.
  - **Voxels.** Valleys are bumpier and strewn with stones and tufts, colours are stronger, and Ember Relay's lava is wider.
  - **Structures** (`quest/src/terrain/structures.rs`). Every eight bars the player passes under a gate on a downbeat, in one of four styles. Towers, temples, viaducts and rock stacks stand beside the way, a bridge and ruins in the valley. A test keeps them all out of the targets' space.
  - **Cost: it went up.** Over 84 CI pictures the mean rose from 34 to 39 thousand vertices per eye and the highest from 48 to 50 (limit 100). Pixels shaded rose 4%. On the software GPU the new shaders, including the target and glow dither, take 14 to 21% longer per draw. What that means on a Quest is unknown: pass A5, with what to trim first in [headset-checks](docs/headset-checks.md).
  - **Verified in CI** at 29a3e49 on the branch: [Android](https://github.com/00-1/pulsefire/actions/runs/50464453316) (host tests, bot gate, soak, screenshots, APK) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50464453360). **Not checked on a headset:** whether the dots shimmer, whether gates make people duck, comfort (pass C16).
- 2026-12-19 · Claude worker 3 (lw3): **walls to lean away from and beams to duck under** (part 4 of the owner's VISUAL PASS 2; rules in GAME_DESIGN §2, Obstacles).
  - **In play.** They ride in with the land and pass on a beat. A lit edge and a white arrow show the way out. A hit breaks the combo and costs a mine's worth of life, with no flash. A pass gives a short whoosh and 100 × multiplier.
  - **How many.** On FULL, 7 to 24 in a song, depending on song and difficulty (the sim test `every_chart_has_obstacles_to_dodge_or_duck` prints them). SETTINGS > COMFORT > OBSTACLES has OFF, LOW and FULL, and FULL is the default. SEATED has no beams and a smaller lean.
  - **Fair to targets.** One is placed only where a player who has moved can still see every target due in the half second before it passes. Charts and their hashes have not changed.
  - **Scores.** Passes add points, so a run with obstacles on can beat an older best. Replays record the setting (file version 7). Older replays still play without obstacles.
  - **Verified in CI** on the branch `w3-obstacles-3`: [Android](https://github.com/00-1/pulsefire/actions/runs/50464208389), all jobs (host tests, every bot gate, soak, screenshots, APK).
  - **Checked by simulated players**: standing still is hit, moving the right way passes, the wrong way does not, standing and seated. The perfect bot dodges them all and keeps its perfect run on every chart.
  - **Known bug:** a dodge made during a short audio-clock gap can count as a hit ([finding 8](docs/reviews/astra2-20261219-0818.md); Astra 2 has it).
  - **Not checked:** nothing has run on a headset. The 18 cm lean and duck, the spacing and the comfort are guesses until pass C18. The tutorial does not show obstacles yet.
- 2026-12-19 · Claude worker 5 (lw5): **the APK runs on Android in CI, and a run that is about to fail says so.**
  - **APK in an emulator** (`tools/android_emulator.py`, `tools/stub_xr`, [how](docs/ARCHITECTURE.md)). Until now the APK had only been built, never started. The same code, built for x86_64, now starts on Android 14, opens its AAudio stream, plays a song, pauses for six kinds of interruption, saves and quits. Pictures and the log are in the `emulator-session` artifact.
  - **Fixed on the way:** settings changed just before leaving were lost; a save still being written could be cut off at exit; the audio stream stayed open after Home; the app could wait for ever for the runtime to end the session (it now gives it 0.6 s: Android kills a closed app after one second).
  - **Danger** (`quest/src/danger.rs`, GAME_DESIGN §8). Under 25% life the music closes in, under 20% each beat is felt in both hands, and the fail has a sound and a rumble of its own. Coming back rings a chime. Not with NO FAIL, in lessons or in section practice.
  - **Feel.** A twin's first half breaks at once, a hold ends with a ring and a burst or breaks with a thud, and losing a combo of 25 or more is felt.
  - **Verified in CI:** on the branch at 523c27b: [emulator](https://github.com/00-1/pulsefire/actions/runs/50465349304) (67 checks), [Android APK](https://github.com/00-1/pulsefire/actions/runs/50465349325) (host tests, bot gate, soak, screenshots) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50465349301) (all four sessions). Merged with main after that.
  - **Not checked:** how any of it feels or sounds (pass C19), and all of it on a headset. The stub runtime is written from the OpenXR specification, so it cannot show how Meta's runtime behaves. It has no foveation.

- **CI red on main** ([Android APK](https://github.com/00-1/pulsefire/actions/runs/50466108738)) after cloud patch(es) edd9fdae "Busier ground for the last three songs: tufts, stones, mounds and clutter", c6b73f20 "Armoured targets: 2-3 hits on the beat (Hard/Expert, tutorial lesson)", cbcbce81 "Tin Carousel: swing ships beside the ride, turning on the bar". Cause found: the ride culling in 806658a broke a screenshot check, not these patches; fixed in e553d65 (Android run still to confirm).
