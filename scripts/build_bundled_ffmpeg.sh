#!/usr/bin/env bash
# Build the audio-only, statically linked ffmpeg.exe that Amber embeds on Windows
# (src-tauri/vendor/ffmpeg/ffmpeg.exe). Run from an MSYS2 MINGW64 shell.
#
# Prerequisites: MSYS2 MINGW64 toolchain (gcc, make, pkg-config, zlib headers/libs)
# and network access for the source tarballs. Usage:
#   ./scripts/build_bundled_ffmpeg.sh /e/ffbuild
#
# Output: <workdir>/ffmpeg-audio.exe  (~3.5 MB; copy to src-tauri/vendor/ffmpeg/ffmpeg.exe)
#
# Licenses: FFmpeg 7.1 LGPL-2.1-or-later (GPL components are NOT enabled), LAME 3.100
# LGPL-2.0, Opus 1.5.2 BSD, zlib. Keep COPYING.LGPLv2.1 next to the bundled binary and
# keep this script with the source so the binary can be rebuilt/relinked.
set -euo pipefail

WORK="${1:-$(pwd)/ffbuild}"
PREFIX="$WORK/prefix"
SRC="$WORK/src"
mkdir -p "$SRC" "$PREFIX"
cd "$SRC"

# ---------------------------------------------------------------- sources
[ -f ffmpeg-7.1.tar.xz ] || curl -L -o ffmpeg-7.1.tar.xz https://ffmpeg.org/releases/ffmpeg-7.1.tar.xz
[ -f opus-1.5.2.tar.gz ] || curl -L -o opus-1.5.2.tar.gz https://downloads.xiph.org/releases/opus/opus-1.5.2.tar.gz
[ -f lame-3.100.tar.gz ] || curl -L -o lame-3.100.tar.gz https://downloads.sourceforge.net/project/lame/lame/3.100/lame-3.100.tar.gz
[ -d ffmpeg-7.1 ] || tar xJf ffmpeg-7.1.tar.xz
[ -d opus-1.5.2 ] || tar xzf opus-1.5.2.tar.gz
[ -d lame-3.100 ] || tar xzf lame-3.100.tar.gz

# ---------------------------------------------------------------- opus (BSD), static
cd "$SRC/opus-1.5.2"
./configure --prefix="$PREFIX" --disable-shared --enable-static --disable-doc \
  --disable-extra-programs --disable-hardening --disable-stack-protector
# Opus still injects -D_FORTIFY_SOURCE=2 on mingw, which references __memcpy_chk from libssp
# and breaks static linking of dependent programs. Strip it from the generated Makefile.
sed -i 's/ -D_FORTIFY_SOURCE=2//g' Makefile
make -j"$(nproc)"
make install

# ---------------------------------------------------------------- LAME 3.100 (LGPL), static
cd "$SRC/lame-3.100"
./configure --prefix="$PREFIX" --disable-shared --enable-static --disable-frontend \
  --disable-decoder --disable-gtktest
make -j"$(nproc)"
make install

# LAME 3.100 does not install a pkg-config file; provide a minimal one for FFmpeg.
cat > "$PREFIX/lib/pkgconfig/lame.pc" <<EOF
prefix=$PREFIX
exec_prefix=\${prefix}
libdir=\${exec_prefix}/lib
includedir=\${prefix}/include

Name: lame
Description: LAME MP3 encoding library
Version: 3.100
Libs: -L\${libdir} -lmp3lame
Libs.private: -lm
Cflags: -I\${includedir}
EOF

# ---------------------------------------------------------------- FFmpeg 7.1 audio-only
export PKG_CONFIG_PATH="$PREFIX/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
cd "$SRC/ffmpeg-7.1"
make distclean >/dev/null 2>&1 || true
./configure \
  --prefix="$WORK/out" \
  --disable-everything \
  --disable-doc --disable-debug --disable-network --disable-autodetect \
  --disable-avdevice --disable-swscale --disable-ffplay --disable-ffprobe \
  --enable-small \
  --enable-zlib \
  --enable-libmp3lame --enable-libopus \
  --extra-cflags="-I$PREFIX/include" \
  --extra-ldflags="-L$PREFIX/lib -static" \
  --enable-protocol=file,pipe \
  --enable-demuxer=mp3,flac,wav,w64,ogg,aac,loas,mov,aiff,ape,wv,dsf,matroska,asf,image2,image_jpeg_pipe \
  --enable-decoder=mp3,mp3float,flac,aac,aac_latm,alac,vorbis,opus,ape,wavpack,dsd_lsbf,dsd_msbf,dsd_lsbf_planar,dsd_msbf_planar,wmav1,wmav2,wmapro,wmalossless,wmavoice,ac3,eac3,dca,pcm_s16le,pcm_s16be,pcm_s24le,pcm_s24be,pcm_s32le,pcm_s32be,pcm_f32le,pcm_f32be,pcm_f64le,pcm_f64be,pcm_u8,pcm_s8,pcm_alaw,pcm_mulaw,pcm_s16le_planar,pcm_s24le_planar,pcm_s32le_planar,mjpeg \
  --enable-encoder=libmp3lame,aac,flac,libopus,pcm_s16le,pcm_s24le \
  --enable-muxer=mp3,ipod,flac,opus,wav \
  --enable-parser=aac,aac_latm,ac3,dca,flac,mpegaudio,opus,vorbis,mjpeg \
  --enable-bsf=aac_adtstoasc,opus_metadata,extract_extradata \
  --enable-filter=aresample,anull,aformat,volume,loudnorm
make -j"$(nproc)"
cp ffmpeg.exe "$WORK/ffmpeg-audio.exe"
ls -la "$WORK/ffmpeg-audio.exe"
echo "Done. Copy $WORK/ffmpeg-audio.exe to src-tauri/vendor/ffmpeg/ffmpeg.exe"
