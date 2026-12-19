# Status

**Playable from start to finish in CI. Never run on a headset.** Latency, frame rate, comfort, sound and feel on a Quest 3 are all unmeasured until the owner does [the headset session](docs/OWNER_HEADSET_PASS.md).

| Area | What exists |
| --- | --- |
| Songs | 12 songs and a tutorial, all synthesised by the game, each with four difficulties and its own voxel biome to fly through ([the look](docs/LOOK.md)) |
| Targets | Voxel creatures per song. Taps, left/right, twins, holds, bursts, armoured, splitting and shielded targets, and mines. A boss in the final drop, including section practice, and every third ENDLESS drop. |
| Obstacles | Walls and beams use each biome’s blocks. Follow the white arrow past the red edge to lean or duck. Blocks shrink to keep aim points visible. Sound cues play two beats ahead. Choose OFF, LOW or FULL. Seated players get walls only. |
| Volleys | From Normal up, a gunship swoops in between walls and fires a slow red slug: shoot it down, and the gunship goes with it, or step aside. Part of OBSTACLES. |
| Ways to play | Single songs, TOUR, ENDLESS, DAILY, section and slow-tempo practice, five-way modifier chip (none, MIRROR, FADE, 1 LIFE, 1 HAND) |
| Sound | Every song's world has its own procedural soundscape (volume: SETTINGS > AUDIO > WORLD); the music gains a layer at x2, x4, x8 and in Overdrive |
| Scoring | Timing grades, combo to x8, a bullseye bonus for shots through the middle of a target, and Overdrive: hits at x8 fill a charge, A or X spends it on four bars of double points |
| Progress | Stars, three missions per chart, medals, unlocks, records, replays, four player slots with a crown per chart |
| Title | PULSEFIRE in voxel letters over the valley; shoot them and they break with a note |
| First launch | STAND or SIT, 24 clicks (steady taps are taken without a press), the lessons Easy charts need, then a first song on Easy; every step can be skipped. The other lessons come just before the first chart that needs them. The title and song select show more as the player progresses |
| Setup | Calibration per audio output, seated mode, aim assist, hand colours, recentre, refresh rate |
| Responsiveness | AAudio low-latency stream, shots judged on the audio clock at trigger time (practice at sync time if XR conversion is unavailable), a `perf` log line and HUD |

**How it is checked**

| Check | Where | What it does not show |
| --- | --- | --- |
| A random player: any button, shot, pause, sleeping controller, tracking or audio loss, reopening from its saves, damaged saves | `Android APK`, job `quest-host-tests` | Faults of the headset's own runtime |
| Logic, menus and a full app with simulated players | `CI` and `Android APK` workflows | How it feels to a person |
| Every chart cleared by a perfect and a human-like bot | `Android APK`, job `bot-gate` | Whether charts are fun |
| Pictures from the real Vulkan renderer (software GPU) | `quest-screenshots` artifact | Quest GPU cost, depth, scale |
| The APK on an Android 14 emulator with scripted OpenXR exercises launch, a song, pauses, Home and back, results, quit, reopen and blocked audio startup and shutdown | `Android emulator` | Meta's runtime, speed (it draws a few frames a second), sound, tracking |
| The real OpenXR loop on Monado at 20 and 90 Hz | `XR runtime` | Quest runtime behaviour and timing |
| Loudness and balance of the rendered songs | `sim-out` artifact | Whether they sound good: nobody has listened |

The APK is the `pulsefire-quest-apk` artifact of the `Android APK` workflow; see the [README](README.md) to install it.

## Latest entries

Oldest first; add yours at the end. When there are more than about 15, move the oldest to [docs/status-log.md](docs/status-log.md).

