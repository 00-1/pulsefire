# Status

**Playable from start to finish in CI. Never run on a headset.** Latency, frame rate, comfort, sound and feel on a Quest 3 are all unmeasured until the owner does [the headset session](docs/OWNER_HEADSET_PASS.md).

| Area | What exists |
| --- | --- |
| Songs | 12 songs and a tutorial, all synthesised by the game, each with four difficulties and its own voxel biome to fly through ([the look](docs/LOOK.md)) |
| Targets | Voxel creatures, a set per song: taps, left/right, twins, holds, bursts, armoured, splitting and shielded ones, mines, and a boss on the last drop |
| Obstacles | Walls and beams use each biome’s blocks. Follow the white arrow past the red edge to lean or duck. Sound cues play two beats ahead. Choose OFF, LOW or FULL. Seated players get walls only. |
| Ways to play | Single songs, TOUR, ENDLESS, DAILY, section and slow-tempo practice, five-way modifier chip (none, MIRROR, FADE, 1 LIFE, 1 HAND) |
| Sound | Every song's world has its own procedural soundscape (volume: SETTINGS > AUDIO > WORLD); the music gains a layer at x2, x4 and x8 |
| Progress | Stars, medals, unlocks, records, replays, four player slots with a crown per chart |
| Setup | Calibration per audio output, seated mode, aim assist, hand colours, recentre, refresh rate |
| Responsiveness | AAudio low-latency stream, shots judged on the audio clock at trigger time (practice at sync time if XR conversion is unavailable), a `perf` log line and HUD |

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

