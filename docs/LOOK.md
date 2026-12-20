# The look

What Pulsefire takes from [brickmap](https://github.com/00-1/brickmap) and the game Scraped Again built on it, and what it leaves.

**The idea.** Each song is a flight through its own voxel place. Brickmap's rule applies: show the technique (blocks, flat faces, few tones), do not smooth it over, and do not imitate old games.

| From brickmap / Scraped Again | Here | Why this way |
| --- | --- | --- |
| Endless streamed world, biomes | `terrain.rs`: 13 biomes, each 96 m of 1 m voxels that repeat along the way | Meshed once at start, so a frame only moves a few pieces. No streaming work, no hitches |
| Greedy-merged faces with flat shading | The same, with faces nobody can see left out | Vertices are a tight GPU limit here (100k per eye in CI), so a face takes four, shared through an index buffer |
| Colour ramps, one mood per place (`palettes.rs`) | Six tones worked out in `terrain.vert` from the arena's two colours | ARENA choices recolour a whole biome for free |
| Tone steps and dither | 4×4 Bayer dots between tones on land, sky, fog and glows (`shaders/dither.glsl`). Land dots start 1/16 m apart. Both eyes use the [same distance and slope](research/astra3-20261219-1028.md) to blend larger sizes, aiming for a third of a degree. Sky dots follow world directions. | A patch of ground keeps its pattern across the two views and changes in shading rate |
| Material tiles | `grain` in `terrain.frag`: masonry, tufts, strata, in blocks of a quarter metre or more | Worked out per pixel: no texture, no vertices |
| Corner shading | The foot of every wall is dark, carried in the length of the normal | No extra faces, so merging still works |
| Built places | `terrain/structures.rs`: a gate over the way every eight bars, towers, temples, viaducts and rock stacks beside it, ruins and a bridge in the valley | A gate stands on a bar line: you pass under it on a downbeat |
| Crystals, lava and water that give light | Cover `Glow` flashes with the kick; `Flow` has glints that run with the beat | No extra lights or passes |
| Biomes that change as you travel | Every piece has a lit version for drops, placed by the beats it passes on | You see a drop coming and ride into it on the downbeat; nothing ever changes in view |
| Skies | Clouds in two flat tones, or curtains of light (`sky.frag`) | Worked out per pixel from a few sines: no texture, no pass, and none near the horizon where the land fades into plain sky |
| Fog and "melt" at the far end | The land fades into the sky's own colour from 44 m | No visible edge, no discarded pixels |
| Cube particles, wisps | `debris.rs` | |
| Voxel creatures | `enemies.rs` turns small pixel pictures into voxels for three common species and one heavy per biome. `boss.rs` enlarges the heavy for the last drop. | Each has a body and at most two moving limbs. The body carries the hand colour and the trim stands apart from both hands. |
| Point-cloud grass and trees | Not taken: trees are a few blocks | Thousands of small discs cost too many vertices, and shimmer in a headset |
| Bloom and full-screen palette pass | Not taken | A full-screen pass is expensive on the Quest's tiled GPU |

Both repositories are the owner's. Nothing was copied: the crates use `wgpu`, and this renderer is Vulkan with multiview.

## Rules the land keeps

- **Targets stay readable.** They start 24 m out, some below eye level, so the valley in between stays more than 5 m below the platform (`FIELD_TOP`). Everything tall stands to the sides. A test checks every vertex.
- **Scenery gates stay above the targets.** They clear `FIELD_SKY`, 15 m up. Only [playable walls and beams](GAME_DESIGN.md#obstacles) cross the lane at head height. Their white arrow points to safety.
- **Targets stay brightest.** Lights in the land are greyed and dimmer than a target. Nothing round or ringed: before a drop the sun fills bar by bar.
- **Violet is the mine's colour.** Only Undertow and Night Courier have violet land (tested in `catalogue.rs`). CI draws mines in every song and measures how far their colour is from the land.
- **A mine warns, it never invites.** With a gun aimed at it, its X grows a third longer and scissors (`game/bristle.rs`). It never gets brighter: bright means shoot.
- **Comfort.** The player stands on a platform that never moves: a fixed thing in view. The land passes at a steady 3 m per beat. Reduce motion stops it.
- **The beat is on the ground.** A row of blocks is lit every beat and a brighter one every bar (SETTINGS > COMFORT > BEAT LINES).

## First Light

The moor opens with [two tall abbey arches](../crates/quest/src/terrain/structures/abbey.rs) on the right. Four bars later the left bank comes into view. One arch still stands and the other lies in pieces on the grass. Pale steps trace the openings against the dark stone.

The abbey has no lamps. The same unlit stonework appears in practice and in MIDNIGHT, which uses the moor for every song. Reduce Motion holds the opening view. Compare `abbey-right.png` and `abbey-left.png` in the stereo gallery, four bars apart in the first drop.

## Glasswork

The [crystal towers](../crates/quest/src/terrain/structures/glass.rs) form twin peaks on the right and a single high point on the left. At the bridge a vein of smaller crystals climbs the cliff in steps. A notch down the near corner of each shaft catches a strip of pale blue. These facets use the same opaque blocks as the canyon. Only the smaller spires outside the formations have luminous tips.

Compare `glass-right.png`, `glass-left.png` and `glass-bridge.png` in the stereo gallery on beats 32, 48 and 56. Reduce Motion holds the view of the twin peaks.

The canyon’s glass spires and still water carry through to [four voxel rays](../crates/quest/src/enemies/glass_rays.rs). Look for the skate’s forked tail, the stingray’s dark mask and the manta’s open horns. The crowned ray wears armour and returns as the last drop’s boss.

The manta sweeps its fins down on each beat. The crowned ray takes two beats per stroke and the giant takes four. The fins fold back into the distance on the way up, behind the timing ring and inside the hand marks. Reduce Motion holds them spread. Check the shapes in the stereo gallery’s `enemies.png`, `kinds-glasswork-mono.png` and `boss-glasswork-fight.png`.

## Ember Relay

Two [blast furnaces](../crates/quest/src/terrain/structures/forge.rs) rise over stepped basalt on the right bank. Look for the barred fireboxes below the pale bands. Four bars later a return pipe loops from a third furnace on the left. Follow its slag channel to the bridge, where molten rock spills over a ledge into a pool. The grates pulse with the kick and the slag glints like the lava river.

Compare `forge-right.png`, `forge-left.png` and `forge-bridge.png` in the stereo gallery on beats 32, 48 and 56. Reduce Motion holds the view of the paired stacks.

Over the lava river fly [four forge machines](../crates/quest/src/enemies/forge.rs). Sparks peek over the crucible’s lip. The stamper strikes with alternate hammers on successive beats. The bellows squeeze shut on each beat and open halfway to the next.

Two stacks mark the armoured furnace. Watch the plates come off to reveal its firebox. Both ends of its press strike together every two beats, slowing to once a bar on the giant in the last drop. Reduce Motion holds the hammers level and the bellows open. The crucible and furnace use crimson trim where it stands clear of both hand colours.

## Static Bloom

A green meadow under pink flowers. The [walled garden](../crates/quest/src/terrain/structures/garden.rs) starts with a tall flowering arch on the right. Four bars later the left bank has a tower with sky between its columns. Follow the hedge to a lower arch at the bridge. Vines trail over the flowerbeds on either side.

The flower on the tower faces you on approach. The other five face across the valley, with longer sideways petals to show all four at an angle. Only their small centres catch the kick. Compare `garden-right.png`, `garden-left.png` and `garden-bridge.png` at beats 32, 48 and 56 in the stereo gallery. Reduce Motion holds the opening stretch.

Among the meadow’s giant flowers, a [tulip, bumblebee and dandelion seed](../crates/quest/src/enemies/bloom.rs) fly towards you. The tulip opens on each beat. The bee beats its wings twice as fast. The seed hangs from a tuft of white down.

Shoot the armour off the sunflower to see its smile. Four of its eight petals carry the hand colour past the plates. The flower opens every two beats, slowing to once a bar on the giant in the last drop. Reduce Motion holds both flowers open and the wings still.

In the stereo gallery, check the hand marks in `kinds-static-bloom-mono.png` and compare `boss-static-bloom-fight.png` with `boss-static-bloom-dead.png` for the final burst.

## Lantern Drift

Three [tiered roofs](../crates/quest/src/terrain/structures/paddies.rs) rise on the right above the rice terraces. Look for the turned-up corners and the pale spike at the top of the pagoda. Four bars later, stone steps on the left lead through the open middle of a gatehouse. A covered bridge runs along the bank, with a paper lantern hanging under its raised roof. The low bridge still crosses the water below the targets.

Compare `paddy-pagoda.png`, `paddy-gate.png` and `paddy-bridge.png` on beats 32, 48 and 56 in the stereo gallery. Reduce Motion holds the pagoda view. The paper screens and hanging lanterns stay unlit while the existing lights drift up past the roofs.

The lamps stay on the banks. Out of the rice paddies come a [tadpole, dragonfly and water boatman](../crates/quest/src/enemies/paddy.rs). Look for the tadpole’s trailing tail and the gap between the dragonfly’s two wings on each side. The wings beat twice per beat. The boatman pulls with both paddles together, spreading them on the beat and folding them on the way back.

The bullfrog’s eyes peek over the armour. Each breath takes two beats, slowing to a full bar for the giant in the last drop. Reduce Motion stills the frog and leaves the wings and paddles spread.

Compare the hand marks in `kinds-lantern-drift-mono.png` during approach and `kinds-lantern-drift-still.png` as the rings close. Look for the bullfrog behind the targets in `boss-lantern-drift-fight.png` and its burst in `boss-lantern-drift-dead.png`.

## Copper Circuit

On the right mesa, [two coils](../crates/quest/src/terrain/structures/substation.rs) stand above slotted vents. Look for the gap between their flashing tips. Four bars later a pale lightning bolt marks the transformer hall on the left. Follow the line from its lower wing onto the suspension bridge. Four hangers tie the deck to the stepped cable between the pylons.

Compare `copper-coils.png`, `copper-station.png` and `copper-span.png` at beats 32, 48 and 56 in the stereo gallery. Reduce Motion holds the view of the coils. The gate over the ride and the low bridge across the valley stay in place.

Four [machines](../crates/quest/src/enemies/circuit.rs) work among the coil towers. A plunger slides into a striped winding. Two poles turn behind the dynamo’s single eye. The relay folds its arms onto a pair of terminals. The armoured breaker has broad blades above a grille that comes into view as the plates come off.

The plunger, arms and blades [close with the ring](research/astra4-20261219-1117.md), even on offbeats. Every armour hit gives the breaker another swing. The giant in the last drop closes its blades every second beat. Reduce Motion holds the contacts open and stops the rotor.

Compare `kinds-copper-circuit-mono.png` 150 ms early with `kinds-copper-circuit-closed.png` at the shot and `kinds-copper-circuit-still.png` at the same instant with Reduce Motion. Look for the breaker in `boss-copper-circuit-fight.png` and its burst in `boss-copper-circuit-dead.png`.

## Undertow

Above the sea bed, the [anglerfish](../crates/quest/src/enemies/undertow.rs) carries a bright lure over a row of teeth. The squid draws its two hooked tentacles together on each beat. The sea turtle takes two beats per stroke, folding its flippers back as it lifts them.

The armoured pufferfish swells every two beats. Its eyes peek over the steel and the last plate hides its puckered mouth. The giant in the final drop takes a whole bar to puff up and settle. Reduce Motion holds the pufferfish still and leaves the tentacles and flippers spread.

On the right bank, where the shared boulder stack stood, a [giant clam](../crates/quest/src/terrain/structures/clam.rs) lies on a reef rock between two corals. At rest it is shut, with a thin line of light where its lips meet. In a drop it gapes towards the player, its lid stepping up from the hinge, and shows a lit pearl while the corals' tips light.

Compare `kinds-undertow-mono.png` and `kinds-undertow-still.png` at ring closure in the stereo gallery. Look for the giant behind the targets in `boss-undertow-fight.png` and its burst in `boss-undertow-dead.png`.

## Parallax Engine

Above the steel plates fly [four railway machines](../crates/quest/src/enemies/parallax.rs). The semaphore lifts its striped arm as the timing ring closes, even on offbeats. Look for the boiler’s twin pipes and the three spokes turning behind the flywheel’s face.

On the left bank, where the ruined temple stood, a pithead stands: a steel headframe with a low wheel and a high wheel, an engine house and a chimney. At rest the wheels are pale rings, the low wheel's cage stands at the landing and the high wheel's near the top. In a drop the two cages have passed each other, the wheels and cages light, and every window of the engine house burns.

On the right bank, where the ruined keep stood, a [water tower](../crates/quest/src/terrain/structures/tank.rs) stands: a round riveted tank with three pale hoops on a braced steel trestle, a ladder up the near leg, a stepped roof with a lamp, and nearer the way a water crane. At rest the crane's arm is stowed along the way and the float on the tank's gauge sits low. In a drop the arm swings out away from the way and pours, the float has run up to the top, the gauge and float light and the lamp grows. It stands beyond the field, at the right of the view.

The armoured locomotive keeps its cab level. Its two side rods run a quarter turn apart, making a full turn every two beats. The giant in the last drop takes a bar. Reduce Motion stops the rods and flywheel and holds the signal arm horizontal.

Compare `kinds-parallax-engine-lift.png` 125 ms before the shot with `kinds-parallax-engine-mono.png` at the shot and `kinds-parallax-engine-still.png` with Reduce Motion. Check the cab lights above the armour and the next target through the burst in `boss-parallax-engine-dead.png`.

## Moth Parade

An iron [bandstand](../crates/quest/src/terrain/structures/bandstand.rs) stands on the right bank where the ruined keep was, across the way from the great lamp: a stone plinth on a pale step, eight slender pale columns with a low rail, a stepped dark roof with a valance under its eaves and a lantern on top. At rest the lantern and two eave lamps burn and the valance is pale; in a drop the band has struck up: every eave lamp burns, the valance is lit and the lantern grows. It stands beyond the field, at the right of the view.

[Four moths](../crates/quest/src/enemies/parade.rs) fly through the night wood. The luna trails two tails. The hawk moth folds its striped wings into a triangle. The plume moth spreads a narrow fringe on either side. The Atlas moth wears steel plates below its eyes and has a hook at each wingtip.

The luna, plume and Atlas [follow the shuffle](research/astra4-20261219-1152.md). Their wings lift and sweep back through the long eighth, then return in half the time. The giant Atlas in the last drop takes two beats per stroke. Reduce Motion holds the wings level.

Compare `kinds-moth-parade-mono.png` at the shot with `kinds-moth-parade-still.png` in Reduce Motion. Look for the giant behind the twins in `boss-moth-parade-fight.png` and the next target in `boss-moth-parade-dead.png`.

## Second Wind

A [tower mill](../crates/quest/src/terrain/structures/mill.rs) stands on the left-hand down, whitewashed, with a dark reefing stage, a boat cap and a fantail. Its sails face the player: at rest a bare pale X of stocks and hemlaths; in a drop they open as a cross, cloth spread and stocks lit, with a lamp on the boss. It stands beyond the field, high at the upper left of the view.

Further along the same down, where the shared viaduct stood, is a [lookout](../crates/quest/src/terrain/structures/lookout.rs): a whitewashed watch hut on a chalk plinth with a glazed lookout room under a dark roof, and nearer the way a tall mast with a yard of signal flags and a windsock at its head. At rest the sock droops down the mast, the flags hang limp on their halyards and one pane is lit. In a drop the second wind gets up: the sock streams out straight away from the way, striped with light, the flags fly out full, and every pane and the masthead lamp burn. It stands beyond the field, at the upper left of the view.

The chalk downs above the inlet have [their own creatures](../crates/quest/src/enemies/downs.rs) in place of the owl, sprout, fish and hopper they used to borrow. A herring gull looks at you over a beak of trim, with a band of trim across its chest, and beats its long, dark-tipped wings once every two beats. A diamond kite has its cross spar in trim and a tail with a bow that swings below it like a pendulum. A sheep looks out of its fleece between ears of trim, over a collar of trim. It does not sway: just after each downbeat, in the same gust that turns the mill's sails, it leans into the wind and hunkers low, then stands up again well before the next bar. The whole flock leans the same way. The armoured one is a tower windmill with two windows for eyes, a reefing stage of trim round its middle and a door. Its four sails rest as an X behind the cap and turn a quarter in a gust just after each downbeat, so the mill shows the bar line, also across the song's change from 105 to 140 BPM. On the giant in the last drop they turn once every two bars. All moving parts sit behind the bodies, so nothing crosses the ring or reaches the hand marks. Reduce Motion holds the wings, tail and sails still and the sheep upright. Each common one keeps the draw budget of the species it replaced. The mill has one more instance than the hopper, but the set draws fewer instances than before because the sheep has no moving parts. Check `enemies.png`, `kinds-second-wind-mono.png` and `boss-second-wind-fight.png`.

## Night Courier

A [block of flats](../crates/quest/src/terrain/structures/flats.rs) stands on the left bank where the ruined temple was: dark walls under a pale cornice, rows of windows towards the way and the player with about a third lit, a fire escape zigzagging up the side over the way, and a water tank on legs on the roof. At the front of the roof a neon sign faces the player, four chevrons one over another. At rest only the lowest burns and the other tubes stand pale; in a drop the riser has climbed, all four burn, and every window is lit. It stands beyond the field, high at the upper left of the view.

The city at night has [its own street life](../crates/quest/src/enemies/courier.rs). An alley cat sits up in a collar of trim and swishes its tail every two beats. A pigeon beats grey wings on each beat. A traffic signal looks out from under its cap, its lamps lit down the middle. It hangs on its wire and swings across, not crouching: the break's snare on the second and fourth beats kicks it one way and then the other, and it settles before the next; neighbours swing the mirror way, never further than the sway all creatures share. The armoured one is the night tram: eyes behind the windscreen, low headlamps, and a pantograph that snaps up to the wire on each beat and sinks back. On the giant in the last drop it touches every second beat. All moving parts sit behind the bodies, so nothing crosses the ring or reaches the hand marks. Reduce Motion holds the tail, wings and signal still and leaves the pantograph down. Each one keeps the draw budget of the species it replaced. Check `enemies.png`, `kinds-night-courier-mono.png` and `boss-night-courier-fight.png`.

Behind the railway on the right bank, where the ruined keep stood, is a [gasholder](../crates/quest/src/terrain/structures/gasholder.rs). It has a round guide frame of eight columns and three girder rings, and inside it a bell of two telescoping lifts on a low tank, all built from voxel discs. This is the riser of the song's signature. At rest the bell sits down in its tank behind the train, so the frame stands empty and only two warning lamps burn. In a drop it has risen to the top ring, its two cups glow and every column's lamp is lit. It stands high at the upper right of the view, beyond the field.

## Tin Carousel

A [carousel](../crates/quest/src/terrain/structures/carousel.rs) stands on the left bank where the ruined keep was: a dark drum, a centre column, and a canopy in three striped steps under a pennant, with a striped valance along its eave. On its near side six horses face the way round, each on its pole. At rest the ride is stopped and they stand level on dark poles; in a drop it runs, they rise and fall in threes, their poles gleam, the valance becomes a row of bulbs and the finial lights. It stands beyond the field, at the upper left of the view, and keeps the fairground's tents, wheels and swing ships clear of it.

On the right bank, where the viaduct ran, a [roller coaster](../crates/quest/src/terrain/structures/coaster.rs) climbs a lift hill on dark trestles, crests about 10 m up and drops back to the bank by the end of the piece: a cranberry track with a peach tie every 4 m. Its train of three cars is the carousel's "in threes" again. At rest it waits at the foot of the lift with dark headlamps; in a drop it is over the crest, one car rising, one on top and one falling, and the headlamps and the trestles' lamps are lit. It stands beyond the field, at the upper right of the view, along the whole piece.

On the left bank of the last piece, where the last ruined keep stood, is a [helter-skelter](../crates/quest/src/terrain/structures/helter.rs): a square dark tower 11 m to its gallery, with a striped slide wound round it two and a half times, three parts to a side, from the gallery down into the bank on the side facing you. Four posts carry a stepped, striped roof with a pennant. Its three riders are the song's "in threes" once more. At rest they wait on the gallery's near edge and the slide's bulbs are dark; in a drop one is near the top, one half way and one near the foot, all on the near side, and the bulbs along the lip and the finial are lit. It stands beyond the field at the upper left of the view and keeps the fairground's tents, wheels and swing ships clear of it.

The fairground holds [four wind-up toys](../crates/quest/src/enemies/tin.rs). The tin bird turns the key in its back half a turn per beat. A carousel horse faces you, its pole through the forelock, and rocks on it: level as the carousel's horses top out every second beat, head dipped towards you at the bottom. A drum has its sticks over the rim and crouches to the waltz's oom-pah: hard on the beat, lighter on its last third, still while the music box rings between. The armoured carousel has a canopy over a drum, with a horse on a pole at each side, behind the ring. The horses top out every second beat, and once a bar on the giant in the last drop. Reduce Motion holds the key still, the horses level and the drum square. Each toy keeps the draw budget of the species it replaced. Check `enemies.png`, `kinds-tin-carousel-mono.png` and `boss-tin-carousel-fight.png`.

In the stereo gallery, compare `enemies.png` with `kinds-ember-relay-mono.png` for the hand marks and armour, then `boss-ember-relay-fight.png` with `boss-ember-relay-dead.png` for the final hit.
