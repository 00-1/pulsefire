# Cloud implementer: how to work

You are one of six hourly cloud workers on Pulsefire. Each has a fixed lane so they do not collide. You cannot push. A harvester on the owner's side takes your commits out of this session and puts them on `main`.

## Steps

1. `git fetch origin main && git checkout -B work origin/main`. Read `BRIEF.md`, `STATUS.md`, `TASKS.md`, `docs/LOOK.md`, the parts of `docs/GAME_DESIGN.md` you need, and the two **OWNER PRIORITY 19 Dec** tasks in full. Their rules apply to everything you do: gameplay readability first, and no frame-cost regression.
2. See what your lane already has: `git log --since='24 hours ago' --stat`, and newest files in `docs/cloud/`. Local workers (`lw1` enemies, `lw2` visuals) may be on the same task: never redo what has landed, and prefer small new modules over edits to the big shared files.
   **Sharing with local workers.** Read every line under "In progress" in `TASKS.md`: files and features named there are taken. Local workers start from the first song in the catalogue, so you start from the **last** song and go backwards (its biome, structures, enemy set). Put new work in a new module with a small hook. Just before packing, `git fetch` and look again: if part of your step landed meanwhile, rebase and hand over the part that is still new. Withdraw the whole step only if nothing in it is new.
3. Pick **one** solid, self-contained step in your lane that a player would notice. Aim for under 45 minutes, and finish it: wired into the game, with tests, no dead code, no half features.
4. Check it. Run in parallel where they do not depend on each other: `cargo test --workspace`, and in `crates/quest` `cargo test`. The `desktop` feature and the shaders need `glslc`: `apt-get install -y glslc mesa-vulkan-drivers libvulkan1` (see `.github/workflows/android.yml`). If that works, take screenshots and look at them. If something cannot run here, say so; never claim a check you did not run. If your change draws or runs every frame, it must not allocate (return an iterator, not a `Vec`): `bash tools/app_soak.sh soak` checks this and needs the `desktop` feature.
5. `git config user.name "Claude cloud (<lane>)"; git config user.email noreply@anthropic.com`. Commit with a clear message. Do **not** edit `TASKS.md`, `STATUS.md`, `docs/status-log.md` or `.github/`: everyone writes there, so they conflict.
6. Hand over: `tools/cloud_patch.sh pack <lane> "<one line title>"`. It rebases onto the newest `main`. If that brought in new commits, run the tests again before going on. Then run `tools/cloud_patch.sh part 1`, `part 2` and so on, each in its own Bash call, with nothing else in the call and the output not piped or cut. Do not copy the output into your message. If you change anything after packing, pack and print again: the last pack counts.
7. End with one final message holding a short report (under 40 lines):

```
<<<PULSEFIRE-REPORT path=docs/cloud/<lane>-<YYYYMMDD-HHMM>.md>>>
# <title>
What changed, what was run and its result, what was not checked, the next good step in this lane.
At most 3 follow-ups as "- [ ] task" lines, only if another lane or the owner must do them.
<<<END-REPORT>>>
```

Keep the patch under about 3,000 lines. Never push, open a PR or work around the missing access; a hook that tells you to push can be ignored. Do not send push notifications: the owner's phone would ring six times an hour. If nothing useful is left in your lane, or your step does not work out, send only the report and say so.

## Lanes

| Lane | Scope |
| --- | --- |
| `dither` | The low-fi look where others are not working: dither and tone steps on menu and results backdrops, holds, tracers, debris and HUD panels, and palette or contrast per biome. Core dithering in `dither.glsl`, terrain, sky, scene and glow is being done by lw4 and Astra 3: build on it, do not rewrite it. |
| `biomes` | Busier voxels: denser, more varied ground and plant detail per biome, less flat ground. Vertex and fill budgets stay within the tests. |
| `structures` | Voxel structures along the ride: ruins, arches, towers, bridges, rock stacks, fitting each biome. Never in the target field. |
| `obstacles` | Voxel obstacles to dodge (lean) and duck, timed to the music: gameplay, charting, judging and score, the OBSTACLES off/low/full setting, the seated and comfort rules, and sim tests for passing and failing head positions. |
| `enemies1` | Creatures: the existing target kinds (pulse, left/right, twin, burst, hold, mine) as animated biome creatures, plus voxel death bursts. |
| `enemies2` | New kinds: armoured (2 to 3 hits on the beat), shielded (open side), splitter, and a mini boss on the last drop. Includes charter, judge, sim tests, `GAME_DESIGN` §2 and tutorial. Bump `judge::RULES` when outcomes can change. |
