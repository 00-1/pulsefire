#!/usr/bin/env python3
"""Reads a saved `adb logcat -s pulsefire` and reports what a headset session
shows: one row per song played, then each logcat check of
docs/OWNER_HEADSET_PASS.md as PASS, FAIL, LOOK or NOT SEEN.

    tools/headset_log.py pf-session.log
    tools/headset_log.py --lab pf-session.log
        (the knobs turned on the LAB page, where they ended, and a patch that
        makes those values the game's)
    tools/headset_log.py --self-test     (CI: sample log, and every line format
                                          below still exists in the Rust source)

NOT SEEN means the log has no evidence either way, not that something broke.
"""
from collections import Counter
import math
import pathlib
import re
import statistics
import subprocess
import sys

# Line formats exactly as the Rust source writes them; each `{}` is captured.
FORMATS = {
    "start": "pulsefire {} ({}) starting",
    "exit": "pulsefire exited",
    "fatal": "fatal: {e}",
    "panic": "panic: {info}",
    "thread": "thread {tid} {name}: {r:?}",
    "meshes": "meshes: {} vertices for {} corners, {} KB in {:.1} ms",
    "swap": "swapchain ready in {:.1} ms",
    "blend": "blend mode {blend:?} of {modes:?}",
    "renderer": "renderer: colour {:?} depth {:?} msaa 4x fdm {fdm}",
    "skip": "picture without: {skip}",
    "eye": "eye resolution {}x{} scale {scale}%",
    "poll": "input: polling every {period_ms} ms (debug.pulsefire.input)",
    "lead": "fire point {:.0}%: {:.1} ms before the runtime's, which is at {:.0}% or less",
    "refresh_change": "display refresh changed {} -> {} Hz",
    "refresh": "display refresh rate now {hz} Hz",
    "recentred": "recentred: yaw {:.1} deg at ({:.2}, {:.2})",
    "norecentre": "recentre on start: no recentre after {START_RECENTRE_WAIT_SECS} s",
    "presence": "user present: {}",
    "pcm": "haptic pcm rate L {} R {} Hz{}",
    "buzz": "haptic pcm hand {h}: {result:?}, consumed {consumed}, switching to buzz",
    "route": "audio route: device {device_id} type {t} -> {}",
    "routefail": "audio route lookup failed: {e}",
    "reopen": "audio reopen took {:.1} ms",
    "initial_failed": "initial audio open failed: {e}",
    "reopen_failed": "audio reopen failed: {e}",
    "worker_failed": "audio reopen worker: {e}",
    "worker_panic": "audio reopen worker panicked",
    "worker_timeout": "audio reopen hung; continuing silent",
    "exhausted": "audio recovery exhausted; continuing silent",
    "source": "audio clock source {:?} -> {:?}",
    "gap": "audio anchor missing for over {GAP_PAUSE_SECS} s mid-song",
    "stall": "no picture for over {} ms mid-song",
    "wrap": "section wrap {}: play rebuilt in {} us",
    "pace": "best pace: {} in {:.1} ms",
    "unplayable": "replay {} not playable: {:?}",
    "savefail": "profile save failed: {e}",
    "saveskip": "profile save skipped",
    "lost": "lost {} XR events",
    # Parts of the two statistics lines.
    "frame": "perf {:.0}Hz frame p50 {:.2} p99 {:.2} max {:.2}ms missed {}/{}",
    "cpu": "cpu p50 {:.2} p99 {:.2}ms",
    "gpu": "gpu p50 {:.2} p99 {:.2}ms",
    "display": "edge->display p50 {:.1} p99 {:.1}ms",
    "sync": "edge->sync p50 {:.1} p99 {:.1}ms",
    "cb": "cb p99 {:.2} max {:.2}ms over {}",
    "latch": "latch p50 {:.2} p99 {:.2}ms aim p99 {:.3}deg",
    "fov": " | fov {}",
    "quality": " | quality {}",
    "shed": "quality step {step}: the GPU missed frames",
    "clamp": "edge clamp {}",
    "cut": " | scene cut {}",
    "transition": "perf notification {:?}/{:?}: {:?} -> {:?}",
    "notif": "notif cpu {} gpu {}",
    "relaxed": "audio clean: buffer {old} -> {got} frames",
    "resize": "audio xruns {}: buffer {} -> {} frames (asked {}, grow {})",
    "opened": "AAudio: rate {} ch {} fmt {:?} sharing {:?} perf {:?} burst {} buffer {}/{}",
    "audio_perf": " xruns {} sfxdrop {}",
    "state": "audio state {:?} {:?} xruns {} grows {}",
    "clock": "clock resid max {:.2}ms resets {}",
    "split": "split max {:.2}ms",
    "pause": "run pause",
    "resume": "run resume",
    "quit": "run quit",
    "run": "run start kind={} song={song} diff={}",
    "hits": "hit notes on_beat={} late={} cut={}",
    "end": "run end cleared={} grade={}",
    "lab": "lab {} {from} -> {to} song={song} beat={beat}",
    # The whole-run summary (`song_perf.rs`) and each of its three parts.
    "song_perf": "perf song {} {:?} run {} {:.0}Hz frames {} late {} dropped {}",
    "song_part": "{name} p50 {:.2} p99 {:.2} worst1% {:.2} max {:.2}ms",
    # The compositor's own dropped frames over the run, when the runtime has them.
    "song_comp": " | comp dropped samples {} rise {} sum {}",
}


def to_regex(fmt):
    parts = re.split(r"\{[^}]*\}", fmt)
    # A field runs to the next literal; a last one is a word, or the rest of
    # the line for messages.
    out = "(.*?)".join(re.escape(p) for p in parts[:-1])
    last = r"(.*)" if fmt.startswith(("fatal", "panic", "audio route")) else r"(\S*)"
    out += (last if not parts[-1] else "(.*?)") + re.escape(parts[-1]) if len(parts) > 1 else re.escape(parts[0])
    return re.compile(out)


RE = {k: to_regex(v) for k, v in FORMATS.items()}
TAG = re.compile(r"\b[VDIWEF][/ ]pulsefire\s*(?:\(\s*\d+\))?\s*: (.*)")
# perf.rs WINDOW plus up to two frames of GPU readback lag.
WARM_INTERVALS = 600 + 2
WARM_UP = 8
# One missed interval in fewer than this is already over the 0.1% goal.
MIN_INTERVALS = 1000
# Refusals the game answers with a fallback: worth a look, not a fault.
TOLERATED = re.compile(r"touch_controller_plus bindings: |foveation level |foveated swapchain failed |fragment density map failed |request \S+ Hz failed: |performance metrics enable: |perf level \S+ sustained-high: ")
GPU_BUDGET_MS = {72: 10.5, 90: 8.5, 120: 6.5}
SONG_PART = re.compile(r"\| (frame|cpu|gpu) p50 (\S+) p99 (\S+) worst1% (\S+) max (\S+)ms")
DEVICE_GAP = re.compile(r"device-mixer (-?\d+)fr(?: peak (\d+)fr)?")


def num(x):
    try:
        return float(x)
    except ValueError:
        return float("nan")


def grown(old, new):
    """Increase of a cumulative counter that restarts with its stream or app."""
    return new - old if old is not None and new >= old else (0 if old is None else new)


