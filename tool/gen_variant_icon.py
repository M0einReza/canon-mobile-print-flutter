#!/usr/bin/env python3
"""Generate the temporary 'DEV' variant launcher icon.

Reads the production icon layers and re-tints them into a clearly distinct
teal/amber scheme with a "DEV" badge, so the variant is easy to tell apart
from the installed release on the same launcher.

Outputs into android/app/src/canonDev/res/ which is only used by the
`canonDev` product flavor.
"""
from PIL import Image, ImageDraw, ImageFont
import os

RES = "android/app/src/main/res"
OUT = "android/app/src/canonDev/res"

BG_TOP = (10, 61, 74)       # deep teal
BG_BOTTOM = (5, 26, 34)     # near-black teal
FG_MAIN = (0, 229, 201)     # bright teal
FG_ACCENT = (255, 179, 0)   # amber
BADGE_BG = (255, 179, 0)
BADGE_FG = (16, 16, 20)

FONT = "/usr/share/fonts/noto/NotoSans-Bold.ttf"


def tint_foreground(src):
    """Recolour opaque pixels of the production foreground to teal/amber."""
    im = Image.open(src).convert("RGBA")
    px = im.load()
    w, h = im.size
    out = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    opx = out.load()
    for y in range(h):
        for x in range(w):
            r, g, b, a = px[x, y]
            if a == 0:
                continue
            lum = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0
            # Bright parts of the mark keep the accent, dark parts go teal.
            if lum > 0.78:
                c = FG_MAIN
            elif lum > 0.35:
                c = FG_ACCENT if lum > 0.55 else FG_MAIN
            else:
                c = tuple(int(v * 0.55) for v in FG_MAIN)
            opx[x, y] = (c[0], c[1], c[2], a)
    return out


def gradient(size, top, bottom):
    im = Image.new("RGB", (size, size), top)
    d = ImageDraw.Draw(im)
    for y in range(size):
        t = y / max(size - 1, 1)
        col = tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3))
        d.line([(0, y), (size, y)], fill=col)
    return im


def add_badge(img, size, text="DEV"):
    """Amber pill badge in the bottom-right corner."""
    d = ImageDraw.Draw(img, "RGBA")
    fs = max(int(size * 0.17), 8)
    try:
        font = ImageFont.truetype(FONT, fs)
    except OSError:
        font = ImageFont.load_default()
    bbox = d.textbbox((0, 0), text, font=font)
    tw, th = bbox[2] - bbox[0], bbox[3] - bbox[1]
    pad_x, pad_y = int(fs * 0.34), int(fs * 0.22)
    bw, bh = tw + pad_x * 2, th + pad_y * 2
    margin = int(size * 0.05)
    x0, y0 = size - bw - margin, size - bh - margin
    radius = bh // 2
    d.rounded_rectangle([x0, y0, x0 + bw, y0 + bh], radius=radius,
                        fill=BADGE_BG + (255,))
    d.text((x0 + pad_x - bbox[0], y0 + pad_y - bbox[1]), text,
           font=font, fill=BADGE_FG + (255,))
    return img


def flatten(size):
    """Legacy square icon: gradient + centred tinted mark + badge."""
    base = gradient(size, BG_TOP, BG_BOTTOM).convert("RGBA")
    mark = fg_tinted.resize((int(size * 0.72), int(size * 0.72)), Image.LANCZOS)
    off = ((size - mark.width) // 2, (size - mark.height) // 2)
    base.alpha_composite(mark, off)
    return add_badge(base, size)


if __name__ == "__main__":
    fg_src = os.path.join(RES, "drawable-nodpi/ic_launcher_foreground.png")
    fg_tinted = tint_foreground(fg_src)

    os.makedirs(os.path.join(OUT, "drawable-nodpi"), exist_ok=True)
    os.makedirs(os.path.join(OUT, "mipmap-anydpi-v26"), exist_ok=True)

    # Adaptive layers (432x432, foreground safe-zone scaled in).
    gradient(432, BG_TOP, BG_BOTTOM).save(
        os.path.join(OUT, "drawable-nodpi/ic_launcher_background.png"))

    fg_layer = Image.new("RGBA", (432, 432), (0, 0, 0, 0))
    mark = fg_tinted.resize((int(432 * 0.58), int(432 * 0.58)), Image.LANCZOS)
    fg_layer.alpha_composite(mark, ((432 - mark.width) // 2,
                                    (432 - mark.height) // 2))
    fg_layer.save(os.path.join(OUT, "drawable-nodpi/ic_launcher_foreground.png"))

    adaptive = """<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@drawable/ic_launcher_background" />
    <foreground android:drawable="@drawable/ic_launcher_foreground" />
</adaptive-icon>
"""
    for name in ("ic_launcher.xml", "ic_launcher_round.xml"):
        with open(os.path.join(OUT, "mipmap-anydpi-v26", name), "w") as f:
            f.write(adaptive)

    # Legacy raster mipmaps.
    for bucket, size in [("mdpi", 48), ("hdpi", 72), ("xhdpi", 96),
                         ("xxhdpi", 144), ("xxxhdpi", 192)]:
        d = os.path.join(OUT, f"mipmap-{bucket}")
        os.makedirs(d, exist_ok=True)
        flatten(size).save(os.path.join(d, "ic_launcher.png"))

    print("variant icon written to", OUT)
