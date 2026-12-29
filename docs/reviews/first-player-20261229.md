# Pulsefire — the first forty minutes

Independent first-player review, 29 December 2026.

Quest 3. Adult player. First real headset session.

## The short version

The player should be able to discover three things without opening a menu.

1. Close the ring on the beat.
2. A clean hit sounds and feels unmistakably better.
3. An X means leave it alone.

At present the game asks the player to discover considerably more than that, and occasionally gives evidence against all three.

There is a good game here. The creatures have character, the guns answer promptly, the scenery belongs to the music, the charts have considerable structure and the deliberate progression through the Normal songs is a particularly good idea.

The outstanding problem is that a newcomer cannot reliably explain what just happened.

My strongest evidence is the owner's second question.

> Like is shooting mines good or bad, is it good or bad when it makes you try again - game does not really make it clear

These are basic questions about the direction of reward. A player who cannot answer them cannot learn by experimenting. Giving them more rewards, more enemies or more detailed statistics will have little effect until that changes.

## What I could establish

I read GAME_DESIGN, especially sections 2, 3, 6 and 7, LOOK, the scoring and feedback notes, and traced the relevant Rust implementation.

I generated the actual Easy, Normal and Hard charts for Glasswork, Ember Relay and Static Bloom through `pulsefire_game::authored::chart`. There are no authored overrides for these songs in the supplied archive.

I ran the workspace host tests and the Quest desktop library tests. All passed, including 1,151 Quest library tests.

I also ran temporary probes against the real judge and tutorial code. These included 10,000 randomized shot timings, 10,000 synthetic lesson score combinations, an idle tutorial and two otherwise identical mine warm-ups. The probes were temporary review instruments. They are not proposed changes to the project.

I rendered the screenshot tool with SwiftShader Vulkan, using the app, gameplay, mine and lesson sets. I inspected the pictures and enlarged selected left-eye crops using the screenshot camera's field of view to approximate 20 pixels per degree near the centre.

That enlargement cannot recover detail which the 960-pixel eye image did not contain. It cannot reproduce binocular depth, lens blur, head movement, peripheral attention or the physical effort of holding two controllers.

I did not play in a headset or listen to the rendered sound through Quest speakers. Descriptions of sound and touch below follow the code and design specifications. Predictions about a person's interpretation are hypotheses unless attributed to the owner.

### A necessary correction before drawing conclusions about the music

The session ran steadily at 72 Hz. Reported audio latency was 17 ms. The player's recorded mean hit error was close to zero, with a spread around 50–66 ms.

The saved input offset was −150 ms and the visual offset was +150 ms. The owner reports that the picture and sound were separated by 150 ms throughout the session.

That is enormous.

| Tempo | One beat | 150 ms as a share of a beat |
| --- | ---: | ---: |
| First Light, 90 BPM | 667 ms | 23% |
| Glasswork, 100 BPM | 600 ms | 25% |
| Ember Relay, 112 BPM | 536 ms | 28% |
| Static Bloom, 120 BPM | 500 ms | 30% |

At 72 Hz that is nearly eleven displayed frames.

A quarter-beat disagreement is enough to make a player feel that a deliberately placed target belongs to another musical event. The player may compensate successfully and still find the experience unsatisfying.

A near-zero mean tells us something about accepted shots after correction. It does not establish that the picture agrees with the speakers. It also leaves out the timing of many unsuccessful attempts.

The supplied branch already contains an important correction. `FrontEnd::guide_timed` in `crates/game/src/menu/guide.rs` estimates a negative visual offset only when the input value is **greater than** 60 ms. A large negative input no longer produces the opposite visual correction. The fresh-calibration path in `menu/sync.rs` also uses the positive threshold.

The first-launch description in GAME_DESIGN still says magnitude. That wording deserves correction when the calibration owner updates the notes.

I would check the previously saved profile on the actual device as well as a fresh slot. A corrected rule for accepting new measurements does not, by itself, establish what an old saved pair will do.

I would reserve judgement on changing chart placement until the owner has played the corrected build. There are independent reasons to improve the presentation immediately.

## 1. Following a new player through forty minutes

These are approximate stops on one plausible route. The player can skip lessons, go straight to Hard, retry, choose another song or spend time in menus. The game does not enforce a forty-minute sequence.

I assume somebody who likes shooting games, knows what a beat is, has used a Quest controller before and has never learned Pulsefire's vocabulary.

They will watch the thing they intend to shoot. They will occasionally glance at the score. They will remember the last two or three instructions. They are unlikely to study a histogram while another creature is arriving.

### Minute 0–1. Put on the headset

**What happens**

On a genuinely unused profile the game opens the guide. There is a substantial valley, the PULSEFIRE title, two guns and a dark panel. The largest choices are STAND and SIT. Above them are the hand count, dominant hand and CALM. SKIP is below.

The title, guns and narrow aiming rays already communicate a shooting game. Selection is an ordinary interface action, with interface sound rather than a musical judgement.

The welcome screenshot is reassuringly uncluttered. The posture choices are readable before the smaller controls.

**What the player probably thinks**

Choose whether I am standing or sitting. Then shoot things.

CALM might mean easier enemies, quieter music or a less exciting game. RIGHT might mean that only the right gun is enabled.

**What it really means**

`FrontEnd::begin_guide`, `choose_posture` and the welcome layout in `crates/game/src/menu/guide.rs` establish preferences with lasting consequences.

Seated changes the movement task. There are walls instead of overhead beams and a smaller lean. CALM enables Reduce Motion. One-hand play changes the chart transformation, reach, lesson selection and handling of paired enemies.

Dominant hand and number of hands are distinct choices.

**The gap**

The first two large buttons make sense. The smaller controls require knowledge of the game the player has yet to acquire.

The most consequential misunderstanding is CALM. Somebody who needs a quieter visual experience may overlook it. Somebody who wants a less punishing game may select it and be surprised.

Keep this screen. Give CALM a visual demonstration of a steady world and use the same name for the same setting later. Let the gun models themselves demonstrate one-hand selection.

### Minute 1–2. Trigger on click

**What happens**

AUDIO, TRIGGER ON CLICK, START and SKIP appear. The running screen contains a square frame, click and tap counts and B/Y BACK. The player hears a regular sequence at 100 BPM and presses a trigger.

The first four of 24 clicks are discarded. A steady, near-beat result can be accepted automatically after a brief display. Other cases offer ACCEPT or RETRY, or explain why another sample is needed.

The screenshot with `5 / 24   TAPS 0` makes a useful point. The game can tell that somebody is not responding.

**What the player probably thinks**

This is a timing game. I should try to get a good score here. Perhaps I should wait until I hear each click and then react.

A histogram with EARLY and LATE looks like a performance assessment. A check means I passed.

Some players will try to anticipate the next click. Others will react to it. Those are different tasks.

**What it really means**

This is a measurement. The game wants a repeatable estimate of the player's timing against the audio output.

The regular route checks sample count, median absolute deviation and median offset. It requires 15 of the last 20 taps, rejects excessive unevenness and rejects extreme offsets. The guide can automatically accept a median deviation of at most 15 ms within 60 ms of the beat.

The first launch does not normally ask the player to complete all three calibration screens.

The full calibration route later includes a moving ring against clicks and eight verification targets. The ring adjustment moves the picture in 2 ms steps. Verification can use the mean of at least four hits to suggest an input correction.

See `crates/core/src/calibration.rs`, `crates/game/src/calib.rs`, `menu/guide.rs`, `menu/sync.rs` and the calibration layout in `menu.rs`.

**The gap**

An exceptionally regular wrong strategy can produce a highly repeatable measurement. The numbers alone do not establish that the player understood the task.

There is another problem of transfer. The guide uses a square and taps. The main game uses moving creatures with rings. The full calibration screen actually contains a much clearer statement of the central rule, `RING = CLICK`, than the ordinary introduction does.

Before leaving calibration, demonstrate that relationship once in the same visual language as gameplay. Keep the automatic route short. Teach the player to join the pulse instead of chasing it.

Do not ask them to diagnose milliseconds.

### Minute 2. The first shot

This deserves its own entry.

**What happens**

A large gem hangs straight ahead. A ring breathes around it. SHOOT is directly above it.

The player fires. There is the shot click and initial pulse. A successful aim produces the Perfect sound, a 40 ms pulse at 0.7 before the strength setting, and an expanding ring in ordinary motion mode. The game recentres and starts the lessons.

`App::start_target_frame` and `App::draw_start_target` in `crates/quest/src/app.rs` make the rule explicit. Either hand, any time.

**What the player probably thinks**

When the ring surrounds a thing, I shoot it. If my aim is good I get a satisfying sound.

**What it really means**

This is a readiness, aiming and facing check. There is no beat requirement.

**The gap**

The first convincing example of a ring around a target teaches the wrong timing rule.

This is a stronger lesson than the text on the following screen because the player just performed the action and received the best sound.

Preserve the untimed check. Distinguish its appearance from the timed target. An aiming bracket or open sight would do. Reserve the fully closing ring for an event with a musical deadline.

### Minutes 2–4. ON BEAT

The internal stage is `Stage::Pulse`. The actual label is ON BEAT.