class Log:
    def __init__(self, lines):
        self.hits = {k: [] for k in FORMATS}
        self.runs, self.launches, self.errors, self.refused = [], [], [], []
        self.events = Counter()
        self.floor = "-"
        self.lines = 0
        self.run, self.live, self.warm = None, False, 0
        self.missed = self.frames = self.xruns = None
        self.resizes = []
        self.audio_failures = []
        self.audio_rate = None
        self.xruns_total = self.mixed_xruns = 0
        self.frames_ahead = set()
        self.frame_gap_peak = 0
        self.xrun_transition = False
        self.mixed_callbacks = False
        self.mixed_over = 0
        self.mixed_frames = False
        self.mixed_missed = 0
        self.absent = False
        self.removals = self.returns = 0
        for raw in lines:
            m = TAG.search(raw)
            if m:
                self.lines += 1
                self.line(m.group(1).rstrip())

    def line(self, s):
        # whole() already parses song_part. Its unanchored name scans long lines quadratically.
        got = {k: m.groups() for k, r in RE.items() if k != "song_part" and (m := r.search(s))}
        for k, g in got.items():
            self.hits[k].append(g)
        if "ERROR_" in s and not s.startswith("perf "):
            (self.refused if TOLERATED.search(s) else self.errors).append(s)
        # Keep recognising pre-bc67794 APKs without requiring the retired
        # format strings to occur in the current Rust source.
        if (got.keys() & {"initial_failed", "reopen_failed", "worker_failed", "worker_panic", "worker_timeout", "exhausted"}
                or s.startswith(("audio disabled:", "audio never anchors after "))):
            self.audio_failures.append(s)
        # A launch can start with a positive event. Only credit a return
        # after a removal in the same launch, ignoring repeated states.
        if "start" in got or "exit" in got:
            self.absent = False
        if "presence" in got:
            present = got["presence"][0]
            if present == "false" and not self.absent:
                self.removals += 1
                self.absent = True
            elif present == "true" and self.absent:
                self.returns += 1
                self.absent = False
        if "start" in got:
            self.floor = "-"
            self.close("app restarted")
            self.audio_rate = None
            self.xrun_transition = False
            self.mixed_frames = False
            self.mixed_callbacks = False
            self.launches.append({"build": got["start"][1], "skip": "-", "poll": "off", "eye": "-"})
            self.missed = self.frames = self.xruns = None
        here = self.launches[-1] if self.launches else {"build": "?", "skip": "-", "poll": "off", "eye": "-"}
        if "skip" in got:
            here["skip"] = "-" if got["skip"][0] == "nothing" else got["skip"][0]
        if "eye" in got:
            here["eye"] = got["eye"][2] + "%"
        if "poll" in got:
            here["poll"] = got["poll"][0] + "ms"
        # CallbackStats::take reports a whole interval. Even a pause and
        # resume between two samples makes that interval ambiguous.
        if got.keys() & {"run", "pause", "resume", "quit", "end"}:
            self.xrun_transition = True
            self.mixed_callbacks = True
            self.mixed_frames = True
        if "run" in got:
            self.close("restarted")
            words = dict(zip(("kind", "song", "diff"), got["run"]))
            for key, value in re.findall(r" (speed|mod|assist|seated|input_ms|visual_ms|aim_deg)=(\S+)", s):
                words[key] = value
            self.run = {**words, **here, "rates": set(), "switches": [], "perf": [], "missed": 0, "frames": 0, "xruns": 0, "over": 0, "callbacks": 0, "end": "log ends", "launch": len(self.launches)}
            self.runs.append(self.run)
            self.live, self.warm, self.intervals = True, WARM_UP, 0
        self.diagnostic(s)
        if "pause" in got:
            self.live = False
        if "resume" in got:
            self.live, self.warm, self.intervals = True, WARM_UP, 0
        if "quit" in got:
            self.close("quit")
        if "hits" in got and self.run:
            self.run["hits"] = [num(x) for x in got["hits"]]
        if "end" in got:
            if self.run:
                fields = dict(w.split("=", 1) for w in s.split() if "=" in w)
                for key in ("grade", "acc", "mean_ms", "sd_ms", "score", "perfect", "great", "good", "miss", "mine", "stray", "boss", "aim_l", "aim_r"):
                    if key in fields:
                        self.run[key] = fields[key]
            self.close("cleared" if got["end"][0] == "1" else "failed")
        # Display events can capture a round trip between two perf samples.
        if "refresh_change" in got and self.run and self.live:
            before, after = got["refresh_change"]
            if before != after:
                self.run["switches"].append(f"{before} -> {after} Hz")
        if "frame" in got:
            self.perf(got)
        if "song_perf" in got:
            self.whole(s, got["song_perf"])
        # All three reports sample the same cumulative AAudio stream counter.
        if "opened" in got:
            self.audio_rate = num(got["opened"][0])
            self.xruns = 0
            self.xrun_transition = False  # New counter starts here.
        if "resize" in got:
            _, old, new, asked, _ = got["resize"]
            delta = num(new) - num(old)
            change = "duration unknown"
            if self.audio_rate and self.audio_rate > 0:
                change = f"{1000 * delta / self.audio_rate:+.2f} ms"
            # Snapshot the adjustment. The underrun can predate this run.
            context = "menu" if self.launches else "unknown"
            if self.run:
                phase = "live" if self.live else "paused"
                context = f"run {len(self.runs)} ({self.run['song']} {self.run['diff']}, {phase})"
            self.resizes.append(
                f"audio buffer adjustment at launch {len(self.launches) or '?'}, {context}: "
                f"{old} -> {new} frames (asked {asked}, {change})"
            )
        if "relaxed" in got:
            old, new = got["relaxed"]
            self.resizes.append(f"audio buffer given back after a clean stretch: {old} -> {new} frames")
        sample = got.get("resize") or got.get("audio_perf")
        # AAudio counting frames the mixer never made, or missing some, would
        # shift the song clock by as much.
        ahead = DEVICE_GAP.search(s)
        if ahead:
            if int(ahead[1]):
                self.frames_ahead.add(int(ahead[1]))
            self.frame_gap_peak = max(self.frame_gap_peak, int(ahead[2] or 0))
        if "state" in got or sample:
            x = num(got["state"][2] if "state" in got else sample[0])
            if not math.isfinite(x) or x < 0:
                return
            self.events["audio"] += 1
            d = grown(self.xruns, x)
            self.xruns_total += x if self.xruns is None else d
            self.xruns = x
            if self.xrun_transition:
                self.mixed_xruns += d
                self.xrun_transition = False
            elif self.run and self.live:
                self.run["xruns"] += d

    def perf(self, got):
        f = [num(x) for x in got["frame"]]
        # A line cut short has no usable counters. The next one covers it.
        if not all(map(math.isfinite, f)):
            return
        missed, frames = grown(self.missed, f[4]), grown(self.frames, f[5])
        self.missed, self.frames = f[4], f[5]
        # Frame counters advance even when the callback report is absent.
        if self.mixed_frames:
            self.mixed_missed += missed
            self.mixed_frames = False
            missed = frames = 0
        if "cb" in got:
            over = num(got["cb"][2])
            if self.mixed_callbacks:
                self.mixed_over += over
                self.mixed_callbacks = False
            elif self.run and self.live:
                self.run["callbacks"] += 1
                self.run["over"] += over
        if not (self.run and self.live):
            return
        r = self.run
        r["missed"] += missed
        r["frames"] += frames
        # Warm-up contributes to frame totals. Apply the existing Hz tolerance
        # to each live report so a short switch cannot hide behind a median.
        r["rates"].add(next((hz for hz in GPU_BUDGET_MS if abs(f[0] - hz) < 3), f[0]))
        self.intervals += frames
        r["edges"] = [{k: tuple(map(num, got[k])) for k in ("sync", "display") if k in got}]
        if self.warm > 0:
            self.warm -= 1
            return
        if self.intervals < WARM_INTERVALS:
            return
        row = {"hz": f[0], "frame": f[2]}
        for k in ("cpu", "gpu", "display", "sync"):
            if k in got:
                row[k] = (num(got[k][0]), num(got[k][1]))
        row["fov"] = got["fov"][0] if "fov" in got else "?"
        r["perf"].append(row)

    def whole(self, s, g):
        """A run's `perf song` summary. It comes on the first frame after the
        run ended, which can be after the next run's start (RESTART): give
        it to the newest run of this launch with its song and difficulty
        that has none yet, and not to the open one while an older can take it."""
        song, diff, _, hz, frames, late, dropped = g
        free = [r for r in self.runs if r["launch"] == len(self.launches) and "whole" not in r
                and r["song"] == song and r["diff"].lower() == diff.lower()]
        if len(free) > 1 and free[-1] is self.run:
            free.pop()
        if not free:
            return
        parts = {m[1]: tuple(num(x) for x in m.groups()[1:]) for m in SONG_PART.finditer(s)}
        free[-1]["whole"] = {"hz": num(hz), "frames": num(frames), "late": num(late), "dropped": num(dropped), **parts}
        if m := RE["song_comp"].search(s):
            free[-1]["whole"]["comp"] = tuple(num(x) for x in m.groups())

    def close(self, how):
        if self.run:
            self.run["end"] = how
        self.run, self.live = None, False


    def diagnostic(self, s):
        if s == "head tracking lost":
            self.events["head"] += 1
        if m := re.fullmatch(r"(Left|Right) controller lost mid-song: pausing", s):
            self.events[m[1]] += 1
        if re.fullmatch(r"quality step [0-9]+: one given back", s):
            self.events["up"] += 1
        if s.startswith("trace "):
            self.events["trace"] += 1
        if m := re.fullmatch(r"play space (STAGE|LOCAL_FLOOR(?:_EXT)?|LOCAL), floor y -?\d+\.\d+ m", s):
            self.floor = m[1]
        if s.startswith("estimated LOCAL floor y "):
            self.floor = "LOCAL-fit"
        if self.run:
            r = self.run
            r["floor"] = self.floor
            if self.live and (m := re.search(r" (?:output latency ~|sfxdrop \d+ lat )(-?\d{1,5}(?:\.\d+)?)ms", s)):
                r["audio_ms"] = m[1]
            if s.startswith("attempts ") and r.get("kind") not in ("auto", "replay"):
                group = lambda n: r"\[(\d{1,10}" + r"(?:, \d{1,10}){" + str(n - 1) + r"})\]"
                if m := re.fullmatch("attempts L " + group(5) + " R " + group(5) + " faults " + group(8), s):
                    r["attempts"] = " ".join(x.replace(" ", "") for x in m.groups())


