#!/usr/bin/env python3
"""Draw the app icon and the Quest loading splash (needs Pillow).

A Pulse target as the game draws it: faceted white shell, closing ring split
cyan (left hand) / amber (right hand) with the hand notches. Original art;
re-run after changing it: python3 tools/make_icon.py
"""
import math
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

RES = Path(__file__).resolve().parent.parent / "android/app/src/main"
CYAN, AMBER = (51, 217, 255), (255, 158, 41)
N = 1536  # drawn large, then reduced


def art():
    """Emissive art on black, N x N."""
    img = Image.new("RGB", (N, N))
    d = ImageDraw.Draw(img)
    c = N / 2

    def at(r, deg):
        a = math.radians(deg)
        return (c + r * N * math.cos(a), c + r * N * math.sin(a))

    # Ring: two arcs with gaps at the top and bottom.
    r, w = 0.385, 0.052
    box = [c - r * N, c - r * N, c + r * N, c + r * N]
    for col, a0 in ((AMBER, -78), (CYAN, 102)):
        d.arc(box, a0, a0 + 156, fill=col, width=int(w * N))
    # Hand notches: a wedge pointing in from each side.
    for col, a in ((AMBER, 0), (CYAN, 180)):
        d.polygon([at(0.345, a - 11), at(0.265, a), at(0.345, a + 11)], fill=col)
    # Faceted shell: a hexagon split into six shaded facets about a core.
    R, core = 0.235, 0.105
    outer = [at(R, 60 * k - 90) for k in range(6)]
    inner = [at(core, 60 * k - 60) for k in range(6)]
    light = [235, 170, 105, 80, 125, 200]
    for k in range(6):
        v = light[k]
        d.polygon([outer[k], outer[(k + 1) % 6], inner[k]], fill=(int(v * .93), int(v * .97), v))
        v = int((light[k] + light[k - 1]) / 2 * .88)
        d.polygon([outer[k], inner[k], inner[k - 1]], fill=(int(v * .90), int(v * .96), v))
    d.polygon(inner, fill=(255, 252, 244))
    # Halo: lighter-of, so the glow stays outside the solid shapes.
    out = img
    for radius, gain in ((0.018, 0.75), (0.06, 0.65)):
        g = img.filter(ImageFilter.GaussianBlur(radius * N)).point(lambda v, g=gain: int(v * g))
        out = ImageChops.lighter(out, g)
    return out


def backdrop():
    """Deep navy, lighter behind the target."""
    small = Image.new("RGB", (128, 128))
    for y in range(128):
        for x in range(128):
            f = max(0.0, 1 - math.hypot(x - 63.5, y - 63.5) / 88) ** 1.5
            small.putpixel((x, y), (int(5 + 14 * f), int(8 + 26 * f), int(20 + 62 * f)))
    return small.resize((N, N), Image.BICUBIC)


if __name__ == "__main__":
    a = art()
    icon = RES / "res/mipmap-xxxhdpi/ic_launcher.png"
    splash = RES / "assets/vr_splash.png"
    for p in (icon, splash):
        p.parent.mkdir(parents=True, exist_ok=True)
    ImageChops.lighter(backdrop(), a).resize((512, 512), Image.LANCZOS).save(icon, optimize=True)
    a.resize((768, 768), Image.LANCZOS).save(splash, optimize=True)
    print(icon, splash)
