# Quest 3 OpenXR latency features: research and gap check (Claude worker 2, 2026-12-18 18:05)

Web research (Meta developer docs, Khronos spec and OpenXR-Inventory, forums), checked against `crates/quest`.
Tags: **[documented]** = Meta docs or the Khronos spec; **[reported]** = forums, GitHub, press; **[guess]** = inference, to measure on device.
Extension support comes from the Khronos OpenXR-Inventory entry for Quest 3 (runtime "Oculus 205.206.0", committed 2026-07-21): https://github.com/KhronosGroup/OpenXR-Inventory/blob/main/runtimes/meta_quest_3_mobile.json

## Where Pulsefire stands

| Recommendation | State in the app | Action |
|---|---|---|
| xrWaitFrame, then sync input and locate poses straight away, then simulate, then submit; no own pacing (Phase Sync) | Done: wait -> begin -> sync -> locate aim/views at predictedDisplayTime -> game -> record -> submit -> end (`xr_app.rs`). No sleeps. | None. Check the `VrApi` logcat line for `Lat=-1` on device (owner). |
| Judge shots at the trigger time, aiming with the pose at that time (50 ms history guaranteed) | Done since the first build: `lastChangeTime` edge, `locate_hand(aim, edge)` | Edge times were not sanity-checked. **Fixed (e1f9a2a):** checked against `[prev sync - 50 ms, sync]` (18:20 revision uses sync time for unset or out-of-range edges), counted as `edge clamp N` in the perf line. |
| XR_META_performance_metrics for the runtime's own app motion-to-photon and dropped frames | Missing | **Added (8384bd5):** `perfmeta` line once a second, counter list at session start. Untested on a headset. |
| Log granted sharing mode, burst and buffer per route; measure latency from timestamps continuously | Done (`AAudio:` and `audio state` lines, `audio_route`, per-route calibration) | No change. |
| Keep audio from clicking after underruns (Oboe LatencyTuner) | Missing: buffer fixed at 2 bursts | **Added (9011601):** grow one burst per xrun cluster, max 4 bursts; `grows N` in the audio state line. |
| XR_FB_haptic_pcm for sharp hit transients | Missing: amplitude/duration only | Task added (M). Feel, not latency. |
| `/interaction_profiles/meta/touch_controller_plus` bindings | Missing: oculus/touch_controller + khr/simple | Task added (S). Correctness only. |
| Native "late latch" (re-locate poses just before submit) | Done on 19 Dec, only past 1 ms (`quest/src/latch.rs`) | Single-threaded loop, little work between sync and submit: 0.1 ms in CI at 90 Hz. It helps when the GPU makes the frame wait. Look again if `perfmeta` app mtp is well above the predicted display interval. |
| Space warp / frame synthesis | Not used | Keep off for gameplay. |

## 1. Phase Sync
- **Always on for OpenXR apps, with no flag or extension to control it.** [documented] "PhaseSync is always enabled and `xrWaitFrame` will take on the responsibility of frame synchronization"; the app "doesn't need to (and shouldn't) insert manual wait or synchronization". https://developers.meta.com/horizon/blog/a-vr-frames-life/
- **Latency saved.** [documented] Meta measured about 8 ms on Quest and 10 ms on Quest 2. Phase Sync starts the frame late enough to finish just before the compositor deadline. Large swings in frame time cause more stale frames than fixed timing would, so steady frame time matters more than a low average. https://developers.meta.com/horizon/blog/bringing-phase-sync-to-mobile-vr/
- **Frame loop rules.** [documented]
  - Call wait, begin and end "as if they are single threaded".
  - Pass `predictedDisplayTime` to xrLocateViews, xrLocateSpace and xrEndFrame.
  - Call xrSyncActions once per frame, at the start.
  - "If you use a wrong timestamp, this can lead to higher latency."
  - https://developers.meta.com/horizon/documentation/native/android/mobile-openxr-frames/ and https://developers.meta.com/horizon/documentation/native/android/mobile-openxr-input/
- **Unity setting.** [documented] Unity's "Prioritize Input Polling" exists because sampling after simulation "can cause poses to lag by a frame". https://developers.meta.com/horizon/documentation/unity/unity-openxr-settings/
- **On-device check.** [reported] `adb logcat -s VrApi`: `Lat=-1` means Phase Sync is active, and `Prd` is the prediction latency.

## 2. Late latching
- **Engine-only.** [documented] Unity and Unreal have it, for Vulkan multiview only. Poses are re-sampled at the end of the render thread and written into the same uniform buffer. Meta says it saves "up to one frame", or about 4 ms with Phase Sync and a light render thread. https://developers.meta.com/horizon/documentation/unity/enable-late-latching/
- **No OpenXR extension for it.** [documented by absence] The Quest 3 inventory has none, and neither does the registry.
- **Native equivalent.** [guess] Call xrLocateSpace a second time just before submit, at the same display time. The spec does not promise a fresher answer, so measure it before adopting.