SONG_IDS = set("first-light glasswork ember-relay static-bloom lantern-drift copper-circuit undertow "
               "parallax-engine moth-parade salt-radio second-wind night-courier tin-carousel".split())


def page(log):
    h = log.hits
    audio = log.events["audio"]
    xr = show(log.xruns_total, 0) if audio else "-"
    out = [
        f"Pulsefire launches {len(log.launches)}  panic {len(h['panic'])} fatal {len(h['fatal'])} "
        f"trace lines {log.events['trace']}  last floor {log.floor} (LOCAL starts assumed)",
        f"Tracking losses head/L/R {log.events['head']}/{log.events['Left']}/{log.events['Right']}  "
        f"quality down/up {len(h['shed'])}/{log.events['up']}  xruns {xr} (mixed {log.mixed_xruns:g})",
        "Hit bins L R (ms, cuts -60,-20,+20,+60 inclusive on right side, late positive).",
        "Fault events: expired,twin gap,pip expired,hold break,tick lost,mine,obstacle,stray.",
        "Latest cumulative snapshot incl retries. Open runs may be partial. - means unavailable.",
        "Whole frame ms and estimated drops. Comp rise/sum sampled. Edge ms rolling across runs.",
        "# song/diff/kind end floor Hz frames p50/p99/max drop comp sync50/99 display50/99 audio~ms | L R faults",
    ]
    for i, r in enumerate(log.runs, 1):
        w = r.get("whole", {})
        frame = "/".join(show(w["frame"][j], 2) for j in (0, 1, 3)) if "frame" in w else "-"
        comp = "/".join(show(x, 0) for x in w["comp"][1:]) if "comp" in w else "-"
        field = lambda k: show(w[k], 0) if k in w else "-"
        p = r.get("edges", [])
        song = r["song"] if r["song"] in SONG_IDS else "?"
        diff = r["diff"] if r["diff"] in ("easy", "normal", "hard", "expert") else "?"
        kind = r["kind"] if r["kind"] in ("auto", "replay", "song", "section", "tutorial", "endless") else "?"
        label = f"{song}/{diff}/{kind}"
        out.append(f"{i} {label} {r['end']} {r['floor']} "
                   f"{field('hz')} {field('frames')} {frame} {field('dropped')} {comp} "
                   f"{latest_taps(p, 'sync')} {latest_taps(p, 'display')} {r.get('audio_ms', '-')} | {r.get('attempts', '-')}")
    return "\n".join(out)


def mid(rows, key, i):
    v = [r[key][i] for r in rows if key in r]
    return statistics.median(v) if v else None


def top(rows, key, i):
    return max((r[key][i] for r in rows if key in r), default=None)


def show(x, digits=1):
    return "-" if x is None else f"{x:.{digits}f}"


def latest_taps(rows, key):
    # Keep both ranks from one rolling window. Empty display windows log zeros.
    pair = rows[-1].get(key) if rows else None
    return "/".join(show(x) for x in pair) if pair and (key == "sync" or pair != (0, 0)) else "-"


def rate_label(run):
    return "/".join(show(hz, 0) for hz in sorted(run["rates"])) or "-"


def run_table(log):
    head = ["#", "song", "diff", "kind", "Hz", "fov", "eye", "skip", "poll", "missed", "gpu p50", "gpu p99", "cpu p99", "tap>app", "tap>eye", "xruns", "hit ms", "end"]
    rows = [head]
    for i, r in enumerate(log.runs, 1):
        p = r["perf"]
        hit = f"{num(r['mean_ms']):+.0f}/{num(r['sd_ms']):.0f}" if "mean_ms" in r and "sd_ms" in r else "-"
        end = " ".join([r["end"]] + ([r["grade"], r["acc"] + "%"] if "grade" in r and "acc" in r else []))
        rows.append([str(i), r["song"], r["diff"], r["kind"], rate_label(r), p[-1]["fov"] if p else "-", r["eye"], r["skip"], r["poll"],
                     f"{r['missed']:.0f}/{r['frames']:.0f}", show(mid(p, "gpu", 0)), show(top(p, "gpu", 1)), show(top(p, "cpu", 1)),
                     latest_taps(p, "sync"), latest_taps(p, "display"),
                     f"{r['xruns']:.0f}", hit, end])
    w = [max(len(r[c]) for r in rows) for c in range(len(head))]
    return "\n".join("  ".join(x.ljust(n) for x, n in zip(r, w)).rstrip() for r in rows)


def whole_table(log):
    """Every live frame of each run (`perf song`): p99 and the mean of the slowest 1 %.
    `comp rise/sum` is the compositor's dropped-frame counter over the run:
    rise if it is a running total, sum if it counts per second."""
    head = ["#", "song", "diff", "Hz", "frames", "late", "dropped", "comp rise/sum", "frame p99", "frame w1%", "frame max",
            "cpu p99", "cpu w1%", "gpu p50", "gpu p99", "gpu w1%", "gpu max"]
    rows = [head]
    for i, r in enumerate(log.runs, 1):
        w = r.get("whole")
        if not w:
            continue
        part = lambda k, j: show(w[k][j], 2) if k in w else "-"
        comp = f"{w['comp'][1]:.0f}/{w['comp'][2]:.0f}" if "comp" in w else "-"
        rows.append([str(i), r["song"], r["diff"], show(w["hz"], 0), f"{w['frames']:.0f}", f"{w['late']:.0f}", f"{w['dropped']:.0f}", comp,
                     part("frame", 1), part("frame", 2), part("frame", 3), part("cpu", 1), part("cpu", 2),
                     part("gpu", 0), part("gpu", 1), part("gpu", 2), part("gpu", 3)])
    if len(rows) == 1:
        return None
    w = [max(len(r[c]) for r in rows) for c in range(len(head))]
    return "\n".join("  ".join(x.ljust(n) for x, n in zip(r, w)).rstrip() for r in rows)


