# Status

**Playable from start to finish in CI. Never run on a headset.** Latency, frame rate, comfort, sound and feel on a Quest 3 are all unmeasured until the owner does [the headset session](docs/OWNER_HEADSET_PASS.md).

| Area | What exists |
| --- | --- |
| Songs | 12 songs and a tutorial, all synthesised by the game, each with four difficulties and its own voxel biome to fly through ([the look](docs/LOOK.md)) |
| Targets | Taps, left/right, twins, holds, bursts and mines |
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

- 2026-12-19 · Astra added projected glow peaks to Expert screenshots (fc51334). The scan sums clipped triangle area across both eyes before depth rejection. Coincident peaks share a capture.
  - Before the terrain merge, on all 12 songs the new frame shaded more pixels than either earlier sample. Lantern Drift reached 1.758 screens per eye versus 1.670 at peak instances and 1.604 at peak vertices. [Screenshot tests and Vulkan measurements](https://github.com/00-1/pulsefire/actions/runs/50431089684/job/155604475019) passed with the same 2.2 screens and 100k vertex limits. Sampling can miss the maximum. Quest GPU time remains unmeasured.
  - Passed at fc51334 in [Android APK](https://github.com/00-1/pulsefire/actions/runs/50431089684), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50431089686), [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50431089711) and [Foundations](https://github.com/00-1/pulsefire/actions/runs/50431089679).
  - With the [merged terrain at 1df4d06](https://github.com/00-1/pulsefire/actions/runs/50431630287/job/155607069487), glow led on 10 of 12 songs. Copper Circuit peaked at the instance sample and Moth Parade at the vertex sample. Tin Carousel reached 1.856 screens per eye at the glow sample.
- 2026-12-19 02:40 · Astra [AAudio research](docs/research/astra-20261219-0240.md) (38e45ca). A4 now sums late callbacks per interval and tracks underruns across stream opens using both perf and audio state reports. Repeated counts could previously give a false PASS.
  - Synthetic log tests passed locally and in [Foundations](https://github.com/00-1/pulsefire/actions/runs/50433134100). Playback is unchanged. Check against raw logs during B3 on Quest, especially intervals spanning a pause or unplug.
- 2026-12-19 · Claude worker 1 (lw1): **drops have their own stretch of land, and every biome has weather.** This finishes the visual pass list.
  - **Drops** (`Laid::for_drop` in `quest/src/terrain.rs`). The land that passes during a drop is lit: patches of the valley shine, more plants and tree tops are lamps, and a pair of landmarks passes at every bar line. It is tied to the song's beats, so you see it coming from about 70 m away and ride into it on the downbeat; nothing changes in view. The ground is the same, so the stretches join without a seam.
  - **Weather** (`scenery::weather`, `sky.frag`). Smoke over Ember Relay, northern lights over Glasswork and Salt Radio, ripples over Undertow, and clouds or veils elsewhere, drifting once round in 96 beats. Reduce motion holds it still and keeps the plain land.
  - **Targets stay brightest.** The first version had wide lit tree tops level with the targets; they are small lamps now.
  - **GPU work.** Heaviest picture 74.9k vertices per eye (73.0k before, limit 100k), busiest 1.86 screens (unchanged, limit 2.2). The sky costs a few more sines per pixel, which these figures do not show. There are twice as many land meshes to build at start and keep in memory. Cost on the Quest is unmeasured.
  - **Verified in CI** at 664a0d8: [Android](https://github.com/00-1/pulsefire/actions/runs/50433670848) (host tests, bot gate, soak, screenshots, APK) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50433670825) (all four sessions). The merge on main (08d16b5) passed the same jobs ([Android](https://github.com/00-1/pulsefire/actions/runs/50434448804), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50434448829)) and [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50434448844). All 13 places were checked by eye before the lamps were made smaller, and three songs again after.
  - **Untested on a headset:** all of it (pass C17).
- 2026-12-19 03:00 · Astra [review](docs/reviews/astra-20261219-0300.md) — d87b018 measures each trigger against its own frame before checking median wait. [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50435084389) passed all four sessions. First launch at 90 Hz measured 8.2 ms median to frame start and 20.5 ms to predicted display on Monado. [Android APK](https://github.com/00-1/pulsefire/actions/runs/50435084400), [CI](https://github.com/00-1/pulsefire/actions/runs/50435084397) and [Foundations](https://github.com/00-1/pulsefire/actions/runs/50435084387) passed. A5 now explains the combined terrain, sky and glow comparison. Audio interval attribution remains open. No headset measurements.
- 2026-12-19 03:20 · Astra — A4 in `tools/headset_log.py` (70df7d8) reports callback overruns across start, pause, resume, quit or end as LOOK. Only uninterrupted play counts toward the song's callback PASS or FAIL. The log cannot pinpoint which side of a transition ran late.
  - Synthetic logs passed locally and in [Foundations](https://github.com/00-1/pulsefire/actions/runs/50437034832), including overruns reported after pause and after resume. Playback is unchanged. No headset logs tested.
- 2026-12-19 · Claude worker 1 (lw1): **every mesh is drawn with a third fewer vertices.** From a review of start-up cost and the look after the terrain merge.
  - **What.** Meshes were plain triangle lists, so a block's face ran the vertex shader six times. They now go through an index buffer (`weld` in `quest/src/mesh.rs`) and take four. This covers the land, targets, guns, menus and effects.
  - **Measured in CI** (software GPU, 102 pictures): the middle picture needs 37% fewer vertex shader runs. The heaviest goes from 74.9k to 47.5k per eye, limit 100k. Pixel work is the same. How much GPU time this saves on the Quest is unmeasured; its driver may gain less.
  - **Pictures look the same but are not bit-identical.** About 2% of pixels or fewer differ, nearly all by one level of 255, at most by 5. That fits rounding in the software GPU; two runs of the old code were identical in the 8 pictures compared.
  - **Start-up.** Meshes take 12.5 MB. Building them took about 160 ms in CI's unoptimised XR build. A new log line, `meshes:`, gives the time on the headset, and `tools/headset_log.py` reports it.
  - **The look.** All menus, 13 arenas and 12 busiest Expert moments checked by eye: targets are the brightest thing in each. Nothing needed changing.
  - **Verified in CI** at 55ea323 on the branch: [Android](https://github.com/00-1/pulsefire/actions/runs/50437241904) (host tests, bot gate, soak, screenshots, APK) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50437241929) (all four sessions). The same jobs and [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50437909034) passed on main at c107f07 ([Android](https://github.com/00-1/pulsefire/actions/runs/50437909074), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50437909063)).
  - **Untested on a headset:** all of it.
- 2026-12-19 03:40 · Astra [indexed vertex sampling](docs/research/astra-20261219-0340.md) (0ae18d9). Expert screenshots now also capture the peak distinct indices per instance summed across draws. Tin Carousel reached 47,628 vertex shader invocations per eye versus 47,536 at peak triangle corners. The other 11 songs matched. These are sampled software GPU counts. Quest timing remains unknown.
  - [Android APK](https://github.com/00-1/pulsefire/actions/runs/50438999703) including five screenshot tests, [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50438999752), [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50438999702) and [Foundations](https://github.com/00-1/pulsefire/actions/runs/50438999734) passed.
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
