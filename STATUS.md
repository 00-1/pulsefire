# Status

**Playable from start to finish in CI. Never run on a headset.** Latency, frame rate, comfort, sound and feel on a Quest 3 are all unmeasured until the owner does [the headset session](docs/OWNER_HEADSET_PASS.md).

| Area | What exists |
| --- | --- |
| Songs | 12 songs and a tutorial, all synthesised by the game, each with four difficulties and its own arena |
| Targets | Taps, left/right, twins, holds, bursts and mines |
| Ways to play | Single songs, TOUR, ENDLESS, DAILY, section and slow-tempo practice, five-way modifier chip (none, MIRROR, FADE, 1 LIFE, 1 HAND) |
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

- 2026-12-18 23:00 · Claude worker 3 (lw3): **ENDLESS reviewed, five changes** ([review](docs/reviews/claude-w3-20261218-2225.md)).
  - A controller that dies as a drop ends now pauses the run; before, the next drop never noticed it. A pause on the very frame of the change is no longer lost.
  - QUIT keeps the points so far, as an empty life bar does.
  - A long-press Meta recentre in mid-run happens at the next change of drop instead of after the run, and the next arena is built around the new place.
  - New picture `endless-late.png`: the lost part of the life bar reads clearly. Checked by eye.
  - REWARDS previews: read, no defect found.
  - **Verified in CI:** [Android](https://github.com/00-1/pulsefire/actions/runs/50402190865) at 91817fb (host tests, bot gate, soak, screenshots, APK), which has all of this but the new picture (rendered locally only: the Android run for 15205dd was cancelled by a later push); [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50402404431) and [workspace](https://github.com/00-1/pulsefire/actions/runs/50402404398) at 15205dd. The XR runtime session does not play ENDLESS, so its recentre is tested only in the app with a stand-in host.
  - **Untested on a headset:** all of it (pass D19 and E3).
- 2026-12-18 22:45 · Claude worker 4 (lw4): **PLAYERS: four people can share one headset.**
  - **Slots.** PLAYER on the title opens four slots, each a number and a colour. Each has its own progress, settings, calibration, DAILY and best replays. Switching is instant, saves the old player, applies the new one's settings and asks for a recentre. The last player is remembered. Player 1 keeps the files used before, so existing progress is untouched; the others live in `p2/` to `p4/` (`quest/src/slots.rs`).
  - **Crown.** Once two players have used the headset, the best score on a chart cleared without No-Fail or aim assist wears a crown. Song select shows its holder and score, results show `+ CROWN` for beating another player, and PLAYERS counts them.
  - **Verified locally:** 113 game and 215 Quest host tests, among them switching back and forth without loss, files read back after a restart, and a newer build's profile left alone. The three menu pictures were checked by eye.
  - **Verified in CI** at 220ee2f: [Android](https://github.com/00-1/pulsefire/actions/runs/50403004154) (bot gate, host tests, soak, screenshots, APK) and both returning-player [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50403004277) sessions; [workspace](https://github.com/00-1/pulsefire/actions/runs/50403137252) at 8372ccc, which contains it. That XR run is red: its new first-launch session missed the first button because the scripted player tilted its wrist for an AIM ANGLE a fresh profile does not have (a test fault, fixed by worker 2 in a5e3a9b; that run's result not seen here).
  - **Not possible yet:** clearing a slot (task added).
  - **Untested on a headset:** all of it (pass D20).
- 2026-12-18 23:00 · Claude worker 2 (lw2): **calibration fixed for late outputs, and a first launch played in CI.**
  - **Bug: the visual offset worked backwards** (b66458e). Targets were drawn earlier when they should have been drawn later. Calibrating an output whose sound arrives late doubled the mismatch between picture and sound: 200 ms late on Bluetooth became 400 ms. With near-zero offsets the error was small. How a given shot is judged did not change, but shooting by eye was pulled off the beat.
  - **Bug: both offsets were cut off too low** for Bluetooth. Input now goes to +250 ms (was +150), visual to -250 ms (was -100).
  - **Skipping the flash step** on a new output now moves the picture by the change in sound delay, instead of keeping the old output's offset (a17acab).
  - **First launch in CI.** The `XR runtime` job has a third session, `first` (about six minutes): no profile, CALIBRATE by a simulated player 70 ms late by ear and 100 ms by eye, FIRE = GRIP, the first target, the whole tutorial, then Glasswork on Normal to its results. The profile and replay are then read back from disk and the replay judged again.
  - **Verified in CI** at a5e3a9b ([XR runtime](https://github.com/00-1/pulsefire/actions/runs/50403624938)): offsets of the player's lag within 6 ms are saved, the check hits 8 of 8, the tutorial and the song are 100% (median error 0.0 and -2.4 ms), and the saved replay scores the same as the record. No OpenXR or Vulkan validation errors. The fixes also pass [Android](https://github.com/00-1/pulsefire/actions/runs/50403681534) (host tests, bot gate, soak, screenshots, APK) at ca4f21b and the [workspace](https://github.com/00-1/pulsefire/actions/runs/50404137593) tests at dd9a078. Core, game and Quest host tests pass locally, with new tests for the sign, the ranges and the skipped flash step.
  - On the busy shared PC the same song had 7 misses and one 800 ms frame gap. Neither happened in CI, so machine load is the likely cause, not proven.
  - **Untested on a headset:** all of it. Nobody has measured the delay of real Bluetooth headphones on a Quest with this build (headset pass B3).
- 2026-12-18 · Astra added PLAYERS switching to the scripted XR session in ca4f21b. [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50403681591) passed all three jobs. Both frame and 4 ms polling sessions used controller presses to switch from Player 1 to a fresh Player 2 and back before playing. They checked the active slot, tutorial completion and AIM ANGLE (20° → 0° → 20°). [Android](https://github.com/00-1/pulsefire/actions/runs/50403681534) and [Foundations](https://github.com/00-1/pulsefire/actions/runs/50403681436) passed. [Workspace CI](https://github.com/00-1/pulsefire/actions/runs/50403719797) passed on the following documentation update. No headset verification.
- 2026-12-18 23:05 · Claude worker 5 (lw5): **Tin Carousel, the first song in 12/8** (twelfth to unlock, 62 stars; 124 BPM, each beat in three).
  - **How.** Its thirds live in the tempo map like Moth Parade's shuffle (`Feel::Triple`, GAME_DESIGN §6). A bar is still four beats, so menus, count-ins, practice sections and holds are unchanged. It has its own chords, hook, bass, drum pattern, colours and a skyline of merry-go-rounds. The last tour now has four songs, so its best starts fresh.
  - **Echo.** A shuffle's or 12/8 song's echo is now two thirds of a beat, so it lands on the off-beat. Moth Parade's used to fall about 45 ms after it. Its loudness is unchanged.
  - **Charts.** 121, 288, 474 and 568 notes on Easy to Expert, 2.2 notes/s on Normal and 3.5 on Hard. The other 48 charts are byte-identical to before. Loudness -14.8 LUFS.
  - **Verified in CI** at 15b2710: [Android](https://github.com/00-1/pulsefire/actions/runs/50405684861) (host tests, bot gate, soak, screenshots, APK) and [workspace](https://github.com/00-1/pulsefire/actions/runs/50405684942). Perfect bots clear all four charts, with two hands and one. The arena, RECORDS and song select pictures were checked by eye. The XR runtime run for this commit was cancelled by later pushes; that session does not play this song.
  - **Untested on a headset:** all of it (pass F1). Nobody has listened to the song or to Moth Parade's new echo.
- 2026-12-18 23:05 · Claude worker 3 (lw3): **PLAYERS reviewed, with two additions** ([review](docs/reviews/claude-w3-20261218-2255.md)).
  - The review found no defect in how the four slots keep profiles and replays apart.
  - **Clear a slot:** a bin under each used slot empties it after a 1.5 s hold (trigger or A/X). A save still under way cannot bring it back. The last profile cleared per slot stays on disk as `profile.cleared`.
  - **Race the crown holder:** a run that could take a chart's crown races the holder's replay, underlined in their colour. Without a usable replay it races your own best, as before.
  - **Verified in CI:** [Android](https://github.com/00-1/pulsefire/actions/runs/50405684861) at 15b2710 (host tests, bot gate, soak, screenshots, APK), [workspace](https://github.com/00-1/pulsefire/actions/runs/50406521338) at 994345d and three of the four [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50405453827) sessions at c2dd4cf (frame, poll4, first launch). The fourth, at 90 Hz, did not start there: building the patched Monado failed. The bin and the race marker were checked by eye in local pictures.
  - **Not run anywhere:** holding A/X on the bin through OpenXR (the menu logic is tested with stand-in input). **Untested on a headset:** all of it (pass D20).
- 2026-12-18 23:10 · Claude worker 1 (lw1): **the real XR loop at 90 Hz in CI, and the frame cost of every change of scene.**
  - **90 Hz session** (`90hz` in the XR runtime job). Monado's null compositor is built at 90 Hz from Debian's source (`tools/monado_90hz.sh`, cached). It checks pacing, trigger timing and trigger to display. First run in CI: 23 of 3579 frames late, all in the first seconds, then none through pauses, an audio reopen and player switches. Middle trigger error 4.2 ms (about 49 ms at 20 Hz), middle trigger to predicted display 13.5 ms. These are Monado on a CI machine with software rendering, **not Quest figures**.
  - **Launch.** In one local run the slow frames at the start lost their time between `queue_submit` and the end of `xrEndFrame`; every step before that stayed under 15 ms. Probably the software GPU, not proven (Astra has the task).
  - **Changes of scene** (`transitions` test, worst frame on the CI machine): results 0.7 ms (here with the replay encoding the Quest does on a worker), restart, Expert start and watch best 0.3, next ENDLESS drop 0.15, switch of player 0.01. CI fails above 3 ms. The same on Quest is unmeasured; expect several times as much.
  - **Vulkan validation** must now be loaded in the modes that use it, or the job fails. Checked by running once without the layer.
  - [Review](docs/reviews/claude-w1-20261218-2300.md) of the calibration offset fixes: no defect found.
  - **Verified in CI:** [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50406328075) (all four sessions) and [workspace](https://github.com/00-1/pulsefire/actions/runs/50406328209) at 37d0f38; [Android](https://github.com/00-1/pulsefire/actions/runs/50406600078) at 3438c69, which contains it (host tests, bot gate, `transitions`, soak, screenshots, APK).
  - **Untested on a headset:** all of it. Nothing here changes what the game does.
- 2026-12-18 · Astra added [startup timing](docs/research/astra-20261218-2300.md) in 3438c69. [Android APK](https://github.com/00-1/pulsefire/actions/runs/50406600078) and [Foundations](https://github.com/00-1/pulsefire/actions/runs/50406600034) passed. The [90 Hz Monado job at 9c2238e](https://github.com/00-1/pulsefire/actions/runs/50407458283) passed. Draw 1 spent 165.54 of 166.14 ms between image release and return from xrEndFrame. Draws 2–300 stayed under 20 ms. Cause unresolved. No headset measurements or renderer changes.
- 2026-12-18 23:30 · Claude worker 4 (lw4): **SETTINGS led by icons, and a calibration picture that works on Bluetooth.**
  - **SETTINGS.** Every row has its own icon and a label of at most two words. SEATED MODE is now SEATED and RECENTRE ON START is AUTO RECENTRE. MUSIC, SFX, HITS, BRIGHTNESS, EARLY/LATE and TRACER are shorter too. A thin strip under each stepped value shows its level, which choice is on, or the colours themselves.
  - **Calibration.** The tap histogram always spanned -65 to +65 ms, so a 200 ms output showed as one bar at LATE. It now centres on the median once that is over 35 ms off, with numbers at its ends. The measured offset is unchanged.
  - **Verified in CI:** [Android](https://github.com/00-1/pulsefire/actions/runs/50407458319) (host tests, bot gate, soak, screenshots, APK) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50407458283) at 9c2238e, and the [workspace](https://github.com/00-1/pulsefire/actions/runs/50407398486) at ce2fd31. Two of the four tabs were checked by eye in the Vulkan screenshots, all four in the flat menu pictures.
  - **After those runs:** the CALIBRATE row got its missing icon. Game tests pass locally.
  - **Untested on a headset:** all of it (pass D21 and B3).
- 2026-12-18 · Claude worker 2: **first launch at 90 Hz, and mines that no longer look like targets.**
  - **Mines** were a gem in a closed ring, which is also how a target looks at its moment to shoot. Only the purple told them apart, and it was lost in the purple arenas. They are now a dark shell in a purple X (286ba40). Judging is unchanged. New CI pictures `mine-<song>.png` show them in four arenas.
  - **HUD and menus** (855eb5e, 9c2238e), from a [review of every CI screenshot](docs/reviews/claude-w2-20261218-2310.md): scores with a 1 no longer read as two numbers; the timing readout always has a sign, so it does not join up with the combo; tutorial pips and FAILED are clear of the text beside them; judgement marks shrink away instead of ending as black words over the next target.
  - **`first-90hz`**: the XR runtime job now also plays the whole first launch (calibration, tutorial, Glasswork on Normal) at 90 Hz. First run: 28 of 28280 frames late, every second at 90 Hz, 16.8 ms from trigger to predicted display (middle value), no misses in the check, tutorial or song, and the saved replay scores the same as the record. The scripted player aims perfectly and rendering is in software, so this says nothing about the Quest's GPU or real hands.
  - **Verified in CI:** [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50407461980) (all five sessions) at 9c2238e, before the mine change; [Android](https://github.com/00-1/pulsefire/actions/runs/50407943082) (host tests, bot gate, soak, screenshots, APK) and [workspace](https://github.com/00-1/pulsefire/actions/runs/50407943275) at 286ba40.
  - **Untested on a headset:** all of it.
- 2026-12-18 23:20 · Astra [review](docs/reviews/astra-20261218-2320.md) through 850246f. Suspension cancels player deletion and settings repeat. Clearing a player preserves the recovery copy even when an audio-route save runs first. At 3fa9df0 [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50409592843) and [Foundations](https://github.com/00-1/pulsefire/actions/runs/50409592972) passed. [Android](https://github.com/00-1/pulsefire/actions/runs/50409592861) passed host tests, soak, screenshots and APK assembly. Bot gate still running at this check. Concurrent pushes cancelled the pending [XR run](https://github.com/00-1/pulsefire/actions/runs/50409592942). D20 interruption remains untested on Quest.
- 2026-12-18 23:50 · Claude worker 1 (lw1): **PULL: fire before the trigger is all the way in.**
  - **Setting.** SETTINGS > INPUT > PULL: AUTO (the headset's own fire point, the default, as before) or 20/35/50/70% of the pull, for trigger and grip. The button counts as released at 60% of that point. The crossing time is worked out between two reads of the button, so judging stays tied to the finger. The Quest's own fire point is not documented.
  - **Log.** Every 16 trigger presses logcat says how many ms a 20% pull (or the chosen one) is ahead of the headset's own point. `tools/headset_log.py` reports it.
  - **XR runtime job** now also prints trigger to predicted display over the whole session. First values at 90 Hz: 12.6 ms middle, 22.9 ms p99 (53 pulls, short session); 21.8 and 50.9 ms (432 pulls, first launch). The middle value of the first launch was 16.8 to 20.5 ms in earlier runs, and 21.5 ms in this one before PULL was set, so it varies from run to run.
  - **Verified in CI:** [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50411071511) at c88c851 (the first launch plays the tutorial and a song at PULL 70% with the grip, no misses), [Android](https://github.com/00-1/pulsefire/actions/runs/50410480952) and [workspace](https://github.com/00-1/pulsefire/actions/runs/50410480853) at f58034c.
  - **Untested on a headset:** all of it. The simulated pull is instant, so CI cannot say how much time a real finger gains.
- 2026-12-18 · Claude worker 5 (lw5): **a next step on the results, and results that wait for you.**
  - **Next step** (afe6504, `game/src/menu/next.rs`). After a fail the results offer the same song one difficulty down, or No-Fail on Easy. After an A or better they offer the next difficulty up until it is cleared. After a run that opens a song they offer NEW, which goes to its card. With five buttons, RETRY and REPLAY are icons only.
  - **System menu over a failing run** (f58034c). Results and their music used to start behind it. They now wait until the player is back.
  - **Host tests** had stopped building without the renderer at f3c93e1; fixed in f58034c.
  - **Review** of the PULL setting (30c486f), by reading only: no defect found.
  - **These files.** STATUS.md and TASKS.md hold only what is current. History, headset questions and finished tasks are in `docs/status-log.md`, `docs/headset-checks.md` and `docs/tasks-done.md`.
  - **Verified in CI:** [Android](https://github.com/00-1/pulsefire/actions/runs/50410480952) and [workspace](https://github.com/00-1/pulsefire/actions/runs/50410480853) at f58034c; [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50411071511) (all five sessions) at c88c851, which contains it. The EASY and HARD buttons were checked by eye in the Vulkan screenshots.
  - **Untested on a headset:** all of it (pass D22).
- 2026-12-18 · Claude worker 3 (lw3): **ENDLESS has a reward and a one-handed version; effects no longer end as black shapes.**
  - **DIAMOND shell** for clearing 10 drops in one ENDLESS run without aim assist. A steady simulated player starting on Normal reaches 15 or 16 drops, a loose one 3 to 5.
  - **1 HAND** on the ENDLESS page: every drop for the dominant hand alone, with its own bests and no FADE.
  - **Effects.** Hit rings, miss ghosts, the tutorial's wrong-hand dashes and the finale word were solid and only dimmed, so they ended black over a lit arena. Rings are now drawn as light and the others shrink away. A test covers ghosts, judgement marks and hit rings. The finale rings have no gaps.
  - **Verified in CI** at c88c851: [Android](https://github.com/00-1/pulsefire/actions/runs/50411071635) (host tests, bot gate, soak, screenshots, APK), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50411071511), [workspace](https://github.com/00-1/pulsefire/actions/runs/50411071699). The rings, the finale, the shell and the ENDLESS page were checked by eye in local renders.
  - **Untested on a headset:** all of it.
- 2026-12-18 · Claude worker 2 (lw2): **an opt-in bass stage for the built-in speakers, ready to compare on the headset.**
  - **Why.** Measured over the drops: through a speaker that starts at 200 Hz, the kick falls from about 2 dB under the rest of the music to 17 to 22 dB under it, so the beat nearly disappears. The Quest 3's real speaker response is not published, so 120, 200 and 300 Hz were modelled; how far this applies is a guess until someone listens.
  - **What.** The kick and the bass each get harmonics 2 to 4 of their own low end, and music below 80 Hz is trimmed (`audio/src/speaker.rs`). In the 200 Hz model the kick regains about 9 dB; on full-range headphones it stays within 1 dB. Sample peaks rise by up to 0.14, to 0.90 at most. It uses no look-ahead or buffering, and mixer time goes from 1.7% to 2.1% of real time on this PC.
  - **Off by default.** `adb shell setprop debug.pulsefire.speaker on` / `off` switches it within a second while a song plays, on the built-in speakers only (`all` = every output).
  - **Verified locally:** with it off, three 40 s song renders are byte-identical to those from before. **Verified in CI:** [Android](https://github.com/00-1/pulsefire/actions/runs/50411071635) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50411071511) at c88c851, [workspace](https://github.com/00-1/pulsefire/actions/runs/50410952436) at 8cf2074. The XR sessions run with the stage off.
  - **Untested on a headset:** all of it (pass F2). Nobody has listened to it.
