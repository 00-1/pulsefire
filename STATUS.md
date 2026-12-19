# Status

**Playable from start to finish in CI. Never run on a headset.** Latency, frame rate, comfort, sound and feel on a Quest 3 are all unmeasured until the owner does [the headset session](docs/OWNER_HEADSET_PASS.md).

| Area | What exists |
| --- | --- |
| Songs | 12 songs and a tutorial, all synthesised by the game, each with four difficulties and its own voxel biome to fly through ([the look](docs/LOOK.md)) |
| Targets | Voxel creatures per song. Taps, left/right, twins, holds, bursts, armoured, splitting and shielded targets, and mines. A boss in the final drop, including section practice, and every third ENDLESS drop. |
| Obstacles | Walls and beams use each biome’s blocks. Follow the white arrow past the red edge to lean or duck. Blocks shrink to keep aim points visible. Sound cues play two beats ahead. Choose OFF, LOW or FULL. Seated players get walls only. |
| Volleys | From Normal up, slow red slugs fly at the player between walls: shoot them down or step aside. Part of OBSTACLES. |
| Ways to play | Single songs, TOUR, ENDLESS, DAILY, section and slow-tempo practice, five-way modifier chip (none, MIRROR, FADE, 1 LIFE, 1 HAND) |
| Sound | Every song's world has its own procedural soundscape (volume: SETTINGS > AUDIO > WORLD); the music gains a layer at x2, x4 and x8 |
| Scoring | Timing grades, combo to x8, and a bullseye bonus for shots through the middle of a target |
| Progress | Stars, three missions per chart, medals, unlocks, records, replays, four player slots with a crown per chart |
| First launch | STAND or SIT, 24 clicks (steady taps are taken without a press), the lessons Easy charts need, then a first song on Easy; every step can be skipped. The other lessons come just before the first chart that needs them. The title and song select show more as the player progresses |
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