**What happens**

Eight either-hand targets arrive two beats apart. The player sees a creature, its approach and contracting ring, an increasingly bright core and the aiming rays. There are score digits, a life bar, a multiplier and progress pips below.

The `app-tutorial.png` render shows the creature high in view and ON BEAT well below the score. Both are legible when deliberately inspected. They compete for attention during a shot.

Successful shots make the target break, produce pitched sounds and give different pulses. An unaccepted pull still makes a gun sound and moves the gun. An untouched target eventually crumbles and escapes.

**What the player probably thinks**

Aim at the centre. Shoot when the object is close enough. The word GOOD means I did well. A particularly spectacular explosion might mean I shot the middle.

If the player hits six targets, the lesson can advance without the player understanding what separates an adequate shot from an excellent one.

**What it really means**

The ring's inner edge reaches the shell on the beat. `ring_lead`, `ring_level`, `ring_scale` and `core_glow` in `crates/quest/src/game.rs` implement the approach.

The final half-second takes the ring from three shell radii to one. It can first appear earlier, up to one second on Easy.

The code stops contracting the ring at zero. Its size then remains at the closed value while the target is pending, and the renderer stops drawing it after 100 ms late.

The judge uses a separate, symmetric time window.

| Grade | Easy | Normal | Hard |
| --- | ---: | ---: | ---: |
| Perfect | ±45 ms | ±38 ms | ±32 ms |
| Great | ±85 ms | ±72 ms | ±60 ms |
| Good | ±130 ms | ±110 ms | ±95 ms |

All three are successful hits. Good receives 35% accuracy credit. Great receives 70%. Perfect receives 100%.

The timing readout is enabled by default in `Key::range` in `crates/game/src/profile.rs`. `error_readout` draws a signed number under the score for up to 0.6 seconds after a hit.

**The gap**

The game gives a useful countdown without a comparably distinct arrival.

A player can recognize a closing circle and still have difficulty identifying the instant it closes, particularly against a moving creature with wings and a bright centre.

There is an asymmetry around the beat. Early, there is changing geometry. Late, there is a closed ring, then no ring. Some valid late shots on Easy and Normal remain possible after the ring disappears.

The signed number is in a different part of the scene. The player has to look away from the next target, interpret the sign and remember which shot produced it.

The ordinary-motion grade words are also surprising. The lowest successful grade gets GOOD. Great and Perfect normally get no grade word.

The first lesson should demonstrate the difference between early, on time and late at the target itself. It should do so before asking the player to infer it from score changes.

A clean shot on the beat should be the easiest event in the game to recognize.

### Minutes 4–6. HOLD

This is my best explanation of the owner's report about enemies with lines coming off them on the first levels.

**What happens**

A creature has a jointed body extending from it. A demonstration bead travels the path. The player shoots its head.

The first exercise stays in one place for three beats. The second moves sideways over three beats. The third takes six beats through a turn.

When held correctly there are repeating quiet sounds and pulses, a connected beam and a cursor consuming the path. A successful ending gives a stronger finish. Breaking the hold produces a downward sound, a pulse and grey collapsing pieces.

See `attempt_notes` and `passed` in `crates/game/src/tutorial.rs`, `Play::hold_scene`, `game/hold_input.rs`, `game/gnaw.rs` and `game/aftermath.rs`.

**What the player probably thinks**

The line may be a movement trail, a direction to swipe, a connection to another enemy, the enemy's tail, or part of the scenery.

A regular shot gives a real hit response. That is reasonable evidence that the action worked.

Some players naturally keep their finger down after pulling a trigger. They can earn extra credit without knowing why.

**What it really means**

Shoot the head on time. Keep the same trigger down. Keep the ray on the moving cursor. Follow it until the finish.

The head, sustain ticks and break are separate events. The ticks occur every 240 chart ticks, an eighth note at 480 ticks per quarter note. The judge allows a reaction interval at the start and some time outside the tube.

A release before the allowed end interval breaks the hold. Losing the tube for more than the allowed interval also breaks it.

A break resets the combo and has its own health cost. It does not simply increment the ordinary head-miss counter. Dropped ticks cost accuracy.

The lesson needs two thirds of the heads and 60% of the ticks.

**The gap**

The game has made the beginning of a hold sufficiently rewarding that it is possible to believe the task is finished.

The most important distinction is whether the trigger is currently down. A moving ghost shows where to aim. It cannot reliably show finger pressure.

Keep the head visibly connected to the gun after a successful start. Make a squeezed-trigger shape fill while the player holds it. Make the end visibly close that connection. If it breaks, show the open trigger shape at the break.

The player should be able to demonstrate this rule with the controller while saying nothing.

I would teach stationary holds first and defer the long moving turn until the first chart which needs it. The generated Easy evidence below makes a strong case for that change.

### Minutes 6–7. 2 SHOTS

The internal stage is TOUGH. On first launch its label is rightly simplified to 2 SHOTS.

**What happens**

A heavy enemy sits behind steel. Dashed shots demonstrate repeated hits. A plate comes away. The enemy stays. Each successful impact has a physical sound and a firm controller response.

A shot against steel outside the appropriate timing can still make a metal clang, sparks and a firmer buzz than an ordinary stray.

**What the player probably thinks**

This enemy has two health points. Double-click quickly. If the metal reacts, I am damaging it.

**What it really means**

The first exercise consists of four armoured enemies with two scheduled hits each. The second hit comes a beat after the first. Six of the eight hits are required.

A plate leaves on a decided beat even if that beat was missed. The hit sends it outwards. A miss lets it fall.

`armour_passed` and the first armour chart are in `tutorial.rs`. See also `game/plate_ring.rs` and `game/shed.rs`.

**The gap**

The words 2 SHOTS describe the quantity without communicating the interval. Rapid double-clicking is the natural shooter interpretation.

A plate departing after a miss can look like progress. A defensive clang can sound like a successful shot.

Keep the steel and the satisfying difference between the plate and exposed core. Show two distinct beat marks. After the first hit, leave the next closing ring visible on the remaining target. An early second pull should visibly rebound without removing the next beat mark.

### Minutes 7–9. DODGE

**What happens**

The player gets a wall from each side and then a beam, or a third wall when seated. There are ordinary shots between the movements. A white arrow shows the escape direction. Warning sounds arrive in advance.

The player feels a small response on passing and a much heavier consequence on collision. The scenery continues moving.

The first attempt has five ordinary targets. A retry can isolate the movement that went wrong.

**What the player probably thinks**

Move towards the arrow. Perhaps shoot a hole through the incoming wall. Perhaps move the guns out of its way.

The openings around targets can make the latter interpretations quite plausible.

**What it really means**

The tracked head must clear the crossing. Standing and seated movement requirements differ. Shooting a hole is not an option.

The lesson requires all three crossings, at least two hits and at most one missed ordinary shot. A player who dodges perfectly can therefore be asked to repeat DODGE because of shooting.

See `tutorial/dodge.rs`, `tutorial::passed`, `core/src/obstacle.rs`, `quest/src/obstacles.rs` and `obstacle_audio.rs`.

**The gap**

One lesson is checking two skills. Its verdict does not say which skill needs work.

This matters to someone who has just made an unfamiliar physical movement in a headset. If they successfully lean and get AGAIN, they may lean farther next time. More movement is not necessarily the answer.

Give separate, immediately recognizable confirmations for the crossing and the ordinary shot. On a repeated lesson show the action that caused the repeat.

Keep the arrow and the sound warning. The arrow is among the clearest action instructions in the game.

### Minutes 9–10. MIX and the first boss

**What happens**

The short first-launch MIX lasts eight bars. It combines pulses, holds, armour and, when enabled, a wall. Targets swoop before the final four bars, where a giant enemy throws them.

The boss can lose plates, react, stagger and disappear. The player hears a substantial fight rather than another exercise.

The stage ends with a completion signal and the tutorial leads to results.

**What the player probably thinks**

I passed the exam. The boss was the final test. Perhaps I was supposed to shoot the large thing directly.

**What it really means**

MIX always finishes successfully as a tutorial stage. The boss listens to the ordinary chart notes. Direct shots at its armour are strays.

The boss outcome is separate from ordinary score calculation. A boss can escape while the player proceeds.

`first_mix`, `Tutorial::finish`, `tutorial/mix_boss.rs`, `Play::boss_feels` and `quest/src/boss.rs` establish these roles.

**The gap**

The finale is enjoyable, but it is an unreliable certificate of understanding. A player who exhausted their attempts at HOLD can arrive here, shoot the heads again, watch a large spectacle and receive a completion celebration.

There is no need to fail a beginner out of MIX. Keep the generosity. Make completion mean that practice is finished, and show one specific skill worth another try if necessary.

A boss is worth keeping in the first ten minutes. It gives the player a reason to become better. Its vulnerable objects should be much more obviously the small, timed targets.

## 2. The meaning of AGAIN

This is the most concrete implementation issue I found.

`Tutorial::finish` in `crates/game/src/tutorial.rs` distinguishes four verdicts.

