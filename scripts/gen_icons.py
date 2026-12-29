"""Generate Amber app icons (pure Python, no third-party deps).

Draws a faceted amber gem on a warm-dark rounded square, outputs PNGs and an ICO.
"""
import math
import os
import struct
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ICON_DIR = os.path.join(ROOT, "src-tauri", "icons")
os.makedirs(ICON_DIR, exist_ok=True)


def hexrgb(h):
    h = h.lstrip("#")
    return tuple(int(h[i : i + 2], 16) for i in (0, 2, 4))


def mix(a, b, t):
    return tuple(a[i] + (b[i] - a[i]) * t for i in range(3))


def clamp(v, lo=0.0, hi=1.0):
    return lo if v < lo else hi if v > hi else v


def smoothstep(e0, e1, x):
    t = clamp((x - e0) / (e1 - e0))
    return t * t * (3 - 2 * t)


def point_in_poly(x, y, poly):
    inside = False
    n = len(poly)
    j = n - 1
    for i in range(n):
        xi, yi = poly[i]
        xj, yj = poly[j]
        if ((yi > y) != (yj > y)) and (x < (xj - xi) * (y - yi) / (yj - yi + 1e-12) + xi):
            inside = not inside
        j = i
    return inside


def render(size):
    ss = 2
    w = size * ss
    # gem polygons in normalized 0..1 space
    # table corners / girdle
    top_l, top_r = (0.5, 0.085), (0.5, 0.085)
    table_l, table_r = (0.29, 0.34), (0.71, 0.34)
    girdle_l, girdle_r = (0.115, 0.45), (0.885, 0.45)
    bottom = (0.5, 0.925)
    facets = [
        ([(0.5, 0.085), (0.29, 0.34), (0.115, 0.45)], "#FFE3B8", "#F6BD6B"),      # crown left-top
        ([(0.5, 0.085), (0.71, 0.34), (0.885, 0.45)], "#F7C070", "#E39A36"),      # crown right-top
        ([(0.5, 0.085), (0.29, 0.34), (0.71, 0.34)], "#FFD9A0", "#F0AC4C"),       # table
        ([(0.29, 0.34), (0.115, 0.45), (0.5, 0.52), (0.71, 0.34)], "#E8A33D", "#D08F2C"),  # crown center
        ([(0.115, 0.45), (0.5, 0.52), (0.5, 0.925)], "#D08F2C", "#A9631D"),       # pavilion left
        ([(0.5, 0.52), (0.885, 0.45), (0.5, 0.925)], "#B8742A", "#8A4E16"),       # pavilion right
        ([(0.71, 0.34), (0.885, 0.45), (0.5, 0.52)], "#CE8628", "#B06C20"),       # crown right-bottom
    ]
    outline = [(0.5, 0.085), (0.71, 0.34), (0.885, 0.45), (0.5, 0.925), (0.115, 0.45), (0.29, 0.34)]
    bg_top, bg_bot = hexrgb("#2E221C"), hexrgb("#17110F")
    glow = hexrgb("#E8A33D")

    rows = []
    for py in range(w):
        row = bytearray()
        y = (py + 0.5) / w
        for px in range(w):
            x = (px + 0.5) / w
            # background rounded rect with soft antialias
            cx, cy = abs(x - 0.5), abs(y - 0.5)
            rad, half = 0.22, 0.5
            qx, qy = cx - (half - rad), cy - (half - rad)
            d = math.hypot(max(qx, 0), max(qy, 0)) + min(max(qx, qy), 0) - rad
            bg_alpha = 1.0 - smoothstep(-0.004, 0.004, d)
            bg = mix(bg_top, bg_bot, clamp(y))
            # radial amber glow behind gem
            g = math.exp(-((x - 0.5) ** 2 + (y - 0.52) ** 2) / 0.11)
            bg = mix(bg, glow, 0.16 * g)
            r, gr, b = bg
            # gem facets
            if point_in_poly(x, y, outline):
                col = None
                for poly, c0, c1 in facets:
                    if point_in_poly(x, y, poly):
                        c0, c1 = hexrgb(c0), hexrgb(c1)
                        # vertical gradient within facet bbox
                        ys = [p[1] for p in poly]
                        t = clamp((y - min(ys)) / (max(ys) - min(ys) + 1e-9))
                        xs = [p[0] for p in poly]
                        tx = clamp((x - min(xs)) / (max(xs) - min(xs) + 1e-9))
                        col = mix(c0, c1, 0.65 * t + 0.35 * tx)
                        break
                if col:
                    # inner highlight near upper-left table
                    hl = math.exp(-(((x - 0.43) / 0.09) ** 2 + ((y - 0.27) / 0.07) ** 2))
                    col = mix(col, (255, 250, 235), 0.28 * hl)
                    r, gr, b = col
            # subtle border highlight
            edge = 1.0 - smoothstep(0.0, 0.012, abs(d + 0.012))
            r, gr, b = mix((r, gr, b), (255, 217, 160), 0.18 * edge * bg_alpha)
            row += bytes(
                (
                    int(clamp(r, 0, 255)),
                    int(clamp(gr, 0, 255)),
                    int(clamp(b, 0, 255)),
                    int(clamp(bg_alpha * 255, 0, 255)),
                )
            )
        rows.append(row)
    # downsample ss -> size (box filter)
    out = bytearray()
    for y in range(size):
        out.append(0)  # PNG filter byte
        for x in range(size):
            acc = [0, 0, 0, 0]
            for dy in range(ss):
                for dx in range(ss):
                    i = (x * ss + dx) * 4
                    for c in range(4):
                        acc[c] += rows[y * ss + dy][i + c]
            n = ss * ss
            out += bytes(int(v / n + 0.5) for v in acc)
    return bytes(out)


