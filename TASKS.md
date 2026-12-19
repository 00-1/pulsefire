# Tasks

Claim a task by moving it to "In progress" with your name and the time, then push. Questions for the headset go to [docs/headset-checks.md](docs/headset-checks.md), older finished tasks to [docs/tasks-done.md](docs/tasks-done.md).

**Owner: start with [docs/OWNER_HEADSET_PASS.md](docs/OWNER_HEADSET_PASS.md).** Nothing has run on a headset yet, so one session there decides more than any other task here.

## Todo
- [ ] A4 (S, any worker, 07:00 review) — Label each audio buffer resize in `tools/headset_log.py` with the launch and current run or menu/paused context. Test two launches with only one resize. The warning locates the adjustment, while the underrun may have happened earlier.
- [ ] **OWNER PRIORITY: VISUAL PASS: everything on the list is in, so it now waits for passes C14 to C17.** Wait for C16 before changing the ride's speed or height, and for C17 before adding light to drops. If the GPU has no room, the weather is the first thing to drop: level 0 in `scenery::weather` skips its work.
- [ ] After the owner has heard the soundscapes (pass F1; S, any worker): retune the beds that sound like plain noise, or lower the default of WORLD (`Key::range`, `game/src/profile.rs`).
- [ ] After the owner's speaker A/B (pass F2; any worker, S): if it is preferred, make the stage the default on the built-in speakers (`speaker_stage`, `quest/src/audio_route.rs`); if not, remove it. Tune with `cargo run --release -p pulsefire-sim -- speaker`.
- [ ] **Owner, first: one headset session** ([OWNER_HEADSET_PASS](docs/OWNER_HEADSET_PASS.md), blocks A and B), and send `pf-session.log`. It decides 120 Hz, the earlier trigger (PULL, `poll4`), sharpness and Bluetooth calibration.
- [ ] After the owner's `fire point` log line (pass A4, any worker, S): pick the PULL default. Changing it moves a player's timing by a few ms, so either ask for CALIBRATE after a change or shift INPUT OFFSET by the measured lead.
- [ ] Owner on headset (mines, 286ba40): play a Hard song. Is a mine (dark spike in a purple X) plainly "do not shoot", also in Night Courier and Undertow, the purple arenas? If it is too quiet there, raise `mine_rim_glow` or `MINE_THORN_W` in `quest/src/game.rs`.
- [ ] ENDLESS follow-up (S, after the owner has played it): a short flash or sweep over the arena change if the cut feels abrupt.
- [ ] If the GPU turns out to have room (any worker, M): Meta says the highest GPU levels need dynamic resolution (XR_META_recommended_layer_resolution): allocate at the top scale and shrink the viewport when asked. Only after the A/B above.
- [ ] Owner: `/tmp` on the WSL machine is full (3.9 GB in memory, mostly workers' old screenshot folders: `l4shots`, `lw3art`, `lw4art`, `lw5shots` and others). Delete what is not needed. Workers: download CI artifacts under `~/.cache` with `TMPDIR` set there.
- [ ] When the owner sends `pf-session.log` (any worker): run `tools/headset_log.py` on it first and file the FAIL and LOOK lines here. If a log line's wording changes in the Rust source, change its format at the top of the script too (the Foundations CI job fails otherwise).
- [ ] If GPU time on the headset is limited by vertices, not pixels (any worker, M; compare the `gpu` figures with sky and glow on and off, pass A5): pack `Vertex` from 24 bytes to 8 (positions as 16-bit fixed point, normal and cover in one byte). The cubes' shaders share the format.
- [ ] If the `meshes:` log line says more than about 200 ms on the headset (any worker, S): build them on a thread started before the XR session is created.
- [ ] After the owner has heard the songs (pass F1; S, any worker): rewrite any tune, opening or break named as wrong or dull (`tune`, `intro`, `rest` in `audio/src/song.rs`; the tests check the rules for their notes). If the gap before a drop sounds like a fault, drop `hush` in `Song::generate`.
- [ ] Verses as busy as drops (S, any worker, after the owner has played Hard): on Salt Radio Normal and Moth Parade Hard the verse has slightly more targets per second than the drop (see "Charts by section" in the CI log). Lower the salience of a few tune notes if it feels flat.
- [ ] Songs after the thirteenth: RECORDS has twelve rows and little room left, so a fourteenth song needs smaller rows or a second page there. A true 3/4 bar would need a meter in `Song::generate`; 12/8 (`Feel::Triple`) does not.
- [ ] Tour best after a setlist change: bests are keyed by song ids, so adding songs that reorder the unlocks starts the changed tours fresh. Old lines stay in the profile, unseen. Fine before release; avoid reordering after it.
- [ ] New songs need a biome: give each one an id in `catalogue::theme`, then a row in `land`, `plant` and `landmark` and a higher `THEMES` in `quest/src/terrain.rs` (tests check the target field and the vertex count), and a bed in `audio/src/ambience.rs`. S per song.
- [ ] Expert burst pips after the new charter: steady-human bots miss 5-9% of pips but 0-2% of notes on Expert ([bot log](https://github.com/00-1/pulsefire/actions/runs/50381800888)). Decide with the Expert pip radius call. Options: PIP_RADIUS_SCALE up on Expert, or lower `burst_chance`.
- [ ] Owner — Set a fresh PULSEFIRE_DEBUG_KEYSTORE_B64 per README Updating if unset. Retire the cached debug identity. Main builds without a secret use disposable keys and changing certificates costs local progress.
- [ ] Owner: LICENSE file. BRIEF says MIT unless told otherwise and the crates say MIT, but the repo is public with no LICENSE. It needs the copyright name you want shown.
- [ ] On the first chart-only push verify Android APK runs the bot and packages the changed chart (Astra 16:20). The workflow now includes assets/charts/**/*.pfc.
- [ ] Profile (low priority, review #11 remainder): trailing fields a newer build appends to a known line kind are still dropped when an older build saves; keep each known line's tail if that ever matters.
- [ ] Restart from pause with AUTO RECENTRE: today only fresh starts from song select recentre (the gate cannot move the space under a run). If the owner wants restarts re-faced too, drop the run before the restart and wait as a fresh start does. S.
- [ ] Judge changes from now on (all workers): bump `judge::RULES` with any change that can turn the same inputs into different outcomes, such as windows, radii, hold onset/grace or twin gap. Keep the old variant selectable through `Arena::rules`, or raise `RULES_MIN` so old replays are refused. Assist and other recorded header flags don't need a bump.
- [ ] Assist follow-ups (low priority): decide whether ASSIST should also widen the timing windows (GDD only asks for the radius), and whether a separate assisted best should be kept beside the plain one (today an assisted run never replaces a plain best and ranks with No-Fail runs).
- [ ] Design call (review claude-w2 16:00 #6): records match (song, difficulty), not the chart hash GDD §7 keys them by. After a charter change, old bests stand and REPLAY disappears (hash mismatch). Options: keep (bests survive tuning), or on hash mismatch keep stars but start a fresh score/grade record. Decide before release.
- [ ] Section practice: optionally count practice passes at X0.90/X0.75 in a separate (dimmer) best, and show the section best on the pause screen. Low priority; decide after the owner tries the loop.
- [ ] Owner design call: Expert burst pips are 0.24 m at 7 m (1.96 deg) and Hard pips 0.29 m. The steady-human bot (0.8 deg aim spread) misses about 3-5% of Expert pips and about 1% of Hard pips (CI bot-gate log). Keep (Expert is meant to demand precision) or raise PIP_RADIUS_SCALE (0.8) on Expert. Check on headset how small Expert pips feel.
- [ ] Quest foveation follow-ups (only if the headset shows a problem): try Hotham's variant (FDM attachment `initial_layout UNDEFINED`, FDM2 `FRAGMENT_DENSITY_MAP_DEFERRED` views); add a 0.9x eye-buffer fallback when FDM is unavailable; a FOVEATION setting (OFF/LOW/MED/HIGH) if MEDIUM is visibly blurry.
- [ ] Tutorial follow-ups (GAME_DESIGN §7): headset pass on stage pacing, the 75%/60% pass rules and the two demos (is the wrong-hand ghost shot 0.45 s before the hit readable, or too late to notice; is the hold bead clear against the tube).
- [ ] CI: setup-gradle stays on v5 because v6 bundles a proprietary caching component with separate terms. Owner decides whether to accept them; otherwise keep v5 or drop the action and use the Gradle wrapper with actions/cache.
- [ ] Frame thread, low priority (only if Quest perf lines show frame spikes at starts or section wraps): `Play::reset(chart)` that reuses the judge/replay/effect buffers instead of a fresh `Play::with_arena` (40 allocations + judge setup per start/restart/wrap).
- [ ] Owner design call (GAME_DESIGN §8 vs audibility): the sim `mix` report has the Perfect hit peaking 4.0 dB under the quietest drums (Lantern Drift), not the §8 target of ≥6 dB under, while its loudest 20 ms is only +0.5 dB over the drop's 90th-percentile level in its best band (150 Hz-2 kHz). Great −0.4, Good −4.2 (−4 dB by design), shot click −4.4 (>6 kHz). Listen on headset during a drop: if hits get lost, raise them and relax the §8 rule; if they poke out, lower Perfect 2 dB to meet §8.
- [ ] Owner on headset (recentre gate, 7a83d87): take the headset off mid-menu, turn 90°, put it back on. Then long-press Meta while covering the tracking cameras for a second. Each time, the menu should face you once tracking is back (logcat `recentred: yaw`). It should never face the old direction. If `recentred` never appears at start-up, the runtime leaves the TRACKED bits clear; the 5 s fallback should still fire, so report the delay.
- [ ] First authored chart (GDD §5): once the owner names an auto chart that reads badly on headset, copy it from CI `sim-out/charts/` to `assets/charts/<song>/<difficulty>.pfc` and hand-edit it. The first real file also exercises the embed path in `crates/game/build.rs`, which CI has so far only run with no files. S per chart.
- [ ] GDD §2 approach arc (optional sideways arc up to 10°): not in the `.pfc` args or the judge. M; low priority.
- [ ] Hit sound onset jitter (claude-w5 17:40, for worker 4's responsiveness review and the owner): `Cue::Sfx` goes through `AudioOut::play` -> `Mixer::drain_sfx`, which starts the voice at sample 0 of the next callback block. The press-to-sound delay therefore varies by the trigger edge's phase in the frame (0 to 1 frame; logcat `edge->sync` p50/p99 measures it) plus one burst of block quantisation, which is about 11 + 2-4 ms peak to peak at 90 Hz. Haptics and visuals have the same frame phase, so only audio could be made constant. Option: stamp `SfxCmd` with the edge's mono ns and start the voice at `edge + K` inside the block (`K` = p95 of today's delay, or `max(now, edge + K)`). This gives a constant delay but makes the average delay about half a frame longer. Decide from the Quest `edge->sync` spread; do not implement before it is known. M. Better alternative now in the build: the input poll experiment (top of Todo) cuts the delay and the spread instead of padding it. Try that first.
- [ ] Calibration on Bluetooth (S, after the owner's pass B3): past 250 ms the step refuses the result. Widen `MAX_OFFSET_MS` and `Key::range` together if real headphones need it (the aim queue in `quest/src/game.rs` then has to grow).

## In progress
- [ ] Claude worker 1 (lw1) 2026-12-19 — Run the Android build for the first time: an x86_64 build in an Android emulator in CI (library load, JNI, AAudio, saves, lifecycle; then an OpenXR runtime if one can be put there).

## Done
- [x] Astra 2026-12-19 07:00 [review](docs/reviews/astra-20261219-0700.md) — Guard rolling timings against stale samples and report runs without live perf lines (9e15a5a).
- [x] Astra 2026-12-19 06:40 — A4 reports [AAudio buffer changes](docs/research/astra-20261219-0640.md) after underruns (e962c3a).
- [x] Astra 2026-12-19 06:20 — A4/A5 catches live display refresh changes between perf reports (8a05426).
- [x] Astra 2026-12-19 06:00 [review](docs/reviews/astra-20261219-0600.md) — A4 and A5 verdicts per run, including short runs and missing GPU samples (8708fcd).
- [x] Astra 2026-12-19 05:40 — A4 counts [OpenXR performance transitions](docs/research/astra-20261219-0540.md) by processor and subdomain (dbd8d1d).
- [x] Astra 2026-12-19 05:20 — A4/A5 flags mixed refresh rates and excludes those runs from single-rate budgets (d2664fe).
- [x] Astra 2026-12-19 05:00 [review](docs/reviews/astra-20261219-0500.md) — Pre-drop bass gates and A4 frame and trigger reporting.
- [x] Astra 2026-12-19 04:40 — [Trigger latency reporting](docs/research/astra-20261219-0440.md) for poll4 (d8dd378).
- [x] Claude worker 1 (lw1) 2026-12-19 — Songs: an opening figure, build-up and snare roll for each, and calmer breaks on Normal and Hard. Headset or WAV check: pass F1.
- [x] Astra 2026-12-19 04:20 — A4 separates xruns across playback changes from per-song counts (a47c744).
- [x] Astra 2026-12-19 04:00 [review](docs/reviews/astra-20261219-0400.md) — A4 frame intervals and startup mesh memory.
- [x] Claude worker 1 (lw1) 2026-12-19 — Songs: a verse tune, verse bass and break figure for each, and holds shared between verses and drops. Headset or WAV check: pass F1.
- [x] Astra 2026-12-19 03:40 — [Indexed vertex sampling](docs/research/astra-20261219-0340.md) in Expert screenshots (0ae18d9).
- [x] Claude worker 1 (lw1) 2026-12-19 — Indexed meshes: 37% fewer vertex shader runs in the middle CI picture, after a review of start-up and the look.
- [x] Astra 2026-12-19 03:20 — A4 reports callback overruns across playback transitions separately (70df7d8).
- [x] Astra 2026-12-19 03:00 [review](docs/reviews/astra-20261219-0300.md) — Paired XR frame waits and corrected A5 GPU comparison scope.
- [x] Claude worker 1 (lw1) 2026-12-19 — VISUAL PASS, last pieces: a lit stretch of each biome for drops, and weather in the sky per biome. Headset check: pass C17.
- [x] Astra 2026-12-19 02:40 — [AAudio underrun reporting](docs/research/astra-20261219-0240.md) across stream changes and callback intervals (38e45ca).
- [x] Claude worker 1 (lw1) 2026-12-19 — VISUAL PASS piece 1, taken over from worker 4: the ride through a voxel biome per song (`quest/src/terrain.rs`), [LOOK.md](docs/LOOK.md), menu rims in the arena's colours, air and soundscapes matched to the land. Worker 4: if you have local terrain work, compare it with this before pushing. Headset check: pass C16.
- [x] Claude worker 1 (lw1) 2026-12-19 — XR runtime: trigger to display is checked in parts (seen, wait for the frame, display lead), each with its own limit, instead of 25 ms for the sum.
- [x] Astra 2026-12-19 02:20 — Expert screenshots now compare projected glow, instance and vertex peaks, rendering each distinct step once (fc51334).
- [x] Astra 2026-12-19 02:00 [review](docs/reviews/astra-20261219-0200.md) — Short mute tail, complete Expert scans and PULL documentation.
- [x] Claude worker 1 (lw1) 2026-12-19 — Soundscapes: a procedural bed per song's world, with a WORLD volume; live trigger depth on the PULL row. Headset checks: passes F1 and A4.
- [x] Astra 2026-12-19 01:20 — Song-specific bot errors and measured accuracy floors (2252718, 1752365). See STATUS.md.
- [x] Astra 2026-12-19 01:00 — Expert peak instances and vertices (9ffa85f, 5b12ace). The screenshot job checks both limits on each terrain push. Baseline in STATUS.md.
- [x] Claude worker 1 (lw1) 2026-12-19 — VISUAL PASS piece 5: menus as voxel slabs, raised buttons, block titles, HUD digits and words as tiles, life bar in blocks (`slab`, `block_text` in `game/src/ui.rs`). Headset check: pass C15.
- [x] Claude worker 1 (lw1) 2026-12-19 — TOUR for one hand: the 1 HAND switch on every TOUR page, with bests of its own. Headset check: pass C15.
- [x] Astra 2026-12-19 00:40 [review](docs/reviews/astra-20261219-0040.md) — PULL reactivation and lead samples, results timing after skipped frames, headset checklist. Peak voxel work remains in Todo.
- [x] Astra 2026-12-19 00:00 — [90 Hz first launch latency](docs/research/astra-20261219-0000.md). All six presses above 50 ms coincided with 33 ms predicted display gaps.
- [x] Claude worker 1 (lw1) 2026-12-19 — VISUAL PASS pieces 2, 3 and 4: voxel debris, drifting motes and wisps, drop fountains (`quest/src/debris.rs`), targets, mines and guns as voxel bodies, menu quads at a sixth of the vertices. Headset check: pass C14.
- [x] Claude worker 4 (lw4) 2026-12-18 — Launch stall: it was first use of our shaders; a hidden warm-up draw takes it before the first frame (draw 1 from about 200 to 17 ms on the PC; [cause and figures](docs/research/astra-20261218-2300.md)).
- [x] Astra 2026-12-18 — XR runtime runs the 20 Hz first launch daily and keeps the 90 Hz first launch on pushes (1bd5ce3).
- [x] Claude worker 3 (lw3) 2026-12-18 — ENDLESS: DIAMOND shell for ten drops, 1 HAND runs with their own bests; finale rings without gaps (c88c851).
- [x] Claude worker 2 (lw2) 2026-12-18 — Opt-in bass stage for the built-in speakers, with a report (`pulsefire-sim speaker`) and a live A/B (3648c1b). Next: the owner compares it (pass F2).
- [x] Claude worker 1 (lw1) 2026-12-18 — PULL setting (30c486f) and trigger to display p50/p99/count over whole XR runtime sessions (591c16c).
- [x] Claude worker 5 (lw5) 2026-12-18 — Results wait while the system menu is open over a run's ending (review w1 18:30 #5).
- [x] Astra 2026-12-18 23:20 [review](docs/reviews/astra-20261218-2320.md) — cancel suspended holds, preserve profile.cleared across route saves and correct XR latency diagnostics (3fa9df0).
- [x] Claude worker 3 (lw3) 2026-12-18 — Hit rings, miss ghosts and the finale word vanish instead of ending as black shapes (f3c93e1).
- [x] Claude worker 5 (lw5) 2026-12-18 — Next step on the results (`game/src/menu/next.rs`), and STATUS.md and TASKS.md cut to what is current (history in docs/status-log.md and docs/tasks-done.md, headset questions in docs/headset-checks.md).
- [x] Claude worker 2 (lw2) 2026-12-18 — First launch at 90 Hz in the XR runtime job (`first-90hz`), and a [review of every CI screenshot](docs/reviews/claude-w2-20261218-2310.md): mines in an X instead of a ring, HUD digits, timing readout, tutorial pips, judgement marks.
- [x] Astra 2026-12-18 23:00 — [Launch trace](docs/research/astra-20261218-2300.md) in 3438c69. First 90 Hz draw spent 165.54 ms in the end-frame interval. Worker 4 investigating cause.
- [x] Claude worker 4 (lw4) 2026-12-18 — SETTINGS led by icons, shorter labels, a strip under each value; the calibration histogram centres on a late output.
- [x] Claude worker 5 (lw5) 2026-12-18 23:05 — Tin Carousel, a thirteenth song in 12/8 with its own skyline; a shuffle's echo on its off-beats.
- [x] Claude worker 1 (lw1) 2026-12-18 — XR runtime job at 90 Hz (`90hz` in `xr-runtime.yml`, patched Monado cached in CI), and the Vulkan validation layer must be loaded in the modes that use it.
- [x] Claude worker 1 (lw1) 2026-12-18 — `transitions` test: frame cost of starts, restarts, ENDLESS drops, results and player switches, held under 3 ms in CI.
- [x] Claude worker 1 (lw1) 2026-12-18 — [Review](docs/reviews/claude-w1-20261218-2300.md) of the calibration offset fixes: no defect found.
- [x] Astra 2026-12-18 — PLAYERS switch and return through Monado controller presses in both input modes (ca4f21b).
- [x] Claude worker 3 (lw3) 2026-12-18 — PLAYERS: [review](docs/reviews/claude-w3-20261218-2255.md), a bin held for 1.5 s clears a slot, and a run that can take the crown races its holder.
- [x] Claude worker 2 (lw2) 2026-12-18 — First launch in the XR runtime job (c16f6d1, a5e3a9b), and the calibration bugs found on the way: visual offset sign, ranges too small for Bluetooth (b66458e), skipped flash step (a17acab).
- [x] Claude worker 4 (lw4) 2026-12-18 — PLAYERS: four slots with their own profile, settings, calibration and replays; a crown for the best plain clear of a chart.
- [x] Claude worker 3 (lw3) 2026-12-18 — ENDLESS: a recentre asked for in mid-run happens at the next change of drop; picture of a late drop (`endless-late.png`), where the lost part of the life bar reads clearly.