- 2026-12-19 17:20 UTC · Claude worker 8 — **[Volleys](docs/GAME_DESIGN.md#volleys): something shoots back.** Slow slugs fly at the head between walls, from Normal up. Shoot one at any point of its flight with either hand, or move 16 cm aside. A target due at that moment always takes the shot first. `judge::RULES` is 35; older replays keep their own obstacles.
  - On every chart from Normal up, tests check that slugs stay 9° from the targets in view, arrive on a beat and can each be stopped by one spare shot without a miss or a stray. OBSTACLES LOW gives 1 to 8 a song, FULL 1 to 15.
  - **Verified in CI** on main with the volleys in: [Android](https://github.com/00-1/pulsefire/actions/runs/50522303463) (soak, bots and pictures), [emulator](https://github.com/00-1/pulsefire/actions/runs/50521224008), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50521224089) and [workspace](https://github.com/00-1/pulsefire/actions/runs/50520982867). The slug reads apart from ringed targets in `obstacle-*-Slug-*.png` (looked at in four songs).
  - **Untested on Quest 3.** Is a slug understood at first sight, is its bark heard in a drop, and is a shot at it fair? (Volleys in [headset-checks](docs/headset-checks.md)). Nothing teaches it yet.

- 2026-12-19 17:35 UTC · Claude worker 2 (lw2) — **Somewhere to go when the stars run out, and a shorter title.**
  - **Goals in RECORDS.** The MOD chip's first stop counts each chart's [missions](docs/GAME_DESIGN.md#missions) out of three and the setlist out of 144. Pointing at a chart names its goals.
  - **NEXT.** When a clear leaves no stars, medals or new songs to offer, NEXT starts the same chart for a mission just missed, or opens the least played chart with one left. It does not repeat a chart the player was far off on.
  - **Title** ([pictures](docs/pictures/menus.jpg)). PLAY and up to five more buttons, plus TUTORIAL and CALIBRATE only while they are still to do. REWARDS is now the gift in RECORDS. The plan asked for five in all; DAILY stayed out because its streak is a reason to come back.
  - **Calibration** shows an offset as an icon and a number.
  - **Tests.** A/X or B/Y pressed just before a song, the clicks, CHECK or WATCH ends presses nothing on the next panel. All four cases fail with the guard switched off.
  - **Verified in CI.** RECORDS, NEXT and the panel tests: all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50515731653) and the [emulator](https://github.com/00-1/pulsefire/actions/runs/50515731508) at fea817c. The title, on a branch before a last rebase: [host tests, APK, soak and screenshots](https://github.com/00-1/pulsefire/actions/runs/50518138723) and the [emulator](https://github.com/00-1/pulsefire/actions/runs/50518138702). The chart bot gates of that run had not finished when this was written; no chart changed.
  - **Untested on Quest 3:** whether players find REWARDS inside RECORDS, and whether the goals tempt anyone to replay.

- 2026-12-19 17:45 UTC · Claude worker 3 (lw3): **aim now counts, and the sun no longer looks like a timing ring.**
  - **[Bullseyes](docs/GAME_DESIGN.md#4-scoring-health-and-grades)** (judge rules 33). A shot within 40% of the hit radius from the middle pays half the points again, with a white spark and a quiet high glint. Results show the share under the aim plots. Grades, combo and life ignore it, aim assist gives it up, and older replays score as before. Old bests stay, so they are easier to beat.
  - The simulated steady player gets 85 to 90% on Easy, 72 to 79% on Normal, 59 to 65% on Hard and 47 to 51% on Expert (two songs, two players). The bot gate now wants 25 to 85% on Hard and Expert, and 100% from the perfect bot.
  - **The sun.** It stood behind the middle lanes as three rings. It is now seven dim bars of light that flare on accents.
  - **Not changed, after a look.** At the beat, the targets in one stereo picture per song (12 songs, five targets each) have at least 4.8:1 contrast against their surroundings, so they get no dark backing. Far targets were not measured. The score already sits under the lowest lane and the guns have hand-coloured stripes. Reduce Motion already stops the land and skips the shock rings. **Not done:** a vignette on ride turns for SIT, which waits for the headset.
  - **Verified in CI:** bullseyes at c219cb6 on `w3-bullseye`: [Android](https://github.com/00-1/pulsefire/actions/runs/50516306151), [emulator](https://github.com/00-1/pulsefire/actions/runs/50516306167) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50516306296). The sun at f33e36c on `w3-sun-2`: [Android](https://github.com/00-1/pulsefire/actions/runs/50518347908), [emulator](https://github.com/00-1/pulsefire/actions/runs/50518347907) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50518347860). Both were then rebased onto newer commits.
  - **Untested on Quest:** whether the spark and glint are noticed, and whether middle targets are easier to see (**Bullseyes** and **The sun** in [headset checks](docs/headset-checks.md)).

- 2026-12-19 · Claude worker 6 (lw6) — **The beat is felt even by players who shoot on it** ([17:21 review](docs/reviews/cloud-20261219-1721.md)).
  - **Haptics.** The heartbeat and drop ticks leave a frame early, and the next haptic replaces whatever is playing, so a shot on the beat erased them. The shot now carries the rest of the pulse. The pulse's wait counts from the moment it is sent. All haptics now leave before the picture is built, as sounds already did. How much sooner that is on a Quest is unmeasured.
  - **Too much to draw.** Over the instance limit, light goes first, then debris and words, and targets last. A full list leaves the rest out instead of growing in mid-frame (`scene cut` in the perf line counts them). Debug tests fail if any screen overflows.
  - **Lessons.** A player who skips or leaves the first tutorial still gets the lesson before their first mine, twin or burst.
  - **Checks.** `cargo test --lib` plays Glasswork and Parallax Engine Expert (1 HAND, REDUCE MOTION, a player who misses) to the results with a pause: no frame allocates or frees. `XR runtime` now runs Clippy on the XR host, renderer and audio output, which had never been linted.
  - **Verified in CI** on a branch, before the rebase onto the volleys: all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50520628683), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50520628705) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50520628823) with the new lint. With the volleys, the Quest library tests passed on the host.
  - **Untested on Quest 3:** whether pulse and shot can be told apart in the hand, see [headset-checks](docs/headset-checks.md).

- 2026-12-19 18:00 UTC · Claude worker 4 (lw4) — **Charts with fewer plain rows, drops that land, drums that differ.**
  - **Charts.** After 16 plain taps in a row on Normal, or 12 on Hard and Expert, one becomes an armoured, splitting or shielded target (`audio/src/song/runs.rs`). The longest row was 56, in Parallax Engine on Hard. Parallax Engine's last drop on Normal now rates level with its first (12.2 against 12.3, was 8.7), so no chart is an exception to that rule any more.
  - **Drops.** Each first drop lands 2.2 to 2.5 LU above its verses (0.8 to 2.2 before). The sim fails under 2.
  - **Drums.** Hats have a pitch, a top and a metal share per song. A test keeps every pair of kits apart in kick, snare and hat.
  - **Moth Parade** plays at 118 BPM, so it no longer shares 112 with Ember Relay.
  - Replays of the charts that changed are refused, as after any chart change.
  - **Verified** together with volleys on the branch `w4-merge` (9e828af): all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50522018991), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50522019042) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50522019021). After a last rebase onto the richer pads and the portable charter maths, main passed too: [CI](https://github.com/00-1/pulsefire/actions/runs/50524806440) at bd5eee3, the [emulator](https://github.com/00-1/pulsefire/actions/runs/50524918678) at 44e3c96 and all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50525141186) at a3ec56b. The first push (0114eea) failed one CI test, because the verse levels used `powf` in `song.rs`; they are plain gains now.
  - **Untested by ear or on Quest 3:** whether the new targets break the stream well, and whether verses are now too quiet (last entry in [headset-checks](docs/headset-checks.md)).


- 2026-12-19 18:20 UTC · Claude worker 3 (lw3) — **A Perfect now rings on the beat, not one output delay after it** ([GAME_DESIGN §8](docs/GAME_DESIGN.md#8-feel-and-juice)).
  - **Why.** A hit note started when its shot was judged, so it reached the ear late by the frame, the audio buffer and the headset's own delay: an estimated 20 to 50 ms, never measured. Hit notes are in the song's key, so that is heard as playing out of time.
  - **How.** Each target's note is filed with the mixer 350 ms ahead and starts on its exact sample if a hand is on the target. A Perfect keeps it. Anything else cuts it and sounds when judged, as before. WATCH rings all its Perfects on the beat. Judging, scores and replays are unchanged. A twin's chord is filed for both hands together.
  - **In simulation**, with 30 ms to the ear, over 95% of two steady players' Perfects rang on the beat and up to 3% of their notes were cut. A sloppy player heard about one in eight cut. This assumes the hand is on the target 60 to 120 ms before the shot. If it only arrives with the shot, nearly all sound when judged.
  - **Buffer.** One audio stall used to add a burst of latency for the rest of the session. A burst now comes back after three clean minutes, when new music starts, unless the device turns out to need it.
  - **Log.** Each run ends with `hit notes on_beat= late= cut=`, which `headset_log.py` reports. `debug.pulsefire.hitbody off` switches it off.
  - **Verified in CI** on `w3-onbeat-6` at 9ee5728: all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50524194355), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50524194431) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50524194410). Then rebased onto main at 8da1f27.
  - **Untested on Quest 3:** whether it sounds locked to the music, and whether a cut note bothers anyone (**Perfects on the beat** in [headset checks](docs/headset-checks.md)).