| Internal verdict | Visible word | Intended meaning |
| --- | --- | --- |
| Passed | OK | You met this exercise's requirement |
| Retry | AGAIN | You missed a requirement and will repeat it |
| MovedOn | NEXT | You did not meet it, but practice continues |
| Done | CLEAR | The sequence has ended |

The word appears for 1.6 seconds below the gameplay HUD. Used tries appear as small ticks. The retry colour is amber, distinct from the hand colours.

The code does useful remedial work. Failed lessons can slow down, shorten their reaches, repeat a difficult movement or isolate the part which went wrong.

The player receives very little explanation of that work.

AGAIN could easily mean an enthusiastic encore. NEXT sounds like normal progress. CLEAR sounds like victory.

The app adds another complication.

In `App::frame` in `crates/quest/src/app.rs`, Passed and Done produce a milestone sound and 40 ms pulses in both hands at amplitude 0.5. Retry uses an interface movement sound. MovedOn uses an interface selection sound.

At the end of a warm-up, `Tutorial::finish` stores the actual verdict for the visible overlay and then returns Done when there are no more stages.

That distinction is important.

### The failed warm-up experiment

I created a single MINE warm-up using `Tutorial::warm_up`. I supplied five successful ordinary hits and no ordinary misses.

| Mines hit | `passed(Stage::Mines, …)` | Returned by `finish` |
| ---: | --- | --- |
| 0 | true | Done |
| 1 | false | Done |

In the second case the stored overlay verdict is MovedOn. Its word is NEXT. The app receives Done and plays the same milestone sound and bilateral pulse as in the successful case.

The player can therefore do the forbidden action, fail the exercise and hear a celebration as the real song starts.

This is a genuine contradiction in the feedback. It is independent of the old calibration problem.

The same distinction matters for other last-stage warm-ups.

### The idle tutorial experiment

I advanced a first-launch tutorial with empty score states.

The stage sequence was:

- Pulse, Retry, Retry, MovedOn.
- Holds, Retry, Retry, MovedOn.
- Tough, Retry, Retry, MovedOn.
- Dodge, Retry, Retry, MovedOn.
- Mix, Done.

This is consistent with a deliberate policy of letting everybody reach the music. I support that policy.

The presentation needs to distinguish finishing practice from mastering an exercise.

### What I would change

Give the player a positive example of the right action, a specific correction when needed, and an unmistakable transition into the song.

| Situation | Suggested visible response | Suggested sound and touch |
| --- | --- | --- |
| Passed | Check shape and a short confirmation | Existing positive cadence |
| Retry | Repeat arrow and the failed action | Brief descending response, no victory pulse |
| Moving on after difficulty | Forward arrow and a practice reminder | Neutral transition |
| Last warm-up failed | The same neutral transition | No milestone |
| MIX finished | PRACTICE DONE | A transition into the first song |
| Song cleared | CLEAR and earned grade | Keep the earned celebration |

The action is more useful than the wording. A held trigger, two timed circles, a head moving past a wall or an untouched X can communicate a correction without a sentence.

Keep the exercises, thresholds and forward progress intact.

## 3. Entering the songs

### Minutes 10–12. Tutorial results and song selection

**What happens**

The first tutorial result offers PLAY. This starts Glasswork on Easy for the new player.

A player who enters song selection sees a song title, tempo, length, star slots, difficulty choices, level numbers and a large PLAY action. The song preview provides a reason to choose.

The supplied `app-song-select.png` shows Glasswork at 100 BPM and 2:26. Easy, Normal and Hard are available. Expert is locked.

The advanced controls arrive after a little experience. The guide deliberately keeps the first visit simpler.

**What the player probably thinks**

I know how to play shooters. Easy will probably be dull. Hard will have faster enemies and need better aim.

The four difficulty buttons look like versions of the same task.

**What it really means**

Difficulty changes the time windows, density, reach, hand requirements, note shapes, health penalties and the number of decisions that must be made together.

The chart progression deliberately introduces mechanics over successive Normal songs. Hard can use practically the entire vocabulary immediately.

The game's own rating gives Glasswork Easy level 2, Normal level 4 and Hard level 6 in the screenshot. These numbers have little meaning on a first visit.

See `FrontEnd::early`, `FrontEnd::spares`, the song layout in `menu.rs`, and `crates/audio/src/song/ramp.rs`.

**The gap**

The menu communicates an increase in difficulty without showing how the actual task changes.

A short playable preview would teach more than additional difficulty descriptions. Even a static row of the first unfamiliar shapes would help.

For a new player choosing Hard, offer a clear route into a safe attempt. Preserve the owner's ability to select it immediately.

The existing protection for beginners is more limited than they may expect. Until a first star is earned, Easy can become No-Fail when life reaches zero. That safety does not automatically accompany a first choice of Hard.

### Minutes 12–15. Glasswork

**What happens**

A cool glass canyon, crystal formations and small ray-like creatures replace the lesson environment. The music has bell-like notes and a gentle pace. The player hears a 600 ms beat.

The first three Easy targets come at ticks 0, 1920 and 3840. They are four beats apart.

There is time to aim. There is also time to wonder why the player should wait.

The first hold begins at tick 17280, 21.6 seconds into the song. It is stationary and lasts 900 ms. The first armour begins at 26.4 seconds and needs another hit one beat later.

**What the player probably thinks**

The animals are appearing to the music, loosely. Shoot them before they go past.

The occasional tail is decorative. The larger one needs extra damage.

If they came directly from the moving HOLD lesson, they may move a gun unnecessarily on the stationary hold.

**What it really means**

The generated Easy chart contains:

- 127 taps.
- Four holds.
- Four armoured heads.
- No mines, twins, splitters, shields or bursts.

All 135 chart starts are on whole beats.

All four holds stay in one place. Their lengths are 1.5, 1.5, 4 and 1.5 beats.

The first four-bar gaps give an excellent opportunity to learn anticipation. The game could use those gaps more deliberately.

On Normal the same song has 222 taps, seven holds and eleven armour starts. The second note is already a right-hand hold. Fifty-six of the 240 starts are on the intervening eighth notes.

**The gap**

This is the level where the player should fall in love with the connection between pulling a trigger and hearing the tune.

On Easy, more than 94% of the starts are ordinary taps. A player can have a generally successful run while misunderstanding nearly every unusual enemy.

The first hold appears sufficiently late that the tutorial explanation may already have faded. Its head rewards the familiar action. Its tail demands an occasionally used action with a quieter payoff.

The lesson should briefly return on that first hold, at the hold itself.

I would also test whether the first four-beat gaps need a more perceptible pulse in the existing music or environment. Leave the chart alone. First find out which sound the player thinks the target belongs to.

### Minutes 15–18. Ember Relay

**What happens**

Now the scene is charcoal, fireboxes, industrial structures and machinery. The rhythm is more driving. The beat is about 536 ms. The scenery and target shapes change substantially.

The first Easy taps again come four beats apart. The first stationary hold begins about 36.4 seconds in. The first armour begins about 38.6 seconds in.

The hold and repeated-armour actions return fairly close together after a long stretch of ordinary shooting.

**What the player probably thinks**

New world, new enemies, perhaps new rules. The lines on these machines might mean something different.

An experienced player may enjoy reading the new silhouettes. A newcomer may spend the first minute rediscovering which features matter.

**What it really means**

Easy has 156 taps, two holds and four armour starts. All 162 starts are on whole beats.

The two holds are stationary and last two and four beats.

Normal has 234 taps, 19 armour starts, nine twins and eight holds. The very first event is a twin.

Sixty of its 270 starts are on eighth-note offbeats.

The Normal progression has deliberately introduced paired targets at the second song.

**The gap**

The transition from Glasswork Normal to Ember Relay Normal is a genuine new coordination task. The very first note demands it.

A player who has learned to wait for one central ring must now hold two locations in view and press both triggers within a shared time limit.

There should be a recognizable visual family for each action across the two worlds. The creatures can change completely. The shape that means hold, the extra beat on armour and the twin timing cue should remain familiar.

The reward for a completed twin should be particularly convincing because it is the first moment when the player is making music with both hands together.

### Minutes 18–21. Static Bloom

**What happens**

A green meadow with pink flowers, arches and garden structures. Brighter material, a quicker tune and a 500 ms beat.

The opening Easy targets alternate from one side to another. The first hold arrives at 36 seconds. The first armoured head arrives much later, at 103 seconds.

The player has now seen three distinct visual worlds in less than ten minutes of songs.

**What the player probably thinks**

I am learning the game. The music is getting faster. I can mostly use the same strategy.

A player who completed the previous songs by shooting hold heads may feel this strategy has been confirmed three times.

**What it really means**

Easy has 169 taps, four holds and two armour starts. All 175 starts are on whole beats. All four holds are stationary.

Normal has 268 taps, 14 guards, eight holds, four twins, four splits and four armour starts. Seventy of the 302 starts are on eighth-note offbeats.

Normal's first split appears at 8.5 seconds. The first shield appears at 29.5 seconds.

This is the third deliberate step of the Normal ramp, introducing the more complicated TOUGH lesson.

**The gap**

Normal has stayed at roughly the same proportion of offbeat note starts across these three songs. The larger change is the variety of actions demanded.

