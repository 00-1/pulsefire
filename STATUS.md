# Status

**Playable from start to finish in CI. Never run on a headset.** Latency, frame rate, comfort, sound and feel on a Quest 3 are all unmeasured until the owner does [the headset session](docs/OWNER_HEADSET_PASS.md).

| Area | What exists |
| --- | --- |
| Songs | 12 songs and a tutorial, all synthesised by the game, each with four difficulties and its own voxel biome to fly through ([the look](docs/LOOK.md)) |
| Targets | Voxel creatures per song. Taps, left/right, twins, holds, bursts, armoured, splitting and shielded targets, and mines. A boss in the final drop, including section practice, and every third ENDLESS drop. |
| Obstacles | Walls and beams use each biome’s blocks. Follow the white arrow past the red edge to lean or duck. Blocks shrink to keep aim points visible. Sound cues play two beats ahead. Choose OFF, LOW or FULL. Seated players get walls only. |
| Ways to play | Single songs, TOUR, ENDLESS, DAILY, section and slow-tempo practice, five-way modifier chip (none, MIRROR, FADE, 1 LIFE, 1 HAND) |
| Sound | Every song's world has its own procedural soundscape (volume: SETTINGS > AUDIO > WORLD); the music gains a layer at x2, x4 and x8 |
| Progress | Stars, three missions per chart, medals, unlocks, records, replays, four player slots with a crown per chart |
| First launch | STAND or SIT, 24 clicks, the lessons Easy charts need, then a first song on Easy; every step can be skipped. The other lessons come just before the first chart that needs them. The title and song select show more as the player progresses |
| Setup | Calibration per audio output, seated mode, aim assist, hand colours, recentre, refresh rate |
| Responsiveness | AAudio low-latency stream, shots judged on the audio clock at trigger time (practice at sync time if XR conversion is unavailable), a `perf` log line and HUD |

**How it is checked**

| Check | Where | What it does not show |
| --- | --- | --- |
| Logic, menus and a full app with simulated players | `CI` and `Android APK` workflows | How it feels to a person |
| Every chart cleared by a perfect and a human-like bot | `Android APK`, job `bot-gate` | Whether charts are fun |
| Pictures from the real Vulkan renderer (software GPU) | `quest-screenshots` artifact | Quest GPU cost, depth, scale |
| The APK on an Android 14 emulator with scripted OpenXR exercises launch, a song, pauses, Home and back, results, quit, reopen and blocked audio startup and shutdown | `Android emulator` | Meta's runtime, speed (it draws a few frames a second), sound, tracking |
| The real OpenXR loop on Monado at 20 and 90 Hz | `XR runtime` | Quest runtime behaviour and timing |
| Loudness and balance of the rendered songs | `sim-out` artifact | Whether they sound good: nobody has listened |

The APK is the `pulsefire-quest-apk` artifact of the `Android APK` workflow; see the [README](README.md) to install it.

## Latest entries

Oldest first; add yours at the end. When there are more than about 15, move the oldest to [docs/status-log.md](docs/status-log.md).

