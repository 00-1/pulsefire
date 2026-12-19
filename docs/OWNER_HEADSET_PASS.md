# First Quest session

Nothing has run on a headset yet. **A alone is useful.** Stop if you feel unsteady.

## Before launch

1. [Install a green main APK](../README.md#install). Keep the run ID. Key mismatch? Stop. Uninstalling wipes saves.
2. Use built-in speakers. On the computer, leave this running in a fresh folder.

```
adb logcat -T 1 -s pulsefire > pf-session.log
```

## A1 · First launch

Clear space. Launch facing sideways. Panel facing you? Both eyes and sound OK?

- Title? Choose an unused PLAYER.
- One controller? SKIP → A2.
- STAND or SIT → tap clicks → ACCEPT. No clicks? Note it.
- DODGE → follow the white arrow. First confusing lesson?
- PLAY → Glasswork Easy. Too easy or hard? SONGS → B/Y.

## A2 · CALIBRATE (PULL on AUTO)

NO AUDIO? Press it on the title, or RETRY in calibration or SETTINGS → AUDIO. If still silent, send the log.

1. AUDIO → START → tap clicks → ACCEPT.
2. VISUAL → START → tap flashes → ACCEPT. No ACCEPT on either test? RETRY once, then note the error.
3. CHECK → START → shoot eight. Under four hits? AGAIN. Record AVG and HITS **before SHIFT**. Changed it? AGAIN.
4. DONE → record INPUT and VISUAL → DONE.

## A3 · One controller only

SETTINGS → INPUT → DOMINANT HAND. Title → **1 HAND L/R** for lessons. Songs → **MOD → 1 HAND**.

## A4 · Compare rates

1. SETTINGS → COMFORT → PERFORMANCE HUD on, REFRESH 90.
2. PLAY → Ember Relay → NORMAL. Play through. Low targets clear? Flash, sound and vibration together?
3. REFRESH 120. Replay. Stutters? Restore 90.

LEFT LOST / RIGHT LOST? Wake it → warning clears → release trigger → RESUME.

## B · Headphones if available

USB-C then Bluetooth. Start each on speakers.

1. Connect mid-song. Pause + NEW AUDIO on first connection? **CALIBRATE ends the run.**
2. Repeat A2 (also via SETTINGS → AUDIO).
3. Play a full song. Do rings close on the beat you hear?
4. Start another song. Disconnect → RESUME. Reconnect → RESUME. Both pause and restore offsets without NEW AUDIO?

## Send back

Stop logging with Ctrl+C. Send **pf-session.log**, run ID, preferred rate, hand mode, SEATED and OBSTACLES settings, and calibration numbers per output. For trouble include the step, song and what you saw or heard.

[Full checks A–F](headset-reference.md)
