"""Makes the app icon (a crying eye inside a camera's viewfinder marks) from studio/icon-eye.webp and
writes every size the app and its packages use, into assets/app-icon/. Needs Pillow. Run it from the
repository root."""
import base64
import io
from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageOps

OUT = "assets/app-icon/"
S = 1024
RADIUS = 112 / 512
# The photo's greys, dark to light, become these colours.
COLOURS = [(13, 13, 31), (77, 26, 66), (217, 71, 112), (255, 158, 173), (255, 247, 242)]
EDGE = (16, 8, 26)
# From this size down the marks are larger and thicker, and the picture is closer in.
SMALL = 32


def lut(channel):
    steps = len(COLOURS) - 1
    out = []
    for v in range(256):
        i = min(v * steps // 255, steps - 1)
        t = v * steps / 255 - i
        out.append(round(COLOURS[i][channel] * (1 - t) + COLOURS[i + 1][channel] * t))
    return out


def picture(box, contrast=1.0):
    """The part `box` of the photo in the icon's colours, darker towards the corners."""
    grey = Image.open("studio/icon-eye.webp").convert("L").crop(box).resize((S, S), Image.LANCZOS)
    if contrast != 1.0:
        grey = grey.point([max(0, min(255, round((v - 140) * contrast + 140))) for v in range(256)])
    colour = Image.merge("RGB", [grey.point(lut(c)) for c in range(3)])
    edge = Image.radial_gradient("L").resize((S, S)).point([max(0, min(190, round((v - 135) * 1.9))) for v in range(256)])
    return Image.composite(Image.new("RGB", (S, S), EDGE), colour, edge)


def marks(inset, arm, width):
    """The viewfinder's four corners as a mask; the lengths are parts of the side."""
    mask = Image.new("L", (S, S), 0)
    d = ImageDraw.Draw(mask)
    a, n, w = round(inset * S), round(arm * S), round(width * S)
    d.rectangle([a, a, a + n, a + w], fill=255)
    d.rectangle([a, a, a + w, a + n], fill=255)
    mask = ImageChops.lighter(mask, ImageOps.mirror(mask))
    return ImageChops.lighter(mask, ImageOps.flip(mask))


def tile(small):
    if small:
        art, mark = picture((190, 235, 480, 525), 1.35), marks(0.1, 0.25, 0.1)
    else:
        art, mark = picture((150, 190, 540, 580)), marks(0.155, 0.19, 0.052)
    shadow = ImageChops.offset(mark, S // 170, S // 85).filter(ImageFilter.GaussianBlur(S / 170)).point(lambda v: v * 0.6)
    art.paste((0, 0, 0), (0, 0), shadow)
    art.paste((255, 255, 255), (0, 0), mark)
    return art


def rounded(art):
    art = art.copy()
    corner = Image.new("L", (S * 2, S * 2), 0)
    ImageDraw.Draw(corner).rounded_rectangle([0, 0, S * 2 - 1, S * 2 - 1], radius=S * 2 * RADIUS, fill=255)
    art.putalpha(corner.resize((S, S), Image.LANCZOS))
    return art


def svg(side=512):
    data = io.BytesIO()
    square.resize((side, side), Image.LANCZOS).save(data, "JPEG", quality=92)
    jpeg = base64.b64encode(data.getvalue()).decode()
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 512 512">'
        f'<defs><clipPath id="c"><rect width="512" height="512" rx="{RADIUS * 512:g}"/></clipPath></defs><g clip-path="url(#c)">'
        f'<image width="512" height="512" xlink:href="data:image/jpeg;base64,{jpeg}"/></g></svg>\n'
    )


square = tile(False)
large, little = rounded(square), rounded(tile(True))
at = lambda n: (little if n <= SMALL else large).resize((n, n), Image.LANCZOS)
if __name__ == "__main__":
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
