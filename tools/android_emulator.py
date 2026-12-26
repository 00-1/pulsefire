#!/usr/bin/env python3
"""Plays the real APK on a booted Android emulator and checks what it does.

    tools/android_emulator.py APK OUTDIR
    tools/android_emulator.py --release APK OUTDIR
    tools/android_emulator.py --self-test

The APK is an x86_64 build that also carries `tools/stub_xr`, a scripted
OpenXR runtime. So the game's NativeActivity, JNI calls, AAudio stream, saves,
lifecycle and Quest extensions run as shipped, on Android's own loader,
linker and Vulkan. It cannot show speed, picture quality on a Quest, tracking,
sound or feel: the GPU is software and the headset is a script.

`--release` plays a shorter session on the APK a player would get. Run it
after the other: it installs over the debug build and a save made there.

Pictures (`*.png`), the log and `stats.json` go to OUTDIR. About two minutes.
"""
import json
import pathlib
import re
import signal
import socket
import struct
import subprocess
import sys
import time
import zlib

import headset_log

PKG = "uk.home.pulsefire"
ACTIVITY = f"{PKG}/android.app.NativeActivity"
PORT = 4300
LIMIT = 385  # The CI step gives it 400 s.
LEFT, RIGHT = "/user/hand/left/input", "/user/hand/right/input"
CRASH = re.compile(r" F DEBUG| F libc|FATAL EXCEPTION|ANR in " + re.escape(PKG) + r"|pulsefire: .*panic:|MISUSE")

failures = []


class Stop(Exception):
    """The rest of the session cannot be played."""


def too_long(*_):
    raise Stop(f"not done after {LIMIT} s")


def need(ok, what):
    print(("ok      " if ok else "FAILED  ") + what, flush=True)
    if not ok:
        failures.append(what)
    return ok


def adb(*args, timeout=60, check=False):
    r = subprocess.run(["adb", *args], capture_output=True, text=True, timeout=timeout, errors="replace")
    if check and r.returncode:
        sys.exit(f"adb {' '.join(args)}: {r.stdout}{r.stderr}")
    return (r.stdout + r.stderr).strip()


def shell(cmd, **kw):
    return adb("shell", cmd, **kw)


class Log:
    """The device's log, followed into a file from the host: the device's own
    buffer drops lines in a busy start."""

    def __init__(self, path):
        self.path = path
        self.at = 0
        self.proc = subprocess.Popen(["adb", "logcat", "-v", "threadtime"], stdout=open(path, "wb"))

    def text(self, start=0):
        return self.path.read_bytes()[start:].decode(errors="replace")

    def mark(self):
        """`wait` looks from here on."""
        self.at = self.path.stat().st_size

    def wait(self, pattern, what, secs=10, must=False):
        """The first match since the mark, or None and a failure. Without a
        `must` there is no point in going on."""
        end = time.time() + secs
        while True:
            m = re.search(pattern, self.text(self.at))
            if m or time.time() > end:
                if not need(m, what) and must:
                    raise Stop(what)
                return m
            time.sleep(0.1)


