"""Draws the app icon (a crescent moon and a four-point spark on a dusk tile) and writes every size
the app and its packages use, into assets/app-icon/. Needs Pillow. Run it from the repository root."""
import math
from PIL import Image, ImageDraw

OUT = "assets/app-icon/"
S = 2048
TOP, BOTTOM = (58, 44, 122), (18, 20, 46)
MOON, SPARK = (244, 236, 214), (255, 140, 92)


def spark(cx, cy, r, waist=0.17):
    points = []
    for i in range(8):
        a = math.pi / 4 * i - math.pi / 2
        d = r if i % 2 == 0 else r * waist * math.sqrt(2)
        points.append((cx + d * math.cos(a), cy + d * math.sin(a)))
    return points


def master():
    tile = Image.new("RGB", (1, S))
    for y in range(S):
        t = y / (S - 1)
        tile.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip(TOP, BOTTOM)))
    tile = tile.resize((S, S))
    moon = Image.new("L", (S, S), 0)
    d = ImageDraw.Draw(moon)
    d.ellipse([0.17 * S, 0.19 * S, 0.81 * S, 0.83 * S], fill=255)
    d.ellipse([0.37 * S, 0.11 * S, 0.93 * S, 0.67 * S], fill=0)
    tile.paste(MOON, (0, 0), moon)
    ImageDraw.Draw(tile).polygon(spark(0.655 * S, 0.385 * S, 0.19 * S), fill=SPARK)
    mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, S - 1, S - 1], radius=S * 112 // 512, fill=255)
    tile.putalpha(mask)
    return tile


def svg():
    p = " ".join(f"{x:.1f},{y:.1f}" for x, y in spark(0.655 * 512, 0.385 * 512, 0.19 * 512))
    c = lambda v: "#%02x%02x%02x" % v
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><defs>'
        f'<linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{c(TOP)}"/>'
        f'<stop offset="1" stop-color="{c(BOTTOM)}"/></linearGradient>'
        '<mask id="m"><rect width="512" height="512" fill="#fff"/>'
        '<circle cx="332.8" cy="199.7" r="143.4" fill="#000"/></mask></defs>'
        '<rect width="512" height="512" rx="112" fill="url(#g)"/>'
        f'<circle cx="250.9" cy="261.1" r="163.8" fill="{c(MOON)}" mask="url(#m)"/>'
        f'<polygon points="{p}" fill="{c(SPARK)}"/></svg>\n'
    )


full = master()
at = lambda n: full.resize((n, n), Image.LANCZOS)
for n in (16, 24, 32, 48, 64, 128, 256, 512):
    at(n).save(f"{OUT}hicolor/{n}x{n}/apps/ai.storyteller.photocraft.png")
sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
at(256).save(OUT + "photocraft.ico", sizes=[(n, n) for n in sizes], append_images=[at(n) for n in sizes[:-1]])
mac = Image.new("RGBA", (1024, 1024))
mac.paste(at(824), (100, 100))
mac.save(OUT + "photocraft-1024.png")
mac.save(OUT + "photocraft.icns")
for path in ("photocraft.svg", "photocraft-small.svg", "hicolor/scalable/apps/ai.storyteller.photocraft.svg"):
    with open(OUT + path, "w", encoding="utf-8", newline="\n") as f:
        f.write(svg())
