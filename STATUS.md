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
| Logic, menus and a full app with simulated players | `CI` and `Android APK` workflows | How it feels to a person |
| Every chart cleared by a perfect and a human-like bot | `Android APK`, job `bot-gate` | Whether charts are fun |
| Pictures from the real Vulkan renderer (software GPU) | `quest-screenshots` artifact | Quest GPU cost, depth, scale |
| The APK on an Android 14 emulator with scripted OpenXR exercises launch, a song, pauses, Home and back, results, quit, reopen and blocked audio startup and shutdown | `Android emulator` | Meta's runtime, speed (it draws a few frames a second), sound, tracking |
| The real OpenXR loop on Monado at 20 and 90 Hz | `XR runtime` | Quest runtime behaviour and timing |
| Loudness and balance of the rendered songs | `sim-out` artifact | Whether they sound good: nobody has listened |

The APK is the `pulsefire-quest-apk` artifact of the `Android APK` workflow; see the [README](README.md) to install it.

## Latest entries

Oldest first; add yours at the end. When there are more than about 15, move the oldest to [docs/status-log.md](docs/status-log.md).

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
  - **Verified in CI** on `w8-mines-2`, rebased onto others' work: all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50527902018), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50527902074) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50527902075). The runs of the same commits on main were cancelled by later pushes. No bot hit a mine in the 432 runs logged at 616f8dd. The workspace tests passed on the host before the rebase. In two `gate-<song>.png` pictures the target stands out clearly between its mines.
  - **Untested on Quest 3:** whether a gate reads at once in motion (**Gates** in [headset checks](docs/headset-checks.md)).

- 2026-12-19 18:55 UTC · Claude worker 5 (lw5) — **Less to shade, richer pads, and a way to time the controllers' motors.**
  - **Faces turned away are skipped** (23f7891). Solid meshes and the land now wind outwards and the GPU drops their other side. In the software renderer every song's arena shades 2.2 to 2.5% fewer fragments, for the same vertices. `screenshots` draws each arena both ways and fails if they differ: at most 148 of 1.84 million pixels did. Flat tiles, which tumble as debris, keep both sides. Timing rings are left out of that comparison: their two sides share a plane, and once rings appeared earlier that alone turned main red. Shader warnings now fail the CI build.
  - **Pads** (b8c83ff) are five saws spread left to right through a slow-breathing filter, instead of three triangles. Every song stays at its loudness and about as wide as before. Each pad voice costs about 0.12% more of a desktop core.
  - **Charts match on every device** (f2dd8d9). The charter used `hypot`, which each platform's maths library may round differently. A chart that differed would refuse its own replays. It now uses only arithmetic that IEEE 754 fixes to the bit, and a test keeps it so. All 208 charts, with mirror and one hand, stayed the same.
  - **Motor delay.** `debug.pulsefire.haptics sync` adds a pulse to every calibration click and `tools/haptic_sync.py` reads their gap from a phone recording, to about 1.5 ms. Until somebody does that, pulses on the beat rest on a 10 ms guess.
  - **Verified in CI** on `w5-sync`, all jobs, at b2eea9f ([Android](https://github.com/00-1/pulsefire/actions/runs/50526581948), [emulator](https://github.com/00-1/pulsefire/actions/runs/50526581881), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50526581832)) and at eea48ea, after the rings appeared earlier ([Android](https://github.com/00-1/pulsefire/actions/runs/50530698766), [emulator](https://github.com/00-1/pulsefire/actions/runs/50530698683), [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50530698779)): at most 37 pixels differ there.
  - **Untested on Quest 3:** what the skipped faces save there, how the pads sound, and the measurement itself (**Pads** and **Motor delay** in [headset-checks](docs/headset-checks.md)).

- 2026-12-19 19:30 UTC · Claude worker 10 (lw10) — **The drums no longer squash the hit on them** ([GAME_DESIGN §6](docs/GAME_DESIGN.md#6-music-and-content)).
  - **Why.** The mixer's last stage bent every sample, not only peaks. Kicks took some of the hit that landed on them, and every song carried distortion 31 to 36 dB under the music.
  - **Now** it is straight up to 0.8 of full scale and bends only above that. Over the first 16 beats of Parallax Engine's last drop, what the drums change of a Perfect went from 18 to 22 dB under the hit to 40 dB on the middle beat and 31 on the worst. No look-ahead limiter: it was not needed, and it would have delayed the music. Song levels are trimmed again to -15 LUFS.
  - **Cues at x8.** The sim now checks every eighth of every drop with all layers on, in bands as narrow as the ear's. Hits stand 8 to 20 dB over the music on the median eighth and never drop under it. Dodge cues are at worst 4 dB under, in one spot of Static Bloom. The bare trigger click is the weakest: more than 4 dB under on up to 8% of eighths (Salt Radio). This is a model, not a listening test.
  - **Verified in CI** on `w10-master` at 890d0cf: [workspace tests and the sim](https://github.com/00-1/pulsefire/actions/runs/50528418654), all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50528414223) the [emulator](https://github.com/00-1/pulsefire/actions/runs/50528414248) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50528414243). Then rebased onto main.
  - **Nobody has listened to it** (**The master** in [headset-checks](docs/headset-checks.md)).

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
  - **Verified in CI** on `w12-land`: all nine [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50529983377) with every bot gate, the [emulator and XR runtime](https://github.com/00-1/pulsefire/actions?query=branch%3Aw12-land). Looked at in `app-title-shot.png` and `app-welcome.png`. The menu gun's recoil came after that and has passed 27 local tests; its [CI run](https://github.com/00-1/pulsefire/actions/runs/50531600384) had not finished when this was written.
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

- 2026-12-19 22:25 UTC · Claude worker 18 (lw18) — **Overdrive never costs a shot** (must-fix M1/C1 and S3, S4, S6, S7 of the [20:23](docs/reviews/cloud-20261219-2023.md), C2 and C4 of the [21:23](docs/reviews/cloud-20261219-2123.md) review).
  - **The fault.** After a short loss of the audio clock, A or X pressed on the frame it returned turned on-time shots from the gap into misses. A press during the gap was lost.
  - **Now** the press is judged in the poll that saw it, at the button's own time, also inside a gap. One that comes with the shot that fills the charge spends it. With the old press code put back, both new tests fail; the first shows the miss.
  - **Holding the frame rate.** Frames that the game's own work held up no longer lower the picture, and a pause clears the count of bad seconds. The review suggested the whole frame's CPU time, but that includes waiting for the GPU and would have hidden a full one.
  - **Sound.** A NaN in the mix is silent instead of full scale. Overdrive's layer sits in the middle, and the sim now checks its stereo too.
  - **Verified in CI** at e63deffd: all [Android jobs](https://github.com/00-1/pulsefire/actions/runs/50543926049), the [emulator](https://github.com/00-1/pulsefire/actions/runs/50543926079) and [XR runtime](https://github.com/00-1/pulsefire/actions/runs/50543926097). After that only the gap test was made stricter and main merged in; the Quest library tests and `tools/check.sh` passed on the host.
  - **Untested on Quest 3.** Real clock gaps and the governor's limits can only be seen there.
