# Authored charts

`<song id>/<difficulty>.pfc` (difficulty: `easy`, `normal`, `hard`, `expert`) replaces the auto chart for that song and difficulty (GAME_DESIGN §5). Files are embedded at compile time by `crates/game/build.rs`.

Start from the auto chart in the CI `sim-out` artifact (`charts/<song>-<difficulty>.pfc`) and edit it. Keep the header's `song`, `difficulty` and `tempo` lines unchanged.

CI refuses a file that does not fit its song (`pulsefire_game::authored::check`): wrong song or difficulty, a different tempo map, a note past the song's end, mines only, or `windows` / `radius` / `lead` out of bounds. On device a refused file logs `authored chart ... refused` and the auto chart plays. The Quest bot gate plays authored charts like any other.

Walls and beams can be placed by hand with `obstacle <tick> wall L`, `obstacle <tick> wall R` (lean left) or `obstacle <tick> beam`: on beats, in order, at least 12 beats apart. With any such line the chart's own replace the worked-out ones. CI refuses a line the game would leave out for a standing player on OBSTACLES FULL (it hides a target, shares a beat with a twin or a hold end, or falls in the first two bars or the last one of targets).

Bests are kept per song and difficulty, but a saved REPLAY needs the same chart hash: a new or edited override hides the old REPLAY.
