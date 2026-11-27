"""Renders the OpenPedal logo to PNG sizes and a multi-size ICO.

The logo is a rounded teal square with a white progressive response curve and
the live-position marker, the same motif as the curve editor. Its geometry is
defined once here and written to `assets/logo.svg` as well, so the vector and
the raster icons always match.

Pure Python (no Pillow/numpy): each pixel's coverage is computed analytically
from signed distances, which gives clean anti-aliasing even at 16 px.

Usage: python -I tools/make_icons.py            # writes assets/
       python -I tools/make_icons.py --check    # fails if assets/ is stale
"""

from __future__ import annotations

import io
import math
import struct
import sys
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "assets"
SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)

# Geometry in unit coordinates (0..1, y pointing down).
BG_RADIUS = 0.22
BG_TOP = (0x22, 0xD3, 0xBE)
BG_BOTTOM = (0x0C, 0x8A, 0x7D)
CURVE = ((0.20, 0.80), (0.56, 0.80), (0.62, 0.40), (0.80, 0.20))
STROKE = 0.085
WHITE = (0xFF, 0xFF, 0xFF)
DOT_T = 0.56
DOT_OUTER = 0.085
DOT_INNER = 0.05
DOT_FILL = (0x0F, 0x12, 0x16)
SEGMENTS = 48


def bezier(t: float) -> tuple[float, float]:
    (x0, y0), (x1, y1), (x2, y2), (x3, y3) = CURVE
    u = 1 - t
    a, b, c, d = u * u * u, 3 * u * u * t, 3 * u * t * t, t * t * t
    return (a * x0 + b * x1 + c * x2 + d * x3, a * y0 + b * y1 + c * y2 + d * y3)


POLY = [bezier(i / SEGMENTS) for i in range(SEGMENTS + 1)]
DOT = bezier(DOT_T)


def seg_dist(px: float, py: float, a, b) -> float:
    ax, ay = a
    bx, by = b
    dx, dy = bx - ax, by - ay
    t = ((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)
    t = min(1.0, max(0.0, t))
    return math.hypot(px - ax - t * dx, py - ay - t * dy)


def rounded_rect_sdf(px: float, py: float) -> float:
    # Square 0..1 with corner radius BG_RADIUS.
    qx = abs(px - 0.5) - (0.5 - BG_RADIUS)
    qy = abs(py - 0.5) - (0.5 - BG_RADIUS)
    outside = math.hypot(max(qx, 0.0), max(qy, 0.0))
    inside = min(max(qx, qy), 0.0)
    return outside + inside - BG_RADIUS


def coverage(sdf: float, n: int) -> float:
    """Pixel coverage of a shape from its signed distance (unit coords)."""
    return min(1.0, max(0.0, 0.5 - sdf * n))


def over(dst, src_rgb, alpha: float):
    r, g, b, a = dst
    if alpha <= 0:
        return dst
    out_a = alpha + a * (1 - alpha)
    if out_a <= 0:
        return (0.0, 0.0, 0.0, 0.0)
    mix = lambda s, d: (s * alpha + d * a * (1 - alpha)) / out_a  # noqa: E731
    return (mix(src_rgb[0], r), mix(src_rgb[1], g), mix(src_rgb[2], b), out_a)


def render(n: int) -> bytes:
    """RGBA rows for an `n`×`n` icon."""
    # Thicker strokes at tiny sizes keep the curve visible.
    stroke = max(STROKE, 1.6 / n)
    rows = []
    for j in range(n):
        py = (j + 0.5) / n
        grad = j / max(1, n - 1)
        bg = tuple(BG_TOP[k] + (BG_BOTTOM[k] - BG_TOP[k]) * grad for k in range(3))
        row = bytearray()
        for i in range(n):
            px = (i + 0.5) / n
            c = (0.0, 0.0, 0.0, 0.0)
            c = over(c, bg, coverage(rounded_rect_sdf(px, py), n))
            d = min(seg_dist(px, py, POLY[k], POLY[k + 1]) for k in range(SEGMENTS))
            c = over(c, WHITE, coverage(d - stroke / 2, n))
            r = math.hypot(px - DOT[0], py - DOT[1])
            c = over(c, WHITE, coverage(r - DOT_OUTER, n))
            c = over(c, DOT_FILL, coverage(r - DOT_INNER, n))
            row += bytes(
                (round(c[0]), round(c[1]), round(c[2]), round(c[3] * 255))
            )
        rows.append(bytes(row))
    return b"".join(b"\x00" + r for r in rows)


def png(n: int, raw: bytes) -> bytes:
    def chunk(kind: bytes, data: bytes) -> bytes:
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    ihdr = struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def ico(images: dict[int, bytes]) -> bytes:
    """ICO with PNG-compressed entries (supported since Windows Vista)."""
    sizes = sorted(images)
    out = io.BytesIO()
    out.write(struct.pack("<HHH", 0, 1, len(sizes)))
    offset = 6 + 16 * len(sizes)
    for s in sizes:
        data = images[s]
        dim = 0 if s >= 256 else s
        out.write(struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset))
        offset += len(data)
    for s in sizes:
        out.write(images[s])
    return out.getvalue()


def svg() -> str:
    def p(v: float) -> str:
        return f"{v * 256:.1f}".rstrip("0").rstrip(".")

    (x0, y0), (x1, y1), (x2, y2), (x3, y3) = CURVE
    top = "#%02x%02x%02x" % BG_TOP
    bottom = "#%02x%02x%02x" % BG_BOTTOM
    dot = "#%02x%02x%02x" % DOT_FILL
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256">
  <title>OpenPedal</title>
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="{top}"/>
      <stop offset="1" stop-color="{bottom}"/>
    </linearGradient>
  </defs>
  <rect width="256" height="256" rx="{p(BG_RADIUS)}" fill="url(#bg)"/>
  <path d="M{p(x0)} {p(y0)} C{p(x1)} {p(y1)} {p(x2)} {p(y2)} {p(x3)} {p(y3)}" fill="none" stroke="#ffffff" stroke-width="{p(STROKE)}" stroke-linecap="round"/>
  <circle cx="{p(DOT[0])}" cy="{p(DOT[1])}" r="{p(DOT_OUTER)}" fill="#ffffff"/>
  <circle cx="{p(DOT[0])}" cy="{p(DOT[1])}" r="{p(DOT_INNER)}" fill="{dot}"/>
</svg>
"""


def outputs() -> dict[Path, bytes]:
    files: dict[Path, bytes] = {OUT / "logo.svg": svg().encode()}
    pngs = {n: png(n, render(n)) for n in SIZES}
    for n, data in pngs.items():
        files[OUT / "icons" / f"openpedal-{n}.png"] = data
    files[OUT / "icons" / "openpedal.ico"] = ico(
        {n: pngs[n] for n in (16, 20, 24, 32, 40, 48, 64, 256)}
    )
    return files


def main() -> int:
    check = "--check" in sys.argv[1:]
    stale = []
    for path, data in outputs().items():
        if check:
            if not path.exists() or path.read_bytes() != data:
                stale.append(path.relative_to(ROOT))
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
            print(f"wrote {path.relative_to(ROOT)} ({len(data)} bytes)")
    if stale:
        print("stale icon files (run tools/make_icons.py):", *stale, sep="\n  ")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