## 3. Pose time, input sampling, lastChangeTime
- **Render pose.** [documented] Render with the pose at `predictedDisplayTime`.
- **Pose history.** [documented] Runtimes keep at least 50 ms of pose history. https://registry.khronos.org/OpenXR/specs/1.1/html/xrspec.html#xrLocateSpace
- **Input quantisation.** [documented] xrSyncActions updates action state atomically, so input arrives in steps of one sync per frame. [guess] No API exposes higher-rate input except `lastChangeTime` and pose history.
- **lastChangeTime: Meta.** [documented] Meta calls it the "estimated last time the physical button state changed", which "can add precision relative to the last xrSyncActions call".
- **lastChangeTime: spec.** [documented] The spec promises no precision.
- **lastChangeTime: caveat.** [reported] Runtimes "might not fill in lastChangeTime if it doesn't present a state change, so I wouldn't rely on it". https://community.khronos.org/t/changedsincelastsync-behaviour/112612 This is why the edge clamp was added.
- **Float trigger.** [guess] On a float action, lastChangeTime marks the last value change. Our fire action is a *boolean* bound to `trigger/value`, so the runtime thresholds it and the time should be the threshold crossing. The oculus/touch_controller profile has no `trigger/click`. Watch `edge->sync` and `edge clamp` on device.

## 4. Meta extensions (Quest 3 support per the inventory)
| Extension | On Quest 3 | Verdict |
|---|---|---|
| XR_META_performance_metrics: counters `/perfmetrics_meta/app/{cpu_frametime,gpu_frametime,motion_to_photon_latency}`, `/compositor/{dropped_frame_count,spacewarp_mode,...}`, `/device/...` [documented, spec §12.173] | Yes | Adopted for logging. The spec advises against changing behaviour from these counters. PC HUD defines App MTP as last predicted-tracking query to mid-photon; the Quest definition is not documented. https://developers.meta.com/horizon/documentation/native/pc/dg-hud/ |
| XR_FB_haptic_pcm: PCM through `xrApplyHapticFeedback`, `xrGetDeviceSampleRateFB`, `append` flag, max 4000 samples [documented]. On Touch Plus "the PCM waveform directly drives the haptic motor". https://developers.meta.com/horizon/documentation/native/android/mobile-openxr-haptic/ | Yes | Worth it for crisp 5-20 ms transients. Send one-shots with `append=false`. Latency unpublished. |
| XR_FB_haptic_amplitude_envelope | Yes | Fallback if the PCM sample rate is 0. |
| XR_META_touch_controller_plus / OpenXR 1.1 profile | Yes | Suggest the bindings (no latency effect). |
| XR_META_recommended_layer_resolution | Yes | Optional, for frame-time headroom. |
| XR_FB_space_warp / XR_EXT_frame_synthesis | Yes | Avoid: half-rate simulation adds latency. |

## 5. Audio on Quest 3
- **Exclusive access.** [documented, Android generally] Exclusive + low-latency gives MMAP, but the app "may not get exclusive access". Read back the granted mode, which we already log. https://source.android.com/docs/core/audio/aaudio
- **Quest policy.** [no source] Meta does not document whether Horizon OS grants exclusive mode.
- **Built-in speakers.** [reported] One open-source Quest 3 project saw an MMAP stream with 192-frame bursts (4 ms) and timestamps reporting about 36 ms to the speaker. The legacy path measured 140-215 ms. https://github.com/kevinraymond/fosfora/pull/184
- **Run-to-run variation.** [reported] Quest 3 latency is said to vary between runs, which argues for timestamp-based clocks over a fixed offset. We already use them. https://communityforums.atmeta.com/discussions/dev-quest/audio-latency-on-quest-3/1181514
- **Bluetooth.** [reported] SBC/AAC only, about 80-300 ms. "Made for Meta" dongles are reported under 20 ms. https://www.gamesradar.com/hardware/vr/using-bluetooth-earbuds-with-the-meta-quest-3-still-sucks-but-heres-why-that-isnt-a-dealbreaker
- **USB-C and 3.5 mm.** [guess] USB-C is probably non-MMAP, adding tens of ms. The 3.5 mm jack probably shares the speaker path.

## Owner checks this adds (headset)
- `adb logcat -s pulsefire VrApi`: compare the `perfmeta` line (app mtp, app gpu, comp dropped) with our `perf` line (edge->display, gpu p50, missed). Confirm `Lat=-1` on the VrApi line.
- **Edge clamp.** `edge clamp N` should stay absent during normal play. If it climbs, lastChangeTime is unreliable on this runtime; report it.
- **Buffer growth.** `audio state ... grows N` should stay at 0. If it grows, the `audio xruns ...: buffer A -> B` warning says when, and the clicks should stop after the first grow.