def whole_checks(log, add):
    """A4 and A5 over each run's whole live play, so a slow moment between
    two once-a-second reports still counts."""
    songs = [(i, r) for i, r in enumerate(log.runs, 1) if r["kind"] in ("song", "section", "endless")]
    for i, r in songs:
        w = r.get("whole")
        if not w:
            continue
        hz = next((b for b in GPU_BUDGET_MS if abs(w["hz"] - b) < 3), None)
        label = f"whole run {i} ({r['song']} {r['diff']}, {w['hz']:.0f} Hz)"
        periods = w["frames"] + w["dropped"]
        if periods < MIN_INTERVALS:
            add("A4", "LOOK", f"{label} too short to judge: {w['frames']:.0f} frames, needs {MIN_INTERVALS}")
            continue
        share = 100 * w["dropped"] / periods
        add("A4", "PASS" if share <= 0.1 else "FAIL",
            f"{label} dropped {w['dropped']:.0f} of {periods:.0f} display periods in {w['late']:.0f} late frames ({share:.3f}%, goal 0.1%)")
        if hz is None:
            add("A5", "LOOK", f"{label}: no GPU budget for this rate")
        elif "gpu" in w and w["gpu"][0] > 0:
            # The slowest 1 % is not a p99: over budget there is a look, not a fault.
            p99, worst = w["gpu"][1], w["gpu"][2]
            budget = GPU_BUDGET_MS[hz]
            verdict = "FAIL" if p99 > budget else "LOOK" if worst > budget else "PASS"
            add("A5", verdict, f"{label} GPU p99 {p99:.2f} ms, slowest 1% {worst:.2f} ms (budget {budget} ms)")
        else:
            add("A5", "NOT SEEN", f"{label} GPU times")
    if any(r["perf"] for _, r in songs) and not any("whole" in r for _, r in songs):
        add("A4", "NOT SEEN", "whole-run summaries (`perf song`, builds from 20 Dec)")


def checks(log):
    h, out = log.hits, []

    def add(block, verdict, text):
        out.append((block, verdict, text))

    def seen(key, block, text, ok=lambda g: True, bad="FAIL"):
        """PASS if every line is ok, `bad` if one is not, NOT SEEN without any."""
        g = h[key]
        if not g:
            return add(block, "NOT SEEN", text)
        wrong = [x for x in g if not ok(x)]
        add(block, bad if wrong else "PASS", f"{text}: {len(g)} seen" + (f", {len(wrong)} not as expected, first {' '.join(wrong[0])}" if wrong else f", last {' '.join(g[-1]).strip()}"))

    def never(key, block, text, bad="FAIL"):
        g = h[key]
        add(block, bad if g else "PASS", text + (f": {len(g)} times, first {' '.join(map(str, g[0])).strip()}" if g else ": none in the log"))

    never("panic", "E4", "panics")
    fatal = [g for g in h["fatal"] if "injected" not in g[0]]
    add("E4", "FAIL" if fatal else "PASS", f"fatal errors: {fatal[0][0] if fatal else 'none in the log'}")
    if log.errors:
        add("E4", "FAIL", f"{len(log.errors)} Vulkan or OpenXR error lines, first: {log.errors[0]}")
    if log.refused:
        add("E4", "LOOK", f"{len(log.refused)} refusals the game worked around, first: {log.refused[0]}")
    seen("meshes", "A1", "meshes built (vertices, corners, KB, ms)")
    seen("swap", "A1", "swapchain ready (ms)")
    seen("renderer", "A1", "renderer formats, fdm true = foveation available", lambda g: g[2] == "true", "LOOK")
    seen("blend", "A1", "blend mode is OPAQUE", lambda g: g[0] == "OPAQUE")
    seen("thread", "A1", "thread priorities", lambda g: g[2] == "SUCCESS")
    seen("recentred", "A1", "recentred (yaw)")
    never("norecentre", "E2", "AUTO RECENTRE timed out", "LOOK")
    seen("route", "B1", "audio route")
    never("routefail", "B1", "audio route lookup failed")
    # Controllers report 0 until picked up, and the game asks again: the last line counts.
    both = [num(g[0]) > 0 and num(g[1]) > 0 for g in h["pcm"]]
    add("C6", "NOT SEEN" if not both else "PASS" if both[-1] else "LOOK",
        "haptic PCM rate above 0 on both hands" + (f": {len(both)} seen, last {' '.join(h['pcm'][-1]).strip()}" if both else ""))
    never("buzz", "C6", "haptics fell back to buzz", "LOOK")
    if log.removals:
        add("E3", "PASS" if log.returns == log.removals else "LOOK",
            f"headset off then on in one launch: {log.returns} of {log.removals} removals")
    else:
        add("E3", "NOT SEEN", "headset off then on in one launch")

    seen_rates = set()
    for i, r in enumerate(log.runs, 1):
        if r["switches"]:
            changes = ", ".join(r["switches"])
            add("A4/A5", "LOOK", f"run {i} ({r['song']}): display refresh changed {changes}, excluded from frame and GPU budgets")
            continue
        if len(r["rates"]) > 1:
            add("A4/A5", "LOOK", f"run {i} ({r['song']}): mixed {rate_label(r)} Hz, excluded from frame and GPU budgets")
            continue
        if r["kind"] not in ("song", "section", "endless"):
            continue
        if not r["rates"]:
            add("A4/A5", "NOT SEEN", f"run {i} ({r['song']}) had no live perf reports")
            continue
        hz = next(iter(r["rates"]))
        if hz not in GPU_BUDGET_MS:
            add("A4/A5", "LOOK", f"run {i}: no budget for {hz:g} Hz")
            continue
        label = f"{hz:g} Hz: run {i} ({r['song']})"
        # Frame deltas are usable during warm-up. Rolling GPU windows are not.
        missed, frames = r["missed"], r["frames"]
        if 0 < frames < MIN_INTERVALS:
            add("A4/A5", "LOOK", f"{label} too short to judge: missed {missed:.0f} of {frames:.0f} intervals, needs {MIN_INTERVALS}")
            continue
        if frames:
            seen_rates.add(hz)
            share = 100 * missed / frames
            add("A4", "PASS" if share <= 0.1 else "FAIL", f"{label} missed {missed:.0f} of {frames:.0f} intervals ({share:.3f}%, goal 0.1%)")
        else:
            add("A4", "NOT SEEN", f"{label} no frame counter advance")
        if "hits" in r:
            on_beat, late, cut = r["hits"]
            if on_beat + late:
                add("F1", "LOOK", f"run {i} ({r['song']}): {100 * on_beat / (on_beat + late):.0f}% of Perfects rang on the beat, {late:.0f} late, {cut:.0f} notes cut")
        gpu = top(r["perf"], "gpu", 1)
        budget = GPU_BUDGET_MS[hz]
        if not gpu:
            add("A5", "NOT SEEN", f"{label} GPU times after warm-up")
        else:
            add("A5", "PASS" if gpu <= budget else "FAIL", f"{label} worst GPU p99 {gpu:.2f} ms (budget {budget} ms)")
    whole_checks(log, add)
    for hz in (90, 120):
        if hz not in seen_rates:
            add("A4", "NOT SEEN", f"a song at {hz} Hz")
    if log.mixed_missed:
        add("A4", "LOOK", f"missed frames across playback transitions: {log.mixed_missed:.0f}")
    if h["sync"]:
        add("A4", "LOOK", "compare tap>app and tap>eye (predicted display) on fresh launches differing only in poll")
    for point, ms, at in h["lead"][-1:]:
        add("A4", "LOOK", f"PULL: a {point}% fire point is {ms} ms ahead of the runtime's (at {at}% or less)")
    never("clamp", "A4", "trigger times outside the sync interval", "LOOK")
    never("shed", "A5", "the picture was lowered to hold the frame rate (step 1 weather, 2 foveation, 3 and 4 eye size)", "LOOK")
    never("cut", "A5", "the scene overflowed MAX_INSTANCES and lost parts", "FAIL")
    over = sum(r["over"] for r in log.runs)
    if any(r["callbacks"] for r in log.runs):
        add("A4", "FAIL" if over else "PASS", f"audio callbacks over budget while playing: {over:.0f}")
    if log.mixed_over:
        add("A4", "LOOK", f"audio callbacks over budget across playback transitions: {log.mixed_over:.0f}")
    for resize in log.resizes:
        add("A4", "LOOK", resize)
    if h["state"] or h["audio_perf"] or h["resize"]:
        add("A4", "LOOK" if log.xruns_total else "PASS", f"audio xruns: {log.xruns_total:.0f}")
    if log.frames_ahead:
        add("A4", "LOOK", f"AAudio and the mixer count frames differently, the song clock is off by the difference: {sorted(log.frames_ahead)}")
    if log.frame_gap_peak > max(map(abs, log.frames_ahead), default=0):
        add("A4", "LOOK", f"AAudio and the mixer differed by up to {log.frame_gap_peak} frames between reports")
    if log.mixed_xruns:
        add("A4", "LOOK", f"audio xruns across playback transitions: {log.mixed_xruns:.0f}")
    if not h["opened"]:
        add("B3", "NOT SEEN", "AAudio sharing and performance mode at open")
    for i, opening in enumerate(h["opened"], 1):
        sharing, mode = opening[3:5]
        add("B3", "PASS" if mode == "LowLatency" else "LOOK",
            f"audio open {i} ({sharing}): performance {mode} (requested LowLatency)")
        if sharing != "Exclusive":
            add("B3", "LOOK", f"sharing at audio open {i}: {sharing} (requested Exclusive first)")
    if h["state"]:
        shared = [g for g in h["state"] if g[1] != "Exclusive"]
        add("B3", "LOOK" if shared else "PASS", f"exclusive audio state samples: {len(h['state']) - len(shared)} of {len(h['state'])}")
    if h["clock"]:
        resid = max(num(g[0]) for g in h["clock"])
        add("B3", "PASS" if resid <= 2 else "LOOK", f"audio clock residual max {resid:.2f} ms (goal 2 ms)")
    if h["split"]:
        split = max(num(g[0]) for g in h["split"])
        add("B3", "PASS" if split <= 2 else "LOOK", f"audio clock split max {split:.2f} ms (goal 2 ms)")
    never("source", "B3", "audio clock source switches", "LOOK")
    never("gap", "B3", "songs paused by a lost audio clock")
    never("stall", "A4", "songs paused by a stalled picture")
    # The mode line can precede a failed validation or request_start.
    # Keep failed opens visible even if a later retry succeeded.
    if log.audio_failures:
        for failure, count in Counter(log.audio_failures).items():
            add("B7", "FAIL", f"{failure} (x{count})")
    else:
        add("B7", "PASS", "no audio open or recovery failures in the log")
    # A warning can clear between samples. Each subdomain changes independently.
    for (domain, sub, before, after), count in Counter(h["transition"]).items():
        add("A4", "LOOK", f"OpenXR {domain}/{sub}: {before} -> {after} (x{count})")
    if h["notif"]:
        cpu, gpu = (max(map(num, levels)) for levels in zip(*h["notif"]))
        add("A4", "LOOK", f"peak sampled notification levels: CPU {cpu:g}, GPU {gpu:g}")
    if h["wrap"]:
        worst = max(num(g[1]) for g in h["wrap"])
        add("D7", "PASS" if worst <= 1500 else "FAIL", f"section wrap rebuild: worst {worst:.0f} us (limit 1500)")
    else:
        add("D7", "NOT SEEN", "SECTION loop")
    seen("pace", "D13", "best pace loaded (ms)", lambda g: g[0].startswith("ready"), "LOOK")
    never("unplayable", "D6", "replays refused", "LOOK")
    never("savefail", "-", "profile save failures")
    never("saveskip", "-", "profile saves skipped", "LOOK")
    never("lost", "E3", "lost XR events", "LOOK")
    return out


