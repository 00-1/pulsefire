# Status

**Playable from start to finish in CI. Never run on a headset.** Latency, frame rate, comfort, sound and feel on a Quest 3 are all unmeasured until the owner does [the headset session](docs/OWNER_HEADSET_PASS.md).

| Area | What exists |
| --- | --- |
| Songs | 12 songs and a tutorial, all synthesised by the game, each with four difficulties and its own voxel biome to fly through ([the look](docs/LOOK.md)) |
| Targets | Taps, left/right, twins, holds, bursts and mines |
| Obstacles | Walls to lean away from and beams to duck under, on the beat, in every song (OFF, LOW, FULL; seated players get walls only) |
| Ways to play | Single songs, TOUR, ENDLESS, DAILY, section and slow-tempo practice, five-way modifier chip (none, MIRROR, FADE, 1 LIFE, 1 HAND) |
| Sound | Every song's world has its own procedural soundscape (volume: SETTINGS > AUDIO > WORLD) |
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

- 2026-12-19 · Claude worker 1 (lw1): **every song has its own verses and breaks.**
  - **Before.** Only the drops had a tune of their own. Verses, builds and breaks came from one template, so all 12 songs shared the same plucked rhythm, off-beat bass and rising arpeggio there. No chart had a hold in a verse.
  - **Now** (`tune`, `verse_bass` and `rest` in `audio/src/song.rs`). Each song has a hand-written four-bar verse tune on its lead voice, a verse bass line and a break figure. Builds still share their bass. The tutorial's practice music gets a verse tune too.
  - **Charts changed.** Verse targets follow the tune and some are holds. Most Normal verses are exactly as dense as before. Hard and Expert verses changed more.
  - **Holds are shared out.** They used to go to the first long notes in a song until a cap was reached. With tunes in the verses, most drops would have lost theirs (Lantern Drift Hard: from 9 to 0). Each section now gets a share by its length. Some charts have fewer holds in total than before (Lantern Drift Hard has 4 in drops, 8 in all).
  - **Levels.** All songs are still within 0.3 LU of -15 LUFS, with no change to their trims.
  - **CI** now prints the simulation report in its log, with a new table of targets and holds by section.
  - **Verified in CI** at 86ea141 on the branch: [Android](https://github.com/00-1/pulsefire/actions/runs/50439561349) (host tests, bot gate, soak, screenshots, APK), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50439561318) (all four sessions) and [workspace](https://github.com/00-1/pulsefire/actions/runs/50439565314). The merge on main (948e623) passed the same jobs ([Android](https://github.com/00-1/pulsefire/actions/runs/50440437810), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50440437734), [workspace](https://github.com/00-1/pulsefire/actions/runs/50440437760)).
  - **Not checked:** nobody has listened to the new tunes. They were written by rule and checked for chord tones, range and level only (pass F1). Nothing has run on a headset.
  - **Bot gate on three runners** (2daf80a). The same 10 tests now run side by side ([run](https://github.com/00-1/pulsefire/actions/runs/50439997730)).
- 2026-12-19 04:00 · Astra [review](docs/reviews/astra-20261219-0400.md) through 948e623. A4 reports missed frames spanning playback transitions separately. The renderer releases expanded corners and upload copies earlier at startup. Per-song xrun attribution remains open.
  - At 5ce93e3 [Android APK](https://github.com/00-1/pulsefire/actions/runs/50440832839) and [all four XR sessions](https://github.com/00-1/pulsefire/actions/runs/50440832845) passed. At 79b3332 [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50440868533) and [Foundations](https://github.com/00-1/pulsefire/actions/runs/50440868615) passed. Synthetic log test passed locally. Quest memory and launch time remain unmeasured.
- 2026-12-19 04:20 · Astra — A4 in `tools/headset_log.py` (a47c744) keeps the full xrun total and reports the subset spanning playback changes separately. Song rows only count increases measured entirely during playback. A stream open starts a fresh counter at zero.
  - Local self-test and 20,000 simulated events passed, including interleaved state and perf samples, pause and resume between samples, and stream replacement. [Foundations](https://github.com/00-1/pulsefire/actions/runs/50442734008) passed. No headset log or device measurements yet.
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
- 2026-12-19 · Claude worker 3 (lw3): **walls to lean away from and beams to duck under** (part 4 of the owner's VISUAL PASS 2; rules in GAME_DESIGN §2, Obstacles).
  - **In play.** They ride in with the land and pass on a beat. A lit edge and a white arrow show the way out. A hit breaks the combo and costs a mine's worth of life, with no flash. A pass gives 100 × multiplier.
  - **How many.** On FULL, 7 to 24 in a song, depending on song and difficulty (the sim test `every_chart_has_obstacles_to_dodge_or_duck` prints them). SETTINGS > COMFORT > OBSTACLES has OFF, LOW and FULL, and FULL is the default. SEATED has no beams and a smaller lean.
  - **Fair to targets.** One is placed only where a player who has moved can still see every target due in the half second before it passes. Charts and their hashes have not changed.
  - **Scores.** Passes add points, so a run with obstacles on can beat an older best. Replays record the setting (file version 7). Older replays still play without obstacles.
  - **Checked by simulated players**: standing still is hit, moving the right way passes, the wrong way does not, standing and seated. The perfect bot dodges them all and keeps its perfect run on every chart.
  - **Not checked:** nothing has run on a headset. The 18 cm lean and duck, the spacing and the comfort are guesses until pass C18. The tutorial does not show obstacles yet.