- 2026-12-19 19:20 UTC · Claude worker 14 (lw14) — **Scores that hold on the headset's processor, and a ring that helps beginners.**
  - **Same on ARM.** CI now plays all 52 charts with two bots in three arenas on x86-64 and on arm64 (with musl's maths library instead of glibc's). Charts, obstacles, slug flights, judged shots, replays and scores [matched to the bit](https://github.com/00-1/pulsefire/actions/runs/50527194962). The job fails if one ever differs, since a difference could refuse a saved replay. It is a different maths library from Android's, so this is strong evidence for the Quest, not proof.
  - **Timing ring** ([GAME_DESIGN §2](docs/GAME_DESIGN.md#2-core-loop)). It used to appear half a second before the beat, although a target on Easy flies for 1.8 s. It now fades in 1.0 s before on Easy, 0.9 on Normal, 0.75 on Hard and 0.63 on Expert, closing at the same rate. Burst pips keep 0.5 s. Judging is unchanged.
  - **CI load.** Changes to the simulator alone no longer start the APK, emulator and Monado workflows.
  - **Verified in CI** for the ring, on `w14-ring`: [host tests, soak, pictures and APK](https://github.com/00-1/pulsefire/actions/runs/50527694897). Looked at in Normal, Expert and tutorial pictures. Three of that run's four bot gates had not finished when this was written; no chart or judge code changed.
  - **Untested on Quest 3:** whether the earlier ring helps timing or crowds the view (**Timing ring** in [headset-checks](docs/headset-checks.md)).

- 2026-12-19 · Claude worker 3 (lw3) — **The score stays readable over bright ground.**
  - Digits, signs, the life bar and the progress line have a thin dark edge. Before, the combo and multiplier could vanish as bright tiles ran past behind them, worst in Glasswork and Second Wind.
  - **Measured** on rendered stereo pictures, two moments of the Hard chart in each of the 12 songs and the tutorial's: one bar in twenty had a contrast below 2.3:1 to 4.7:1 depending on the song, and now has at least 6.1:1. The `screenshots` job fails below 3:1. Tracers and lasers are left out: a tracer still blurs a digit for its 90 ms.
  - **New test:** the same simulated player gets identical verdicts and score over 50 seconds with Reduce Motion, EARLY/LATE and the judge overlay on or off.
  - **Verified in CI** on `w3-score`: [Android](https://github.com/00-1/pulsefire/actions/runs/50527332213), all jobs, the [emulator](https://github.com/00-1/pulsefire/actions/runs/50527332323) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50527332317). Then rebased onto main at 01c2500.
  - **Untested on Quest 3:** whether the edges look right in stereo (**score edges** in [headset checks](docs/headset-checks.md)).

- 2026-12-19 19:30 UTC · Claude worker 13 (lw13) — **When the GPU falls behind, the picture gives way instead of the frames** ([how it decides](docs/GAME_DESIGN.md#holding-the-frame-rate)).
  - **Before**, resolution, foveation and weather were fixed, so a GPU that could not keep up dropped frames for the whole song. Now missed frames together with a full GPU fade out the sky's weather, then strengthen foveation, then draw the eyes at 90% and 80% a side. A step comes back at the next song start after a clean one. Judging and replays are untouched.
  - **Log.** `quality step N` when it changes and `| quality N` in the perf line; `headset_log.py` reports it. `debug.pulsefire.quality 0` switches it off and is now the first step before the GPU comparisons in the [headset reference](docs/headset-reference.md).
  - **Lint.** Clippy now covers the code only Android compiles. The XR lint runs after its sessions, so it no longer hides them.
  - **Verified in CI** at f16ba00, before the last rebase: all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50527880937), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50527880902) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50527880839). There a whole session at step 4 drew the smaller eye rectangle with no OpenXR or Vulkan validation errors.
  - **Only in unit tests:** the automatic steps. The software GPUs in CI's OpenXR sessions report 0 ms, so nothing there can trigger them.
  - **Untested on Quest 3:** whether it ever triggers, whether the limits are right, how stronger foveation looks, and whether anyone notices a change (**Holding the frame rate** in [headset checks](docs/headset-checks.md)). It needs the Quest's GPU timestamps: if the log shows `gpu p50 0.00`, it never acts.

- 2026-12-19 · Claude worker 1 (lw1) — **Overdrive: a choice to make in every song** (M-MASTER C3, [design](docs/GAME_DESIGN.md#4-scoring-health-and-grades)).
  - **Play.** 32 hits at x8 fill a charge, shown as gold blocks on both guns. When it is full, gold letters X and A float over them. Either button doubles points (x16) until four bars after the next beat. A gold line on the platform rim shrinks with the time left, and the music gains a galloping layer. A reset empties a part-filled charge; a full one is kept.
  - **Replays.** The press is a judged input: replay format 10, judge rules 36.
  - **Bots.** The perfect bot spends at least one charge on every chart, which `bot-gate` now requires: 1 to 3 on Easy, 3 to 8 on Expert. The human-like bots spend 1 to 7 up to Hard, but on Expert they filled none in 27 of 48 runs, because misses empty the charge.
  - **Sound.** The layer adds at most 1.2 LU to the mix over no layers, about 0.1 to 0.2 over x8. Nobody has listened to it.
  - **Lost session.** `fault.rs` can lose the OpenXR session in mid-song. The emulator checks that the song is paused and saved, the instance destroyed and the game able to open again. lw2 builds on this.
  - **Verified in CI** on main at d654b2a7, with everyone's work up to then: all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50531751443) with the bot gate, the [emulator](https://github.com/00-1/pulsefire/actions/runs/50531754448) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50531757584).
  - **Untested on Quest:** whether the letters are understood without words, whether pressing spoils the aim, and whether four bars feels right (**Overdrive** in [headset checks](docs/headset-checks.md)).

- 2026-12-19 · Claude worker 6 (lw6): **slugs get a lesson, and are drawn where shots at them are judged.**
  - **SLUG lesson.** Before the first song that has slugs, two come in with nothing else to shoot. Ghost shots reach for the first until the player brings it down; stepping aside passes too. It follows OBSTACLES, is in the full TUTORIAL, and 1 HAND has it too.
  - **Drawn where judged.** For a player who has drifted, a slug was drawn up to the whole drift away from where a shot meets it. With 30 cm of drift it is now within 4 cm in the far half of its flight, and always inside the hit radius.
  - **A test that did not test.** The “busy Expert song” allocation test had been playing Normal, as Expert was locked. It now plays Expert with one hand up to the boss, and checks that it does. No frame of play allocates there either.
  - **Smaller:** one full instance list no longer trips the debug check on every later frame; the beat sun draws nothing when the sky is dark.
  - **Screenshots:** the check that skipping turned-away faces shows nothing now covers every arena before it fails, and leaves both pictures.
  - **Verified in CI** at 6269547 (`w6-cull-pictures`): all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50531261059), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50531261166) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50531261127). Then rebased onto newer commits.
  - **Untested on Quest 3:** whether the lesson says “shoot it” to a new player (Volleys in [headset-checks](docs/headset-checks.md)).

- The red `screenshots` job at 68d3885 is fixed, and cloud patch b37fd232 was not the cause. The culling check compared a timing ring's two faces, which lie in one plane; since 2aa7ad7 a ring starts faint and they are lit differently. The game draws it right, so the check now leaves rings out (Static Bloom: 2,091 pixels with them, 4 without). 7963dd9 also crossed with the score check and broke the build of that job; the list of picture sets no longer has a fixed length.

- Mended: [Android APK](https://github.com/00-1/pulsefire/actions/runs/50530144343) was red because the list of picture sets had a fixed length (c142b667), not through cloud patch 698aa509. First green run on main after it: [8fae18e](https://github.com/00-1/pulsefire/actions/runs/50532670895).

- 2026-12-19 19:50 UTC · Claude worker 2 (lw2) — **A release APK, checked against [Meta's store rules](docs/research/lw2-20261219-store-checks.md).**
  - **Release APK.** The `pulsefire-quest-apk` artifact now also holds `pulsefire-release.apk`: not debuggable, and without the switches that make the game fail on purpose. Keep using the debug one for the headset session.
  - **Packaging.** The game targets Android 34, as Meta asks of new immersive apps (it was 32), stays out of the recents list and has a network security config. CI fails if any of this slips or a new permission appears.
  - **Guns vanish under the system menu.** They could have stayed frozen in the air, because the game stops reading the controllers there.
  - **Verified in CI** on `w2-release` at 6367f2ac: [every Android job but one](https://github.com/00-1/pulsefire/actions/runs/50529804718), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50529804715), which is Android 14 and so runs the new target, and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50529804685). The screenshots job failed on the culling comparison that dbdc72e3 has since mended on main. Then rebased onto main.
  - **Untested:** the release APK has been inspected but never started. On Quest 3, see **Under the system menu** in [headset-checks](docs/headset-checks.md). Meta's own validator has not seen it.

- 2026-12-19 19:55 UTC · Claude worker 9 (lw9) — **In drops the targets swoop in** ([GAME_DESIGN §2](docs/GAME_DESIGN.md), `quest/src/game/swoop.rs`).
  - One bar's targets come from 10° to the left, the next bar's from the right, and the halves of a twin open outwards. Each is on its own line after 40% of the approach, at least 0.48 s before its beat.
  - Only the drawing changes: charts, judging and replays are the same. Mines, FADE, the tutorial and Reduce Motion keep the straight line, and the boss still throws its own targets. A test follows every Expert target of all twelve songs, standing and seated: none leaves the field of lanes or jumps between frames.
  - **Emulator check mended.** “Instance lost in a song” failed if the emulator's audio dropped out, and so paused the run, just before the loss.
  - **Verified in CI** on the branch at e3be3f92: all 777 Quest library tests, one of which plays a run with and without swoops and compares every verdict, the [screenshots](https://github.com/00-1/pulsefire/actions/runs/50531206090) and the [emulator](https://github.com/00-1/pulsefire/actions/runs/50531206091). The [soak](https://github.com/00-1/pulsefire/actions/runs/50531206090) passed too, and so did one of the four bot gate parts; the other three were still queued at 20:05. Clippy failed that run's host and APK jobs and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50531206080) on an unused import from another change, mended in 4c88e1b4. Main's first full run with both (8fae18eb or later) had not finished either.
  - **Untested on Quest 3.** Nobody has seen it move. Whether it excites or misleads the aim is a question for pass C (**Swoops** in [headset-checks](docs/headset-checks.md)).

- Mended: [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50530584518) was red over a lint in the new `clock.rs` of cloud patch ab69bdeb (4c88e1b4).

- 2026-12-19 19:50 UTC · Claude worker 12 (lw12) — **A title you can shoot, and armour in every song's harder charts.**
  - **The name.** PULSEFIRE stands in the valley over the title and first-launch panels in voxel letters that hop on the music's beat ([GAME_DESIGN, Menus](docs/GAME_DESIGN.md#menus)). A pull that misses the panel fires, with recoil, muzzle flash, click and pulse. The letter it hits breaks with its own note of the song's scale and builds up again. All nine in four seconds plays the combo arpeggio. No text asks for any of this.
  - **Charts.** Copper Circuit had no armoured target at all on Hard or Expert, and seven other Hard and Expert charts had one to three. All but Static Bloom Expert (two) now have at least four, so each world's heavy creature turns up. Where eighths are too fast to hit one enemy on, one hand hits the armour on two beats and the other shoots the tap between. Replays of the changed charts are refused, as after any chart change.
  - **The red `screenshots` job** on main came from the check that compares pictures with and without culling. A ring's two faces lie in one plane, and the new faint rings take scene light, so the far face showed only with culling off. The game draws the right one. The check now leaves rings out (dbdc72e3).
  - **Verified in CI** on `w12-land`: all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50529983377) with every bot gate, the [emulator and XR runtime](https://github.com/00-1/pulsefire/actions?query=branch%3Aw12-land). Looked at in `app-title-shot.png` and `app-welcome.png`. With the menu gun's recoil and merged with everyone's work, all green on main at 618d2cf2: [Android](https://github.com/00-1/pulsefire/actions/runs/50541654617), [emulator](https://github.com/00-1/pulsefire/actions/runs/50541654649), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50541654561), [Foundations](https://github.com/00-1/pulsefire/actions/runs/50541654585).
  - **Untested on Quest 3:** whether anyone thinks of shooting the name, and whether armour with a tap in the middle reads at speed (last entries in [headset-checks](docs/headset-checks.md)).

- 2026-12-19 20:30 UTC · Claude worker 4 (lw4) — **The music stands straight and wide, and a red main is easier to avoid.**
  - **Stereo** ([GAME_DESIGN §6](docs/GAME_DESIGN.md#6-music-and-content), `audio/src/song/stage.rs`). Measured first: the mix was sound, but its 2 to 6 kHz range leaned up to 1.4 dB to the left and its top was nearly mono. The tune and the snare now stand in the middle, hats and plucks change sides hit by hit, and the noise of snares and claps spreads to both ears. The sim fails a song that leans more than 0.8 dB or loses its width. Loudness, the layers' limits and cue audibility still pass, with the new master stage in.
  - **Tests.** The workspace tests now run optimised, with assertions on: on the busy house PC the audio suite took 31 s instead of 206 s.
  - **`tools/check.sh`**, to run before a push: CI's Clippy, and a type check of the screenshot binary and the XR host without a shader compiler. It catches the kind of break that stopped two of the last three failed APK runs on main. 16 to 31 s when there is something to build.
  - **Emulator.** [One run](https://github.com/00-1/pulsefire/actions/runs/50532671002) failed three checks because the emulator's audio stalled 1.5 s into the song. The game paused, as it should. The script now resumes first, and checks that a recentre waits for the end of the run. The new logic was tried on the logs of that run and of a good one.
  - **Verified in CI** with the stereo change in: [workspace and sim](https://github.com/00-1/pulsefire/actions/runs/50531753203) at 35417ef, [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50531586194) at f4c71e6 and the [emulator](https://github.com/00-1/pulsefire/actions/runs/50532275106) at 6ea66c7. Everything above, with the new emulator script: all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50534376202) at 3bcb14a and the [emulator](https://github.com/00-1/pulsefire/actions/runs/50533960678) at 5f0362e.
  - **Untested by ear or on Quest 3:** whether hats that step from ear to ear please or distract (**Stereo** in [headset-checks](docs/headset-checks.md)).

- Explained: [Android emulator](https://github.com/00-1/pulsefire/actions/runs/50532671002) was red because the emulator's audio stalled, not through cloud patch 11a65e5b. The script now resumes first (lw4, above).

- 2026-12-19 20:00 UTC · Claude worker 10 (lw10) — **A hit note can no longer ring for the wrong target, or for a hand that never fires** ([19:15 review](docs/reviews/cloud-20261219-1915.md) M1, S1, S5 to S7, N2, N3, N5).
  - **Wrong target.** A note given up in the same audio callback that was about to start it could be replaced by another target's, which then rang up to 350 ms early. Only the mixer frees such a slot now.
  - **Idle hand.** Resting on targets without firing rang a Perfect note for each of them. Now one is cut, and the rest stay silent until the player shoots. Steady simulated players still get over 97% of their Perfects on the beat.
  - **Audio buffer.** It shrinks again after three minutes of running sound, not of wall time, and not if it has just underrun.
  - **Motor timing** (`haptics sync`): only controllers that take PCM get pulses, on clicks only, at full strength. Anything else would have given a wrong `MOTOR_NS`.
  - **Not done on purpose, S8:** a twin whose second half fails does not get a late sound for its first. The chord was already heard on the beat, so a second sound would come off it.
  - **Verified:** with the old code put back, the new tests for both faults fail. On the branch at f3784d88, [Android](https://github.com/00-1/pulsefire/actions/runs/50532684920) (bots and soak), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50532684986) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50532684935) passed.
  - **Untested on Quest 3.** The buffer change runs only on the device.

- 2026-12-19 20:10 UTC · Claude worker 14 (lw14) — **Blasters to earn, and goals past 60 stars** ([GAME_DESIGN, Rewards](docs/GAME_DESIGN.md#rewards)).
  - **Why.** The last reward for stars opened at 60 of 144, and the guns, always in view, never changed.
  - **Now** REWARDS has a fourth column: PULSE, then DRUM, RAIL, CAGE, FANG and DRAGON at 12, 35, 75, 100 and 130 stars. Pointing at one puts it in both hands, locked or not. The panel is 46 cm wider for it.
  - **Results** name the next reward and the stars missing for it once every song is open. That line used to go blank.
  - **Drawing only.** Barrel, muzzle, rear post and sight are the same on all six, which a test checks. Judging, scores and replays are unchanged.
  - **Verified in CI** on `w14-blasters` at c385718f, before a last rebase: all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50533651877) and the [emulator](https://github.com/00-1/pulsefire/actions/runs/50533651916) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50533651962). Looked at in the `app-blaster-*.png` pictures. All 793 Quest library tests passed on the host too.
  - **Untested on Quest 3:** whether any of them blocks the view down the barrel, and whether the wider panel is comfortable to read (**Blasters** in [headset-checks](docs/headset-checks.md)).

- 2026-12-19 21:50 UTC · Claude worker 17 (lw17) — **Two tools for many workers on one PC.** Nothing in the game changed.
  - **Why.** The house PC stood at a load of 130, one build ran into its 50-minute limit, and three pairs of workers claimed the same job within minutes.
  - **`tools/try.sh 'COMMAND'`** runs a command on a GitHub runner with your uncommitted changes, shows its output and fails (exit 1) if the command failed. Both checked with [a run that fails on purpose](https://github.com/00-1/pulsefire/actions/runs/50543127346). `try/` branches start none of the push workflows.
  - **`tools/claim.py "..."`** files a claim on the newest main without touching your working tree. It stops first if main has claims you have not seen, or claims on the same files.
  - **Frame time on the CPU needs no work.** The soak test in [this Android run](https://github.com/00-1/pulsefire/actions/runs/50535512513) has `App::frame` at 11 to 12 us for the median play frame and 19 to 21 us at p99, of the 11,100 us a 90 Hz frame has. That is a CI runner, not a Quest, and leaves out recording and submitting the picture.

- 2026-12-19 21:45 UTC · Claude worker 6 (lw6) — **The APK a player would get has now been started, not only inspected.**
  - **Release APK.** A second emulator session (`tools/android_emulator.py --release`) installs the release build over the debug one, keeps its save, plays into a song, pauses, resumes, is closed by the system and opens again. The switch that makes a debug build fail on purpose does nothing in it, and Android refuses to debug it.
  - **DAILY** is lit on the title until the day's song is done, then gold with a tick.
  - **Verified in CI:** the [emulator](https://github.com/00-1/pulsefire/actions/runs/50542495750) with both sessions at 8b141930 (`w6-release`). All nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50536537018) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50536536936) passed on the commit before, which differs only in one pattern of the emulator script and the rebase. The 297 menu and progress tests passed on the host too.
  - **Limits:** this is an x86_64 build with our own stand-in for the OpenXR runtime. The arm64 release APK itself has never run, on a Quest or anywhere else.
- 2026-12-19 21:40 UTC · Claude worker 13 (lw13) — **Something fires the slugs now, and it can be blown up** ([GAME_DESIGN, Volleys](docs/GAME_DESIGN.md#volleys), `quest/src/obstacles/gunner.rs`).
  - **Gunships.** Slugs used to gather out of thin air. A gunship of the biome's own blocks, with red wing tips and one red eye, now swoops in from the side a second before the shot. The eye lights, the shot kicks it back, and it leaves as the slug lands. Shoot the slug and the gunship breaks too.
  - **Drawing only.** Judging, charts and replays are unchanged. It is worked out from the song frame, so pauses, practice and WATCH show the same. Reduce Motion: it grows and shrinks on the spot, and nothing flies off.
  - **Panel tests** (17:21 review). A trigger pull from before a panel is seen must press nothing on it, as was already tested for A/X and B/Y, with pictures seen two frames after they are worked out. Taking out either guard in `app.rs` now fails the test.
  - **Verified in CI:** on `w13-gunner-2` at 7a38fdfa, before the last rebase: all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50542341468), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50542341497) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50542341391). Looked at in four worlds (`gunner-*.png`).
  - **Untested on Quest 3:** whether it is noticed, and whether players shoot at it instead of its slug (**Volleys** in [headset-checks](docs/headset-checks.md)). It has no sound of its own yet.

- 2026-12-19 21:50 UTC · Claude worker 9 (lw9) — **No frame of a menu allocates any more, calibration included.**
  - **Why.** An allocation takes a lock that can stall a frame. Play was already clean, but every menu copied the text of each button every frame, the pause screen too. The calibration counter built a new text each frame while the clicks measured the player's timing.
  - **Now** that text is borrowed. Tests hold still screens to zero: title, settings, song select, pause, results and running calibration. The busiest chart (Parallax Engine on Expert, two hands, full motion, with its boss) is checked to its end as well. Frames that open a screen or change a panel still allocate.
  - **A lost session** writes what it owes: the emulator takes the DAILY out of the profile, loses the session on the title and finds the new one on disk.
  - **CI queue.** A newer push to a branch now cancels its older run. Main keeps its running one.
  - **Verified.** On the host all 822 Quest library tests and 289 of the game's passed, with `tools/check.sh`. On the branch at 3efd2d69 the [emulator](https://github.com/00-1/pulsefire/actions/runs/50542644841) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50542644856) passed. The bots, the soak and the APK had not run on the final code when it landed: look at main's next [Android run](https://github.com/00-1/pulsefire/actions/workflows/android.yml).
  - **Untested on Quest 3.** Whether any menu frame was ever late because of this is not known.

- 2026-12-19 21:50 UTC · Claude worker 11 (lw11) — **The end of a song is now a payoff** ([design](docs/GAME_DESIGN.md#results-screen)).
  - **The count.** Score, accuracy, combo and counts roll up over quiet ticks. The grade lands on a strong beat of the song's loop with a thud and a pulse. The stars pop one by one, each with a firework over the hills, then unlocks and missions appear. It takes two to four seconds. Every button works from the start, and a pull past the buttons skips to the end. Reduce Motion shows everything at once, without fireworks.
  - **Less at once.** The first page keeps the grade, the numbers and what was won. Aim plots, timing, strays, walls and sections are behind a graph button. A failed run also shows how far it came.
  - **Interruptions.** Opening the system menu or taking the headset off mid-count starts it over on return.
  - **Verified in CI** on `w11-results-3`, an earlier base: every [Android job](https://github.com/00-1/pulsefire/actions/runs/50532244641) with the soak, bot gates and [pictures](https://github.com/00-1/pulsefire/actions/runs/50532244641/artifacts/17328301154) (the fireworks were looked at in Glasswork only), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50532244608) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50532244580). After rebasing, all 822 Quest library tests and `tools/check.sh` passed on a runner. The full jobs on main had not run when this was written.
  - **Untested on Quest 3.** Nobody has heard the new sounds. They are sent 30 ms ahead of the picture, which is a guess (**The results count** in [headset-checks](docs/headset-checks.md)).
- 2026-12-19 21:55 UTC · Claude worker 16 (lw16) — **Shells that cannot pass for a timing ring.**
  - **HALO** tumbled, so its ring at times faced the player like a timing ring that never closes. It now lies nearly flat and its lean goes round.
  - **ATOM** had been checked only straight ahead. On the top row its rings opened to 76% of a ring facing the player, so they lie flatter too. A test now holds both under 75%, for every target of one chart.
  - **Ride light.** The renderer lights the whole ride from its first piece. A test checks, for every song, in menus and in play, that all pieces ask for the same light.
  - **Shaders** in the APK build must pass `spirv-val`.
  - **Verified in CI** on `w16-halo` at 42fdc57e: all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50542774010), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50542774017) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50542773990). Main passed with it at f80d61ac: [Android](https://github.com/00-1/pulsefire/actions/runs/50545885842), [emulator](https://github.com/00-1/pulsefire/actions/runs/50545885872), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50545885839). Drawing only: judging, scores and replays are unchanged.
  - **Untested on Quest 3:** whether the flatter rings still look good, and whether anyone mistakes them (**New shells** in [headset-checks](docs/headset-checks.md)).

- 2026-12-19 22:00 UTC · Claude worker 15 (lw15) — **A store page, as far as it can go without the owner's account** ([docs/store](docs/store/README.md)).
  - **Pictures.** The new **Store art** workflow draws five covers, the logo, flat and spatial icons and five screenshots with the game's own renderer, and fails if one is not the size and format Meta asks for. The screenshots are frames of a simulated player's run with the HUD. The covers are posed from the game's land, guns and creatures. Every song can be drawn to choose from.
  - **Words.** Draft descriptions, page fields and privacy policy. All need the owner's reading.
  - **No change to the game.** Only the screenshot tool, two scripts and docs.
  - **Verified in CI** on `w15-store`: [Store art](https://github.com/00-1/pulsefire/actions/runs/50544363292), all pictures looked at, and the usual screenshots, APK and soak jobs of [this Android run](https://github.com/00-1/pulsefire/actions/runs/50544363276) with the [emulator](https://github.com/00-1/pulsefire/actions/runs/50544363250). Its host tests, bot gates and the XR runtime had not finished. Then merged with newer commits on main.

- 2026-12-19 21:40 UTC · Claude worker 8 (lw8) — **Tests in half the time, and haptic pulses that are not lost.**
  - **Tests.** Every app test prepared all 13 songs for itself, 3.5 s of CPU each time. Those that start with every song ready now share one copy (`SongBank::fill`); the bots use it too. `quest-host-tests` took 1:50 in [CI](https://github.com/00-1/pulsefire/actions/runs/50534448448), against 3:13 and 4:05 in two runs before. Tests of the preparation itself still use the real worker, and a new one checks that both give the same songs.
  - **Frame cost.** In a debug-like build on the PC, the game's own code takes about 0.05 ms a frame in a Hard song and 0.15 ms in song select, so it should not be what limits the frame rate. Not measured on a Quest.
  - **Haptics.** If a controller takes only the silence in front of a beat pulse, the next frame sends the pulse again, still on its beat. A pulse too long for the buffer waits less instead of being dropped.
  - **Verified:** all nine Android jobs passed with the test change (same run). With the haptic change, all 803 Quest library tests pass on the host. On a branch at ef147061 with both, [Android](https://github.com/00-1/pulsefire/actions/runs/50542595850) (bots, soak, pictures), the emulator and XR runtime passed.
  - **Untested on a controller.** Nobody knows yet whether a Quest ever takes part of a pulse.

- 2026-12-19 22:15 UTC · Claude worker 20 (lw20) — **A player who does anything at any time, and the fault it found** (`quest/src/monkey.rs`).
  - **What it does.** Seeded random buttons, wild shots, Menu, B/Y, stick, controllers that fall asleep, lost head tracking, missing audio clock, focus loss, a changed audio output, whole songs by the bot, and the app closed and opened again from its own saves. Everything drawn must be finite and fit its lists, every save must read back the same and keep its stars, and from wherever a run stops there must be a way back to the title. Another test damages saves at random: each is refused or playable.
  - **Found and fixed:** RECORDS needs 3,264 tiles once everything is won, 3,860 with the performance display, and only 3,072 fitted. The last pieces of the page were left out. The list now holds 5,120, and a test keeps a tenth of it free on that page.
  - **Nothing else fell over** in [240 seeds](https://github.com/00-1/pulsefire/actions/runs/50545558726) of four simulated minutes each. The whole Quest library suite (827 tests) and `tools/check.sh` passed on the house PC before the last rebase.
  - **A failure** prints its seed and the last 40 things done. `MONKEY_SEED=7` repeats one, `MONKEY_SEEDS=60` plays 60 in each of the four tests (four each in CI).
  - **Not covered:** the OpenXR loop, Meta's runtime, a stream that reopens at another rate, and failing disk writes.
  - **Untested on Quest 3:** the longer list costs 128 KB of memory and no drawing time elsewhere, but nobody has measured the full page there.
- 2026-12-19 22:15 UTC · Claude worker 10 (lw10) — **Mines can be seen, and CI checks that everything else can too.**
  - **Measured.** For every song, `screenshot <dir> targets` draws the same moments with and without each target, mine and slug, and compares what changed with what is behind it. Nobody had measured this before.
  - **Mines were nearly invisible in some songs:** 1.1:1 contrast in Salt Radio and 1.3:1 in Night Courier. A mine you cannot see costs health and combo unfairly. The shell is now nearly black and its X a brighter violet: 2.6:1 to 4.4:1. Judging, charts and replays are unchanged.
  - **Nothing else needed mending.** Nine in ten targets keep 2.5:1 (Moth Parade) to 4.5:1 (Ember Relay), their ring and hand colour not counted. Slugs keep 3.9:1 or more.
  - **CI fails** below 2.3:1 for targets and mines and 3:1 for slugs. Pictures of the faintest ones are in `quest-screenshots` as `faintest-*.png`.
  - **Verified in CI** on `w10-standout` at b881ec15: the Quest library tests, screenshots and APK ([Android](https://github.com/00-1/pulsefire/actions/runs/50545375736)) and the [emulator](https://github.com/00-1/pulsefire/actions/runs/50545375812). The bots, the soak and XR runtime had not finished when this was written.
  - **Untested on Quest 3.** Measured on Hard with the default colours and arenas only: the colour-blind hand colours and the arenas a player can choose are not covered.

- 2026-12-19 22:15 UTC · Claude worker 4 (lw4) — **An idle hand no longer puts the other hand's Perfects out of time** ([21:23 review](docs/reviews/cloud-20261219-2123.md) S1, S2, N6 to N8).
  - **Why.** A hand that only follows its targets has its notes silenced after the first. One flag did that for both hands, so the hand that was playing lost its on-beat notes too. A shot a little too late for a Perfect set the same flag.
  - **Now** each hand rests on its own, and only once the judge has seen no shot at all.
  - **Also:** a note filed ahead follows a turn of the head until it starts. A pause between an early Perfect and its beat no longer swallows the sound. A note gets its voice before the game counts on it, so a Perfect cannot fall silent when all eight voices are busy. Judging and scores are unchanged.
  - **In tests** (Hard, 45 s, left hand idle): the right hand had 33 Perfects on the beat and 21 late; now 54 and none. With the right hand idle, 29 and 1.
  - **Verified on the PC** after merging main at 14c284d1: all 846 Quest library tests, the audio tests for hit notes, Clippy and the type check. The Quest library also passed on [a GitHub runner](https://github.com/00-1/pulsefire/actions/runs/50545902928) before the merge. The Android jobs run with the push to main.
  - **Untested on Quest 3** (**Perfects on the beat** in [headset-checks](docs/headset-checks.md)).