def report(text):
    log = Log(text.splitlines())
    if not log.lines:
        return "No pulsefire lines. Capture with: adb logcat -s pulsefire > pf-session.log"
    builds = ", ".join(dict.fromkeys(x["build"] for x in log.launches)) or "unknown (start line missing)"
    out = [f"{log.lines} lines, {len(log.launches)} launches, build {builds}", ""]
    out += [page(log), ""]
    if log.runs:
        out += ["Runs (nominal perf Hz and frame counts include warm-up, GPU p50 median, GPU/CPU p99 worst, timings in ms)",
                "Timing columns skip the first 8 reports and require 602 measured intervals after start or resume.",
                "Taps show the final retained p50/p99 over up to 600 presses, possibly including menus and earlier songs.",
                run_table(log), ""]
        whole = whole_table(log)
        if whole:
            out += ["Whole runs (`perf song`: every live frame, w1% = mean of the slowest 1%, ms)", whole, ""]
    else:
        out += ["No runs in the log (builds before the `run start` line do not write them).", ""]
    order = ["FAIL", "LOOK", "PASS", "NOT SEEN"]
    for block, verdict, text in sorted(checks(log), key=lambda c: order.index(c[1])):
        out.append(f"{verdict:<9}{block:<5} {text}")
    return "\n".join(out)


def sample():
    """A two-launch session: a clean 90 Hz song, then a slow paused 120 Hz one."""
    out = []

    def say(s):
        out.append(f"12-18 21:20:21.123  4242  4250 I pulsefire: {s}")

    def second(hz, n, missed, gpu, fov=2):
        say(f"perf {hz}Hz frame p50 11.11 p99 11.30 max 22.20ms missed {missed}/{n} | cpu p50 2.10 p99 3.40ms | gpu p50 5.00 p99 {gpu:.2f}ms"
            " | edge->display p50 41.0 p99 49.0ms | audio 48000 burst 96 buf 192 excl xruns 0 sfxdrop 0 lat 9ms anchor 4ms cb p99 0.30 max 0.60ms over 0"
            f" | edge->sync p50 6.0 p99 11.0ms | fov {fov}")

    def audio(xruns):
        say(f"audio state Started Exclusive xruns {xruns} grows 0 epoch 1 device-mixer 0fr buffer 192 sfx dropped 0 waits 0 timeouts 0 max 0ns output latency ~9.0ms"
            " | clock resid max 0.80ms resets 0 rejected 0 stale 0 | src ts switches 0 ts age max 12ms cb lat 9.0ms jump max 0.10ms split max 0.40ms | anchor true | xr->mono Some(0)")

    say("pulsefire 0.1.0 (3af3447aa) starting")
    say("thread 4250 app main: SUCCESS")
    say("recentred: yaw -12.0 deg at (0.10, -0.20)")
    say("run start kind=song song=glasswork diff=normal speed=100 mod=none assist=0 seated=0 input_ms=0 visual_ms=0")
    for i in range(30):
        second(90, 900 + 90 * i, 3, 20.0 if i < 5 else 6.0)  # the menu's GPU peak is still in the window
    audio(0)
    say("hit notes on_beat=76 late=4 cut=3")
    say("run end cleared=1 grade=S acc=96.10 score=12345 perfect=90 great=8 good=2 miss=0 mine=0 stray=1 mean_ms=4.2 sd_ms=11.0")
    say("pulsefire exited")
    say("pulsefire 0.1.0 (3af3447aa) starting")
    say("picture without: land,sky")
    say("eye resolution 2064x2160 scale 123%")
    say("run start kind=song song=glasswork diff=hard speed=100 mod=fade assist=0 seated=0 input_ms=0 visual_ms=0")
    for i in range(20):
        second(120, 120 * (i + 1), i, 7.0)
    say("run pause")
    second(120, 2520, 400, 7.0)
    say("run resume")
    for i in range(20):
        second(120, 2640 + 120 * i, 400, 7.0)
    audio(0)
    audio(2)
    say("run quit")
    out.append("12-18 21:20:21.123  4242  4250 I other: panic: not ours")
    return "\n".join(out)


