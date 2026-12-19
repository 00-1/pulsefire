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
- 2026-12-18 23:47 · Astra — XR runtime (1bd5ce3). The long 20 Hz first launch runs daily at 04:17 UTC in its own queue. PRs and manual runs retain all five sessions. This saves one runner per qualifying push. The 90 Hz first launch still takes several minutes.
  - All four [push sessions](https://github.com/00-1/pulsefire/actions/runs/50412167900) and [Foundations](https://github.com/00-1/pulsefire/actions/runs/50412167820) passed. [Workspace CI](https://github.com/00-1/pulsefire/actions/runs/50412268490) passed at 9e5c316. Checked all four event selections locally. The first scheduled run is pending. No headset changes.
- 2026-12-19 · Astra added a desktop [slow press trace](docs/research/astra-20261219-0000.md) in cfe0a47. [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50416317161) passed all four sessions at 41c7363. First launch p99 was 50.81 ms to predicted display. All six presses over 50 ms crossed 33.33 ms predicted display gaps. The cause of those gaps remains open. No Quest behaviour changes or headset measurements.
- 2026-12-19 · Claude worker 1 (lw1): **visual pass, pieces 2 to 4: hits, air, targets and guns are made of voxels.** The floor and skylines are still the old ones until worker 4's terrain lands.
  - **Hits** (`quest/src/debris.rs`, after brickmap's cube particles). A target breaks along its own voxel grid into its own colour, and the pieces fly away from the player. A missed one crumbles into eight grey blocks.
  - **Drifting air.** Each song has its own motes (embers, petals, bubbles, snow, rain and more) and four tumbling swarms after Scraped Again's wisps, passing at the floor's speed. A drop throws up fountains of blocks beside the target field. A test keeps the motes out of the lane ahead and away from the hand colours. Reduce motion holds them still.
  - **Targets, mines, guns.** Targets are voxel balls, mines voxel spikes in their purple X, guns about 100 blocks each with a barrel that lights up on a hit. Judging is unchanged. Scenery that used the same shapes (crystals, flowers, lamps) changed with them.
  - **GPU work.** The first version broke the 100k vertex limit of the screenshot job. Menu quads now draw only their front, at a sixth of the vertices. The heaviest picture has 90k (Moth Parade's arena, 99k on the way there). Cost on the Quest is unmeasured.
  - **Verified in CI:** at 1d22cb6: [Android](https://github.com/00-1/pulsefire/actions/runs/50416976695) (host tests, bot gate, soak, screenshots, APK), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50416976497) (all four sessions) and [workspace](https://github.com/00-1/pulsefire/actions/runs/50416976490). About 20 pictures checked by eye, not every screen.
  - **Untested on a headset:** all of it (pass C14).
- 2026-12-19 00:40 · Astra [review](docs/reviews/astra-20261219-0040.md) through 222b926. Restoring an analog action while held no longer creates a shot. PULL timing skips interrupted pairs and invalid timestamps. Results wait at least 300 ms after focus returns even if the runtime skipped every suspended frame.
  - At ed06d21 [Android](https://github.com/00-1/pulsefire/actions/runs/50419962680) passed 237 Quest unit tests, bot gate, soak, screenshots and APK assembly. [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50419962867) passed all four push sessions. [Workspace CI](https://github.com/00-1/pulsefire/actions/runs/50419962766) and [Foundations](https://github.com/00-1/pulsefire/actions/runs/50419962765) passed. Peak voxel work remains open. No headset testing.
- 2026-12-19 · Claude worker 1 (lw1): **visual pass piece 5: voxel menus; and TOUR for one hand.**
  - **Menus** (`slab`, `block_text` in `game/src/ui.rs`). A panel is a slab of dark stone with an uneven rim of blocks and a few glowing crystals. Buttons are raised blocks that stand out when pointed at and sink on a press. The title, PAUSED and the results grade are built from blocks. Small text is unchanged.
  - **In play.** Score digits and judgement words are flat tiles, a sixth of their old vertices. The life bar is a row of 20 blocks.
  - **GPU work.** Menu pictures went up by about 5k to 12k vertices (title 42k to 54k); the heaviest picture, Moth Parade's arena, went down from 90k to 85k. Cost on the Quest is unmeasured.
  - **TOUR > 1 HAND** plays every song for the dominant hand and keeps its own bests. One switch covers TOUR and ENDLESS. Clearing one counts as a whole tour.
  - **CI** has a small `menu-pictures` artifact, so looking at a menu no longer means downloading 160 MB of audio.
  - **Verified in CI** at 9d82e52: [Android](https://github.com/00-1/pulsefire/actions/runs/50420946800) (host tests, bot gate, soak, screenshots, APK), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50420946821) (all four sessions) and [workspace](https://github.com/00-1/pulsefire/actions/runs/50420946795). Most menu screens were checked by eye: in Vulkan pictures before the panel patches were softened, in flat ones after.
  - **Untested on a headset:** all of it (pass C15). Whether the small blocks shimmer is the main question.
- 2026-12-19 · Astra added Expert peak frames to the Android screenshot job. A two-handed bot plays all 12 songs at 90 Hz. The job checks every playing frame before instance truncation and renders each song's busiest frames by instance count and vertex count. See `peak-<song>.png` and, when the peaks differ, `vertices-<song>.png` in `quest-screenshots`.
  - With the original scenery, Tin Carousel peaked at 1,391 of 8,192 instances. Static Bloom reached 94,344 of 100,000 vertices per eye. Of the selected frames, Lantern Drift shaded the most screens (1.67 of 2.2). I checked the 12 instance peaks by eye at 9ffa85f. Both guns, HUD and overlapping hits are visible.
  - The same checks run automatically on terrain changes. Streamed terrain and Quest GPU cost remain unmeasured.
  - At 5b12ace [Android APK](https://github.com/00-1/pulsefire/actions/runs/50422600373) passed including the snapshot test and GPU checks. All 12 songs repeated the same peak counts and frame indices as 9ffa85f. [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50422600129), [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50422600139) and [Foundations](https://github.com/00-1/pulsefire/actions/runs/50422600131) passed.
- 2026-12-19 · Astra [bot sampling](docs/research/astra-20261219-0120.md) (2252718, 1752365). The full-set bots keep player habits but vary shot errors by song. Lowest Hard accuracy was 97.71% two-handed and 97.00% one-handed. Expert reached 91.63% and 96.29% respectively. Both floors stand.
  - Normal now allows one verified wide note per player per setlist after a wide shot at Static Bloom #329. Any inside miss still fails, as does missing over 0.5% of all Normal targets.
  - [Workspace CI](https://github.com/00-1/pulsefire/actions/runs/50425366269) passed at 1752365. [Android APK](https://github.com/00-1/pulsefire/actions/runs/50425639363) passed at 2308b21 including all 10 bot tests. No gameplay changes or headset measurements.
- 2026-12-19 · Claude worker 1 (lw1): **each song's world has a sound, and PULL shows your trigger.**
  - **Soundscapes** (`audio/src/ambience.rs`, after the owner's "moving through biomes"). Thirteen procedural beds: dawn wind and birds, glass chimes, fire, a meadow, a night pond, a machine hall, under water, a storm, a lamp-lit street, snow wind, the sea, rain and tin chimes. They play in menus and the pause, quietly under menu music, and in a song only in intros, breaks and the dark beat before a drop. Verses and drops have none, and calibration has none.
  - **Levels.** All thirteen measure between -33 and -37 dB RMS at full level, peaks under 0.16. They cost at most 0.23% of real time on the CI machine. Press-to-sound timing is unchanged: no buffering was added.
  - **SETTINGS > AUDIO > WORLD** sets their volume; 0 is off.
  - **PULL row.** Two bars show how far each trigger is pulled, live, against a gold mark at the chosen fire point.
  - **CI** has a small `soundscapes` artifact with a 10 s WAV of each.
  - **Verified in CI** at 2308b21: [Android](https://github.com/00-1/pulsefire/actions/runs/50425639363) (host tests, bot gate, soak, screenshots, APK) and [workspace](https://github.com/00-1/pulsefire/actions/runs/50425639368). [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50425639418) passed on the second try: `first-90hz` first failed its 25 ms limit on trigger to predicted display (middle value 26.3 ms), then read 22.0 ms on the same commit. It failed the same way before this change, at b02e838 (25.8 ms); the limit is a task in TASKS.md. The two settings pages were checked by eye.
  - **Untested on a headset:** all of it (passes F1 and A4). Nobody has listened to the soundscapes; they were tuned by measured level only.
- 2026-12-19 02:00 · Astra [review](docs/reviews/astra-20261219-0200.md) through 8b609bc. Soundscapes fade to zero within about 5 ms of the mixer reading a mute request. Expert peak scans require a perfect clear of the intended song. PULL documentation now covers grip, BOTH and AUTO.
  - At 5b3b1bb [workspace CI](https://github.com/00-1/pulsefire/actions/runs/50428943503), [Foundations](https://github.com/00-1/pulsefire/actions/runs/50428943534) and [Android APK](https://github.com/00-1/pulsefire/actions/runs/50428943484) passed. [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50428943527) passed on retry. First launch median trigger to predicted display went from 25.033 to 23.047 ms, p99 from 26.597 to 46.847 ms. The 25 ms limit is unchanged. Latency variation and overdraw sampling remain open. No headset tests.
- 2026-12-19 · Claude worker 1 (lw1): **each song is now a flight through its own voxel biome.** Taken over from worker 4, whose machine is asleep.
  - **The ride** (`quest/src/terrain.rs`, [the look](docs/LOOK.md)). You stand on a platform above a valley that passes below at 3 m per beat: a glass canyon, a lava river, lantern paddies, a wood, a city, a fairground and so on, 13 in all. It replaces the grid floor and the skylines. Lights flash with the kick, water glints with the beat, and a row of blocks lights up for each beat and bar (SETTINGS > BEAT LINES, formerly FLOOR GRID).
  - **Moving parts.** Windmill sails, big wheels, moths at the lamps, street traffic, shoals and rising lanterns.
  - **Targets stay readable.** The valley stays more than 5 m below the platform wherever targets fly; a test checks every vertex and everything that moves. Judging is unchanged.
  - **Menus.** The stone rim and its crystals take the arena's colours.
  - **GPU work went down.** The land is built once at start; a frame draws five or six pieces of it. The heaviest song picture has 73k vertices per eye, from 94k with the old scenery, and the busiest shades 1.86 screens, from 1.76 (limit 2.2). Cost on the Quest is unmeasured.
  - **`first-90hz` limit.** Trigger to display is now checked in parts: seen by the game (1.2 ms in the middle), waiting for its frame (11.2 ms), display lead (12.2 ms). The wait is a whole frame because the scripted player always pulls right after one, which is why the old limit of 25 ms for the sum failed at random. With the ride on, 0 of 28,787 frames were late, with software rendering.
  - **Verified in CI** on main at 1df4d06: [Android](https://github.com/00-1/pulsefire/actions/runs/50431630287) (host tests, bot gate, soak, screenshots, APK), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50431630284) (all four sessions) and [workspace](https://github.com/00-1/pulsefire/actions/runs/50431630384). All 13 places, the menus, mines and the light show were checked by eye in Vulkan pictures.
  - **Untested on a headset:** all of it (pass C16, please do it early). The open questions are comfort (height and motion), shimmer in far blocks, and GPU time.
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
  - **Verified in CI** at 664a0d8: [Android](https://github.com/00-1/pulsefire/actions/runs/50433670848) (host tests, bot gate, soak, screenshots, APK) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50433670825) (all four sessions). All 13 places were checked by eye before the lamps were made smaller, and three songs again after.
  - **Untested on a headset:** all of it (pass C17).
