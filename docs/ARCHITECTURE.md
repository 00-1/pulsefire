# Pulsefire native architecture proposal

The first playable slice is one original click track, one stationary target, a tracked shot and an early/late readout. It should answer whether the same trigger edge scores identically when a rendered frame is delayed. [Research and stack choices](research/00-foundations.md) explain the starting point.

## Boundaries

| Proposed Rust component | Owns | Consumes or produces |
| --- | --- | --- |
| core | Tempo map, validated charts, ray tests, judgement, combo and replay | Immutable song events and timestamped shots in, ordered outcomes out |
| audio | Sequencer, bounded synth voices and mixer | Prepared events and feedback commands in, interleaved PCM out |
| render | Vulkan pipelines, instanced geometry, per-eye uniforms | Scene snapshot, views and borrowed image targets |
| quest | Android lifecycle, OpenXR, controller actions, AAudio and clock mapping | Adapts devices to the three libraries |
| desktop | Fake clock, scripted inputs, offline audio and flat camera | Same core and mixer, optional Vulkan capture |

Keep Android and OpenXR dependencies out of core and audio. Start with modules where useful. On load, validate song ID, seed, chart version, tempo changes, unique note IDs and ordered ticks. Compile absolute ticks into sample frames at the negotiated rate using rational tempo segments. Round once per event to prevent cumulative drift. A replay records chart hash, rate, offsets and ordered shot frames with aim rays and hand IDs.

## Two times for one shot

The mixer writes ahead. AAudio's presentation timestamp pairs stream frame F with monotonic nanoseconds T. If song frame zero is stream frame S, map monotonic event time t at rate R with

    song_frame(t) = F - S + floor((t - T) * R / 1_000_000_000)

Use signed wide arithmetic for pre-roll. The [Rust tests](research/clock.rs) cover a negative fraction, an exact boundary and a delayed poll at a second sample rate. This local linear estimate needs fresh anchors. Monitor residuals against subsequent timestamps to detect drift or jumps.

* **Scoring** uses a rising boolean action's lastChangeTime after action sync. Convert it using [XR_KHR_convert_timespec_time](https://registry.khronos.org/OpenXR/specs/1.1/man/html/xrConvertTimeToTimespecTimeKHR.html). Locate the aim space at that edge and require valid orientation and position. Query each hand separately and [require release after refocus](research/astra-20261218-1100.md). Sync reports state changes, so a complete press and release between syncs can be lost. Measure this with rapid taps.
* **Drawing** uses predictedDisplayTime for views, weapon pose and the visual song cursor. Apply a visual offset here only: a positive one (picture late) draws a later song frame. A positive input correction subtracts frames from the shot time to compensate for a late input. Store both settings separately.
* **Resolution** orders same-sync edges by time then hand. Intersect against target geometry evaluated at corrected shot time. Choose the smallest absolute timing error among eligible intersections, breaking ties by note ID. Consume each note once. Process edges before expiring overdue notes and allow a bounded late-arrival interval for delayed sync. Record the signed error and dispatch haptics, a tracer and audio feedback immediately.
* **Degraded operation** labels poll-time input estimates as practice only if conversion is unavailable. Never interpret raw XrTime as Android nanoseconds. Suspend scoring on invalid tracking, stale timestamps or discontinuity. Start a new clock epoch on stream recreation, discard stale commands, rebuild the schedule if the rate changed and resume after a count-in.

## Device ownership

The audio control thread requests low latency, exclusive sharing and game usage. Try shared mode if needed. Inspect actual format, rate, burst and sharing mode. Start near two bursts and tune against underruns. Poll timestamps off the callback and publish coherent epoch-tagged anchors. Wait for valid advancing timestamps before starting scored play. A disconnect signals the control thread to stop and reopen the stream.

The data callback advances a sample cursor across variable block sizes, splitting at scheduled events. Preallocate voices and use a bounded single-producer queue from gameplay for one-shots. Drop excess cosmetic sounds and count drops. Keep the song schedule independent of that queue. No allocation, logging, file I/O, waiting or locks in the callback.

The Android host packages uk.home.pulsefire with NativeActivity metadata pointing to the Rust cdylib. Pump Android and XR events even outside gameplay. Begin the session on READY, end on STOPPING and rebuild on loss. Pause gameplay on focus loss. While running, wait and begin each XR frame, sync actions when focused, then locate views. If rendering is skipped, end with zero layers.

Use the runtime-selected Vulkan device and supported swapchain format. Acquire and wait for an image, render both array layers with multiview if supported or two eye passes otherwise, submit GPU work, release and end with a projection layer. Track fences per resource before reuse. Destroy image views before their swapchain and drain outstanding work before teardown.

## Verification sequence

**OpenXR loop in CI** (`XR runtime` workflow, `tools/xr_desktop.sh`, feature `xr-desktop`). `xr_app.rs` and `audio_out.rs` run unchanged on Linux. `crates/quest/src/desktop/` stands in for `android-activity` and AAudio, Monado 25.0 is the runtime, and a scripted player holds Monado's simulated controllers over TCP. Two sessions last under a minute; the third (`first`, about six minutes) is a first launch from calibration through the tutorial to a song's results, read back from disk. It does not cover Quest-only extensions (foveation, PCM haptics, presence, performance settings and metrics, thread roles), real AAudio or the GPU timestamps. Monado's null compositor runs at 20 Hz; the `90hz` and `first-90hz` runs use one built at 90 Hz (`tools/monado_90hz.sh`) and check frame pacing, trigger timing and trigger to display, with software rendering, so they say nothing about GPU load. When you add something to `xr_app.rs`, add a step to `desktop/player.rs`.


**The APK in CI** (`Android emulator` workflow, `tools/android_emulator.py`). The real APK, built for x86_64, on an Android 14 emulator. `tools/stub_xr` is a small OpenXR runtime of our own that travels in that build only: the Khronos loader finds it through a runtime manifest, as it would the Quest's, and the script moves the head, hands, buttons and session over a socket. It covers what the Linux run cannot: the library loading, NativeActivity events, JNI, real AAudio, files, Home and back, quitting and opening again, and the Quest extensions except foveation. It also notes every OpenXR call the specification forbids. It was written from the specification, so it says nothing about how Meta's runtime behaves, and nothing about speed. When you use a new OpenXR function or extension, add it to `tools/stub_xr/src/lib.rs`.

1. **Linux Actions** currently runs the clock example. Add workspace tests for tempo changes, variable callback blocks, simultaneous hands, window boundaries, replay under a dropped frame and stream reset. Save a short WAV and a flat screenshot as diagnostic artifacts.
2. **Android Actions** should assemble an arm64 debug APK, inspect its merged manifest and native libraries for exactly one loader and the game library, then upload it. A successful package establishes no headset behaviour.
3. **Quest 3** should log refresh rate, CPU and GPU frame percentiles, missed frames, stream settings, underruns, anchor age, edge-to-poll delay and judgement error. Run a ten-minute burst chart at 90 Hz (11.11 ms interval), including suspend/resume and controller loss. Try 120 Hz (8.33 ms) only if advertised and stable. Keep compositor headroom.
4. **External measurement** should record a physical trigger, screen flash and speaker click on a common timeline across repeated trials. Report median and tail latency separately from software estimates. Compare wired or built-in output separately from Bluetooth and recalibrate after route changes.
