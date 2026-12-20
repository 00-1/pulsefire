# First Quest session

Nothing has run on a headset yet. **A alone is useful.** Stop if you feel unsteady.

## Before launch

1. [Install a green main APK](../README.md#install). Keep the run ID. Key mismatch? Stop. Uninstalling wipes saves.
2. Speakers first. For USB-C tests use wireless ADB.
3. Computer → fresh folder. Leave this running.

```
adb logcat -T 1 -s pulsefire > pf-session.log
```

## A1 · First launch

Clear space. Launch facing sideways. Panel facing you? Both eyes and sound OK?

At the title? Press **NO AUDIO** if shown, then PLAYER → unused **+**.

1. Solo? **2 HANDS → 1 HAND → LEFT or RIGHT**.
2. STAND or SIT → START → tap clicks. Steady taps go straight to the lessons; otherwise ACCEPT or RETRY. Which?
3. DODGE → follow the white arrow. First confusing lesson?
4. PLAY → Glasswork Easy. Too easy or hard?
5. SONGS → Glasswork NORMAL → PLAY. One new lesson (L R) comes first. Welcome or in the way? Then SONGS → B/Y.

## A2 · CALIBRATE (PULL on AUTO)

Title → CALIBRATE, or SETTINGS → AUDIO → CALIBRATE once the first launch has set it. NO AUDIO? RETRY. Still silent? Send log.

1. AUDIO → START → tap clicks → ACCEPT.
2. VISUAL: the ring starts by itself. Stick left or right until it meets its frame on the click → ACCEPT. Note the number, and whether it was easy to tell.
3. CHECK → START → shoot eight. Under four hits? AGAIN. Note HITS and AVG before SHIFT. Shifted? AGAIN.
4. DONE → record INPUT and VISUAL → DONE.

## A3 · One controller only

SETTINGS → INPUT. Confirm DOMINANT HAND and 1 HAND.

## A4 · Compare rates

1. SETTINGS → SYSTEM → PERFORMANCE HUD on, REFRESH 90.
2. PLAY → Ember Relay → NORMAL. Solo? Check 1 HAND. Low targets clear? Flash, sound and vibration together?
3. REFRESH 120. Play Ember Relay Normal again. Smoother? Restore 90.

LEFT LOST / RIGHT LOST? Wake it → warning clears → release trigger → RESUME.

## B · Headphones if available

USB-C then Bluetooth. Start each on speakers.

1. Connect mid-song. Paused? NO AUDIO → RETRY.
2. Known? RESUME. NEW AUDIO? Note name. **CALIBRATE ends the run.** Repeat A2 from AUDIO.
3. Play a full song. Do rings close on the beat?
4. Next song, disconnect → RESUME → reconnect → RESUME. Two pauses without NEW AUDIO?

## C · The LAB (30 min)

Turn the feel of the game while you play it. Once, before launch:

```
adb shell setprop debug.pulsefire.lab on
```

Menu button mid-song → **LAB**. **−** and **+** turn a knob. **A/B** flips between the game's value and yours. B/Y twice to play on. A restart of the game forgets your values, the log keeps them. **Leave each knob on what you like best**, also if that is A.

Most useful first. Stop whenever you like.

| | Play | Turn | Until |
| --- | --- | --- | --- |
| 1 | Night Courier Normal | 2 · RIDE | the ground feels comfortable. 1 is the music's speed |
| 2 | Glasswork Normal | 3 · BEAT HITS, 1 or 0 | Perfects sound locked to the music |
| 2b | Moth Parade Normal, miss some on purpose | 4 · TUNE WAITS, 0 or 10 | it feels like you play the tune. Missing sounds thinner, not broken |
| 3 | Glasswork Normal | 2 · RING | rings help you time and do not crowd |
| 4 | Ember Relay Hard | 1 · HIT STOP | a Perfect is a punch, not a stutter |
| 5 | same | 1 · RECOIL | the gun kicks and your aim stays calm |
| 6 | same | 1 · TRACER | lines are steady, no shimmer |
| 7 | same | 1 · TRACER HIT | a hit line looks different from a miss |
| 8 | same, shoot the middles | 1 · BULLSEYE | you notice one without looking for it |
| 9 | First Light Normal | 2 · SUN, SUN BEAT | middle targets stand out, the beat still shows |
| 10 | any Normal, miss until life is under 20% | 3 · HEARTBEAT, then MOTOR MS | you feel it, on the beat. Late? More MOTOR MS |
| 11 | Lantern Drift Easy, headphones | 3 · ROOM, 4 · PADS | there is space, and hits stay clear |
| 12 | same, the bars before a drop | 3 · BUILD THIN | it builds tension and does not sound broken |
| 13 | Ember Relay Hard | 4 · HIT THUMP, then SHOT THUMP | hits land with weight and the kick stays clear. 0 is off |
| 14 | same, a drop | 4 · HIT ROOM | hits sit in the song and stay sharp. 0 is dry |

Back in the menus: 2 · MENU RIDE, until the land behind the panel does not disturb reading.

Afterwards: `adb shell setprop debug.pulsefire.lab off`.

## Send back

Stop logging with Ctrl+C. Send **pf-session.log**, run ID, preferred rate, hand mode, SEATED and OBSTACLES settings, and calibration numbers per output. For trouble include the step, song and what you saw or heard.

[Full checks A–F](headset-reference.md)
