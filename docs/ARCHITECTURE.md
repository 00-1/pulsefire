# Pulsefire native architecture

See the [crate map](../README.md#code) and [stack choices](research/00-foundations.md). The Quest crate owns rendering and device I/O. Its desktop feature also builds the renderer, so even headless tests with that feature need `glslc` or `glslangValidator`.

## From a dodge to the score

1. `core/src/obstacle.rs` places walls, beams and [slugs](../crates/core/src/obstacle/slug.rs) from the chart and arena settings. The chart hash stays the same across obstacle levels.
2. For live play, `quest/src/obstacle_audio.rs` schedules a warning two beats early using the tempo map. A left wall cues **right**, towards the opening.
3. In `quest/src/game.rs`, one tracker gives feedback as the obstacle passes. The judge uses the same head samples after the grace period for late input. One clear sample suffices. With no samples the tracker reports no collision.
4. `core/src/score.rs` handles `Part::Obstacle` separately. A collision uses the mine penalty but leaves the accuracy denominator alone. [Replay records](../crates/core/src/replay.rs) preserve the samples used for judging.

## Two times for one shot

The mixer writes ahead. AAudio's presentation timestamp pairs stream frame F with monotonic nanoseconds T. If song frame zero is stream frame S, map monotonic event time t at rate R with

    song_frame(t) = F - S + floor((t - T) * R / 1_000_000_000)

Use signed wide arithmetic for pre-roll. The [Rust tests](research/clock.rs) cover a negative fraction, an exact boundary and a delayed poll at a second sample rate. This local linear estimate needs fresh anchors. Monitor residuals against subsequent timestamps to detect drift or jumps.

[Live play](../crates/quest/src/app/pass.rs) uses two song frames per poll. Convert XR times to monotonic time with [XR_KHR_convert_timespec_time](https://registry.khronos.org/OpenXR/specs/1.1/man/html/xrConvertTimeToTimespecTimeKHR.html) before mapping them to audio.

* **Buttons.** Subtract INPUT from press and release times and from the poll time that advances judgement. With PULL on AUTO, use the action's `lastChangeTime`. For a manual threshold, [interpolate the crossing](../crates/quest/src/trigger.rs) between depth samples when available. Locate each hand's aim at the press. A whole tap between syncs can be lost. [Require release after refocus](research/astra-20261218-1100.md).
* **Poses.** Add VISUAL to the song frame at `predictedDisplayTime`. Draw that frame and use it to timestamp [hold aim](../crates/quest/src/game/hold_input.rs) and [head movement](../crates/quest/src/game/dodge.rs). Changing VISUAL can move a head sample across a dodge boundary without moving a shot.
* **Late latch.** The picture is normally recorded about 0.1 ms after the poses were read. If waiting for the swapchain image or the GPU made them over 1 ms old, [the eyes and both hands are located again](../crates/quest/src/latch.rs) for the same display time, and each blaster is moved to its new pose. Judging never sees them. The `latch` part of the `perf` line gives their age and how far the aim moved. `debug.pulsefire.latch off` never reads twice.
* **Resolution** ([judge.rs](../crates/core/src/judge.rs)) sorts each sync's inputs by time, then hand. A shot can take a target that is still pending, accepts that hand, is within the Good window and whose hit sphere, placed at the shot's time, the aim ray crosses. Of those, the smallest timing error wins, then the lower note id, then the twin half or pip number. With aim assist, a target met inside its normal sphere comes before one reached only through the wider one. Each target is taken once. A shot that takes no target can bring down a slug, and only then hit a mine. A ray within 40% of the hit radius of a head or Twin is a [bullseye](GAME_DESIGN.md#4-scoring-health-and-grades) (rules 33, not with assist). The Overdrive press (A or X) joins the same queue at the judge's frame. Edges are judged before overdue notes expire. Misses wait `LATE_GRACE_MS` (50 ms) for late deliveries; hits never wait. Record the signed error and send haptics, a tracer and audio feedback at once.
* **Controller loss** uses display-time aim in `xr_app.rs`. A valid position and orientation let the game draw a hand. Only tracked orientation with that valid pose counts as recovery. [HandLoss](../crates/quest/src/handloss.rs) counts time in play and carries across ENDLESS drops. See [pause and resume](GAME_DESIGN.md#pause-and-resume).
* **Degraded operation.** Without XR_KHR_convert_timespec_time, an edge takes the time of the sync that returned it ([xr_clock.rs](../crates/quest/src/xr_clock.rs)). The run then shows PRACTICE, earns no records and offers no CALIBRATE ([timing.rs](../crates/game/src/menu/timing.rs)). Never read a raw XrTime as Android nanoseconds. If AAudio's timestamps go stale or freeze for 150 ms while callbacks still run, the song clock switches to the callback's own stamps, and back after three fresh timestamps ([anchor_source.rs](../crates/quest/src/anchor_source.rs)). While the clock is missing, trigger edges are kept and judged when it returns. Missing for 0.3 s mid-song (`GAP_PAUSE_SECS`), the run pauses. A start or resume with no clock after 1.5 s (`ANCHOR_START_SECS`) reopens the stream and pauses. Each stream gets a new clock epoch, and it must be 48 kHz stereo float or it is refused. RESUME plays a count-in. If the stream cannot be reopened, the game runs silent on the display clock and shows NO AUDIO.

## Device ownership

The audio control thread requests low latency, exclusive sharing and game usage. Try shared mode if needed. Inspect actual format, rate, burst and sharing mode. Start near two bursts and tune against underruns. Poll timestamps off the callback and publish coherent epoch-tagged anchors. Wait for valid advancing timestamps before starting scored play. A disconnect signals the control thread to stop and reopen the stream.

The data callback advances a sample cursor across variable block sizes, splitting at scheduled events. Preallocate voices and use a bounded single-producer queue from gameplay for one-shots. Drop excess cosmetic sounds and count drops. Keep the song schedule independent of that queue. No allocation, logging, file I/O, waiting or locks in the callback.

The Android host packages uk.home.pulsefire with NativeActivity metadata pointing to the Rust cdylib. Pump Android and XR events even outside gameplay. Begin the session on READY, end on STOPPING and rebuild on loss. Pause gameplay on focus loss. While running, wait and begin each XR frame, sync actions when focused, then locate views. If rendering is skipped, end with zero layers.

Use the runtime-selected Vulkan device and supported swapchain format. Acquire and wait for an image, render both array layers with multiview if supported or two eye passes otherwise, submit GPU work, release and end with a projection layer. Track fences per resource before reuse. Destroy image views before their swapchain and drain outstanding work before teardown.

## Verification

What CI runs. None of it has run on a headset.

| Workflow | Checks |
| --- | --- |
| `CI` | `cargo test --workspace`, Clippy, `pulsefire-sim` (every chart, bot runs, WAV renders, mixer timing), menu pictures, and the same charts, replays and scores on arm64 as on x86-64. |
| `Foundations` | The [clock maths](research/clock.rs), and the self-tests of `headset_log.py`, `haptic_sync.py` and `claim.py`. |
| `Android APK` | The app's host tests and Clippy. In release: a perfect bot on every chart with the real `App`, TOUR and ENDLESS runs, the frame cost of starts, drops and results, and a 20-minute soak for heap growth and allocations per frame. Gameplay screenshots on lavapipe with GPU work per picture. Then the arm64 debug and release APKs, checked for one OpenXR loader and one game library, arm64 only, the package id, the NativeActivity entry point and the splash. |
| `XR runtime` | The OpenXR loop on Monado (below). |
| `Android emulator` | The APK on an emulator (below). |
| `Store art`, `Try` | Not checks of the game: the store pictures, and one command sent by `tools/try.sh`. |

**OpenXR loop** (`tools/xr_desktop.sh`, feature `xr-desktop`). `xr_app.rs` and `audio_out.rs` run unchanged on Linux. `crates/quest/src/desktop/` stands in for `android-activity` and AAudio, Monado 25.0 is the runtime under the Khronos validation layers, and a scripted player holds Monado's simulated controllers over TCP. `frame` and `poll4` last under a minute each. `first` (about six minutes) is a first launch from calibration through the tutorial to a song's results, read back from disk. `90hz` and `first-90hz` are `frame` and `first` on a Monado built at 90 Hz (`tools/monado_90hz.sh`, Monado's null compositor runs at 20 Hz) and check frame pacing, trigger timing and trigger to display, with software rendering, so they say nothing about GPU load. A push runs `90hz` (with `frame` and `poll4` beside it) and `first-90hz`; pull requests add `first`, which also runs daily. Not covered: the Quest-only extensions (foveation, PCM haptics, presence, performance settings and metrics, thread roles), real AAudio and GPU timestamps. When you add something to `xr_app.rs`, add a step to `desktop/player.rs`.

**The APK** (`tools/android_emulator.py`). The real APK, built for x86_64, on an Android 14 emulator. `tools/stub_xr` is a small OpenXR runtime of our own that travels in that build only: the Khronos loader finds it through a runtime manifest, as it would the Quest's, and the script moves the head, hands, buttons and session over a socket. It covers what the Linux run cannot: library loading, NativeActivity events, JNI, real AAudio, files, Home and back, quitting and opening again, and the Quest extensions except foveation. It also notes every OpenXR call the specification forbids. It was written from the specification, so it says nothing about how Meta's runtime behaves, and nothing about speed. A second, shorter session (`--release`) then installs the release APK over the debug one. When you use a new OpenXR function or extension, add it to `tools/stub_xr/src/lib.rs`.

**On the headset.** The owner's session is [OWNER_HEADSET_PASS](OWNER_HEADSET_PASS.md), and `tools/headset_log.py` reads its log. Once a second the [`perf` line](../crates/quest/src/perf.rs) logs refresh rate, p50 and p99 of frame interval, CPU and GPU time and trigger edge to display, and missed frames. `tools/haptic_sync.py` times the controllers' motors from a phone recording. Not measured yet: a physical trigger, screen flash and speaker click on one outside recording, and wired against Bluetooth output.