def self_test():
    src = "".join(p.read_text() for p in (pathlib.Path(__file__).parent.parent / "crates/quest/src").rglob("*.rs"))
    gone = [f for f in FORMATS.values() if f not in src]
    assert not gone, f"log lines no longer in the source: {gone}"
    assert "device-mixer {}fr peak {}fr buffer {}" in src
    probe = Log([])
    probe.line("play space LOCAL, floor y -1.60 m")
    probe.line("run start kind=song song=glasswork diff=normal")
    probe.line("estimated LOCAL floor y -1.72 m")
    a = "attempts L [0, 1, 2, 3, 4] R [4, 3, 2, 1, 0] faults [1, 2, 3, 4, 5, 6, 7, 8]"
    for line in [a, "run pause", "run resume", a, a[:-2], "head tracking lost",
                 "Left controller lost mid-song: pausing", "quality step 1: one given back",
                 "audio state Started Exclusive xruns 2 grows 0 output latency ~9.3ms", "run quit"]:
        probe.line(line)
    result = page(probe)
    assert "LOCAL-fit" in result and "1/1/0" in result and "down/up 0/1" in result
    assert result.count("9.3 | 0,1,2,3,4 4,3,2,1,0 1,2,3,4,5,6,7,8") == 1
    events = Log([
        "W/pulsefire: perf notification GPU/RENDERING: NORMAL -> WARNING",
        "W/pulsefire: perf notification GPU/RENDERING: WARNING -> NORMAL",
        "W/pulsefire: perf notification GPU/RENDERING: NORMAL -> WARNING",
        "W/pulsefire: perf notification GPU/THERMAL: NORMAL -> WARNING",
    ])
    assert ("A4", "LOOK", "OpenXR GPU/RENDERING: NORMAL -> WARNING (x2)") in checks(events)
    assert ("A4", "LOOK", "OpenXR GPU/RENDERING: WARNING -> NORMAL (x1)") in checks(events)
    assert ("A4", "LOOK", "OpenXR GPU/THERMAL: NORMAL -> WARNING (x1)") in checks(events)
    events.line("perf 90Hz | notif cpu 0 gpu 75")
    events.line("perf 90Hz | notif cpu 25 gpu 0")
    assert ("A4", "LOOK", "peak sampled notification levels: CPU 25, GPU 75") in checks(events)

    log = Log(sample().splitlines())
    a, b = log.runs
    assert (a["end"], a["grade"], a["missed"], a["skip"]) == ("cleared", "S", 0, "-"), a
    assert ("F1", "LOOK", "run 1 (glasswork): 95% of Perfects rang on the beat, 4 late, 3 notes cut") in checks(log)
    assert top(a["perf"], "gpu", 1) == 6.0, "the menu's seconds are left out"
    assert (b["end"], b["missed"], b["xruns"], b["skip"]) == ("quit", 19, 2, "land,sky") and (a["eye"], b["eye"]) == ("-", "123%"), "the pause's missed frames do not count"
    assert len(b["perf"]) == 2 * (20 - WARM_UP)
    # Put the changed reading at the end of the second run.
    late = sample().rsplit("6.0 p99 11.0ms", 1)
    table = run_table(Log("6.3 p99 22.1ms".join(late).splitlines()))
    assert "6.3/22.1" in table and "41.0/49.0" in table
    assert latest_taps([], "sync") == latest_taps([{"display": (0, 0)}], "display") == "-"
    assert latest_taps([{"sync": (0, 0)}], "sync") == "0.0/0.0"
    got = {(v, t.split(":")[0]) for _, v, t in checks(log)}
    for want in [("PASS", "panics"), ("PASS", "90 Hz"), ("FAIL", "120 Hz"), ("LOOK", "audio xruns"), ("NOT SEEN", "SECTION loop"), ("PASS", "thread priorities")]:
        assert want in got, (want, got)
    stream = Log([])
    stream.line("run start kind=song song=glasswork diff=normal")
    tick = next(line.split("pulsefire: ")[1] for line in sample().splitlines() if "perf 90Hz" in line)
    # Equal halves used to disappear at 105 Hz. A short switch used to
    # charge the whole run to 90 Hz. Also cover a switch during warm-up.
    for rates in ([90] * WARM_UP + [90, 90, 120, 120],
                  [90] * WARM_UP + [90, 90, 90, 120],
                  [120] + [90] * (WARM_UP + 3)):
        mixed = Log([])
        mixed.line("run start kind=song song=glasswork diff=normal")
        for i, hz in enumerate(rates):
            mixed.line(tick.replace("90Hz", f"{hz}Hz").replace("3/900", f"3/{900 + i * 90}"))
        assert mixed.runs[0]["frames"] > 0 and "90/120" in run_table(mixed)
        results = checks(mixed)
        assert any(v == "LOOK" and "mixed 90/120 Hz" in t for _, v, t in results)
        assert not any(t.startswith(("90 Hz:", "120 Hz:")) for _, _, t in results)
    start = "run start kind=song song=glasswork diff=normal"
    for phase in ("menu", "paused", "live"):
        trial = Log([])
        if phase != "menu":
            trial.line(start)
            trial.line(tick)
        if phase == "paused":
            trial.line("run pause")
        trial.line("display refresh changed 90 -> 120 Hz")
        trial.line("display refresh changed 120 -> 90 Hz")
        if phase == "menu":
            trial.line(start)
        if phase == "paused":
            trial.line("run resume")
        for i in range(WARM_UP + 5):
            trial.line(tick.replace("3/900", f"3/{990 + i * 90}"))
        assert trial.run["rates"] == {90}
        results = checks(trial)
        changes = [t for k, v, t in results if k == "A4/A5" and v == "LOOK"]
        budgets = [k for k, _, t in results if t.startswith("90 Hz:")]
        if phase == "live":
            assert len(changes) == 1 and "90 -> 120 Hz, 120 -> 90 Hz" in changes[0]
            assert not budgets
        else:
            assert not changes and budgets == ["A4", "A5"]
    trials = Log([])
    for count, misses in [(2, 1), (13, 2), (31, 0)]:
        trials.line("run start kind=song song=glasswork diff=normal")
        for i in range(count):
            trials.line(tick.replace("20.00ms", "6.00ms").replace("3/900", f"{3 + min(i, misses)}/{900 + i * 90}"))
        trials.line("run quit")
    for block, expected in [("A4/A5", ["LOOK"]), ("A4", ["FAIL", "PASS"]), ("A5", ["PASS", "PASS"])]:
        assert [v for key, v, t in checks(trials) if key == block and t.startswith("90 Hz:")] == expected
    # A song quit at once is no 120 Hz trial, and a line cut short costs nothing.
    short = Log([])
    short.line(start)
    for i in range(3):
        short.line(tick.replace("90Hz", "120Hz").replace("3/900", f"3/{900 + i * 120}"))
    short.line(tick.split("/900")[0] + "/")
    short.line(tick.replace("90Hz", "120Hz").replace("3/900", "3/1260"))
    assert (short.run["missed"], short.run["frames"]) == (0, 360), short.run
    assert ("A4", "NOT SEEN", "a song at 120 Hz") in checks(short)
    assert not any(v == "PASS" and t.startswith("120 Hz") for _, v, t in checks(short))
    for line, verdict in [("touch_controller_plus bindings: ERROR_PATH_UNSUPPORTED", "LOOK"), ("request 120 Hz failed: ERROR_DISPLAY_REFRESH_RATE_UNSUPPORTED_FB", "LOOK"),
                          ("queue submit: ERROR_DEVICE_LOST", "FAIL")]:
        assert [v for b, v, t in checks(Log([f"W pulsefire: {line}"])) if b == "E4" and line in t] == [verdict], line
    stalled = Log([])
    stalled.line("run start kind=song song=glasswork diff=normal")
    for _ in range(WARM_UP + 1):
        stalled.line(tick)
    assert [v for block, v, t in checks(stalled) if block == "A4" and t.startswith("90 Hz:")] == ["NOT SEEN"]
    assert not stalled.run["perf"]
    trials.line(start)
    trials.line("run quit")
    assert ("A4/A5", "NOT SEEN", "run 4 (glasswork) had no live perf reports") in checks(trials)

    slow = Log([])
    slow.line(start)
    for base in (900, 1800):
        for i in range(10):
            slow.line(tick.replace("90Hz", "72Hz").replace("3/900", f"3/{base + i * 72}")
                      .replace("20.00ms", "6.00ms" if i == 9 else "20.00ms"))
        slow.line("run pause")
        slow.line("run resume")
    assert len(slow.run["perf"]) == 2
    rates = Log(["I pulsefire: haptic pcm rate L 0 R 0 Hz"])
    assert [v for b, v, t in checks(rates) if "PCM rate" in t] == ["LOOK"]
    rates.line("I pulsefire: haptic pcm rate L 2000 R 2000 Hz")
    assert [v for b, v, t in checks(rates) if "PCM rate" in t] == ["PASS"]
    assert top(slow.run["perf"], "gpu", 1) == 6
    tick = tick.replace("over 0", "over 1").replace("xruns 0", "xruns 2")
    stream.line(tick.replace("over 1", "over 0").replace("xruns 2", "xruns 0"))
    opened = "AAudio: rate 48000 ch 2 fmt PCM_Float sharing Exclusive perf LowLatency burst 96 buffer 192/768"
    modes = Log([])
    def openings():
        return [(v, t) for b, v, t in checks(modes) if b == "B3" and t.startswith("audio open ")]
    assert not openings()
    assert ("B3", "NOT SEEN", "AAudio sharing and performance mode at open") in checks(modes)
    modes.line(opened.replace("LowLatency", "None"))
    modes.line(opened.replace("Exclusive", "Shared"))
    assert openings() == [
        ("LOOK", "audio open 1 (Exclusive): performance None (requested LowLatency)"),
        ("PASS", "audio open 2 (Shared): performance LowLatency (requested LowLatency)"),
    ]
    for _ in range(2):
        stream.line(opened)
        stream.line(tick)
        stream.line("audio state Started Exclusive xruns 2 grows 0 epoch 1")
    assert stream.xruns_total == stream.run["xruns"] == 4
    # State and perf share a baseline, independent of frame and callback windows.
    def state(n):
        return f"audio state Started Exclusive xruns {n} grows 0 epoch 1"

    # The shared open can disappear before the first state sample.
    modes.line(opened)
    modes.line(state(0))
    assert ("B3", "LOOK", "sharing at audio open 2: Shared (requested Exclusive first)") in checks(modes)
    assert ("B3", "PASS", "exclusive audio state samples: 1 of 1") in checks(modes)
    modes.line(f"{state(0)} device-mixer 0fr buffer 192")
    modes.line(f"{state(0)} device-mixer 0fr peak 0fr buffer 192")
    assert not modes.frames_ahead
    transient = Log([
        f"I pulsefire: {state(0)} device-mixer 0fr peak 24fr buffer 192",
        "W pulsefire: audio closing epoch 1 device-mixer 0fr peak 48fr",
        f"I pulsefire: {state(0)} device-mixer 0fr peak 0fr buffer 192",
    ])
    assert ("A4", "LOOK", "AAudio and the mixer differed by up to 48 frames between reports") in checks(transient)
    for delta in (-96, 192):
        modes.line(f"{state(0)} device-mixer {delta}fr buffer 192")
    assert any(b == "A4" and v == "LOOK" and "[-96, 192]" in t for b, v, t in checks(modes))
    for failure in ["initial audio open failed: AAudio start: Error", "audio recovery exhausted; continuing silent",
                    "audio disabled: AAudio start: Error", "audio reopen failed: AAudio open: Error",
                    "audio reopen worker: no resources", "audio reopen worker panicked",
                    "audio never anchors after 2 reopens: continuing on the display clock, silent"]:
        silent = Log([f"I/pulsefire: {opened}", f"E/pulsefire: {failure}"])
        assert [(v, t) for b, v, t in checks(silent) if b == "B7"] == [("FAIL", f"{failure} (x1)")]

    # A successful late open still left the player without sound at the deadline.
    timeout = "pulsefire::xr_app: audio reopen hung; continuing silent"
    late = Log([f"E pulsefire: {timeout}", "I pulsefire: pulsefire::audio_recovery::worker: audio reopen took 5018.3 ms"])
    assert late.hits["reopen"] == [("5018.3",)]
    assert [(v, t) for b, v, t in checks(late) if b == "B7"] == [("FAIL", f"{timeout} (x1)")]

    tuning = Log([])
    warning = "audio xruns 2: buffer 192 -> 288 frames (asked 288, grow 1)"
    tuning.line(opened)
    tuning.line(warning)
    assert tuning.xruns_total == 2
    tuning.line(state(2))
    tuning.line(opened.replace("48000", "24000"))
    tuning.line(warning)
    tuning.line(warning.replace("-> 288", "-> 192"))
    assert tuning.xruns_total == 4
    tuning.line("pulsefire 0.1.0 (3af3447aa) starting")
    tuning.line(warning)
    assert [t.split(", ")[-1] for b, v, t in checks(tuning)
            if b == "A4" and v == "LOOK" and t.startswith("audio buffer")] == [
        "+2.00 ms)", "+4.00 ms)", "+0.00 ms)", "duration unknown)"]

    assert "launch ?, unknown" in tuning.resizes[0]
    assert "launch 1, menu" in tuning.resizes[-1]
    launch = "pulsefire 0.1.0 (3af3447aa) starting"
    off, on = "user present: false", "user present: true"
    for lines, verdict, counts in [
        ([on], "NOT SEEN", (0, 0)),
        ([on, off, off, on, on], "PASS", (1, 1)),
        ([off, launch, on], "LOOK", (0, 1)),
        ([off, "pulsefire exited", on], "LOOK", (0, 1)),
        ([off, on, launch, off], "LOOK", (1, 2)),
    ]:
        session = Log([f"I/pulsefire: {line}" for line in [launch, *lines]])
        assert (session.returns, session.removals) == counts
        assert [v for b, v, t in checks(session) if b == "E3" and t.startswith("headset off")] == [verdict]

    for phase, context in [
        ([], "run 2 (glasswork normal, live)"),
        (["run pause"], "run 2 (glasswork normal, paused)"),
        (["run quit"], "menu"),
    ]:
        lines = [launch, start, launch, opened, start, *phase, warning, "run resume", "run quit"]
        rendered = report("\n".join(f"W/pulsefire: {line}" for line in lines))
        assert rendered.count("audio buffer adjustment") == 1
        assert f"audio buffer adjustment at launch 2, {context}: 192 -> 288 frames" in rendered

    audio = Log([])
    audio.line(state(1))
    audio.line("run start kind=song song=glasswork diff=normal")
    audio.line(tick.split(" xruns")[0])  # No counter sample yet.
    audio.line(state(2))
    audio.line(tick)
    audio.line(state(4))
    assert (audio.xruns_total, audio.mixed_xruns, audio.run["xruns"]) == (4, 1, 2)
    audio.line("run pause")
    audio.line("run resume")
    audio.line(tick.replace("xruns 2", "xruns 7"))
    audio.line(state(8))
    audio.line("run pause")
    audio.line(state(9))
    audio.line(state(11))  # Entirely paused.
    audio.line("run resume")
    audio.line(opened)
    audio.line(tick)
    assert (audio.xruns_total, audio.mixed_xruns, audio.run["xruns"]) == (13, 5, 5)
    audio.line("run quit")
    audio.line(state(3))
    assert ("A4", "LOOK", "audio xruns: 14") in checks(audio)
    assert ("A4", "LOOK", "audio xruns across playback transitions: 6") in checks(audio)

    assert stream.run["over"] == 2
    stream.line("run pause")
    stream.line(tick.replace("xruns 2", "xruns 3"))
    assert stream.xruns_total == 5 and stream.run["xruns"] == 4 and stream.run["over"] == 2
    assert stream.mixed_over == 1  # Before pause, reported while paused.
    stream.line(tick)  # Entirely paused.
    stream.line("run resume")
    stream.line(tick.replace("over 1", "over 2"))  # Paused work reported after resume.
    assert stream.mixed_over == 3 and stream.run["over"] == 2
    stream.line("run pause")
    stream.line("run resume")
    stream.line(tick)
    stream.line(tick)
    assert stream.mixed_over == 4 and stream.run["over"] == 3
    stream.line("run quit")
    stream.line(tick)
    assert stream.mixed_over == 5

    boundary = Log([])
    boundary.line("run start kind=song song=glasswork diff=normal")
    boundary.line(tick)
    boundary.line("run pause")
    boundary.line("run resume")
    boundary.line(tick.split(" |")[0].replace("3/900", "13/990"))
    boundary.line(tick.replace("3/900", "13/1080"))
    assert boundary.mixed_missed == 10 and boundary.run["missed"] == 0
    assert boundary.run["frames"] == 90 and boundary.mixed_over == 2
    assert ("A4", "LOOK", "missed frames across playback transitions: 10") in checks(boundary)

    short = Log([])
    short.line("run start kind=song song=glasswork diff=normal")
    short.line(tick)
    short.line("run end cleared=1 grade=S")
    short.line(tick)
    assert short.runs[0]["callbacks"] == 0

    def callback_checks(log):
        return [(v, t) for block, v, t in checks(log) if block == "A4" and t.startswith("audio callbacks")]

    assert callback_checks(short) == [("LOOK", "audio callbacks over budget across playback transitions: 2")]
    assert ("FAIL", "audio callbacks over budget while playing: 3") in callback_checks(stream)
    assert "No pulsefire lines" in report("nothing here")
    print("headset_log.py: ok")


