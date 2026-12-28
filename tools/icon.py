"""Draws the Offhand mark: your pointer and its mirror image, the other hand.

Writes assets/offhand.ico, assets/offhand.png and assets/offhand.svg. Needs Pillow.
"""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter

OUT = Path(__file__).resolve().parents[1] / "assets"
TOP, BOTTOM = (82, 126, 255), (30, 60, 208)
WHITE, WARM = (255, 255, 255), (255, 190, 112)
SHAPE = [(1, 1), (6.6, 19), (9.9, 11), (18.2, 7.6)]


def arrow(x, y, k, mirrored):
    side = -k if mirrored else k
    return [(x + px * side, y + py * k) for px, py in SHAPE]


def layout(small):
    """Tip and scale of both pointers on a 100 unit square. Small sizes get larger ones."""
    return ((13, 12, 2.95), (89, 48, 2.05), 6) if small else ((21, 18, 2.6), (82, 49, 1.85), 6)


def soft_polygon(size, points, width):
    m = Image.new("L", (size, size))
    d = ImageDraw.Draw(m)
    d.polygon(points, fill=255)
    r = width / 2
    for a, b in zip(points, points[1:] + points[:1]):
        d.line([a, b], fill=255, width=round(width))
        d.ellipse([a[0] - r, a[1] - r, a[0] + r, a[1] + r], fill=255)
    return m


def draw(size):
    n = size * 8 if size < 256 else size * 4
    u = n / 100
    grad = Image.linear_gradient("L").resize((n, n))
    back = Image.composite(Image.new("RGB", (n, n), BOTTOM), Image.new("RGB", (n, n), TOP), grad)
    mask = Image.new("L", (n, n))
    pad = 0 if size <= 24 else 3 * u
    ImageDraw.Draw(mask).rounded_rectangle([pad, pad, n - 1 - pad, n - 1 - pad], radius=24 * u, fill=255)
    a, b, stroke = layout(size <= 32)
    left = soft_polygon(n, [(x * u, y * u) for x, y in arrow(*a, False)], stroke * u)
    right = soft_polygon(n, [(x * u, y * u) for x, y in arrow(*b, True)], stroke * u)
    if size >= 48:
        shade = Image.new("L", (n, n))
        for m in (left, right):
            shade.paste(110, (0, round(2.5 * u)), m)
        shade = shade.filter(ImageFilter.GaussianBlur(3 * u))
        back.paste((12, 24, 96), (0, 0), shade)
    back.paste(WARM, (0, 0), right)
    back.paste(WHITE, (0, 0), left)
    out = back.convert("RGBA")
    out.putalpha(mask)
    return out.resize((size, size), Image.LANCZOS)


def svg():
    a, b, stroke = layout(False)
    poly = lambda p: " ".join(f"{x:.2f},{y:.2f}" for x, y in p)
    rgb = lambda c: "#%02x%02x%02x" % c
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" role="img" aria-label="Offhand">
  <linearGradient id="g" x2="0" y2="1"><stop stop-color="{rgb(TOP)}"/><stop offset="1" stop-color="{rgb(BOTTOM)}"/></linearGradient>
  <rect x="3" y="3" width="94" height="94" rx="24" fill="url(#g)"/>
  <g stroke-width="{stroke}" stroke-linejoin="round">
    <polygon points="{poly(arrow(*b, True))}" fill="{rgb(WARM)}" stroke="{rgb(WARM)}"/>
    <polygon points="{poly(arrow(*a, False))}" fill="{rgb(WHITE)}" stroke="{rgb(WHITE)}"/>
  </g>
</svg>
"""


if __name__ == "__main__":
    OUT.mkdir(exist_ok=True)
    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    images = [draw(s) for s in sizes]
    images[-1].save(OUT / "offhand.ico", sizes=[(s, s) for s in sizes], append_images=images[:-1])
    draw(512).save(OUT / "offhand.png", optimize=True)
    (OUT / "offhand.svg").write_text(svg(), encoding="utf-8", newline="\n")
