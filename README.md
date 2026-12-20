# Pulsefire

![Pulsefire](docs/pictures/store.jpg)

A VR rhythm shooter for Meta Quest 3 and 3S. Native Rust on OpenXR, Vulkan and AAudio. All music and sound is synthesised by the game.

**State:** playable in CI (simulated players clear the charts, the real renderer draws screenshots). Not yet run on a headset. See [STATUS.md](STATUS.md).

## Install

Needs a Quest in developer mode, `adb` and the GitHub CLI.

```
gh run list -R 00-1/pulsefire -w "Android APK" -b main -e push -s success -L 3
gh run download <id> -R 00-1/pulsefire -n pulsefire-quest-apk -D pf
adb install -r pf/pulsefire-debug.apk
```

It appears in the library under Unknown Sources. The first launch leads you from STAND / SIT to a first song. Follow the [first Quest session](docs/OWNER_HEADSET_PASS.md) for setup and calibration.

**Before playing**, clear room to lean and duck. In SETTINGS → COMFORT, choose SEATED for shorter leans and no ducks. OBSTACLES → LOW spaces hazards farther apart in songs. OFF removes them and skips the DODGE and SLUG lessons.

**DODGE** with your head. The blocks change with the scenery. Look for the red edge and follow the white arrow into the opening. Two beats before contact, one low pulse means lean left, two higher pulses mean lean right and a falling tone means duck.

**SLUGS** are red shots that gunships fire straight at your head, heard as a low bark when fired. Shoot one with either hand, or move your head aside.

**One controller?** Switch 2 HANDS to 1 HAND and choose LEFT or RIGHT before STAND / SIT. To change this later, set DOMINANT HAND and 1 HAND in SETTINGS → INPUT.

The title's lesson button follows that choice until the lessons are done. Later they are the First Light card in song select. The saved choice also sets the default for songs, TOUR and ENDLESS. Override it with MOD for a song or the shared 1 HAND switch for TOUR and ENDLESS.

**LEFT LOST or RIGHT LOST?** Wake the named controller. When the warning clears, release the trigger and choose RESUME. In 1 HAND, resuming with the other controller leaves every target assigned to the missing hand.

**Updating** with `adb install -r` preserves the profile when both APKs use the same signing key. Main builds use the repository secret when configured. Otherwise each run uses a disposable key, as do pull requests. Compare the SHA-256 certificate digests in the APK inspection logs.

Retire builds signed with the old cached key. If you see `INSTALL_FAILED_UPDATE_INCOMPATIBLE`, switching keys requires removing the installed app. **Uninstalling erases scores and calibration.** Wait for a stable key before switching if you want to avoid repeated resets.

To keep one signing identity for main, generate a fresh debug key once and save it as a repository secret. Keep a private backup.

```
keytool -genkeypair -keystore debug.keystore -storetype PKCS12 -storepass android -keypass android \
  -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10950 -dname "CN=Pulsefire Debug"
base64 -w0 debug.keystore | gh secret set PULSEFIRE_DEBUG_KEYSTORE_B64 -R 00-1/pulsefire
```

This is a debug key for sideloading, not a store release key.

The artifact also holds `pulsefire-release.apk`, the same game as a store would get it: not debuggable and without the fault switches used in tests. Use the debug one for the headset session. What a store release still needs is in [the store checks](docs/research/lw2-20261219-store-checks.md).

## Controls

| Input | Action |
| --- | --- |
| TRIGGER, GRIP or BOTH (SETTINGS → INPUT → FIRE) | Fire, select |
| Menu button | Pause |
| A / X | Confirm; in a song, spend a full Overdrive charge |
| B / Y | Back |
| Thumbstick | Move focus, adjust |

With BOTH, either button fires. Release both on that hand before firing again. PULL sets how far to squeeze. Start on AUTO and recalibrate after changing it.

## Code

| Crate | Contents |
| --- | --- |
| `crates/core` | Charts, judging, scoring, clocks, replays |
| `crates/audio` | Synth, sequencer, songs, auto-charter, mixer |
| `crates/game` | Menus, profile, progression, tutorial |
| `crates/quest` | The app: OpenXR, Vulkan, AAudio, gameplay |
| `crates/sim` | Simulated players, chart export, audio renders and mix reports |

`cargo test` runs the portable crates and `cargo test --manifest-path crates/quest/Cargo.toml` the app's host tests. `tools/check.sh` is the quick check before a push: Clippy, and the binaries those tests leave out. `tools/try.sh 'COMMAND'` runs any command on a GitHub runner with your uncommitted changes, for when the local machine is busy. The APK is built by [the Android workflow](.github/workflows/android.yml). `tools/xr_desktop.sh` runs the app's real OpenXR loop on Linux against Monado with a scripted player, under the Khronos validation layers ([workflow](.github/workflows/xr-runtime.yml)). `tools/android_emulator.py` plays the APK on an Android emulator ([workflow](.github/workflows/android-emulator.yml)). `python3 tools/make_icon.py` redraws the icon and splash.

More: [brief](BRIEF.md), [design](docs/GAME_DESIGN.md), [architecture](docs/ARCHITECTURE.md), [headset test session](docs/OWNER_HEADSET_PASS.md), [tasks](TASKS.md).