A player who describes this as the music getting harder may actually be struggling to recognize a new kind of target quickly enough to act on the music.

That distinction matters for the remedy.

### What the three Easy charts actually teach

| Song | Taps | Holds | Armour starts | Total starts |
| --- | ---: | ---: | ---: | ---: |
| Glasswork | 127 | 4 | 4 | 135 |
| Ember Relay | 156 | 2 | 4 | 162 |
| Static Bloom | 169 | 4 | 2 | 175 |
| Total | 452 | 10 | 10 | 472 |

All 472 starts are on whole beats.

All ten holds are stationary.

A start here means a chart record. A hold produces additional ticks and armour produces additional shots. These figures do not count those separately.

Only one start in 47 is a hold. The player is spending far more time rehearsing ordinary shooting than rehearsing the action most likely to be misunderstood.

Three successful Easy songs are weak evidence of understanding the hold mechanic.

These charts also rule out several explanations of the owner's experience if those levels were played on Easy. There are no swipe instructions, burst chains, twin tethers or mines in them.

The hold body is the strongest candidate for the lines. I would ask the owner to identify it from a picture before claiming certainty. A gun sight, tracer, species detail or a different difficulty remains possible.

## 4. The lessons that arrive later

### Minutes 21–24. L R

**What happens**

Hand colours and bars indicate the required hand. Ghost shots from the wrong blaster pass through and fizzle. There is a clink and small pulse. The sequence starts with repeated pulls on each side and ends with faster switches.

**Likely interpretation**

The colours belong to the guns. The game may be demonstrating an enemy which needs a shot from the opposite side.

A dashed ray coming from my own gun is easy to imitate.

**Actual rule**

Use the hand shown by the body and side bar. The wrong hand is a stray. A target can be on the opposite side of the field from its required hand.

`Stage::Colours`, `Play::ghost_shot_demo` and `demo_shot_scene` implement the negative demonstration.

The one-hand route skips this lesson.

**Gap**

The first demonstration is a deliberate mistake. The player has only just learned to copy the guns.

Keep the wrong-hand example but immediately follow it with a successful example from the correct gun on the same target. Keep the side bar visible throughout. Make the difference readable in monochrome.

### Minutes 24–26. TOGETHER

**What happens**

Two creatures are linked. Dashed rays demonstrate the first two pairs. A chain lights along its links. The creatures lean towards one another and straighten for their beat.

The first half can break immediately with a small pitched confirmation and a 15 ms pulse. The full pair produces the joint outcome.

The `demo-twin.png` render shows the relationship between the two bodies clearly.

**Likely interpretation**

Shoot along the connecting line. Shoot one and then the other. The chain looks like a direction of travel or a path to follow.

When the first half breaks, the player has reasonable evidence that half the job is done.

**Actual rule**

Both hands must hit their assigned halves, each inside its ordinary window and within 60 ms of each other. The worse grade determines the pair.

At 72 Hz that coordination allowance is about 4.3 displayed frames.

See `TWIN_GAP_MS` and twin handling in `core/src/judge.rs`, `game/demo.rs`, `game/twin_lean.rs` and `Play::feedback_at`.

**Gap**

A line whose links light in sequence suggests a sequence. The required action is simultaneous.

Keep the chain. Emphasize a shared closure on both ends. An incomplete pair should leave unmistakable evidence of the missing half.

A perfect pair deserves a chord and a visually completed connection which an isolated half can never produce.

### Minutes 26–28. BURST

This arrives later in Normal progression, or sooner for somebody going directly to Hard.

**What happens**

A creature leads a row of small bodies. A demonstration bead sweeps across them. The waiting bodies tip along the line. Each successful pip makes a smaller response.

**Likely interpretation**

Drag the gun along the line while holding the trigger. That was the rule for another creature with a line.

**Actual rule**

Each pip needs a separate shot at its scheduled time. The spacing can be an eighth or a sixteenth note.

The head and pips each have judgement windows. The pips have smaller hit volumes. Missing a pip does not normally produce the full MISS word.

See `Stage::Bursts`, `burst_demo_scene`, `game/surge.rs` and `Shape::Burst` in `core/src/chart.rs`.

**Gap**

The hold and burst demonstrations both use moving guidance. Finger behaviour is opposite.

A continuous body should always mean hold. Separate, conspicuously disconnected pips should mean repeated pulls. The demonstration should show those pulls through distinct gun responses.

I would delay BURST until the player can reliably demonstrate HOLD.

### Minutes 28–30. TOUGH in full

**What happens**

Armour returns. A splitter carries two smaller targets which leave in opposite directions. A shielded enemy presents a bright diamond beside a metal face. Ghost shots demonstrate the first of each.

There are convincing metallic sounds, moving plates, sparks and defensive reactions.

**Likely interpretation**

These are all stronger enemies. Shoot repeatedly until their armour breaks.

Two smaller bodies flying out after a shot look like debris. A shield which reacts to a shot looks damageable.

**Actual rule**

Armour needs repeated timed shots in one place.

A splitter needs a shot at the parent and then two separately timed shots at its offspring. The offspring appear even if the parent was missed.

A guard needs a shot at the weak spot. A shot into the shield itself is a stray.

The full TOUGH lesson requires twelve successful shots from fourteen. Its retries adapt to the missed kind.

See `tutorial/tough.rs`, `game/split.rs`, `game/deflect.rs`, `game/topple.rs` and `tutorial::passed`.

**Gap**

These are three distinct actions sharing the same lesson name. They have different relationships to a failed first shot.

A player can reasonably confuse splitter offspring with the celebrated debris of a successful ordinary hit. A player can reasonably infer that the shield's excellent reaction means damage.

Teach one example at a time. Give live offspring the same unmistakable timing device as ordinary targets from the earliest safe moment. A blocked shot should look like rejection and leave the weak spot clearly inviting the next action.

### Minutes 30–32. MINE

This is the moment I would show to every person working on the game's feedback.

**What happens**

A dark faceted body carries violet thorns in an X. There is no timing ring. It moves more slowly. When aimed at, its thorns reach out and rattle.

The first mine in the exercise receives a ghost shot from a gun. There is an additional X, a fizzle and a small buzz. The exercise uses a recurring diamond of positions and ends with an ordinary target between two mines.

The `demo-mine.png` render shows a dashed gun ray reaching the X. A separate missed ordinary target is visible with MISS near it. The `demo-gate.png` render makes the ordinary ring between the two dark shapes comparatively easy to distinguish.

Shoot a real mine and its X bursts along the thorns, the shell drops apart, sparks emerge, a shockwave appears and the arena briefly loses colour. The sound is a 150 ms crunch. The firing hand receives an 80 ms pulse at full base amplitude.

Leave it alone and the X folds up quietly.

With Reduce Motion a mine hit retains a local MINE label. The ordinary presentation relies more heavily on the blast and surrounding consequences.

**Likely interpretation**

The special enemy is dangerous. Destroy it before it reaches me.

The gun demonstration shot tells me that it can be shot. The unusually substantial explosion and vibration tell me that I did something significant.

Perhaps shooting it is a bonus. Perhaps it is a bomb which destroys other enemies. Perhaps the X is its aiming mark.

Leaving it alone produces almost no evidence that I did the correct thing.

**Actual rule**

Do not shoot a mine.

There is no timing requirement for avoiding one. The judge can accept a mine hit throughout its approach, rather than just in a narrow beat window. A valid ordinary note takes priority, then a slug, then a mine.

Hitting a mine resets combo, costs health and hurts accuracy. An avoided mine adds no points or combo.

On Hard a mine costs 12 health. A regular missed head costs eight.

The lesson requires zero mines hit as well as sufficient ordinary hits.

See `core/src/judge.rs`, `core/src/score.rs`, `quest/src/game/bristle.rs`, `game/aftermath.rs`, `debris/blast.rs` and `Play::blow_mine`.

**Gap**

The player has learnt that a large reaction to shooting is rewarding. This enemy provides one of the largest reactions in the game.

The design already includes good warning features. The X is a sound choice for a shape cue. The dark body, lack of ring, slower motion and lack of a brightening core are all useful.

The missing piece is the direction of the outcome.

The game should demonstrate successful restraint before demonstrating the mistake. Let a conspicuous X pass untouched and visibly cancel itself. Then break it down into a simple gate with one ordinary shot.

On a mine hit, put a broken-chain or lost-life shape at the mine itself. Make the sound descend into a short interruption. Keep the warning vibration distinctive, with a different envelope from a rewarding powerful hit.

On a safe pass, a small closed check or intact-chain response during early teaching would be enough. It should not resemble points being awarded.

Do not make the mine visually resemble an especially valuable kill.

### Minutes 32–33. SLUG

**What happens**

A gunship arrives and fires a red, tailed projectile with a white centre. It heads towards the player. Ghost shots demonstrate intercepting it. Shooting it can also destroy the gunship. Moving the head out of the way works.

The player hears a warning, the firing event and an especially satisfying destruction if they intercept it.

**Likely interpretation**

This looks like another dangerous object which I should avoid shooting, just as the mine lesson taught me. Or perhaps all red things should be destroyed.

**Actual rule**

A slug is a moving obstacle. It can be shot at any moment during flight or avoided with the head.

