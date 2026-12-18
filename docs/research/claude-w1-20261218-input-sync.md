# Syncing input faster than the display (Claude worker 1, 2026-12-18)

Question: can a press be answered sooner by calling `xrSyncActions` more than once per frame? Web research plus a code check. Nothing was measured on a headset.
Tags: **[documented]** spec or Meta docs, **[reported]** code or forum posts, **[guess]** inference.

## Why
The frame loop syncs once, right after the frame wait. A press then waits 0-11 ms at 90 Hz (average about 5.6 ms) before its click is queued. Judgement is unaffected because it uses the edge time. The wait also varies from shot to shot, which is most of the "hit sound onset jitter" in TASKS.md. Faster syncs would cut both the delay and the variation. The alternative in that task, a constant delay, makes the average worse.

## Findings
- **Allowed.** [documented] Any OpenXR function may be called from any thread. I found no per-frame limit on `xrSyncActions`. https://registry.khronos.org/OpenXR/specs/1.1/html/xrspec.html#fundamentals-threading-behavior
- **One owner only.** [documented] `changedSinceLastSync` compares with the previous sync from any thread, so a second syncing thread swallows edges. [reported] A spec contributor advises one thread only. https://community.khronos.org/t/multithreaded-xrsyncactions-driver-crash/111323
- **Meta says once per frame.** [documented] The same page does not say whether extra syncs return newer state. https://developers.meta.com/vr/documentation/native/android/mobile-openxr-input/
- **Prior art.** [reported] ALVR's client syncs from its own thread three times per frame. No latency result published. https://github.com/alvr-org/ALVR/blob/a9abb6cbe2fa48fc60d2a76f21e8ac7c250ee73a/alvr/client_openxr/src/stream.rs#L520
- **Radio rate.** No figure found for Touch Plus. [reported] Quest 1 controllers use 2 ms radio frames. https://github.com/Jakey-Jakey/questpad/blob/main/PROTOCOL.md Below 2 ms there is probably nothing to gain. [guess]
- **Hazards.** [reported] Two threads syncing corrupted memory on another vendor's runtime (forum thread above). One project saw haptics sent during a sync lock the controller input, runtime not stated.
- **Not found:** whether the Quest runtime refreshes button state between frames or latches it per frame. This decides everything.

## What was built
`adb shell setprop debug.pulsefire.input poll4` (or `poll2`) and an app restart. Off by default, where the frame loop syncs as before. See `crates/quest/src/input_poll.rs`.
- One thread owns the syncs and every button read. If a sync fails it stops and the frame loop takes over.
- In a running song a press clicks from that thread at once. The hit sound, haptics and judgement still come from the next frame.
- The thread logs `input poll 4 ms: syncs N sync mean M max K us | presses by frame phase [8 bins]` every second. The `edge->sync` field of the `perf` line then measures press to poll.

## Reading the result
- **Presses spread over all eight phases and `edge->sync` p50 near half the poll period:** state is fresh. Make polling the default, and consider judging on that thread too, so that the hit sound gains as well.
- **Presses in one or two phases:** state is latched per frame. Remove the thread.
- If `edge->sync` stays near its frame-loop value although phases spread, `lastChangeTime` includes a fixed transport delay. Compare p99 minus p50 instead.
