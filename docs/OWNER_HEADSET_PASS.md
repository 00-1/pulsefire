# First Quest session

Nothing has run on a headset yet. **A alone is useful.** Stop if you feel unsteady.

## Before launch

1. [Install a green main APK](../README.md#install). Save the run ID. If the key differs, stop. Uninstalling erases progress.
2. Use built-in speakers. Start this on the computer and leave it running in a fresh folder.

```
adb logcat -T 1 -s pulsefire > pf-session.log
```

## A · Play twice

1. **Launch** facing away from your usual forward. Does the title face you? Check both eyes and sound. For a fresh start, choose an unused slot under PLAYER.
2. **CALIBRATE**. Tap to clicks, then flashes. ACCEPT each good set. In CHECK shoot eight targets. Note AVG and HITS before adjusting. Press DONE, record INPUT and VISUAL, then DONE.
3. **TUTORIAL**. Can you aim at SHOOT, follow the hold bead and tell BURST from ARMOR? Name the first confusing lesson.
4. **SETTINGS → COMFORT**. Turn on PERFORMANCE HUD. Set REFRESH to 90. Leave INPUT → PULL on AUTO.
5. **PLAY → Ember Relay → NORMAL**. Finish once. Do sound, flash and vibration land together? Watch for stutters and low targets lost against the ground. Walls and beams come too: clear space to lean and crouch, or set COMFORT → OBSTACLES to OFF.
6. **REFRESH 120**. Repeat the same chart. Which felt better? Return to 90. The log shows the actual rate.

## B · Headphones if available

Try USB-C, then Bluetooth. Start each on speakers.

1. Connect mid-song. Expect a pause. For a new output look for NEW AUDIO before calibrating. **CALIBRATE ends the run.**
2. Check the output name. Repeat A2 on headphones. Play the same chart. Do rings close on the beat you hear?
3. Disconnect and reconnect. Expect pauses and saved offsets without a new prompt. RESUME and check sound.

## Send back

Stop logging with Ctrl+C. Send **pf-session.log**, run ID, preferred rate and calibration numbers per output. For trouble include the step, song and what you saw or heard.

[Full checks](headset-reference.md) include trigger and graphics comparisons (A4–5), audio recovery (B), play feel (C), menus (D), tracking (E) and listening (F).
