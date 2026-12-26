"""Draws assets/voidframe.ico: the voidframe mark, off-white with an amber sun on a dark tile.

The same mark is the `LOGO` icon in src/ui/icons.rs. Needs Pillow: python tools/make_icon.py
"""

import math
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
INK, SUN, TILE = (237, 237, 237, 255), (255, 178, 63, 255), (21, 21, 21, 255)


def blade(turn):
    """One of the two crescents around the picture, on a 64 x 64 grid."""
    outer = [(32 + 28 * math.cos(a), 32 + 28 * math.sin(a)) for a in arc(190, 350)]
    inner = [(32 + 23 * math.cos(a), 34.5 + 23 * math.sin(a)) for a in arc(341, 196)]
    points = outer + inner
    return [(64 - x, 64 - y) for x, y in points] if turn else points


def arc(start, end, steps=80):
    return [math.radians(start + (end - start) * i / steps) for i in range(steps + 1)]


def draw(size):
    big = size * 8
    image = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    pen = ImageDraw.Draw(image)
    pen.rounded_rectangle((0, 0, big - 1, big - 1), radius=big * 0.22, fill=TILE)
    # Small icons fill more of the tile.
    scale = (0.86 if size <= 24 else 0.76) * big / 64
    at = lambda points: [((x - 32) * scale + big / 2, (y - 32) * scale + big / 2) for x, y in points]
    pen.polygon(at(blade(False)), fill=INK)
    pen.polygon(at(blade(True)), fill=INK)
    pen.polygon(at([(17, 43), (28, 28), (35, 37), (39, 32.5), (47, 43)]), fill=INK)
    x, y = at([(40, 24)])[0]
    r = 3.6 * scale
    pen.ellipse((x - r, y - r, x + r, y + r), fill=SUN)
    return image.resize((size, size), Image.LANCZOS)


images = [draw(size) for size in SIZES]
images[-1].save(ROOT / "assets/voidframe.ico", sizes=[(s, s) for s in SIZES], append_images=images[:-1])
images[-1].save(ROOT / "docs/icon.png")
