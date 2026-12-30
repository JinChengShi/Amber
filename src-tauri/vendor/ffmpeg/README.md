# Bundled FFmpeg (Windows & macOS)

`ffmpeg.exe` (Windows) and `macos/<arch>/ffmpeg` (Apple Silicon / Intel) in this folder are
**audio-only FFmpeg 7.1** builds that Amber compiles into the executable (`include_bytes!` in
`src-tauri/src/lib.rs`). Users do not need to install FFmpeg: on first start Amber extracts the
binary to `%APPDATA%\app.amber.player\bin\ffmpeg.exe` (Windows) or
`~/Library/Application Support/app.amber.player/bin/ffmpeg` (macOS) and uses it when no custom
FFmpeg is configured. Each macOS slice of the universal app embeds the binary for its own
architecture.

## macOS builds

`macos/arm64/ffmpeg` and `macos/x86_64/ffmpeg` are produced by
`scripts/build_bundled_ffmpeg_macos.sh` (same components and configure switches as Windows, with
`--disable-x86asm` on Intel, linked against the macOS SDK plus static LAME / Opus, stripped and
ad-hoc signed). The script builds x86_64 natively and can cross-compile the arm64 slice with
`clang -arch arm64` on an Intel Mac. CI rebuilds, smoke-tests and publishes both with
`.github/workflows/ffmpeg-macos.yml`.

- **macOS x86_64**: 3.23 MB, SHA-256 `0fe94a011a64c0c74a3557f5dcd44dcd5c7ab6b6db03e1fafe6c97927fa22688`
- **macOS arm64**: 3.13 MB, SHA-256 `fd24f2cb6053da45bb7f7a581337eeaf3d5a902169326d4289b328b174e71c56`

## Windows build

- **Windows size**: ~3.6 MB, statically linked (links only Windows system DLLs: kernel32, msvcrt,
  shell32, bcrypt).
- **Windows SHA-256**: `910ff4ca2bda656c61636dbcf648d53db00d616acf1b526a26c701f8d62d8db0`
- **Components**: FFmpeg 7.1 + libmp3lame (LAME 3.100) + libopus (Opus 1.5.2) + system zlib.
  No GPL components are enabled.
- **Decoders / demuxers**: MP3, FLAC, WAV/W64, Ogg (Vorbis / Opus / FLAC), AAC & ALAC
  (M4A / MP4 / raw AAC), AIFF, APE, WavPack, DSF, MKA (Matroska), WMA/ASF, AC-3/E-AC-3/DTS,
  common PCM formats, JPEG (attached covers).
- **Encoders / muxers**: MP3 (`libmp3lame`, CBR & VBR), AAC (`aac`, `ipod`/M4A), FLAC
  (16/24-bit), Opus (`libopus`), WAV (`pcm_s16le` / `pcm_s24le`).
- **Filters**: `aresample`, `anull`, `aformat`, `volume`, `loudnorm` (used by transcode export
  for the volume multiplier and EBU R128 loudness normalization).
- **License**: LGPL-2.1-or-later (see `COPYING.LGPLv2.1`); LAME is LGPL, Opus is BSD, zlib is
  zlib-licensed.
- **Rebuild (Windows)**: `scripts/build_bundled_ffmpeg.sh` downloads the three source tarballs and
  reproduces this binary byte-for-byte (same toolchain/config) so the executable can be
  relinked with a modified FFmpeg as required by the LGPL.
