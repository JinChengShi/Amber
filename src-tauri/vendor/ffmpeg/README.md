# Bundled FFmpeg (Windows)

`ffmpeg.exe` in this folder is an **audio-only FFmpeg 7.1** build that Amber compiles into the
Windows executable (`include_bytes!` in `src-tauri/src/lib.rs`). Users do not need to install
FFmpeg: on first start Amber extracts the binary to
`%APPDATA%\app.amber.player\bin\ffmpeg.exe` and uses it when no custom FFmpeg is configured.

- **Size**: ~3.5 MB, statically linked (links only Windows system DLLs: kernel32, msvcrt,
  shell32, bcrypt).
- **SHA-256**: `aabd98ee00d6e28129396d853c22369165273b288d24cb5c16c0059d6d822b65`
- **Components**: FFmpeg 7.1 + libmp3lame (LAME 3.100) + libopus (Opus 1.5.2) + system zlib.
  No GPL components are enabled.
- **Decoders / demuxers**: MP3, FLAC, WAV/W64, Ogg (Vorbis / Opus / FLAC), AAC & ALAC
  (M4A / MP4 / raw AAC), AIFF, APE, WavPack, DSF, MKA (Matroska), WMA/ASF, AC-3/E-AC-3/DTS,
  common PCM formats, JPEG (attached covers).
- **Encoders / muxers**: MP3 (`libmp3lame`, CBR & VBR), AAC (`aac`, `ipod`/M4A), FLAC
  (16/24-bit), Opus (`libopus`), WAV (`pcm_s16le` / `pcm_s24le`).
- **License**: LGPL-2.1-or-later (see `COPYING.LGPLv2.1`); LAME is LGPL, Opus is BSD, zlib is
  zlib-licensed.
- **Rebuild**: `scripts/build_bundled_ffmpeg.sh` downloads the three source tarballs and
  reproduces this binary byte-for-byte (same toolchain/config) so the executable can be
  relinked with a modified FFmpeg as required by the LGPL.