KNOBS = pathlib.Path(__file__).resolve().parent.parent / "crates/core/src/knobs.rs"


def self_test_whole():
    def summary(song, diff, gen, frames, late, dropped, gpu99, gpu_w1, comp=""):
        return (f"perf song {song} {diff} run {gen} 90Hz frames {frames} late {late} dropped {dropped}"
                " | frame p50 11.20 p99 11.30 worst1% 22.21 max 33.33ms | cpu p50 4.10 p99 4.10 worst1% 14.04 max 24.03ms"
                f" | gpu p50 6.00 p99 {gpu99:.2f} worst1% {gpu_w1:.2f} max 9.90ms{comp}")

    # The line `song_perf.rs` writes must not be read as a once-a-second report.
    one = Log([])
    one.line(summary("glasswork", "Normal", 1, 200, 1, 2, 6.0, 6.0))
    assert not one.hits["frame"] and not one.runs
    log = Log([])
    log.line("pulsefire 0.1.0 (3af3447aa) starting")
    log.line("run start kind=song song=glasswork diff=normal")
    # RESTART: the next run starts before the first one's summary arrives.
    log.line("run start kind=song song=glasswork diff=normal")
    log.line(summary("glasswork", "Normal", 1, 5400, 3, 4, 7.9, 9.1))
    log.line("run end cleared=1 grade=A")
    log.line(summary("glasswork", "Normal", 2, 5400, 9, 12, 8.6, 9.5, " | comp dropped samples 60 rise 11 sum 340"))
    # A run left before its first live frame writes no summary.
    log.line("run start kind=song song=moth-parade diff=hard")
    log.line("run quit")
    log.line("run start kind=song song=moth-parade diff=hard")
    log.line("run end cleared=0 grade=F")
    log.line(summary("moth-parade", "Hard", 4, 300, 0, 0, 5.0, 5.0))
    # A summary in a new launch is never given to a run of an earlier one.
    log.line("pulsefire 0.1.0 (3af3447aa) starting")
    log.line(summary("moth-parade", "Hard", 3, 300, 0, 0, 5.0, 5.0))
    log.line("run start kind=song song=glasswork diff=normal")
    log.line("run quit")
    a, b, c, d, e = log.runs
    assert (a["whole"]["late"], a["whole"]["dropped"], a["whole"]["gpu"]) == (3, 4, (6.0, 7.9, 9.1, 9.9)), a
    assert b["whole"]["comp"] == (60, 11, 340) and "comp" not in a["whole"]
    assert b["whole"]["dropped"] == 12 and "whole" not in c and d["whole"]["frames"] == 300 and "whole" not in e
    got = checks(log)
    for want in [
        ("A4", "PASS", "whole run 1 (glasswork normal, 90 Hz) dropped 4 of 5404 display periods in 3 late frames (0.074%, goal 0.1%)"),
        ("A5", "LOOK", "whole run 1 (glasswork normal, 90 Hz) GPU p99 7.90 ms, slowest 1% 9.10 ms (budget 8.5 ms)"),
        ("A4", "FAIL", "whole run 2 (glasswork normal, 90 Hz) dropped 12 of 5412 display periods in 9 late frames (0.222%, goal 0.1%)"),
        ("A5", "FAIL", "whole run 2 (glasswork normal, 90 Hz) GPU p99 8.60 ms, slowest 1% 9.50 ms (budget 8.5 ms)"),
        ("A4", "LOOK", "whole run 4 (moth-parade hard, 90 Hz) too short to judge: 300 frames, needs 1000"),
    ]:
        assert want in got, (want, got)
    table = whole_table(log)
    assert table.splitlines()[2].split()[6:8] == ["12", "11/340"], table
    assert table.splitlines()[1].split() == ["1", "glasswork", "normal", "90", "5400", "3", "4", "-", "11.30", "22.21", "33.33",
                                             "4.10", "14.04", "6.00", "7.90", "9.10", "9.90"], table
    assert len(table.splitlines()) == 4 and "Whole runs" in report("\n".join(f"I pulsefire: {x}" for x in [
        "run start kind=song song=glasswork diff=normal", "run quit", summary("glasswork", "Normal", 1, 2000, 0, 0, 6.0, 6.0)]))
    # Logs from builds before the summary say so once.
    old = checks(Log(sample().splitlines()))
    assert ("A4", "NOT SEEN", "whole-run summaries (`perf song`, builds from 20 Dec)") in old
    assert whole_table(Log(sample().splitlines())) is None


