# First Quest session

Nothing has run on a headset yet. **A alone is useful.** Stop if you feel unsteady.

## Before launch

1. [Install a green main APK](../README.md#install). Save the run ID. If the key differs, stop. Uninstalling erases progress.
2. Use built-in speakers. Start this on the computer and leave it running in a fresh folder.

```
adb logcat -T 1 -s pulsefire > pf-session.log
```

## A · Play twice

1. Clear room to lean and duck. **Launch** facing away from your usual forward. The first panel (STAND / SIT) should face you. Both eyes and sound working? If the title opens instead, pick an unused PLAYER slot.
   - Follow the panels: STAND or SIT → tap the clicks → ACCEPT → lessons (hit SHOOT; in DODGE follow the white arrow) → PLAY. Did you ever not know what to do? First confusing lesson? Was the first song too easy or too hard?
   - Then SONGS → B → title. One controller? Choose SKIP instead.
2. **CALIBRATE** with PULL on AUTO.
   - AUDIO → START. Tap each click → ACCEPT.
   - VISUAL → START. Tap each flash → ACCEPT.
   - No ACCEPT? RETRY. Still stuck? Note the error.
   - CHECK → START. Shoot eight. Under four hits? AGAIN.
   - Note AVG and HITS **before** SHIFT. After a change, try AGAIN.
   - DONE → note INPUT and VISUAL → DONE.
3. **SETTINGS → COMFORT**. PERFORMANCE HUD on, REFRESH 90. SEATED skips ducks. OBSTACLES OFF skips DODGE.
   - One controller? Set INPUT → DOMINANT HAND.
4. One controller only: **1 HAND L** or **1 HAND R** on the title.
   - **LEFT LOST / RIGHT LOST** at any time? Wake that controller → warning clears → RESUME.
5. **PLAY → Ember Relay → NORMAL**. For one controller, also cycle MOD to **1 HAND**. Low targets visible? Sound, flash and vibration together?
6. **REFRESH 120**. Repeat A5. Any stutters? Return to 90. Check actual rates in the log.

## B · Headphones if available

USB-C, then Bluetooth. Start each song on speakers.

1. Connect mid-song. Expect a pause. For a new output look for NEW AUDIO before calibrating. **CALIBRATE ends the run.**
2. Note the output. Repeat A2 via SETTINGS → AUDIO, then A5. Do rings close on the beat you hear?
3. Disconnect → RESUME on speakers. Reconnect → RESUME on headphones. Both should pause and restore offsets without NEW AUDIO.

## Send back

Stop logging with Ctrl+C. Send **pf-session.log**, run ID, preferred rate, hand mode, SEATED and OBSTACLES settings, and calibration numbers per output. For trouble include the step, song and what you saw or heard.

[Full checks A–F](headset-reference.md)
