"""Generate the minimal Aether VPN icon (PNG + ICO) with no third-party packages."""

import math
import os
import struct
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ASSETS = os.path.join(ROOT, "assets")
SS = 4  # supersampling factor


def clamp(v, lo=0.0, hi=1.0):
    return lo if v < lo else hi if v > hi else v


def mix(a, b, t):
    return tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(3))


def sd_round_rect(px, py, cx, cy, hw, hh, r):
    dx = abs(px - cx) - (hw - r)
    dy = abs(py - cy) - (hh - r)
    ox = max(dx, 0.0)
    oy = max(dy, 0.0)
    return math.hypot(ox, oy) + min(max(dx, dy), 0.0) - r


def sd_segment(px, py, ax, ay, bx, by):
    vx, vy = bx - ax, by - ay
    wx, wy = px - ax, py - ay
    t = clamp((wx * vx + wy * vy) / (vx * vx + vy * vy))
    return math.hypot(wx - vx * t, wy - vy * t)


def render(size, glyph_only=False):
    n = size * SS
    buf = [[(0.0, 0.0, 0.0, 0.0) for _ in range(n)] for _ in range(n)]
    scale = 256.0 / n

    bg_a = (44, 51, 82)
    bg_b = (18, 21, 33)
    cream = (244, 241, 234)
    accent = (182, 196, 255)

    # Glyph geometry in 256-space.
    legs = [
        ((80.0, 186.0), (128.0, 70.0), 10.0),
        ((176.0, 186.0), (128.0, 70.0), 10.0),
        ((101.0, 147.0), (155.0, 147.0), 8.0),
    ]
    dot = (198.0, 61.0, 8.0)

    for y in range(n):
        py = (y + 0.5) * scale
        for x in range(n):
            px = (x + 0.5) * scale

            if glyph_only:
                alpha = 0.0
                color = (0, 0, 0)
            else:
                d_bg = sd_round_rect(px, py, 128.0, 128.0, 126.0, 126.0, 58.0)
                if d_bg > 1.2:
                    continue
                alpha = clamp(0.5 - d_bg / scale)

                # Calm diagonal gradient with a soft glow toward the top left.
                t = clamp((px * 0.45 + py * 0.55) / 256.0)
                color = mix(bg_a, bg_b, t)
                glow = clamp(1.0 - math.hypot(px - 76.0, py - 54.0) / 150.0)
                color = mix(color, (58, 69, 112), glow * 0.35)

                # Hairline inner ring for a crisp edge.
                ring = abs(d_bg + 1.4) - 0.55
                if ring < 0.6:
                    k = clamp(0.5 - ring / scale) * 0.30
                    color = mix(color, (225, 231, 255), k)

            # "A" mark.
            d_mark = 999.0
            for a, b, r in legs:
                d_mark = min(d_mark, sd_segment(px, py, a[0], a[1], b[0], b[1]) - r)
            if d_mark < 1.2:
                k = clamp(0.5 - d_mark / scale)
                mark_col = mix((228, 226, 222), cream, clamp(1.0 - (py - 60.0) / 150.0))
                if glyph_only:
                    if k >= alpha:
                        color = mark_col
                        alpha = k
                    else:
                        color = mix(mark_col, color, alpha)
                else:
                    color = mix(color, mark_col, k)

            # Accent dot.
            d_dot = math.hypot(px - dot[0], py - dot[1]) - dot[2]
            if d_dot < 1.2:
                k = clamp(0.5 - d_dot / scale)
                if glyph_only:
                    if k >= alpha:
                        color = accent
                        alpha = k
                    else:
                        color = mix(accent, color, alpha)
                else:
                    color = mix(color, accent, k)

            if glyph_only and alpha <= 0.0:
                continue
            buf[y][x] = (color[0], color[1], color[2], 255.0 * alpha)

    # Downsample with a box filter.
    out = bytearray()
    inv = 1.0 / (SS * SS)
    for y in range(size):
        for x in range(size):
            r = g = b = a = 0.0
            for sy in range(SS):
                row = buf[y * SS + sy]
                for sx in range(SS):
                    pr, pg, pb, pa = row[x * SS + sx]
                    r += pr * pa
                    g += pg * pa
                    b += pb * pa
                    a += pa
            if a > 0.0:
                r, g, b = r / a, g / a, b / a
            a *= inv
            out += bytes((round(clamp(r, 0, 255)), round(clamp(g, 0, 255)), round(clamp(b, 0, 255)), round(clamp(a, 0, 255))))
    return bytes(out)


def png_bytes(size, rgba):
    raw = bytearray()
    stride = size * 4
    for y in range(size):
        raw.append(0)
        raw += rgba[y * stride:(y + 1) * stride]

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + chunk(b"IEND", b"")
    )


def main():
    os.makedirs(ASSETS, exist_ok=True)
    sizes = [16, 24, 32, 48, 64, 128, 256]
    pngs = {}
    for size in sizes:
        rgba = render(size)
        pngs[size] = png_bytes(size, rgba)
        if size == 256:
            with open(os.path.join(ASSETS, "icon.png"), "wb") as f:
                f.write(pngs[size])
        if size == 32:
            with open(os.path.join(ASSETS, "icon-32.png"), "wb") as f:
                f.write(pngs[size])

    # Multi-resolution ICO with PNG-compressed frames.
    entries = []
    offset = 6 + 16 * len(sizes)
    blob = bytearray()
    for size in sizes:
        data = pngs[size]
        w = 0 if size >= 256 else size
        entries.append(struct.pack("<BBBBHHII", w, w, 0, 0, 1, 32, len(data), offset))
        blob += data
        offset += len(data)
    ico = struct.pack("<HHH", 0, 1, len(sizes)) + b"".join(entries) + bytes(blob)
    with open(os.path.join(ASSETS, "icon.ico"), "wb") as f:
        f.write(ico)

    # Android launcher icons. Legacy mipmaps use the full rounded icon while
    # the adaptive foreground is glyph-only so launcher masks cannot clip it.
    res = os.path.join(ROOT, "android", "app", "src", "main", "res")
    legacy = {"mdpi": 48, "hdpi": 72, "xhdpi": 96, "xxhdpi": 144, "xxxhdpi": 192}
    adaptive = {"mdpi": 108, "hdpi": 162, "xhdpi": 216, "xxhdpi": 324, "xxxhdpi": 432}
    for density, size in legacy.items():
        folder = os.path.join(res, "mipmap-" + density)
        os.makedirs(folder, exist_ok=True)
        data = png_bytes(size, render(size))
        for name in ("ic_launcher.png", "ic_launcher_round.png"):
            with open(os.path.join(folder, name), "wb") as f:
                f.write(data)
    for density, size in adaptive.items():
        folder = os.path.join(res, "mipmap-" + density)
        os.makedirs(folder, exist_ok=True)
        fg = png_bytes(size, render(size, glyph_only=True))
        with open(os.path.join(folder, "ic_launcher_foreground.png"), "wb") as f:
            f.write(fg)
    print("wrote icon.png, icon-32.png, icon.ico, and Android launcher icons")


if __name__ == "__main__":
    main()