class Headset:
    def __init__(self):
        adb("forward", f"tcp:{PORT}", "localabstract:pulsefire.xr", check=True)
        for _ in range(100):
            try:
                self.s = socket.create_connection(("127.0.0.1", PORT), timeout=10)
                self.lines = self.s.makefile("r")
                if self.say("stats"):
                    return
            except OSError:
                pass
            time.sleep(0.1)
        raise Stop("no line to the stub runtime")

    def say(self, cmd):
        self.s.sendall((cmd + "\n").encode())
        r = self.lines.readline().strip()
        if r.startswith("error"):
            need(False, f"headset: {r}")
        return r

    def press(self, path, ms=150):
        self.say(f"pulse {path} {ms}")

    def stats(self):
        return json.loads(self.say("stats"))

    def picture(self, out, name):
        file = f"/data/data/{PKG}/files/{name}.ppm"
        if self.say(f"shot {file}") != "ok":
            return
        adb("pull", file, str(out / f"{name}.ppm"))
        shell(f"rm -f {file}")
        ppm = out / f"{name}.ppm"
        if not need(ppm.exists(), f"picture {name}"):
            return
        _, size, _, rgb = ppm.read_bytes().split(b"\n", 3)
        w, h = map(int, size.split())
        ppm.unlink()
        need(len(set(rgb[::97])) > 20, f"picture {name} shows something")

        def chunk(kind, data):
            return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

        rows = b"".join(b"\0" + rgb[y * w * 3:(y + 1) * w * 3] for y in range(h))
        (out / f"{name}.png").write_bytes(
            b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def launch():
    r = shell(f"am start -W -n {ACTIVITY}")
    need("Status: ok" in r, "activity started")


def close_task(headset, *, wait_hidden=False, hide=True):
    """As if closed from the system menu. Normally race the last draw.
    For isolated shutdown faults first confirm a hidden frame has ended.
    Without `hide` the game is still in sight and drawing when it goes."""
    if hide:
        headset.say("hide")
    if wait_hidden:
        # One xrWaitFrame may already have decided to render before hide.
        # The second xrEndFrame must be for a wait that saw the hidden state.
        frames = headset.stats()["counts"]["frames"]
        until = time.monotonic() + 5
        while time.monotonic() < until:
            if headset.stats()["counts"]["frames"] >= frames + 2:
                break
            time.sleep(0.05)
        else:
            raise Stop("no completed hidden frame before task removal")
    tasks = [l for l in shell("dumpsys activity activities").splitlines() if "Task{" in l and PKG in l]
    task = re.search(r"#(\d+)", tasks[0]) if tasks else None
    if need(task, "the game's task found"):
        shell(f"am stack remove {task[1]}")
    return task


def dump_stacks(path, activities=False):
    """Capture live threads before relaunch or force-stop destroys the evidence."""
    print(f"Collecting native stacks in {path.name}", flush=True)
    cmd = (f'pid=$(pidof -s {PKG}) && echo "pid $pid" && debuggerd -b "$pid"'
           ' || echo "Process gone or debuggerd failed"')
    if activities:
        cmd += "; dumpsys activity activities"
    try:
        # Stream directly so even a wedged debuggerd leaves partial stacks.
        with path.open("wb") as output:
            subprocess.run(["adb", "shell", cmd], stdout=output, stderr=subprocess.STDOUT,
                           check=True, timeout=15)
    except (OSError, subprocess.SubprocessError) as e:
        print(f"Stack capture incomplete: {e}")


def check_exit(log, out, silent=False):
    what = "closed under a silent runtime: left all the same" if silent else "closed: left cleanly"
    exited = log.wait(r"pulsefire exited", what)
    need("instance destroyed" in log.text(log.at), "closed: OpenXR instance destroyed")
    if not exited:
        dump_stacks(out / ("silent-close.stacks" if silent else "close.stacks"))


def audio_stall(log, out, fault):
    """Hold one driver call past Destroy. Each fault is armed once per process."""
    print(f"\n-- blocked {fault}")
    shell(f"am force-stop {PKG}")
    shell(f"setprop debug.pulsefire.fail {fault}", check=True)
    log.mark()
    start = log.at
    launch()
    log.wait(r"-> FOCUSED", f"{fault}: session reached focus", 30, must=True)
    headset = Headset()
    if fault == "audio-open":
        log.wait("audio reopen hung", "first open: input deadline reached", must=True)
        log.wait("recentred: yaw", "first open: player can aim again", must=True)
        headset.press(f"{RIGHT}/a/click", 500)
        log.wait("screen SongSelect", "first open: PLAY worked without sound", must=True)
    else:
        log.wait("audio route: device", "final close: live stream opened", must=True)
        log.wait("recentred: yaw", "final close: player can aim", must=True)
        pid = shell(f"pidof {PKG}")
        need(pid in tracks(mixer(out, "audio_exit.txt"), active_only=True), "final close: active game track")
    headset.say("deaf")
    log.mark()
    if close_task(headset, wait_hidden=True):
        check_exit(log, out, silent=True)
        lines = log.text(start)
        need(f"injected {fault} stall begins" in lines and f"injected {fault} stall ends" not in lines,
             f"{fault}: driver call still blocked at exit")
        need("XR exit timeout" in log.text(log.at), f"{fault}: silent XR runtime exercised")
    shell(f"am force-stop {PKG}")


def session_lost(log, out):
    """The runtime drops the session as a song begins: the game must save and
    leave without touching it again, and the next launch must work."""
    print("\n-- session lost in a song")
    shell(f"am force-stop {PKG}")
    shell("setprop debug.pulsefire.fail session-lost", check=True)
    log.mark()
    launch()
    log.wait(r"-> FOCUSED", "session-lost: session reached focus", 30, must=True)
    log.wait(r"recentred: yaw", "session-lost: player can aim", must=True)
    time.sleep(1)
    headset = Headset()
    headset.press(f"{RIGHT}/a/click", 500)
    log.wait(r"screen SongSelect", "session-lost: songs", must=True)
    log.mark()
    headset.press(f"{RIGHT}/a/click", 500)
    log.wait(r"injected session-lost failure", "session-lost: lost in the song", must=True)
    log.wait(r"run pause", "session-lost: run paused and saved")
    check_exit(log, out)
    shell("setprop debug.pulsefire.fail off", check=True)
    log.mark()
    launch()
    log.wait(r"-> FOCUSED", "session-lost: opened again", 60)


def faulty_runtime(log, out):
    """The runtime falters in a song without losing the session. A frame wait
    a second late (a compositor hitch) must leave the game drawing; one that
    fails is the runtime's fault, so the game saves, says so and leaves. The
    launch that comes next (`session_lost`) shows it can be opened again."""
    print("\n-- a faulty runtime in a song")
    shell(f"am force-stop {PKG}")
    headset = open_again(log, "faulty runtime")
    headset.press(f"{RIGHT}/a/click", 500)
    log.wait(r"screen SongSelect", "faulty runtime: songs", must=True)
    log.mark()
    headset.press(f"{RIGHT}/a/click", 500)
    log.wait(r"run start kind=song", "faulty runtime: song started", must=True)
    song = log.at
    shoot(headset, 2)
    pid = shell(f"pidof {PKG}")
    headset.say("fault wait 1000")
    log.wait(r"injected wait frame stall", "hitch: a frame wait came a second late", must=True)
    drawn = headset.stats()["counts"].get("frames", 0)
    time.sleep(2)
    now = headset.stats()["counts"].get("frames", 0)
    need(now > drawn, f"hitch: frames drawn after it ({now - drawn} in 2 s)")
    need(shell(f"pidof {PKG}") == pid and "fatal:" not in log.text(song), "hitch: the game plays on")
    need("run pause" in log.text(song), "hitch: the song waits, so nothing unseen is judged")
    log.mark()
    headset.say("fault wait fail")
    log.wait(r"fatal: wait frame: ", "failed wait: the runtime's failure is said")
    if not log.wait(r"pulsefire exited", "failed wait: left"):
        dump_stacks(out / "failed-wait.stacks")
    need("instance destroyed" in log.text(log.at), "failed wait: OpenXR instance destroyed")
    need("run pause" in log.text(song), "failed wait: run paused and saved")


def route_change(log, out):
    """The output device goes away mid-song (headphones pulled, Bluetooth
    dropped). The run must pause, the stream open again on a worker, and
    RESUME play on with sound, without the game leaving."""
    print("\n-- audio device change in a song")
    shell(f"am force-stop {PKG}")
    shell("setprop debug.pulsefire.fail audio-route", check=True)
    headset = open_again(log, "route change")
    headset.press(f"{RIGHT}/a/click", 500)
    log.wait(r"screen SongSelect", "route change: songs", must=True)
    log.mark()
    headset.press(f"{RIGHT}/a/click", 500)
    log.wait(r"run start kind=song", "route change: song started", must=True)
    song = log.at
    pid = shell(f"pidof {PKG}")
    shoot(headset, 2)
    after_stall(log, headset, song)
    # The game takes the device away after 3 s of unbroken play.
    log.wait(r"injected audio-route failure", "route change: the device went mid-song", 15, must=True)
    # Look on from the loss only: an emulator stall before it also pauses.
    log.at = lost = log.path.read_bytes().index(b"injected audio-route failure", log.at)
    log.wait(r"audio stream disconnected; reopening on a worker", "route change: seen as a disconnect, not a stall")
    log.wait(r"run pause", "route change: run paused")
    log.wait(headset_log.RE["reopen"], "route change: reopen worker finished")
    log.wait(r"audio route: device \d+ type \d+ -> ", "route change: the new device's route looked up")
    resume(log, headset, "route change")
    after_stall(log, headset, lost)
    errors = return_errors(log.text(lost).splitlines(), mixer(out, "audio_route.txt"), pid)
    need(not errors, "route change: " + ("; ".join(errors) or "48 kHz stereo track active after RESUME"))
    text = log.text(song)
    need(shell(f"pidof {PKG}") == pid and "fatal:" not in text and "pulsefire exited" not in text,
         "route change: the game plays on")
    need("audio recovery exhausted" not in text, "route change: sound came back")
    shell("setprop debug.pulsefire.fail off", check=True)
    shell(f"am force-stop {PKG}")


def runtime_lost(log, out, headset, what, code, why):
    """The runtime goes away under the game. It cannot draw another frame,
    but it must stop, save and leave, not crash, hang or wait for a session
    that will never come back."""
    log.mark()
    headset.say(f"lose {what}")
    if code:
        log.wait(code, f"{why}: noticed at the next call")
    if not log.wait(r"pulsefire exited", f"{why}: left cleanly"):
        dump_stacks(out / f"lost-{what}.stacks")
    text = log.text(log.at)
    need("instance destroyed" in text, f"{why}: OpenXR instance destroyed")
    need("fatal:" not in text, f"{why}: not taken for a fault of the game's")


def open_again(log, why):
    """Launch after an exit. The process may be the same one."""
    log.mark()
    launch()
    log.wait(r"-> FOCUSED", f"{why}: in focus", 60, must=True)
    log.wait(r"profile /data/\S+/files/profile.txt: Loaded", f"{why}: profile read", must=True)
    log.wait(r"recentred: yaw", f"{why}: recentred")
    time.sleep(1)
    return Headset()


def daily_saved():
    """False only for a profile that is there without a DAILY."""
    text = shell(f"run-as {PKG} cat files/profile.txt", check=True)
    if not need(text.startswith("pulsefire-profile"), "profile on disk readable"):
        raise Stop("no profile on disk")
    return re.search(r"^daily ", text, re.M) is not None


def runtime_gone(log, out):
    """The same from the runtime's side: the session in a menu as a drawn
    frame ends, the instance in a song at whichever call comes next, and a
    loss with notice."""
    print("\n-- the runtime goes away")
    # With a save still owed: the title draws today's DAILY into the profile,
    # and only leaving the game writes it.
    shell(f"am force-stop {PKG}")
    shell(f"run-as {PKG} sed -i /^daily/d files/profile.txt", check=True)
    headset = open_again(log, "with a save owed")
    need(not daily_saved(), "before a lost session: the new DAILY is not on disk")
    # Lost as a drawn frame ends, the way a real runtime most often says it:
    # the game has submitted GPU work for the image it must now let go of.
    runtime_lost(log, out, headset, "late", r"end frame: the XrSession was lost", "session lost in a menu")
    need(daily_saved(), "session lost in a menu: the owed save was written")
    headset = open_again(log, "after a lost session")
    headset.press(f"{RIGHT}/a/click", 500)
    log.wait(r"screen SongSelect", "before a lost instance: songs", must=True)
    log.mark()
    headset.press(f"{RIGHT}/a/click", 500)
    log.wait(r"run start kind=song", "before a lost instance: song started", must=True)
    song = log.at
    shoot(headset, 2)
    runtime_lost(log, out, headset, "instance", r"XrInstance was lost", "instance lost in a song")
    # The emulator's audio can fail just before the loss, and the run is then
    # paused and saved already. Any other earlier pause proves nothing.
    need("run pause" in log.text(log.at) or stalled(log.text(song)), "instance lost in a song: run paused and saved")
    runtime_lost(log, out, open_again(log, "after a lost instance"), "soon", None, "loss announced")
    return open_again(log, "after an announced loss")


def closed_how(text):
    """"left" by itself, "killed" by Android with its task, or None: neither yet."""
    left = text.find("pulsefire exited")
    kill = re.search(r"Killing \d+:" + re.escape(PKG) + r"/.*remove task", text)
    if left >= 0 and not (kill and kill.start() < left):
        return "left"
    return "killed" if kill else None


def closed_mid_draw(log, out, headset):
    """The system takes the game's task away while a drawn frame of a song is
    still inside xrEndFrame, with no hidden frame first. Android's close waits
    on the game's thread; the game must still pause, save, tear down in order
    and leave, not crash, hang or be killed first."""
    print("\n-- closed in the middle of a drawn frame")
    headset.press(f"{RIGHT}/a/click", 500)
    log.wait(r"screen SongSelect", "mid-draw: songs", must=True)
    log.mark()
    headset.press(f"{RIGHT}/a/click", 500)
    log.wait(r"run start kind=song", "mid-draw: song started", must=True)
    song = log.at
    shoot(headset, 2)
    after_stall(log, headset, song)
    log.mark()
    # Long enough for adb to remove the task while the frame is still held, and
    # short enough for Android: it stops waiting for the pause 0.5 s after the
    # close and kills the process at 1.0 s (seen in logcat), whatever it does.
    headset.say("fault end 700")
    log.wait(r"injected end frame stall", "mid-draw: a drawn frame held by the runtime", must=True)
    if not close_task(headset, hide=False):
        return
    need(headset.stats()["holding"], "mid-draw: the close came while the frame was held")
    end = time.time() + 15
    while not (gone := closed_how(log.text(log.at))) and time.time() < end:
        time.sleep(0.1)
    if not need(gone, "mid-draw: the game left, or Android ended it"):
        dump_stacks(out / "mid-draw.stacks")
    text = log.text(log.at)
    over = text.find("end frame stall over")
    if gone == "killed":
        # On a slow runner the teardown can lose that race. What must not be
        # lost is the run, checked below.
        print("note    mid-draw: Android killed the game during its teardown")
        need(over >= 0, "mid-draw: the held frame ended before the kill")
    else:
        need(0 <= over < text.find("pulsefire exited"), "mid-draw: the held frame ended before the game left")
        need("instance destroyed" in text, "mid-draw: OpenXR instance destroyed")
    need("fatal:" not in text, "mid-draw: not taken for a fault")
    need("run pause" in text, "mid-draw: run paused and saved")


# A translucent activity of the system's own: the game below is paused, not
# stopped, and its window stays in sight.
PANEL = "android.settings.panel.action.VOLUME"


def top_activity(dump):
    """The resumed activity in `dumpsys activity activities`, or None."""
    m = re.search(r"topResumedActivity=ActivityRecord\{\S+ \S+ (\S+)", dump)
    return m[1] if m else None


def overlaid(log, headset):
    """A system panel opens over a song (Android onPause with no XR STOPPING,
    as a transparent activity on top). The runtime keeps the session in
    focus, so only the activity says the player looks away: the run must
    pause, no press may reach the game, and it must stay paused once the
    panel goes until RESUME is pressed."""
    log.mark()
    under = log.at
    r = shell(f"am start -W -a {PANEL}")
    top = top_activity(shell("dumpsys activity activities"))
    if not need("Status: ok" in r and top and not top.startswith(PKG), f"panel over the game: {top}"):
        return
    log.wait(r"run pause", "panel over the game: run paused")
    # RESUME is the pause screen's first button: a press that got through
    # would resume the run under the panel.
    headset.press(f"{RIGHT}/a/click", 500)
    time.sleep(1)
    text = log.text(under)
    need("run resume" not in text, "panel over the game: presses do not reach it")
    need(not re.search(r"session \w+ -> (VISIBLE|SYNCHRONIZED|STOPPING)", text), "panel over the game: XR session left alone")
    log.mark()
    shell("input keyevent BACK")
    time.sleep(1)
    top = top_activity(shell("dumpsys activity activities"))
    need(top and top.startswith(PKG), f"panel gone: the game on top ({top})")
    need("run resume" not in log.text(log.at), "panel gone: still paused")
    resume(log, headset, "panel gone")


def install_runtime():
    """A runtime manifest where the loader looks for one that ships with the
    device. A bare file name is found among the app's own libraries."""
    manifest = '{"file_format_version": "1.0.0", "runtime": {"name": "stub", "library_path": "libstubxr.so"}}'
    print(shell(
        "ls -d /product /odm /oem /vendor /system; mount -t tmpfs tmpfs /oem && chmod 755 /oem && mkdir -p /oem/etc/openxr/1 && "
        f"echo '{manifest}' | tee /oem/etc/openxr/1/active_runtime.x86_64.json /oem/etc/openxr/1/active_runtime.json && "
        "chcon -R u:object_r:system_file:s0 /oem; ls -laRZ /oem"))


def write_profile():
    """A player past the first launch and a first song, so that A on the title
    means PLAY, on Normal."""
    shell(f"run-as {PKG} sh -c 'mkdir -p files && printf \"pulsefire-profile 1\\nset recentre_on_start 1\\ntutorial 1\\ncalibrated 1\\nbest ember-relay normal 0 900 8000 B 0 0 1 1\\n\" > files/profile.txt'")


def tracks(dump, active_only=False):
    """AudioFlinger playback rows start with optional type, Id, Active, Client PID."""
    rows = re.findall(r"^[ \t]*(?:\S[ \t]+)?\d+[ \t]+(yes|no)[ \t]+(\d+)\b", dump, re.M)
    return {pid for active, pid in rows if not active_only or active == "yes"}


def mixer(out, name):
    dump = shell("dumpsys media.audio_flinger", check=True)
    (out / name).write_text(dump)
    return dump


def return_errors(lines, dump, pid):
    # The worker logs its duration even on failure. A later retry must
    # not hide an error, nor may an idle track count as playback.
    audio = headset_log.Log(lines)
    errors = list(audio.audio_failures)
    if not any(fields[:2] == ("48000", "2") for fields in audio.hits["opened"]):
        errors.append("no fresh 48 kHz stereo stream")
    if pid not in tracks(dump, active_only=True):
        errors.append("game's track inactive or missing after RESUME")
    return errors


def self_test():
    tag = "12-19 09:00:00.000  123  456 I pulsefire: "
    opened = tag + "AAudio: rate 48000 ch 2 fmt PCM_Float sharing Shared perf LowLatency burst 192 buffer 384/768"
    took = tag + "audio reopen took 30.0 ms"
    active = " F  17  yes  123  4"
    idle = "    17   no  123  4"
    assert tracks(idle) == {"123"}  # Still a leak while Home.
    assert not return_errors([opened, took], active, "123")
    assert return_errors([opened, took], idle + "\n 18 yes 1234 4", "123")
    assert return_errors([took], active, "123")
    # AAudio can report the format before request_start fails. Even a
    # successful retry and active mixer track must leave this failure visible.
    failure = "audio reopen failed: AAudio start: Error"
    lines = [opened, tag + failure, took, opened, took, tag + "run resume"]
    assert return_errors(lines, active, "123") == [failure]
    from unittest.mock import Mock, patch

    log = Mock(at=0)
    state = tag + "audio state Started Shared xruns 0 grows 0 epoch 1 device-mixer "
    clean = state + "0fr peak 0fr buffer 192"
    with patch(__name__ + ".failures", []) as failed, patch("builtins.print"):
        for lines, ok in [
            ([clean], True),
            ([opened], False),
            ([state + "0fr buffer 192"], False),
            ([state + "-96fr peak 96fr", clean], False),
            ([clean, state + "0fr peak 96fr", clean], False),
            ([state + "-96fr peak ", clean], False),
            ([tag + "audio closing epoch 2 device-mixer 0fr peak 96fr", clean], False),
        ]:
            failed.clear()
            log.text.return_value = "\n".join(lines)
            report(log)
            assert (not failed) == ok, (lines, failed)
    log.text.return_value = "instance destroyed"
    out = pathlib.Path("out")
    with patch(__name__ + ".dump_stacks") as dump, patch(__name__ + ".need") as check:
        check_exit(log, out)
        check.assert_called_once_with(True, "closed: OpenXR instance destroyed")
        dump.assert_not_called()
        log.wait.return_value = None
        check_exit(log, out)
        dump.assert_called_once_with(out / "close.stacks")
        check_exit(log, out, silent=True)
        dump.assert_called_with(out / "silent-close.stacks")
    stall, pause, again = tag + "app: " + STALLED[0] + " 1.5 s after start", tag + "app: run pause", tag + "app: run resume"
    assert stalled("\n".join([stall, pause, tag + "perf"]))
    assert stalled("\n".join([tag + "xr_app: no picture for over 500 ms mid-song: pausing", pause]))
    assert not stalled("\n".join([stall, pause, again]))
    assert not stalled(pause) and not stalled(stall)
    kill, left = f"I ActivityManager: Killing 3066:{PKG}/u0a141 (adj 905): remove task", tag + "pulsefire exited"
    assert [closed_how(t) for t in (pause, kill, left, left + "\n" + kill, kill + "\n" + left)] == [None, "killed", "left", "left", "killed"]
    # A close in sight of the player leaves the runtime's state alone.
    headset = Mock()
    with patch(__name__ + ".shell", return_value="  * Task{1 #42 A=uk.home.pulsefire}") as sh, patch(__name__ + ".need", return_value=True):
        assert close_task(headset, hide=False)[1] == "42"
        headset.say.assert_not_called()
        sh.assert_called_with("am stack remove 42")
        close_task(headset)
        headset.say.assert_called_once_with("hide")
        headset.stats.side_effect = [{"counts": {"frames": n}} for n in (7, 8, 9)]
        with patch(__name__ + ".time.sleep") as sleep:
            assert close_task(headset, wait_hidden=True)
            sleep.assert_called_once_with(0.05)
        assert headset.stats.call_count == 3
    rows = ("  ResumedActivity: ActivityRecord{1 u0 uk.home.pulsefire/android.app.NativeActivity t5}\n"
            "  topResumedActivity=ActivityRecord{2f u0 com.android.settings/.panel.SettingsPanelActivity t6}")
    assert top_activity(rows) == "com.android.settings/.panel.SettingsPanelActivity"
    assert top_activity("mResumedActivity: none") is None
    print("android_emulator.py: ok")


def shoot(headset, secs):
    """Both triggers in turn, at nothing in particular."""
    end = time.time() + secs
    hands = (LEFT, RIGHT)
    n = 0
    while time.time() < end:
        headset.press(f"{hands[n % 2]}/trigger/value", 60)
        time.sleep(0.15)
        n += 1


def resume(log, headset, why):
    """RESUME is the pause screen's first button."""
    time.sleep(0.5)
    log.mark()
    headset.press(f"{RIGHT}/a/click")
    log.wait(r"run resume", f"{why}: run resumed")
    time.sleep(3)


# The sound never started, or the picture stood still (a screenshot here can take a
# second, and the game pauses a song after 0.5 s without a picture).
STALLED = ("audio never anchored", "mid-song: pausing")


def stalled(text):
    """Whether the run stands paused because the emulator's audio or picture stopped. The
    game is right to pause; any other pause is left for the checks to find."""
    paused = text.rfind("app: run pause")
    if paused < 0 or text.rfind("app: run resume") > paused:
        return False
    before = text[:paused].rstrip().splitlines()[-4:]
    return any(s in line for line in before for s in STALLED)


def after_stall(log, headset, start):
    """Back into a run that the emulator's slowness paused, so that what comes
    next meets a run that plays."""
    if stalled(log.text(start)):
        print("note    the emulator stalled and paused the run")
        resume(log, headset, "emulator stall")


def begin_session(log):
    """From the launch to a title that can be aimed at."""
    log.wait(r"runtime Pulsefire stub", "the loader opened the runtime", 20, must=True)
    headset = Headset()
    log.wait(r"session READY -> SYNCHRONIZED", "session begun", 30, must=True)
    log.wait(r"-> FOCUSED", "session in focus after its first frame", 30, must=True)
    return headset


def play_release(apk, out, log):
    """What only the release build can get wrong: it may not be debugged,
    must ignore the fault switch, and has to keep a debug build's save."""
    print("\n-- the release build over the debug one")
    shell(f"am force-stop {PKG}")
    write_profile()
    need("Success" in adb("install", "-r", apk, timeout=180), "installed over the debug build")
    need("not debuggable" in shell(f"run-as {PKG} id"), "not debuggable")
    # The debug build loses its session in the first song with this set.
    shell("setprop debug.pulsefire.fail session-lost", check=True)
    log.mark()
    start = log.at
    launch()
    headset = begin_session(log)
    log.wait(r"profile /data/\S+/files/profile.txt: Loaded", "the debug build's save read")
    log.wait(r"AAudio: rate 48000 ch 2", "AAudio stream open")
    log.wait(r"recentred: yaw", "recentred on the player", must=True)
    time.sleep(1)
    headset.picture(out, "release-1-title")

    print("\n-- a song")
    headset.press(f"{RIGHT}/a/click", 500)
    log.wait(r"screen SongSelect", "songs", must=True)
    log.mark()
    song = log.at
    headset.press(f"{RIGHT}/a/click", 500)
    log.wait(r"run start kind=song", "song started", must=True)
    shoot(headset, 6)
    headset.picture(out, "release-2-song")
    pid = shell(f"pidof {PKG}")
    need(pid in tracks(mixer(out, "audio_flinger.txt"), active_only=True), "the game's track is active")
    after_stall(log, headset, song)
    need("injected" not in log.text(start), "the fault switch does nothing")

    print("\n-- paused, and closed by the system")
    log.mark()
    headset.press(f"{LEFT}/menu/click", 500)
    log.wait(r"run pause", "menu button: run paused")
    resume(log, headset, "menu button")
    s = headset.stats()
    (out / "stats.json").write_text(json.dumps(s, indent=2))
    need(not s["misuse"], "every OpenXR call allowed by the specification")
    log.mark()
    if close_task(headset):
        check_exit(log, out)
    open_again(log, "opened again").picture(out, "release-3-again")
    # As root: run-as is closed for this build.
    saved = shell(f"cat /data/data/{PKG}/files/profile.txt")
    (out / "profile.txt").write_text(saved)
    need(re.search(r"^best ember-relay normal 0+ 900 8000 B", saved, re.M), "the save is still there")


def main(apk, out, play):
    """Plays `play` with the log followed and a limit on its time."""
    out.mkdir(parents=True, exist_ok=True)
    signal.signal(signal.SIGALRM, too_long)
    signal.alarm(LIMIT)
    adb("root")
    time.sleep(1)
    adb("wait-for-device")
    adb("logcat", "-c")
    log = Log(out / "logcat.txt")
    try:
        play(apk, out, log)
    except (Stop, OSError, subprocess.TimeoutExpired) as e:
        need(False, f"played to the end: {e!r}")
        dump_stacks(out / "stuck.txt", activities=True)
    finally:
        signal.alarm(0)
        shell("setprop debug.pulsefire.fail off")
        shell(f"am force-stop {PKG}")
        time.sleep(0.5)
        log.proc.terminate()
        report(log)
    print("\n" + (f"{len(failures)} FAILED: " + "; ".join(failures) if failures else "all passed"))
    sys.exit(bool(failures))


def report(log):
    text = log.text()
    bad = [l for l in text.splitlines() if CRASH.search(l)]
    need(not bad, "no crash, panic, ANR or misuse in the log")
    # Judging takes AAudio's frame count and the mixer's for the same number.
    readings = [m for line in text.splitlines() if (tag := headset_log.TAG.search(line))
                and (m := headset_log.DEVICE_GAP.search(tag[1]))]
    worst = max((max(abs(int(m[1])), int(m[2] or 0)) for m in readings), default=None)
    # A cut line can still prove a fault. Require peak coverage for a pass.
    need(worst == 0 and any(m[2] for m in readings),
         f"AAudio and the mixer count the same frames ({len(readings)} readings, peak gap {worst})")
    print("\n".join(bad[:60]))
    print("\n-- the game's log")
    for l in text.splitlines():
        if re.search(r" (pulsefire|stubxr|AndroidRuntime|libc|DEBUG) *:|OpenXR-Loader: Error", l) and "spurious JVM" not in l:
            print(l[:260])


def play_debug(apk, out, log):
    """Everything, on the build with the fault switch."""
    need("Success" in adb("install", "-r", apk, timeout=180), "installed")
    (out / "vulkan.json").write_text(shell("cmd gpu vkjson"))

    print("\n-- no OpenXR runtime on the device")
    log.mark()
    launch()
    log.wait(r"fatal: .*runtime", "says that there is no runtime")
    log.wait(r"pulsefire exited", "leaves")
    shell(f"am force-stop {PKG}")

    print("\n-- launch")
    install_runtime()
    write_profile()
    log.mark()
    launch()
    headset = begin_session(log)
    log.wait(r"blend mode OPAQUE of", "opaque chosen over passthrough")
    log.wait(r"profile /data/\S+/files/profile.txt: Loaded", "profile read from the app's own files")
    log.wait(r"AAudio: rate 48000 ch 2", "AAudio stream open")
    log.wait(r"audio route: device \d+ type \d+ -> ", "audio route found through JNI")
    log.wait(r"display refresh changed \d+ -> 90 Hz", "90 Hz asked for and given")
    log.wait(r"thread \d+ renderer main: SUCCESS", "thread roles set")
    log.wait(r"haptic pcm rate L 2000 R 2000 Hz", "haptic rate of the controllers")
    log.wait(r"recentred: yaw", "recentred on the player")
    time.sleep(1)
    headset.picture(out, "1-title")

    print("\n-- a song")
    headset.press(f"{RIGHT}/a/click")
    time.sleep(1.5)
    headset.picture(out, "2-songs")
    log.mark()
    song = log.at
    headset.press(f"{RIGHT}/a/click")
    log.wait(r"run start kind=song", "song started", must=True)
    shoot(headset, 8)
    headset.picture(out, "3-song")
    s = headset.stats()
    need(s["counts"].get("pulls", 0) >= 10, f"trigger pulls read ({s['counts'].get('pulls')})")
    need(s["counts"].get("pcm", 0) + s["counts"].get("buzzes", 0) > 0, "shots felt")
    playing = mixer(out, "audio_flinger.txt")
    need(shell(f"pidof {PKG}") in tracks(playing, active_only=True), "the game's track is active")

    print("\n-- interruptions")
    after_stall(log, headset, song)
    log.mark()
    headset.press(f"{LEFT}/menu/click")
    log.wait(r"run pause", "menu button: run paused")
    time.sleep(0.5)
    headset.picture(out, "4-paused")
    resume(log, headset, "menu button")

    log.mark()
    headset.say("menu open")
    log.wait(r"run pause", "system menu: run paused")
    headset.say("menu close")
    resume(log, headset, "system menu")

    log.mark()
    headset.say("worn 0")
    log.wait(r"run pause", "headset off: run paused")
    headset.say("worn 1")
    resume(log, headset, "headset off")

    log.mark()
    headset.say("head off")
    log.wait(r"run pause", "cameras covered: run paused")
    # Then no pose at all: the loop must go on with empty frames, and draw
    # nothing from views that have no valid pose (the stub flags that).
    headset.say("head lost")
    ended = headset.stats()["counts"].get("frames", 0)
    time.sleep(1)
    s = headset.stats()
    need(s["counts"].get("frames", 0) > ended and shell(f"pidof {PKG}"),
         f"head lost: frames still end ({s['counts'].get('frames', 0) - ended} in 1 s)")
    need(not any("without a valid pose" in m for m in s["misuse"]), "head lost: nothing drawn from it")
    headset.say("head on")
    resume(log, headset, "cameras covered")

    log.mark()
    # Only a hand that fired in the last 15 s pauses the run. The shots
    # above are nearly that old by now. Held for longer than the software
    # GPU takes to draw a frame, or the press falls between two of them.
    headset.press(f"{RIGHT}/trigger/value", 700)
    time.sleep(0.3)
    headset.say("right off")
    log.wait(r"run pause", "controller lost: run paused")
    headset.say("right on")
    resume(log, headset, "controller lost")

    overlaid(log, headset)

    log.mark()
    shell("input keyevent BACK")
    pid = shell(f"pidof {PKG}")
    time.sleep(1)
    need(pid and "pulsefire exited" not in log.text(log.at), "Android's back key does not end the game")

    log.mark()
    shell("input keyevent HOME")
    headset.say("stop")
    log.wait(r"-> IDLE", "Home: session ended")
    log.wait(r"run pause", "Home: run paused")
    time.sleep(2)
    need(shell(f"pidof {PKG}") == pid, "Home: still in memory")
    log.wait(r"audio closed while the session is stopped", "Home: audio stream closed")
    need(pid not in tracks(mixer(out, "audio_home.txt")), "Home: no audio track of the game's left")
    log.mark()
    returning = log.at  # resume() marks again before pressing A.
    launch()
    headset.say("ready")
    log.wait(r"-> FOCUSED", "back from Home: in focus")
    log.wait(headset_log.RE["reopen"], "back from Home: reopen worker finished")
    resume(log, headset, "Home")
    resumed = mixer(out, "audio_resumed.txt")
    errors = return_errors(log.text(returning).splitlines(), resumed, pid)
    need(not errors, "back from Home: " + ("; ".join(errors) or "48 kHz stereo track active after RESUME"))

    # The runtime's event queue ran over, and STOPPING was in it.
    log.mark()
    returning = log.at
    headset.say("stop unseen")
    log.wait(r"lost \d+ XR events", "lost events: noticed")
    log.wait(r"session ended: its STOPPING event was lost", "lost events: session ended without being told", must=True)
    log.wait(r"-> IDLE", "lost events: the runtime took it")
    need("run pause" in log.text(returning), "lost events: run paused")
    log.wait(r"audio closed while the session is stopped", "lost events: audio stream closed")
    log.mark()
    headset.say("ready")
    log.wait(r"-> FOCUSED", "lost events: in focus again")
    log.wait(headset_log.RE["reopen"], "lost events: reopen worker finished")
    resume(log, headset, "lost events")

    # Lost events again, but the session was only hidden: the game's try to
    # end it is refused, and must change nothing.
    log.mark()
    headset.say("hide unseen")
    log.wait(r"the session goes on: session end", "hidden, events lost: the runtime refuses the end")
    headset.say("show")
    log.wait(r"-> FOCUSED", "hidden, events lost: in focus again")
    resume(log, headset, "hidden, events lost")

    log.mark()
    headset.say("head 0.5 1.6 0.2 40 0")
    headset.say("recentre")
    log.wait(r"reference space LOCAL changes", "recentred by the system")

    print("\n-- to the results")
    # Nobody shoots: the life bar runs out. The arena stays put under a
    # run and turns to the player once it is over.
    ended = log.wait(r"run end cleared=\d", "run ended", 90)
    m = log.wait(r"recentred: yaw (-?[\d.]+) deg", "the arena moves after the run")
    need(m and ended and ended.start() < m.start(), "the arena stays put during the run")
    need(m and abs(float(m[1]) - 40) < 2, "the arena faces the player again")
    log.wait(r"profile saved", "profile saved")
    time.sleep(2)
    headset.picture(out, "5-results")
    saved = shell(f"run-as {PKG} cat files/profile.txt")
    (out / "profile.txt").write_text(saved)
    need(re.search(r"^best glasswork normal ", saved, re.M), "the run is in the profile")

    s = headset.stats()
    (out / "stats.json").write_text(json.dumps(s, indent=2))
    print(json.dumps(s))
    need(not s["misuse"], "every OpenXR call allowed by the specification")

    print("\n-- closed by the system, and opened again")
    log.mark()
    if close_task(headset):
        check_exit(log, out)
    log.mark()
    launch()
    log.wait(r"-> FOCUSED", "opened again: in focus", 60)
    log.wait(r"profile /data/\S+/files/profile.txt: Loaded", "opened again: profile read")
    time.sleep(1)
    headset = Headset()
    headset.picture(out, "6-again")

    # A runtime that never ends the session must not hang the app.
    headset.say("deaf")
    log.mark()
    # Isolate the missing STOPPING event from a slow last draw. Android's
    # task-removal deadline includes both. closed_mid_draw races the draw.
    if close_task(headset, wait_hidden=True):
        check_exit(log, out, silent=True)
    try:
        for fault in ("audio-open", "audio-close"):
            audio_stall(log, out, fault)
        faulty_runtime(log, out)
        session_lost(log, out)
        route_change(log, out)
        closed_mid_draw(log, out, runtime_gone(log, out))
    finally:
        shell("setprop debug.pulsefire.fail off", check=True)
        shell(f"am force-stop {PKG}")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
        sys.exit()
    args = sys.argv[1:]
    play = play_debug
    if args[:1] == ["--release"]:
        args, play = args[1:], play_release
    if len(args) != 2:
        sys.exit(__doc__)
    main(args[0], pathlib.Path(args[1]), play)
