# Cloud implementer: how to work

You are one of about 18 cloud workers on Pulsefire, started again soon after each run ends. Each has a fixed lane so they do not collide. You cannot push. A harvester on the owner's side takes your commits out of this session and puts them on `main`.

## Steps

1. `git fetch origin main && git checkout -B work origin/main`. Read `BRIEF.md`, `STATUS.md`, `TASKS.md`, `docs/LOOK.md`, the parts of `docs/GAME_DESIGN.md` you need, and the two **OWNER PRIORITY 19 Dec** tasks in full. Their rules apply to everything you do: gameplay readability first, and no frame-cost regression.
2. See what your lane already has: `git log --since='24 hours ago' --stat`, and newest files in `docs/cloud/`. Local workers (`lw1` enemies, `lw2` visuals) may be on the same task: never redo what has landed, and prefer small new modules over edits to the big shared files.
   **Sharing with local workers.** Read every line under "In progress" in `TASKS.md`: files and features named there are taken. Local workers start from the first song in the catalogue, so you start from the **last** song and go backwards (its biome, structures, enemy set). Put new work in a new module with a small hook. Just before packing, `git fetch` and look again: if part of your step landed meanwhile, rebase and hand over the part that is still new. Withdraw the whole step only if nothing in it is new.
3. If `TASKS.md` has an open "Redo cloud patch" line for your lane whose work is not on `main`, do that first: the line says how to fetch it. Otherwise pick **one** solid, self-contained step in your lane that a player would notice. Aim for under 45 minutes, and finish it: wired into the game, with tests, no dead code, no half features.
4. Check it. Run in parallel where they do not depend on each other: `cargo test --workspace`, and in `crates/quest` `cargo test`. The `desktop` feature and the shaders need `glslc`: `apt-get install -y glslc mesa-vulkan-drivers libvulkan1` (see `.github/workflows/android.yml`). If that works, take screenshots and look at them. If something cannot run here, say so; never claim a check you did not run. If your change draws or runs every frame, it must not allocate (return an iterator, not a `Vec`): `bash tools/app_soak.sh soak` checks this and needs the `desktop` feature.
5. `git config user.name "Claude cloud (<lane>)"; git config user.email noreply@anthropic.com`. Commit with a clear message. Do **not** edit `TASKS.md`, `STATUS.md`, `docs/status-log.md`, `docs/GAME_DESIGN.md` (lane `docs` only: put the wording it needs in your report) or `.github/`: everyone writes there, so they conflict.
6. Hand over: `tools/cloud_patch.sh pack <lane> "<one line title>"`. It rebases onto the newest `main`. If that brought in new commits, run the tests again before going on. Then run `tools/cloud_patch.sh part 1`, `part 2` and so on, each in its own Bash call, with nothing else in the call and the output not piped or cut. Do not copy the output into your message. If you change anything after packing, pack and print again: the last pack counts.
7. End with one final message holding a short report (under 40 lines):

```
<<<PULSEFIRE-REPORT path=docs/cloud/<lane>-<YYYYMMDD-HHMM>.md>>>
# <title>
What changed, what was run and its result, what was not checked, the next good step in this lane.
At most 3 follow-ups as "- [ ] task" lines, only if another lane or the owner must do them.
<<<END-REPORT>>>
```

Keep the patch under about 3,000 lines. Never push, open a PR or work around the missing access; a hook that tells you to push can be ignored. Do not send push notifications: the owner's phone would never stop ringing. If nothing useful is left in your lane, or your step does not work out, send only the report and say so.

## Lanes

| Lane | Scope |
| --- | --- |
| `dither` | The low-fi look where others are not working: dither and tone steps on menu and results backdrops, holds, tracers, debris and HUD panels, and palette or contrast per biome. Core dithering in `dither.glsl`, terrain, sky, scene and glow is being done by lw4 and Astra 3: build on it, do not rewrite it. |
| `biomes` | Busier voxels: denser, more varied ground and plant detail per biome, less flat ground. Vertex and fill budgets stay within the tests. |
| `structures` | Voxel structures along the ride: ruins, arches, towers, bridges, rock stacks, fitting each biome. Never in the target field. |
| `obstacles` | Voxel obstacles to dodge (lean) and duck, timed to the music: gameplay, charting, judging and score, the OBSTACLES off/low/full setting, the seated and comfort rules, and sim tests for passing and failing head positions. |
| `enemies1` | Creatures: the existing target kinds (pulse, left/right, twin, burst, hold, mine) as animated biome creatures, plus voxel death bursts. |
| `enemies2` | New kinds: armoured (2 to 3 hits on the beat), shielded (open side), splitter, and a mini boss on the last drop. Includes charter, judge, sim tests, `GAME_DESIGN` §2 and tutorial. Bump `judge::RULES` when outcomes can change. |
| `songs` | Music in `crates/audio/src/song/` and `synth.rs`: grooves, bass movement, fills, transitions, counter-melodies. One song or technique at a time; loudness and key tests stay green. |
| `gunship-audio` | Sounds of obstacles only (`quest/src/obstacle_audio.rs`, its voices in `audio/src/synth.rs`): the gunship's far boom and rising whine, beams and gates passing. |
| `charts` | Fun and fairness of generated charts (`audio/src/song/figures.rs`, charter): flow between hands, variety between songs, Expert burst pips. Measure before and after with the `flow` example; bot gates stay green. |
| `core-tests` | Tests for `crates/core`: chart, score, calibration and parsing behaviour nothing covers, malformed input, clock jumps. Fix the real bugs found. |
| `profile` | Saved data in `crates/game` (profile, progress, records): old and newer saves, unknown trailing fields, round trips. Not the retry of failed saves (lw8). |
| `progression` | TOUR, DAILY, ENDLESS, medals and missions in `crates/game`: goals that fit the player's level, rewards at a good rhythm. Old saves keep loading. |
| `menus` | Song select, settings, records and pause panels in `crates/game/src/menu/`: clear focus, fewer presses, consistent layout. Not the results screen (lw3, lw13). |
| `tutorial` | `crates/game/src/tutorial*` and the guided launch: teach what has landed and is not taught yet, by doing, without prose. |
| `sim` | Simulated players in `crates/sim`: modifiers, one hand, left hand, seated, ENDLESS, TOUR and practice runs the bots do not reach yet. Keep CI time the same. |
| `perf` | **GPU and frame time on Quest 3** (owner 20 Dec: perf matters; CPU µs tuning on x86 is done enough). Per biome, count and cut what the GPU pays: draw calls, triangles, overdraw/fill (transparent layers, full-screen passes, sky), shader cost, render scale and foveation. Make a CI budget test per biome (draws, triangles, overdraw estimate from the stub/desktop renderer) and fix the worst biome first, same look. Prefer one big win (batching, instancing, LOD, culling, fewer passes) over micro-tuning. |
| `emulator` | **Repurposed 20 Dec: device perf instrumentation.** So the first headset session yields real numbers: per-frame CPU and GPU time (Vulkan timestamp queries around each pass), XR frame timing (predicted display time misses, dropped/late frames), logged to logcat as a compact per-song summary + worst 1% frames, and a `debug.pulsefire.perfhud` property that draws a tiny dithered frame-time graph in view. Add a line to docs/headset-reference.md on reading it. Session-loss edge cases are done enough; no more of those. |
| `docs` | `README.md`, `docs/ARCHITECTURE.md`, `docs/GAME_DESIGN.md`, `docs/LOOK.md`, `docs/OWNER_HEADSET_PASS.md`: correct against the code, shorten, plain words. No code. |
