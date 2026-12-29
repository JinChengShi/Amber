"""Generate Amber app icons.

Design: a translucent amber vinyl record on a warm-dark squircle — polished grooves,
soft conic sheen, and a dark centre label carrying glowing equalizer bars.

Rendering pipeline (pure standard library + an installed Chromium browser):
  1. The icon is authored as a self-contained HTML/CSS page (`ICON_HTML`).
  2. A headless Edge/Chrome renders it once at 1024x1024 with a transparent background.
  3. The PNG is decoded, area-resampled (premultiplied alpha) to each target size and
     written as PNGs plus a multi-image icon.ico (DIB entries for small sizes, PNG for 256).
"""
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ICON_DIR = os.path.join(ROOT, "src-tauri", "icons")
os.makedirs(ICON_DIR, exist_ok=True)

RENDER_SIZE = 1024

ICON_HTML = """<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
  html,body{margin:0;width:512px;height:512px;background:transparent;overflow:hidden}
  .icon{position:relative;width:512px;height:512px}
  .bg{position:absolute;inset:22px;border-radius:112px;overflow:hidden;
      background:
        radial-gradient(120% 90% at 50% 28%, rgba(255,178,84,.30), transparent 62%),
        linear-gradient(158deg,#33221a 0%,#1c130f 46%,#110b09 100%);
      box-shadow: inset 0 0 0 2px rgba(255,220,170,.22), inset 0 2px 0 rgba(255,235,205,.10);
  }
  .glow{position:absolute;left:50%;top:49%;width:400px;height:400px;transform:translate(-50%,-50%);
      border-radius:50%;background:radial-gradient(circle, rgba(255,158,46,.55) 0%, rgba(240,130,26,.22) 48%, transparent 70%);
      filter:blur(10px);}
  .disc{position:absolute;left:50%;top:49%;width:344px;height:344px;transform:translate(-50%,-50%);border-radius:50%;
      background:
        conic-gradient(from 0deg at 50% 50%,
          rgba(255,250,235,.18) 0deg,
          rgba(255,250,235,0) 42deg,
          rgba(255,250,235,.34) 138deg,
          rgba(255,250,235,0) 192deg,
          rgba(255,250,235,0) 258deg,
          rgba(255,250,235,.42) 318deg,
          rgba(255,250,235,.18) 360deg),
        linear-gradient(140deg,#ffd792 0%,#f2a43c 26%,#dc7f1c 52%,#a85112 78%,#692f0a 100%);
      box-shadow: 0 18px 30px rgba(0,0,0,.55), inset 0 0 0 2px rgba(255,228,180,.30),
                  inset 0 -10px 18px rgba(60,24,2,.42), inset 0 8px 14px rgba(255,240,205,.28);
  }
  .grooves{position:absolute;inset:6px;border-radius:50%;
      background:repeating-radial-gradient(circle at 50% 50%,
        rgba(66,30,6,.24) 0px, rgba(66,30,6,.24) 1.5px,
        rgba(255,232,192,.14) 1.5px, rgba(255,232,192,.14) 2.6px,
        transparent 2.6px, transparent 10px);
      -webkit-mask:radial-gradient(circle at 50% 50%, transparent 0 64px, #000 68px, #000 160px, transparent 164px);
              mask:radial-gradient(circle at 50% 50%, transparent 0 64px, #000 68px, #000 160px, transparent 164px);
      opacity:.9;
  }
  .sheen{position:absolute;inset:0;border-radius:50%;
      background:radial-gradient(80% 80% at 22% 16%, rgba(255,255,255,.26), rgba(255,255,255,.04) 34%, transparent 52%);
      mix-blend-mode:screen;pointer-events:none;
  }
  .label{position:absolute;left:50%;top:50%;width:124px;height:124px;transform:translate(-50%,-50%);border-radius:50%;
      background:radial-gradient(100% 100% at 50% 0%, #2c1c13, #190f0a 70%);
      box-shadow: 0 0 0 2px rgba(255,190,115,.55), 0 0 0 7px rgba(255,190,115,.10),
                  0 6px 20px 6px rgba(52,20,2,.42), inset 0 2px 3px rgba(255,214,160,.16);
      display:flex;align-items:center;justify-content:center;
  }
  .bars{display:flex;align-items:center;gap:7px;height:80px}
  .bars i{display:block;width:11px;border-radius:6px;background:linear-gradient(180deg,#ffe6ad,#eda336);
          box-shadow:0 0 8px rgba(255,170,60,.45)}
  .bars i:nth-child(1){height:24px}
  .bars i:nth-child(2){height:48px}
  .bars i:nth-child(3){height:72px}
  .bars i:nth-child(4){height:40px}
  .bars i:nth-child(5){height:22px}
</style></head>
<body>
<div class="icon">
  <div class="bg"></div>
  <div class="glow"></div>
  <div class="disc">
    <div class="grooves"></div>
    <div class="sheen"></div>
    <div class="label"><div class="bars"><i></i><i></i><i></i><i></i><i></i></div></div>
  </div>
</div>
</body></html>
"""

