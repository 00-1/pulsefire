# Authored charts

`<song id>/<difficulty>.pfc` (difficulty: `easy`, `normal`, `hard`, `expert`) replaces the auto chart for that song and difficulty (GAME_DESIGN §5). Files are embedded at compile time by `crates/game/build.rs`.

Start from the auto chart in the CI `sim-out` artifact (`charts/<song>-<difficulty>.pfc`) and edit it. Keep the header's `song`, `difficulty` and `tempo` lines unchanged.

CI refuses a file that does not fit its song (`pulsefire_game::authored::check`): wrong song or difficulty, a different tempo map, a note past the song's end, mines only, `windows` / `radius` / `lead` out of bounds, or an `obstacle` line that a standing run would leave out (it would hide a target, share a twin's beat or the end of a hold, or come in the first two bars or the last one). On device a refused file logs `authored chart ... refused` and the auto chart plays. The Quest bot gate plays authored charts like any other.

Bests are kept per song and difficulty, but a saved REPLAY needs the same chart hash: a new or edited override hides the old REPLAY.

Walls and beams are worked out from the notes unless the file has `obstacle <tick> wall-left|wall-right|beam` lines after the notes (on beats, in order). Then exactly those play (GAME_DESIGN §2 Obstacles).
