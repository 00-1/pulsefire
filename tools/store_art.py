#!/usr/bin/env python3
"""Finish the store page's pictures (needs Pillow): tools/store_art.py <dir>

<dir> holds what `screenshot <dir> store` drew. This packs those PNGs, adds the
icons, and fails if any picture is not the size and format Meta asks for:
https://developers.meta.com/horizon/resources/asset-guidelines/ (11 Dec 2026).
"""
import sys
from pathlib import Path

from PIL import Image, ImageDraw

import make_icon

# Name: size, has transparency. The logo may be any size up to 9000x1440.
SPEC = {
    "hero": ((3000, 900), False),
    "cover-landscape": ((2560, 1440), False),
    "cover-square": ((1440, 1440), False),
    "cover-portrait": ((1008, 1440), False),
    "mini-landscape": ((1080, 360), False),
    "logo": ((3840, 760), True),
    "icon": ((512, 512), False),
    "icon-background": ((512, 512), False),
    "icon-foreground": ((512, 512), True),
}
SHOT = ((2560, 1440), False)
SHOTS = 5
SAFE = 392  # of the 512 pixels of a spatial icon's foreground


def icons(out):
    art, back = make_icon.art(), make_icon.backdrop()
    small = lambda i, n=512: i.resize((n, n), Image.LANCZOS)
    small(make_icon.ImageChops.lighter(back, art)).save(out / "icon.png")
    small(back).save(out / "icon-background.png")
    # The art is light on black: its brightest channel is its cover. It is
    # scaled so that the ring, 0.82 of the width with its glow left out,
    # fills the safe area.
    n = round(SAFE / (2 * (0.385 + 0.005)))
    glow = small(art, n)
    cover = glow.getchannel(0)
    for c in (1, 2):
        cover = make_icon.ImageChops.lighter(cover, glow.getchannel(c))
    # The grey shell is solid, not a thin light.
    solid = Image.new("L", (n, n))
    ImageDraw.Draw(solid).regular_polygon((n / 2, n / 2, 0.235 * n), 6, rotation=30, fill=255)
    cover = make_icon.ImageChops.lighter(cover, solid)
    clear = [
        tuple(min(255, v * 255 // a) for v in rgb) + (a,) if a else (0, 0, 0, 0)
        for rgb, a in zip(glow.getdata(), cover.getdata())
    ]
    cut = Image.new("RGBA", (n, n))
    cut.putdata(clear)
    front = Image.new("RGBA", (512, 512))
    front.paste(cut, ((512 - n) // 2,) * 2)
    front.save(out / "icon-foreground.png")


def main():
    out = Path(sys.argv[1])
    icons(out)
    shots = sorted(p.stem for p in out.glob("shot-*.png"))
    bad = [f"{n}.png is missing" for n in SPEC if not (out / f"{n}.png").exists()]
    if len(shots) < SHOTS:
        bad.append(f"{len(shots)} screenshots, {SHOTS} needed")
    thumbs = []
    for p in sorted(out.glob("*.png")):
        size, clear = SPEC.get(p.stem, SHOT)
        im = Image.open(p)
        im.load()
        want = "RGBA" if clear else "RGB"
        if not p.stem.startswith("try-") and (im.size != size or im.mode != want):
            bad.append(f"{p.name}: {im.size} {im.mode}, not {size} {want}")
        if clear:
            lo, hi = im.getchannel("A").getextrema()
            if (lo, hi) != (0, 255):
                bad.append(f"{p.name}: cover runs from {lo} to {hi}, not 0 to 255")
        im.save(p, optimize=True)
        print(f"{p.name}: {im.size[0]}x{im.size[1]} {im.mode}, {p.stat().st_size // 1024} KB")
        # On mid grey, so that transparency shows.
        t = Image.new("RGB", im.size, (90, 90, 90))
        t.paste(im, mask=im if clear else None)
        t.thumbnail((640, 360))
        thumbs.append((p.stem, t))
    cols = 3
    sheet = Image.new("RGB", (cols * 650, (len(thumbs) + cols - 1) // cols * 385), (20, 20, 24))
    draw = ImageDraw.Draw(sheet)
    for i, (name, t) in enumerate(thumbs):
        x, y = i % cols * 650, i // cols * 385
        sheet.paste(t, (x, y + 18))
        draw.text((x + 4, y + 3), name, fill=(230, 230, 230))
    sheet.save(out / "sheet.jpg", quality=88)
    for b in bad:
        print("FAIL", b)
    sys.exit(bool(bad))


if __name__ == "__main__":
    main()
