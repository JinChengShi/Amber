#!/usr/bin/env python3
"""Generate Android launcher icons for Amber Car from the desktop 512x512 icon.

Reuses the pure-Python PNG helpers in gen_icons.py so no Pillow is required.
"""
import sys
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


def main() -> int:
    src_w, src_h, src = gen_icons.load_png(SRC)
    for name, size in DENSITIES.items():
        out_dir = RES / f"mipmap-{name}"
        out_dir.mkdir(parents=True, exist_ok=True)
        pixels = gen_icons.resample(src_w, src_h, src, size, size)
        (out_dir / "ic_launcher.png").write_bytes(gen_icons.encode_png(size, pixels))
        print(f"{name}: {size}x{size}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