def png(size, raw=None):
    if raw is None:
        raw = render(size)

    def chunk(tag, data):
        c = tag + data
        return struct.pack(">I", len(data)) + c + struct.pack(">I", zlib.crc32(c) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def ico_bmp_entry(raw, size):
    """Classic 32bpp DIB icon entry (BITMAPINFOHEADER + bottom-up BGRA + AND mask).

    Windows loads small taskbar / title-bar / Explorer icons from DIB entries; PNG-compressed
    entries are only reliable at 256x256, which made the taskbar fall back to the default icon.
    """
    header = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    # `render` returns PNG-scanline rows: one filter byte (0) followed by RGBA pixels.
    stride = size * 4 + 1
    pixels = bytearray()
    for y in range(size - 1, -1, -1):
        row = y * stride + 1
        for x in range(size):
            i = row + x * 4
            r, g, b, a = raw[i : i + 4]
            pixels += bytes((b, g, r, a))
    mask_stride = ((size + 31) // 32) * 4
    mask = bytes(mask_stride * size)
    return header + bytes(pixels) + mask


def ico(entries):
    """Multi-image ICO from (size, payload) pairs (PNG for 256, DIB for smaller sizes)."""
    count = len(entries)
    header = struct.pack("<HHH", 0, 1, count)
    offset = 6 + 16 * count
    directory = bytearray()
    blobs = bytearray()
    for size, payload in entries:
        dim = 0 if size >= 256 else size
        directory += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(payload), offset)
        offset += len(payload)
        blobs += payload
    return header + bytes(directory) + bytes(blobs)


if __name__ == "__main__":
    raw = {s: render(s) for s in (16, 24, 32, 40, 48, 64, 128, 256)}
    imgs = {s: png(s, raw[s]) for s in (32, 128, 256)}
    for name, size in (("32x32.png", 32), ("128x128.png", 128), ("128x128@2x.png", 256), ("icon.png", 256)):
        with open(os.path.join(ICON_DIR, name), "wb") as f:
            f.write(imgs[size])
    entries = []
    for s in (16, 24, 32, 40, 48, 64, 128, 256):
        payload = imgs[256] if s >= 256 else ico_bmp_entry(raw[s], s)
        entries.append((s, payload))
    with open(os.path.join(ICON_DIR, "icon.ico"), "wb") as f:
        f.write(ico(entries))
    print("icons written to", ICON_DIR)
