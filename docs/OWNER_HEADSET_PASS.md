# First Quest session

Nothing has run on a headset yet. **A alone is useful.** Stop if you feel unsteady.

## Before launch

1. [Install a green main APK](../README.md#install). Save the run ID. If the key differs, stop. Uninstalling erases progress.
2. Use built-in speakers. Start this on the computer and leave it running in a fresh folder.

```
adb logcat -T 1 -s pulsefire > pf-session.log
```

## A · Play twice

1. **Launch** facing away from your usual forward. Title facing you? Both eyes and sound working? Pick an unused PLAYER slot.
2. **CALIBRATE**. Tap clicks, then flashes. ACCEPT each good set. Shoot eight in CHECK. Note AVG and HITS before adjusting. DONE → record INPUT and VISUAL → DONE.
3. **SETTINGS → COMFORT**. Clear room to lean and duck. SEATED keeps leans. OBSTACLES OFF skips dodging. Enable PERFORMANCE HUD. Set REFRESH 90. Leave INPUT → PULL on AUTO.
4. **TUTORIAL**. Hit SHOOT. Follow white arrows in DODGE. Note the first confusing lesson.
   With one controller, set SETTINGS → INPUT → DOMINANT HAND first and launch **1 HAND L** or **1 HAND R** instead.
5. **PLAY → Ember Relay → NORMAL**. For one controller, also cycle MOD to **1 HAND**. Low targets visible? Sound, flash and vibration together?
6. **REFRESH 120**. Repeat A5. Any stutters? Return to 90. Check actual rates in the log.

## B · Headphones if available

Try USB-C, then Bluetooth. Start each on speakers.

1. Connect mid-song. Expect a pause. For a new output look for NEW AUDIO before calibrating. **CALIBRATE ends the run.**
2. Check the output name. Repeat A2 on headphones. Play the same chart. Do rings close on the beat you hear?
3. Disconnect and reconnect. Expect pauses and saved offsets without a new prompt. RESUME and check sound.

## Send back

Stop logging with Ctrl+C. Send **pf-session.log**, run ID, preferred rate, hand mode, SEATED and OBSTACLES settings, and calibration numbers per output. For trouble include the step, song and what you saw or heard.

[Full checks A–F](headset-reference.md)