Both resolve the obstacle successfully. A successful pass or interception earns obstacle points without adding combo.

A mine should never be shot. A slug may be shot. Neither has a musical timing ring.

`obstacle/slug.rs`, `obstacles/slug.rs`, `obstacles/gunner.rs` and `tutorial/slug.rs` implement this distinction.

The first six Normal songs exclude slugs under the current ramp rules.

**Gap**

There is a direct exception to the emerging beginner rule that a target without a ring should be left alone.

The forms differ sufficiently for an experienced player. The mental classification still costs time.

Keep slugs later. When introduced, give them a unique interceptable shape and demonstrate both successful choices. Never reuse the mine's X.

### Minutes 33–34. OVERDRIVE

**What happens**

Gold blocks beat and the appropriate button letters appear above the guns. The player must spend a full charge while continuing to shoot. A retry can begin with an empty bar.

**Likely interpretation**

I am doing well. The game has activated something automatically. Perhaps I should save the charge for the boss.

**Actual rule**

Press A or X. Overdrive doubles points for four bars. The exercise requires an activation and sufficient ordinary hits.

`overdrive::passed` checks that the charge was actually spent. A perfect shooting performance alone can fail this lesson.

The normal warm-up logic already defers Overdrive when another new lesson is needed.

**Gap**

This is an extra button task in a game whose main promise is shooting in time.

It adds strategic pleasure after the shooting itself feels good. It adds little during the first struggle to understand timing.

Keep the existing deferral. I would be comfortable letting a new player finish an hour without meeting Overdrive.

## 5. Trying Hard, failing and coming back

### Minutes 34–36. The first ten seconds of Hard

The owner's three rapid failures deserve more investigation than a statement that Hard is difficult.

The generated charts offer a useful explanation.

| Song | Opening Hard events |
| --- | --- |
| Glasswork | Moving left-hand hold at zero, opposite-side right shot at 0.9 s, left shot at 1.8 s, twin at 2.4 s, guard at 4.2 s |
| Ember Relay | Left shot at zero, moving right-hand hold at 0.54 s, left shot at 1.34 s, twin at 2.14 s, guard at 5.63 s |
| Static Bloom | Left shot at zero, shielded right shot at 0.25 s, left shot at 0.75 s, twin at 2 s, right hold at 3 s |

These times describe scheduled chart events relative to the song start. The display provides approach time before the notes.

The earliest mine in these three Hard charts is at 25.5 seconds in Glasswork. The others first appear about 36.2 and 48.1 seconds in.

Mines cannot explain a death inside the opening ten seconds of these particular charts.

**What happens**

The music starts. The player must recognize hand, location, timing and sometimes a moving hold or shield immediately. The welcome of a new song coincides with an examination of the entire control vocabulary.

The first mistakes break combo. Danger cues appear as health drops. The sound becomes less clean. More things are arriving.

At zero health the targets dissolve over 0.8 seconds and the music sweeps down over 1.5 seconds. Both hands receive the fail pulse, nominally 120 ms at 0.8.

**What the player probably thinks**

I barely started. The guns stopped working. The game suddenly ended. Maybe I chose an unsuitable difficulty. Maybe the tracking or timing check is broken.

After three such attempts, the safest decision is to stop exploring.

**What it really means**

Health starts at 60. A Hard full head miss costs eight. Eight such misses without recovery are enough to end a run. A stray costs one. A broken hold costs half an ordinary miss. Smaller parts apply smaller health changes.

The allowable timing has narrowed from ±130 ms to ±95 ms. A larger share of starts is now between beats.

| Song | Easy starts | Hard starts | Hard starts off the whole beat |
| --- | ---: | ---: | ---: |
| Glasswork | 135 | 323 | 147 |
| Ember Relay | 162 | 366 | 171 |
| Static Bloom | 175 | 399 | 170 |

Those records omit additional armour hits, burst pips, splitter shots and sustain ticks. The actual increase in performed actions is greater.

The first-launch protection applies to Easy. It is not general protection against rapid failure.

**The gap**

The player is being punished before they have enough observations to determine which skill is missing.

The carefully paced Normal progression is strongly preferable as the route into these actions. The menu does not communicate that progression clearly.

I would preserve Hard's charts and consequences. Offer an obvious safe preview with a short name such as TRY HARD, alongside the ranked start. Use existing practice or No-Fail capabilities and clearly show which mode is active.

After a rapid failure, provide a direct way to rehearse the opening at a manageable tempo. Tell the player whether the most consequential problem was unshot heads, incorrect hands, incomplete holds, obstacles or timing. Only make that claim when the recorded outcomes support it.

### Minutes 36–38. Results

**What happens**

There is a grade, score, accuracy, longest combo, a coloured judgement bar, numbers, stars, badges and potentially a boss result, missions or unlocks. Successful runs can have considerable celebration.

The second page has the named judgement counts, timing histogram, mean and spread, aim plots, section accuracy, mines, strays, obstacles and other details.

Buttons can include retry, section practice, replay, a recommended action and songs. Some become icons when space is crowded.

The actual `app-results-clear.png` shows a gold S+, 100%, a large score, a long combo, three stars, PERFECT RUN, NEW BEST and a new song unlock.

The file called `app-results-failed.png` actually shows Glasswork Easy with NO-FAIL, D, 0.00%, and 139 misses. This is a useful example of a player carried through a song. It should not be mistaken for a screenshot of an ordinary Hard life depletion.

**What the player probably thinks**

The grade tells me whether I am good. The rest is a collection of numbers. The prominent button is probably the recommended thing to do.

A D after a complete song may feel like failure. An F after ten seconds may feel like a technical problem. A new song unlock may be mistaken for evidence that all the previous skills were mastered.

**What it really means**

`results_front`, `results_stars` and `results_plots` distribute information over the two pages.

A normal failed run has a failed result. A No-Fail run can reach the end with very poor accuracy. A low-participation carried run can earn no star.

The first page's judgement breakdown uses position and colour. The actual words are on the second page.

`FrontEnd::next_step` contains thoughtful fallback logic. A failed attempt can suggest a lower difficulty. Repeated unsuccessful full-speed attempts can suggest 90% under the appropriate conditions. A failed 90% attempt can suggest 75%.

After failure, SONGS is the primary controller action. The recommended alternative can be elsewhere on the panel.

The score, accuracy and combo are different accounts of performance. Avoiding mines and passing obstacles affect them differently.

**The gap**

Results answer the question "how much?" in considerable detail. Their answer to "what should I do differently on the next attempt?" requires interpretation.

A person who shot a mine should be able to see a mine X with a simple count of hits to avoid. Somebody who repeatedly tapped holds should see an incomplete beam and a trigger. A person who cannot coordinate twins should see an unmatched pair.

Show the smallest useful explanation before the player is asked to choose another action.

Keep the plots for people interested in improving. They are valuable. Do not make the first useful explanation depend on finding them.

The old timing fault adds a caution. A suggestion to change offsets based on a modest mean error cannot repair every disagreement between sound, picture, aim and performance. A wide spread around zero is poor evidence for changing a constant offset.

### Minutes 38–40. Second launch

**What happens**

An existing player normally sees the title rather than the complete first-launch guide. The title has quiet music and shootable letters. The available buttons change with progress.

After first clearance the player has more destinations. Tutorial and calibration can disappear from their introductory positions. First Light remains accessible as the full lesson card. Calibration remains in Settings under Audio.

The difficulty selection uses prior play counts. The more frequently played difficulty wins, with the harder difficulty winning a tie under `usual_difficulty`.

The profile saves preferences, records, output-specific offsets and which later lessons are considered taught.

**What the player probably thinks**

I will return to the place where I left off. The game knows how well I did. If I still need help with those enemies I expect to see their lesson again.

If I kept retrying Hard, I may expect the game to remember the level I could actually complete.

**What it really means**

The game remembers attempts and introduction state. These are different from skill.

Before a warm-up starts, `App` calls `self.fe.taught(t.teaches())`. It then starts the warm-up. A restart can go directly to the song.

Consequently a lesson can be considered introduced even when the player did not master it or left during the lesson.

Repeated failures can also influence which difficulty is selected on the next launch because the calculation uses plays.

**The gap**

The game can remember that it showed somebody a lesson without remembering whether the lesson helped.

This is a reasonable implementation of a promise not to interrupt repeated play. Preserve that promise.

Make a missed lesson easy to find from the song and results where it matters. A small action icon leading to a short exercise would be preferable to making the player repeat the entire First Light sequence.

On returning after several very short failures, make the last comfortable song easy to select. Keep the user's previous selection available.

The owner's first return to this particular build should also include checking the saved audio route and offsets.

## 6. Ten gaps ranked by enjoyment lost

This ranking weighs frequency, likelihood of misunderstanding and how much the mistake interrupts the music.

