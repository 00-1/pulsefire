#!/usr/bin/env python3
"""Cycles a pixel costs, from the machine code tools/adreno_cost.sh prints.

    tools/adreno_paths.py out/adreno.txt

One line per pixel shader, in the order the game builds its pipelines:
arithmetic along the cheapest and the dearest way through its branches, and
the same with the waits between. A 16-bit operation counts half.
"""

import re
import sys

# Renderer::new builds them in the order of PASSES (render.rs). Flat tiles
# share the solid meshes' shader, which the driver compiles once.
NAMES = ["solid", "sky, clouds", "sky, aurora", "glow", "land"]


def shaders(lines):
    """The instructions of each pixel shader."""
    code = None
    for line in lines:
        line = line.replace("MESA: info: ", "").strip()
        if line.startswith("Native code"):
            code = [] if "FRAG" in line else None
        elif code is not None and line and not line.startswith((";", "@", "SIMD")):
            code.append(line)
            if re.search(r"(^|\))end$", line):
                yield code
                code = None


def cost(line):
    """(waits, arithmetic) of one instruction."""
    times = re.search(r"\(rpt(\d)\)", line)
    times = 1 + int(times[1]) if times else 1
    wait = re.search(r"\(nop(\d)\)", line)
    op = re.sub(r"\([a-z]+\d*\)", "", line).strip()
    if op.startswith("nop"):
        return times, 0
    return int(wait[1]) if wait else 0, times * (0.5 if re.match(r"\S+ h[rc]", op) else 1)


def ways(code):
    """Cheapest and dearest (arithmetic, waits) from start to end."""
    labels = {line[:-1]: at for at, line in enumerate(code) if re.match(r"l\d+:$", line)}
    best = [None] * (len(code) + 1)
    # The code only jumps ahead, so every target is known before its jump.
    for at in reversed(range(len(code))):
        line = code[at]
        wait, work = cost(line) if line[:-1] not in labels else (0, 0)
        if re.search(r"(^|\))end$", line):
            best[at] = ((work, wait), (work, wait))
            continue
        after = [best[labels[name]] for name in re.findall(r"#(l\d+)", line)]
        if "jump" not in line:
            after.append(best[at + 1])
        low = min((a[0] for a in after), key=sum)
        high = max((a[1] for a in after), key=sum)
        best[at] = ((low[0] + work, low[1] + wait), (high[0] + work, high[1] + wait))
    return best[0]


def main():
    found = [ways(code) for code in shaders(open(sys.argv[1]))]
    if len(found) != len(NAMES):
        sys.exit(f"{len(found)} pixel shaders, {len(NAMES)} expected: is NAMES still the order of PASSES?")
    print(f"{'':12} {'arithmetic':>13} {'with waits':>13}")
    for name, (low, high) in zip(NAMES, found):
        print(f"{name:12} {low[0]:6.0f}..{high[0]:<5.0f} {sum(low):6.0f}..{sum(high):<5.0f}")


main()
