"""Draws the Offhand mark: an agent, a chubby pointer of the other hand with eyes.

Writes assets/offhand.ico, assets/offhand.png and assets/offhand.svg. Needs Pillow.
"""
import math
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter

OUT = Path(__file__).resolve().parents[1] / "assets"
TOP, BOTTOM = (255, 120, 130), (232, 58, 92)
LIGHT, SHADE, INK, DEEP = (255, 255, 255), (255, 232, 236), (22, 23, 26), (110, 0, 30)
N = 1024
# The same body as Canvas::buddy in src/panel/paint.rs, on a 24 unit grid and not mirrored yet.
BODY = [(2.6, 2.6), (7.4, 18.6), (10.6, 11.6), (18.4, 7.8)]
EYES = [(5.7, 7.5), (9.9, 6.5)]
ROUND, EYE = 2.9, (2.1, 4.2)


def place(x, y, k):
    """Mirrored and centered, a touch up and to the right, where the pointer looks."""
    return N / 2 + (10.5 - x + 0.5) * k, N / 2 + (y - 10.6 - 0.5) * k


def gradient(a, b):
    ramp = Image.linear_gradient("L").resize((N, N))
    return Image.composite(Image.new("RGB", (N, N), b), Image.new("RGB", (N, N), a), ramp)


def tile(pad):
    """A square with continuous corners."""
    a, points = N / 2 - pad, []
    for i in range(720):
        c, s = math.cos(math.radians(i / 2)), math.sin(math.radians(i / 2))
        points.append([N / 2 + a * math.copysign(abs(v) ** 0.4, v) for v in (c, s)])
    m = Image.new("L", (N, N))
    ImageDraw.Draw(m).polygon([tuple(p) for p in points], fill=255)
    return m.filter(ImageFilter.GaussianBlur(1))


def draw(size):
    small = size <= 24
    k = 39 if small else 32
    m = Image.new("L", (N, N))
    d = ImageDraw.Draw(m)
    points, r = [place(x, y, k) for x, y in BODY], ROUND * k
    d.polygon(points, fill=255)
    for a, b in zip(points, points[1:] + points[:1]):
        d.line([a, b], fill=255, width=round(2 * r))
        d.ellipse([a[0] - r, a[1] - r, a[0] + r, a[1] + r], fill=255)
    # Softens the inner corner.
    m = m.filter(ImageFilter.GaussianBlur(k)).point(lambda v: 255 if v > 127 else 0)
    m = m.filter(ImageFilter.GaussianBlur(1.2))
    out = gradient(TOP, BOTTOM)
    if not small:
        shadow = Image.new("L", (N, N))
        shadow.paste(70, (0, 26), m)
        out.paste(DEEP, (0, 0), shadow.filter(ImageFilter.GaussianBlur(34)))
    out.paste(gradient(LIGHT, SHADE), (0, 0), m)
    pen = ImageDraw.Draw(out)
    w, h = (v * k * (1.25 if small else 1) / 2 for v in EYE)
    for x, y in (place(x, y, k) for x, y in EYES):
        pen.rounded_rectangle([x - w, y - h, x + w, y + h], radius=w, fill=INK)
    out = out.convert("RGBA")
    out.putalpha(tile(0 if small else 30))
    return out.resize((size, size), Image.LANCZOS)


def svg():
    k, (w, h) = 32, EYE
    rgb = lambda c: "#%02x%02x%02x" % c
    body = " ".join("%.0f,%.0f" % place(x, y, k) for x, y in BODY)
    eyes = "".join(
        f'<rect x="{x - w * k / 2:.0f}" y="{y - h * k / 2:.0f}" width="{w * k:.0f}" height="{h * k:.0f}" rx="{w * k / 2:.0f}"/>'
        for x, y in (place(x, y, k) for x, y in EYES)
    )
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {N} {N}" role="img" aria-label="Offhand">
  <linearGradient id="g" x2="0" y2="1"><stop stop-color="{rgb(TOP)}"/><stop offset="1" stop-color="{rgb(BOTTOM)}"/></linearGradient>
  <rect x="30" y="30" width="964" height="964" rx="250" fill="url(#g)"/>
  <polygon points="{body}" fill="#fff" stroke="#fff" stroke-width="{ROUND * k * 2:.0f}" stroke-linejoin="round"/>
  <g fill="{rgb(INK)}">{eyes}</g>
</svg>
"""


if __name__ == "__main__":
    OUT.mkdir(exist_ok=True)
    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    images = [draw(s) for s in sizes]
    images[-1].save(OUT / "offhand.ico", sizes=[(s, s) for s in sizes], append_images=images[:-1])
    draw(512).save(OUT / "offhand.png", optimize=True)
    (OUT / "offhand.svg").write_text(svg(), encoding="utf-8", newline="\n")
