"""Makes the Open TDLM icon: "24h" in white on a black square with rounded corners.
The letters are strokes drawn here (the project's own lettering, no font), with round ends.
Writes an ICO (PNG entries) with the standard library only.

    python tools/icon/make_icon.py crates/lm24-app/icon

The icon is this project's own drawing (it does not come from the game). `opentdlm.ico` goes into
`lm24-app.exe` and the setup through the `build.rs` of each.
"""
import math
import struct
import sys
import zlib
from pathlib import Path

SS = 4  # supersampling per axis (anti-aliasing)
BLACK = (10, 10, 10)
WHITE = (245, 245, 245)
STROKE = 0.042  # half the stroke width (the icon side is 1)


def arc(cx, cy, r, start, end, steps=32):
    """Points of an arc (degrees; 0 = right, 90 = down, y down)."""
    return [
        (cx + r * math.cos(math.radians(start + (end - start) * i / steps)),
         cy + r * math.sin(math.radians(start + (end - start) * i / steps)))
        for i in range(steps + 1)
    ]


# Top and baseline of the letters.
TOP, BOTTOM = 0.335, 0.655

# Each stroke is a polyline (a list of points).
STROKES = []
# "2": an arc on top, a diagonal down to the base, and the base.
r2 = 0.083
STROKES.append(arc(0.228, TOP + r2, r2, 180, 395) + [(0.150, BOTTOM), (0.315, BOTTOM)])
# "4": the stem, the diagonal and the bar.
STROKES.append([(0.495, BOTTOM), (0.495, TOP), (0.365, 0.575), (0.540, 0.575)])
# "h": the stem, then the arch with its leg.
STROKES.append([(0.630, TOP - 0.02), (0.630, BOTTOM)])
STROKES.append(arc(0.702, 0.505, 0.072, 180, 360) + [(0.774, BOTTOM)])

SEGMENTS = [(s[i], s[i + 1]) for s in STROKES for i in range(len(s) - 1)]


def segment_distance(px, py, a, b):
    ax, ay = a
    bx, by = b
    vx, vy = bx - ax, by - ay
    l2 = vx * vx + vy * vy
    t = 0.0 if l2 == 0 else max(0.0, min(1.0, ((px - ax) * vx + (py - ay) * vy) / l2))
    return math.hypot(px - ax - t * vx, py - ay - t * vy)


def in_background(x, y):
    half, r = 0.47, 0.11
    dx = max(abs(x - 0.5) - (half - r), 0.0)
    dy = max(abs(y - 0.5) - (half - r), 0.0)
    return math.hypot(dx, dy) <= r


def sample(x, y):
    if not in_background(x, y):
        return None
    # The text is centred in x (the drawing spans ~0.108 to ~0.816).
    xt = x - 0.5 + (0.108 + 0.816) / 2
    for a, b in SEGMENTS:
        if segment_distance(xt, y, a, b) <= STROKE:
            return WHITE
    return BLACK


def draw(n):
    rows = []
    for py in range(n):
        row = []
        for px in range(n):
            r = g = b = a = 0
            for sy in range(SS):
                for sx in range(SS):
                    c = sample((px + (sx + 0.5) / SS) / n, (py + (sy + 0.5) / SS) / n)
                    if c is not None:
                        r += c[0]
                        g += c[1]
                        b += c[2]
                        a += 1
            if a:
                row.append((round(r / a), round(g / a), round(b / a), round(255 * a / (SS * SS))))
            else:
                row.append((0, 0, 0, 0))
        rows.append(row)
    return rows


def png(rows):
    n = len(rows)
    raw = b"".join(b"\x00" + bytes(v for p in row for v in p) for row in rows)

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def ico(images):
    """`images` = [(side, PNG bytes)]."""
    header = struct.pack("<HHH", 0, 1, len(images))
    pos = 6 + 16 * len(images)
    entries, data = b"", b""
    for side, b in images:
        entries += struct.pack("<BBBBHHII", side % 256, side % 256, 0, 0, 1, 32, len(b), pos)
        pos += len(b)
        data += b
    return header + entries + data


def main():
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    images = [(side, png(draw(side))) for side in (256, 64, 48, 32, 24, 16)]
    (out / "opentdlm.ico").write_bytes(ico(images))
    print("ok:", out)


if __name__ == "__main__":
    main()
