#!/usr/bin/env python3
"""How long the controllers' motors take, from a phone recording.

    adb shell setprop debug.pulsefire.haptics sync     (then restart the game)
    Headset on, sound on its speakers. Lay one controller on a hard table, the
    phone next to it. Record a WAV while SETTINGS > AUDIO > CALIBRATE clicks
    through its 24 clicks. Do not tap along.
    tools/haptic_sync.py recording.wav
    tools/haptic_sync.py --self-test                   (CI)

Every click comes with a 20 ms pulse at 170 Hz, sent as the pulses on the beat
are: early enough to be felt 5 ms before the sound if `MOTOR_MS` in
crates/core/src/knobs.rs is right. The tool prints the gap it finds and the
`MOTOR_MS` that would be, good to about 1.5 ms. An error in the headset's own
estimate of when sound is heard counts as motor time too.
"""
import array
import cmath
import math
import pathlib
import random
import re
import statistics
import sys
import wave

ROOT = pathlib.Path(__file__).resolve().parent.parent
# (carrier Hz, decay seconds) of haptics::sample for 20 ms, and of the
# metronome's click and its accent (synth.rs).
MOTOR = (170.0, 0.020 / 3)
CLICKS = ((1000.0, 0.012), (1500.0, 0.012))
PERIOD = 0.6
# A motor further than this from its click belongs to something else.
REACH = 0.15


def constants():
    source = (ROOT / "crates/quest/src/haptics.rs").read_text()
    early = int(re.search(r"const EARLY_NS: i64 = ([0-9_]+);", source)[1].replace("_", "")) / 1e6
    knobs = (ROOT / "crates/core/src/knobs.rs").read_text()
    return early, float(re.search(r'"MOTOR_MS".* default ([0-9.]+)', knobs)[1])


def match(x, rate, hz, tau):
    """How much the sound from each sample on looks like a burst of `hz` dying
    with `tau`: largest exactly where one starts, whatever its phase."""
    out = [0.0] * len(x)
    turn = cmath.exp(complex(-1.0 / (tau * rate), -2 * math.pi * hz / rate))
    acc = 0j
    for i in range(len(x) - 1, -1, -1):
        acc = acc * turn + x[i]
        out[i] = abs(acc)
    return out


def top(y, lo, hi):
    lo, hi = max(lo, 0), min(hi, len(y))
    return max(range(lo, hi), key=y.__getitem__) if lo < hi else None


def gaps(x, rate):
    """Milliseconds from each click to its pulse, and how many clicks."""
    click = [max(a, b) for a, b in zip(*(match(x, rate, *c) for c in CLICKS))]
    motor = match(x, rate, *MOTOR)
    half = int(PERIOD / 2 * rate)
    peaks = [top(click, i, i + half) for i in range(0, len(x), half)]
    loud = sorted(click[i] for i in peaks)[-8:]
    floor = 0.35 * statistics.median(loud)
    # The top of its neighbourhood, so that no click counts twice.
    clicks = [i for i in peaks if click[i] >= floor and top(click, i - half, i + half) == i]
    noise = statistics.median(motor)
    found = []
    reach = int(REACH * rate)
    for c in clicks:
        m = top(motor, c - reach, c + reach)
        if m is not None and motor[m] > 5 * noise:
            found.append((m - c) / rate * 1000)
    return found, len(clicks)


def read(path):
    with wave.open(str(path), "rb") as w:
        if w.getsampwidth() != 2:
            sys.exit("need a 16-bit WAV (ffmpeg -i recording.m4a -ac 1 -c:a pcm_s16le recording.wav)")
        data = array.array("h", w.readframes(w.getnframes()))
        if sys.byteorder == "big":
            data.byteswap()
        return [s / 32768 for s in data[:: w.getnchannels()]], w.getframerate()


def report(found, clicks):
    early, motor = constants()
    if len(found) < 8:
        return (
            f"{clicks} clicks, {len(found)} with a pulse: too few to judge. Controller on a hard table, phone closer to it? "
            "Only a controller that takes PCM gets pulses: logcat must say 'haptic sync: pulses left true right true' (pick it up once)."
        ), None
    mid = statistics.median(found)
    # One bumped table should not count as jitter.
    kept = [g for g in found if abs(g - mid) < 40]
    gap, spread = statistics.mean(kept), statistics.stdev(kept)
    took = early + motor + gap
    lines = [
        f"{clicks} clicks, {len(found)} with a pulse",
        f"pulse {abs(gap):.1f} ms {'after' if gap > 0 else 'before'} the click (wanted {early:.0f} before), spread {spread:.1f} ms",
        f"the motor takes {took:.1f} ms: MOTOR_MS = {max(round(took), 0)} (now {motor:.0f} ms)",
    ]
    if spread > 10:
        lines.append("the spread is too wide for pulses on the beat to gain much")
    return "\n".join(lines), took


def self_test():
    early, motor = constants()
    rng = random.Random(5)
    rate = 16_000
    for took, jitter in ((10.0, 0.0), (32.0, 3.0), (3.0, 1.0)):
        x = [rng.gauss(0, 0.004) + 0.01 * math.sin(2 * math.pi * 50 * i / rate) for i in range(rate * 17)]
        real = []
        for k in range(24):
            at = 1.5 + k * PERIOD
            late = took + rng.gauss(0, jitter) if jitter else took
            real.append(late)
            for start, hz, tau, gain in (
                (at, 1500.0 if k % 4 == 0 else 1000.0, 0.012, 0.3),
                (at + (late - early - motor) / 1000, 170.0, 0.020 / 3, 0.15),
            ):
                first = math.ceil(start * rate)
                for i in range(first, first + int(0.06 * rate)):
                    t = i / rate - start
                    if hz != 170.0 or t < 0.020:
                        x[i] += gain * math.exp(-t / tau) * math.cos(2 * math.pi * hz * t + 0.7)
        found, clicks = gaps(x, rate)
        text, got = report(found, clicks)
        assert clicks == len(found) == 24, text
        assert abs(got - statistics.mean(real)) < 1.5, f"{text}\nset {statistics.mean(real):.2f}"
    assert gaps([rng.gauss(0, 0.01) for _ in range(rate * 5)], rate)[0].__len__() < 8
    haptics = (ROOT / "crates/quest/src/haptics.rs").read_text()
    assert "13..=30 => 170.0" in haptics and "const MS: u32 = 20;" in (ROOT / "crates/quest/src/app/haptic_sync.rs").read_text()
    print("ok")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    if sys.argv[1] == "--self-test":
        self_test()
    else:
        print(report(*gaps(*read(sys.argv[1])))[0])
