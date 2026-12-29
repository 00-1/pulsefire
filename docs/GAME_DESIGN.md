# Pulsefire game design

2026-12-18 · Claude worker 1 · Design target, not yet playtested. All numbers are starting defaults chosen to be tunable. None has been validated on a headset. [Architecture](ARCHITECTURE.md) and [foundations research](research/00-foundations.md) take precedence on timing and engine questions.

## 1. Pitch and pillars

**Pulsefire** is a stationary VR rhythm shooter. Glowing targets drift out of a dark arena and lock into place on the beat. You fire with either hand, and every hit adds a note to a song the game synthesises live. The rhythm-shooter genre is familiar, but Pulsefire shares no music, layouts, characters or look with existing games. All of its music and sound comes from its own synthesiser.

| Pillar | What it means in practice |
| --- | --- |
| **Every shot answered within one frame** | A trigger edge produces a sound, a haptic pulse and a light flash. The audio command is queued before the next mixer burst, and the visual appears on the next displayed frame. Feedback never waits on judgement bookkeeping. |
| **The audio clock is the referee** | [Two times for one shot](ARCHITECTURE.md#two-times-for-one-shot) maps button edges and tracked poses to song frames. Replaying the same ordered inputs at those frames must reproduce the score. |
| **The music is the level** | One sequencer schedule drives the drums, the target times and the light pulses, so nothing can drift apart. |
| **Comfortable and readable** | The land glides straight towards the player at a constant speed, 3 m a beat and even within each beat also in a shuffle (`TempoMap::even_beat_at_seconds`): no turns, no acceleration (Second Wind's one change of tempo is a single step), and no walking by stick. Reduce Motion stops it. Play works seated or standing. Only imminent targets are bright, and the arena stays dark. |
| **Honest feedback** | Every judgement shows whether it was early or late and by how many milliseconds (optional). Calibration is fast and visible. |

## 2. Core loop

Calibrate once. Then pick a song and difficulty, play for 2–3 minutes, see the grade, and unlock more songs and cosmetics.

The **arena** is a fixed space. The player stands at the origin, and a calibrated forward direction is set at song start. Targets come from a **spawn shell** 24 m away and travel straight to a **lock point** on the **strike shell**, a sphere 7 m from the head origin. A target reaches its lock point exactly at its note time. It holds there through the late window, then dissolves.

**Lock points** sit on a 7 × 4 grid of angular cells:

* Columns `a`–`g` are at −36°, −24°, −12°, 0°, +12°, +24° and +36° of yaw.
* Rows `1`–`4` are at −10°, +2°, +14° and +26° of pitch, measured from eye height.
* In seated comfort mode the grid compresses to ±24° yaw and −14°…+14° pitch.

Fractional cells are allowed in charts (`c2.5`).

**Score HUD.** Score, combo, multiplier and life sit below the grid. The HUD moves closer to clear the floor while keeping its angular size (about 3.2 m away standing at 1.6 m eye height, 2 m seated at 1.2 m). REPLAY, LOOP and tutorial labels follow it. Digits, signs, life bar and progress line have a thin dark edge (`quest/src/game/hud_back.rs`), so bright ground running past behind them does not swallow them.

A thin **progress line** under the life bar fills until the last note. Tutorial, section loops and calibration have none, and the judge overlay's strip replaces it.

**Best pace.** On a full-speed run of a whole song with a saved best replay, the points ahead of or behind that best at the same place in the song show right of the score (green +, orange −, gold once the best score is beaten). Both runs count a target only once it can no longer change, so the number never flickers with early or late hits. Results show the final difference. When another player holds the chart's crown (see Players) and the run could take it, their run is raced instead, underlined in their colour.

The raced run also shows in the world (`quest/src/game/rival.rs`). Its hits are faint lines in the crown holder's colour, or pale for the player's own best. They start a fifth of the way out and stop short of the target. An early shot waits for the beat, so it never tells the player when to fire. They are left out when that run had its targets elsewhere (seated, hand bias, MIRROR). Blocks on the front rim of the platform show the lead: to the right ahead, to the left behind, up to six at 8% of the raced score, in the colours of the number. REDUCE MOTION leaves both out.

**Approach.** Targets travel at constant speed along a straight radial line. Approach time (spawn lead) depends on difficulty: Easy 1.80 s, Normal 1.50 s, Hard 1.25 s, Expert 1.05 s. Lead is defined in seconds, not beats, so readability stays constant across BPMs. The player may scale it by ×0.8–1.3 in settings. Scores at non-default speed still count.

**Swoops** (`quest/src/game/swoop.rs`). In drops the targets wheel in from 10° to the side: one bar's from the left, the next bar's from the right. The halves of a twin start closer together and open. A hold's head stays on its tube. All are on their own line after 40% of the approach, at least 0.48 s before their beat. This is drawing only: judging, charts and replays do not change. Mines always come straight. So does everything in FADE (it is played from memory), the tutorial's lessons before MIX and Reduce Motion. MIX swoops the bars before its boss (`game/src/tutorial/mix_swoop.rs`). The boss throws its own targets.

**Timing ring.** A thick band closes onto a fixed rim on the beat. The next beat has the clearest band. Four bright square corners mean a shot counts now. They appear at the first Good frame and stay through the last. The light peaks on the beat. The band starts at 60% of the approach, between 0.5 and 1 second out, or 0.5 seconds for pips. Mines have neither cue.

**Room to aim.** Words give way to targets in either eye. Within 140 ms a new hit skips its word and a warning replaces the previous word. A broken line under the combo marks a reset.

### Target types

| Type | Chart kind | Hand | Visual read | Rule |
| --- | --- | --- | --- | --- |
| **Pulse** | `tap` | Either | A near-white creature of the song's biome | One shot inside the window. |
| **Left / Right** | `tap` with `L`/`R` | That hand only | Body in the hand colour (default cyan L, amber R) plus a shape cue: L has a bar on its left side, R on its right | A shot from the wrong hand passes through, plays a low knock and counts as a stray. |
| **Twin** | `twin` | Both | Two hand-coloured creatures on a chain whose links light up in turn; while they wait, both halves lean towards each other on each beat and straighten for their own (`quest/src/game/twin_lean.rs`) | Both hands must hit within 60 ms of each other *and* each inside the window. Judged as one note at the worse of the two grades. |
| **Sustain beam** | `hold` | Either or L/R | A creature with a long jointed body that runs to an end node, possibly along a path of cells; while it waits, a swell runs down its body on each beat, widening the joints but never moving the path (`quest/src/game/slither.rs`) | Hit the head, then keep the trigger held and the ray inside the tube (radius 0.30 m) until the end. A hold tick scores every 1/8 beat; each held tick but the last sheds a few flakes from the joint the cursor swallows, back over the traced path (`quest/src/game/gnaw.rs`). Releasing more than 1/8 beat early, or leaving the tube for more than 150 ms, breaks the hold but does not count as a Miss. The rest of the body then falls apart in grey from the hand outwards, within 0.35 s. Time outside the tube in the hold's first 200 ms is not counted (reaction time to the cursor starting to move). |
| **Burst** | `burst` | Either or L/R | A creature leading a row of 2–8 mites, step 1/8 or 1/16 beat | The head and each pip are separate notes with their own windows. Pip hit radii are 0.9× the head radius on Easy and Normal, 0.8× on Hard and Expert; while it waits, a surge runs from the head down the line of mites on each beat, each tipping along the line towards the next, then straightening for its own beat (`quest/src/game/surge.rs`). |
| **Armoured** | `armour` | Either or L/R | The biome's heavy species behind steel plates, one for each hit after the next | Stays at its lock point and takes 1–3 more hits, an eighth note to two beats apart. The first hit scores as a head, later hits as pips. All use the full radius. A missed beat costs that hit only. Each decided beat sheds a plate: a hit flings it out to the side of the field, tumbling, and a miss lets it slip and drop; it is gone within 0.45 s (`quest/src/game/shed.rs`). A pause holds a falling plate, and a resume's count-in does not drop it again. Reduce Motion and FADE shed none. A stray through the body briefly dulls any plates left. |
| **Splitter** | `split` | Either or L/R | A creature with a mite on each shoulder: each on the side it will fly to, the one shot first larger | The hit frees the mites: they cross to the two sides and are shot one and two steps later. A miss frees them as well. Small radius, as for pips. On the beat each leaves from the shoulder it rode on, at its riding size, and eases to its own place and size before its window opens. After an early hit, or a pause rewind to before the beat, both stay on their shoulders until they part (`quest/src/game/split.rs`). |
| **Shielded** | `guard` | Either or L/R | Leans out from behind a tall shield; a bright diamond is its weak spot | Only the weak spot can be hit (0.925× the radius on Easy and Normal, 0.85× on Hard and Expert). It sits on the note's cell and wears the ring. A shot at the shield is a stray, but it rings off the steel: a pale spark ring on the shield and a firmer buzz than other strays, under the same clink, and the shield rocks back on its foot (about 18°) and springs upright within a quarter second (`quest/src/game/deflect.rs`). A hit on the weak spot drops the shield: it falls flat over its foot towards the outside of the field and shrinks away within 0.5 s (`quest/src/game/topple.rs`); a miss leaves it behind, greyed, to drop straight down while its owner flees. Reduce motion keeps it still and drops none, as does FADE. A pause holds a falling shield, hit or missed, and a resume's count-in does not drop it again. A pause also holds a struck shield mid-swing, and a resume's count-in does not rock it again. |
| **Void mine** | `mine` | — | Nearly black faceted shell in a slow violet X, with no ring (a closed ring means shoot). One or the other stands out from any sky. It drifts 15% slower than notes | Do not shoot. A hit costs health and breaks combo. A dark sign with a pale stop bar covers its centre. Left alone, it shows a quiet check and AVOIDED by the life bar and scores nothing. Its X folds away unless Reduce Motion is on (`quest/src/game/aftermath.rs`). With a gun aimed at it, its X grows a third longer and snaps open and shut, never brighter (`quest/src/game/bristle.rs`). |

**Enemies** (2026-12-19, Claude worker 1; `quest/src/enemies.rs`). Every target is a voxel creature or machine. Each biome has three common species and a heavy one. [Glasswork’s four rays](LOOK.md#glasswork) live only in its glass canyon. The body is in the hand's colour, or near white for either hand; wings, legs and gears are in a second colour that is never close to a hand's. They face the player and move on the beat, but the body never leaves the judged point. What tells the kinds apart is the same everywhere: the body colour, the side bar, the ring, steel for armour and shields, and the X of a mine. Shells from REWARDS are worn on top: a ring, four cubes, or a crystal. In Tin Carousel a lone horse rocks on its pole, head dipping at the bottom of the ride, and the drum crouches to the oom-pah (`quest/src/enemies/tin.rs`). In Night Courier a traffic signal swings on its wire, kicked by the snare on 2 and 4, one way then the other; Reduce Motion leaves it still (`quest/src/enemies/courier.rs`).

**Boss** (`quest/src/boss.rs`). For the last eight bars of a song's last drop the heavy species rises, giant, behind the targets. They come out of it and are on their own lines after 40% of the approach. As each one leaves, the boss pitches its top towards the player (0.14 rad, peaking 75 ms in and upright again by 0.3 s, `LUNGE_SECS`), so every throw is seen to come from it; throws close together keep it leaning without snapping back. It follows the song clock, so a pause holds it and WATCH shows the same. So does all the fight does to it (flash, stagger, ringing plates, falling plates, turn and sink): through a resume's count-in it waits as the pause left it and goes on past that point. They are the chart's notes, with the usual score; armoured, splitting and shielded ones are 1.6 times as likely there. Each hit wears down the plates around it: a plate that comes off is thrown to its side and drops away, tumbling and shrinking, for 0.9 s. Each plate that comes off clangs, lighter than the stagger, from the side it was on. The hit that brings it half way to bursting staggers it: it rears back on its centre, its top tipped 0.3 rad away from the player, and settles over 0.7 s, while extra debris flies off and both hands get a firm pulse, so the player knows the fight is going their way. With 60% of them it bursts on its last note; otherwise it gets away: it turns its back on the player over 0.6 s as it starts to sink (`TURN_SECS`), so fleeing never looks like a burst cut short. A stray shot that flies through its circle of plates while it fights rings off its armour: the plates still on it shake to and fro along the circle for 0.3 s and their steel brightens (`SHIVER_SECS`), so the player sees that only its targets wear it down; it is still a stray, with the usual clink and buzz. With Reduce Motion the boss brightens and dims in place, loses plates without flashing or falling, does not reel (the pulse stays), lunge, turn away or shake its plates (they only brighten), and leaves targets on their own lines from spawn. It has no part in the score, but results show how the fight ended (Results screen, below) and the `run end` log line ends with `boss=burst` or `boss=fled`. Practising that drop brings the boss back on every loop and on resume, at the chosen tempo. The tutorial's MIX ends on one (`game/src/tutorial/mix_boss.rs`).

### Obstacles

Walls and beams ride in with the land and reach the player on a beat (`core/src/obstacle.rs`, drawn in `quest/src/obstacles.rs`). They are not notes: each run works them out from its chart and arena, so charts and their hashes stay as they are and a replay meets the same ones. An authored chart may place its own with `obstacle` lines (§5); they replace the worked-out ones and keep the same rules: two bars in, never in the last bar, the difficulty's spacing (twice it at LOW, which keeps about every second one), not on a twin or a hold's end, never hiding a target. Seated players get a wall that fits in place of a beam. The game refuses a file if any line would be left out at FULL, standing or seated, with two hands or with 1 HAND on either side (`game/src/authored.rs`).

| Kind | Look | To pass |
| --- | --- | --- |
| **Wall** | A broken lattice of [the biome’s own blocks](research/astra1-20261219-0912.md) over one half of the view, a lit red edge and a white arrow outlined in black towards the open side | Lean 0.18 m to the open side |
| **Beam** | The same overhead, on two posts, arrow down | Duck 0.18 m |

* **Two beats before contact**, a short [sound](research/astra1-20261219-0748.md) follows the arrow towards open space. A low single pulse means lean left, a higher double pulse means lean right and a centred falling pitch means duck. Each reaches both ears and follows the SFX volume. The visual arrow works with sound off. In the last 0.3 s a wall or beam is heard closing in from the side it blocks, ending as it reaches the head (`audio/src/synth/rush.rs`). It takes on its biome as the gunship does: soft and dark over sea and snow, grainy and hard over furnaces and steel; a beam's buzz climbs into its overhead whoosh. The chirp says where, the rush says when. Passing one cleanly gives a rush of air from its side; a beam ducked under sounds darker, its buzz sliding down as it goes behind (`audio/src/synth/overhead.rs`), and its two posts pass with a short thump hard left and right.
* **Judged by the head** on the song clock. Being clear at any moment from 80 ms before the beat to 20 ms after is enough. An untracked head never hits one; nor does a pose the runtime reports as tracked whose numbers are not finite, which also leaves the resting place and the replay alone.
* **Measured from where the head rests** (`quest/src/game/rest.rs`). Small drift still follows the head between obstacles (63% in 4 s). A shift of 8 cm or more held for just over two seconds can move the resting place even during an approach. Only the part held the whole time counts. Sideways and down are separate. Placement freezes 1.1 s before the beat through the decision, so a duck or lean begun three seconds early still works. Staying there for the next one calls for a fresh move.
* WATCH uses the recorded head to place obstacles. It compares the head in the recording with the sample sent to the judge to recognise the old freeze on approach. With no head track it keeps the starting place. Scores still use the saved samples.
* **A hit** breaks the combo and costs the life of a mine; a Full Combo needs none. The colours drain for 0.3 s and a few blocks break off ahead: no flash, and the player is never moved. **A pass** gives a short whoosh, a light tick in both hands and 100 × multiplier, but no combo. A wall or beam that hits breaks under the crunch, in the biome's tone: a wall comes apart, a beam's buzz shorts out (`audio/src/synth/smash.rs`).
* **The edge drawn is kinder than the one judged**: a head that looks clear is clear. Blocks shrink away between 1.1 and 0.4 m from the face.
* **The red edge goes out once the head is clear**: the next wall's or beam's lit edge fades into its blocks over the first 2 cm past the judged line, and lights again if the head comes back. It never dims for a head that would be hit (`edge_out` in `quest/src/obstacles.rs`).
* **Targets stay in sight**: a player who has moved has a clear line to every target and hold due in the last 0.55 s before it passes, from 0.12 s before each is due. None shares its beat with a twin or the end of a hold. A place with no such kind is left empty. Nothing comes in the first two bars or the last one.
* During approach, [small openings in the blocks](research/astra1-20261219-0948.md) keep the centre of each enemy, mine and active hold cursor visible to both eyes, even during a boss throw. The arrow can appear elsewhere on the same obstacle to stay clear. These gaps are for aiming. The red edge still marks which way to move.
* **Mixed up**: the next one is a different kind from the last when one fits within three beats of its place; the same side twice running only when nothing else would leave the targets in sight.
* **How many**: at least 32, 24, 16 or 12 beats apart from Easy to Expert. SETTINGS > COMFORT > OBSTACLES: OFF, LOW (double the minimum spacing, the default), FULL.
* **Seated**: no beams, walls only, and a lean of 0.12 m. Calibration has none, the tutorial only in its DODGE, SLUG and MIX lessons.

### Volleys

Between walls and beams, slow **slugs** are fired at the player (`core/src/obstacle/slug.rs`, drawn in `quest/src/obstacles/slug.rs`). They are obstacles too: worked out from the chart, not part of it, following OBSTACLES (OFF has none), and met again by a replay.

* **Look**: a white core in a turning red shell with a short tail. It gathers for half a second 18 m out, then flies straight at the head and arrives on a beat. No ring: there is no beat to shoot it on.
* **Who fires it** (`quest/src/obstacles/gunner.rs`): a gunship of the biome’s own blocks with red wing tips and one red eye. It swoops in from outside a second before the shot, its eye lights as the slug gathers, the shot kicks it back, and it turns away as the slug lands. Shoot the slug and the shot goes on into the gunship, which breaks too. It has no ring and cannot be shot by itself. Reduce Motion: it grows and shrinks on the spot. It is heard as well: an engine on its side as it comes in, and a low boom when it breaks. Both take on its biome: soft and dark over sea, snow and open downs, gritty and hard over furnaces, coils and steel (`engine_tone` in `quest/src/obstacle_audio.rs`). It changes no score. Its eye whines, rising, for the last 0.4 s before it fires. If its slug is still in the air, it is heard turning away, gone before the slug lands.
* **Shoot it** at any moment of the flight (0.5 m radius, doubled by ASSIST), with either hand, **or move the head** 0.16 m in any direction across its path (0.12 m seated), judged like a wall. Both give 100 × multiplier at the moment it is passed or shot, and no combo. A hit costs what a wall costs. The [SLUG lesson](#lessons-before-a-chart) comes before the first song that has any.
* **A target in its window always takes the shot first**, then a slug, then a mine. Bringing one down is not a stray.
* **Flight**: the fewest whole beats that last at least 2.2 s on Normal, 1.7 s on Hard and 1.4 s on Expert. None on Easy, nor on Normal in the [first six songs](#the-first-hour).
* **Placed** near the middle of the space between two obstacles, at least a beat after the last has passed and four before the next. It stays 9° from every target, mine and hold in view during its flight, there is a moment with no target within 0.2 s to spend the shot, and it never arrives with a twin or the end of a hold. Where nothing fits, none comes.
* **Drawn where it is judged.** Shots meet it on the line to the head’s place at the start. For a player who has drifted, the picture bends from that line to where the head rests, nearly all of it in the near half: 30 cm of drift moves it under 4 cm in the far half.
* **Sound**: a short low bark from its side as it is fired, a crunch when it is shot.
* `judge::RULES` 35; the first Normal songs lost theirs in 37. Older replays meet what they met then.

**Shape rules as implemented** (2026-12-18, Claude worker 4; `pulsefire_core::judge`, CI-tested, not playtested):

* "1/8" for hold ticks, release slack and burst steps means an **eighth note** (240 ticks at PPQ 480); bursts may also step in sixteenths (120 ticks).
* Twin: the first chart cell is the left-hand shell, the second the right-hand one. The first half hit gives feedback only; the pair is scored once.
* Hold tube radius is max(0.30 m, the difficulty hit radius), so Easy's tube is never narrower than its targets. The ray must follow a cursor moving along the path at constant speed from head time to end time.
* A broken hold resets combo and multiplier, ends the Full Combo and costs half a Miss of health; its remaining ticks count 0 accuracy. Pips cost or earn half a note's health.
* The multiplier streak counts taps, heads and Twins; pips and held ticks add combo and points (at the current multiplier) but not streak.
* Auto-charter: holds come from pads and leads of at least one beat; the holding hand gets no coloured notes until half a beat after the end, and the free hand gets notes at least a quarter beat apart. Bursts come from evenly spaced runs. Twins sit on bar downbeats with both hands free, and in some drops on other beats (§5). Easy: up to 4 straight holds and a few armoured targets.

**Hit volumes.** A hit volume is a sphere at the target's position evaluated at the corrected shot time. Its radius is larger than the visual shell, and aim is pass/fail (it does not grade):

| Difficulty | Easy | Normal | Hard | Expert |
| --- | --- | --- | --- | --- |
| Hit radius at 7 m | 0.50 m (4.1°) | 0.42 m (3.4°) | 0.36 m (2.9°) | 0.30 m (2.5°) |

The ray starts at the controller's aim pose at the edge time ([ARCHITECTURE](ARCHITECTURE.md)). An "assist" accessibility toggle doubles the radius and marks the run as assisted.

## 3. Timing and judgement

The frame rate changes the picture, never the score: the same pulls, aim and dodges are judged alike at 72, 90 and 120 Hz and through hitches (`quest/src/harness/frame_rate.rs`).

Judgement windows are symmetric half-widths in milliseconds, measured on the audio clock after the input offset is applied:

| Grade | Easy | Normal | Hard | Expert | Accuracy weight | Base score |
| --- | --- | --- | --- | --- | --- | --- |
| Perfect | ±45 | ±38 | ±32 | ±26 | 1.00 | 300 |
| Great | ±85 | ±72 | ±60 | ±50 | 0.70 | 200 |
| Good | ±130 | ±110 | ±95 | ±80 | 0.35 | 100 |
| Miss (expire) | >130 | >110 | >95 | >80 | 0 | 0 |

Why these defaults:

* Normal Perfect (±38 ms) is about 3.4 frames at 90 Hz. That is achievable once calibrated, yet still meaningful at 16ths of 150 BPM (100 ms apart).
* Good never exceeds half of the tightest note spacing the difficulty allows (§5). That keeps the windows of adjacent notes in one hand from overlapping much.
* Every window lives in a `Windows` struct in the chart's difficulty profile. Authored charts may override them, and tests pin the boundaries (inclusive ≤).

**Combined aim and timing**, per shot edge, in the order defined in ARCHITECTURE "Resolution":

1. Compute `t_shot = song_frame(edge) - input_offset`.
2. Collect the eligible notes. A note is eligible if it is not consumed, its hand matches, `|t_shot - t_note| ≤ Good` and the ray intersects its hit volume at `t_shot`.
3. Pick the note with the smallest |error|, breaking ties by lower note ID, then twin half or pip number. With aim assist, a note met inside its normal hit volume comes first. Consume it and record the signed error (negative = early) and the grade.
4. A **stray** costs 1 health on Hard or Expert and leaves the combo alone. A shot through a visible target says EARLY or LATE, or WRONG HAND inside the window. A late shot can still refer to the target during the 50 ms grace. This changes no judgement.

**Slugs, then mines,** are tested only if no note was eligible. A shot never both hits a note and detonates a mine.

**Expiry.** A note expires as a Miss once `now > t_note + Good + late_grace`, where `late_grace` is 50 ms and allows for delayed sync. Edges are processed before expiry in each tick.

**Multi-hand rules:**

* Each hand has its own trigger gate ([trigger research](research/astra-20261218-1100.md)), so holding one trigger never hides the other.
* Same-sync edges are processed in time order, then left before right.
* Two hands can consume two different notes at the same instant.
* A Twin needs one shot from each hand.

**Early/late display.** Optional signed milliseconds under the score include aimed timing mistakes. Only judged hits feed the results histogram.

## 4. Scoring, health and grades

* **Points** use the multiplier before the hit. Heads and complete Twins use the table in §3. Burst pips, splitter shards and extra armour hits pay 100/70/35 for Perfect/Great/Good. Each held tick pays 20.
* **Bullseye:** a shot that passes within 40% of the hit radius from the target's centre pays half the hit's points again (450/300/150). Heads and complete Twins only, and a Twin needs both halves. Accuracy, grade, combo and health ignore it. Aim assist gives it up. Replays from before rules 33 score without it.
* **Combo** grows with every such hit or held tick. Only heads and complete Twins advance the multiplier. After 10, 30 and 60 of these, the next hit pays ×2, ×4 and ×8 respectively.
* **Reset** on a miss (including a pip), broken hold, mine hit or obstacle collision. Combo returns to zero and the multiplier to ×1. Dropped ticks after a break or missed head do not reset it again.
* **Overdrive:** 32 heads or complete Twins hit at ×8 fill a charge. A reset empties a part-filled one, but a full one waits until it is spent. **A or X** spends it: targets pay double (×16) from the press to the end of that beat and for four bars more. Nothing fills meanwhile. It works in every mode but the lessons (the OVERDRIVE lesson hands one over), with either hand, so it needs no second controller. Accuracy, grade, combo and health ignore it. The press counts from the button's own time, within the poll that saw it, also while the audio clock is away. One that comes with the shot that fills the charge spends it. It is recorded (`InputKind::Overdrive`, replay v10, rules 36), so replays, WATCH and best pace score it exactly. It settles no earlier than any other frame would, so a shot still on its way from the other hand counts.
  * **Seen and felt** (`quest/src/game/overdrive.rs`): gold blocks fill along each gun. When full, they beat with the song, root and fifth sound, and the button's letter (X left, A right) floats over each gun. Spent, a gold edge round the platform and the blocks run out with the time left, and the HUD shows ×16. Reduce Motion keeps the gold steady.
* **Accuracy** averages heads, Twins (once), pips, splitter shards, extra armour hits, scheduled ticks and mines hit. Perfect or held earns 100%, Great 70%, Good 35%, everything else in that list zero. Ignore strays, avoided mines and all obstacle outcomes.
* **Full Combo** requires a clear without a reset. **Perfect Run** also requires at least one Perfect and no Great or Good. A collision can leave accuracy at 100% and still cost S+. On results the wall icon shows collisions, or a gold check if you dodged them all.

### Reading the verdicts

Beside the life bar, a check means success and an X means a mistake. A plus or minus shows which way life moved. A mine or collision shows the actual change after limits, or LIFE LOST in 1 LIFE, and COMBO 0 if a streak broke. Movement arrows and their answers take priority. A mine hit or collision takes priority over a nearby avoidance for 0.65 s. No extra points or sounds for avoiding a mine.

First-play estimates from the code. Y means likely clear, ? means easy to confuse, N means no clear cue. The columns ask whether the player can tell good from bad with sound off, by sound alone, and with both but without reading. They do not test recognition of exact grades.

| Event | Muted | Sound only | No reading | Main clue or gap |
| --- | --- | --- | --- | --- |
| Perfect, Great, Good and bullseye | Y | ? | Y | Burst and pitch vary. Good can sound like a miss |
| Miss or wrong hand | Y | Y | Y | Fall or stray, sweep or clink |
| Twin half or pair, burst, split | ? | ? | ? | A part can succeed alone |
| Hold tick, finish or break | ? | Y | Y | Pulse, ring or collapse |
| Stray, shield or armour deflection | Y | ? | Y | X even when steel sparks |
| Armour hit or miss, shield dropped | ? | ? | ? | Fall and knock can look alike when still |
| Mine shot | Y | Y | Y | X, crunch and long buzz |
| Mine avoided | Y | N | Y | Quiet check |
| Wall or beam, hit or clear | Y | Y | Y | Cross or tick, crunch or air |
| Slug shot, dodged or hit | ? | ? | ? | Check for a shot, quiet dodge easy to miss |
| Combo and multiplier up or reset | ? | ? | ? | Digits, milestone chord, long streak loss louder |
| Life down or up | Y | ? | Y | Minus or plus. Small gains have no separate sound |
| Critical life and recovery | ? | Y | Y | Heartbeat and music opening up outside No-Fail |
| Overdrive full, spent, denied or over | ? | ? | ? | Blocks and tones need learning |
| Boss plates, stagger, burst or escape | ? | ? | ? | Breaks or turns away. Still mode loses movement |
| Lesson pass, retry or move on | Y | ? | Y | Check, X or arrow. Click is neutral |
| Fail or clear | Y | Y | Y | Dissolve and muffled music versus finish |
| Results, stars, unlocks, medals, missions, best | Y | ? | Y | Stars and bells. One phrase can cover several rewards |
| Grade, rank, pace and section comparisons | ? | N | ? | Letters, numbers and signs need context |

### Grades

| Grade | S+ | S | A | B | C | D | F |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Accuracy | ≥ 98% and FC | ≥ 95% | ≥ 90% | ≥ 80% | ≥ 70% | < 70% | Health reached 0 |

### Health

Health runs from 0 to 100 and starts at 60.

| Event | Easy | Normal | Hard | Expert |
| --- | --- | --- | --- | --- |
| Perfect / Great / Good | +2 / +1.5 / +0.5 | +2 / +1.5 / +0.5 | +1.5 / +1 / +0.3 | +1 / +0.7 / 0 |
| Miss | −4 | −6 | −8 | −10 |
| Mine hit or collision | −6 | −10 | −12 | −15 |
| Stray shot | 0 | 0 | −1 | −1 |

Pips, splitter shards and extra armour hits apply half the listed note change. A broken hold costs half a Miss. Ticks never change health.

**Fail.** At 0 health the music low-pass sweeps down over 1.5 s, the targets dissolve and the results screen shows F.

**No-Fail** is a song-select modifier. Health is shown but clamped at 1. The score is saved with a "NF" badge and earns at most 1 star (a clear). A No-Fail run that hits under a quarter of the targets earns none and is not cheered: otherwise an idle headset could unlock every song. The advice after it is the one for a failed run. Practice tempo (§10) saves no score.

**The first song cannot throw a player out.** Until a new player has earned a star, an Easy run that reaches 0 health becomes a No-Fail run there and plays on (`FrontEnd::spares`). It is saved as NF. A run that never gets to 0 counts in full.

**Who gets through,** by simulated players with five runs of every song (`cargo run --release -p pulsefire-sim -- clears`, 20 Dec, before charter release R3):

| Share of targets hit | Easy | Normal | Hard | Expert |
| --- | --- | --- | --- | --- |
| All runs cleared | 76% | 87% | 96% | 98% |
| Some | 65% (38 of 60) | – | 89% (52 of 60) | 91% (19 of 60) |
| None | 33% | 67% | 76% | 77% |

At OBSTACLES LOW, the default, the clears are the same except at the edges: the Easy novice clears 31 of 60 runs instead of 38, the Hard regular 49 instead of 52, and the Expert good player 18 instead of 19 (`pulsefire-sim clears`, last two columns).

## 5. Difficulties and charts

| | Easy | Normal | Hard | Expert |
| --- | --- | --- | --- | --- |
| Minimum same-hand spacing | 1 beat | 1/2 | 1/4 | 1/8 (1/16 inside bursts) |
| Minimum any-hand spacing | 1/2 | 1/4 | 1/8 | 1/16 |
| and at least, whatever the tempo | 250 ms | 160 ms | 75 ms | 55 ms |
| Salience threshold | 3 | 2 | 1 | 0 |
| Notes/sec cap in drops (over 2 s) | 2.0 | 3.5 | 5.5 | 8.0 |
| Hand-coloured share | 0% (all Pulse) | 30% | 60% | 80% |
| Armoured / splitters / shielded | 1 extra hit / none / none | 1 extra hit / yes / few | ≤2 extra / yes / yes | ≤2 extra / yes / yes |
| Twins / bursts / holds / mines | none / none / ≤4 / none | few / 2–3 pips / yes / none | yes / ≤5 pips / yes / light | yes / ≤8 pips / yes / yes |
| Max angular jump between consecutive same-hand notes | 24° | 36° | 60° | 72° |

**One schedule, thinned.** The sequencer generates the song as tick-stamped events. Each event that could become a target carries a **salience**:

| Salience | Events |
| --- | --- |
| 3 | Bar downbeats and phrase-start kicks |
| 2 | Backbeat snares and accented lead notes |
| 1 | Other kicks and off-beat bass |
| 0 | Hats and ghost notes |

The **auto-charter** is a deterministic function of (song seed, difficulty):

1. Take events at or above the salience threshold.
2. Merge events with the same tick.
3. Enforce spacing and density caps on whole sets of like-placed events (same kind of section, same bar of the four-bar phrase, same offset): higher salience first, then the stronger beat. The last of several drops counts as its own kind of section, so it gets its own thinning, colours, shapes and figures (the tutorial's song repeats instead). In drops Easy also takes the tune's beats, and the drums' every other bar.
4. Assign hands and lanes a phrase at a time, so the same music gives the same pattern:
   * hands take turns, and every other phrase answers the one before as its mirror image
   * the columns come from the phrase's figure (Choreography, below)
   * the tune's rows follow its pitch, also where a drum shares the tick; a step of the tune too small to change the half row still moves its target half a row its way, on every difficulty. Kicks, bass and snares keep their own height, moved by the figure
5. Turn sustained pad or lead notes ≥ 1 beat long into holds (the free hand plays on alone), and brisk runs that are not the tune into bursts inside one bar. The chart's holds are shared out by section length, so verses cannot use up the drops' holds (`Song::hold_budget`).
   Then fold evenly spaced taps, at least 0.26 s apart, into armoured targets and splitters (same shots, same sounds), and put a shield on some single taps. On Easy an armoured target gets its second hit from the next beat instead.
   Then break up what is still monotonous (`audio/src/song/runs.rs`): after 16 plain taps in a row on Normal, or 12 on Hard and Expert, one becomes an armoured, splitting or shielded target, whichever the chart has fewest of. Taps played during a hold and the song's signature moment do not count. Easy is left alone. Hard and Expert then get at least four armoured and four shielded targets, and four splitters where the music leaves room. In songs whose eighths are too fast to hit one enemy on, armour takes two beats from one hand while the other shoots the tap between them, and a splitter's two come a beat apart with the other hand's taps between, at least two columns away. Splitters are placed first, as they need the longest runs. Copper Circuit on Expert has only one and Static Bloom on Expert two. Static Bloom on Expert, sixteenths throughout, has only two armoured.
   Keep the first eligible downbeat Twin. Spend the remaining quota where the most four-bar phrases separate it from another selected downbeat Twin, preferring more time for the hands to arrive and leave. On Hard, first prefer places with fewer than two drop doubles within a bar either side. Expert allows those clusters.
6. Place mines where a hand goes (Hard and Expert, `audio/src/song/mines.rs`):
   * on rests at least a quarter beat from every shot, including individual burst pips, and three quarters of a cell (9°) from any shot or hold due within half a second, so that a slightly wide shot never sets one off. This also holds in the narrower lanes of 1 HAND
   * a **gate** is two mines round a plain target in a drop (side by side, above and below, or aslant), due up to a beat after it, so they still hang there as it is shot. At most one per 8 bars of a drop on Hard, 4 on Expert. Tin Carousel on Expert has no rests for one
   * a single mine takes the free cell nearest to the way a hand goes, from its last shot to its next, among the middle five columns and rows 1.5 to 3.5
7. A burst that would open beside a shot its hand fired under 0.3 s before goes to the other hand, mirrored, when that hand has rested 0.4 s and can reach it (`audio/src/song/hand_off.rs`; coloured bursts stay). On Expert, a burst of six pips or more breaks after its first half; after a short breath the rest comes back mirrored from the other side (`hand_off/answer.rs`). Then aim each burst or splitter toward the next target on its starting side within two beats. For splitters, swap the shard order or tilt the pair (0.8 cells across and 0.6 up or down per shard) only for a shorter return. Keep the two-cell span and check both waiting shards against mines and incoming targets. For bursts, try eight directions at half a cell per pip. Keep the inward sweep unless a clear path shortens the return or clears an overlap at equal distance. Check every pip against heads, both twin halves and mines through one beat after the burst, leaving half a cell of space on new paths.

8. On Easy and Normal, the first armoured target, hold, twin and so on comes alone: no single target within two beats of it.

#### The first hour

Easy teaches taps, holds, armour, walls and beams. On **Normal** each song then adds at most one thing, in setlist order (`audio/src/song/ramp.rs`):

| Song | New on Normal |
| --- | --- |
| Glasswork | L R colours |
| Ember Relay | twins |
| Static Bloom | splitters and shields |
| Copper Circuit | bursts |
| Parallax Engine | slugs (`NORMAL_WITHOUT_SLUGS`, `core/src/obstacle/slug.rs`) |
| The next song | the OVERDRIVE lesson, no new notes (`game/src/tutorial/overdrive.rs`) |

Until then those sounds are taps, or armour where a row of taps gets long. So PLAY never puts more than one lesson before a Normal song played in order. Hard and Expert have everything from the first song: whoever picks them asked for it. The other rules of this section hold as before.

**The drop is the peak.** Outside drops a chart gets less (`Rules::cap`, `Rules::jump`):

| | Drop | Verse, build | Intro, outro | Break |
| --- | --- | --- | --- | --- |
| Share of the notes/sec cap | 100% | 65% | 60% | 50% |
| Share of the angular jump, Hard and Expert | 100% | 65% | 60% | 60% |

Twins also open only two columns a side outside drops. Some drops are big in sound but have few notes. If a song's drops have at most a tenth more notes per bar than its busiest verse or build, they also take events one salience lower (not on Easy). Both hands then shoot together as twins: on the backbeats in the second half of each phrase, on Expert on its third beat too, and in Expert's last drop on every beat. Hard does that too where its drops use less than three quarters of the cap.

The **rating** (`core/src/rating.rs`) measures this. Each hand tires with every shot, more for a far or quick one, and recovers in between. A test on every song but the tutorial's holds the charts to it: no other section is harder than the drops (Easy may tie), each difficulty is at least 1.25 times the one below, and the hardest song is at most 2.3 times the easiest at the same difficulty. The numbers compare charts; no player has been measured.

**The last drop is the top** (`EARLY_SHARE`, `audio/src/song.rs`). Earlier drops may use only part of the cap and of the hands' reach, set per song and difficulty by `cargo run --release -p pulsefire-audio --example early`. A test holds the last drop to at least the rating of the others (Easy 85%). Parallax Engine starts its last drop on another figure on Normal (`LAST_FIGURE`), because the next one in its order hardly moved. A drop between the first and the last has its own thinning, colours and figures. From Normal on every drop has a long note. Normal meets a splitter at most once in four bars.

**Signature moments** (`audio/src/song/moments.rs`). The two bars before the last drop are written by hand, one idea per song. The hats stop and the lead plays every shot, higher for higher targets, so the shots are the solo. Hard and Expert play all of it, Normal its shots on the beats, a run's pips as taps where they are. Easy plays it at about half size: taps two beats or more apart, at most one column either side of the middle, so a hand reaches each in time; a run it shoots only once is shot where it ends, and a shot a beat after its last tap makes that tap take two hits (`Moment::easy`). The tutorial keeps the plain build. The bar before it gives way: its last shots go until two hands can reach the moment's first (`lead_in`).

| Song | Moment |
| --- | --- |
| Glasswork | Spiral: the hands circle each other and meet |
| Ember Relay | Hammer: two-handed blows, lower and faster |
| Static Bloom | Petals: four runs open from the middle |
| Lantern Drift | One long beam floats up past the other hand |
| Copper Circuit | Crossed wires: the hands swap sides and back |
| Undertow | A beam drags one hand down, then the swell |
| Parallax Engine | A low run one way, a high run the other |
| Moth Parade | Pairs flutter in and out and settle on the lamp |
| Salt Radio | S O S: three short, three long, three short |
| Second Wind | Two runways climb and open |
| Night Courier | Stop time: three blows, only the riser, one more |
| Tin Carousel | Horses go round, rising and falling in threes |

**Choreography** (`audio/src/song/figures.rs`). Every two bars have a figure for both hands. Each song goes through all seven in an order of its own. The same two bars of a verse or drop keep their figure when they come back, answers mirror it, and the second eight bars of a long section have others. The first drop always has a crossover.

| Figure | Both hands |
| --- | --- |
| Fan | rise and open, then close |
| Sweep | travel together from one side to the other |
| Wheel | one goes over the other, as on a steering wheel |
| Seesaw | change between high and low every two beats |
| Ladder | climb from wide to narrow |
| Square | visit four corners |
| Cross | swap sides for two beats, twice. Hard and Expert only (a Fan below), always in hand colours, never over a hold |

* **Long notes** bend up to 2, 3 or 4 times from Normal to Expert, on their hand's side and within the speed limit in every part. Every beam starts gently (at most 20 degrees a second, 16 on Expert) or waits first, so a hand that needs a quarter of a second to react stays inside. A chart with fewer than 2, 3, 4 or 4 (Easy to Expert) gets more where the music holds a note under busier instruments. The other hand keeps the shots it has time for.
* **Twins** on Hard and Expert often have one hand up to a row higher.
* **Checked for every chart:** no hand is thrown over 48 degrees and back within a second, no half row has more than half the targets, and the middle of the action swings at least 12 degrees. `cargo run --release -p pulsefire-audio --example flow` prints the figures.

The result must be identical on every platform, or a replay is refused: a seeded PCG RNG, integers, and floats only through `+ - * /` and square roots, which IEEE 754 fixes to the bit. A test keeps `hypot`, `sin`, `powf` and the like, which each platform's maths library rounds its own way, out of the charter, the judge and the obstacle and slug planners. Where those need angles, `geom::sin_cos_deg` works them out from sums and products alone. CI (`Compare with x86-64`) also plays every chart with two bots in three arenas on x86-64 and on arm64 with another maths library, and fails if a chart, obstacle, judged shot, replay or score differs by one bit.

**Authored charts** use the same format. They are loaded from `assets/charts/<song>/<difficulty>.pfc` and override the auto chart when present.

### Chart format v1 (`.pfc`, UTF-8, line-based)

```
pulsefire-chart 1
song ember-relay
seed 0x5EED0002          # must match the song definition
difficulty hard
ppq 480                  # ticks per quarter note
tempo 0 112.0            # tick bpm   (rational segments compiled to sample frames)
tempo 61440 116.0
meter 0 4/4
lead 1.25                # optional approach seconds override
windows 32 60 95         # optional ms override: perfect great good
radius 0.36              # optional hit radius override
# kind  tick   id  hand  cell   args
tap     1920   1   any   d2
tap     2400   2   L     b1
twin    2880   3   -     b2,f2
hold    3840   4   R     e3     dur=960 path=e3>f3>f2
burst   5760   5   any   c2     n=4 step=120 dir=+1,0
mine    6720   6   -     d3
armour  7680   7   any   d2     n=2 step=240
split   9600   8   L     c3     step=240 dir=-1,+0
guard   11520  9   R     e2     shield=R
obstacle 15360 left      # optional, on a beat, in order: the side a wall fills (left, right) or beam
```

Validation rejects any file where:

* the header or version is unknown, or the song ID or seed does not match the song definition;
* tempo is ≤ 0 or tempo changes are out of order;
* ticks are not in non-decreasing order, or note IDs are not unique;
* a cell is outside the grid, a hold lasts longer than 64 beats (`MAX_HOLD_TICKS`), or a hold or burst runs past the song end;
* an `obstacle` line is off the beat or out of order, or the game would leave it out at OBSTACLES FULL, standing or seated (`game/src/authored.rs`).

The chart hash (SHA-256 of the normalised text) is stored with scores and replays.

## 6. Music and content

**Synth voice set.** All voices are synthesised in the `audio` crate. Voices are preallocated, with no allocation in the callback.

| Voice | Synthesis |
| --- | --- |
| Kick | Sine with a pitch envelope (150→45 Hz, 60 ms), 2 ms click transient, soft clip |
| Snare / clap | Tuned body (two sines, 180/330 Hz) plus band-passed noise; clap uses three 8 ms noise bursts |
| Hats | High-passed noise, closed 30 ms and open 220 ms; optional six-square metallic mix |
| Bass | Two oscillators (saw + square sub) into a resonant 2-pole low-pass with an envelope; mono with glide |
| Lead | Pulse/saw with PWM and portamento, or a 2-operator FM bell; mono or 3-voice |
| Pad | 4 detuned saws, slow attack, gentle chorus, low-passed (as built: 5 saws within 10 cents, spread left to right, through a two-pole filter that breathes slowly) |
| Pluck/arp | Karplus-Strong string |
| FX | Noise riser, reverse swell, sub drop on section changes |

**Master** (`soft_clip`, `audio/src/mixer.rs`): straight up to 0.8 of full scale, then bending so that peaks stay under 1. At normal levels music and hits pass untouched and do not push each other down; a song alone goes over it for well under 0.06% of its samples. It adds no delay. The sim also checks that hits, the shot click and the dodge cues stay audible at every eighth of every drop at x8 (`sim/src/audible.rs`).

**Budget**: 24 song voices plus 8 SFX voices, with a master limiter and a stereo delay send. Everything is rendered at the stream's actual rate.

**Kits** (`audio/src/kit.rs`): every song has its own kick, snare and hats, made by the three voices above. A kit sets pitch, length, beater and wires, and for the hats their band, the pitch of their ring and its share against noise. Tests hold them within 0.5 dB of each other on a single stroke, and every pair at least 1.5 dB apart in shape (RMS over thirds of an octave) for each of kick, snare and hat. Copper Circuit's drums are the shortest, Undertow's kick the longest. The clap is the same everywhere.

**Room** (`audio/src/reverb.rs`): one shared reverb, RT60 1.6 s, fed by each instrument's own amount and cut below 250 Hz. Kick, bass and the feedback sounds stay dry, but for the hits: a tenth of each goes to a room of the same kind (LAB: HIT ROOM), which rings on through a pause.

**Low cut** (`LowCut`, `audio/src/mixer.rs`): the music is high-passed at 30 Hz. Under a riser the cut climbs to 320 Hz over two bars and opens on the drop.

**Song structure template** (bars at 4/4; each song varies it):

| Section | Intro | Build | Verse | Drop 1 | Break | Build 2 | Drop 2 | Outro |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Bars | 8 | 8 | 16 | 16 | 8 | 4 | 16 | 8 |

* Drops use the densest salience layers, and breaks thin the material to pads and lead (sustain-heavy charts).
* Patterns come from seeded generators over hand-written rhythmic cells and chord progressions per song.
* As built (2026-12-18, `audio/src/song.rs` `Style`): every song has its own hand-written four-bar hook, main and verse progressions and drop bass line. Every 8 bars of a verse or drop end in a snare fill, crashes mark phrases, and alternate phrases answer the hook with a run up the chord. The last drop lifts: a harmony a third below, off-beat open hats, then 16th hats and arps from its ninth bar. Earlier drops are held back 0.9 dB and verses 2 to 5 dB, per song (`VERSE_LEVEL`), so the first drop lands at least 2 LU above the verses and the last at least 0.7 LU above the first (the sim fails below that). Six songs climb a semitone or two at the last drop and stay there (`key_lift`); hit sounds, chimes and the multiplier's layers follow. Charts come from the unshifted notes. Pads use closed inversions. Bass and pads dip 5 dB or so under each kick, and pads, crash and lead are stereo.
* The tune takes turns (2026-12-20, `audio/src/song/hook.rs`): each four-bar phrase plays the hook its own way. Half of it leaps an octave, a second voice answers a bar while the lead steps back, or grace notes lead into the notes after a gap. While the second voice answers, the player's hits still ring the lead's own notes. At most 35% of a song's verse, drop and break bars are heard note for note a second time (40 to 73% before). The outro plays the hook in outline and ends on the home note. Only the mixer hears any of this: charts follow the plain tune and do not change.
* Weight (2026-12-20): a verse's kick and bass stand 3 dB back, a build's kicks give way to its roll, and a softer sub drop marks every eighth bar of a drop after the first. Drops have 4.4 to 5.9 dB more below 100 Hz than verses (`cargo run --release -p pulsefire-audio --example drive`).
* Verses and breaks (2026-12-19): each song also has its own four-bar verse tune on its lead voice, a verse bass line and a plucked figure for breaks. The tune stays inside the hook's range and rests on the chord twice a bar. In a long verse it gains a third below from the ninth bar.
* Intros and builds (2026-12-19): each song opens on its own one-bar figure in its lead voice, with soft kicks under the second half. A build starts on the half bars, its plucks climb the chord a tone with each quarter of its length, and the kick and bass make room for the song's own snare roll on the last beat while the lights are down. Figures on 16ths are charted on Expert only, so Hard charts ramp from intro to build to verse. Breaks rest the hands: Normal charts their figure on the half bars, Hard on the beats and syncopations.
* Rolls under builds (2026-12-19): from the middle of a build a quiet snare plays eighths, then sixteenths, then thirty-seconds on the last beat (shuffled and 12/8 songs stay on their own grid), while the pads' filter opens from 600 Hz to 4 kHz. The roll adds no targets. It can back an Easy armour shot (see below). The tutorial has none.
* Stereo (2026-12-19, `audio/src/song/stage.rs`): kick, bass, snare and the tune stand in the middle; hats and plucks change sides hit by hit; pads, and the noise of snares and claps, spread to both. `pulsefire-sim width` fails a song that leans more than 0.8 dB to one ear in any band, lets its bass leave the middle, or is narrow above 150 Hz.
* Touch (2026-12-20, `audio/src/song/touch.rs`): hats, arps and ghost strokes drift in loudness, slow swells under small differences, so no two bars of hats are alike. Up to 30% of a stroke's velocity on hats and ghosts, 20% on arps. The tune and every note a chart is made from keep their level, and nothing moves in time: players time their shots by what they hear.
* Effects in space (2026-12-19, `audio/src/space.rs`): in headphones, shots, hits, hold ticks, misses, strays and mines come from where they happen. The far ear hears them darker and up to 0.66 ms later, and they stay put while the head turns. They are as loud at the side as ahead, and the near ear gets them with no delay. Movement warnings (which lean towards the way out), rewards and menus keep a plain pan, as does everything on the built-in speakers. `debug.pulsefire.space` = `head` or `pan` forces one.
* Hits ring in key: a target answers with the melody note on its tick, else a tone of the bar's chord (`Song::hit_notes`), folded into MIDI 70-86.
* The seed fixes every note, so the WAV render and the chart fixtures are reproducible.

### Can you hear what you shoot?

On Easy in songs 1–6, a hat alone no longer calls for the second shot on armour.
If a tap two beats from the first shot lands on beat 1 or 3 and is close enough
for one hand, it becomes that second shot. Otherwise the first shot is a tap.
A snare roll or a tune answering the main part can still back an existing shot.
Rules 41 changes three Easy hashes. Replays need a matching chart as before.

At zero offsets, before → after. Each cell gives the share near a clear attack,
median and 95th percentile distance in ms, then shots on beats 1 or 3 out of all
shots. One value means unchanged. Count both hands together on a twin, include
every extra pull and count a hold once. T is the separate tutorial.

| Song | Easy | Normal |
| --- | --- | --- |
| T First Light | 100%, 0/0, 56/87 | 100%, 0/0, 63/114 |
| 1 Glasswork | 100%, 0/0, 107/139 | 100%, 0/1, 117/251 |
| 2 Ember Relay | 100%, 0/0, 126/166 | 100%, 0/1, 136/289 |
| 3 Static Bloom | 100%, 0/0, 127/177 | 100%, 0/1, 140/314 |
| 4 Lantern Drift | 99.1%, 0/1, 90/108 → 100%, 0/0, 90/107 | 100%, 0/1, 107/180 |
| 5 Copper Circuit | 99.4%, 0/0, 142/176 → 100%, 0/0, 143/176 | 100%, 0/0, 158/289 |
| 6 Undertow | 97.2%, 0/0, 118/144 → 100%, 0/0, 116/141 | 100%, 0/1, 126/272 |

This estimates audibility. Render the base mix at 48 kHz with song trim, then
each attack alone for 40 ms, excluding pads and risers. Mark the first 1 ms
bin within 10 dB of the window average. Count a match within 20 ms if the
attack is at least −34 dBFS RMS and within 10 dB of the mix, or reaches
−40 dBFS in one ear's band within 4 dB of the mix there. Use 30 bands one
ERB apart from 200 Hz, with a half-cosine fade to zero. A solo render misses
glides and interactions with other voices. Check by ear on the headset.

The six weak hats were 24–33 dB below the mix. Copper Circuit bar 12 beat 4
and Undertow bar 12 beat 2 now wait for the next kick. Lantern Drift bar 46
beat 4 and Undertow bars 34, 38 and 42 beat 3 no longer ask for a shot.
The first offbeat on Normal comes in bar 17, 25, 25, 17, 61 or 34 in song
order. Easy stays on whole beats.

Some parts play between shots on purpose. Count the busiest instrument by
distinct clear attacks in a bar, at least three. Where none of the busiest
parts has a shot, check these bars by ear (bars start at 1).

| Song | Easy | Normal |
| --- | --- | --- |
| Glasswork | pluck 27, 55 | — |
| Ember Relay | snare 15, 24 and bass 25–28, 30, 33–36, 53–56, 58 | bass 50 before twins |
| Static Bloom | bass 25–28, 53–56 | — |
| Copper Circuit | snare 14 and pluck 75 | bell 39 |
| Undertow | snare 24, 32 and pluck 73 | — |

At 40 ms late, Easy can keep the on-beat Perfect, while Normal gives Great. Listen for a second attack, especially on Normal.

### Song list (all original, procedurally generated)

| # | Title | BPM | Key / mood | Lead instrumentation | Arena palette (bg / accent) | Unlock |
| --- | --- | --- | --- | --- | --- | --- |
| T | **First Light** (tutorial) | 90 | C major, gentle | Kick, clap, pluck, pad | Deep navy / soft white | Always |
| 1 | **Glasswork** | 100 | D minor, calm and crystalline | FM bell lead, plucks, airy pad | Ink blue / ice teal | Always |
| 2 | **Ember Relay** | 112 | A minor, driving | Saw bass, pulse lead, open hats | Charcoal / ember orange | Always |
| 3 | **Static Bloom** | 120 | F major, bright | Square lead arps, claps, chorus pad | Meadow green / pink-gold | Always |
| 4 | **Lantern Drift** | 96 (half-time feel) | E♭ major, dreamy | Long holds, slow pad swells, sub bass | Midnight green / lantern yellow | 3 stars |
| 5 | **Copper Circuit** | 132 | G Dorian, funky | Slap-ish plucked bass, FM stabs, 16th hats | Rust / copper | 6 stars |
| 6 | **Undertow** | 145 | C♯ minor, dark | Detuned reese bass, sparse lead, broken beat | Abyss violet / cyan | 9 stars |
| 7 | **Parallax Engine** | 160 | B Phrygian, intense finale | Everything: arps, double-time hats, risers | Black / white with red pulse | 12 stars |
| 8 | **Moth Parade** | 118 (triplet shuffle) | B♭ Mixolydian, strolling | Pulse lead, claps, walking bass, no 16ths | Olive / lime | 14 stars |
| 9 | **Salt Radio** | 104 | E minor, sultry | Plucked lead on a 3+3+2 off-beat snare | Slate / periwinkle | 16 stars |
| 10 | **Second Wind** | 105, then 140 | D major, soaring | Lead and arps; the last drop shifts up a gear | Sea blue / mint | 18 stars |
| 11 | **Night Courier** | 174 | F♯ minor, urgent | Long bell notes over a two-step break and reese | Plum / magenta | 20 stars |
| 12 | **Tin Carousel** | 124 (12/8) | G♯ Dorian, giddy | Bell lead and arps in triplets over an oom-pah-pah bass | Cranberry / peach | 22 stars |

* Shuffle lives in the tempo map (`Feel::Shuffle`): each beat's first eighth is twice as long as its second. Ticks, charts and beat positions are those of a straight song.
* Tin Carousel is 12/8 by the same means (`Feel::Triple`): on the shuffle's tempo map, 16th steps 0, 1 and 2 of a beat are its three even thirds, and step 3 is never used. A bar is still four beats, so menus, count-ins, sections and holds need nothing special.
* The echo is a dotted eighth, or two thirds of a beat in a shuffle or 12/8, so it lands on the song's own off-beats.
* Second Wind's two tempi are 3:4, so its echo, a dotted eighth at 105 BPM, is exactly one beat at 140. Count-ins and resume points follow the song's own beats across the change.

* Each song is 2:00–2:50, and the tutorial is about 90 s.
* Expert on any song unlocks once that song has a Hard clear (C or better).
* Record attributions in CREDITS.md only if any third-party asset is ever added. The current plan needs none.

## 7. Game systems

### Progression and unlocks

* **Stars** are earned per song and difficulty: 1 for a clear, 2 for an A, 3 for an S or S+. They are cumulative and only the best result counts.
* Each song therefore offers 12 stars across 4 difficulties. Stars unlock songs (table above). A clear on two difficulties of every open song always opens the next one, so nobody needs an A, or Hard, to see the whole setlist.
* **Cosmetic unlocks** at total-star milestones:
  * tracer colours (5, 10, 20), ROSE for 10 modifier medals (the LAUREL blaster takes 40), MINT for clearing a whole tour without aim assist, COBALT for 7 DAILY days in a row and LIME for 30
  * shell styles (15, 25), and DIAMOND for 10 and CROWN for 20 drops cleared in one ENDLESS run without aim assist
  * alternate arena palettes (30, 45)
  * a "Midnight" high-contrast arena (60)
* Every 24 [missions](#missions) open something: the arenas REEF (24), ORCHID (72) and VOID (120), and the shells ORBIT (48), TOTEM (96) and ATOM (all 144).
* An FC on any song unlocks its "pure" palette.

### Modifiers and medals

Song select's MOD chip cycles one optional twist for the next run:

| Modifier | Effect |
| --- | --- |
| MIRROR | Left and right swapped: lanes, hand colours, hold paths, bursts. |
| FADE | Notes shrink away between 40% and 72% of their approach, so the last 0.3-0.5 s are played from memory and the music. Hold tubes and mines stay visible, and the judge overlay is off. |
| 1 LIFE | Any combo reset fails the run. Strays do not. Choosing it turns NO-FAIL off, and the other way round. The HUD shows one gem in place of the life bar. |
| 1 HAND | The whole chart for [one controller](#pause-and-resume), normally the DOMINANT HAND. Shots from the other hand are strays. Lanes move in to the middle five columns, a twin is its shell on that side, a burst too quick for one trigger is its head, and notes the hand cannot reach in time are dropped, the ones off the beat first. Limits per difficulty (shortest gap, fastest swing) are in `one_hand_limits`, `core/src/modifier.rs`. |

* Each modifier has one **medal** per song and difficulty, earned by a full-tempo clear without No-Fail or aim assist. Song select shows the chosen difficulty's medals beside the stars (gold when earned). The title shows the total opposite the stars once there is one.
* Scores, stars and replays of modifier runs count as usual. Records keep the plain chart's hash; the replay header flags the modifier, and a MIRROR replay holds the mirrored chart's hash, and a 1 HAND replay that of the chart for its hand.
* RETRY and RESTART keep the modifier. The tutorial ignores song modifiers and has its own 1 HAND launch. AUTO shows MIRROR, FADE and 1 HAND. In 1 HAND it chooses the same hand and Easy lane bias as START. WATCH uses the recorded chart.
* Profile line: `medal <song> <difficulty> <bits>` (1 MIRROR, 2 FADE, 4 1 LIFE, 8 1 HAND). Older builds keep it untouched.

### Missions

Each chart has three goals, shown as an icon and a number (`game/src/missions.rs`):

| Icon | Goal |
| --- | --- |
| Chain | A combo of half the chart's hits. Hold ticks add to a combo, so holds help. |
| Target | Perfects on three quarters of the hits |
| Stray or mine | No stray shots, or no mine shot. The song decides which; charts without mines always ask for no strays. |

* A hit is a tap, a hold's head, a pip or a pair of twins. Numbers are rounded down to a ten.
* They count on full-tempo clears without No-Fail or aim assist, with any modifier. 1 HAND has its own, smaller numbers. Each can be done in a different run, and stays done.
* Song select shows those of the chosen difficulty, gold once done, and hides them when the settings could not earn them. Results show how far the run came, with a tick on a new one. A run that met a new mission but earned no star names, in place of the next star reward, the next arena or shell that missions open and how many are missing (lock, number, spark). A run that earned stars names the star goal as before.
* Profile line: `mission <song> <difficulty> <bits>` (1 combo, 2 Perfects, 4 clean). Older builds keep it untouched.

### Rewards

REWARDS, the gift beside the stars in RECORDS, shows every tracer colour, shell, arena and blaster in four columns (`game/src/menu/rewards.rs`). Open ones are buttons that put them on (the same settings as SETTINGS > VISUAL, where blasters are left out). Locked ones show what they ask for: stars, medals, a whole tour, DAILY days in a row, or a full combo. The counts so far are along the top. Beside BACK it names the next reward that missions and that medals open, and how many are still missing. Beside the panel a target in the pointed-at shell is shot over and over with the pointed-at tracer, locked or not, starting over at each new row (`quest/src/reward_preview.rs`); resting the pointer on an arena for 0.35 s shows the world in it.

**Blasters** (`quest/src/blaster.rs`): PULSE, then DRUM, RAIL, CAGE, FANG and DRAGON at 12, 35, 75, 100 and 130 of the setlist's 144 stars, and HELIX for a whole tour on Hard or Expert without aim assist; nothing else opens after 60. Pointing at one puts it in both hands, locked or not. They are drawing only. A test keeps the barrel, the muzzle and the rear post the same on all seven, so they aim and answer a shot alike. Once every song is open, results name the next reward and the stars still missing for it.

### Records

RECORDS on the title shows the setlist on one panel (`game/src/menu/records.rs`): a row per song, a cell per difficulty with its best grade (gold = full combo, `-` = not played, lock = locked).

* Pressing a cell opens song select on that chart. The thumbstick starts on the chart last chosen.
* Once two players have used the headset, CROWNS toggles between grades and the leading player’s colour and number. Each row counts your crowns. Aim at an open chart to compare the leader’s score with your eligible best. Picking it sets full tempo, no modifier and No-Fail off. AA warns that aim assist still prevents crowns.
* MOD cycles through missions, the medal grids and back to grades. The missions grid counts each chart out of three and the setlist out of 144; pointing at a chart names its goals, gold where done. Picking one keeps the modifier and sets full tempo and No-Fail off.
* In a medal grid, gold ticks count toward the song and setlist totals for that modifier. Picking a chart sets the modifier, full tempo and No-Fail off. AA warns that aim assist still prevents medals.
* The bottom line has lifetime totals: time played (unfinished runs too), plays, targets hit and the longest combo. Tutorial runs count in none of them; No-Fail, assisted and slowed runs count hits but no combo.
* Profile line: `career <hits> <combo> <seconds played>`. All three count from the build that added it. Older builds keep it untouched.

### Tour

TOUR on the title plays a fixed set of songs back to back on one difficulty (`game/src/menu/tour.rs`).

* The setlist without the tutorial, in unlock order, is cut into tours of four songs. A single left-over song joins the tour before it.
* A tour opens when all its songs are unlocked. Expert needs Expert open on each of them.
* One try per song: RESTART and RETRY are off, No-Fail and practice tempo do not apply, and a failed song ends the tour. Each song starts at the normal 60 health.
* Every song still sets its own record, stars and replay.
* **1 HAND** on the page (one switch for TOUR and ENDLESS) plays each song with [one controller](#pause-and-resume) and keeps its own bests (profile key `1hand:` before the song ids). Clearing one counts as a whole tour; its songs earn 1 HAND medals as usual.
* The best per tour and difficulty ranks by songs cleared, then by total score (points from a failed song count). It is stored after every song. An assisted run is marked AA and never replaces a plain one.
* The tour screen shows songs, stars and bests; after a tour it shows each song's grade and score with the total.
* Once MINT is open, the page names HELIX with Hard's bars until a Hard or Expert tour is cleared. Before that it names MINT.

### Endless

ENDLESS is the last page of the TOUR screen (`game/src/menu/endless.rs`): drops of the unlocked songs back to back until the life bar is empty.

* Each drop is one DROP section with its own count-in. Songs come in shuffled laps, never the same one twice running, and laps alternate between a song's drops.
* Life, score, combo, multiplier and the Overdrive charge carry over from drop to drop. An Overdrive still running when a drop clears has its remaining beats paid from the next drop's first beat, so a charge is never wasted on the change. The page names the next shell a run opens and the drops it needs.
* A boss rises for the last eight bars of every third drop, including after reaching Expert and in 1 HAND. It throws the notes of the current drop, even when that is a song’s first drop. Pausing keeps the damage dealt. Clearing the drop still depends on life alone.
* The ramp: three drops on the chosen difficulty, three on the next, up to Expert (its locks do not apply inside a run). After three Expert drops every second one has FADE, and the life bar loses 12 of its 100 for good with each drop, down to 10 (one Expert miss). The lost part is drawn dark red. The `endless` test prints where simulated players end (steady and loose, from Normal).
* **1 HAND** on the page keeps [the starting hand](#pause-and-resume) for every drop, with the same ramp but no FADE, and keeps its own bests (profile key `endless-1hand`).
* One try: RESTART is off. A pause resumes with the usual count-in. QUIT keeps the drops cleared so far.
* It sets no song records, stars, medals or replays. Hits and combo count in the lifetime totals.
* The best per starting difficulty ranks by drops cleared, then score, and is stored after every drop and at every pause, so QUIT keeps the points so far. An assisted run is marked AA and never replaces a plain one. Profile line: `tour endless <difficulty> <drops> <score> <assist>`.

### Daily

DAILY on the title (beside TOUR; every title entry but PLAY is a cell of one two-column grid, `TITLE_ROWS_Y` in `menu.rs`) opens song select on the day's song with the day's modifier chosen (`game/src/menu/daily.rs`). It is lit until the day is done, then gold with a tick.

* The pick is made once per local day from the songs unlocked then: each slot draws every open song once per rotation, avoiding consecutive repeats when possible. Skipped dates consume no picks. New unlocks join the remaining pool on the next draw. The modifier may be none.
* Among remaining songs, modifier days prefer those with missing medals at the suggested difficulties. Plain days prefer those with all four earned at those levels. Song select suggests the highest open level with an unassisted B or better without No-Fail (also an FC for 1 LIFE). If that modifier medal is already earned there, DAILY looks down through levels meeting the same requirements for the highest missing medal. On plain days or with no such medal left, it prefers the highest qualifying level with stars left, then the highest qualifying level overall. Once every such level has all its stars and the highest one was an S, it offers the next level up if that level is open and not failed on this song since its last clear; a weak or assisted clear there is offered again. On an unplayed song it starts at the best level with an S elsewhere if that level is open here, else one level below the best such level elsewhere. A song with only fails is offered one level below its lowest fail, never above what an unplayed song would get. Unplayed songs start at a level only while its S charts outnumber its open fails (plain fails still a chart's best); otherwise they treat it as only cleared and start one lower. Easy is the fallback. The suggestion can change with new records while the day's song and modifier stay fixed.
* With INPUT > 1 HAND on, the draw favours songs missing a 1 HAND medal even on plain days. The challenge uses 1 HAND in place of the drawn modifier. Switching back restores the original challenge. Both share one completion per day.
* A date before 2026-12-13 means the headset's clock was reset. It counts as unknown: DAILY hides until the real date is back, and the streak stays.
* A clear of that song with that modifier on any difficulty completes the day: full tempo, no No-Fail, no aim assist. It can be retried freely.
* Completed days in a row make a streak, shown on the button (gold icon and a tick once today is done). Missing a day resets it.
* A calendar mark by the song counter is lit while the chosen settings would count, gold once done.
* Moving the clock back one day changes nothing; further back starts a new streak. An unknown clock hides the button.
* Profile line: `daily <day> <song> <modifier bit> <done> <streak> <longest streak>`. Each `drawn <song>` line remembers an earlier pick in this rotation. Old saves start with their current pick. The longest streak opens COBALT (7) and LIME (30), so a missed day does not lock them again.

### Players

PLAYER on the title opens four slots for people who share a headset (`game/src/menu/players.rs`). There are no names to type: a slot is a number and a colour.

* Each slot has its own profile (progress, settings, calibration, DAILY, records) and best replays. An unused slot shows `+` and starts as a first launch does. Personal settings reserve a numbered slot even before the first play. A profile kept on disk but unavailable to this build shows `NO SAVE` on the title and in place of the bin. Play there lasts for the session.
* All slots are read at start-up, so a switch is instant. It saves the old player, applies the new one's settings and asks for a recentre. The last player is remembered.
* **Crowns** appear once two slots are in use. Each difficulty has its own winners. Lower slot number wins an exact tie.
  * RECORDS counts charts. Highest clear score wins without No-Fail or aim assist. Song select shows the leader and score. Taking the lead from another player earns `+ CROWN`.
  * PLAYER also counts each current TOUR and ENDLESS, separately for one and two hands. Clear at least one song or drop without assist. Rank by songs (TOUR) or drops (ENDLESS) cleared, then score. Even a partial run can lead.
* The **bin** under a used slot empties it after being held for 1.5 s (trigger or A/X; the button fills up). Progress, settings, calibration and replays go, also any save still under way. The running player starts over on the title. The last profile cleared in each slot stays as `profile.cleared` until the next clear; nothing in the game reads it.
* Files: player 1 keeps `profile.txt` and `replays/`; the others use `p2/` to `p4/` with the same names inside. `player.txt` holds the last player's number.

### Saving

Each slot saves settings, output offsets, progress and records in `profile.txt`. The first line is `pulsefire-profile 1`. A save writes and syncs `profile.tmp`, then renames it over the old file. Best replays live separately in `replays/<song>-<diff>.pfr` (§10).

* A save that fails (full storage, no free thread) is kept and tried again every 10 seconds outside songs, whenever the game is suspended (headset off, Home), and once more on leaving. Until it lands, the title and PLAYERS say NO SAVE. Newer saves replace it, and clearing the slot cancels it. A best replay that cannot be written is not kept: its WATCH goes.
* A best run's recording that cannot be written is kept the same way, after the progress is safe. WATCH goes until it lands. A newer best or a clear drops it.
* Within version 1, older builds preserve unknown lines and accept extra fields on known records.
* Recovery backs up a damaged profile as `profile.bad` (then `profile.bad1`, etc.). For syntax errors in version 1 text, the loader syncs the backup and atomically replaces the file with the intact rows in order. An unreadable body with invalid UTF-8 under a known header still starts fresh after backup. If recovery fails or the version is unsupported, the file stays in place and saving is disabled.
* TOUR bests follow the song list and difficulty. Section bests follow the song, difficulty, start bar and bar count.

### Settings

| Group | Options |
| --- | --- |
| Input | Dominant hand (affects menu pointer default and Easy lane bias: on Easy every lock point and hold path turns 6° toward the chosen side, recorded in replays); trigger or grip fires; pull (how deep the button is when it fires: AUTO = the runtime's own point, or 20/35/50/70%, released at 60% of that; the crossing time is interpolated between syncs, `quest/src/trigger.rs`); aim angle −30…+30° (tilts both blasters, their shots and the menu pointer; + is up); input offset ms (−150…+250, 1 ms steps) |
| Visual | Visual offset ms (−250…+150); approach speed ×0.8–1.3; early/late ms numbers on/off; target brightness 70–130% |
| Haptics | Strength 0–100% (default 70); off |
| Comfort | Seated mode (lowers and compresses grid, recentres forward); obstacles off, low or full; arena motion reduce (disables background pulse scaling); ride speed 100, 75 or 50% (how fast the land passes in a song; targets and obstacles keep their times; walls and beams ride on the slowed land, so they come up nearer, with the same beats of warning); beat lines on/off; recentre on start (off by default; when on, a song start from song select re-faces the arena where the player looks, waiting at most 0.3 s for the runtime) |
| Accessibility | Colourblind palette: Default (cyan/amber), Deuteranopia/Protanopia (blue/orange-yellow), Tritanopia (magenta/green), Mono + shape only; aim assist (run flagged) |
| Audio | Music, SFX, hit-sound and world (soundscape) volumes; 0 is off |
| Display | Refresh rate 90 / 120 Hz (offered only if the runtime advertises it); performance HUD on/off; judge overlay on/off |

As built, the screen folds these groups into five tabs: INPUT (offsets, hand, 1 HAND, fire, pull, aim angle, aim assist), VISUAL (approach speed, ms numbers, brightness, colour sets, arena, shell, LARGE MENU), COMFORT (seated, obstacles, recentre, motion, ride speed, beat lines), AUDIO (volumes, haptics) and SYSTEM (refresh rate, performance HUD, judge overlay). LARGE MENU brings panels from 2.30 m to 1.84 m for larger text and buttons. Pause moves up to clear the score. Each tab holds at most 8 rows. A row is led by its icon with a label of at most two words. PULL shows the left hand above the right. Each bar tracks the trigger, the grip (trigger if grip is inactive), or the deeper of the two for BOTH. The selected manual threshold is gold. AUTO leaves all four marks dim because the runtime chooses the threshold. A thin strip under each other stepped value shows its level from the neutral point, which choice is on, or the colours themselves.

### First launch

A profile nobody has played on opens a guide instead of the title (`game/src/menu/guide.rs`). Four icons along the bottom show the steps.

1. **STAND** or **SIT** sets SEATED. Before choosing, set the dominant hand and optionally turn on **1 HAND** for the lessons and first song. These are the same preferences as SETTINGS > INPUT. **CALM** is REDUCE MOTION, offered before the first ride.
2. **Clicks** (about 16 s). Skip straight to lessons without calibration support, exact input timing or working audio. ACCEPT sets INPUT from the taps. If its magnitude exceeds 60 ms, set VISUAL to −INPUT, otherwise zero. This estimate lasts until the player measures VISUAL.
3. **The first lessons**: PULSE, HOLD, TOUGH (armour only), DODGE and a short MIX, all that Easy charts use. The [other lessons](#lessons-before-a-chart) come later.
4. **EASY** starts Glasswork, which [cannot be failed](#health). SONGS lets you choose. Until the first clear, song select opens on Easy and the play button names the difficulty. After that it opens on the level played most.

In full songs the first hold says HOLD, the first pair BOTH and the first suit of armour WAIT. Each player sees each hint once. A hold has an arrow and a square end. A solid line follows the hand. A hold in one spot has a time bar. Finish for a check mark. A broken hold turns grey and sounds low. The first break of a song says HOLD again. Reduce Motion keeps the grey parts still.

TOUR, DAILY and RECORDS join the title after a first clear; REWARDS is inside RECORDS. SKIP leads on from the clicks, and from STAND / SIT to the title. B/Y in the clicks goes back. An unused or emptied player slot opens the guide too. TUTORIAL and CALIBRATE stay on the title only while they are still to do (or the audio output is new). After that the lessons are the First Light card in song select, and CALIBRATE, with all three steps, is in SETTINGS > AUDIO. Song select shows only the song, its difficulties and PLAY until the player has three stars or has tried that song; then NO-FAIL, TEMPO, SECTION, MOD and AUTO join.

### Calibration flow

Open CALIBRATE on the title or in SETTINGS → AUDIO. Use the FIRE and PULL settings you plan to play with.
For NO AUDIO, press the title warning or RETRY in Audio settings or calibration. Timing tests wait for sound to return.

**1. AUDIO.** Tap to 24 clicks at 100 BPM. The game discards the first four. ACCEPT sets INPUT to the median tap error. In the first launch, taps within 15 ms of each other (median deviation) and 60 ms of the beat are taken without a press, and no numbers are shown.

**2. VISUAL.** A ring closes on every click, and starts by itself. Stick left or right (or − and +) moves the picture in 2 ms steps until the ring meets its frame on the click. ACCEPT sets VISUAL to that. The ring starts from an estimate, which SKIP keeps: on a new output with prior calibration, VISUAL less the change in INPUT; on a first calibration with VISUAL still at zero, −INPUT if INPUT is over 60 ms. B/Y leaves VISUAL at the estimate. (`game/src/menu/sync.rs`. It replaced tapping to silent flashes, which measured the player's anticipation.)

[RETRY](../crates/core/src/calibration.rs) repeats the taps. The review shows why a result cannot be accepted.

* TAPS needs 15 of the last 20 clicks.
* UNEVEN means the median absolute deviation exceeds 25 ms.
* OFFSET means the median falls outside ±250 ms. Accepted values still clamp to the settings ranges above.

**3. CHECK.** Shoot eight targets with both offsets applied. Four hits unlock AVG. SHIFT adds the mean error to INPUT once, rounded to 2 ms. Use +/− for individual 2 ms steps. AGAIN tests the new value. DONE shows both offsets.

**Changing headphones.** Each player saves both offsets by [output type](../crates/quest/src/audio_route.rs). Two Bluetooth headsets share the same offsets. Run CHECK again if the beat feels off.

* The first type takes the current offsets. A new type borrows them and shows NEW AUDIO. Switch away or relaunch before calibrating or editing either value and the prompt returns.
* CALIBRATE from pause ends the run. From SETTINGS → AUDIO it returns to that tab. Leaving CHECK keeps the accepted offsets.
* Switching types during a test closes it. The [menu](../crates/game/src/menu/routes.rs) restores both offsets for a saved type. Check them in SETTINGS → INPUT.

### Tutorial flow

First Light starts with a **SHOOT** target.

SETTINGS > INPUT > 1 HAND defaults songs, TOUR and ENDLESS to the dominant hand and highlights the one-hand lesson when offered. Each player keeps this preference. The modifier and tour controls still allow temporary changes.

Choose **1 HAND** beside TUTORIAL or on the First Light card to practise with [one controller](#pause-and-resume). This skips hand colours and twins, keeps the burst drills and all three MIX sweeps at one shot per beat and narrows the grid like a 1 HAND song. Either tutorial counts as complete. Neither earns medals.

#### Lesson order

1. **PULSE** — eight shots two beats apart. Retries give a full bar between shots.
2. **L R** — a ghost shows what happens with the wrong hand. Repeat pulls on each side before switching every beat. Retries keep one aim point per hand and drop the fast finish.
3. **HOLD** — follow the bead. With no ticks held, retry from one spot, adding one leg of the turn per pull. Otherwise rehearse each half separately before the full turn.
4. **TWIN** — dashed ghost shots from both blasters land on the first two pairs together, on the beat. Start on the L and R spots. Move one hand at a time, then both. With no complete pairs, retry at fixed spots once per bar. With some pairs, retry moving one hand at a time.
5. **BURST** — a white bead crosses the pips of each coming burst at their pace. Follow the sweep.
6. **TOUGH** — dashed ghost shots repeat on the first armoured enemy, follow the first splitter across both shards and point at the first shielded enemy’s diamond. Try the next of each alone. A retry eases only what was missed: missed follow-up hits put both armoured targets on one cell, missed shards cross right to left and land half as far, and missed weak spots put every shield on the right (`game/src/tutorial/tough.rs`).
7. **MINE** — the first mine of each attempt takes a ghost shot and shows a red X. Avoid every mine. It ends on a gate: one target between two mines; shoot it once.
8. **DODGE** — a wall each way, then a beam (another wall seated). Skipped with OBSTACLES off. A retry after a hit starts and ends on the crossing that was hit. Between them comes the second one hit, or the other way out (`game/src/tutorial/dodge.rs`).
9. **SLUG** — two red slugs, one from each side, with nothing else to shoot meanwhile. Ghost shots reach for the first until it is shot. Stepping aside passes too. After a slug hit, the retry's slugs fly 4 s, with one shot after each. Skipped with OBSTACLES off.
10. **OVERDRIVE** — starts with a full charge: the gold blocks beat and the button's letter floats over each gun. Spend it with A or X and keep shooting; a perfect run that keeps the charge does not pass (`game/src/tutorial/overdrive.rs`). If the charge was kept, the retry opens with a bar with nothing to shoot. If its last try still kept the charge, MIX starts with a full one.
11. **MIX** — scored, always passes. After the second sweep, shoot twice in place on the armour, then cross between the shards one row higher. After three failed HOLD attempts, MIX builds back up from a stationary hold to a vertical move and then a diagonal. After three failed TWIN attempts, every pair uses the same two spots. After three failed BURST attempts, no sweep crosses more than two cells. After three failed TOUGH attempts, the splitter's shards land half as far. After three failed MINE attempts, each mine keeps its beat but stands at the edge of the grid, clear of the shots (`game/src/tutorial/mix.rs`). With OBSTACLES on, a wall each way comes among its targets (one after a failed DODGE, one in the first launch's MIX; `game/src/tutorial/mix_walls.rs`). Once SLUG has been taught, a slug also comes from low left across the twin and the right hand's hold, a beat sooner after a failed SLUG (`mix_slug.rs`). Its last bars (four in the first launch, five otherwise) are thrown by a boss, as in a song's last drop. The bars before the boss swoop in as a drop's do (the first half of the first launch's MIX).

#### Lessons before a chart

The first launch leaves L R, TWIN, BURST, MINE, SLUG, OVERDRIVE and the splitters and shields of TOUGH for later (`FIRST` and `LATER` in `game/src/tutorial.rs`; what a player still has to see is `Profile::untaught`). PLAY on a chart that needs some of them plays those lessons first, up to three tries each, and then starts the song. A player who skips the first lessons, or leaves them, gets these too. Each comes once. RESTART goes straight to the song, and so does starting the same chart again before another has started. Section practice and ENDLESS never add lessons. OVERDRIVE comes before the first chart above Easy with enough heads to fill a charge (92, mines aside) that has nothing else new to teach: on Normal in order, after Parallax Engine. Easy never asks for it. Profiles from before it never get it. The First Light card always has all eleven and counts as having seen them. So does skipping the first lessons, and so do profiles from before this.

Most lessons need 75% hits. MINE, DODGE and SLUG also require avoiding every hazard, OVERDRIVE spending the charge. HOLD needs two of three heads, 60% of the ticks and at least one finish. Only complete pairs count in TWIN. After three failed attempts WATCH shows a ghost gun during the change to the next lesson or song. This gives no credit. On the first launch a retry can start on the next downbeat.

After each try, show what counted and what was needed. A red X and a low miss sound mean retry. The line gives one thing to fix and says NO PENALTY. A green check, a chord and a pulse in both hands mean passed. A white arrow and menu click mean moving on without passing or finishing MIX. The last warm-up uses its own result even though the song starts either way. Completing the tutorial unlocks nothing that is otherwise gated, but it is offered once.

### Menus

* Icon-led (BRIEF "minimal text"): every action button has an icon and one or two words; results are numbers and grades.
* Menus are flat panels at 2.3 m, up to 1.6 m wide and slightly below eye level, in the dimmed arena. A panel is a slab of dark stone voxels with an uneven rim and a few glowing crystals (`slab` in `game/src/ui.rs`); buttons are raised blocks that stand out when pointed at and sink when pressed; titles and grades are built from blocks, small text stays flat so it reads.
* **The name.** PULSEFIRE stands in the valley over the title and first-launch panels, as voxel letters 10 m away that hop on the menu music's beat (`quest/src/title.rs`). PULSE wears the left hand's colour and FIRE the right hand's. A pull that misses the panel is a shot: the letter it hits breaks with a note of the song's scale, rising along the word, and builds up again after 4 s. Breaking all nine within that time plays the combo arpeggio and brings them back together. With Reduce Motion the letters stand still, vanish and return.
* A **laser pointer** comes from the hand that last pulled its trigger (the dominant hand first). Trigger selects, the thumbstick scrolls lists and adjusts sliders, and B/Y goes back.
* Hover gives a 5 ms tick haptic and a soft tick sound, and selection gives a 15 ms pulse. Everything is also reachable by thumbstick focus navigation. A held stick moves focus again after 0.45 s, then every 0.16 s, and a held A/X on a focused - or + repeats like a held trigger. Held on < > on song select, either flips one song every 0.3 s after a 0.4 s wait. On song select, the stick pushed out past < or > flips the song; held, it flips again after 0.45 s, then every 0.3 s (`game/src/menu/flip.rs`). A stick pushed against the end of a list gives a dull low tick, once per push (`game/src/menu/edge.rs`). A stick held through a screen change waits for centre. A stick push the opposite way of the last one goes back to the button it came from, up to eight moves back (`game/src/menu/retrace.rs`). After BACK, the first stick push lands on the button that opened the screen just left; A/X with nothing in focus still presses the main button. On SETTINGS the first stick push lands on the open tab's top row. A sideways push along the tabs opens the tab it lands on; up from the rows lands on the open tab (`game/src/menu/tabs.rs`). A stick push moves focus only to a button within 75 degrees of where it points; otherwise it bumps the edge (`Layout::neighbour`, `game/src/ui.rs`).
* The title, settings, records, rewards and players play the selected song's break, quiet and low-passed (`play_title_music`, `quest/src/app.rs`). Calibration is silent.
* **Song select**:
  * a horizontal carousel of song cards showing title, BPM, length, palette swatch, lock state and star count;
  * the focused song previews its Drop 1, low-passed, looping 8 bars;
  * difficulty chips show the chart's level (`LV 2` to `LV 10` in today's songs, from the rating in §5), best grade, accuracy and FC badge;
  * No-Fail, practice tempo, section practice and one run modifier (above);
  * **Play** starts a 1-bar count-in.

### Pause and resume

Menu, focus loss and headset-off events pause play. Menu during WATCH stops the replay. During the fail sweep the game goes straight to results.

**LEFT LOST / RIGHT LOST** appears when a controller in use loses aim tracking for about a second (`quest/src/handloss.rs`).

* In two-hand play a controller counts for 15 seconds after firing. A pull without tracking starts the same one-second grace period. Repeated pulls during the outage cannot extend it.
* In 1 HAND the dominant controller has priority. If it has been missing for over two seconds and the other hand has tracked within the last second, the other hand plays. A dominant controller that has not moved for four seconds while the other one has counts as put down too ([`resting.rs`](../crates/quest/src/app/resting.rs)). Once the warning appears, RESTART can make the switch immediately. The setting stays the same.
* Only the hand chosen for a solo run can pause it, even before its first shot or after a long rest. ENDLESS keeps that hand through every drop.
* Recovery clears the warning and leaves play paused. RESUME keeps the hand assignments and lets you play through the same outage. After tracking returns, a new loss can pause a solo run immediately after the grace period. In two-hand play that hand must fire again first.

**On pause:**

* After four seconds at least 35 cm below standing height with obstacles on, the first such pause offers **SITTING? WALLS ONLY**. **SIT + RETRY** saves SIT and restarts with the seated grid and shorter leans. RESUME keeps the run as it was. TOUR and ENDLESS keep their one try.

* Fade the music out over 100 ms and suspend scoring.
* A frozen controller cannot point at a pause action. Only a fresh pull after the first panel's predicted display time can press a button. Without XR clock conversion the cutoff is the observed frame time.
* QUIT goes through once held for 1.5 s (trigger or A/X; the button fills up), like the bin on PLAYERS. With the headset off it is one pull. Let go too soon, the button says HOLD for a moment while its fill drains back.
* Record the song position. Exclude time spent paused from controller-loss timing.

**On resume:**

* Rewind to the start of the beat paused in minus 4 beats (a pause inside a resume count-in rewinds to the same place again).
* Those 4 beats replay the music as the count-in, with metronome clicks (first accented) and a ring straight ahead that closes onto the beat play resumes, beats left (4-3-2-1) in its centre. In tone steps (`count_tone`): the ring gets one tone brighter on each click and is at full brightness on the last beat; the digits are full on the click and drop one tone each quarter beat. Reduce Motion keeps both at full brightness. Section practice restarts the pass with its full count-in, long enough (up to four bars) for the section's walls, beams and gunships to come into view whole.
* Notes already judged stay judged. Unjudged notes in the rewind window become live again.
* For a hold interrupted by pause, squeeze again during the count-in and follow the bead. The trigger must be down when the input clock reaches the pause point. Aim follows the bead from that point on the display clock, even when it gets there first. Letting go during the count-in or pausing again discards the new attempt.
* Triggers must be released before they can fire.
* If the audio stream was recreated, start a new clock epoch and rebuild the schedule first (ARCHITECTURE "Degraded operation").

### Results screen

**The count** (`game/src/menu/grade.rs`). Score, accuracy, combo and counts roll up together. The grade letter slams in on the outro loop's first strong beat (1 or 3) at least 0.9 s later. Each earned star pops half a beat after the last, as its own firework opens over the hills (`quest/src/fireworks.rs`, beside and above the panel), and the news and missions come after them, so all of it takes two to four seconds. One press shows the rest at once; the fireworks still go off on their beats. Without a music clock it counts after 0.6 s at 120 BPM.

* Every button works from the first frame. After half a second, a pull past the buttons shows the rest at once.
* Leaving mid-count (system menu, headset off) starts it over on return.
* Quiet ticks climb the song's chord on the quarter beats. The grade is a thud under an open fifth, with a pulse in both hands. The stars ring root, fifth and octave. Medals, missions and unlocks add one phrase. Sounds are sent 30 ms ahead of the picture, a guess until it is measured. A failed run counts in silence.
* Reduce Motion shows everything at once, with the grade's sound and the phrase.

**First page:**

* the grade letter and stars, score and accuracy;
* max combo and FC or Perfect Run badge;
* one bar of Perfect, Great, Good and Miss (gold, cyan, white, red), which fills with the count, and their numbers under it in the same colours. No words; those are on the second page;
* after the badges, the boss: a gold horned head if it burst, a dim one if it got away, nothing if the run never decided it (a fail before its last note);
* after a fail, the strip of sections (below), which shows how far the run came;
* new stars and unlocks, and the chart's missions;
* a suggested offset nudge if |mean| > 12 ms, on both pages;
* a graph button that opens the second page. B/Y or the same button closes it.
* buttons: Retry, the weakest section, Replay, Songs (the next step sits before Songs). The section button shows when a section with at least four judged parts is under 95%; it loops that section (section practice) at the run's tempo and with its modifier. Not in a tour or the tutorial.
* one more button, the **next step** (`game/src/menu/next.rs`), also not in a tour. After a clear it is the green button that A/X presses; after a fail that is SONGS. After two losses in a row under 20 seconds, A/X offers the level below at full speed (No-Fail on Easy, no offer for 1 LIFE). After the tutorial it is EASY (First launch, above), until a song has been finished. At practice tempo an A or better offers the next speed (75% → 90% → 100%) with the same modifier and No-Fail setting. From the second failed full-speed attempt on an uncleared chart, results offer 90% if the level below has two stars (for modifiers, the matching medal instead). A failure at 90% offers 75%. Neither applies to 1 LIFE. After other failures: the same song one difficulty down, or with No-Fail on Easy (none for 1 LIFE, which is meant to end early). After a run that opened a song: NEW, which goes to its card. After an A or better at full tempo without No-Fail: one difficulty up, until that one has been cleared. With a modifier, an unassisted A or better offers the next difficulty until its matching medal is won. With five buttons, Retry and Replay are icons only.
* If neither NEW nor a harder level is offered, an unassisted full-speed S or better with No-Fail off offers a missing medal on the same chart. The button starts MIRROR, then FADE, then 1 LIFE (only after a full combo), skipping medals already won. This never switches into or out of 1 HAND.
* When none of these apply to a clear without a modifier, or with 1 HAND (which stays on): NEXT previews an open song without a record. It prefers the closest LV in reach for the active hand mode, then the smallest jump above that, then unrated songs. Ties, estimated timing and an unrated source follow setlist order. An Expert clear compares against Hard on unheard songs.
* After discovery, Easy offers a first try at Normal with No-Fail off. Once every open Easy has a star, reliable clears in either safety setting look for the lowest rated Normal without a star, then fewest attempts, then the current song. NEXT previews a change of song or a retry after failure with No-Fail off. Same-song first tries and No-Fail retries still start directly.
* Otherwise NEXT looks on the same difficulty for a chart where matching this grade would add stars. It uses the active hand mode’s LV as a ceiling, raised by one for an unassisted A or better with No-Fail off. Largest star gain wins, then closest LV, then fewest plays. This needs rated charts and reliable timing.
* With nothing else to earn, NEXT shows a [mission](#missions) this run just missed (nine tenths of the number, or up to three strays or mines) and starts the chart again. Otherwise it opens the least played cleared chart at the same LV or below with a mission left.

**Second page** (`game/src/menu/results_plots.rs`):

* an aim plot per hand, in the hand's colour: where its shots passed the target they were meant for, over a disc the size of the hit volume, with a white dot at the mean (`game/src/aim.rs`; near misses up to 1.5 radii count, hands with fewer than 8 shots show none);
* the share of hits that were bullseyes (not with aim assist), Overdrive charges spent, strays, mines, and walls hit or a gold check;
* Perfect, Great, Good and Miss with their words, in the bar's colours;
* the early/late histogram (−Good…+Good, 10 ms bins), mean and SD error;
* the song as a strip of sections (as long as they are, gold from 95% accuracy, cyan from 80%, red below, dark if not reached), the weakest one underlined.

## 8. Feel and juice

Shot clicks and judgement sounds go straight to the bounded one-shot queue. The mixer starts movement warnings and the boss growl at their scheduled song frames, independent of INPUT calibration and display timing. Both paths share the SFX volume and eight voices. A warning takes priority over a hit, and a hit takes priority over the growl.

| Event | Sound (procedural) | Haptic (duration / amplitude, × strength) | Visual |
| --- | --- | --- | --- |
| Shot (any edge) | Noise click and falling blip, up to 80 ms. Left hand pitched 10% lower than right | 10 ms / 0.30 | Barrel kick-back spring, 90 ms tracer; a hit whitens it and doubles its halo for 40 ms |
| Perfect | A drum on the press and a note on the beat. The plain tuned note swells in over 9 ms. Special surfaces keep their crack | 25 ms / 0.90 | The enemy breaks into 24 voxels in its own colours, in two fans either side of the shot, which thin out in a dither order; white flash ring. Shards and ring hang for 30 ms before they fly. PERFECT, also with reduced motion |
| Great | Target note plus a falling sine, up to 120 ms | 20 ms / 0.70 | 16 voxels, ring. Small + EARLY or LATE + |
| Good | Falling sine plus filtered noise, up to 100 ms | 15 ms / 0.50 | 8 grey voxels, dim ring, small + EARLY or LATE + |
| Bullseye, on top of the hit | A quiet glint two octaves over the target's note (one over a high note), up to 100 ms | none | A small white ring in the middle for 80 ms, flaring while a Perfect hangs. Reduced motion leaves it out |
| A winged or machine creature broken, on top of the hit | As its grade | As its grade | Its moving parts (wings, fins, rotor, tail, sails, hammers) come off whole as they were drawn, each flung out over its own side, up and away, twirling over its outer edge, falling and shrinking away within 0.45 s; a Perfect's hit-stop holds them first. A beaten guard's owner sheds them from behind its shield as the shield topples. Plates still to shed and mites keep theirs (`quest/src/game/torn.rs`). Nothing comes at the player. Reduced motion leaves it out |
| Creatures seen near a hit, on top of the hit | none | none | Each creature still waiting within about 17° of the hit as seen from the head (31° for a mine's blast) leans its top away from it by up to 0.38 rad, and trembles, the nearest most, gone within 0.3 s. Only its turn changes: it never leaves its judged point, keeps its size, and its glow and the beat its limbs keep are untouched, so aim and timing read as before (`quest/src/game/startle.rs`). It straightens over the last 0.3 s before its own beat, so the second half of a twin stands still for its shot; with the cower, a twin's lean and a burst's surge it never turns more than 0.5 rad (`quest/src/game/posture.rs`). Reduced motion leaves it out |
| A creature in the sights of the gun that can break it | none | none | It rears back and shivers, straightening by its beat. The wrong hand's gun gets no reaction. Reduced motion: none |
| Splitter, on top of the hit | Two short plucks of its note, a few cents apart, one to each side | As the hit | It comes apart in two |
| Miss (expired) | Soft low down-sweep, −10 dB, no transient | 25 ms / 0.30 in the hand it was for, or both (pips 12 ms / 0.20) | Target crumbles into eight grey blocks that sink 0.3 m over 200 ms, grey "MISS" (not on burst pips). The creature itself, greyed, turns tail and flees up, out over its own side of the field and away, wings beating fast, shrinking from the start so that it never hides the next target, and gone within 0.4 s (a pause holds it in flight, and a resume's count-in does not send it off again); burst mites, splitter shards and an armoured one with beats still to come stay (`quest/src/game/escape.rs`). Nothing comes at the player. Reduced motion leaves it out |
| Stray into space | Dull clink | 8 ms / 0.20 | Tracer |
| Aimed stray | Low Miss sweep | 35 ms / 0.38 | The shell flinches unless motion is reduced. A grey word explains why. |
| Shot turned away by a shield | Metallic clang, up to 120 ms | A knock (`CLANG_HAPTIC`, `plate_ring.rs`) | Sparks, and the metal rocks |
| Slug shot down | An unpitched pop rising from 1 to 3 kHz, 80 ms | 18 ms / 0.50 | It bursts |
| Wall or beam passed | Air rushing by | 18 ms / 0.40, both hands | A gold tick beside the score |
| Mine hit | Low Miss sweep | 80 ms / 1.00 | Grey MINE and sinking blocks. Reduce Motion keeps just the word. |
| Hold tick | Quiet filtered pulse on 1/8 | 8 ms / 0.35 per tick | Beam brightens and the ray locks to its centre visually |
| Hold kept to the end | The Perfect ring, quieter | 20 ms / 0.80 | The beam unzips down the path it traced: three pale bits fly off its end, then nine joints in the hand's colour, the beam's own widths and tones, let go one after another back down the last 40% of the path within 0.12 s, kicking out to alternate sides. Nothing comes at the player; all gone within 0.42 s (`quest/src/debris/unravel.rs`). Reduced motion leaves it out |
| Hold broken | The Miss sweep | 35 ms / 0.40, holding hand | HOLD the first time in a run, BREAK after that, and grey blocks crumble where the beam was held |
| Burst, last mite hit | As its grade | As its grade | Instead of breaking, it frees the swarm: six fliers on a Perfect, four on a Great, two on a Good, fanning out on the line the burst ran. Each is a voxel of its colour with a glint of the grade's trailing it; they hold their height, never come at the player and are gone within 0.45 s (`quest/src/debris/swarm.rs`). Reduced motion leaves it out |
| Twin, first half | Great a fifth above the target, −5 dB. Completion adds the target note and, on Perfect or Great, its octave | 15 ms / 0.50 | 12 voxels of its colour. The grade comes with the second half, felt in both hands |
| Combo of 25 or more lost | The Miss sweep, louder. Over a mine, a wall or a broken beam it comes on top of their own sound | 45 ms / 0.60, both hands | Combo counter drops |
| Combo 25 / 50 / 100 / every 100 | Pitched accent arpeggio (3 notes, in key) | 3 × 12 ms / 0.6 | Combo counter swells, accent ring on the strike shell |
| Drop in a full live song | Song build | Idle hands only, above the danger zone. Three 12 ms ticks at 0.10, 0.15 and 0.20 in the last bar, a beat of silence, then 42 ms at 0.28 on the downbeat (30% stronger on the last drop) | Follows the gather, blackout and opening beams |
| Life under 25% | The music closes in: a low-pass from 18 kHz down to 2.5 kHz with the life left. Feedback and obstacle cues stay clear | Under 20%, a heartbeat on every beat, both hands: 30 ms / 0.25, left out where a hit is still being felt | The life bar turns red |
| Life back over 25% (after being under 20%) | A rising fifth in the song's key, 200 ms | none | The life bar turns green |
| The boss rises, 1.8 s before the fight's first beat | A low growl swells and climbs a fifth for 1.7 s, leaving 100 ms clear | none | It comes up out of the valley |
| The boss reels at half its armour | A clang an octave below a shield's | 60 ms, both hands | It rears back |
| The boss gets away | Its growl falls a fifth and dies in 1 s | none | It turns its back and sinks |
| Overdrive full / spent / over | Root then fifth / the same an octave up, held 300 ms / fifth then root | three ticks at 0.50 / 60 ms at 0.90 / 20 ms at 0.35, both hands | Gold (§4). While it runs the world is in its zone: the light beams stand in every section, twice as bright and turned to gold, tracers and the hot shards of Perfects and Greats are gold, and one gold wave runs out over the floor in 0.7 s as it begins. Reduced motion leaves out the wave and the shards, and the beams stand still |
| A or X with nothing to spend | A soft tick | 8 ms / 0.20, both hands | none |
| A gunship comes in to fire a slug, 1.3 s before the shot | An engine climbs on its side for 0.9 s, quiet again before the slug’s bark (`audio/src/synth/gunship.rs`). Pausing, seeking or failing stops it, as it does the growl | none | It swoops in and its eye lights |
| A gunship broken by the shot at its slug | 70 ms after the slug’s own sound, a low boom with falling rubble, from where it was | as the slug | It breaks into 24 blocks of its own with a shockwave |
| Run failed | A detuned buzz sinking two octaves, 400 ms, over a 1.5 s sweep of the music to 150 Hz | 120 ms / 0.80, both hands | Targets dissolve |
| Song cleared (last note judged, run alive) | Combo arpeggio: once for CLEAR, twice for FULL COMBO, three times for ALL PERFECT | 40 ms / 0.70 per arpeggio | `finale.rs`: the word above the HUD, light columns, a ring per arpeggio and 64 voxels during the 2 s tail. Reduce motion keeps only the word and steady columns. Not in the tutorial, section practice or calibration |

**Words fade in steps.** Grade words and point labels hold each shade of the hold ramp (1.0, 0.82, 0.68, 0.56) for a quarter of their 0.4 s, then go; they still shrink and rise smoothly (`mark_tone`). A broken combo's red steps back to its tier colour in four flat mixes over 0.35 s. Hit shock rings and the combo rim do the same on their own life, at 1.0, 0.75, 0.5 and 0.25, so they still end dark; the flash inside a ring is full only for its first quarter (`shock_tone`). They still grow smoothly. What a miss leaves behind steps too: the grey joints of a dropped hold fall through four flat greys, neighbours switching at different moments so each step shows as a checker of two (`fall_tone`), and a spared mine's X dims on the shock ring's quarters. The finish moment does the same: its rings go out strip by strip in four flat shares, neighbours switching at different moments, and its word and light columns rise and fade in those steps (`finale_tone`). The results fireworks' shards go out the same way, in four flat lights from 1.0 to 0.4 while they shrink smoothly (`spark_tone`). A shot letter of the title's name flashes white in three flat levels, its pieces fly out through the same four tones in a checker, and its blocks drop back in at 0.25 and brighten a tone at a time as they land (`title_tone`). A shed armour plate's steel and rivets lose their glow in four flat shares, the steel a dither ahead of the rivets, while it shrinks smoothly (`shed_glow`). A fleeing creature's glow goes out in four flat shares while it shrinks smoothly, a twin's halves a dither apart (`torn_tone`). The boss's hit flash, its ringing steel and its fallen plates go out in the same flat shares: the whitening a dither ahead of the glow, odd plates a dither ahead of even ones (`quest/src/boss.rs`). The early/late readout goes out in five flat tones from 1.0 to 0.3, its sign a dither ahead of its digits (`ms_tone`). The raced run's shot lines go out in four flat shares, left and right hand a dither apart (`ghost_tone`). A full Overdrive charge beats in four flat lights from 1.0 to 0.55, odd blocks a dither ahead of even ones and the letter (`charge_tone`). A held button (QUIT, a player's bin) fills in six blocks, the front one stepping up through four flat tones, and drains back down the same steps (`fill_steps`).

**Heartbeat.** On PCM controllers each critical beat gives a low 85 Hz knock, then a softer 20 ms knock at 170 Hz starting 90 ms after the first. The next shot can interrupt the pair. Vibration fallback keeps the single 30 ms pulse.

**On the beat.** The heartbeat and the ticks around a drop leave in the last frame before their beat is heard, with silence in front of them, so they are felt about 5 ms before the sound. Touch behind the sound is noticed sooner than touch ahead of it. The 10 ms allowed for the motor (`MOTOR_NS`, `quest/src/haptics.rs`) is a guess until it is measured. Feedback to a shot never waits, and a shot on the beat carries the rest of the pulse with it: each submission replaces the one before. Only the heartbeat's second knock is cut off. Vibration cannot wait inside a buffer, so it may start up to a frame earlier.

**Setbacks on PCM controllers.** A broken beam falls from 180 to 90 Hz in the holding hand. Losing a long streak gives two descending knocks in both hands (15 ms at 200 Hz, 15 ms silent, then 15 ms at 100 Hz at 70% strength). Failure slides from 240 to 60 Hz with the sound. A mine keeps its steady 90 Hz carrier. Vibration fallback uses the single pulses in the table. As a streak of 25 or more is lost the arena also goes 40% grey and clears within 0.4 s (not on reduced motion), and the top comes off the music for 0.2 s (low-pass at 6 kHz).

**Boss entrance.** Pausing, seeking or failing releases the growl over 1 ms. If the mixer already reached the entrance, rewinding for the resume count-in skips it, including in ENDLESS. Each fresh section practice pass gets its own entrance.

**Worth at the hit** (`game/popups.rs`). One label above the grade word: the combo on a milestone, else `X2` / `X4` / `X8` on a new multiplier, else the points (`+400`) once the multiplier is ×2 or more. Pips and held ticks show no points. A label or word that would cover a target ends at once, each on its own.

* Combo, multiplier and labels share one colour per tier: pale blue, mint, gold, pink. The gun barrel's resting glow rises with the tier but keeps the hand colour.
* The score rolls up in about 0.3 s, and the multiplier swells when it steps. Reduce motion shows the final score at once, with no swell and no rise.

**Hits brighten with the multiplier.** A Perfect or Great gains some of its note's double octave at ×2, ×4 and ×8 and gives up as much of the rest, so it gets brighter, not louder (`TIER_GLOW`, `audio/src/synth.rs`).

**Every sound means one thing.** A reward never uses a penalty's sound. `pulsefire-sim` fails if one of the newer cues (`audio/src/synth/cues.rs`) peaks less than 6 dB under the quietest song's drums.

**Shot weight.** Every shot tips the drawn gun up 7°, pushes it back 1.5 cm and shows a small star at the muzzle for about two frames. The aim, laser sight and tracer do not move. Reduce motion leaves the gun still. At x8 a tracer is half as wide again and lasts 120 ms instead of 90, and the muzzle light is 40% larger. The haptics do not follow the tier by length, as a pulse's length chooses its waveform (`haptics::carrier_hz`).

**A shot off the middle** breaks its target off the middle: the pieces on the far side fly up to 60% faster, those on the near side a little slower, and a shot low on the body throws them up. A bullseye opens an even fan, 20% harder. The two fans still keep the aim line clear.

**Hit-stop** on a Perfect grows with what breaks: 30 ms for a plain target, 40 ms for the last mite of a burst, 50 ms for a whole twin or the last of an armour. The boss hangs for 80 ms as it bursts. LAB: HIT STOP scales them all.

**Graded hits.** The table gives ordinary pulses. On PCM controllers Good sits at 130 Hz, Great at 170 Hz and Perfect at 210 Hz, so the grade can be felt as well as heard. Armour plates knock, the exposed core lands harder and splitter shards give a short tick. The PCM carrier is capped at a quarter of the controller sample rate.

| Hit | Good | Great | Perfect | PCM carrier |
| --- | --- | --- | --- | --- |
| Armour plate | 18 ms | 23 ms | 28 ms | 135 Hz |
| Exposed core | 24 ms | 29 ms | 34 ms | 105 Hz |
| Splitter shard | 13 ms | 16 ms | 19 ms | 230 Hz |

Amplitude rises in equal steps from base at ×1 to base + 0.10 at ×8. Early and late hits then lose up to 25% at the Good limit. Follow-up pips keep 80% of that strength, except the exposed core, which keeps the full timing-adjusted pulse. HAPTICS scales the result.

A second hit on the same hand less than 150 ms later, even on armour or shards, lasts only 11 ms (Perfect), 9 ms (Great) or 7 ms (Good). A completed twin pulses both hands for the full duration and strength of its grade and resets both timers. Mines always keep their warning pulse.

The three danger rows (`quest/src/danger.rs`) only apply to runs that can fail: not NO FAIL, the tutorial, section practice or calibration.

**Shell spring.** This is the original response from the [Slime Void section](research/00-foundations.md) of the foundations research:

* On a hit (Good or better) or a stray near-miss within 1.5 × radius, displace the visual shell along the impact vector by 0.06 m.
* Use a spring with ω = 60 rad/s and ζ = 0.75. It settles within 5% in about 85 ms, under the 100 ms gap between 16ths at 150 BPM.
* Stacked displacement is capped at 0.12 m. As implemented, each knock uses the spring's closed-form release response evaluated at display time (no integrator), so 72, 90 and 120 Hz draw the same shell position; a Linux test checks 90 vs 120 Hz.
* As implemented, the knock comes from any shot whose ray passes within 1.5 × radius of a live target (only the nearest along the ray), pushed along the shot and away from the ray. Hit targets shatter, so the visible wobble is on near-misses and early shots. Reduce motion turns it off.
* The **hit volume never moves**.
* Timbre randomisation is seeded by note ID, while onsets stay fixed.

**Tracers**:

* run from the barrel to the hit point or 30 m;
* are 6 mm core plus 20 mm additive halo, depth-tested;
* last 90 ms with a linear fade, with at most 16 live.

**Debris** (`quest/src/debris.rs`) follows brickmap's emissive cube particles: unlit cubes square to the world that fade in steps and shrink to nothing. A body breaks along a 3×3×3 grid into its species' own colours, and the pieces leave with the shot, away from the player, in two fans that keep the aim line and the grade clear. The boss falls apart from its own cells (`fall_apart`). At most 512 live, for 300–500 ms.

**Soundscapes** (`audio/src/ambience.rs`). Every song's world has its own procedural sound bed: dawn wind and birds, glass chimes, a fire, a meadow, a night pond, a machine hall, under water, a storm, a lamp-lit street, snow wind, the sea, rain, tin chimes. One synth plays them all from a table.

* 80% in menus without music and in the pause, 35% under menu music, none in calibration or while the player is away.
* In a song it follows the light show: up to 50% in intros, breaks and the dark beat before a drop, none in verses and drops.
* SETTINGS > AUDIO > WORLD sets its level (0 is off), under the MUSIC volume. The full-scale fade takes 0.8 s and a change of world passes through silence. A zero target fades out in about 5 ms or less once the mixer reads it.
* Levels are in the sim report; the WAVs are the `soundscapes` artifact of the CI workflow.

**The music follows the multiplier** (`audio/src/heat.rs`). In verses and drops each tier adds a layer to the song: x2 fuller hats and a doubled backbeat, x4 an arpeggio down the chord, x8 the tune an octave above (below where that would be shrill) under a high pad. A new layer starts with its next note; losing the combo fades them out in about a quarter of a second.

* Layers are extra events beside the song's schedule. Charts, judging, loudness trims and the song underneath are the same at any multiplier, and menus play the plain song.
* Each layer sits 6 to 19 LU under the plain song and all three add at most 2.5 LU. Where hits and obstacle warnings stand out (150 Hz to 2 kHz) the music rises by at most 1.5 dB. The sim report measures all of it and fails outside. They only use voices the song leaves free.
* Every song's first drop climbing from x2 to x8 and Overdrive, then losing it all, is in the `multiplier-layers` artifact of the CI workflow.

**Playing the song.** Perfect and Great play a short drum in the shooting hand. Great plays it just over half as hard. Good keeps its dull fall. The drum falls to the note an octave down, sometimes two on the left, with more upper sound on the right. Beats one and three carry more weight in sound, touch and the existing scenery reply. Its spacing and Reduce Motion still apply. At full SFX the music dips about 3 dB in 2 ms and returns by 72 ms.

Three and six consecutive Perfect shots add the third and fourth harmonics. A lower grade, miss or broken hold takes them away. Each clean four bars with targets gets a short answer at the next downbeat, using the note there. Holds sound between ticks, changing pitch with them. Breaking the hold stops that hand. The 300 ms answer and held notes are exceptions to the short tail rule.

[Timing and listening test](HIT_AUDIO.md)

**Perfects ring on the beat** (`audio/src/body.rs`, `quest/src/game/hit_body.rs`). A sound started when a shot is judged reaches the ear late by the frame, the audio buffer and the headset's own delay.

* So the note of every target is filed with the mixer 350 ms ahead. It starts on the target's exact sample if a hand that may shoot it is on it at that moment, as the mixer sees it.
* A Perfect keeps that note. The drum never waits for it. Anything else cuts it: Great, Good and Miss sound when they are judged, as does a Perfect whose hand arrived too late. The click, haptics and everything drawn always stay with the trigger.
* A hand can rest on its targets without firing. Once one of its notes was cut and the judge has seen no shot, the rest pass in silence until that hand shoots something. The other hand's notes ring on, and a late shot is not taken for an idle hand.
* A filed note keeps its place in the room while the head turns, until it starts. A pause between an early Perfect and its beat sounds the note at once.
* A twin files one chord, for when both hands are on their halves. WATCH knows its shots and rings them all on the beat.

**The tune waits for its hits** (LAB: TUNE WAITS, 0 to 20 dB; off by default until the owner has compared). The song's own note under a target, when it is the one the hit rings, starts that much quieter unless a hand is on the target. Any hit opens it within 25 ms; a miss leaves it faint. The player's hit then completes the song's note, in its own voice, octave and place, instead of adding a second one. It uses the notes filed for BEAT HITS, so it needs that on and HIT VOLUME above 0. Judging is unchanged. Tests: `audio/tests/tune.rs`.
* Judging, scores and replays do not change. `adb shell setprop debug.pulsefire.hitbody off` (then restart) turns it off. The log counts each run: `hit notes on_beat= late= cut=`.

**Feedback never masks the beat:**

* SFX are high-passed at 250 Hz (the kick and bass own the low end), and the SFX bus peaks at least 6 dB below the drum bus.
* **One exception: hits and shots have a body** (`audio/src/synth/thump.rs`). Except for plain tuned Perfects, which use the trigger drum instead, under each lies a 25 ms sine that falls fast, like the start of a kick drum: for a hit to its own note a few octaves down, heavier for a Perfect than a Good. It is added after the filter. Each kind sounds one at a time, so a twin is no heavier than a single. The sim fails if one comes within 6 dB of the quietest kick with its LAB knob all the way up.
* Small speakers lose the kick's fundamental. An opt-in stage (`audio/src/speaker.rs`) adds its harmonics 2 to 4, does the same for the bass, and trims the music below 80 Hz. Whether it becomes the default on the built-in speakers is decided on the headset (pass F2).
* Ordinary feedback tails last at most 120 ms or one sixteenth note, whichever is shorter. Mines, combo accents, recovery, failure and the boss entrance keep their own lengths.
* At most 8 SFX voices play at once. When full, cosmetic voices are dropped (and counted) before hit voices. If all eight are busy with feedback, a dodge or duck warning takes the oldest voice it can use. A new sound cannot replace a warning already playing.
* In the target field, feedback flashes stay at or below 40% of the brightness of an imminent target. The distant scenery and the platform rim have separate limits below.
* Combo accents are ducked under a hit on the same tick.
* Salience-3 accents light the backdrop and kicks light the land, together at most three times in any second (WCAG 2.3.1, for photosensitive players; `unhurried` in `quest/src/game.rs`, measured in pixels by the `flashes` screenshot set). A Perfect or Great shot can also light the beat sun, sky, beat lines and platform rim at up to 35% of an accent, and the land’s lamps at up to 17.5% of a kick. Each light uses the stronger cue. The hit fades to about 30% of its peak in 100 ms and ends at 500 ms.
* Burst pips count as shots. A twin lights the arena once, on completion. Hold ticks, mines and obstacles add no light. Reduce Motion, calibration and the fail sequence omit the hit lighting.

## 9. Art direction and performance budget

**Look**:

* Low-poly vector glow on a near-black arena. Geometry uses vertex colours plus an emissive scalar, with no textures except one SDF font atlas.
* The arena is a flight through a voxel biome, seen from a platform that never moves ([LOOK.md](LOOK.md)). Its lights flash with the kick.
* Glow comes from additive camera-facing halo quads, not bloom. As built: targets (growing with the core), tracers, hit flashes, muzzle flashes and stars; depth-tested, no depth write. Mines have none.
* The sky is a gradient in the song's palette (horizon haze, a halo behind the beat sun, a dim mirror image below the horizon) with about 110 stars, shaded only where nothing covers it. The backdrop pulse brightens the halo. High up, each biome has its own weather, clouds in two flat tones or northern lights, drifting slowly with the beat (`scenery::weather`).
* Every song has its own biome (`quest/src/terrain.rs`), coloured by the arena palette: First Light a moor with standing stones, Glasswork a glass canyon, Ember Relay basalt and a lava river, Static Bloom a meadow of giant flowers, Lantern Drift paddies and paper lanterns, Copper Circuit mesas with coil towers, Undertow the sea bed with kelp and ribs, Parallax Engine plates and slabs, Moth Parade a wood with lamps, Salt Radio snow, pines and masts, Second Wind an inlet between windmills, Night Courier a city, Tin Carousel a fairground. The land passes at 3 m per beat; a row of blocks lights up for every beat and a brighter one for every bar (SETTINGS > BEAT LINES). The stretch that passes during a drop is lit: shining ground, more lamps, and a pair of landmarks at every bar line. The MIDNIGHT arena keeps the moor, in grey under a near-black sky. Reduce motion holds the land still and removes flashes.
* Along the way stand built things in the biome's own style (`quest/src/terrain/structures.rs`): a gate over the way every eight bars, which the player passes under on a downbeat, towers, temples, viaducts and rock stacks beside it, and a bridge and ruins in the valley. Nothing enters the targets' space.
* The valley under the targets' paths stays more than 5 m below the platform, out to 17 m either side; only beyond that does anything rise. A test checks every vertex.
* The guns are built from 15.5 mm voxels in three tones of one metal (`GUN` in `quest/src/game.rs` is their side view). The barrel glows in the hand colour; a hit lights all of it and the light runs out at the muzzle.
* Bright values are reserved for imminent targets (inside 0.5 s of their note), tracers and hit bursts.
* Text is at least 1.2° of x-height, with no thin lines under 2 px at Quest resolution. Hand colours are always paired with a shape cue.

**Drifting air** (`quest/src/debris.rs`). Motes pass the player at the land's speed, 3 m per beat, and differ per song: embers, petals, bubbles, snow, rain and so on. Four wisps (tumbling swarms, after Scraped Again) keep up for a while. They brighten with the backdrop pulse, step darker in four depth bands towards the far end where targets come from, with wisps brightest at the heart in the same steps (`quest/src/air_tone.rs`), are greyed so none has a hand colour, and leave 2.2 m either side of the player open. A drop throws up voxel fountains beside the path, outside the target field, and again every four bars. MIDNIGHT thins the motes to 30%. Reduce motion holds them still, without fountains.

**Light show** (`quest/src/show.rs`). The arena follows the song's sections:

* The beat sun is cut into seven bars of light that flare on the accents. It stands behind the middle lanes, so it has no outline that could pass for a timing ring.
* Breaks and outros dim the sky, beat sun and land.
* In the four bars before a drop, the beat sun's bars fill with light from the bottom up. The last beat goes dark. No ring closes there: that would say “shoot now”.
* A drop opens with a wave across the valley and light beams in the song's accent colour. The multiplier lights them: one pair at x1, up to four at x8. Losing the combo puts them out. The last drop is brighter.
* Beams are dim, additive, 32 m away and outside the target field (a test checks this), and they flash only on salience-3 accents.
* MIDNIGHT shows it at 30%. Reduce motion turns it off.

**Budget (per frame, both eyes via multiview)**:

| Item | Budget |
| --- | --- |
| Refresh | 90 Hz default (11.1 ms), 120 Hz optional (8.3 ms) |
| CPU main thread | ≤ 5 ms game + render submit at 90 Hz |
| GPU | ≤ 8.5 ms at 90 Hz and ≤ 6.5 ms at 120 Hz, leaving compositor headroom |
| Draw calls | ≤ 60 (instanced: one per mesh/material class) |
| Triangles | ≤ 150k |
| Live targets | ≤ 32; ≤ 64 hold-path segments |
| MSAA / foveation | 4× MSAA; fixed foveation medium (high in menus is fine) |
| Post-processing | None full-screen |

## 10. Performance HUD, debug and replay

**Performance HUD.** A small panel, attached to the left wrist or fixed bottom-left, toggled in settings. It shows:

* refresh rate;
* CPU and GPU frame ms (p50/p99 over 5 s);
* missed and late frames;
* audio sample rate, burst size, buffer size, sharing mode and underrun count;
* audio anchor age;
* edge-to-sync delay (p50/p99);
* the last 16 judgement errors as ticks on a line, mean/SD error, and dropped SFX count;
* thermal or performance level if available.

Everything is also logged once per second to logcat as one line. When a run ends, one `perf song` line sums its whole live play: frames, late and dropped, and the p50, p99, slowest 1% and maximum of frame, CPU and GPU time (`quest/src/song_perf.rs`). `tools/headset_log.py` judges whole runs from it as well as from the per-second lines. When the runtime reports the compositor's dropped frames, the line ends with them (`comp dropped samples/rise/sum`), so the game's `late` count can be set beside the compositor's.

### Holding the frame rate

When the GPU cannot keep up in a song, the picture gives way instead of the frames ([`quality.rs`](../crates/quest/src/quality.rs)). Two seconds out of three with at least three missed frames and a GPU filling 85% of the frame lower the picture by one step:

| Step | What goes |
| --- | --- |
| 1 | The sky's weather fades out |
| 2 | Stronger foveation |
| 3 | Eye resolution 90% a side |
| 4 | Eye resolution 80% a side (64% of the pixels) |

* Missed frames without a full GPU change nothing, because a smaller picture would not help. Nor do frames the game's own work held up for 90% of the period. A pause starts the count afresh.
* Menus always draw at full size, for their text.
* A step comes back where the next song starts, if the last one was clean, never inside a song. If it was needed after all it stays away for the session, or until the display runs slower.
* Judging, scores and replays are not touched.
* `debug.pulsefire.quality` from `0` to `4` holds a step (`0` never lowers the picture, for measuring).

### LAB

Feel cannot be judged without a headset, so it is set inside one. With `debug.pulsefire.lab` on, SETTINGS and the pause menu have a LAB page: 16 knobs for drawing, sound and vibration, each with − and +, and A/B against the game's own value.

* The values live in [`knobs.rs`](../crates/core/src/knobs.rs), and nowhere else. They last until the game restarts.
* No knob may change a judgement. `quest/tests/knobs.rs` plays four charts with every knob at its lowest and its highest, and every outcome must be the same.
* Each turn is logged with its song and beat. `tools/headset_log.py --lab pf-session.log` prints where the knobs ended and the `sed` lines that make those values the game's.
* RIDE slows the land in songs, down to half. Walls and targets keep their speed.

### REPLAY

* **Results** shows the run you just played, even if you missed your best.
* **Song select** loads that player's saved best for the song and difficulty. Only a new best replaces the file. A chart update can leave the record intact but make its replay unplayable.

**What counts.** Feed presses, releases, aim and pause syncs to the judge in file order. Song frames already include the timing correction. Head inputs during crossings count for dodges. The separate pose track only draws ghost hands and gaze.

RESUME keeps the first head samples for each part of a crossing and skips obstacles already heard. If the trigger clock reaches the deadline while the crossing is still visible, only the dodge waits. Wait and ready markers identify the last legal head frame. WATCH cues the judged crossing even with different viewer offsets. [Timing details](reviews/astra4-20261219-0942.md).

**[File format](../crates/core/src/replay.rs).** Quest saves use `Replay::encode` (v9). The final four bytes hold Adler-32 over all preceding bytes. Obstacle level and head inputs date from v7, dodge timing markers from v8. `Replay::to_bytes` exports the oldest suitable layout without a checksum.

**Playback checks.** The profile and replay save separately. Before playing a file, Quest checks the audio sample rate, reconstructs the chart with the recorded modifier and rejudges the run. The chart hash must match, as must the score when a record exists. Files from v1–4 require a record to find the newest legacy rules that reproduce it. Refuse playback if no supported rules fit. Bump `judge::RULES` whenever outcomes can change.

### Debug modes

* **Autoplay** (a bot fires Perfect at each note).
* **Chart preview** with metronome and a lane overlay.
* **Practice**: loop a section at 100%, 90% or 75% tempo. The sequencer re-renders at the new tempo, so no time-stretching is needed. Scores, stars and replays are not saved. Count in for one to four whole bars to cover the target approach plus a beat. Fade out over one beat before restarting. Each full-tempo pass merges into a per-section **practice best** (best accuracy, FC if any pass was one), shown dim under the SECTION chip on song select; the in-run LOOP % turns gold when a pass improves it.
* **Desktop flat mode** loads songs and replays with a free camera and frame stepping, and writes PNG screenshots in CI.
* **Judgement overlay**: hit volumes as wireframes, and windows as a timeline strip.

## 11. MVP slice ordering

1. **M0 Metronome slice** (ARCHITECTURE first playable): click track, one Pulse target, tracked shot, early/late readout and logged clock anchors. Prove identical scoring under a delayed frame.
2. **M1 Core rules headless**: chart v1 parser and validator, all target types, windows per difficulty, resolution, health, score, combo and grades. Includes replay record/playback and desktop tests.
3. **M2 Synth and sequencer**: the full voice set, the song structure template, Glasswork rendered to WAV in CI, salience-tagged events, and the auto-charter producing 4 difficulties with fixtures.
4. **M3 Playable on Quest**: instanced targets, approach and timing ring, tracers, shot, hit and miss SFX, haptics and the shell spring, playing Glasswork Normal end to end with a results text log.
5. **M4 Full rules on device**: all target types, health/fail, No-Fail, the results screen and pause/resume with count-in.
6. **M5 Front end**: laser-pointer UI, song select with previews, settings, profile save and load, and stars/unlocks.
7. **M6 Calibration and tutorial**: both calibration steps, per-route offsets and the First Light tutorial.
8. **M7 Content**: the remaining six songs, palettes, colourblind sets, seated mode, and authored chart overrides where auto charts read poorly.
9. **M8 Polish and measurement**: performance HUD, 120 Hz option, particle/juice tuning against the masking rules, external latency measurement (ARCHITECTURE step 4) and a ten-minute soak.
