# Would Pulsefire pass Meta's store checks? (lw2, 2026-12-19)

Checked against Meta's pages as they stood today: the [check list](https://developers.meta.com/horizon/resources/publish-quest-req/) (updated 15 Dec 2026) and the [manifest rules](https://developers.meta.com/horizon/resources/publish-mobile-manifest/) (30 Nov 2026). Only required checks that touch code or packaging are listed. **Nothing here has run on a headset or been through Meta's own validator.** Where a row cites only the list, its own page was not opened.

## Failed, now fixed

| Check | What was wrong | Now |
| --- | --- | --- |
| Manifest: target SDK | 32. New immersive apps must target exactly 34 | 34 |
| Manifest: not debuggable | CI built only a debuggable APK, with the fault switches for the emulator tests in it | `pulsefire-release.apk` beside the debug one, without both |
| Manifest: `excludeFromRecents` | `false` | `true` |
| [Packaging.4](https://developers.meta.com/horizon/resources/vrc-quest-packaging-4/): network security config | Missing | States that nothing goes out unencrypted. The game has no network permission at all |
| [Input.4](https://developers.meta.com/horizon/resources/vrc-quest-input-4/): hide the hands when not in focus | Never done on purpose. The game stops syncing actions under the system menu, and OpenXR only promises invalid hand poses if it goes on syncing, so guns could have hung frozen in the air | Guns are not drawn unless the session has focus (`Lifecycle::hands_shown`, with a test) |

The `apk` job fails if the target SDK, recents flag, network config, VR category or head tracking feature goes missing, if a permission other than OpenXR's two appears, if the release APK is debuggable, is not signed with scheme v2 or is not aligned, or if the fault switch is in its library.

## Already in order

| Check | Why |
| --- | --- |
| Input.4, the rest; [Functional.2](https://developers.meta.com/horizon/resources/vrc-quest-functional-2/), pause | The game pauses on focus loss, headset off and Android pause, goes on drawing, and ignores input. Tested in `lifecycle.rs` and on the emulator |
| Packaging.2, .5, .6 (signature v2, under 1 GB, 64-bit) | Checked in CI; the APK is about 5 MB |
| Functional.9 (reset the forward direction) | The Meta button's recentre is followed, and AUTO RECENTRE does it at each start |
| Functional.12 (several users) | Data is in the app's own folder, which Android keeps per user |

## Needs the headset

| Check | How |
| --- | --- |
| [Performance.3](https://developers.meta.com/horizon/resources/vrc-quest-performance-3/): head-tracked picture within 4 s of launch, or a loading indicator | In the log, the time from `pulsefire ... starting` to `launch draw 1`. On the CI emulator it was 0.56 s with an instant stand-in runtime. A splash covers the wait before it |
| [Performance.1](https://developers.meta.com/horizon/resources/vrc-quest-performance-1/): at least 60 fps at an allowed refresh rate, over 45 minutes | Pass A4. 72, 80, 90 and 120 Hz are allowed |
| Performance.4 (recommended): at least 85% render scale most of the time | The last step of holding the frame rate goes to 80%. If the headset log shows that step often, stop at 90% |
| [Tracking.1](https://developers.meta.com/horizon/resources/vrc-quest-tracking-1/): the play modes named in the store hold for the whole game | "Standing" allows two steps. "Sitting" means no turn past 90 degrees and no standing up: play a whole song in SIT before ticking it |

## For the owner

1. **Date.** Apps created before 15 January 2027 may keep their target SDK. With 34 in place this no longer presses.
2. **Backup of saves.** `allowBackup` is off, so Android's backup skips the profile. Meta's [Cloud Backup](https://developers.meta.com/horizon/documentation/native/ps-cloud-backup/) is built on it. Turning it on would bring scores back on a new headset, but sends them to Meta's servers. Meta names `/sdcard/Android/data/<package>/files/` as the folder it saves, and the profile is in the app's internal folder, so test a restore before relying on it.
3. **Store key.** The release APK is signed with the same key as the debug one, so either installs over the other. A store release needs its own key, kept out of the repo.
4. **Store page.** A privacy policy address, support address, cover art, logo and screenshots are required. Pictures and draft words are in [docs/store](../store/README.md); the two addresses need the owner.
5. **Ownership check** (Security.1). Meta's list says recommended; its page of [common failures](https://developers.meta.com/horizon/resources/publish-common-vrc-failures/) says must. It needs Meta's Platform SDK, and so an app id.
