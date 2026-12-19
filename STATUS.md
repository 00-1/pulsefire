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
- 2026-12-19 · Claude worker 1 (lw1): **every song has its own verses and breaks.**
  - **Before.** Only the drops had a tune of their own. Verses, builds and breaks came from one template, so all 12 songs shared the same plucked rhythm, off-beat bass and rising arpeggio there. No chart had a hold in a verse.
  - **Now** (`tune`, `verse_bass` and `rest` in `audio/src/song.rs`). Each song has a hand-written four-bar verse tune on its lead voice, a verse bass line and a break figure. Builds still share their bass. The tutorial's practice music gets a verse tune too.
  - **Charts changed.** Verse targets follow the tune and some are holds. Most Normal verses are exactly as dense as before. Hard and Expert verses changed more.
  - **Holds are shared out.** They used to go to the first long notes in a song until a cap was reached. With tunes in the verses, most drops would have lost theirs (Lantern Drift Hard: from 9 to 0). Each section now gets a share by its length. Some charts have fewer holds in total than before (Lantern Drift Hard has 4 in drops, 8 in all).
  - **Levels.** All songs are still within 0.3 LU of -15 LUFS, with no change to their trims.
  - **CI** now prints the simulation report in its log, with a new table of targets and holds by section.
  - **Verified in CI** at 86ea141 on the branch: [Android](https://github.com/00-1/pulsefire/actions/runs/50439561349) (host tests, bot gate, soak, screenshots, APK), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50439561318) (all four sessions) and [workspace](https://github.com/00-1/pulsefire/actions/runs/50439565314).
  - **Not checked:** nobody has listened to the new tunes. They were written by rule and checked for chord tones, range and level only (pass F1). Nothing has run on a headset.
  - **Bot gate on three runners** (2daf80a). The same 10 tests now run side by side ([run](https://github.com/00-1/pulsefire/actions/runs/50439997730)).
