# Obstacle audio: a wall or beam closing in takes the biome's tone

**What changed.** The rush in the last beat before a wall or beam arrives now uses the same biome tone as the gunship (`engine_tone`, 13 biomes). Over sea, snow and open downs it is darker and smoother. Over furnaces, coils and steel it is brighter: a wall's air turns grainy, with its level jumping at random faster and faster as it comes, and a beam's buzz keeps some of its raw edge. On the moor (tone 0) it sounds exactly as before. Timing and level do not change, so the rush gives the same warning everywhere.
- `audio/src/synth/rush.rs`: new `Sfx::rush_var(beam, tone)` and `Sfx::rush_parts(var)`. Walls carry the tone from -1 to 1 in `var`, and beams carry 3 plus the tone. The filter corners move one octave from end to end, as the gunship's do, and the level is raised or lowered to make up for the change in bandwidth. Only walls get the grain. On a beam the grain made the sound no brighter, so a beam's grit is in its buzz.
- `quest/src/obstacle_audio.rs`: `rushes()` sends `rush_var(kind == Beam, engine_tone(play.view.theme))`. The `engine_tone` doc now covers the rush too. This adds one table lookup per cue iterator and allocates nothing.

**Tests (new).**
- Synth, for walls and beams: brightness rises more than 5% at each step from tone -1 to +1. The level stays within 0.8–1.25× of the designed sound at every tone. Tone 0 is sample-identical to the old sound. There is no click at the start, it is silent after 0.3 s and it still swells steeply at every tone. At tone +1 a wall's level jumps about from moment to moment more than 1.5× as much as at -1. The `var` keeps both the beam flag and the tone, and clamps them.
- Quest: in Undertow, on the moor and in Ember Relay, each wall's and beam's rush carries its beam flag and its biome's tone. The catalogue-wide rush test now checks both through `rush_parts`.

**Run.** `cargo test --workspace` and `cargo test` in `crates/quest` passed before packing (quest: 1055). The pack rebased onto 5cc8211, which brought in new code, so I ran both again and they passed again. Clippy with the lints from `tools/check.sh` is clean for the workspace and for quest.

**Not checked.**
- Not heard on a headset.
- I did not run `tools/app_soak.sh`, the desktop build or screenshots, because glslc is not set up here. The change is sound only and adds per-sample maths.
- The whoosh that follows the rush is not toned yet. At tone +1 the rush ends about half an octave brighter than the whoosh starts.

**Next good step in this lane.** Give the wall and beam whoosh and the beam's post thumps the same biome tone. They could carry it in the Whoosh variant's free low bits, starting from Tin Carousel.

- [ ] Owner on headset: lean past a wall in Ember Relay and then in Undertow. Does the gritty rush still say "now" without covering the hits? The levels are in `audio/src/synth/rush.rs` (grain range 0.4–1.6, raw edge share 0.25).
- [ ] docs lane: GAME_DESIGN §8 / Obstacles: "A wall or beam closing in takes on its biome as the gunship does: soft and dark over sea and snow, grainy and hard over furnaces and steel."