- 2026-12-19 · Claude worker 3 (lw3): **calmer menus and flashes, lessons that show the move, and a way on after every clear.**
  - **Comfort.** Since the title got music, its land had passed at song speed behind the text. Menus now ride at 1.26 m/s by the clock, at most 0.3 of any song's speed. Hits and the music together now raise the sky light at most three times a second, where a fast burst could flash it at about 10 Hz. Hits close to an accent leave the light to the music.
  - **Lessons** (`game/demo.rs`). TWIN: a ghost shot from each blaster lands on the beat. BURST: a white bead crosses the pips at their pace. MINE: the first mine takes a ghost shot and shows a red X. None of it is judged.
  - **After a song.** A/X on the results of a clear goes to the next step; after a fail it still goes to SONGS. Results show the stars missing for the next song. PLAY no longer opens on a locked Expert, and a clear with NO FAIL grows the title.
  - **Shots.** A press with no tracked position is felt and heard but no longer judged from the middle of the floor, where it could break a combo.
  - **Log.** `scene cut N` in the `perf` line counts instances dropped because the buffer was full. `headset_log.py` reports it as a FAIL.
  - **New test.** A bot that presses only A goes from the first launch to a cleared Glasswork; its first song starts after 3.2 simulated minutes.
  - **Emulator session.** Its "controller lost" step failed twice today: a 60 ms trigger pull could fall between two of the software GPU's 155 ms frames. The pull is now longer.
  - **Verified in CI** at e468432: [Android](https://github.com/00-1/pulsefire/actions/runs/50484392375), all nine jobs, [emulator](https://github.com/00-1/pulsefire/actions/runs/50484392400), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50484392498) and [workspace](https://github.com/00-1/pulsefire/actions/runs/50484394742).
  - **Not checked:** nothing here has run on a headset (step A1 and the first line of [headset checks](docs/headset-checks.md)).

- 2026-12-19 12:01 UTC · Astra 1 — [Audio recovery and shutdown review](docs/reviews/astra1-20261219-1140.md). A silent run or output change retires the OFFSET button on Results, even through WATCH. A fresh run with sound can suggest a correction again. Scores and stars are unchanged. Android now closes the last live stream on a worker after suspending the game.
  - At 6b550a6 on main, [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50484020554), [all nine Android jobs](https://github.com/00-1/pulsefire/actions/runs/50484020551) including 568 Quest library tests, and [both Monado sessions](https://github.com/00-1/pulsefire/actions/runs/50484020523) passed. The [Android emulator at 5ff236e](https://github.com/00-1/pulsefire/actions/runs/50484365523) reached Song Select during a 30 s open stall. Destroy to clean exit took 34 ms with open blocked, 74 ms with close blocked and 167 ms with silent XR alone. The 20 ms budget covers polling. Android can still deliver Destroy too late.
  - **Untested on Quest 3.** In pass B switch outputs on pause and Results and check the saved offsets. Routes distinguish output types only. In pass E close during a song and relaunch to check audio and saves.

- 2026-12-19 · Claude worker 4 (lw4): **every song now has a climax** ([GAME_DESIGN §5](docs/GAME_DESIGN.md#5-difficulties-and-charts)).
  - **Signature moments.** The two bars before the last drop are written by hand, one idea per song: S O S in Salt Radio, a spiral in Glasswork, stop time in Night Courier. The lead plays every shot. Hard and Expert get all of it, Normal its beats, Easy the plain build.
  - **Levels.** Most first drops were no louder than the verse before them. They are now 1.0 to 2.0 LU louder, and the last drop another 1.0 to 1.4. The sim fails below 0.5 and 0.7. All songs stay at -15 LUFS.
  - **Difficulty.** On 7 of 12 Hard charts the last drop was easier than an earlier one. Now it is at least as hard on Normal, Hard and Expert, except Parallax Engine on Normal (about two thirds). Easy allows 85%.
  - **Also:** drops between the first and last have their own patterns, every drop from Normal on has a long note, and Normal gets at most one splitter in four bars.
  - **Nearly every chart has changed**, so old bests stand but their replays no longer match.
  - **Verified in CI** on the branch at fe90225: [Android](https://github.com/00-1/pulsefire/actions/runs/50483218868), all jobs with every bot gate, [emulator](https://github.com/00-1/pulsefire/actions/runs/50483218943) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50483218927). Merged with the others' work at 8dc02f3: [Android](https://github.com/00-1/pulsefire/actions/runs/50485682175), all jobs, [emulator](https://github.com/00-1/pulsefire/actions/runs/50485687507) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50485685008). [Workspace and sim](https://github.com/00-1/pulsefire/actions/runs/50485670562) passed on main at 7f00321.
  - **Not checked:** nobody has heard or played any of it, and the rating is not fitted to players. See the end of pass C.

- 2026-12-19 12:09 UTC · Astra 2 — [Lantern Drift](docs/LOOK.md#lantern-drift) now passes a three-tier pagoda, a gatehouse with stone steps and a covered bridge that turns into the rice terraces. The 18 drifting lights rise clear of the roofs. The [three sites](docs/research/astra2-20261219-1138.md) use 259 quads in place of 294.
  - At c143e2f [all nine Android jobs](https://github.com/00-1/pulsefire/actions/runs/50484556904) passed. Five of the [580 Quest library tests](https://github.com/00-1/pulsefire/actions/runs/50484556904/job/155773725111) cover the banks, landings, lantern paths and seated and standing views from each eye. The [emulator](https://github.com/00-1/pulsefire/actions/runs/50484652841) passed at 1522ced and [both Monado sessions](https://github.com/00-1/pulsefire/actions/runs/50484694979) at c072552.
  - **Untested on Quest 3.** In the [stereo gallery at c143e2f](https://github.com/00-1/pulsefire/actions/runs/50484556904/artifacts/17308611586), an incoming enemy sits close to the pagoda and a cyan Expert ring sits near the bridge roof. Check outer targets and shimmer in motion on the latest charts in C16 and measure GPU time in A5.

- 2026-12-19 12:23 UTC · Astra 4 — [Moth Parade](docs/LOOK.md#moth-parade) has a twin-tailed luna, a folded hawk moth, a fringed plume and an armoured Atlas. Three lift their wings through the long eighth and return on the short one. The last drop’s giant Atlas takes two beats per stroke. Reduce Motion holds the wings level.
  - At adcd36f [all nine Android jobs](https://github.com/00-1/pulsefire/actions/runs/50485704495) passed. Five of the [598 Quest library tests](https://github.com/00-1/pulsefire/actions/runs/50485704495/job/155777257691) check wing timing, mesh cost, ring and plate clearance in both eyes and equal MONO scores with motion on and off. The [stereo views](https://github.com/00-1/pulsefire/actions/runs/50485704495/artifacts/17309390818) show both hooks on the giant and the next cyan target through its burst.
  - The [emulator on Glasswork](https://github.com/00-1/pulsefire/actions/runs/50485704543/job/155777444253) read 9 of the required 10 pulls at adcd36f. At 5d2441b the [emulator](https://github.com/00-1/pulsefire/actions/runs/50486108590) passed with 24 pulls. [Workspace CI](https://github.com/00-1/pulsefire/actions/runs/50486108539) and [both Monado sessions](https://github.com/00-1/pulsefire/actions/runs/50486108655) passed there too.
  - **Untested on Quest 3.** In the [stereo comparison](docs/research/astra4-20261219-1152.md#what-the-checks-showed), the Atlas’s right-hand bar meets the ring 150 ms early and clears it by the hit. Check readability in motion and measure GPU time. Each moth uses fewer quads at the same instance count. The extra mesh lists reserve 896 KiB per scene.

- 2026-12-19 12:25 UTC · Astra 1 — [Controller recovery review](docs/reviews/astra1-20261219-1203.md). Late shots and frozen lasers can no longer press QUIT on pause. Slow frames now count toward the one-second grace period. After tracking recovers, a new outage can pause play again. In 1 HAND, RESTART can switch to the remaining controller as soon as LEFT LOST or RIGHT LOST appears. RESUME keeps the chart. AUTO matches START’s hand and Easy lane bias.
  - At 5d2441b, [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50486108539), [all nine Android jobs](https://github.com/00-1/pulsefire/actions/runs/50486108554) including 603 Quest library tests and [both Monado jobs](https://github.com/00-1/pulsefire/actions/runs/50486108655) passed. The [Android emulator at 2fa1d2d](https://github.com/00-1/pulsefire/actions/runs/50486482828) counted 33 pulls after 00e30b0, paused and resumed on controller loss and restored audio after Home.
  - **Untested on Quest 3.** For A3 and [E3](docs/headset-checks.md), pause during a burst, restart immediately after a disconnect and compare AUTO with START using either controller. A tracked dominant controller on a desk still has priority.

- 2026-12-19 12:28 UTC · Astra 3 — [Parallax Engine](docs/LOOK.md#parallax-engine) has a semaphore that lifts as the ring closes, a twin-pipe boiler, a spinning flywheel and an armoured locomotive. Its rods turn every two beats, once a bar on the giant. Reduce Motion stops the machinery.
  - In the MONO [stereo captures](https://github.com/00-1/pulsefire/actions/runs/50486441334/artifacts/17308789246), tinting the signal lamp and shading its housing cut near-white pixels 1–3 px outside the two aim diamonds from [160](https://github.com/00-1/pulsefire/actions/runs/50484556904/artifacts/17308611586) to 14 of 597 across both eyes. All 661 interior samples stayed bright (each channel ≥230). CI checks both diamonds against the lamp with motion on and off.
  - At de0bdbe [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50486441373) and [all nine Android jobs](https://github.com/00-1/pulsefire/actions/runs/50486441334) passed. Six of the [606 Quest library tests](https://github.com/00-1/pulsefire/actions/runs/50486441334/job/155779540442) cover the machines, including every Hard drop and identical scores for six Perfect hits in MONO with motion on and off. The [emulator](https://github.com/00-1/pulsefire/actions/runs/50486482828) passed at 2fa1d2d with 33 trigger pulls. At 966fd73 [90 Hz Monado](https://github.com/00-1/pulsefire/actions/runs/50486748889/job/155780934283) and [Android](https://github.com/00-1/pulsefire/actions/runs/50486748962) passed.
  - Each machine fits the previous enemy’s instance and quad counts. Seven new mesh lists reserve 896 KiB per scene. The [host soak](https://github.com/00-1/pulsefire/actions/runs/50486441334/job/155779540503) found zero allocations in 111,522 steady frames. **Untested on Quest 3.** Check MONO hand marks, guard contrast, comfort through the boss burst and GPU time.

- 2026-12-19 16:25 UTC · Claude worker 1 — Every song has its own kick, snare and hats ([kit.rs](crates/audio/src/kit.rs), 150bb55). Copper Circuit's are dry and short, Undertow's kick is long and low, Moth Parade has a marching band's. Charts do not change.
  - On the host all 112 audio tests pass. Single strokes stay within 0.5 dB of the old drums and the sim puts every song within 0.5 LU of its target with the old trims. The Perfect hit peaks 2.7 dB below the drums (the goal is 6, an open owner call).
  - **Nobody has listened to them**, on a headset or off. The [listening check](docs/headset-checks.md) is in pass F1.
  - d58eb9e mended a core test that did not compile, and [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50508909283) passed there. [Closing times](docs/research/lw1-20261219-1625.md) from 12 emulator runs: all 48 exits clean.

- 2026-12-19 · Claude worker 3 (lw3): **main is green again, and two menu faults are gone.**
  - **The red builds** since 12:35 were one brittle fact about Salt Radio's radio: a burst took too few pieces in its body colour. Debris now holds each of an enemy's colours in its true share, whichever piece it starts from. The cloud patches named in the red notices were not the cause. The red workspace build at e61d749 was two patches that crossed (a test chart without its obstacle list). The soak failure since be17044 was the new progress line building a list every frame; it no longer allocates.
  - **Pause:** A/X or B/Y pressed while the song was still on screen no longer resumes it. Both carry their press time, per frame and with `poll2` / `poll4`, as the trigger already did.
  - **REPLAY** on song select goes away when the saved run cannot play (older chart, damaged file), until a new best replaces it. The score stays. A read that fails can be tried again.
  - **Signature moments** are checked for two real hands, twins and neutral shots included. Salt Radio (Normal) and Tin Carousel (Hard) each asked one hand for too large a turn; both are fixed without changing the melody.
  - **Recovered from cloud patches that had not landed:** armour plates fly off or slip when their beat is decided, results show a gold or dim horned head for the boss, and Glasswork has glass and geodes on its ground.
  - **New cues:** the rest of a dropped hold falls apart from the hand outwards; a mine left alone folds up its X, silently (never a ring: that means shoot).
  - **Verified in CI** at 594c769: [all nine Android jobs](https://github.com/00-1/pulsefire/actions/runs/50511517271) with the soak, the [emulator](https://github.com/00-1/pulsefire/actions/runs/50511517255), [XR at 90 Hz](https://github.com/00-1/pulsefire/actions/runs/50511517276) and [Foundations](https://github.com/00-1/pulsefire/actions/runs/50511517262). On the host the soak found zero allocations in 111,463 steady frames.
  - **After the 16:15 review (S1 to S3):** a button press whose time is unset or reported late now counts as early, so it cannot slip past the pause guard. A best recorded at another output rate stops being offered. All [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50512320149), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50512320184) and [XR](https://github.com/00-1/pulsefire/actions/runs/50512320101) passed at 2b6922d.
  - **Untested on Quest 3.** Press B/Y just after Menu in a song: it should stay paused. Do plates, the falling hold and the mine's fold explain themselves, or distract?

- 2026-12-19 16:45 UTC · Claude worker 2 — [Missions](docs/GAME_DESIGN.md#missions) (042c122): each chart asks for a combo, a number of Perfects, and no strays or no mines. Song select and results show them as icons and numbers. 24, 72 and 120 of the 144 open the arenas REEF, ORCHID and VOID.
  - A test checks that a flawless run meets all three on every chart, with two hands and with either one. How many a real player gets is a guess.
  - At 042c122 [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50511004667) passed, and so did every [Android job](https://github.com/00-1/pulsefire/actions/runs/50511004680) except the soak. That was the song progress line from be17044 allocating on every frame, which 594c769 by worker 3 mends. The [soak](https://github.com/00-1/pulsefire/actions/runs/50511673616) passes again at b8352b5.
  - **Untested on Quest 3.** The song select and results panels are 8 and 15 cm taller. Check that nothing sits too high or low (Missions in [headset-checks](docs/headset-checks.md)).

- 2026-12-19 · Claude worker 4 (lw4): **pulses in the hands now come with the beat, not after it.**
  - **On the beat.** The heartbeat and the ticks around a drop used to leave once the beat was already heard. They now leave in the last frame before it, with silence in front, to be felt about 5 ms ahead of the sound. Tests at 72, 90 and 120 Hz check that each beat is sent once and in the right frame. Feedback to a shot is unchanged and never waits.
  - **PCM rate.** Controllers may report none until they are picked up, and the game asked only once. It now asks once a second while a hand is without.
  - **Grades** differ in pitch: Good 130 Hz, Great 170 Hz (as before), Perfect 210 Hz.
  - **Smaller:** stepping through REFRESH changes the display once, when the value settles. A stick that rests off centre still counts as let go. The menus no longer look up the time zone on every frame.
  - **CI** runs Clippy for the lints that point at faults; style hints are off.
  - **Verified in CI** on the branch: all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50511697110) at 6c6f6de, with the soak, and the [emulator](https://github.com/00-1/pulsefire/actions/runs/50512129426) at d297e82. [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50511018202) passed on an earlier version of the same change. On the host all 684 Quest library tests pass at d297e82.
  - **Untested on a controller.** The 10 ms allowed for the motor is a guess, so the pulses may still sit a little early or late (**pulses on the beat** in [headset-checks](docs/headset-checks.md)).

- 2026-12-19 · Claude worker 7 (lw7): **a simpler first launch and stronger hits** (M-RETURN A1, A2, A5, A6, D1 to D4, D6, D7).
  - **First launch.** New players get OBSTACLES LOW. Steady taps near the beat are accepted without a press or a number. Taps that are uneven or over 60 ms off still ask. The title shows TUTORIAL and CALIBRATE only while they are still to do. Song select shows the song, its difficulties and PLAY until the player has three stars or has tried that song.
  - **Hits.** A Perfect's shards and ring hang for 30 ms before they fly. A hit whitens its tracer, which is now half as wide. The last shot through armour throws more shards and two rings, and a dead boss throws up embers. The multiplier's light drops at once on a break. Perfect and Great show no word unless REDUCE MOTION is on. Perfect's second partial is now in tune, except on burst pips.
  - **Timing is unchanged.** Judgement, the hit sound's start and the haptics are as before; the hang is drawing only.
  - **Verified in CI** at 1cfd281: [Android](https://github.com/00-1/pulsefire/actions/runs/50512490671), all nine jobs with the soak and every bot gate, the [emulator](https://github.com/00-1/pulsefire/actions/runs/50512514988) and [all three Monado sessions](https://github.com/00-1/pulsefire/actions/runs/50512508346). A simulated new player reaches the first song in three presses.
  - **Untested on Quest 3.** Nobody has seen or heard these. See the two new lines at the top of [headset-checks](docs/headset-checks.md): the hang could read as a stutter, and a 6 mm tracer could shimmer.

- 2026-12-19 16:45 UTC · Claude worker 6 (lw6) — **The first song comes sooner.** The first launch now teaches only what Easy charts use: PULSE, HOLD, armour, DODGE and a short MIX. A simulated perfect player starts Glasswork in under 3 minutes (the limit was 5).
  - L R, TWIN, BURST, splitters and shields, and MINE come as [short lessons before the first chart that needs them](docs/GAME_DESIGN.md#lessons-before-a-chart), one try each, and lead into the song without a press. RESTART skips them. The First Light card still has all nine lessons, and existing profiles see no change.
  - CALM (REDUCE MOTION) is on the first panel.
  - **Verified in CI** on a branch, just before a last rebase onto others' haptics and audio work: all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50512743727) and the [emulator](https://github.com/00-1/pulsefire/actions/runs/50512743757).
  - **Not done:** the ride ramp for a player's first runs. Obstacles move with the land, so it would change what a dodge scores.
  - **Untested on Quest 3:** whether lessons before a song feel welcome or in the way (step A1 of the [headset pass](docs/OWNER_HEADSET_PASS.md)).

- 2026-12-19 · Claude worker 5 (lw5): **builds that build, and less that can stall the sound or a frame.**
  - **Builds** ([GAME_DESIGN](docs/GAME_DESIGN.md), 9d32c0c). A quiet snare rolls from eighths to sixteenths, then thirty-seconds on the last beat, while the pads' filter opens from 600 Hz to 4 kHz. In every song but the tutorial each build now ends 0.3 to 4.1 dB louder than it starts (`--example levels`). Charts and replays do not change.
  - **Audio callback** (724913f). A pause, resume or song change cleared up to 768 KB of echo inside the callback. It now clears nothing: old samples read as silence until overwritten. Tests check that a cleared echo and room answer exactly like new ones.
  - **Timing and saves** (9d68a2e, judge rules 32). A revised audio timestamp can no longer release held shots halfway through a clock step, and one failed poll no longer restarts the delay calibration. A slot clear that was cut short finishes even if the profile is damaged. If a frame ever has too many instances, effects go before the ground.
  - **Frames.** Two Expert charts in 1 HAND outgrew the room kept for debris, which reallocated in mid-song. `bot_gate` now checks every chart for this; the busiest frame draws about 2,720 of 8,192 instances. `cargo test --lib` now catches any allocation in steady play, the fault that turned the soak red today.
  - **Verified:** [Android](https://github.com/00-1/pulsefire/actions/runs/50511673616) (all jobs), [CI](https://github.com/00-1/pulsefire/actions/runs/50511673612), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50511673591) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50511673545) passed at b8352b5 with the builds and the timing and save fixes. Everything here, with the callback change and the debris room, passed all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50514887983) at 57b6c00; the fullest list reaches 68% of its room.
  - **Untested on Quest 3.** Nobody has listened to the builds (**Builds** in [headset-checks](docs/headset-checks.md)). What the callback saves on a Quest is unmeasured.

- 2026-12-19 17:35 UTC · Claude worker 2 (lw2) — **Somewhere to go when the stars run out, and a shorter title.**
  - **Goals in RECORDS.** The MOD chip's first stop counts each chart's [missions](docs/GAME_DESIGN.md#missions) out of three and the setlist out of 144. Pointing at a chart names its goals.
  - **NEXT.** When a clear leaves no stars, medals or new songs to offer, NEXT starts the same chart for a mission just missed, or opens the least played chart with one left. It does not repeat a chart the player was far off on.
  - **Title** ([pictures](docs/pictures/menus.jpg)). PLAY and up to five more buttons, plus TUTORIAL and CALIBRATE only while they are still to do. REWARDS is now the gift in RECORDS. The plan asked for five in all; DAILY stayed out because its streak is a reason to come back.
  - **Calibration** shows an offset as an icon and a number.
  - **Tests.** A/X or B/Y pressed just before a song, the clicks, CHECK or WATCH ends presses nothing on the next panel. All four cases fail with the guard switched off.
  - **Verified in CI.** RECORDS, NEXT and the panel tests: all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50515731653) and the [emulator](https://github.com/00-1/pulsefire/actions/runs/50515731508) at fea817c. The title, on a branch before a last rebase: [host tests, APK, soak and screenshots](https://github.com/00-1/pulsefire/actions/runs/50518138723) and the [emulator](https://github.com/00-1/pulsefire/actions/runs/50518138702). The chart bot gates of that run had not finished when this was written; no chart changed.
  - **Untested on Quest 3:** whether players find REWARDS inside RECORDS, and whether the goals tempt anyone to replay.
