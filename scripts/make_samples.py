#!/usr/bin/env python3
"""Generate a small tagged sample library for end-to-end testing.

Output goes to scripts/samples/library (git-ignored). Requires ffmpeg on PATH
and an existing cover source image (src-tauri/icons/128x128@2x.png).
"""
from __future__ import annotations

import math
import shutil
import struct
import subprocess
import sys
import wave
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "scripts" / "samples" / "library"
ICON = ROOT / "src-tauri" / "icons" / "128x128@2x.png"
FFMPEG = shutil.which("ffmpeg") or shutil.which("ffmpeg.exe") or "ffmpeg"


def tone(path: Path, seconds: float, freq: float) -> None:
    """Write a 44.1k stereo 16-bit WAV: a soft two-tone pad with fades."""
    sr = 44100
    n = int(sr * seconds)
    with wave.open(str(path), "wb") as w:
        w.setnchannels(2)
        w.setsampwidth(2)
        w.setframerate(sr)
        frames = bytearray()
        fade = int(sr * 0.8)
        for i in range(n):
            t = i / sr
            env = 0.28
            if i < fade:
                env *= i / fade
            if i > n - fade:
                env *= (n - i) / fade
            l = env * (0.6 * math.sin(2 * math.pi * freq * t) + 0.25 * math.sin(2 * math.pi * freq * 1.5 * t))
            r = env * (0.6 * math.sin(2 * math.pi * freq * 1.002 * t) + 0.25 * math.sin(2 * math.pi * freq * 0.75 * t))
            frames += struct.pack("<hh", int(l * 32767), int(r * 32767))
        w.writeframes(bytes(frames))


def make(wav: Path, dest: Path, meta: dict[str, str], cover: Path | None = None, fmt: str = "mp3") -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    cmd = [FFMPEG, "-y", "-hide_banner", "-loglevel", "error", "-i", str(wav)]
    if cover is not None:
        cmd += ["-i", str(cover)]
    cmd += ["-map", "0:a"]
    if cover is not None:
        cmd += ["-map", "1:v", "-c:v", "mjpeg", "-disposition:v", "attached_pic"]
    for k, v in meta.items():
        cmd += ["-metadata", f"{k}={v}"]
    if fmt == "mp3":
        cmd += ["-c:a", "libmp3lame", "-b:a", "192k", "-id3v2_version", "3"]
    elif fmt == "flac":
        cmd += ["-c:a", "flac", "-compression_level", "0"]
    else:
        raise SystemExit(f"unsupported format {fmt}")
    cmd += [str(dest)]
    subprocess.run(cmd, check=True)


def main() -> int:
    if not ICON.exists():
        print(f"missing icon source: {ICON}", file=sys.stderr)
        return 1
    if OUT.exists():
        shutil.rmtree(OUT)
    OUT.mkdir(parents=True)
    tmp = ROOT / "scripts" / "samples" / "_tmp"
    tmp.mkdir(parents=True, exist_ok=True)

    # square-ish cover
    cover = tmp / "cover.jpg"
    subprocess.run(
        [FFMPEG, "-y", "-hide_banner", "-loglevel", "error", "-i", str(ICON),
         "-vf", "scale=600:600:force_original_aspect_ratio=increase,crop=600:600", "-q:v", "3", str(cover)],
        check=True,
    )

    def wav(name: str, secs: float, freq: float) -> Path:
        p = tmp / name
        tone(p, secs, freq)
        return p

    # Album 1: Chinese pop, mp3, sidecar cover.jpg in folder
    a1 = OUT / "林深 - 琥珀时光"
    make(wav("a1.wav", 26, 220.0), a1 / "01 暮色.mp3", {
        "title": "暮色", "artist": "林深", "album_artist": "林深", "album": "琥珀时光",
        "track": "1/3", "date": "2023", "genre": "流行",
    })
    make(wav("a2.wav", 31, 261.63), a1 / "02 琥珀.mp3", {
        "title": "琥珀", "artist": "林深", "album_artist": "林深", "album": "琥珀时光",
        "track": "2/3", "date": "2023", "genre": "流行", "lyrics": "",
    })
    make(wav("a3.wav", 24, 196.0), a1 / "03 晚风.flac", {
        "title": "晚风", "artist": "林深", "album_artist": "林深", "album": "琥珀时光",
        "track": "3/3", "date": "2023", "genre": "流行",
    }, fmt="flac")
    shutil.copyfile(cover, a1 / "cover.jpg")

    # Album 2: embedded cover, English tags
    a2 = OUT / "Chen Yu - Night Ferry"
    make(wav("b1.wav", 28, 174.61), a2 / "01 Night Ferry.mp3", {
        "title": "Night Ferry", "artist": "Chen Yu", "album_artist": "Chen Yu",
        "album": "Night Ferry", "track": "1/2", "date": "2021", "genre": "Ambient",
    }, cover=cover)
    make(wav("b2.wav", 33, 233.08), a2 / "02 Lantern.mp3", {
        "title": "Lantern", "artist": "Chen Yu", "album_artist": "Chen Yu",
        "album": "Night Ferry", "track": "2/2", "date": "2021", "genre": "Ambient",
    }, cover=cover)

    # Single with local .lrc sidecar (same basename)
    a3 = OUT / "单曲"
    make(wav("c1.wav", 22, 293.66), a3 / "山与海.mp3", {
        "title": "山与海", "artist": "苏禾", "album": "山与海", "track": "1/1", "date": "2019", "genre": "民谣",
    })
    (a3 / "山与海.lrc").write_text(
        "[ti:山与海]\n"
        "[ar:苏禾]\n"
        "[offset:0]\n"
        "[00:00.50]风吹过山岗\n"
        "[00:05.00]海在很远的地方\n"
        "[00:10.00][00:16.50]我们是两粒沙\n"
        "[00:20.00]落在同一片岸上\n",
        encoding="utf-8",
    )

    # Untagged file -> should land in 未知专辑 / 未知艺人
    a4 = OUT / "未整理"
    make(wav("d1.wav", 18, 329.63), a4 / "untagged-demo.mp3", {})

    # Non-audio noise that scanning should ignore
    (OUT / "readme.txt").write_text("not audio\n", encoding="utf-8")

    shutil.rmtree(tmp, ignore_errors=True)
    files = sorted(p.relative_to(OUT).as_posix() for p in OUT.rglob("*") if p.is_file())
    print(f"generated {len(files)} files under {OUT}")
    for f in files:
        print("  " + f)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