BROWSER_CANDIDATES = [
    os.environ.get("AMBER_BROWSER", ""),
    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "/usr/bin/microsoft-edge",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
]


def find_browser():
    for cand in BROWSER_CANDIDATES:
        if cand and os.path.isfile(cand):
            return cand
    for name in ("msedge", "chrome", "google-chrome", "chromium", "chromium-browser"):
        found = shutil.which(name)
        if found:
            return found
    raise RuntimeError("未找到 Edge / Chrome，无法渲染图标（可用环境变量 AMBER_BROWSER 指定浏览器路径）")


def load_png(path):
    """Decode an 8-bit RGB/RGBA non-interlaced PNG into (width, height, rgba_bytes)."""
    data = Path(path).read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not a PNG file")
    pos, idat = 8, bytearray()
    w = h = color_type = None
    while pos < len(data):
        (length,) = struct.unpack(">I", data[pos:pos + 4])
        tag = data[pos + 4:pos + 8]
        chunk = data[pos + 8:pos + 8 + length]
        pos += 12 + length
        if tag == b"IHDR":
            w, h, depth, color_type, _, _, interlace = struct.unpack(">IIBBBBB", chunk)
            if depth != 8 or interlace != 0 or color_type not in (2, 6):
                raise ValueError(f"unsupported PNG format: depth={depth} type={color_type}")
        elif tag == b"IDAT":
            idat += chunk
        elif tag == b"IEND":
            break
    ch = 4 if color_type == 6 else 3
    raw = zlib.decompress(bytes(idat))
    stride = w * ch
    out = bytearray(w * h * 4)
    prev = bytearray(stride)
    p = 0
    for y in range(h):
        ft = raw[p]
        p += 1
        line = bytearray(raw[p:p + stride])
        p += stride
        if ft == 1:
            for i in range(ch, stride):
                line[i] = (line[i] + line[i - ch]) & 255
        elif ft == 2:
            for i in range(stride):
                line[i] = (line[i] + prev[i]) & 255
        elif ft == 3:
            for i in range(stride):
                a = line[i - ch] if i >= ch else 0
                line[i] = (line[i] + ((a + prev[i]) >> 1)) & 255
        elif ft == 4:
            for i in range(stride):
                a = line[i - ch] if i >= ch else 0
                b = prev[i]
                c = prev[i - ch] if i >= ch else 0
                pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
                pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                line[i] = (line[i] + pr) & 255
        elif ft != 0:
            raise ValueError(f"bad PNG filter {ft}")
        if ch == 4:
            out[y * w * 4:(y + 1) * w * 4] = line
        else:
            row = out
            base = y * w * 4
            for x in range(w):
                row[base + x * 4:base + x * 4 + 3] = line[x * 3:x * 3 + 3]
                row[base + x * 4 + 3] = 255
        prev = line
    return w, h, bytes(out)


def encode_png(size, pixels):
    """Encode RGBA pixels (size*size*4) as PNG (filter 0 rows)."""
    raw = bytearray()
    for y in range(size):
        raw.append(0)
        raw += pixels[y * size * 4:(y + 1) * size * 4]

    def chunk(tag, data):
        c = tag + data
        return struct.pack(">I", len(data)) + c + struct.pack(">I", zlib.crc32(c) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr)
            + chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b""))


