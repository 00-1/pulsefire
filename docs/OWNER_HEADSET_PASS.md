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
2. VISUAL → START → tap flashes → ACCEPT. No ACCEPT? RETRY once. Note error.
3. CHECK → START → shoot eight. Under four hits? AGAIN. Note HITS and AVG before SHIFT. Shifted? AGAIN.
4. DONE → record INPUT and VISUAL → DONE.

## A3 · One controller only

SETTINGS → INPUT. Confirm DOMINANT HAND and 1 HAND.

## A4 · Compare rates

1. SETTINGS → COMFORT → PERFORMANCE HUD on, REFRESH 90.
2. PLAY → Ember Relay → NORMAL. Solo? Check 1 HAND. Low targets clear? Flash, sound and vibration together?
3. REFRESH 120. Play Ember Relay Normal again. Smoother? Restore 90.

LEFT LOST / RIGHT LOST? Wake it → warning clears → release trigger → RESUME.

## B · Headphones if available

USB-C then Bluetooth. Start each on speakers.

1. Connect mid-song. Paused? NO AUDIO → RETRY.
2. Known? RESUME. NEW AUDIO? Note name. **CALIBRATE ends the run.** Repeat A2 from AUDIO.
3. Play a full song. Do rings close on the beat?
4. Next song, disconnect → RESUME → reconnect → RESUME. Two pauses without NEW AUDIO?

## Send back

Stop logging with Ctrl+C. Send **pf-session.log**, run ID, preferred rate, hand mode, SEATED and OBSTACLES settings, and calibration numbers per output. For trouble include the step, song and what you saw or heard.

[Full checks A–F](headset-reference.md)
