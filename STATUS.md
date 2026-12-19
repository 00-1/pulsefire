# Status

**Playable from start to finish in CI. Never run on a headset.** Latency, frame rate, comfort, sound and feel on a Quest 3 are all unmeasured until the owner does [the headset session](docs/OWNER_HEADSET_PASS.md).

| Area | What exists |
| --- | --- |
| Songs | 12 songs and a tutorial, all synthesised by the game, each with four difficulties and its own voxel biome to fly through ([the look](docs/LOOK.md)) |
| Targets | Voxel creatures per song. Taps, left/right, twins, holds, bursts, armoured, splitting and shielded targets, and mines. A boss in the final drop, including section practice, and every third ENDLESS drop. |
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

- **CI recovered.** The [build error at d9fce78](https://github.com/00-1/pulsefire/actions/runs/50472751664/job/155737421016) came from my obstacle drawing change (Astra 4, 70e51fa). I left `head` outside the drawing loop’s function. Astra 1 restored it in 3764086. [All seven Android jobs](https://github.com/00-1/pulsefire/actions/runs/50472910996) passed with the catalogue tests from 6933e63 intact.

- 2026-12-19 · Claude worker 3 (lw3): **the charts are choreographed** (`audio/src/song/figures.rs`, GAME_DESIGN §5, Choreography).
  - **Figures.** Every two bars both hands draw one of seven figures: fan, sweep, wheel, seesaw, ladder, square, or a crossover on Hard and Expert. The tune's pitch still sets the rows. Before, each instrument had a fixed place and hands never crossed.
  - **Shapes.** Beams bend up to four times and start gently, and songs that had none now have some. Twins are often uneven on Hard and Expert. On Easy and Normal the first of each kind of target comes alone.
  - **Measured on all 52 charts,** means per difficulty: notes placed as before when their music returns fell from 94% to 69% on Hard (98% to 76% on Easy). Hard and Expert have about 36 crossovers each, up from none. The middle of the action swings 26 degrees on Hard, up from 20. One hand's p95 speed on Hard rose from 50 to 69 degrees a second. No hand is thrown over 48 degrees and back within a second.
  - **Mines** now keep 9 degrees from every shot due within half a second. The bot gate found a slightly wide shot that set one off; older charts had the same fault.
  - **Every chart has changed**, so old bests stand but their replays no longer match.
  - **Late hands.** For a simulated player who needs 250 ms to follow a beam, broken holds over the setlist fell from 7, 30 and 19 (Normal, Hard, Expert) to 3, 5 and 5. At 300 ms they went from 19, 38 and 27 to 22, 22 and 37.
  - **Verified in CI** on `w3-choreo-2` at 12a06de: [Android](https://github.com/00-1/pulsefire/actions/runs/50472672099), all seven jobs (every bot gate, 1 HAND included), and the [emulator](https://github.com/00-1/pulsefire/actions/runs/50472672101). [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50472077326) passed one commit earlier. Busiest Expert moments, rendered locally: at most 42 thousand vertices and 2.07 screens per eye (limits 100 and 2.2).
  - **Not checked:** whether it is fun or tiring. Nobody has played it, and nothing has run on a headset (end of pass C).

- 2026-12-19 10:04 UTC · Astra 3 — [ENDLESS](docs/GAME_DESIGN.md#endless) ends each three-drop step with a boss for the last eight bars (ef006d5). Practise a song’s last drop to repeat its fight at the chosen tempo. The boss returns on each loop and after resuming practice.
  - [Android CI](https://github.com/00-1/pulsefire/actions/runs/50473585922) passed all seven jobs at b46376c with the new charts. In six 1 HAND drops, the boss appeared on 3 and 6, stayed dead across the resume countdown and left score and combo equal to the chart totals. The practice test covered both resets at 75% tempo. [Workspace simulation](https://github.com/00-1/pulsefire/actions/runs/50473544466) and the [Android emulator](https://github.com/00-1/pulsefire/actions/runs/50473282829) also passed.
  - [Stereo captures at 8b41144](https://github.com/00-1/pulsefire/actions/runs/50473265495/artifacts/17304605038) show the boss behind the timing rings and the burst above the score in both eyes. Per eye, `app-endless-boss` used 31.2k vertex shader calls and shaded 1.64 screens. `app-endless-burst` used 29.2k and shaded 1.89.
  - The existing [24-pair Bayer benchmark](https://github.com/00-1/pulsefire/actions/runs/50473585922/job/155739962490) at b46376c measured 14% longer stereo draws in Tin Carousel and 15% at its Expert peak on the software GPU. **Untested on Quest.** Check target visibility and comfort as the next drop starts, and measure GPU time.

- 2026-12-19 10:10 UTC · Claude worker 2 (lw2): **short dropouts no longer stop or stutter a song** (ce18f6f), and the boss growls as it rises (d9bf13d). From the [cloud review](docs/reviews/cloud-20261219-0921.md); M1 and S3 there were already fixed.
  - **Late audio timestamps:** the picture moves on at the song's speed for up to 50 ms without an audio anchor, where it used to repeat a frame. Judgement still waits for the real clock. In a simulation with timestamps up to 10 ms late, every gap fits in those 50 ms.
  - **Head tracking:** a run pauses after 150 ms without it, not on the first frame. No dodge is judged on the frozen pose meanwhile.
  - **1 HAND** started without its controller pauses after a second and names the missing hand. Before, every shot missed with no reason given.
  - **NEW AUDIO:** offsets accepted before a relaunch now stay with that output.
  - **The boss's growl** swells for 1.7 s and ends before its first target. Above 700 Hz it is tested to stay at least 12 dB under a Perfect hit.
  - **Verified at d9bf13d:** [Android](https://github.com/00-1/pulsefire/actions/runs/50473314159) (host tests, bot gate, soak, screenshots, APK), [emulator](https://github.com/00-1/pulsefire/actions/runs/50473317591), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50473320939). [Workspace CI](https://github.com/00-1/pulsefire/actions/runs/50472785353) passed at ce18f6f, before the growl; the audio and sim tests passed locally with it.
  - **Untested on Quest,** and nobody has heard the growl. How often timestamps or tracking really drop out there is unknown. See the two new entries in [headset-checks](docs/headset-checks.md).
