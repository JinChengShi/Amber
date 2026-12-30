#!/usr/bin/env python3
"""Generate Android launcher icons and the Android TV banner for Amber from the desktop 512x512 icon.

Reuses the pure-Python PNG helpers in gen_icons.py so no Pillow is required.
"""
import struct
import sys
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))

import gen_icons  # noqa: E402

SRC = ROOT / "src-tauri" / "icons" / "512x512.png"
RES = ROOT / "android" / "app" / "src" / "main" / "res"
DENSITIES = {
    "mdpi": 48,
    "hdpi": 72,
    "xhdpi": 96,
    "xxhdpi": 144,
    "xxxhdpi": 192,
}

BANNER_W, BANNER_H = 320, 180
INK = (11, 11, 13)
AMBER = (255, 176, 32)
CREAM = (244, 240, 231)
DIM = (180, 174, 161)


def encode_png_rect(w, h, pixels):
    """Encode RGBA pixels (w*h*4) as a rectangular PNG (filter 0 rows)."""
    raw = bytearray()
    for y in range(h):
        raw.append(0)
        raw += pixels[y * w * 4:(y + 1) * w * 4]

    def chunk(tag, data):
        c = tag + data
        return struct.pack(">I", len(data)) + c + struct.pack(">I", zlib.crc32(c) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr)
            + chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b""))


def _blend(buf, w, x, y, rgb, alpha):
    if alpha <= 0:
        return
    off = (y * w + x) * 4
    for i in range(3):
        buf[off + i] = int(buf[off + i] * (1 - alpha) + rgb[i] * alpha + 0.5)


def rounded_rect(buf, w, h, x0, y0, x1, y1, radius, rgb, alpha=1.0):
    """Anti-aliased rounded rectangle using 2x2 sub-samples per pixel."""
    for y in range(max(0, y0), min(h, y1)):
        for x in range(max(0, x0), min(w, x1)):
            inside = 0
            for sx in (0.25, 0.75):
                for sy in (0.25, 0.75):
                    px, py = x + sx, y + sy
                    if px < x0 or px > x1 or py < y0 or py > y1:
                        continue
                    cx = min(max(px, x0 + radius), x1 - radius)
                    cy = min(max(py, y0 + radius), y1 - radius)
                    if (px - cx) ** 2 + (py - cy) ** 2 <= radius * radius:
                        inside += 1
            if inside:
                _blend(buf, w, x, y, rgb, alpha * inside / 4.0)


def paste_rgba(buf, w, h, src, sw, sh, dx, dy):
    for y in range(sh):
        ty = dy + y
        if not (0 <= ty < h):
            continue
        for x in range(sw):
            tx = dx + x
            if not (0 <= tx < w):
                continue
            soff = (y * sw + x) * 4
            a = src[soff + 3] / 255.0
            if a <= 0:
                continue
            off = (ty * w + tx) * 4
            for i in range(3):
                buf[off + i] = int(buf[off + i] * (1 - a) + src[soff + i] * a + 0.5)


def make_banner(src_w, src_h, src):
    w, h = BANNER_W, BANNER_H
    buf = bytearray(bytes((*INK, 255)) * (w * h))
    # Amber accent bar on the left edge.
    rounded_rect(buf, w, h, 20, 40, 27, 140, 3, AMBER)
    # App icon.
    size = 128
    icon = gen_icons.resample(src_w, src_h, src, size, size)
    paste_rgba(buf, w, h, icon, size, size, 46, 26)
    # Three playlist bars on the right.
    rounded_rect(buf, w, h, 192, 58, 300, 74, 8, AMBER)
    rounded_rect(buf, w, h, 192, 88, 276, 101, 6, CREAM, 0.85)
    rounded_rect(buf, w, h, 192, 113, 258, 124, 5, DIM, 0.65)
    return w, h, bytes(buf)


def main() -> int:
    src_w, src_h, src = gen_icons.load_png(SRC)
    for name, size in DENSITIES.items():
        out_dir = RES / f"mipmap-{name}"
        out_dir.mkdir(parents=True, exist_ok=True)
        pixels = gen_icons.resample(src_w, src_h, src, size, size)
        (out_dir / "ic_launcher.png").write_bytes(gen_icons.encode_png(size, pixels))
        print(f"{name}: {size}x{size}")
    bw, bh, banner = make_banner(src_w, src_h, src)
    banner_dir = RES / "drawable-xhdpi"
    banner_dir.mkdir(parents=True, exist_ok=True)
    (banner_dir / "tv_banner.png").write_bytes(encode_png_rect(bw, bh, banner))
    print(f"tv_banner: {bw}x{bh}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