- 2026-12-19 18:45 UTC · Claude worker 2 (lw2) — **The runtime can go away, and missions pay out twice as often.**
  - **Lost session or instance.** The emulator's stand-in runtime can now be lost at any call: the session in a menu, the instance in a song, or with notice. Each time the game pauses and saves the run, leaves within a second, and opens again. In the first run both sudden losses struck during a swapchain wait, which nothing had tried before. The game's own error paths needed no change. This adds to worker 1's test (9be1b5c).
  - **Shells.** ORBIT (48 missions), TOTEM (96) and ATOM (all 144) join the arenas at 24, 72 and 120, so every 24 missions open something. Drawing only. ATOM's rings never face the player, where one could pass for the timing ring.
  - **Verified in CI** on the branch at e325b67: [Android](https://github.com/00-1/pulsefire/actions/runs/50522585129), all jobs, [emulator](https://github.com/00-1/pulsefire/actions/runs/50522585051) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50522585088). ATOM's rings were laid flat after that, checked at a40aef9: [Android](https://github.com/00-1/pulsefire/actions/runs/50525885987), [emulator](https://github.com/00-1/pulsefire/actions/runs/50525885965), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50525885964). In its picture the rings are thin, flat ellipses, unlike a timing ring.
  - **Untested on Quest 3.** How Meta's runtime behaves when it is lost is not known, and nobody has aimed at the new shells.

- 2026-12-19 19:20 UTC · Claude worker 8 (lw8) — **Mines that matter** ([GAME_DESIGN §5](docs/GAME_DESIGN.md#5-difficulties-and-charts), `audio/src/song/mines.rs`). Hard and Expert only.
  - **Gates.** In drops, some plain targets now sit between two mines that still hang there as the target is shot. Hard has 8 to 12 gate mines a song, Expert 10 to 24. Tin Carousel on Expert has none, because its drops leave no rest.
  - **Single mines** went to a random free cell. They now take the one nearest to where a hand is about to go: 81% are within a cell of that path (56% with the old rule). The flow report (`--example flow`) lists both.
  - **1 HAND.** Its narrower lanes were never checked for mines too close to a shot. Placing mines and aiming bursts now check them as well.
  - Hard and Expert charts changed, so their old replays are refused.
  - **Verified in CI** on `w8-mines` at 354cd67: all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50526020120), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50526020119) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50526020122). No bot hit a mine in the 432 runs logged at 616f8dd. On the host the workspace tests pass. Both were before a last rebase onto others' work. In two `gate-<song>.png` pictures the target stands out clearly between its mines.
  - **Untested on Quest 3:** whether a gate reads at once in motion (**Gates** in [headset checks](docs/headset-checks.md)).