| Rank | Gap | Why it costs enjoyment | First evidence to look for |
| ---: | --- | --- | --- |
| 1 | The instant to fire has insufficient distinction | Every note depends on it. The old timing fault made it much worse. | Can a new player predict the closing instant without being told? |
| 2 | Early, late and poor aim are hard to separate | The player cannot correct their own technique reliably. | Can they explain a just-missed shot before seeing results? |
| 3 | The best hit receives an ambiguous visual answer | The central pleasure of getting better is weakened hundreds of times per song. | Can they identify their best shot with the score hidden? |
| 4 | A mine produces a spectacular shooting reward | The player may rehearse the wrong action. | Do they voluntarily leave the next mine alone? |
| 5 | Lesson completion can celebrate an unmet requirement | The game undermines its own authority as a teacher. | Can they tell pass, repeat and moving on apart by sound? |
| 6 | Hard can end before the player understands the opening | It can end exploration of the higher difficulties entirely. | Do players return willingly after their first quick failure? |
| 7 | A hold head looks like a completed kill | The ordinary shooting habit conceals an additional task. | Does the trigger stay down on the next unfamiliar hold? |
| 8 | Different connecting lines demand opposite actions | The player spends attention classifying decorations during the beat. | Can they demonstrate hold, twin and burst after a gap? |
| 9 | Beat placement and musical emphasis can feel disconnected | The player shoots an animation instead of joining a piece of music. | Does the complaint persist with verified synchronization? |
| 10 | Results and returning menus offer little specific recovery | Curiosity gives way to uncertainty about the next attempt. | Can the player find and practise their problem within ten seconds? |

The ninth item would move much higher if the owner still felt the same after a synchronized session. The current evidence is too confounded to recommend changing the music generator.

## 7. Which five things earn their place in the first hour?

The game has enough ideas for a long progression. It need not establish all of them in the opening session.

I would build the first hour around these five actions.

### 1. Shoot an ordinary target in time

This is the game. It should be satisfying with an empty score display and a single repeated location.

The lesson includes the difference between a clean beat, an early attempt, a late attempt and poor aim.

### 2. Use the indicated hand

This gives the player a reason to own two guns and produces a physical musical pattern.

Either-hand targets remain useful. The side mark must work without identifying hue. One-hand mode should continue to omit the second-hand requirement.

### 3. Keep a trigger down

A stationary sustain adds musical duration. It is a valuable contrast with a short shot.

Introduce movement only when the chart needs it. The three early Easy charts offer ten stationary opportunities.

### 4. Shoot the same place on two beats

Armour provides a particularly good answer to one of the puzzles of a rhythm shooter. The player has to remain patient after a correct shot instead of immediately spraying more bullets.

The two impacts can sound wonderful together.

### 5. Move the head past an obstacle

A simple directional movement adds physical involvement and makes VR essential to the experience.

Keep it optional, comfortable and compatible with seated play. Preserve the existing warning and arrow.

### What should arrive later?

| Feature | Recommendation |
| --- | --- |
| Moving holds | Introduce immediately before the first moving hold becomes relevant. Keep the stationary exercise. |
| Twins | First valuable extension of two-hand play. The existing second Normal song is a defensible introduction. |
| Mines | Teach just before a chart containing them, with a demonstrated safe pass first. Do not introduce them merely to make an early level busier. |
| Splitters | Wait until the player can distinguish debris from active targets quickly. |
| Shields | Introduce separately from splitters when practical. Their correction is aim, whereas the splitter's correction is timing and movement. |
| Bursts | Wait until repeated pulls and holds can be distinguished without reading. |
| Slugs | Later still. They require an exception to the ordinary ring and hazard rules. |
| Overdrive | Keep as an optional discovery once the player can sustain a streak. |
| Boss | Keep the spectacle early. Make it an application of ordinary shooting with no additional control to learn. |
| Swoops | Keep where they express a musical change. Preserve the straight final approach and Reduce Motion route. |
| Missions and medals | Reveal after the player has a reason to replay a song. |
| Modifiers | Keep accessible to experienced players. Do not burden the beginner with learning them. |
| Detailed timing, aim plots and judgement overlays | Keep as improvement tools. They should not be needed to distinguish success. |

This is a teaching recommendation. It does not require regenerating a chart, changing a hash or removing encounters from existing songs.

The existing `FIRST`, `LATER`, `tutorial::needs`, `audio/src/song/ramp.rs` and `NORMAL_WITHOUT_SLUGS` already provide much of the required structure.

The biggest opportunity is to reduce what must be remembered between instruction and use.

## 8. What three established games teach

These are comparisons of broad interaction ideas. The links identify the games or relevant implementation. I could inspect StepMania's public source location. The other product sites were not reachable from this review environment, so their links are references rather than newly verified documentation.

### Beat Saber