def resample(src_w, src_h, src, dst_w, dst_h):
    """Area-average resample in premultiplied alpha so edges stay clean at small sizes."""
    # float accumulators per source column/row overlap
    def spans(n_dst, n_src):
        scale = n_src / n_dst
        out = []
        for i in range(n_dst):
            a, b = i * scale, (i + 1) * scale
            first, last = int(a), min(n_src, int(b) + 1)
            segs = []
            for s in range(first, last):
                w = min(b, s + 1) - max(a, s)
                if w > 0:
                    segs.append((s, w / scale))
            out.append(segs)
        return out

    xspans = spans(dst_w, src_w)
    yspans = spans(dst_h, src_h)
    # horizontal pass -> dst_w x src_h premultiplied float RGBA
    tmp = [0.0] * (dst_w * src_h * 4)
    for y in range(src_h):
        srow = y * src_w * 4
        trow = y * dst_w * 4
        for x in range(dst_w):
            r = g = b = a = 0.0
            for sx, wt in xspans[x]:
                off = srow + sx * 4
                sa = src[off + 3] / 255.0
                r += src[off] * sa * wt
                g += src[off + 1] * sa * wt
                b += src[off + 2] * sa * wt
                a += sa * wt
            off = trow + x * 4
            tmp[off], tmp[off + 1], tmp[off + 2], tmp[off + 3] = r, g, b, a
    # vertical pass -> dst
    out = bytearray(dst_w * dst_h * 4)
    for y in range(dst_h):
        for x in range(dst_w):
            r = g = b = a = 0.0
            for sy, wt in yspans[y]:
                off = (sy * dst_w + x) * 4
                r += tmp[off] * wt
                g += tmp[off + 1] * wt
                b += tmp[off + 2] * wt
                a += tmp[off + 3] * wt
            off = (y * dst_w + x) * 4
            if a <= 1e-6:
                out[off:off + 4] = b"\x00\x00\x00\x00"
                continue
            out[off] = min(255, int(r / a + 0.5))
            out[off + 1] = min(255, int(g / a + 0.5))
            out[off + 2] = min(255, int(b / a + 0.5))
            out[off + 3] = min(255, int(a * 255 + 0.5))
    return bytes(out)


def ico_bmp_entry(rgba, size):
    """Classic 32bpp DIB icon entry (BITMAPINFOHEADER + bottom-up BGRA + AND mask).

    Windows reads small taskbar / Explorer icons from DIB entries; PNG-compressed entries are
    only reliable at 256x256.
    """
    header = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    pixels = bytearray()
    for y in range(size - 1, -1, -1):
        for x in range(size):
            i = (y * size + x) * 4
            r, g, b, a = rgba[i:i + 4]
            pixels += bytes((b, g, r, a))
    mask_stride = ((size + 31) // 32) * 4
    mask = bytes(mask_stride * size)
    return header + bytes(pixels) + mask


def build_ico(entries):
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


def render_base():
    browser = find_browser()
    with tempfile.TemporaryDirectory(prefix="amber-icon-") as tmp:
        html_path = os.path.join(tmp, "icon.html")
        png_path = os.path.join(tmp, "icon.png")
        profile = os.path.join(tmp, "profile")
        Path(html_path).write_text(ICON_HTML, encoding="utf-8")
        args = [
            browser,
            "--headless=new",
            "--disable-gpu",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-extensions",
            "--hide-scrollbars",
            "--default-background-color=00000000",
            "--force-device-scale-factor=2",
            "--window-size=512,512",
            f"--user-data-dir={profile}",
            f"--screenshot={png_path}",
            Path(html_path).as_uri(),
        ]
        proc = subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=120)
        if not os.path.isfile(png_path):
            raise RuntimeError("浏览器渲染图标失败：\n" + proc.stderr.decode("utf-8", "replace")[-1500:])
        w, h, rgba = load_png(png_path)
    if w != RENDER_SIZE or h != RENDER_SIZE:
        raise RuntimeError(f"unexpected render size {w}x{h}")
    return w, h, rgba


if __name__ == "__main__":
    w, h, base = render_base()
    sizes = (16, 24, 32, 40, 48, 64, 128, 256)
    scaled = {s: resample(w, h, base, s, s) for s in sizes}
    imgs = {s: encode_png(s, scaled[s]) for s in (32, 128, 256)}
    for name, size in (("32x32.png", 32), ("128x128.png", 128), ("128x128@2x.png", 256), ("icon.png", 256)):
        with open(os.path.join(ICON_DIR, name), "wb") as f:
            f.write(imgs[size])
    entries = []
    for s in sizes:
        payload = imgs[256] if s >= 256 else ico_bmp_entry(scaled[s], s)
        entries.append((s, payload))
    with open(os.path.join(ICON_DIR, "icon.ico"), "wb") as f:
        f.write(build_ico(entries))
    print("icons written to", ICON_DIR, flush=True)
    sys.exit(0)