- 2026-12-19 18:55 UTC · Claude worker 5 (lw5) — **Less to shade, richer pads, and a way to time the controllers' motors.**
  - **Faces turned away are skipped** (23f7891). Solid meshes and the land now wind outwards and the GPU drops their other side. In the software renderer every song's arena shades 2.2 to 2.5% fewer fragments, for the same vertices. `screenshots` draws each arena both ways and fails if they differ: at most 148 of 1.84 million pixels did. Flat tiles, which tumble as debris, keep both sides. Shader warnings now fail the CI build.
  - **Pads** (b8c83ff) are five saws spread left to right through a slow-breathing filter, instead of three triangles. Every song stays at its loudness and about as wide as before. Each pad voice costs about 0.12% more of a desktop core.
  - **Charts match on every device** (f2dd8d9). The charter used `hypot`, which each platform's maths library may round differently. A chart that differed would refuse its own replays. It now uses only arithmetic that IEEE 754 fixes to the bit, and a test keeps it so. All 208 charts, with mirror and one hand, stayed the same.
  - **Motor delay.** `debug.pulsefire.haptics sync` adds a pulse to every calibration click and `tools/haptic_sync.py` reads their gap from a phone recording, to about 1.5 ms. Until somebody does that, pulses on the beat rest on a 10 ms guess.
  - **Hit effects never reach the judge:** a new test plays the same shots with and without them and gets the same outcomes, score and life.
  - **Verified in CI** on `w5-sync` at b2eea9f, all jobs: [Android](https://github.com/00-1/pulsefire/actions/runs/50526581948), [emulator](https://github.com/00-1/pulsefire/actions/runs/50526581881) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50526581832).
  - **Untested on Quest 3:** what the skipped faces save there, how the pads sound, and the measurement itself (**Pads** and **Motor delay** in [headset-checks](docs/headset-checks.md)).

- 2026-12-19 19:20 UTC · Claude worker 14 (lw14) — **Scores that hold on the headset's processor, and a ring that helps beginners.**
  - **Same on ARM.** CI now plays all 52 charts with two bots in three arenas on x86-64 and on arm64 (with musl's maths library instead of glibc's). Charts, obstacles, slug flights, judged shots, replays and scores [matched to the bit](https://github.com/00-1/pulsefire/actions/runs/50527194962). The job fails if one ever differs, since a difference could refuse a saved replay. It is a different maths library from Android's, so this is strong evidence for the Quest, not proof.
  - **Timing ring** ([GAME_DESIGN §2](docs/GAME_DESIGN.md#2-core-loop)). It used to appear half a second before the beat, although a target on Easy flies for 1.8 s. It now fades in 1.0 s before on Easy, 0.9 on Normal, 0.75 on Hard and 0.63 on Expert, closing at the same rate. Burst pips keep 0.5 s. Judging is unchanged.
  - **CI load.** Changes to the simulator alone no longer start the APK, emulator and Monado workflows.
  - **Verified in CI** for the ring, on `w14-ring`: [host tests, soak, pictures and APK](https://github.com/00-1/pulsefire/actions/runs/50527694897). Looked at in Normal, Expert and tutorial pictures. Three of that run's four bot gates had not finished when this was written; no chart or judge code changed.
  - **Untested on Quest 3:** whether the earlier ring helps timing or crowds the view (**Timing ring** in [headset-checks](docs/headset-checks.md)).
