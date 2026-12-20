# Headset reference

Start with the [first session](OWNER_HEADSET_PASS.md). Use these steps separately as time allows. Keep the IDs for [open questions](headset-checks.md) and log reports.

## 0. Setup (5 min)

1. Download the newest green **Android APK** push on main. Use its `pulsefire-quest-apk` artifact. It holds `pulsefire-debug.apk`, a debug build with `fault-injection`.
   ```
   gh run list -w "Android APK" -b main -e push -s success -L 3
   gh run download <id> -n pulsefire-quest-apk -D pf
   adb install -r pf/pulsefire-debug.apk
   ```
   An update keeps your profile when the signing key matches. Without the repository secret even main builds use a fresh key each run. If you see `INSTALL_FAILED_UPDATE_INCOMPATIBLE`, **uninstalling erases scores and calibration**. Compare the certificate digests in the two runs’ **Inspect APK** steps and see [Updating](../README.md#install) before deciding whether to switch keys.

   Note whether the library tile shows the icon (a white gem in a cyan/amber ring), and whether the same picture shows on black while the app loads.
2. Start one log capture for the whole session and leave it running:
   ```
   adb logcat -T 1 -s pulsefire > pf-session.log
   ```
   Everything below that says "logcat" means this file. Send the whole file at the end; it is small. `tools/headset_log.py pf-session.log` (any Python 3, no packages) summarises it: one row per song you played, with refresh, GPU and latency, then every logcat check below as PASS, FAIL, LOOK or NOT SEEN. The lines that matter are `perf ...` (once a second, always on), `audio state ...` (every few seconds), `recentred`, `session state`, `audio route`, `fatal:`.
3. Note which audio outputs you have: built-in speakers, USB-C headphones, Bluetooth headphones. Block B uses each one you have.

## A. First launch and responsiveness

Decides: whether 120 Hz becomes the default, whether the frame thread or the audio clock needs work, and whether the hit-sound timing jitter fix is worth doing.

1. **Cold start.** Launch facing away from your room's usual forward. The title (STAND / SIT on a first launch) should face you. Note anything wrong with orientation, scale, colours or audio pitch.
   Check both eyes render and capture `renderer: colour … depth … msaa 4x` here and during the foveation A/B in step 5.
   Logcat: `swapchain ready in N ms`, `thread N app main: SUCCESS`, `thread N renderer main: SUCCESS`, `foveation on` (or `foveation:` with a fallback), `audio route: device N type T -> builtin`, `recentred: yaw`.
2. **CALIBRATE** from the title (the first launch's guide has only its clicks), on the built-in speakers. Does the intro demo read without words: a square lit on the beat, then a trigger pip just after? Note the AVG and HITS it shows.
3. **TUTORIAL**, all stages. Notes:
   - Step 1: are both faint laser sights visible while the big SHOOT target waits, and are they enough to aim with?
   - Is the stage pacing right, and do the 75% / 60% pass rules feel fair?
   - Wrong-hand demo: is the ghost shot 0.45 s before the hit readable, or too late to notice?
   - Is the hold bead clear against its tube?
4. **SETTINGS > SYSTEM > PERFORMANCE HUD ON.** Play one Normal song at the default 90 Hz. Then set REFRESH 120 and play the same song again.
   - Include `requesting display refresh`, `display refresh changed` and `display refresh rate now` lines (the last only appears if the display ran at that rate already). Use the latest reported rate for each song. The HUD Hz predicts app cadence and can differ from the display rate.
   - Send both songs' `perf` lines (frame/cpu/gpu p50/p99, missed, edge->display, `edge->sync`, `cb p99/max/over`).
   - Also send the `perf song` line each run ends with. It covers the whole run's live play, not 5 s: `late` frames came over 1.5 display periods after the one before, `dropped` counts the periods they skipped, and `worst1%` is the mean of the slowest 1 % of frames (frame interval, CPU, GPU), next to p50, p99 and max. At 90 Hz a GPU `worst1%` above about 11 ms means the song's heaviest moments miss frames. When the runtime has XR_META_performance_metrics, the line ends with `comp dropped samples N rise R sum S`: the compositor's own dropped-frame counter, read once a second in live play. If the counter is a running total, `rise` is the run's count; if it counts per second, `sum` is. Whichever is near `dropped` tells which; say if neither is. `tools/headset_log.py pf-session.log` puts these lines in a "Whole runs" table and checks them: over 0.1 % dropped periods fails A4; a GPU p99 over budget fails A5, and a slowest 1 % over budget is a LOOK.
   - The HUD now has a frame-time graph on top: one bar per frame for the last 40 frames, newest on the right. The line is one display period; blue bars were on time, orange ones dropped one period, red ones more. The pale mark on each bar is its GPU time: a red bar with a low mark is the CPU or the runtime, a mark near the line is the GPU. `adb shell setprop debug.pulsefire.perfhud on` (then restart) shows the HUD and graph without SETTINGS. Say where in the song the red bars came.
   - Did 120 feel smoother or more responsive? Did anything stutter?
   - Watch `cb` while the song starts, while a song-select preview wraps, and during dense bursts. Compare `cb p99/max/over` and xruns in a quiet break and the final drop. Can you still hear timed hits over the lead?
   - **Cold launch.** Include `meshes:`, `warm-up draw` and the first `launch draw` and `perf` lines in the log. Does the title freeze briefly as it appears?
   - Also send the `perfmeta` lines next to them. These are the runtime's own numbers: app mtp, app cpu/gpu, comp dropped and spacewarp. Also send one `VrApi` line (`adb logcat -s VrApi`); `Lat=-1` there means Phase Sync is on.
   - `edge clamp N` should not appear in the `perf` line. If it does, the runtime's trigger timestamps are unreliable; say how often.
   - `grows` in the `audio state` line should stay 0. If it rises, note when you heard clicks, and whether they stopped after the `audio xruns ...: buffer A -> B` warning.
   - **Earlier trigger (PULL).** Play a song with SETTINGS > INPUT > PULL on AUTO. Logcat prints `fire point 20%: N ms before the runtime's, which is at M% or less` every 16 valid paired trigger presses per hand. N estimates the difference between crossing times. Both crossings can reach the game in the same frame. The log compares triggers even when FIRE is GRIP. Then set 20% (or 35%), run CALIBRATE again (an earlier fire point moves your timing) and play the same song. Do shots feel quicker? Any shots you did not mean, or holds that break? Try the same with FIRE on GRIP.
   - **Faster trigger A/B.** `adb shell setprop debug.pulsefire.input poll4`, restart the app and play the same song, tapping at no particular rhythm for a while. Send the `input poll 4 ms: ...`, `perf` and `audio state` lines. Compare cumulative SFX waits, timeouts (included in drops) and maximum retry time in ns across fresh runs. Keep refresh fixed. Compare edge->sync p50 and p99, edge corrections and missed frames with polling off. Send the last cumulative presses and polls arrays per run. Empty poll bins mean no coverage. Repeat with poll2 if coverage is narrow. Do shots click sooner, and does everything else (holds, menus, haptics) still behave? Reset with `setprop debug.pulsefire.input off` and restart.
5. **Before the A/B tests below**, run `adb shell setprop debug.pulsefire.quality 0` and restart. Otherwise a struggling GPU makes the game [lower its picture](GAME_DESIGN.md#holding-the-frame-rate) and the runs no longer compare. When done: `setprop debug.pulsefire.quality auto` and restart.
   - **Foveation A/B.** `adb shell setprop debug.oculus.foveation.level 0`, then restart the app and play the same song once more. Send that `perf` line. Did the default run (fov 2) look blurred at the arena edges or on the HUD? Afterwards reboot the headset (this clears `debug.` properties) so the rest of the session runs the default foveation.
   - **What the GPU spends** (four short runs). Play Ember Relay once as installed. Then `adb shell setprop debug.pulsefire.skip land`, restart the app and play it again; then the same with `sky`, then with `glow`. Each leaves that part out: the land and what moves on it, the sky with its weather, or everything that adds light. Send the log: each run's GPU p50/p99 less the first is what that part costs. Then `setprop debug.pulsefire.skip off` and restart. (The log says `picture without: ...` at the start.)
   - **Sharpness A/B.** `adb shell setprop debug.pulsefire.scale 123`, restart the app and play Ember Relay again. This renders about the panel's own resolution (about 50% more pixels than the default). Are the menu text and far targets clearly sharper? Send the GPU p50/p99 and missed frames. If p99 stays under 8.5 ms at 90 Hz, it can become the default. Reset with `setprop debug.pulsefire.scale off` and restart.
6. **Feel of a hit.** In one song, shoot only on beats you are sure of. Do shot sound, haptic and flash feel instant and tight together, or does the sound feel loose or late? (This, with the `edge->sync` spread from step 4, decides the "hit sound onset jitter" line.)

Closes: Quest device check, Quest profiling, thread settings, perf 90/120, `cb` check, foveation A/B, tutorial step 1, tutorial follow-ups, hit sound onset jitter (data).

## B. Audio and calibration

Keep logging. Calibrate speakers (A2) and play one full song. The first output on a fresh profile gets no NEW AUDIO prompt.

Try USB-C, then Bluetooth if available. Start each test on speakers.

1. **Before calibrating headphones**, connect them mid-song. Expect a pause. A new output should show NEW AUDIO, its name and CALIBRATE. **CALIBRATE ends the run.** Choose QUIT, then BACK to the title.
   - Before changing offsets, switch to speakers and back. Relaunch on headphones. Does NEW AUDIO appear both times?
2. **SETTINGS > AUDIO > CALIBRATE.** Check the output name or NEW AUDIO. At CHECK, note AVG and HITS before adjusting. At CALIBRATED, record INPUT and VISUAL. DONE should return to AUDIO.
3. **Play a full song per output.** On Bluetooth, do rings close on the beat you hear? Expect positive INPUT and usually negative VISUAL. Report any rejected calibration (limit ±250 ms).
4. **Start another song.** Disconnect headphones, then reconnect. Expect a pause. Known outputs should restore their offsets without NEW AUDIO. Press RESUME.
5. **Disconnect again**, press Home immediately and reopen. Does sound return?
6. **USB-C DAC only.** Unplug and reconnect repeatedly during play. Does the song pause and recover each time?
7. **If recovery fails on any output**, look for AUDIO LOST then NO AUDIO. Does RETRY restore sound?

## C. Play feel and the judge (15 min)

Decides: the open tuning calls (Expert pip radius, TUBE_RADIUS 0.30 m, HOLD_ONSET_MS 200, assist reach, Easy lean) and HUD placement.

1. **SETTINGS > SYSTEM > JUDGE OVERLAY ON.** Play a Normal song, then an Expert song.
   - Do the rings around targets match where shots count, and do near misses land just outside them?
   - Is the strip under the life bar readable? Can you see early and late presses against the note bars? (Option if too small: double its height, or move it beside the score.)
   - How small do Expert burst pips feel? (The steady-human bot misses 3-5% of them. Keep, or enlarge?)
2. **Holds.** Play a Hard chart with fast moving holds (Copper Circuit, Undertow or Parallax Engine Hard).
   - Start following a bead slightly late: the hold should survive. Track exactly: should feel forgiving.
   - Too loose? Then HOLD_ONSET_MS goes to 150 or TUBE_RADIUS shrinks. Holds breaking when you think you were on? Then HOLD_ONSET goes to 250.
   - While holding, your sight bends onto the bead. Does that hide whether you are really on the tube?
   - Does the beam flash on each eighth?
3. **Offset stress.** SETTINGS INPUT OFFSET +80 ms, REFRESH 120. Play a hold-heavy Hard chart and aim off a hold on purpose: it must break. Pause twice quickly after RESUME: both times the song should restart from the same beat. Set the offset back.
4. **AIM ASSIST ON**, Normal song, aim loosely.
   - Does it feel helpful without being auto-aim?
   - A late shot right on a target must take that target, never the next one.
   - Can you still hit a mine you aim near?
   - Are the results `- ASSIST` and the song-select `AA` mark clear?
   - Turn it off again.
5. **HUD.** Glance between the targets (7 m) and the combo/life bar (now about 3.2 m standing, 2 m seated). Is the refocus comfortable? Is the combo readable mid-song, or too low (score about -17°, life about -24°)?
6. **Juice**, during any song:
   - Perfect / Great / Good: do the three rings, shard counts and sounds read as different grades? (Great has one ring and a falling blip; Good is quieter. Left-hand clicks are slightly lower.)
   - Are the floating PERFECT/GREAT/MISS marks helpful at 2 notes/s, or noise?
   - Are the shell wobble and the 25 mm blaster recoil visible but not distracting? Are the haptic strengths right? Haptics are now PCM one-shots on Touch Plus (logcat `haptic pcm rate`): shots a short tick, hits a thump, mines a low thud. For an A/B, `adb shell setprop debug.pulsefire.haptics buzz` and restart (the old amplitude buzz); `setprop debug.pulsefire.haptics off` to reset. Say which feels tighter. Report any `switching to buzz` warning with the hand and whether feedback continued. If logcat shows `haptic pcm L partial` or `haptic pcm R partial`, capture the line and the startup rates. Each line totals requested and accepted samples for partial writes on that hand over the last reporting interval.
   - At combos 25 and 50, can you still hear the accent (6 dB under the hit)?
7. **Targets and arena.**
   - Do far-out targets read against the darkest arenas, and does the brighten in the last 0.5 s with the closing ring help timing?
   - Is a mine (dark spike in a purple X, no ring) clearly "do not shoot" next to lavender Pulse targets?
   - In First Light, the lit stones flash on every kick in a drop and the land goes calm in a break. Is tempo still readable in the break?
   - **Places.** Each song flies through its own land (see C16). SONG SELECT shows each one behind the menu as you step through. In which songs is a target hard to pick out against it? Is any sky too bright, or does it show bands?
   - **Glow.** Do halos help you see what to shoot? Is the muzzle flash too bright near your hands?
8. **Count-in.** Pause and RESUME mid-song. Are the 4 clicks and the 4-3-2-1 ring clear, without hiding the first targets?
9. **Fail on purpose** (Expert, don't shoot). Targets and tubes should shrink away in 0.8 s while the music sweeps down. Results show FAILED. Try opening the system menu during the sweep and waiting several seconds. Results and their music should wait until about 0.3 s after focus returns.
10. **Easy lean.** Play an Easy song with DOMINANT HAND RIGHT, then LEFT. Targets sit 6° toward that side. Noticeable? Helpful? (Options: 12°, or off.)
11. **Chart patterns.** Play Ember Relay on Normal, then Hard, then Static Bloom on Expert.
   - When the hook comes back, do the targets feel like the same pattern? Every other four bars is its mirror image: good, or confusing?
   - Do targets rise and fall with the tune?
   - Is Hard or Expert too dense?
12. **Modifiers.** SONG SELECT > MOD cycles MIRROR / FADE / 1 LIFE (c8fd933). Play one song you know on Normal with FADE, then 1 LIFE.
   - FADE: notes shrink away before their beat. Fun, or too early? (Shown until 40% of the approach, gone at 72%: `modifier::fade_visibility`.)
   - 1 LIFE: one miss ends the run. Clear why it ended?
   - Are the chip and the three medal icons beside the stars understandable without words?
13. **Light show.** Play Ember Relay on Normal and keep the combo past 60, then miss a few on purpose.
   - Do the build, the dark beat and the drop feel like the music? Is the dark beat too much?
   - Do you notice the beams lighting as the multiplier rises and going out when you lose it?
   - Do beams or the floor wave ever distract from targets? Any discomfort from the slow swing?
14. **Voxel look.** Play Ember Relay, then Night Courier on Normal.
   - Do targets bursting into blocks feel good, and can you still see the next target through the blocks?
   - Do the drifting motes, rain and swarms make it feel like moving? Any discomfort, or anything that looks like a target?
   - Do the block guns look right up close, or do their edges shimmer?
   - Are targets still plainly round, and mines plainly not?
15. **Menus and TOUR for one hand.** Look through the title, SETTINGS and a song's results.
   - Does the stone rim look solid, or do its small blocks shimmer when you move your head?
   - Is the small text as easy to read as it should be on the patched background?
   - Do buttons visibly rise under the pointer and sink on the press?
   - TITLE > TOUR > 1 HAND, then play the first two songs. Does the other hand stay out of it?
16. **The ride.** Play First Light, then Night Courier and Second Wind, on Normal, standing. This is the biggest change to the look so far, so do it early.
   - **Comfort first.** You stand on a platform about 8 m above a valley that passes below. Any dizziness, or unease about the height? If so: does SETTINGS > COMFORT > REDUCE MOTION fix it, and is it the height or the speed? (The speed is `RIDE_M_PER_BEAT`, the height `FLOOR`, both in `quest/src/terrain.rs`.)
   - Does it feel like flying through a place? Too slow, too fast?
   - Can you always see the low targets coming, well before their ring closes?
   - Do far blocks shimmer or crawl when you move your head?
   - Can you feel the tempo from the lit rows on the ground? (SETTINGS > BEAT LINES turns them off.)
   - Does the platform's edge feel safe, and does it line up with your real floor?
   - **Dots.** Land, sky and fog are shaded with a pattern of dots, fixed to the world. Do they sit still and look the same to both eyes, or do they crawl or sparkle when you move your head? Are they too coarse, or too fine to see? (Sizes: `surface_dots` and `sky_dots` in `quest/shaders/dither.glsl`.)
   - **Gates.** Every eight bars you pass under a gate, on a downbeat. Exciting, or do you want to duck? Too often? (`FIELD_SKY` in `quest/src/terrain/structures.rs` is its height.)
   - Do the towers, ruins and loose stones make any target harder to pick out?
17. **Drops and weather.** Play Ember Relay, then Moth Parade on Normal, then look at Salt Radio in SONG SELECT.
   - You can see a drop's lit land coming for about 70 m. Does riding into it on the downbeat feel good, or does seeing it early spoil the surprise?
   - Do its lights ever hide a target, above all the lit tree tops at the sides?
   - Do the clouds and northern lights look right overhead, or do they show bands, shimmer or distract? Is their drift comfortable?
18. **Walls and beams.** Make room to lean and crouch. Play Ember Relay on Normal, then Copper Circuit on Hard, standing; then one Easy song with SETTINGS > COMFORT > SEATED on.
   - Do you know which way to go without being told? Is the arrow needed, or is the lit edge enough?
   - Is 18 cm the right amount to lean and to duck (12 cm seated)? Did one ever count as a hit when you felt clear, or the other way round? (`LEAN_M`, `LEAN_SEATED_M`, `DUCK_M` in `core/src/obstacle.rs`.)
   - Are there too many? On Hard about one every 16 beats, and most are beams. Do your legs agree? (`spacing_beats`; OBSTACLES > LOW halves them.)
   - Can you keep shooting while you dodge, and does one ever hide a target you need?
   - Is it comfortable as it passes? It should break up about 1 m ahead and never fill your view.
   - Hit one on purpose: is it clear what it cost, without being harsh?
19. **Nearly failing.** NO FAIL off, any song on Normal: hit a few targets, then stop shooting.
   - Does the music closing in tell you that you are about to fail, without looking at the life bar? Is it too much, or too late?
   - Is the heartbeat in both hands plain, or lost between hits? Does it ever feel like a hit?
   - At the fail: is the sinking buzz with the long rumble fair, or harsh?
   - Fail nearly, then recover: is the rising chime clear?
   - Twins, holds: does a twin's first half breaking at once still make you hit the second? Does the end of a hold feel finished?
20. **Enemies.** Play the tutorial's TOUGH stage, then a Hard song to its last drop.
   - Can you tell left, right and either-hand targets apart at a glance now that they are creatures? Name any species or song that is hard to read.
   - Armoured ones take two or three hits on the beat: do you see how many are left? Does a second hit come too soon for one hand?
   - Splitters break into smaller ones beside them: do you see in time where those go?
   - Shielded ones are hit from the open side: is the weak spot clear, and big enough?
   - The boss on the last drop: does it feel like a fight, or get in the way? Targets fly out of it: do you lose sight of any? Is the kill (60% of its targets) satisfying?

Closes: voxel look, light show, run modifiers, chart patterns, judge overlay, Expert pips, Hard holds/HOLD_ONSET, fast hold tracking, offset +80/refresh 120, assist (both lines), HUD depth, HUD height, worker 3 §8 pass, juice pass, target glow and mines, arena pulse, count-in, fail fade, Easy lane bias.

## D. Menus, song select and results (10 min)

1. **Menus overall.**
   - Is the 5×7 text readable at 2.3 m? Are the panel height and distance right?
   - Buttons now lead with icons. Does any icon mislead (heart = no-fail, brackets = section, robot = autoplay, film = replay, chain = longest combo)? Are the small difficulty bars readable?
   - Is there pointer jitter? Are the hover/select haptics right?
   - Only one laser shows, from the right hand. Pull the left trigger: it moves there. Does DOMINANT HAND LEFT move it at once?
2. **SETTINGS tabs** (INPUT / VISUAL / COMFORT / AUDIO). Are the tabs easy to point at? Is each row where you expect it?
3. **Song select carousel.**
   - Do the narrow `<` / `>` cards read as the neighbouring songs (accent swatch, gold `*n` stars or red `@n` needed)?
   - Do the notes/s numbers above the difficulty chips match how hard each chart feels?
4. **AUTO** (beside BACK) on any chart.
   - Do the ghost hands look like a player?
   - Are the lane rings and A-G / 1-4 labels readable but out of the way? Is the metronome audible?
   - A trigger or the menu button should stop it, and nothing should be recorded.
   - **If any auto chart reads badly, name it by `bar.beat` and cell.** That unblocks the first hand-authored chart.
   - Keep AUTO visible, or hide it behind a setting?
5. **Results.**
   - Does the grade slam in on the outro's next downbeat, then kick on each beat? Too late or too busy?
   - Is the early/late histogram readable?
   - Is the muffled drop loop pleasant, or should it be quieter or a dedicated outro?
6. **REPLAY** of a saved best.
   - Do the ghost blasters follow smoothly? Is the REPLAY marker readable?
   - Is the grey gaze ring useful, or noise?
   - Pause mid-song, resume, and finish with a new best, then watch it: hits after the resume should match the results.
   - An old v4 best should still play (logcat `replay rules resolved`). `RulesUnresolved` is acceptable before release.
7. **Practice.**
   - **SECTION** (e.g. DROP 1) **> LOOP** for 3+ passes, once at TEMPO X0.75. Does the one-beat fade before the wrap sound right? Is one bar of count-in enough? Are the `LOOP n` marker and the dim % under the SECTION chip readable, and does the % turn gold only on a new best?
   - Pull the trigger just before a wrap: one click and one stray clink, and no stray counted in the new pass.
   - Do it once on an Expert drop with the PERFORMANCE HUD on: logcat `section wrap N: play rebuilt in X us`.
   - How long does the loading ring show for X0.75, and does the slowed song sound right?
8. **PAUSE panel.** It is now higher, about 3° below eye level. Is it comfortable to point at?
9. **TOUR** (title > TOUR, opens once its four songs are unlocked). Clear a song and press NEXT, then fail one on purpose. Does the next song start without a hitch? Is the totals screen clear? Is about 10 minutes the right length, and is one try per song fair?
10. **Song progress.** During a song, is the thin line under the life bar readable at a glance, or too thin?
11. **Finish moment.** Clear any song. Within half a second of the last note CLEAR (or FULL COMBO / ALL PERFECT) should appear above the score with light columns and shards, then results after about 2 s. Is it satisfying, too much, or too short? Try once with REDUCE MOTION (word and steady columns only).
12. **DAILY** (title, beside TOUR). It should open song select on one song with a modifier set and a lit calendar mark by the counter. Clear it plainly: results show `+ DAILY X1` and the title a gold tick. Next day the song should differ and the streak should still show. Does the day change at your local midnight? Are the two half-width title buttons easy to point at?

Closes: menus pass, settings tabs, carousel, results/song select pass, AUTO, chart preview, results grade timing, replays pass, gaze ring, v4 replay, section loop (three lines), tempo X0.75, section wrap cost, pause panel height, first authored chart (input).
13. **Best pace.** Clear a song, then RETRY it. Points ahead of (green +) or behind (orange -) that best show right of the score, gold once the best is beaten; results show the final difference. Is it motivating or distracting, and is it big enough? Send the logcat `best pace: ready in N ms` line.

14. **Results by section.** Play a song and miss a stretch on purpose. Results show the song as a strip of blocks with the weakest underlined, and a loop button naming it. Is the strip understood without words? Does one press take you to the right place?
15. **Aim.** Play a Normal song. Results show two small discs left of the grade, left hand above right: lit squares are where your shots passed the target, the white dot is the average. Is that understood without words? Then SETTINGS > INPUT > AIM ANGLE: raise and lower it and watch the pointer. Does some value let you point where you expect without bending the wrist, and is ±30 in steps of 1 right? Play again: the dot should sit nearer the middle. The log's `run end` line has the averages (`aim_l`, `aim_r`).

16. **RECORDS** (title, bottom left). Every song and difficulty with its best grade; gold is a full combo. Are the cells easy to point at (0.165 x 0.06 m)? A press should open that chart.
17. **1 HAND** (song select, MOD chip). Set DOMINANT HAND, choose 1 HAND and put the other controller down. Play Normal, then Hard. Is every target comfortably reachable, and is it still fun, or too sparse or too fast? Does a song play through with the second controller asleep?
18. **REWARDS** (title, right). Is it clear without words what each locked row asks for? Point at locked rows: does the target beside the panel show the shell and tracer well, and is the arena change on pointing pleasant or startling? Put on another tracer, shell and arena, play a song, and check that they changed. Are the rows (0.33 x 0.07 m) easy to point at? Title > RECORDS should show the time played beside the clock.
19. **ENDLESS** (title > TOUR > `<`, the last page). Drops of your unlocked songs back to back on one life bar, harder every three. Start on Normal and play until it ends. Does each change of song feel like a clean cut on the beat or a jolt (arena and music change at once)? Is the count-in long enough to find the first target? Are three drops per step right? Any hitch at a change? Turn 30 degrees and long-press Meta in mid-drop: the next drop should face you, with the score kept. Send the `perf` lines around `endless drop cleared`.
20. **PLAYERS** (title, bottom right). Pick an unused card for this disposable player: the game should start as if new, with its own CALIBRATE and TUTORIAL. Clear a chart as both players: song select shows a crown with the score to beat at the top left. Quit the app and open it again: the last player is still chosen, and the first player's progress is intact. Are a number and a colour enough to tell players apart? Does the arena face whoever has just put the headset on? Then play a chart whose crown the other player holds: the points beside the score race their run, underlined in their colour. Last, hold the bin under that disposable card until it fills: that slot is empty again and the first is untouched. Is 1.5 s long enough not to happen by accident?
21. **SETTINGS.** Step through the four tabs. Does each icon fit its row, and can you see the thin strip under each value (level, choice or colours)? Name any icon that misleads.
22. **Next step on the results.** Fail a Hard song on purpose: a NORMAL button should start the same song at once. Earn an A at full speed with No-Fail off. If the next difficulty is unlocked and uncleared, expect its button unless you unlocked a new song. After a run that opens a song, NEW goes to its card. Is it the step you would have wanted, and are the word-less RETRY and REPLAY icons clear when all five buttons show?

## E. Recentre, lifecycle and fire modes (10 min)

1. **Recentre.**
   - Mid-menu, long-press Meta: menus come back straight ahead (logcat `reference space ... changes`, then `recentred`). Do the same on song select and on the pause panel.
   - Take the headset off mid-menu, turn 90°, and put it back on: the menu should face you.
   - Long-press Meta while covering the cameras for a second: the menu should face you once tracking is back, never the old direction.
   - Start TUTORIAL, turn 90°, and shoot SHOOT: the lessons should come from where you face.
   - Switch SEATED on while looking sideways: the menu and arena should face you.
2. **AUTO RECENTRE** (COMFORT) ON.
   - On song select, turn 60° and START: the arena should face you, with no panel jump.
   - START, then press menu at once: RESUME should re-face you. RESTART and RETRY must not turn the arena.
   - **Decide:** default ON? Should RESTART from pause re-face too?
3. **Lifecycle**, during a song.
   - Press Home and return. Open the system menu with the trigger held, then close it. Take the headset off for 10 s and put it back on.
   - Each time the game should be on the pause menu, never auto-resumed, with no shot fired.
   - After Home, logcat should show `audio closed while the session is stopped`, and on return `audio back with the session: reopening on a worker`. How long is the sound away after RESUME, if at all?
   - Headset off (2608815): logcat should show `user presence events: true` at start and `user present: false` within a second of lifting the headset; the song should pause at once (not after the sleep timer), and the song select preview should stop. Back on: `user present: true`, still paused. If no `user present` line ever appears, the runtime does not send the event (a Quest 3S bug is reported on Meta's feedback portal) and only the session-state pause applies.
   - **Controller loss.** Mid-song, pull the battery from a controller you are shooting with: within about a second the song should pause and show `LEFT LOST` or `RIGHT LOST` (logcat `controller lost mid-song`). Put the battery back: the words go, and RESUME plays on. It must never pause while both controllers work, for example with a hand behind your back.
   - Press menu during the 4-3-2-1 at the start of a song, then RESUME (ece6d2b): the four clicks should replay and lead straight into the music, with no silent beats.
   - Fail a song and press menu while the music sinks: nothing should happen, and Results should follow.
   - Pause mid-hold and cycle focus: only the menu pointer should show while paused, and the sight lock should return on resume.
   - Open and close the system overlay on Results: the outro should return.
   - In mid-song run `adb shell input keyevent 62`, then `adb shell input keyevent 4`, and play on for 15 s: no "not responding" message and the game keeps running (7c17388). After closing an overlay, shots should still be sharp ticks, with no `switching to buzz` in logcat.
4. **Teardown.** Quit from the title and relaunch. Press Home mid-song and reopen from the library a few times. Logcat should have no `fatal:`, `VK_ERROR` or validation lines.
   - Injected faults:
     ```
     adb shell am force-stop uk.home.pulsefire
     adb shell setprop debug.pulsefire.fail swapchain
     ```
     Then launch. Expect one `fatal: injected swapchain failure`, then `pulsefire exited`, with no hang.
   - Repeat with `submit` in place of `swapchain`.
   - Then `adb shell setprop debug.pulsefire.fail off` and force-stop.
5. **FIRE modes** (INPUT).
   - **GRIP:** a squeeze fires and holds, and the trigger does nothing.
   - **BOTH:** either button fires. The second button pressed during a hold fires nothing, and a hold ends only when both are up. Resting fingers on the grip must not fire.
   - In BOTH, lose and regain controller tracking during a grip hold: no phantom shot and no early break.
   - Is the grip edge crisp or mushy?

Closes: recentre (four lines), recentre on start (two lines plus the restart line), lifecycle, Astra's pause-focus and overlay checks, Vulkan teardown, fault injection, FIRE modes.

## F. Listening and colour (10 min, can be done separately)

1. **Music.**
   - Play First Light, then Parallax Engine, then a song-select preview loop. Are they equally loud? Is the overall level too quiet on the Quest speakers?
   - Note any mix, level or timbre problems in any song. (The CI `sim-out` artifact has WAVs for listening off-headset.)
   - Listen through several preview repeats for clicks or a cut-off echo at the wrap.
   - The five new songs need 14 to 22 stars in a normal profile. Until then, listen to the full-length `.wav` files in the CI `sim-out` artifact. Does Moth Parade swing, does Second Wind's jump from 105 to 140 BPM feel exciting or jarring, and is Night Courier (174 BPM) readable? Does Tin Carousel sound like a merry-go-round in threes, and do its triplets feel natural to shoot?
   - **Openings and build-ups.** Every song now opens on its own figure and builds to the drop with its own snare roll; the kick and bass stop for the last beat. Can you tell the songs apart from their first bars? Does the gap before a drop make it hit harder, or does it sound like a fault?
   - **Verses and breaks.** Every song now has its own tune in its verses and its own plucked figure in its breaks. Does any tune sound wrong, dull or too close to the drop's? Name the song. Are the long holds in verses a welcome rest, or do they drag?
   - **Soundscapes.** Wait on the title, flip through song select, pause a song, and listen in an intro and a break. Can you hear each song's world (wind, fire, rain, sea and so on) without it bothering you? Is any of them annoying, too loud, or just noise? Does it get in the way of the first notes after a break?
   - **The multiplier in the music.** Build a combo to x8 in a drop, then break it on purpose. Do you hear the song fill out at x2, x4 and x8 and thin out again? Do the extra notes make you want to shoot something that is not there? Off the headset: the CI artifact `multiplier-layers`.
2. **Hits against the music.**
   - In a drop, do hits get lost (then raise them) or poke out (then lower Perfect 2 dB)?
   - Does the low Miss sweep read as a miss?
   - **Speaker bass A/B.** On the built-in speakers, play a drop and switch while it plays (each takes effect within a second):
     `adb shell setprop debug.pulsefire.speaker on`, then `... speaker off`. Logcat says `speaker stage: true` / `false`.
     Is the kick easier to hear with it on? Does anything crackle, buzz or sound hollow, on or off? Which do you prefer?
   - These answers settle the §8 lines: SFX high-pass, tail lengths, Miss sweep, speaker EQ.
3. **Colour.**
   - Does each song's arena read as distinct, and do the hand-coloured targets stay the brightest thing?
   - Try HAND COLOURS BLU/YEL, MAG/GRN and MONO, with a colourblind player if possible.
   - Check ARENA DUSK/AURORA/MIDNIGHT/PURE and SHELL HALO/PRISM. Does PRISM read as a target?
4. **Comfort.**
   - From a chair, can you reach the whole SEATED grid?
   - Is NOTE SPEED readable from x0.80 to x1.30? Is REDUCE MOTION calm enough?
   - Is the early/late ms readout well placed?
   - Do AUDIO > HITS 0-100 and BEAT LINES OFF work?

Closes: listening pass, level match, §8 audibility, Miss vs §8, speaker route EQ, §8 leftovers (SFX bus), preview wrap, colour pass, cosmetics, comfort pass.

## What to send back

- `pf-session.log`.
- Short notes per block. "fine" is a useful answer; a bad spot is most useful with the song, difficulty and `bar.beat`.
- The decisions, even one word each:
  - 120 Hz default?
  - AUTO RECENTRE default?
  - Keep AUTO visible?
  - HUD distance?
  - Expert pip size?
  - Hold looseness?
  - Easy lean?
  - Hits louder or quieter?
  - Which auto chart reads worst?

Off-headset owner calls that are still open: CI setup-gradle v5 vs v6 terms; records keyed by (song, difficulty) vs chart hash (decide before release).