def lab(text, source):
    """Where each LAB knob ended, and sed commands for the ones that moved.
    A restart of the game puts every knob back, so each launch starts over,
    and a launch without any turns leaves the last one's values standing."""
    ends, fresh = {}, False
    for raw in text.splitlines():
        m = TAG.search(raw)
        line = m.group(1).rstrip() if m else ""
        if RE["start"].search(line):
            fresh = True
        elif m := re.fullmatch(r"lab (\S+) (\S+) -> (\S+) song=(\S+) beat=(\S+)", line):
            if fresh:
                ends, fresh = {}, False
            name, _, to, song, beat = m.groups()
            ends[name] = (to, song, beat, ends[name][3] + 1 if name in ends else 1)
    out, patch = [], []
    for name, (to, song, beat, turns) in ends.items():
        default = re.search(rf'"{re.escape(name)}".* default ([0-9.]+),', source)
        if not default:
            out.append(f"{name}: not in {KNOBS.name}, another build's log?")
            continue
        kept = float(to) == float(default[1])
        out.append(f"{name}: {default[1]} -> {'A, the default' if kept else to}  ({turns} turns, last in {song} at beat {beat})")
        if not kept:
            value = to if "." in to else to + ".0"
            patch.append(f"""sed -i '/"{name}"/s/default [0-9.]*/default {value}/' crates/core/src/knobs.rs""")
    return "\n".join(out + [""] + patch if patch else out) or "No LAB turns in this log."


def self_test_lab():
    source = KNOBS.read_text()
    log = """I/pulsefire( 1): pulsefire 0.1.0 (abc) starting
I/pulsefire( 1): lab HIT_STOP_SECS 0.03 -> 0.08 song=- beat=0
I/pulsefire( 1): pulsefire 0.1.0 (abc) starting
I/pulsefire( 1): lab RECOIL_TIP_DEG 7 -> 8 song=glasswork beat=41
I/pulsefire( 1): lab RECOIL_TIP_DEG 8 -> 9 song=glasswork beat=41
I/pulsefire( 1): lab ROOM_WET 0.35 -> 0.4 song=glasswork beat=41
I/pulsefire( 1): lab ROOM_WET 0.4 -> 0.35 song=glasswork beat=77
"""
    got = lab(log, source)
    assert "HIT_STOP" not in got, "values of an earlier launch are gone"
    assert "RECOIL_TIP_DEG: 7.0 -> 9  (2 turns, last in glasswork at beat 41)" in got
    assert "ROOM_WET: 0.35 -> A, the default" in got
    patch = [l for l in got.splitlines() if l.startswith("sed")]
    assert patch == ["""sed -i '/"RECOIL_TIP_DEG"/s/default [0-9.]*/default 9.0/' crates/core/src/knobs.rs"""]
    done = subprocess.run(["sed", re.findall(r"'(.*)'", patch[0])[0]], input=source, capture_output=True, text=True, check=True).stdout
    changed = [(a, b) for a, b in zip(source.splitlines(), done.splitlines()) if a != b]
    assert len(changed) == 1 and "default 9.0, 0.0 to 14.0" in changed[0][1]
    assert lab("nothing", source) == "No LAB turns in this log."


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
        self_test_whole()
        self_test_lab()
    elif len(sys.argv) == 3 and sys.argv[1] == "--page":
        log = Log(pathlib.Path(sys.argv[2]).read_text(errors="replace").splitlines())
        print(page(log) if log.lines else "NO PULSEFIRE LOGS")
    elif len(sys.argv) == 3 and sys.argv[1] == "--lab":
        print(lab(pathlib.Path(sys.argv[2]).read_text(errors="replace"), KNOBS.read_text()))
    elif len(sys.argv) == 2:
        print(report(pathlib.Path(sys.argv[1]).read_text(errors="replace")))
    else:
        sys.exit(__doc__)