[Official site](https://beatsaber.com/) · [Steam product page](https://store.steampowered.com/app/620980/Beat_Saber/)

**The right moment**

The approaching block passes through a familiar physical cutting area. The player's own swing gives a reference for arrival. The arrow describes action before the block arrives.

**A good hit**

The block visibly separates along the cut. Sound and controller vibration agree with the motion that made it happen.

**A bad hit**

A missed or incorrect cut produces an unmistakably different result. The player can often see the relationship between their motion and the error.

**A forbidden target**

Bombs have a conspicuously different silhouette and lack the invitation to make a normal directional cut. Striking one is an adverse event.

**What to take**

Give the player a stable event to aim for. Make successful destruction explain the action that caused it. Reserve the forbidden silhouette for one instruction.

Pulsefire can accomplish this at seven metres with the existing virtual strike surface. It does not need flying blocks, swords or directional cuts.

The deepest lesson is that the player should be able to point to what they did correctly.

### Pistol Whip

[Steam product page](https://store.steampowered.com/app/1079800/Pistol_Whip/) · [Cloudhead Games](https://cloudheadgames.com/)

**The right moment**

The musical pulse is available throughout the shooting experience. The player chooses when to use a shot in relation to that pulse. The environment supports the beat.

**A good hit**

The shot, enemy reaction and score response reinforce a successful rhythmic action. Shooting itself remains enjoyable before the player understands optimal scoring.

**A bad hit**

A poorly timed but accurately directed shot can still have a useful gameplay consequence while earning less. Missing, incoming fire and injury communicate different problems.

**A forbidden target**

There is no exact equivalent of Pulsefire's mine in the ordinary enemy vocabulary. Incoming threats and obstacles have their own behaviour and require evasive action. Their appearance and movement identify a different task.

That difference is instructive. A game can avoid teaching a complicated exception by keeping enemy actions and environmental hazards visibly separate.

**What to take**

The music should make the player want to fire before the target tells them to. The gun can answer immediately while the additional reward for a clean beat remains distinct.

Pulsefire has stricter scheduled targets. Preserve that identity. Do not adopt another game's scoring or combat rules.

### StepMania

[Project](https://www.stepmania.com/) · [Player judgement implementation](https://github.com/stepmania/stepmania/blob/5_1-new/src/Player.cpp)

Exact graphics and terminology vary with theme and game mode.

**The right moment**

A moving note meets a fixed receptor. The reference remains stable when the notes change. The player learns one spatial coincidence and reuses it.

**A good hit**

The receptor reacts and the judgement appears in a familiar place. Over time a player learns the relative ordering of the judgements.

**A bad hit**

A lower judgement or miss has a different visual result. Timing information can be presented without changing the note itself. A hold has an observable ongoing state and an ending.

**A forbidden target**

Mines have a distinct appearance and are avoided rather than performed as ordinary notes. Hitting and avoiding a mine are separate outcomes in the game logic.

**What to take**

A stable reference and a moving countdown are complementary. The player can learn what it means for two shapes to coincide.

Pulsefire can use a small, stable registration mark belonging to each target. It does not need permanent screen-space lanes.

The hold comparison is particularly valuable. The start, sustained state and finish must all be readable.

### The common lesson

All three allow the player to understand the action before understanding the score mathematics.

Pulsefire already has the raw ingredients. The most useful change would be agreement between the countdown, reaction, sound, controller and eventual instruction.

## 9. The first 150 milliseconds after pulling the trigger

This is where a rhythm shooter earns another shot.

### What is actually happening

The relevant paths include:

- `crates/quest/src/trigger.rs` and `input_poll.rs` for trigger acquisition.
- `App::early_clicks` in `quest/src/app/clicks.rs`.
- `Play::trigger_feedback`, `queue_shot`, `continue_update`, `feedback_at` and `tracer_scene` in `quest/src/game.rs`.
- `Judge::update` and input resolution in `core/src/judge.rs`.
- `game/deflect.rs`, `game/plate_ring.rs`, `game/grade.rs` and `game/popups.rs`.
- `quest/src/haptics.rs`, the audio queue, mixer and synthesizer.
- `Knob::HitStop` in `core/src/knobs.rs`.

There are several clocks involved. The physical trigger edge, observed input, corrected song frame, judgement, rendered frame, audio delivery and controller actuation are not one event.

The early-click path can submit the shot sound before the ordinary judgement path. A successful early submission suppresses the corresponding later click. This is good engineering for responsiveness.

The trigger itself requests a 10 ms pulse at 0.30. The judgement adds its own response. These commands are subject to the actual haptic implementation and the player's strength setting, which defaults to 70%.

The following table gives base requests and authored durations. It does not claim the hardware physically reproduces every pulse independently.

| Outcome | Sound | Touch before setting | Visual |
| --- | --- | --- | --- |
| Any trigger | Noise click and falling blip, up to 80 ms | 10 ms at 0.30 | Gun movement, muzzle star and tracer |
| Perfect | Sharp attack, tuned impact and upper interval, up to 120 ms | 25 ms at 0.90 | 24 pieces, bright ring, 30 ms hold on ordinary hits |
| Great | Softer attack, tuned note and falling tone | 20 ms at 0.70 | 16 pieces and ring |
| Good | Quieter falling sound and noise, up to 100 ms | 15 ms at 0.50 | Eight grey pieces, dim ring, GOOD |
| Ordinary stray | Dull clink | 8 ms at 0.20 | No successful target consumption |
| Expired head | Soft downward sweep | 25 ms at 0.30 in applicable hand or hands | Grey crumble, MISS and usually escape |
| Mine hit | Crushed crunch for 150 ms | 80 ms at 1.00 | Large blast and shockwave in ordinary motion mode |

There are additional variants for armour, shields, twins, fast runs, bullseyes, hold parts and combo events.

A rapid sequence can shorten the ordinary Good, Great and Perfect pulses to 7, 9 and 11 ms respectively. The previous impact and the type of target matter.

A bullseye adds a glint and a central visual response. Combo tiers change the impact and tracer. A successful shot can also light the scenery when the musical accent spacing permits.

There is already a lot happening.

### Frame by frame at the owner's 72 Hz

One displayed interval is approximately 13.89 ms.

For clarity this example uses an isolated, ordinary Perfect at low multiplier, with the trigger and judgement available in the same update. The time origin is the game's initial feedback request.

Real device latency can shift the first visible response. The sound figure of 17 ms is the reported session figure, not a measured timestamp for every effect. The following is an interpretation of authored envelopes.

| Frame | Approximate time | Existing response | What the player should understand |
| --- | ---: | --- | --- |
| 0 | 0 ms | Trigger click requested, recoil begins, tracer created, muzzle star, initial pulse. A judged hit can already request its impact and stronger pulse. | My gun fired exactly when I pulled. |
| 1 | 14 ms | Muzzle star remains. Tracer and brighter success response are visible. Perfect pieces remain near the original body. Initial pulse has nominally ended. | I struck this particular creature. |
| 2 | 28 ms | The 25 ms muzzle star and nominal ordinary Perfect pulse are ending. The 30 ms Perfect hold is almost finished. | That was a clean beat. |
| 3 | 42 ms | The held pieces are free. The published 40 ms tracer reward is ending. The ordinary Perfect shock ring has begun. | This hit was better than a merely adequate shot. |
| 4 | 56 ms | Debris separates to the sides. Gun movement is returning. The pitched impact continues. | I can move my attention to the next target. |
| 5 | 69 ms | The base tracer is fading. The shot sound is approaching its end. The impact tail remains. | My hand is free for the next pull. |
| 6 | 83 ms | The ordinary click envelope is over. Most of the 90 ms tracer lifetime has elapsed. | The music is again the dominant sound. |
| 7 | 97 ms | The ordinary tracer has ended. A Good sound would be near its end. The impact ring and debris can remain. | Any correction must already have registered. |
| 8 | 111 ms | A Perfect or Great sound may still be audible. A mine's crunch continues. | The next event has priority. |
| 9 | 125 ms | The ordinary pitched impact has reached its nominal end. A mine still has an audible tail. | Success and danger should remain distinguishable. |
| 10 | 139 ms | Persistent rings, pieces and grade marks can remain. Most individual gun feedback is over. | Nothing from the old target should conceal the new one. |
| 11 | 153 ms | Beyond the requested interval. The Good ring has reached its nominal duration. The mine sound has ended. Longer marks and rings can remain. | The prior decision is settled. |

`STAR_SECS` is 25 ms. `TRACER_SECS` is 90 ms. The grade marks can last 400 ms. Ordinary shock durations are 200, 180 and 150 ms for Perfect, Great and Good, with the Perfect hold preceding its ring.

A player does not consciously count any of that. They experience one short physical gesture.

### What makes it satisfying

A good gun answers immediately.

A good rhythm game makes the player feel responsible for the musical accent.

A good rhythm shooter must do both without confusing a trigger pull with a successful timed hit.

I would aim for three perceptual moments.

**The pull, through about 15 ms of authored response**

A short mechanical click, small physical acknowledgement and an immediate visible relationship between the gun and its line of fire.

Keep this dependable for all legal pulls. Do not make the gun feel broken after a mistake.

**The decision, roughly 15–45 ms**

Give the target a different visual outcome for a clean beat, partial timing credit, rejection and harm.

The cleanest hit needs a distinctive resolved shape and tuned attack. The adequate hit should feel lighter. An unaccepted shot should leave the target visibly pending when that is true. A mine should unmistakably damage something the player owns.

Make the important distinction available in the first few displayed frames.

**The release, roughly 45–150 ms**

Let the successful response finish musically. Keep the next target clear. Allow the first fragments to leave the centre and keep the main pulse audible.

A long sustain or rapid path is an exception because the previous action genuinely continues. Its ongoing visual state must survive the initial reward.

### The unusually difficult error case

I checked a correctly aimed, isolated target with the actual judge.

For Easy, consider these two attempts.

| Pull | Outcome |
| --- | --- |
| 131 ms early | Stray. The target remains available. A subsequent on-time pull can be Perfect. |
| 130 ms early | Good. The target is consumed. A subsequent on-time pull at that empty location will normally be a stray. |

The same boundary occurs at 96 and 95 ms early on Hard.

The difference is one millisecond. The right next action is opposite.

This is sound deterministic judging. It is also an unusually demanding feedback problem.

A player just outside the window can see a tracer stop near the enemy, see the enemy react physically to the nearby ray, hear a click and receive a pulse. They may stop shooting because they think they succeeded.

A player just inside the window receives GOOD and a grey breakup. They may shoot again because it did not feel like a complete success.

The clearer the distinction between **still available** and **consumed**, the less confusion there will be around the legitimate boundary.

### A miss is often a second event

The judge allows 50 ms of late processing grace. This is important for delayed input handling. It does not extend the accepted shot window.

An unhit Easy target can emit its expiry miss after the 130 ms allowable window plus processing grace, unless a later edge resolves the ordering sooner.

A shot that was much too early can therefore produce a gun click and a stray response, followed appreciably later by the creature's expiry, MISS and a second pulse.

The player may attribute the second event to another target.

I would preserve the grace and the event order. The first response should clearly show that the shot was rejected. The later miss should be recognizable as that same target escaping.

### Do not guess a reason the judge does not know

It is tempting to label every stray EARLY.

A stray can be poor aim, wrong hand, an extra pull after consumption, a shield, an inactive hand, a timing error or simply a shot at empty space.

Only present a timing correction when the display can identify a credible intended target and the sign is known. A clean signed error on an accepted hit is much stronger evidence than an arbitrary nearest creature.

Keep ambiguous cases neutral. A false instruction damages learning more than a short clink.

### Why I would resist adding more effects

There are already muzzle stars, gun motion, tracers, shattering bodies, fragments, sparks, shock rings, hit glows, combo milestones, score changes, grade marks, species reactions, scenery pulses and hand feedback.

The ordinary `normal-combo.png` crop shows a large coloured ring, a separate pale inner response, bright square fragments and two guns' lines converging in a compact area.

At the head's normal viewing direction the picture has enough activity. The improvement is a clearer ordering of events.

A 36 mm glyph pixel at seven metres subtends approximately 0.295 degrees, about six pixels at 20 pixels per degree. That is useful for a stationary word. It becomes a very different reading task when the word is moving, shrinking, competing with fragments and disappearing while the player acquires another target.

Use words sparingly, especially in dense sequences. Prefer a large difference in shape and behaviour which survives peripheral vision.

Preserve Reduce Motion. Use stable shapes, instant state changes and distinct sound and touch. No additional full-field flashes are needed.

`game/hit_glow.rs` already spaces musical accents and hit replies by 0.35 seconds. Preserve the combined flash limit. A new response must not create a separate unrestricted source of light pulses.

## 10. How closely should the song and chart agree?

The code provides a stronger musical foundation than the first impression suggests.

`Song::chart_with` in `crates/audio/src/song.rs` selects events according to musical salience and instrument priority, chooses among simultaneous events, incorporates the tune where appropriate and applies section-dependent density and reach rules.

Easy deliberately admits additional whole-beat drop material. Normal introduces more intervening events. Different sections have different caps. The first songs also use progression restrictions.

This is meaningful design work.

There are three different musical questions.

### Is the clock right?

A headset test must establish that the actual heard click and actual seen closure agree. Do this before evaluating the composition.

The saved timing fault is enough to account for a significant part of the first report.

### Can I hear the event I am shooting?

A scheduled musical event can be present without being perceptually prominent.

A player may hear the bass drum while a target follows a pluck. Another musical part might mask that pluck. The player's own gunshot could obscure it. Several events can share one chart tick.

A chart being on the grid is insufficient evidence that the player can hear its intended line.

For Glasswork, ask the owner to hum or tap the sound they believe the target belongs to. Play a short section without shooting and repeat with shooting. Observe whether their prediction changes.

If the target follows a sound they cannot hear, investigate the balance and the impact timbre before changing note positions.

### Does my action complete the music?

A well-timed hit has a tuned response. The music also gains layers with increasing multiplier. These are good foundations.

The critical experience is whether the player hears the result as something they contributed.

A plausible experiment would be a short comparison of the existing mix and a mix where the successful impact more clearly reinforces the existing musical voice at the same event. Preserve timing and avoid making the whole mix louder.

If people prefer the second version and can better predict the next shot, that is evidence for further work.

If synchronization alone resolves the complaint, leave the music alone.

## 11. Hostile checks and a sceptical reading

### I tried to invalidate the obvious explanations

**"The first songs are full of strange targets."**

The Easy charts do not support this. Their unusual note starts are sparse. Sparse actions can be harder to learn because the next opportunity arrives so late.

**"The player must have been seeing mines on Easy."**

The three generated Easy charts contain none. The mine experience must have come from another chart, a lesson, a different mode or a different visual identification.

**"Just tapping a hold cannot work."**

The head is a real scored hit. It can produce a convincing immediate response. A later break has separate accounting. The player is describing something the implementation makes possible.

**"Good hit timing proves the picture and sound were fine."**

The recorded mean is conditional on accepted hits and adjusted clock values. It cannot prove audiovisual agreement.

**"The game does not have early/late feedback."**

It does. It is a signed numeric HUD readout enabled by default. The concern is whether the player can use it in the time and place available.

**"There is no difference between a successful shot and a bad shot."**

There are many programmed differences. Their interpretation is the problem. A 25 ms versus 20 ms request and a 24 versus 16 piece breakup may be insufficient as the primary lesson for a new player.

**"The movement lesson is unfair."**

Its pass predicate is deterministic and gives considerable room for shooting errors. The issue is the feedback when successful movement and insufficient shooting occur together.

**"The game should make Hard easier."**

The generated openings are challenging enough to explain very short failures. That establishes a need for a more helpful approach to Hard. It does not establish a need to alter Hard's scoring or charts.

### Independent checks

The temporary judge check used an isolated target, exact aim, 48 kHz song frames and deterministic randomized integer timing errors in the range −200 through +200 ms.

I ran 5,000 Easy and 5,000 Hard cases. The outcomes agreed with the published inclusive grade boundaries. A corrected on-time pull after a too-early stray worked. Late out-of-window attempts produced the missed target and the stray.

The tutorial probe generated 10,000 synthetic score states with varied successful counts, misses, mine hits and held ticks.

The pass counts were:

| Predicate | Passing states |
| --- | ---: |
| Pulse | 3,258 |
| Holds | 1,493 |
| Mines | 1,663 |
| Mix | 10,000 |

The distributions were chosen to exercise branches. These are not player success rates. Some synthetic combinations are not intended to represent a complete authored lesson.

The important observation is that the same level of ordinary shooting can produce quite different lesson decisions, and that MIX always advances.

The idle and final mine experiments above make the distinction visible without relying on statistics.

### What the screenshots changed in my view

I initially expected a problem of targets being too small or dark.

The ordinary approach and lesson pictures did not support a blanket conclusion of that kind. The main ring and creature are generally conspicuous.

The mine gate is particularly legible as a composition. Two dark X shapes surround a much more inviting ringed creature.

The pictures instead strengthened three concerns.

1. The untimed teaching gem borrows the timed target's most important symbol.
2. The explanatory labels are separated from the point where the player is acting.
3. A successful impact can produce several overlapping circular and fragment shapes, making the precise state change difficult to isolate.

The cropped `demo-twin.png` also strengthened the concern about lines. It is a convincing visual connection. Its alternating links are capable of suggesting travel between endpoints.

Still pictures cannot establish how obvious the final closure feels in motion. Nor can they establish which objects a real player notices first.

### What remains uncertain

I do not know which enemy the owner meant by the lines. I have a strong candidate and a way to test it.

I do not know how much of the dissatisfaction with the music survives corrected calibration.

I do not know whether the owner can distinguish the three successful grades by sound and touch alone. The authored differences are real.

I do not know the exact sequence of mistakes in the three Hard failures. The opening charts demonstrate plausible causes, without proving which occurred.

The review proposes tests for each of these uncertainties.

## 12. One page for the next build

### First. Make the beat and its result unmistakable

Keep judging, timelines and charts unchanged.

Distinguish the untimed SHOOT gem from timed rings. Give the closing ring an unmistakable registration against a stable shape. Give a clean beat, a lesser hit and an unaccepted shot separate local outcomes.

Keep the existing signed timing data. Permit a simple early or late correction near the target during teaching where the direction is known. Keep the next target clear.

Relevant places include `App::draw_start_target`, `ring_scale`, `ring_level`, `Play::draw_scene`, `Play::feedback_at` and `game/grade.rs`.

**Ten-minute headset test**

- Two minutes to verify the actual audio route and picture alignment using the corrected build.
- Two minutes of sparse ON BEAT targets without explaining the ring.
- Two minutes deliberately early, centred and late.
- Two minutes of Glasswork.
- Two minutes of the same passage with Reduce Motion or a monochrome hand palette.

Ask the player to say when to shoot, identify the better of two successful hits and explain a rejected shot.

Success means the player can demonstrate the closing instant, distinguish accepted from rejected shots and correct a repeatable timing error without studying the HUD.

Record timing spread alongside the player's explanation. A smaller spread alone is insufficient.

### Second. Make mistakes teach the right action

Fix the final warm-up success signal. Keep the distinction between task success and sequence completion through the feedback path.

Show mine avoidance before mine shooting. Give a mine hit an unmistakable local penalty. Make a successfully started hold visibly unfinished until the trigger and cursor complete it.

Use the retry interval to demonstrate the specific failed action.

Relevant places include `Tutorial::finish`, `Tutorial::overlay`, `App::frame`, `Play::ghost_shot_demo`, `Play::hold_scene`, `game/aftermath.rs` and `game/bristle.rs`.

**Ten-minute headset test**

- Two minutes of ordinary shooting followed by a stationary hold.
- Two minutes deliberately tapping and then holding the same kind of target.
- Two minutes with mines, including an intentional mine hit.
- Two minutes with a deliberately failed final warm-up.
- Two minutes returning to mixed targets without further instruction.

Ask three questions after the player acts.

1. What did that line want you to do?
2. Was shooting the X helpful?
3. Why did the game give you another try?

Success means the answers agree with the rules and the player changes their next action accordingly.

A failed exercise must never sound like a mastered one. A player allowed to continue should understand that they are allowed to continue.

### Third. Protect the desire to play another song

Make the Normal progression and the consequences of Hard apparent before starting.

Offer a direct safe rehearsal of a difficult opening. After failure, show one actionable explanation supported by recorded outcomes. Keep the detailed results available.

On returning, make the last comfortable song and an individual missed lesson easy to reach.

Relevant places include `menu/guide.rs`, `menu/next.rs`, `menu/results_front.rs`, `menu/results_plots.rs`, `tutorial::needs` and the warm-up selection in `App`.

**Ten-minute headset test**

- Two minutes selecting a chart and predicting the actions it will need.
- Two minutes attempting the opening of Hard.
- Two minutes choosing what to do after a rapid failure.
- Two minutes rehearsing the same opening safely.
- Two minutes returning through the title and finding the desired song or exercise.

Success means the player understands why the run ended, can find an appropriate recovery action quickly and voluntarily chooses another attempt.

A particularly useful observation is whether the player says "I want to try that again" before anybody asks.

### Leave these alone

- The judge's inclusive windows, timing correction model, tie-breaking and expiry grace.
- Chart contents, generated hashes, replay compatibility and score calculation.
- The deliberate differentiation of the musical worlds.
- The ordinary gun's immediate response.
- The optional seated and one-hand routes.
- The ability to progress after difficulty in practice.
- The existing colour-independent hand marks.
- The detailed analysis tools for experienced players.
- The restraint already applied to scenery pulses and motion.

**Ten-minute regression test**

Use a known chart and replay, with ordinary settings for five minutes and reduced movement for five minutes. Include rapid shots, a mine, a hold, a twin and a boss section.

Compare outcomes and score against the reference. Check that the timing cue remains legible without colour and without motion effects. Watch the next target through dense impacts. Record frame timing and GPU time on the actual device.

Use fixed-capacity effects and existing geometry where possible. Require no steady-state frame allocation. Preserve the combined maximum of three flashes per second. Send fragments sideways or away. Do not introduce an effect travelling at the player.

The present GPU figure of 3.5 ms in an approximately 11 ms budget is encouraging. It is a reason to preserve headroom. It is not evidence that an unmeasured effect is free.

## Final judgement

The player liked the game before understanding much of it. That is encouraging.

The immediate opportunity is to make expertise feel discoverable.

A person should be able to get better by seeing one creature, attempting one shot and understanding its answer. A mine should teach restraint. A hold should teach commitment. A repeated lesson should explain what to try differently. A clean beat should feel so good that the player starts waiting for the next one.

If those things work, the existing richness of Pulsefire becomes a reason to stay.
