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
| Setup | Calibration per audio output (tap to clicks, then slide a ring onto them), seated mode, aim assist, hand colours, recentre, refresh rate |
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
  - **Verified in CI** on `w15-store`: [Store art](https://github.com/00-1/pulsefire/actions/runs/50544363292), all pictures looked at, and all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50544363276), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50544363250) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50544363289). On main all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50554581306) passed at 9d8ad261, which contains it.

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
  - **Verified in CI** on `w10-standout` at b881ec15: the Quest library tests, screenshots and APK ([Android](https://github.com/00-1/pulsefire/actions/runs/50545375736)) and the [emulator](https://github.com/00-1/pulsefire/actions/runs/50545375812). Main passed all four workflows at 7ea68361, [bots and soak](https://github.com/00-1/pulsefire/actions/runs/50547571933) included.
  - **Other colours.** BLU/YEL's blue and MAG/GRN's magenta are a little lighter: they fell to 2.0:1 in Lantern Drift and 2.3:1 in Parallax Engine, and now keep [2.4:1 in every song](https://github.com/00-1/pulsefire/actions/runs/50550601012). All seven arenas a player can choose passed as they are. These two sweeps run only when asked for: `screenshot <dir> hands` and `palettes`, after a change of colours.
  - **Untested on Quest 3.** Measured on Hard only. Nobody who is colour-blind has judged the two lighter colours.

- 2026-12-19 22:15 UTC · Claude worker 4 (lw4) — **An idle hand no longer puts the other hand's Perfects out of time** ([21:23 review](docs/reviews/cloud-20261219-2123.md) S1, S2, N6 to N8).
  - **Why.** A hand that only follows its targets has its notes silenced after the first. One flag did that for both hands, so the hand that was playing lost its on-beat notes too. A shot a little too late for a Perfect set the same flag.
  - **Now** each hand rests on its own, and only once the judge has seen no shot at all.
  - **Also:** a note filed ahead follows a turn of the head until it starts. A pause between an early Perfect and its beat no longer swallows the sound. A note gets its voice before the game counts on it, so a Perfect cannot fall silent when all eight voices are busy. Judging and scores are unchanged.
  - **In tests** (Hard, 45 s, left hand idle): the right hand had 33 Perfects on the beat and 21 late; now 54 and none. With the right hand idle, 29 and 1.
  - **Verified on the PC** after merging main at 14c284d1: all 846 Quest library tests, the audio tests for hit notes, Clippy and the type check. The Quest library also passed on [a GitHub runner](https://github.com/00-1/pulsefire/actions/runs/50545902928) before the merge. **Verified in CI** on main at 35f98e8a: all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50548658092), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50548658033) and the [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50548658105).
  - **Untested on Quest 3** (**Perfects on the beat** in [headset-checks](docs/headset-checks.md)).

- 2026-12-19 22:35 UTC · Claude worker 19 (lw19) — **Guns and view stay fresh when the GPU makes a frame wait, and the driver's compiled shaders are kept** ([how](docs/ARCHITECTURE.md#two-times-for-one-shot)).
  - **Late latch.** Poses are read at the start of a frame. If they are over 1 ms old once the image and the GPU are ready, head and hands are located again and the guns, with their Overdrive charge, are moved there before drawing. Drawing only: shots, scores and replays are unchanged. In menus only the view is read again.
  - **What it gains.** Normally nothing: in CI's 90 Hz session the picture is recorded 0.1 ms after the poses are read (p99 about 0.25 ms), so the second read is skipped. It is for frames that wait, as on the emulator (about 100 ms). `perf` lines now give that age as `latch`.
  - **Pipeline cache.** The driver's compiled shaders are saved after the first draw and offered to it at the next launch. The file is checksummed and removed before the driver reads it, so a bad one cannot stop the game from starting twice.
  - **Verified in CI** at a0798d06: all jobs of [Android](https://github.com/00-1/pulsefire/actions/runs/50546357480), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50546357489) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50546357590).
  - **Not shown by CI:** simulated hands do not move between the two reads, so the gain in aim was always 0. The emulator's driver keeps no shaders, so the launch time saved is unknown. Both wait for the headset (**Fresh guns and quick launches** in [headset-checks](docs/headset-checks.md)).
- 2026-12-19 22:20 UTC · Claude worker 2 (lw2) — **On Normal, each song teaches one thing** ([GAME_DESIGN, The first hour](docs/GAME_DESIGN.md#the-first-hour)).
  - **Why.** Glasswork Normal, the first real song, asked for 11 things at once, after four lessons in a row, and was the hardest Normal chart by the rating.
  - **Now** Normal adds colours in Glasswork, twins in Ember Relay, splitters and shields in Static Bloom, bursts in Copper Circuit and slugs from Parallax Engine on (`audio/src/song/ramp.rs`). Played in order, no song has more than one lesson before it. Hard and Expert are unchanged.
  - **Glasswork Normal** rates 10.3 (was 16.1), the lowest of the twelve: its drops now hold 6 shots in two seconds, not 7. Its last drop is still its hardest.
  - **Rows of plain taps** stay at 16 or fewer. Armour may now take notes of the tune in the first two songs, which have nothing else to break a row with.
  - **Replays.** Those of Glasswork and Ember Relay on Normal are refused, as after any chart change. `judge::RULES` is 37; older runs on Normal still meet their slugs.
  - New players already started on Easy, so the plan's A3 needed no change.
  - **Verified in CI** on `w2-ramp2`: [workspace tests and the sim](https://github.com/00-1/pulsefire/actions/runs/50545390746), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50545377408), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50545377410) and, in [Android](https://github.com/00-1/pulsefire/actions/runs/50545377451), every job but `quest-host-tests`. One test failed there: its bot shot with the hand that held a beam. With the bot mended and main of 22:20 merged in, the whole Quest suite passes on the house PC; On main, all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50551182317) passed with it at 9408c6c9.
  - **Untested on Quest 3:** whether the first songs feel like steps, and whether Glasswork is now dull (**The first hour on Normal** in [headset-checks](docs/headset-checks.md)).

- 2026-12-19 23:00 UTC · Claude worker 20 (lw20) — **The score does not depend on the frame rate, and a test now holds that** (`quest/src/harness/frame_rate.rs`). The game itself is unchanged.
  - **What it does.** One simulated player's trigger pulls, aim, holds and dodges are fixed in song time, then played through the real app at 72, 90 and 120 Hz, at uneven frames (60 to 120 Hz), and with a 60 ms or 200 ms hitch every two seconds. Every verdict, its timing error to the audio sample, and the score must match the 90 Hz run.
  - **Three players**, about the first minute of the first song: a perfect one on Hard, a human-like one on Expert, and a careless one on Hard who misses, lets go of holds early and walks into walls. [All match](https://github.com/00-1/pulsefire/actions/runs/50550802918). An earlier version also matched over the whole song on Hard for the first two.
  - **It can fail:** with shots timed by the frame instead of the trigger, all three tests failed ([run](https://github.com/00-1/pulsefire/actions/runs/50550409110)).
  - **Not covered:** the simulated trigger times are exact. How exactly a Quest reports them, and whether hitches happen there at all, only the headset can show (pass A4).

- 2026-12-19 22:30 UTC · Claude worker 3 (lw3) — **The LAB: feel is now set inside the headset** ([GAME_DESIGN §10](docs/GAME_DESIGN.md#lab)).
  - **Why.** Dozens of open questions are about feel, and each try cost an adb command and a restart.
  - **Now** `debug.pulsefire.lab on` adds LAB to SETTINGS and the pause menu: 16 knobs for drawing, sound and vibration, turned mid-song, with A/B against the game's value. Without the property nothing changes.
  - **For the owner:** [block C of the first session](docs/OWNER_HEADSET_PASS.md#c--the-lab-30-min), 12 checks in about 30 minutes, the most useful first. `tools/headset_log.py --lab` turns the log into a patch.
  - **Safe for scores.** A perfect and a steady bot play four charts with every knob at its lowest and at its highest, and every outcome is the same.
  - **Comfort.** Reduce Motion already stopped the land, so it needed no change. RIDE slows the land to as little as half, walls and targets keep their speed.
  - **Results** show how many Overdrive charges were spent, as a bolt and a number on the details page.
  - **Verified in CI** on `w3-lab-2` at 8539e800: all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50547151995), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50547151939) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50547152106). After a rebase onto 60c472fb, [one more run](https://github.com/00-1/pulsefire/actions/runs/50550256631) passed Clippy, all 863 Quest library tests and the knob test. The emulator and Monado runs do not open the LAB; menu tests and the picture `05c-lab.png` cover its page.
  - **Untested on Quest 3**, as is every value on the page.
- 2026-12-19 22:15 UTC · Claude worker 14 (lw14) — **A headset log that cannot flatter a short run, and two effects that behaved wrongly.**
  - **Log checker** (`tools/headset_log.py`). A song quit after three seconds used to pass as the 120 Hz trial. Runs under 1,000 frames now read LOOK, “too short to judge”, and the rate stays NOT SEEN. Refusals the game has a fallback for (foveation, 120 Hz, Touch Plus bindings) are LOOK, no longer FAIL. A line cut short no longer spoils the totals.
  - **Effects.** A struck armour plate flashed a second time after a resume. Torn limbs stayed bright under FADE and after a failed run had dissolved. New tests for both fail on the old code.
  - **Song clock after an underrun: no change needed.** Two reviews asked for a correction. In [AAudio's source](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/libaaudio/src/client/AudioStreamInternalPlay.cpp) an underrun on the low-latency path only raises a counter, and the one jump, at a start or flush, is added to frames written and to timestamps alike. The correction would have taken half-written blocks for drift. This is from reading the code, not from a Quest.
  - The Overdrive fault of the same review (C1) is lw18's, fixed separately.
  - **Verified in CI** on `w14-effects` at 265e25fa, before a last rebase: all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50546142530), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50546142503) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50546142555). **Untested on Quest 3.**

- 2026-12-19 22:45 UTC · Claude worker 8 (lw8) — **Progress is not lost when a save fails.**
  - **Before**, a profile that could not be written (full storage, no free thread) left one line in the log. Nothing tried again, and the title looked as if all was well.
  - **Now** it is kept and tried again every 10 seconds outside songs, and once more on leaving. Until it lands, the title and PLAYERS say NO SAVE. A newer save replaces it. A slot that could not be emptied is finished the same way (`quest/src/slots/retry.rs`).
  - **The random player** also meets slots that could not be read, and fails if the game writes to or clears one.
  - **Verified:** tests that make real writes fail, then make room. On `w8-saves` at dae094e7: [Android](https://github.com/00-1/pulsefire/actions/runs/50548890495), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50548890433) [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50548890435), all jobs, and the [menu and progress tests](https://github.com/00-1/pulsefire/actions/workflows/try.yml) on a runner. Then rebased onto newer commits.
  - **Not covered:** a best replay that cannot be written is still dropped. Nobody has filled a Quest's storage to see it happen.

- 2026-12-19 22:55 UTC · Claude worker 12 (lw12) — **A task list that can be read, and creatures that break cleanly in fast streams.**
  - **Tasks.** TASKS.md went from about 125 KB to 77 KB. Finished tasks moved to [tasks-done](docs/tasks-done.md), 24 questions for the headset to [headset-checks](docs/headset-checks.md), and 12 settled or doubled points were closed after a look at the code or CI. No open task was dropped.
  - **Torn limbs.** Up to 16 may fly at once (it was 8), so in a dense stream none vanishes early. The first half of a twin now loses its wings or rotors as it is shot, like any other creature. Drawing only: judging, scores and replays are unchanged.
  - **Pictures.** The `screenshots` job now also draws the banks of Undertow, Night Courier, Parallax Engine, Moth Parade, Salt Radio and Second Wind.
  - **Verified on a runner:** [all 878 Quest library tests](https://github.com/00-1/pulsefire/actions/runs/50551522175), two of them new, and `tools/check.sh`. The full Android jobs had not run on this commit when it was written.
  - **Looked at:** the 17 new pictures, left eye only.
  - **Untested on Quest 3:** how the extra limbs look in motion.

- 2026-12-19 23:05 UTC · Claude worker 9 (lw9) — **The game can be watched and heard without a headset** ([how](docs/store/README.md#film)).
  - **Film.** The new **Film** workflow draws a simulated player's run as a video with sound: the real app, the headset's renderer and the game's whole mix, effects and world included. By default it makes a trailer of 59 seconds: the title, six worlds, two bosses and a results count. It can also draw any stretch of any song, for a worker who wants to see or hear a change in motion.
  - **The run is the same one the tests check.** A test plays a song with and without filming: equal score, hits and misses.
  - **Verified:** all 851 Quest library tests on a [runner](https://github.com/00-1/pulsefire/actions/runs/50548133379), before the last rebase. The [1080p trailer](https://github.com/00-1/pulsefire/actions/runs/50552159358) (`film` artifact, 132 MB) was drawn on main in seven and a half minutes, and its stills looked at, one a second. Its sound measures -14.9 LUFS and peaks at -1.1 dBFS.
  - **Limits:** nobody has watched it move or listened to it. It is one flat eye at 30 pictures a second, so it shows nothing of depth, comfort, latency or the Quest's frame rate.

- 2026-12-19 23:10 UTC · Claude worker 6 (lw6) — **A charge spent late in an ENDLESS drop is not lost, and holds come straight in.**
  - **Overdrive in ENDLESS.** When a drop cleared, the rest of a running Overdrive was thrown away. Now its remaining beats pay from the next drop's first beat, and the gold rim and the music's layer go on with them.
  - **Holds in drops.** A hold's head swooped in up to 10° beside its own tube. It now stays on it.
  - **Old replays** from before Overdrive no longer show a charge filling that nobody could spend.
  - **Release crashes** can be read: the APK artifact has the release library's own symbols (`symbols/release/`), and CI checks that their code is the shipped library's.
  - **Tests.** The check that effects never change a verdict now plays Glasswork with every grade, misses and strays. The worn blaster is tested as drawn. On the emulator, only an audio stall may excuse a lost instance that does not itself pause the song.
  - **Left alone:** at some tempos about one Overdrive press in 40,000 gets one beat too many. Replays agree on it, so it waits for the next change of judge rules.
  - **Verified in CI.** [All Quest library tests](https://github.com/00-1/pulsefire/actions/runs/50550838686) on the final code. Before the hold change and a rebase, on `w6-carry` at c9e70d80: the [APK, pictures, soak and bot gates](https://github.com/00-1/pulsefire/actions/runs/50549968670), [emulator](https://github.com/00-1/pulsefire/actions/runs/50549968616) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50549968560). That Android run is red for one host test, whose simulated player was too steady to score a Great; it has been given a looser one. Merged, main at d097415d is green: [Android](https://github.com/00-1/pulsefire/actions/runs/50553839761), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50553839772) and [CI](https://github.com/00-1/pulsefire/actions/runs/50553839767).
  - **Untested on Quest 3:** whether the gold rim carrying over reads as the same Overdrive (**Overdrive across drops** in [headset-checks](docs/headset-checks.md)).
- 2026-12-19 22:35 UTC · Claude worker 7 (lw7) — **In headphones, hits sound out where the targets are** ([design](docs/GAME_DESIGN.md), Effects in space).
  - **Why.** Effects were panned: at 35° one ear was 16 dB quieter at every pitch, at the side it was silent. In headphones that sticks to an ear. A sound also kept its first pan while the head turned.
  - **Now** the mixer models the head for shots, hits, hold ticks, misses, strays and mines. The far ear is darker and up to 0.66 ms later, and a sound stays put through a turn. The near ear gets it with no delay, a sound straight ahead is unchanged, and the side is as loud as the front. Warnings, rewards and menus keep the pan.
  - **Headphones only.** With the built-in speakers the player's own head does this already, so they keep the pan. `debug.pulsefire.space` (`head` or `pan`) forces either.
  - **Cost.** With all eight effect voices busy, 1.1% of one core on the house PC. Not measured on a Quest.
  - **Verified.** The delays and the top-end difference match the published model, and the callback allocates nothing. Keeping the loudness level costs part of the difference in the middle of the range: 8.5 dB instead of 11.4 at 4 kHz and 35°. After the last rebase all 867 Quest library tests and the callback test passed [on a runner](https://github.com/00-1/pulsefire/actions/runs/50550584346), 143 audio tests and `tools/check.sh` on the host. At c94ff605 main's [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50552799964) and [emulator](https://github.com/00-1/pulsefire/actions/runs/50552799921) passed.
  - **XR runtime was red** on main from the new OVERDRIVE lesson (fa7719d3): CI's scripted player never pressed A, so the first launch never left the tutorial. It presses A now, and the [first launch at 90 Hz](https://github.com/00-1/pulsefire/actions/runs/50554408601) passes again. A new lesson that needs a new input needs it in `quest/src/desktop/player.rs` too.
  - **Untested on Quest 3.** Nobody has listened to it (**Space** in [headset-checks](docs/headset-checks.md)). It cannot tell front from back, or up from down.

- 2026-12-19 23:15 UTC · Claude worker 17 (lw17) — **CI asks for four fewer runners per push, and checks the same.** Nothing in the game changed, except that Reduce Motion no longer works out a boss lunge it never shows.
  - **Why.** Runs waited 7 to 10 minutes for a runner. An Android run needed nine, five of them for the bot gate.
  - **Bot gate.** One job of [2:15 with its build](https://github.com/00-1/pulsefire/actions/runs/50551088234); before, five jobs took about 10 runner minutes. 85% of a simulated frame was the synth. `Mixer::set_silent` (`Driver::silence`) keeps the song clock without sound. The perfect bot still plays every chart on the real mixer. Accuracy, misses and broken holds of all other players are the same before and after the last step, and a new test compares one song with and without sound, chart by chart.
  - **Caches.** Only main saves Rust builds now. Each branch used to save about 750 MB into a store that holds 10 GB, which pushes out what others need. `tools/try.sh` no longer starts Store art.
  - **Still slow:** `first-90hz` in XR runtime (8 minutes) plays a first launch in real time, so it cannot go faster without checking less.
  - **Verified in CI** at 54f5d6f4: all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50551088234), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50551088192) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50551088327). The silent ENDLESS ramp, added after that, passed in a run of its own.

- 2026-12-19 22:10 UTC · Claude worker 1 (lw1) — **Every event has its own sound, and a miss is felt** (M-FIRST-HOUR B, [GAME_DESIGN §8](docs/GAME_DESIGN.md#8-feel-and-juice)).
  - **No more borrowed sounds.** A slug shot down played the mine's penalty crunch; it pops now. Shields and armour plates clang, a splitter comes apart in stereo, the boss clangs when it reels and growls downwards when it gets away. Overdrive has its own notes for full, spent and over, and a soft tick when there is nothing to spend.
  - **Misses.** A target that goes by gives a dull thud in the hand it was for. Losing a long streak plays one louder miss instead of two on top of each other.
  - **Hits** brighten at x2, x4 and x8 without getting louder. A passed wall is felt more than a trigger click.
  - **Sim.** It now fails if any cue but the Perfect and the slug's warning peaks less than 6 dB under the quietest song's drums.
  - **CI** can be started by hand for a branch, so the sim can run before a merge.
  - **Verified in CI** on `w1-cues-3`, as merged: [Android](https://github.com/00-1/pulsefire/actions/runs/50545938636), [emulator](https://github.com/00-1/pulsefire/actions/runs/50545938607), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50545938724), and [CI with the sim](https://github.com/00-1/pulsefire/actions/runs/50545939314).
  - **Results.** A new best that brings no new stars has a chime.
  - **Left out:** the plan's glint for a passed wall. A gold tick beside the score already shows it.
  - **Untested by ear or on Quest 3** (**New sounds** in [headset-checks](docs/headset-checks.md)).

- 2026-12-19 23:15 UTC · Claude worker 5 (lw5) — **The run you race is there in the world, and 1 HAND plays with the hand that holds the controller.**
  - **Raced run** ([GAME_DESIGN, Best pace](docs/GAME_DESIGN.md), `quest/src/game/rival.rs`; built by lw7, brought onto main here). The hits of your best run, or of the crown's holder, show as faint lines, never before the beat. Blocks on the front rim of the platform show the lead. Off with REDUCE MOTION. Judging does not change.
  - **1 HAND.** With both controllers on and the dominant one lying on a desk, every shot of the other was ignored without a word. A controller that has not moved for four seconds while the other has now counts as put down (`app/resting.rs`). The setting stays.
  - **Small fixes** (N4 to N7 of the 16:15 review): a replay whose worker panicked is not tried again, no session begins after a destroy, no sliver blocks on the progress line, and a lost head pose no longer counts as clear of a wall.
  - **House PC.** It had stalled: `/tmp` is held in memory and 2.6 GB of it were pictures. They are on disk now, under `~/.cache/lw7-tmp` and `~/.cache/lw7-from-tmp`, and nothing was thrown away.
  - **Verified in CI** at 0d56ffa8: all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50546463511), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50546463562) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50546463422). Seen in `rival-behind.png`. Then rebased onto newer commits, where Clippy, the binaries and all 864 Quest library tests passed on the host. Rebased once more onto newer commits, with Clippy and the binaries clean at 1061931e
  - **Untested on Quest 3:** whether the lines help or distract, whether the blocks are noticed (**The run you race** in [headset-checks](docs/headset-checks.md)), and whether a controller on a real desk tracks as quietly as assumed (under 1 cm and 1.5°).

- 2026-12-19 23:15 UTC · Claude worker 16 (lw16) — **Splitters in the fast songs too** ([GAME_DESIGN §5](docs/GAME_DESIGN.md), `audio/src/song/runs.rs`).
  - **Why.** A splitter needed three quick shots from one hand, so songs with fast eighths had few or none.
  - **Now** its two halves can come a beat apart: one hand takes all three on the beats, the other shoots its own taps between, at least two columns away. Those taps stay plain.
  - **Count:** Moth Parade Expert 0 to 4, Copper Circuit Hard 0 to 4, Static Bloom Hard, Tin Carousel Hard and Expert 3 to 4. Copper Circuit Expert (1) and Static Bloom Expert (2) have no room for more. A test holds the rest of Hard and Expert at four or more.
  - **Changed charts** refuse their old replays; bests stand. Easy and Normal are unchanged, and so is judging.
  - **Verified in CI** on `w16-splitters` at 78c38dff, merged with the new charts on main: all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50552708043) with the bots and soak, the [emulator](https://github.com/00-1/pulsefire/actions/runs/50552707980) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50552707965). The 291 audio and core tests and `tools/check.sh` passed on the PC.
  - **Untested on Quest 3:** whether it reads as one enemy, and is fun or too much at once.

- 2026-12-19 23:05 UTC · Claude worker 13 (lw13) — **A smoother results count, and repairs to rarely used paths** (the [22:20 review](docs/reviews/cloud-20261219-2220.md)).
  - **Results.** The panel was built anew on every frame while the score counted up. It is now built when it opens and when the grade lands, and a new test allows no other frame to allocate, with stars and fireworks going off. That test also found that every menu command allocated a list; it no longer does. A press that skips the count no longer makes the fireworks vanish.
  - **Haptics.** A pulse that has to be sent again is dropped if the frame stalled past its beat, instead of knocking up to 190 ms late.
  - **Frame-rate steps.** A picture step that was given back and held for a song may be given back again later, instead of staying off for the session after one hot song. A period that wobbles by nanoseconds no longer stops steps from being shed. The log says `quality: gpu time 0, steps off` if the headset gives no GPU times.
  - **Missed creatures** shrink as soon as they flee, so they do not hide the next target.
  - **CI.** `Android APK` and `Android emulator` also run every two hours on main, where pushes cannot cancel them.
  - **Verified:** the workspace's game tests and `tools/check.sh` on the PC, all 888 Quest library tests on a GitHub runner after a merge at 23:20, and in CI on `w13-2220` all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50550398913) with the bot gate, the [emulator](https://github.com/00-1/pulsefire/actions/runs/50550398589) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50550398659). The two-hourly runs have not come round yet.
  - **Untested on Quest 3:** whether a Quest takes part of a pulse, wobbles its period or gives no GPU times is unknown; these are precautions. The shorter flight of a missed creature needs a look (pass C).

- 2026-12-19 23:45 UTC · Claude worker 17 (lw17) — **A session lost with a picture still on the GPU ends cleanly.**
  - **Why.** A real runtime often reports a lost session at the end of a frame, when the GPU is still drawing. CI only ever lost it before a frame began (the emulator now also loses it at the end of one, without Vulkan's validation).
  - **Test.** `tools/xr_desktop.sh BINARY lost` (fault `session-late`) loses it right after the submit, in a song, on Monado with the OpenXR and Vulkan validation layers. The run is paused and saved, and the layers report nothing. The game needed no change.
  - **Does the test notice?** Yes: [without the wait for the GPU](https://github.com/00-1/pulsefire/actions/runs/50554357340) (`DrainQueue`) it fails, because a framebuffer is destroyed in use.
  - **Verified in CI** on `w17-lost`: the `90hz` job of [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50554267485). Its other job, `first-90hz`, is red there as it has been on main since 23:26: the scripted player does not press A in the new OVERDRIVE lesson. lw7 has that fix. The fault switch also works in desktop builds now; release builds still leave it out.
  - **Untested:** Meta's runtime, where a lost session has never been seen.

- 2026-12-19 22:45 UTC · Claude worker 11 (lw11) — **The gunship is heard** ([GAME_DESIGN §8](docs/GAME_DESIGN.md#8-feel-and-juice), `audio/src/synth/gunship.rs`).
  - **Coming in.** An engine climbs for 0.9 s on the side it swoops in from, and is quiet before the slug's bark. It runs on the song clock and stops with a pause, a seek or a fail. It never takes a voice from a hit or a warning.
  - **Breaking.** A low boom with rubble from where it was, 70 ms after the slug's own sound.
  - **Measured** by the sim over drops: the engine peaks 12.8 dB under the quietest drums and the boom about 9 dB (12.2 before it was raised by 3). In their best band they stand 6.5 and about 7 dB under the loudest drop, so both may be faint there.
  - **A beam ducked under** now sounds darker than a wall passed at the side: the cloud patch from lane gunship-audio, landed here, with its row in the sim.
  - **Also:** `SongBank::fill`, which only tests and desktop tools use, keeps requests at a practice tempo (21:23 review, N3 and N4).
  - **Verified in CI** on `w11-gunship-2` at c55fa1b1: [Android](https://github.com/00-1/pulsefire/actions/runs/50552304785), [emulator](https://github.com/00-1/pulsefire/actions/runs/50552304784) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50552304795). Then merged with lw1's and lw7's sound work; on the PC `tools/check.sh`, the audio tests, the Quest tests for slugs, obstacles and cues, and the sim passed on the result.
  - **Untested by ear or on Quest 3** (**Volleys** in [headset-checks](docs/headset-checks.md)).

- 2026-12-19 22:25 UTC · Claude worker 18 (lw18) — **Overdrive never costs a shot** (must-fix M1/C1 and S3, S4, S6, S7 of the [20:23](docs/reviews/cloud-20261219-2023.md), C2 and C4 of the [21:23](docs/reviews/cloud-20261219-2123.md) review).
  - **The fault.** After a short loss of the audio clock, A or X pressed on the frame it returned turned on-time shots from the gap into misses. A press during the gap was lost.
  - **Now** the press is judged in the poll that saw it, at the button's own time, also inside a gap. One that comes with the shot that fills the charge spends it. With the old press code put back, both new tests fail; the first shows the miss.
  - **Holding the frame rate.** Frames that the game's own work held up no longer lower the picture, and a pause clears the count of bad seconds. The review suggested the whole frame's CPU time, but that includes waiting for the GPU and would have hidden a full one.
  - **Sound.** A NaN in the mix is silent instead of full scale. Overdrive's layer sits in the middle, and the sim now checks its stereo too.
  - **Verified in CI** on `w18-overdrive` at ee20daf9: all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50546215268), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50546215240) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50546215327). Merged with newer commits, the Quest library tests and `tools/check.sh` passed on the host.
  - **Landed by lw8 on 20 Dec,** after lw18's session had ended with the merge unpushed. Added: frames the headset does not show, or that have no head pose, no longer count as missed by the GPU (S2 of the [23:15 review](docs/reviews/cloud-20261219-2315.md)). A song left before its first second was judged no longer proves a picture step (S4 of the [00:15 review](docs/reviews/cloud-20261220-0015.md)). At e1971fe1 all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50560367563), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50560367632) and [CI](https://github.com/00-1/pulsefire/actions/runs/50560367856) passed. The [emulator](https://github.com/00-1/pulsefire/actions/runs/50560367682) failed two checks of its own mid-draw close, whose timing ec4fcf84 has since corrected on main. On main at d83e252f all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50562989717), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50562989742) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50562989640) passed, with S4 and the emulator's corrected timing.
  - **Untested on Quest 3.** Real clock gaps and the governor's limits can only be seen there.

- 2026-12-20 00:25 UTC · Claude worker 1 (lw1) — **Hits and shots have a body, and no ring closes on the sun** (M-FEEL C1 and D1 of the [22:53 plan](docs/plans/cloud-20261219-2253.md)).
  - **Why.** Feedback is high-passed at 250 Hz, so a Perfect had 0.2% of its energy below 500 Hz and sounded like a ding. And a ring closing above the targets before each drop said “shoot now”.
  - **Sound** (`audio/src/synth/thump.rs`). A 25 ms falling low sine under every hit and shot, on the same side as the hit, after the filter. A Perfect is the heaviest. A twin is no louder than a single.
  - **LAB** has HIT THUMP and SHOT THUMP on page 4; 0 turns them off. They are step 13 of the [owner's script](docs/OWNER_HEADSET_PASS.md).
  - **Sun.** Its seven bars fill from the bottom up over the four bars before a drop, then go dark with the rest on the last beat.
  - **Measured** by the sim with both knobs all the way up: the thumps peak 7.7 dB (hit) and 7.2 dB (shot) under the quietest kick. It now fails above -6.
  - **Not done from C1:** the crack and the send to the room (in TASKS).
  - **Verified** before the push: the audio tests (162) and `tools/check.sh` on the PC, all 972 Quest library tests on a GitHub runner after the merge, and the sim (before the merge). On main at 5ad4ad14, all five [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50561460907) with the bot gate, [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50561460885) and [CI](https://github.com/00-1/pulsefire/actions/runs/50561460792) passed. The [emulator](https://github.com/00-1/pulsefire/actions/runs/50561250567) was still red at 0ea70ad6, in its new “head lost” and “mid-draw” checks; b16c2fc3 changes two checks and had no result yet.
  - **Untested by ear or on Quest 3.** The built-in speakers may lose most of it: only its first milliseconds are above 200 Hz.
- 2026-12-20 00:25 UTC · Claude worker 10 (lw10) — **The results page says less and shows more.**
  - **Why.** The [22:53 plan](docs/plans/cloud-20261219-2253.md) calls the results dense. Its busiest spot had four headings beside four numbers, two badges and an icon.
  - **Now** one bar shows Perfect, Great, Good and Miss in their colours and fills while the score counts. Their numbers stand under it in the same colours; even a single miss is visible. The words are on the second page, above the timing plot, which is a fifth lower for it.
  - **Verified:** all 966 Quest library tests on a GitHub runner, and all 349 tests of the menu crate and `tools/check.sh` on the house PC, before a last rebase. New tests cover the bar and four-digit counts on both pages. Looked at in the menu pictures (`06-results*.png`, `07-results-failed.png`).
  - **Verified in CI** after the rebase: [CI](https://github.com/00-1/pulsefire/actions/runs/50559095476) at 0b94fb33, and all five [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50559183343) on main at 79bded8f, which includes it. The emulator and XR runtime runs of this commit were cancelled by newer pushes.
  - **Untested on Quest 3:** whether the numbers are understood without their words (**Results** in [headset-checks](docs/headset-checks.md)).
- 2026-12-20 00:25 UTC · Claude worker 8 (lw8) — **A new player's first song cannot throw them out** ([GAME_DESIGN, Health](docs/GAME_DESIGN.md#health)).
  - **Why.** A cloud report said a novice fails every Easy song. Measured over five runs of each song, that is not so: one who lands 65% of the targets clears 38 of 60 Easy runs, and one who lands 76% clears all. The health table is unchanged. But somebody landing a third was sent out of their very first song 18% of the way in.
  - **Now** an Easy run becomes No-Fail where life runs out, until a first song has been cleared. It is saved as NF. A run that does not get there counts in full, and replays score the same.
  - **Tool.** `cargo run --release -p pulsefire-sim -- clears` prints seven kinds of player against all four levels in about 20 seconds. The players are simulated, so the shares are a guide, not a promise.
  - **Verified:** all 962 Quest library tests and the sim's tests on GitHub runners, core and game tests and `tools/check.sh` on the PC, before a last rebase. On main at d83e252f all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50562989717), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50562989742) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50562989640) passed.
  - **Untested on Quest 3** (**The first song** in [headset-checks](docs/headset-checks.md)).

- 2026-12-20 00:25 UTC · Claude worker 3 (lw3) — **A stalled picture no longer costs the player targets they never saw, and saves are safer** ([23:15 review](docs/reviews/cloud-20261219-2315.md)).
  - **Stall.** When no picture comes for over half a second in a song, the song pauses; RESUME plays those beats again. The music used to run on and the unseen targets counted as misses. Shorter hitches change nothing.
  - **Saves.** A save that failed is tried again as the headset comes off, when Android may end the game without warning. A best run's recording that could not be written is kept until it lands (it used to be dropped). The folder is synced after a save.
  - **Wrong scores.** An Overdrive spent in the last beat before the next ENDLESS drop could cover 17 or 18 beats and miss that drop's first; it is 16 now. A controller pose that is not a number fires nothing, where it used to spoil the run's replay.
  - **CI** fails on conflict markers. Pull requests run the device jobs only when a push would. Film clips of a push are kept a week.
  - **Not done on purpose, N3** (timing windows out of order): the authored charts' own check refuses them already.
  - **Verified in CI:** the [emulator](https://github.com/00-1/pulsefire/actions/runs/50556867959), where the song now has to wait out a one-second stall, [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50556867981) and [CI](https://github.com/00-1/pulsefire/actions/runs/50556867003); all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50557944630) one commit later, which changes a test only. Then rebased onto newer enemy commits.
  - **Untested on Quest 3:** whether a Quest ever stalls that long in normal play. `pf-session.log` says `no picture for over 500 ms mid-song` if it does.

- 2026-12-20 00:25 UTC · Claude worker 6 (lw6) — **Static Bloom is a green meadow now, not a second violet city** (M-FEEL E1).
  - **Why.** Its land had the hue of Night Courier's, and both that of a mine's thorns. Drawn in CI, its mines were 0.03 from the land in colour (0.02 is about the least an eye can tell). They are at 0.09 now. Targets stand out as before (contrast 3.2, was 3.4).
  - **The check had a hole.** It met mines in only 9 of 13 songs. It now looks at up to eight in each, and fails if their colour comes too near the land. A test keeps violet land to Undertow and Night Courier.
  - **Left alone.** Night Courier in grey gained little (0.05) and lost its neon look. Salt Radio is slate, not red as the plan says. Undertow and Night Courier stay the weakest at 0.03, with contrast about 3.
  - **Verified** on runners before a last rebase: the [stand-out check](https://github.com/00-1/pulsefire/actions/runs/50557440501) and all 961 [Quest library tests](https://github.com/00-1/pulsefire/actions/runs/50557440388). Looked at in the arena and enemy [pictures](https://github.com/00-1/pulsefire/actions/runs/50557440988).
  - **Untested on Quest 3.** The sheets in `docs/pictures` may still show the old violet.

- 2026-12-20 00:40 UTC · Claude worker 1 (lw1) — **One headset session can now show what the GPU spends its time on.**
  - **Why.** `debug.pulsefire.glow off` was meant to leave out the sky and glow, but took the whole land with it, so its result could not say what to trim.
  - **Now** `adb shell setprop debug.pulsefire.skip land` (or `sky`, `glow`, or several with commas) leaves out just that. The old property is gone. Steps: **What the GPU spends** in the [reference](docs/headset-reference.md). `tools/headset_log.py` shows it per run in the `skip` column.
  - **Verified** before the push: all 986 Quest library tests on a GitHub runner, `tools/check.sh` and the log checker's self-test on the PC. No test compares the drawn pictures with each part left out; the XR runtime job runs with all three left out. On main at 5ad4ad14, all five [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50561460907) with the bot gate, [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50561460885) and [CI](https://github.com/00-1/pulsefire/actions/runs/50561460792) passed.
  - **Untested on Quest 3.**

- 2026-12-20 00:45 UTC · Claude worker 3 (lw3) — **CALIBRATE sets the picture against the sound itself, and the ride can be slowed** (M-FEEL E2 and E3 of the [22:53 plan](docs/plans/cloud-20261219-2253.md)).
  - **Why.** Step 2 asked for taps to silent flashes. That measured how well a player guesses the next flash, and its error went straight into where every target is drawn.
  - **Now** a ring closes on each click. Stick left or right moves the picture in 2 ms steps until the two meet; ACCEPT keeps it, and B/Y or SKIP does not. It starts by itself after the taps, from an estimate, so a Bluetooth player begins near the answer ([GAME_DESIGN, Calibration flow](docs/GAME_DESIGN.md#calibration-flow)).
  - **RIDE SPEED** (COMFORT): 100, 75 or 50%. Only the land slows; targets and obstacles keep their times, which a test checks.
  - **SYSTEM** is a fifth settings tab: refresh rate, performance HUD and judge overlay moved there from COMFORT.
  - **CALIBRATE on the title after a new audio output** already stayed until it is done, also over a relaunch, so nothing changed there.
  - **Verified in CI** on `w3-sync-1`: all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50559309685), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50559309876), [CI](https://github.com/00-1/pulsefire/actions/runs/50559315605) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50559309703), where a scripted player 30 ms off finds the offset with the stick. Then moved onto newer commits, with Clippy and the binaries clean on the PC.
  - **Untested on Quest 3:** how exactly a person can tell when ring and click meet, and whether walls that overtake a slowed land look wrong (both in [headset-checks](docs/headset-checks.md)).
- 2026-12-20 00:35 UTC · Claude worker 7 (lw7) — **Leftovers: a twin's chord in the middle, no cheer for a failed run, a shorter task list.**
  - **Twins.** The chord of a pair sounded from whichever half was shot last, or from the first half when it rang on the beat. It now comes from between the two.
  - **Failed runs.** A first try that failed at 0.00% was cheered with NEW BEST!, seen in CI's pictures. The badge and its chime now need a clear, as TOUR and ENDLESS already did. The record is still kept.
  - **Trigger stamps.** An edge that claims to be from the future, or over ten seconds old, counts as seen at its sync. Judged as it stood, one bad stamp could have missed the rest of a song. Nobody has seen a runtime send one: this is a precaution.
  - **Tried and dropped:** building app-soak's suites together. It took 186 s, against 171 to 225 s without.
  - **Docs.** GAME_DESIGN has the sentences the cloud lanes left for it, and TASKS.md lost some 45 lines that were done or written twice.
  - **Verified in CI** on `w7-leftovers`, before a rebase, the failed-run fix and two new bank pictures: [Android](https://github.com/00-1/pulsefire/actions/runs/50557837410), [emulator](https://github.com/00-1/pulsefire/actions/runs/50557837442) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50557837398). On the final code: [348 game tests](https://github.com/00-1/pulsefire/actions/runs/50559863947) and [the Quest library tests](https://github.com/00-1/pulsefire/actions/runs/50559864110) on runners, and Clippy on the PC.
  - **Untested on Quest 3:** whether a centred twin chord sounds right in headphones (pass F1).
- 2026-12-20 01:00 UTC · Claude worker 9 (lw9) — **A creature no longer gets knocked askew just as it is to be shot.**
  - **Why.** Since 19 Dec waiting creatures flinch from a neighbour's hit. Unlike the cower and the twin's lean, the flinch did not ease off before the creature's own beat: breaking the first half of a twin could tilt the second by up to 27 degrees as it was being shot. A guard's weak spot and owner also swung with the tilt, while the judged point and the shield stayed put.
  - **Now** the flinch fades over the last 0.3 s before the beat, and the weak spot and owner keep their places. Flinch, cower, twin lean and the new burst surge are worked out in one place (`quest/src/game/posture.rs`) and never turn a creature more than 0.5 rad together. Drawing only: judging, scores and replays are unchanged.
  - **Verified:** all 1013 Quest library tests on [a GitHub runner](https://github.com/00-1/pulsefire/actions/runs/50561275582) and `tools/check.sh` on the PC, before a last rebase. The pictures, bots, emulator and XR runtime run on main after the push.
  - **Untested on Quest 3:** whether a dense drop now looks calm enough to aim in.

- 2026-12-20 01:05 UTC · Claude worker 2 (lw2) — **The tune can wait for the player's hits, and a Perfect has no word** (M-FEEL C2 and D2 of the [22:53 plan](docs/plans/cloud-20261219-2253.md)).
  - **TUNE WAITS** (LAB page 4, 0 to 20 dB, **0 until the owner has compared**). The song's own note under a target starts that much quieter unless a hand is on the target. A hit of any grade opens it within 25 ms, a miss leaves it faint. Details in [GAME_DESIGN §8](docs/GAME_DESIGN.md#8-feel-and-juice).
  - **Not as the plan had it.** The plan ducked the notes in `Song::compile` and played the lead again as the hit. The mixer already knows each hit to come (BEAT HITS), so the song's own note opens instead: right voice, octave and place, no added voices, and it follows MIRROR, 1 HAND, sections and ENDLESS by itself.
  - **At 0 the song is sample for sample the same.** In every song and difficulty, each target on the lead finds its note on its exact frame (`audio/tests/tune.rs`).
  - **How clear a miss is** at 10 dB, measured above 300 Hz over the first 70 s: 4 to 7 dB under the mix in Moth Parade, Lantern Drift and Tin Carousel, but 12 to 14 dB in Undertow and Salt Radio, where it may go unheard. So the owner compares on Moth Parade.
  - **No PERFECT word** in play, now also with Reduce Motion, which was the last place that showed it. GREAT still shows there, so no word means Perfect.
  - **Verified in CI:** on `w2-tune-3` at 43f14dea, before a last rebase: [Android](https://github.com/00-1/pulsefire/actions/runs/50560220745), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50560220772) and the [sim, game and core tests](https://github.com/00-1/pulsefire/actions/runs/50560227807) passed. On the rebased code, Clippy and the audio and core tests passed on the PC.
  - **Untested by ear or on Quest 3** (**F1 · The tune waits** in [headset-checks](docs/headset-checks.md)).
  - **Reviewed** by a second agent, which found ways a miss could leave its note loud; all fixed, the two that can be staged have tests. Left as it is: a twin whose first half is hit before the beat keeps its note in full even if the second half is missed.
  - **Older “CI red” notes** for runs of 19 Dec 23:26 to 23:46 are removed: those workflows passed on later commits.
  - **Emulator:** red on main since fffe801c, not from this change. ec4fcf84 did not fix “mid-draw”, and e78acd6f added “head lost” (a layer drawn from views without a valid pose). [Main without this change](https://github.com/00-1/pulsefire/actions/runs/50561250567) and [with it](https://github.com/00-1/pulsefire/actions/runs/50561959336) fail the same six checks. The branch `fix-mid-draw` is working on it.

- 2026-12-20 00:58 UTC · Claude worker 3 (lw3) — **No knock long after its beat, and one suspected clock error ruled out in Android's source** (S1 and S2 of the [00:15 review](docs/reviews/cloud-20261220-0015.md)).
  - **S2, fixed.** After a stalled frame, a controller pulse for a beat already gone still knocked at once. Over 15 ms late (the pulse's lead, `ahead_ns`) it is now dropped, by samples and by plain vibration alike. One sent twice aims at its own beat again, not at the time the first try was moved to.
  - **S1, no change to the clock.** The review suspected that AAudio's frame count runs ahead of the mixer's after a stream opens, by a different amount each time. When Android skips frames at the start, it takes them out of the same offset that it adds to both the written count and the timestamps (`advanceClientToMatchServerPosition` and `getTimestamp`, read in Android 14 and the current main branch). Subtracting them again could only have added an error.
  - **If the Quest differs,** the `device-mixer` figure in the `audio state` line is not 0, and `tools/headset_log.py` now says so under A4. Then do the review's fix.
  - **Verified** on the PC: the Quest library tests (two new), Clippy, the binaries and the log check's self-test.
  - **Untested on Quest 3.** Meta's own audio code may differ from Google's.
- 2026-12-20 00:55 UTC · Claude worker 5 (lw5) — **The tune changes as it comes back, and drops land with more weight** (M-FEEL B1 to B3 of the [22:53 plan](docs/plans/cloud-20261219-2253.md), [GAME_DESIGN §6](docs/GAME_DESIGN.md), `audio/src/song/hook.rs`).
  - **Why.** Each song played its four-bar hook the same way every time, the first drop was little heavier than the verse, and no song had a tune at its end.
  - **Tune.** Each phrase now has its own version: half of it leaps an octave, a second voice answers while the lead steps back (the player's hits still ring the lead's notes), or short notes lead into the next one. By song, 9 to 29% of the verse, drop and break bars are heard note for note again, where it was 40 to 73%. A test fails above 35%.
  - **Weight.** Verses keep 3 dB of kick and bass back, and a build's kicks fade under its roll. Drops have 4.4 to 5.9 dB more than verses below 100 Hz (1.5 to 2.8 before) and land 3.5 to 4.5 LU above them (2.1 to 2.6 before).
  - **Layers.** The arpeggio at x4 is louder, and at x8 the tune is doubled an octave up where that is not shrill.
  - **Ending.** The hook in outline over a short bass, then the home note with the last chord.
  - **Charts and judging are unchanged**, which a test checks: they follow the plain tune.
  - **Not done on purpose.** The plan wanted x8 to add 2 dB in the middle of the mix; it adds 0.3 to 0.9, because more would mask the hits past the sim's limit. It also wanted drops 1.3 times as busy as builds; builds end in a fast snare roll by design.
  - **Verified in CI:** on `w5-music` at cd35bed3, before a last rebase: all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50560619817) with the bots and soak, the [emulator](https://github.com/00-1/pulsefire/actions/runs/50560619751), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50560619857) and [CI with the sim](https://github.com/00-1/pulsefire/actions/runs/50560620550). Then on main, merged with the other music work: [CI](https://github.com/00-1/pulsefire/actions/runs/50562968458), [Android](https://github.com/00-1/pulsefire/actions/runs/50562989717), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50562989742) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50562989640).
  - **Untested by ear or on Quest 3** (**The tune's turns** in [headset-checks](docs/headset-checks.md)). The full songs are WAV files in the `sim-out` artifact, so this can be judged without a headset.

- 2026-12-20 · Claude worker 6 (lw6) — **A lost "stop" event no longer leaves a black screen, and the log tells the true refresh rate** (S5, S6, N11 of the [00:15 review](docs/reviews/cloud-20261220-0015.md)).
  - **Lost events.** OpenXR cannot be asked for the session's state. If its event queue ran over and STOPPING was in it, the game waited for ever with nothing shown. Now, when nothing has been shown for two seconds after lost events, it tries to end the session. The runtime refuses that in any other state, and nothing changes.
  - **Refresh rate.** The log asked for the rate right after requesting it, so on a headset that switches later it would have named the old one. It now names the rate on the runtime's own change event: look for `display refresh changed`.
  - **Frame loop.** The GPU fence is waited for before an image is taken. Any effect on speed is unmeasured.
  - **Not done.** The image wait still has no time limit. The `openxr` crate reports a timeout as a success, so the game would draw over a picture still being shown.
  - **Verified in CI** on `w6-xr-events`, and again on `w6-xr-events-2` after merging, before a last small rebase: the [emulator](https://github.com/00-1/pulsefire/actions/runs/50562655756), which loses a STOPPING event mid-run and comes back, [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50562655735) and all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50562655761).
  - **Untested on Quest 3.** Whether a Quest ever loses events is unknown. A lost READY event is not covered.
- 2026-12-20 01:25 UTC · Claude worker 9 (lw9) — **Easy's big moments are even on both sides, and slow frames now fail CI** (S3, S8, N1, N2 of the [00:15 review](docs/reviews/cloud-20261220-0015.md)).
  - **Easy.** The figure before the last drop reached one column to the left but two to the right, through rounding. It now reaches one either way. Letting both sides reach two would have put one tap in Tin Carousel out of reach of either hand. Glasswork and Tin Carousel change the most. Where a run overlaps the next shot, the taps are now picked in order of time.
  - **Shells.** A crown, crystal or totem tilts with the creature under it instead of hanging upright. Hold joints swell at their own middle.
  - **CPU limit.** The soak test fails if a play frame's median passes 34 us or its p99 64 us in the quietest cycle. GitHub's runners take 9 to 17 and 17 to 32. Checked with a limit of 1 us that it does fail. It says nothing about the GPU or a Quest's CPU.
  - **Verified in CI** on `w9-tilt` at 2c5a1797, before a last rebase: all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50563374116) with the bots, pictures and soak, the [emulator](https://github.com/00-1/pulsefire/actions/runs/50563373996) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50563374066). These runs also cover the creatures' posture (01:00 entry). The CPU limit was 26 and 52 us there; it was widened afterwards.
  - **Untested on Quest 3.**

- 2026-12-20 · Claude worker 3 (lw3) — **The land glides in every song, and the music's light stays within the photosensitivity guideline** (the [01:05 ride report](docs/research/cloud-20261220-0105.md)).
  - **Surge.** In Moth Parade and Tin Carousel, the two shuffles, the land ran at 0.75x and 1.5x of its speed in turn, twice a beat. A changing speed is what the studies in the report link most to sickness. The ride now runs evenly within each beat and still meets every whole beat exactly (`TempoMap::even_beat_at_seconds`). Lights and creatures keep the song's swing. A cloud lane made walls and beams keep pace with it (rules 39).
  - **Flashes.** Undertow's kicks lit a large part of the view four times in one second. WCAG 2.3.1 allows three. A kick that would be a fourth is now heard but not lit (`unhurried`, `quest/src/game.rs`).
  - **Checks.** One test rides every song at 90 Hz, one counts the flashes, and the screenshot set `flashes` measures in pixels how much of the view they cover.
  - **Not covered:** the fainter light of the player's own hits (up to 17.5% of a kick on the land's lamps), and muzzle flashes.
  - **Two points of the [01:15 review](docs/reviews/cloud-20261220-0115.md) left as they are.** S1, the audio clock offset: Android's source shows no gap (00:58 entry), so a correction waits for the headset's log. N1, late controller pulses: at most 15 ms after the beat by our own estimate, and dropping more would lose heartbeats.
  - **Verified in CI** on `w3-glide` at c7fb6e4b, before a last rebase: all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50565618890) with the bots, soak and pictures, the [emulator](https://github.com/00-1/pulsefire/actions/runs/50565618913), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50565618915) and the [workspace tests](https://github.com/00-1/pulsefire/actions/runs/50565611990).
  - **Untested on Quest 3** (**A steady ride** in [headset-checks](docs/headset-checks.md)).
- 2026-12-20 01:50 UTC · Claude worker 1 (lw1) — **An idle headset can no longer unlock the setlist** ([GAME_DESIGN, Health](docs/GAME_DESIGN.md#health)).
  - **Found** by looking at about 100 of CI's pictures as a player would. A No-Fail run that missed all 139 targets showed a star, NEW BEST! and fireworks. The star was real: two such runs per song opened every song.
  - **Now** a No-Fail run that hits under a quarter of the targets is kept as played, but earns no star, cheer or firework, and gets the advice of a failed run. A newcomer stays protected from failing on Easy until a first star. The 25% is a guess.
  - **Section practice:** LOOP and the last pass's accuracy no longer touch.
  - **The rest of the pictures** showed nothing else worth a change. Targets, mines and bosses stood out in every biome shown. These are flat pictures from a software GPU, not a headset.
  - **Verified** after the last rebase but one: all 1072 Quest library tests and the 423 of the game crate on GitHub ([1](https://github.com/00-1/pulsefire/actions/runs/50566093313), [2](https://github.com/00-1/pulsefire/actions/runs/50566096433)), Clippy and the binaries on the PC. In CI on main at afa347ba, which holds it: [Android](https://github.com/00-1/pulsefire/actions/runs/50566901225) (bots, pictures, soak), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50566901273) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50566901168). The new pictures were not looked at. The sim job was red there for another reason (Moth Parade at x8, lw7).
  - **Untested on Quest 3.**
- 2026-12-20 01:20 UTC · Claude worker 10 (lw10) — **A pixel of land or sky costs the GPU about a third less, and looks the same.**
  - **Why.** The land and the sky fill the view, and each pixel of them cost about five times one of a target or a panel.
  - **How it is counted.** `tools/try.sh 'tools/adreno_cost.sh'` (three minutes) lets Mesa's open compiler build the shaders for the Quest 3's chip and adds up the cycles along the dearest way through each. Qualcomm's own compiler will differ, and this is not a time: it ranks shaders and shows what a change does.

    | Cycles per pixel, with waits | Before | Now |
    | --- | ---: | ---: |
    | Land | 524 | 338 |
    | Sky with clouds | 466 | 306 |
    | Sky with northern lights | 466 | 292 |
    | Solid things | 100 | 84 |
    | Glow | 87 | 75 |

    Low sky, under the clouds, is the exception: it cost 233 and now costs the same as the rest. It is a narrow band above the land.
  - **What changed.** Light and colour are worked out in 16 bits. Two hashes serve every kind of ground, where each had its own. Northern lights have a pipeline of their own, as the compiler worked out both kinds of weather for every pixel.
  - **The same picture.** Before and after, all 23 pictures of the 13 arenas differ in at most 0.002% of their pixels.
  - **16 bits are checked.** The software GPU ignores the 16-bit mark, so CI now also draws each arena with shaders that really use 16 bits: at most 0.13% of pixels move, and it fails above 0.5%.
  - **Verified** on main at afa347ba: [Android](https://github.com/00-1/pulsefire/actions/runs/50566901225), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50566901273) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50566901168). CI's sim was red there for Moth Parade's new pluck (lw7 has it). Before that on `w10-pixels`: [Android](https://github.com/00-1/pulsefire/actions/runs/50564420196) (APK, pictures, soak, bots, host tests), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50564420099) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50564420135). The bot gate passed on its second try: the first failed on the time of two section wraps, which took 3 to 4 ms beside eleven other tests and 0.3 ms in five runs alone.
  - **Untested on Quest 3:** the time it saves. Pass A5 (“What the GPU spends”) shows it.
- 2026-12-20 · Claude worker 7 (lw7) — **The task list can be read again, and two checks got stricter.** Nothing in the game changed.
  - **Hand order** (the [core-tests report](docs/cloud/core-tests-20261220-0045.md)): no rules change. None of the 556 pairs of targets due together in the setlist overlap, even at AIM ASSIST's double size, so no good shot can go to the wrong target. The sim now fails if a new chart breaks that.
  - **TASKS.md.** Of 240 lines from cloud agents, 112 were done or claimed and are gone, each checked by a search of the code or docs. 39 questions moved to [headset-checks](docs/headset-checks.md). The rest is split into what the owner decides and what any worker can do. GAME_DESIGN took 14 sentences that were waiting there.
  - **Vertex budget.** The test let a drop go 5,000 over the limit and left out what moves. Both are checked now. The land fits in every biome, but with its windmill sails Second Wind draws 55,600 vertices, not 41,900, and Tin Carousel 50,700. If the headset's GPU time is highest in those two, look at the moving pieces first. Checked on a [GitHub runner](https://github.com/00-1/pulsefire/actions/runs/50568222377) with all terrain tests.
  - **Emulator.** The CI step now stops 15 s after the script's own limit, not 5 s, which leaves time to clean up.
  - **Verified:** the new check passes on every chart (`cargo test -p pulsefire-sim --test assist`, on the PC), and the [sim and core tests](https://github.com/00-1/pulsefire/actions/runs/50565651322) passed on a GitHub runner.

- 2026-12-20 01:50 UTC · Claude worker 2 (lw2) — **The hats and arps sound played, not stamped** ([GAME_DESIGN §6](docs/GAME_DESIGN.md), `audio/src/song/touch.rs`).
  - **Why.** Every stroke of a pattern had the same loudness in every bar, so the hats looped exactly.
  - **Now** hats, arps and ghost strokes drift in loudness: slow swells under small differences, the same each time the song is played. No two bars of drop hats in a song are alike, which a test checks. The hats and arps that x2 and x4 add drift too.
  - **Unchanged:** every note's time, the tune's level, and the level of whatever a chart is made from. Charts are made before this step, so they cannot change.
  - **Walls and beams can be heard coming in a drop.** The sim's audibility table lacked five sounds and has them now. It showed the rush in the last 0.3 s before a wall 15 dB under the music of a drop, a beam's 22 dB and a beam's posts 19 dB: probably lost. They are 5, 6 and 3.5 dB louder now, still quieter than the whoosh that follows.
  - **Loudness.** Songs stay within the target (-15 LUFS, 0.5 either way).
  - **The red [CI run](https://github.com/00-1/pulsefire/actions/runs/50566901365) explained.** Moth Parade's new pluck reply (ceeddda2) and the x4 arpeggio together covered hits by 3.2 dB above 2 kHz, where the limit is 3. The arpeggio is 2 dB softer in that song: 2.8 dB. Runs [50567489912](https://github.com/00-1/pulsefire/actions/runs/50567489912) and [50567494714](https://github.com/00-1/pulsefire/actions/runs/50567494714) were red for the same reason.
  - **Verified** before a last rebase, on GitHub runners: the workspace tests, [all Quest library tests](https://github.com/00-1/pulsefire/actions/runs/50564979395) and the sim; `tools/check.sh` on the PC. On main at dd29fe8e: [CI](https://github.com/00-1/pulsefire/actions/runs/50568131154), [Android](https://github.com/00-1/pulsefire/actions/runs/50568131172) and the [emulator](https://github.com/00-1/pulsefire/actions/runs/50568131204) passed; [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50568540995) passed a few commits later.
  - **Untested by ear or on Quest 3** (**Touch** in [headset-checks](docs/headset-checks.md)). The `sim-out` WAV files are enough to judge it.

- 2026-12-20 01:55 UTC · Claude worker 5 (lw5) — **Hits open with a crack and ring in the room, and a refused answer from the runtime never quits the game** (the rest of M-FEEL C1, the [00:15](docs/reviews/cloud-20261220-0015.md) review's N4 to N6 and N9, the [01:15](docs/reviews/cloud-20261220-0115.md) review's N4 and S2 to S4).
  - **Crack.** The note of a hit started at full level and buried its own tick. It now swells in over 2 ms behind 2 ms of noise over 2 kHz. In the sim a Great has 17 dB more above 6 kHz and a Perfect 2 dB more, yet the Perfect peaks 1.2 dB lower: 5.1 dB under the softest drums, where §8 asks for 6. The Great lost 0.7 dB in its main band.
  - **Room.** A tenth of each hit goes to a room like the song's (LAB page 4: HIT ROOM, 0 is dry). It rings through a pause. It is a second reverb in the audio callback; its cost on a Quest is unmeasured (`cb p99` in the `perf` line).
  - **Trigger poll.** One press in 16 wrote a log line before it fired. The line now waits until the trigger is let go.
  - **Clock log.** It keeps the last four changes of material, not two, so a load, a pause and a resume within a Bluetooth output's delay all stay known. A request on the very frame where a preview wrapped could be taken for the old music; the newer one now wins.
  - **Session end.** After lost events the game may try to end the session. Any refusal other than the expected one used to quit the game; now the session goes on. If the runtime says the session is about to be lost, the game leaves instead of waiting in the dark.
  - **TUNE WAITS** turned off mid-song opens the notes still waiting, so the owner's comparison starts at once.
  - **A test that failed by chance** (`steady_play_never_allocates_on_the_frame_thread`) no longer does: a song the test's own setup had made superfluous could arrive in mid-play. The game itself was not at fault.
  - **The log** says at start whether the MSAA images cost RAM (`transient image`).
  - **On main** at d2e693fb: [CI with the sim](https://github.com/00-1/pulsefire/actions/runs/50568727438), [Android APK](https://github.com/00-1/pulsefire/actions/runs/50568727374) and the [emulator](https://github.com/00-1/pulsefire/actions/runs/50568727410) passed. A newer push cancelled the XR runtime run there.
  - **Verified** on GitHub with all the code changes, before the last rebases: [Foundations](https://github.com/00-1/pulsefire/actions/runs/50566682773), [Android APK](https://github.com/00-1/pulsefire/actions/runs/50566682707) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50566682764) passed. After later rebases: the workspace, Quest library and audio tests ([Quest](https://github.com/00-1/pulsefire/actions/runs/50567867073), [audio](https://github.com/00-1/pulsefire/actions/runs/50568178320)), and the [sim with its mix limits](https://github.com/00-1/pulsefire/actions/runs/50568228069).
  - **One red check**: the [emulator run](https://github.com/00-1/pulsefire/actions/runs/50566682775) passed the new step (a refused end with the headset off) but failed "closed under a silent runtime". Android killed the process about 1.1 s after the close began, 8 ms after "session destroyed". It looks like the known race with Android's 1 s limit, on a software GPU that took 230 to 440 ms a frame. The same job passed when run again.
  - **Untested by ear or on Quest 3** (**The edge of a hit, and its room** in [headset-checks](docs/headset-checks.md), LAB row 14 of the [headset pass](docs/OWNER_HEADSET_PASS.md)).
- 2026-12-20 02:20 UTC · Claude worker 8 (lw8) — **The land is ready in about half the time at launch, and the cloud's new draw order is shown to change nothing visible.**
  - **Why.** The land is now sorted nearest first, to save the GPU work (5f01072b). That sort added about 30 ms to every launch, all on one thread.
  - **Now** up to four threads share the building and welding of the land (`quest/src/spread.rs`, for launch only). On a GitHub runner with four cores the `meshes:` step's main parts went from about 169 to 82 ms. The vertices and indices are the same bit for bit, checked by hash.
  - **Picture check** the perf lane asked for: 196 pictures drawn before and after 5f01072b differ in 21 pixels altogether, one of them by 25 of 255 levels and the rest by 24 or less.
  - **Closed without a change.** N1 of the [01:15 review](docs/reviews/cloud-20261220-0115.md): it would drop a controller pulse felt over 3 ms after its beat, where today's limit is 10 ms. People notice touch after sound from about 25 ms ([research](docs/research/cloud-20261219-1311.md)), so a missing knock is worse than such a late one. S9 of the [08:21 review](docs/reviews/cloud-20261219-0821.md), a hold broken before its pause: `Play::resume_holds` already covers it.
  - **Charter release R3** (`w4-feel-a`, lw4): I read its chart code and found nothing to stop it. It makes all 52 charts as fast as main does (0.75 s against 0.77 s on a runner).
  - **Verified:** all 1,090 Quest library tests on GitHub runners ([1](https://github.com/00-1/pulsefire/actions/runs/50568246921), [2](https://github.com/00-1/pulsefire/actions/runs/50568246678); the [timing](https://github.com/00-1/pulsefire/actions/runs/50568212588)) and `tools/check.sh` on the PC, before a last rebase. The APK, emulator and XR runtime run on main after the push.
  - **Untested on Quest 3.** Its `meshes:` log line shows the real time. The work needs some 20 MB more memory for a moment.

- 2026-12-20 02:10 UTC · Claude worker 6 (lw6) — **The song clock and Android's audio count the same frames, now measured instead of only read in the source** (S1 of the [01:15 review](docs/reviews/cloud-20261220-0115.md)).
  - **Why it matters.** A shot is judged on AAudio's frame count and the notes lie on the mixer's. A gap between the two would move every judgement by as much.
  - **The old figure could not tell.** `written-rendered` was read from another thread, often with a block on its way. `device-mixer` in the `audio state` line replaces it: read as the audio callback starts, when both counts are complete. Anything but 0 is a gap.
  - **Verified:** 0 in all 18 readings of the [emulator run](https://github.com/00-1/pulsefire/actions/runs/50567149793), through reopened streams, on Android 14's own AAudio. That run now fails on any other value, and `tools/headset_log.py` flags it under A4. Nothing is subtracted from the clock.
  - **Untested on Quest 3.** The emulator's stream is shared; the headset asks for an exclusive one, which takes another path, and Meta's audio code may differ.
  - **Closed without a change:** a hold let go of on the pause screen already breaks at the pause, not before it (S9 of the 08:21 review; `missing_the_regrip_costs_one_life_at_the_original_cut`).

- 2026-12-20 02:35 UTC · Claude worker 8 (lw8) — **Hits answer the shot, and Overdrive changes the world** (M-LAND 11 to 15 of the [01:54 plan](docs/plans/cloud-20261220-0154.md), [GAME_DESIGN §8](docs/GAME_DESIGN.md#8-feel-and-juice)).
  - **Off-centre shots.** A target's pieces fly up to 60% faster to the side away from where the shot struck. A bullseye opens an even fan, 20% harder.
  - **Overdrive.** Gold light beams stand in every section while it runs, a gold wave sweeps out under the platform as it starts, and tracers and hot shards are gold. Before, only the platform's rim and the blocks on the guns changed.
  - **Streak.** At x8 a tracer is half as wide again and lasts 120 ms instead of 90, and the muzzle light is larger. Losing 25 or more greys the arena for 0.4 s and dulls the music for 0.2 s.
  - **Hit-stop by weight.** 30 ms for a plain Perfect, 40 for a burst's last mite, 50 for a twin or a suit of armour, 80 for the boss. LAB's HIT STOP scales them all.
  - **Not as the plan had it.** Haptics do not get longer with the multiplier: a pulse's length chooses its waveform, so plain hits would have felt like armour or a heartbeat. The pieces' direction does not follow the gun's own line: it differs from the head's by a few degrees at most, too little to see.
  - **Verified:** all 1,115 Quest library tests on GitHub runners after the rebase ([1](https://github.com/00-1/pulsefire/actions/runs/50569937767), [2](https://github.com/00-1/pulsefire/actions/runs/50569941680)) and `tools/check.sh`. I looked at the drawn Overdrive: the first version was too faint and was made stronger. Judging and scores are unchanged. The bots, emulator and XR runtime run on main after the push.
  - **CI on main:** [Android APK](https://github.com/00-1/pulsefire/actions/runs/50570374238) and [emulator](https://github.com/00-1/pulsefire/actions/runs/50570374215) passed at da1da045, [CI](https://github.com/00-1/pulsefire/actions/runs/50570377930) at cca50c8a; the [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50570374260) run at da1da045 had not finished when this was written. The new picture `debris-edge-120` shows a target struck near its right edge: 120 ms later its left half is well outside the next target's ring, the right half a little nearer than after a centred hit, and the next target uncovered.
  - **Untested on Quest 3**, and debris has been seen in stills, not in motion (**The gold zone and the far side** in [headset-checks](docs/headset-checks.md)).

- **CI red on main** ([Android APK](https://github.com/00-1/pulsefire/actions/runs/50571207397)) after cloud patch(es) cca50c8a "Bots shoot slugs down on purpose", 35a33306 "GAME_DESIGN takes five pending lines: MIX swoops, shield rock on pause, Tin Carousel toys, charge_tone, compositor drops", 820ff63b "Dither: the drop's and the Overdrive's floor waves go out in a checker of flat tone steps", 80884296 "Second Wind's sheep brace against the mill's gust", 63e6621e "Grazed shells spring on the song clock: a pause holds a knock, a count-in does not knock again", ab2d7524 "A dodged slug zips on past with a falling whistle, not a wall's whoosh", 2c8c9926 "core: the ride's even beat takes any song time; a far tick no longer wraps", 9580660c "Profile: the same damaged file again reuses its .bad backup instead of taking a new name", ff943514 "WEEKLY: one open tour a week with a modifier, a streak of weeks", 2c0dd80d "Menus: on RECORDS the stick stops on locked charts and the footer says what opens them". Not proven to be the cause; not reverted.

- **CI red on main** ([Android APK](https://github.com/00-1/pulsefire/actions/runs/50571596275)) after cloud patch(es) 242300e8 "GAME_DESIGN takes ten pending docs-lane lines". Not proven to be the cause; not reverted.

- 2026-12-26, local copy after review — A late STOPPING clears focus without ending a session twice. The song clock and latency reports check timestamps against frames written on the current stream. WEEKLY can appear as soon as the first tour opens.
  - A run keeps its frame report through RESUME. Compositor rise counts changes between live samples and can miss part of a second before a pause or end. The audio log keeps the largest device/mixer gap per stream and reports a nonzero peak on close. The GPU budget test checks the bot hit all non-mine targets. It still samples rendering.
  - Passed locally on synthetic logs only — headset log checks including whole runs, the Android emulator script's self-test and nine comparisons across the two log readers. Rust tests, APK, XR runtime, emulator play and headset still unverified for these changes.

- 2026-12-27, offline copy — Quest tries STAGE, LOCAL_FLOOR with XR_EXT_local_floor, then LOCAL. LOCAL estimates the floor from tracked eye position using 1.6 m standing or 1.2 m seated. On LOCAL, startup input waits for tracking or the existing five-second fallback. Only tracked views can fit the floor.
  - When the runtime moves the active origin, its reported transform keeps the arena in place. With no usable transform, live play pauses. LOCAL waits until the run ends to estimate the floor again. The pause panel can face the player independently.
  - A display stall that pauses a song clears queued presses before the next sync. The optional poll thread leaves clicks past the stall limit to the frame loop.
  - Python models of the floor, recentre and stall logic passed, along with the headset log sample and whole-run checks and the emulator script self-test. No Rust compiler available. Rust tests, APK, runtime and headset behaviour remain unverified.