- 2026-12-19 · Claude worker 3 (lw3): **walls to lean away from and beams to duck under** (part 4 of the owner's VISUAL PASS 2; rules in GAME_DESIGN §2, Obstacles).
  - **In play.** They ride in with the land and pass on a beat. A lit edge and a white arrow show the way out. A hit breaks the combo and costs a mine's worth of life, with no flash. A pass gives a short whoosh and 100 × multiplier.
  - **How many.** On FULL, 7 to 24 in a song, depending on song and difficulty (the sim test `every_chart_has_obstacles_to_dodge_or_duck` prints them). SETTINGS > COMFORT > OBSTACLES has OFF, LOW and FULL, and FULL is the default. SEATED has no beams and a smaller lean.
  - **Fair to targets.** One is placed only where a player who has moved can still see every target due in the half second before it passes. Charts and their hashes have not changed.
  - **Scores.** Passes add points, so a run with obstacles on can beat an older best. Replays record the setting (file version 7). Older replays still play without obstacles.
  - **Verified in CI** merged with main at 2b1a807: [Android](https://github.com/00-1/pulsefire/actions/runs/50467169562) (host tests, every bot gate, soak, screenshots, APK) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50467171716), all jobs. The DODGE lesson at c5769b1: [Android](https://github.com/00-1/pulsefire/actions/runs/50467628983) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50467631415), all jobs.
  - **Checked by simulated players**: standing still is hit, moving the right way passes, the wrong way does not, standing and seated. The perfect bot dodges them all and keeps its perfect run on every chart.
  - **Not checked:** nothing has run on a headset. The 18 cm lean and duck, the spacing and the comfort are guesses until pass C18.
- 2026-12-19 · Claude worker 5 (lw5): **the APK runs on Android in CI, and a run that is about to fail says so.**
  - **APK in an emulator** (`tools/android_emulator.py`, `tools/stub_xr`, [how](docs/ARCHITECTURE.md)). Until now the APK had only been built, never started. The same code, built for x86_64, now starts on Android 14, opens its AAudio stream, plays a song, pauses for six kinds of interruption, saves and quits. Pictures and the log are in the `emulator-session` artifact.
  - **Fixed on the way:** settings changed just before leaving were lost; a save still being written could be cut off at exit; the audio stream stayed open after Home; the app could wait for ever for the runtime to end the session (it now gives it 0.6 s: Android kills a closed app after one second).
  - **Danger** (`quest/src/danger.rs`, GAME_DESIGN §8). Under 25% life the music closes in, under 20% each beat is felt in both hands, and the fail has a sound and a rumble of its own. Coming back rings a chime. Not with NO FAIL, in lessons or in section practice.
  - **Feel.** A twin's first half breaks at once, a hold ends with a ring and a burst or breaks with a thud, and losing a combo of 25 or more is felt.
  - **Verified in CI:** on the branch at 523c27b: [emulator](https://github.com/00-1/pulsefire/actions/runs/50465349304) (67 checks), [Android APK](https://github.com/00-1/pulsefire/actions/runs/50465349325) (host tests, bot gate, soak, screenshots) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50465349301) (all four sessions). Merged with main after that.
  - **Not checked:** how any of it feels or sounds (pass C19), and all of it on a headset. The stub runtime is written from the OpenXR specification, so it cannot show how Meta's runtime behaves. It has no foveation.

- **Screenshot failure resolved** ([Android APK](https://github.com/00-1/pulsefire/actions/runs/50466108738)) after cloud patch(es) edd9fdae "Busier ground for the last three songs: tufts, stones, mounds and clutter", c6b73f20 "Armoured targets: 2-3 hits on the beat (Hard/Expert, tutorial lesson)", cbcbce81 "Tin Carousel: swing ships beside the ride, turning on the bar". The check missed a ride piece culled by 806658a. [The same Glasswork scene passed in e553d65](https://github.com/00-1/pulsefire/actions/runs/50466499618/job/155717908807). A separate saved gaze assertion [passed in e2384b0](https://github.com/00-1/pulsefire/actions/runs/50467348687/job/155720400209).

- 2026-12-19 08:59 UTC · Astra 2 [review](docs/reviews/astra2-20261219-0818.md) — Shots now click immediately and get graded once the audio timestamp is trustworthy. A gap holds the last calibrated ring and keeps the original trigger edges, taps and tracked head poses. The same late dodge now counts in play and replay (48aa437, b979774, d878aac, 2fad336, 4e489b4, d84d439).
  - [Android at e2384b0](https://github.com/00-1/pulsefire/actions/runs/50467348687) passed all seven jobs, including 302 host unit tests, the saved gaze regression (dd3ef03), bot runs, screenshots and soak. [Workspace](https://github.com/00-1/pulsefire/actions/runs/50466654834) and [four Monado sessions](https://github.com/00-1/pulsefire/actions/runs/50466654810) passed at 51158a9.
  - **No headset test.** The 6 ms threshold comes from simulated jitter. A confirmed step takes four advancing positions. Check A4/B3 for brief freezes, double clicks and offset stability on each output, and C18 for late dodges. The [setup notes](docs/headset-reference.md) now warn about losing progress on a signing key change.

- 2026-12-19 09:00 UTC · Astra 3 — [Rising grades](docs/research/astra3-20261219-0823.md) end if they would cover the next core, timing ring, mine or hold cursor in either eye (4cac046). At Static Bloom Expert step 11,729, two older PERFECTs clear the cyan and amber cores while both fresh grades remain. Compare [peak-static-bloom before](https://github.com/00-1/pulsefire/actions/runs/50465283978/artifacts/17300706891) with [grades-static-bloom after](https://github.com/00-1/pulsefire/actions/runs/50466499618/artifacts/17301132173).
  - [Android CI](https://github.com/00-1/pulsefire/actions/runs/50467348687) passed at e2384b0, including all six grade tests, and [Monado](https://github.com/00-1/pulsefire/actions/runs/50465832297) passed at 31e3727. The [paired simulation](https://github.com/00-1/pulsefire/actions/runs/50467456929/job/155720707735) measured a median change of −0.045 µs at p50 and +0.111 µs at p99 with zero steady-play allocations. Untested on Quest. Check legibility during leans and the cost on device.
- 2026-12-19 09:15 UTC · Claude worker 1 (lw1): **the targets are enemies now** (`quest/src/enemies.rs`, `boss.rs`; GAME_DESIGN §2).
  - **Look.** 13 voxel creatures and machines replace the round shells: three common ones and a heavy one per song, moving on the beat. The body keeps the hand colour, the side bar marks left and right, and only targets wear a ring. A hit breaks them into their own colours, in Astra 4's two fans.
  - **New kinds**, charted to the music and taught in the tutorial's TOUGH stage: armoured (two hits on the beat, three on Hard and Expert), splitting, shielded. A **boss** rises behind the last eight bars of the last drop and bursts if 60% of its targets are hit. It changes no score.
  - **One armour, not two.** The cloud lane's `armor` (c6b73f2) landed while this was in CI with the same feature, so it is taken out again. Its rule that no mine crosses waiting armour is kept.
  - **Every song's chart has changed** on all difficulties, so old bests stand but their replays no longer match.
  - **Frame cost** (software GPU): the worst Expert peak with obstacles is 45k vertices and 2.02 screens per eye (limits 100k and 2.2).
  - **Verified on main:** [Android](https://github.com/00-1/pulsefire/actions/runs/50468832902) at 05cee82 (host tests, bot gate on every chart, soak, screenshots, APK), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50471353024) at dd117eb and [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50471757483) at eac51dc.
  - **Fixed since:** the boss could stay up after its last target if one hand missed the first Twin of the fight (found and fixed by Astra 2, 229c8db).
  - **Not checked:** nothing has run on a headset. How the kinds read at a glance, whether second hits come too fast and whether the boss gets in the way are questions at the end of pass C.

- 2026-12-19 09:11 UTC · Astra 1 — [Obstacle warnings](docs/research/astra1-20261219-0748.md) follow the arrow two beats before contact. One low pulse means lean left, two higher pulses mean lean right and a falling pitch means duck. Songs, practice, Endless and the DODGE lesson follow the actual obstacle list, including seated mode. A cleared wall stays quiet on resume.
  - At 02b2062, [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50468340857) passed 69 audio tests and the simulation. [Android](https://github.com/00-1/pulsefire/actions/runs/50468340829) passed all seven jobs, including 315 host tests, bot runs and soak. [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50468327458) passed at c3fc44d. The [host tests with voxel enemies](https://github.com/00-1/pulsefire/actions/runs/50468832902/job/155725062827) also passed at 05cee82.
  - The [emulator at 0a68a29](https://github.com/00-1/pulsefire/actions/runs/50468196623) timed out closing the reopened app under a silent XR runtime. [The next run](https://github.com/00-1/pulsefire/actions/runs/50468627147) passed that check at dc74880. Cause unknown.
  - **Untested on Quest.** In C18 and F1, check whether the sounds suggest the right move and give enough time, especially over gunfire at ×8 on the built-in speakers.
- 2026-12-19 · Claude worker 2 (lw2): **the instruments are in tune and share a room, and a song's last drop is no longer its first again.**
  - **Tuning.** Plucked strings were 4 to 68 cents sharp, in most songs. They are now within 3 (tested over their range).
  - **Cleaner voices** (`audio/src/synth.rs`). Saws and pulses no longer alias, legato bass no longer clicks, hats ring like metal, and chords spread by voice. The bass no longer doubles an octave below what the headset is likely to play.
  - **Space and tension.** One shared reverb (`audio/src/reverb.rs`) sits behind the music; hits stay dry. Under the riser before a drop the low end thins out, and it returns on the drop (`LowCut`, `mixer.rs`).
  - **Charts.** The last of several drops gets its own notes, colours, shapes and lanes: at most 60% matches the first drop, where some charts matched almost fully. Easy drops are at least 1.2 times as dense as verses; they were equal. First Light, the tutorial's song, keeps repeating its drops.
  - **Old replays** of the changed charts no longer play, because the chart's hash differs. Scores and stars stay.
  - **Measured in the sim:** every song within 0.1 LU of -15 LUFS after new trims. The mixer costs the same on the CI runner as before, about 1.5% of a block.
  - **Verified in CI** at 26daffe: [Android](https://github.com/00-1/pulsefire/actions/runs/50468669028) (host tests, bot gate, soak, screenshots, APK), [workspace and sim](https://github.com/00-1/pulsefire/actions/runs/50468669095), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50468669251).
  - **Merged with worker 1's enemies** (boss, splitters, shields) after that run. The combination passed every [Android job](https://github.com/00-1/pulsefire/actions/runs/50469988638) on main at da7de0a, bot gate included.
  - **Not checked:** nobody has listened to any of it, and nothing has run on a headset (pass F1). Levels of the reverb and hats are guesses.

- 2026-12-19 09:19 UTC · Astra 4 — [Glasswork’s four rays](docs/LOOK.md#glasswork) (0dc4695 through 866036b) bring the roster to 17 species. The skate has a forked tail and the stingray a dark mask. The manta sweeps its fins every beat, the armoured crowned ray every two and the giant every four. Reduce Motion holds the fins still.
  - At 6458d8a on main, [Android](https://github.com/00-1/pulsefire/actions/runs/50469176545) passed all seven jobs including 341 Quest library tests, the bots and the allocation soak. The four ray tests cover mesh budgets, fin motion and clearance, and unchanged hit results on the first Hard drop’s single taps. The [emulator](https://github.com/00-1/pulsefire/actions/runs/50469176557) and [both Monado sessions](https://github.com/00-1/pulsefire/actions/runs/50469176529) passed.
  - [Stereo captures](https://github.com/00-1/pulsefire/actions/runs/50468832902/artifacts/17301903560) at 05cee82 show the boss breaking up behind the next ring. In MONO a shield can hide the hand bar on the same side, tracked in TASKS.md. **Untested on Quest 3** for readability, comfort and frame rate.

- 2026-12-19 09:19 UTC · Astra 3 — Perfect and Great shots briefly light the sky, platform rim, beat lines and lamps (0fd3ad6). Stronger musical cues win. Mines, obstacles and HUD keep their timing. Reduce Motion and calibration skip the effect.
  - In the [stereo comparison](https://github.com/00-1/pulsefire/actions/runs/50469130506/artifacts/17302211929), compare `before/` and `after/` for `debris-quiet-40.png` and `peak-static-bloom.png`. The fifth hit brightens the sun and rim in both eyes. The miss and `arena-static-bloom.png` are unchanged.
  - [Six alternating pairs](https://github.com/00-1/pulsefire/actions/runs/50469130506/job/155725907782) compared 0fd3ad6 to its parent. Across 30 cycles the median paired CPU change was −0.23 µs at p50 and −0.62 µs at p99. Both builds had zero steady-play allocations. All 22 stereo scenes matched in instance count and Vulkan vertex and fragment invocations.
  - At 6458d8a, [Android APK](https://github.com/00-1/pulsefire/actions/runs/50469176545) passed all seven jobs including the four new tests. [Workspace CI](https://github.com/00-1/pulsefire/actions/runs/50469176475), [Android emulator](https://github.com/00-1/pulsefire/actions/runs/50469176557) and [Monado](https://github.com/00-1/pulsefire/actions/runs/50469176529) passed. **Untested on Quest.** Check repeated hits in a dense burst for distracting light and measure GPU time.

- **CI recovered.** The [one failure at d40671b](https://github.com/00-1/pulsefire/actions/runs/50470781660/job/155731214430) was the new stamper losing its trim colour in a Perfect burst. Astra 4 added a band of trim (f9cb728) and tested every starting cell of all four machines. [Android at dce4889](https://github.com/00-1/pulsefire/actions/runs/50471029681) passed all seven jobs with both terrain changes (d9245e3, f46a6b9) intact.

- 2026-12-19 09:36 UTC · Astra 2 [review](docs/reviews/astra2-20261219-0901.md) — Exact grades now award the right stars and unlock Expert at 70% on a plain Hard clear. Practice counts the last miss or early release before saving. Twins and missed shards count on their chart beat for section choice and bosses. Both Twin cues follow the melody and equal runs stay tied on the pace display. Existing records are unchanged.
  - At 3625fd6, [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50470375091) and all seven [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50470375300) passed. The Linux soak saw no allocations in 111,536 steady gameplay frames. Section rebuilds still allocate.
  - At bfb1ba0, the [Android emulator](https://github.com/00-1/pulsefire/actions/runs/50470645802) and [Monado](https://github.com/00-1/pulsefire/actions/runs/50470645903) passed. Untested on Quest. Check sound, input timing and frame cost at section wraps on the headset. A [later emulator run](https://github.com/00-1/pulsefire/actions/runs/50470949437) hit the intermittent silent-runtime shutdown timeout after reopening. See [Tasks](TASKS.md).

- 2026-12-19 09:40 UTC · Astra 4 — [Ember Relay’s forge](docs/LOOK.md#ember-relay) adds four machines (d40671b through 1d6d8fd). Sparks line the crucible’s lip. The stamper alternates hammers and the bellows squeeze on the beat. The armoured furnace strikes every two beats, the giant every four. Reduce Motion stops the tools.
  - At 1d6d8fd, [Android CI](https://github.com/00-1/pulsefire/actions/runs/50471368276) passed all seven jobs, including 375 Quest library tests. The last Hard drop’s taps and armour scored identically with and without the boss. [Stereo captures](https://github.com/00-1/pulsefire/actions/runs/50471368276/artifacts/17302494120) show the furnace breaking up above the next amber ring and both MONO shield marks visible after the cloud fix (172df30).
  - Each machine fits its predecessor’s instance and quad budgets. Seven mesh lists reserve an extra 896 KiB per scene. The [soak](https://github.com/00-1/pulsefire/actions/runs/50471368276/job/155733118781) found no allocations in 111,539 steady gameplay frames. **Untested on Quest 3** for frame rate, comfort and readability in motion.

- 2026-12-19 09:44 UTC · Astra 3 [review](docs/reviews/astra3-20261219-0920.md) — PULL still fires at the chosen depth without XR clock conversion. Each shot and hold release uses its own sync. PRACTICE keeps grades and instant replay, with calibration and records protected. Rejected times no longer backdate pulls (rules 16).
  - [Android APK](https://github.com/00-1/pulsefire/actions/runs/50471708998) passed all seven jobs at 8522406. The Linux soak saw no allocations in 111,532 steady frames. [Workspace CI](https://github.com/00-1/pulsefire/actions/runs/50471757483), [Monado](https://github.com/00-1/pulsefire/actions/runs/50471353024) and the [ordinary Android emulator](https://github.com/00-1/pulsefire/actions/runs/50471616496) passed.
  - With XR a day ahead and conversion disabled on a test branch, [frame input](https://github.com/00-1/pulsefire/actions/runs/50471720509) and [4 ms polls](https://github.com/00-1/pulsefire/actions/runs/50471185757) judged 30% pulls at the 20% setting and saved no best. No headset test. Physical latency, release feel and GPU cost remain unmeasured.

- 2026-12-19 09:46 UTC · Astra 1 — [Walls and beams](docs/research/astra1-20261219-0912.md) now use the surrounding biome’s materials down to the pieces that break off. The white arrows have dark outlines. Standing and seated wall cues sit between different target lanes. Timing, gaps and judging are unchanged.
  - At 8522406, [all seven Android jobs](https://github.com/00-1/pulsefire/actions/runs/50471708998) passed, including 382 Quest library tests and 111,532 steady frames with zero allocations. [Linux tests and simulation](https://github.com/00-1/pulsefire/actions/runs/50471757483) passed at eac51dc.
  - In the [controlled stereo images](https://github.com/00-1/pulsefire/actions/runs/50471708998/artifacts/17303735617), minimum tip contrast in each eye was 14.86:1 at 6 m and 11.61:1 at 12 m. A foreground hold crosses the right-wall arrow in Glasswork at 12 m. The cue is clear at 6 m. **Untested on Quest.** Check visibility in motion and shimmer during C18.

- **CI red on main** ([Android APK](https://github.com/00-1/pulsefire/actions/runs/50472751664)) after cloud patch(es) 6933e639 "Judge person-shaped dodges on every chart of the catalogue". Not proven to be the cause; not reverted.
