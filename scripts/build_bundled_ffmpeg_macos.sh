#!/usr/bin/env bash
# Build the audio-only ffmpeg binary that Amber embeds on macOS for one architecture
# (src-tauri/vendor/ffmpeg/macos/<arch>/ffmpeg). Run on macOS with Xcode command line
# tools installed (clang, make, tar, strip, codesign). Builds natively for the host
# architecture when called without arguments.
#
# Usage:
#   ./scripts/build_bundled_ffmpeg_macos.sh                 # host architecture
#   ./scripts/build_bundled_ffmpeg_macos.sh arm64           # Apple Silicon runner
#   ./scripts/build_bundled_ffmpeg_macos.sh x86_64 /tmp/w   # explicit work dir
#
# Licenses: FFmpeg 7.1 LGPL-2.1-or-later (GPL components are NOT enabled), LAME 3.100
# LGPL-2.0, Opus 1.5.2 BSD, zlib. Keep COPYING.LGPLv2.1 next to the bundled binaries and
# keep this script with the source so the binaries can be rebuilt/relinked.
set -euo pipefail

ARCH="${1:-$(uname -m)}"
case "$ARCH" in
  arm64|aarch64) ARCH=arm64 ;;
  x86_64|amd64) ARCH=x86_64 ;;
  *) echo "unsupported arch: $ARCH (expected arm64 or x86_64)" >&2; exit 1 ;;
esac
HOST_ARCH="$(uname -m)"
[ "$HOST_ARCH" = "arm64" ] || HOST_ARCH=x86_64
CROSS=0
if [ "$ARCH" != "$HOST_ARCH" ]; then
  # The Xcode SDK is universal: an Intel host can build the arm64 slice with clang -arch.
  if [ "$HOST_ARCH" = "x86_64" ] && [ "$ARCH" = "arm64" ]; then
    CROSS=1
  else
    echo "unsupported cross build: host=$HOST_ARCH target=$ARCH" >&2
    exit 1
  fi
fi
if [ "$CROSS" = 1 ]; then
  AUTOCONF_ARGS="--host=aarch64-apple-darwin --build=x86_64-apple-darwin"
  export CC="clang -arch arm64" CXX="clang++ -arch arm64"
  export CFLAGS="-arch arm64" LDFLAGS="-arch arm64"
  FF_CROSS="--enable-cross-compile --arch=arm64 --target-os=darwin --cc=clang"
  FF_CFLAGS="-I$PREFIX/include -arch arm64"
  FF_LDFLAGS="-L$PREFIX/lib -arch arm64"
else
  AUTOCONF_ARGS=""
  FF_CROSS=""
  FF_CFLAGS="-I$PREFIX/include"
  FF_LDFLAGS="-L$PREFIX/lib"
fi

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="${2:-$ROOT/target/ffmpeg-macos-$ARCH}"
PREFIX="$WORK/prefix"
SRC="$WORK/src"
OUT="$ROOT/src-tauri/vendor/ffmpeg/macos/$ARCH"
mkdir -p "$SRC" "$PREFIX" "$OUT"
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-11.0}"
JOBS="$(sysctl -n hw.ncpu 2>/dev/null || echo 4)"

# FFmpeg's configure locates LAME / Opus through pkg-config. Plain macOS has no pkg-config,
# so provide a tiny shim for exactly the two static libraries we build ourselves; this also
# keeps CI (which does ship pkg-config) on the same flags.
mkdir -p "$WORK/tools"
cat > "$WORK/tools/pkg-config" <<EOF
#!/bin/sh
# Minimal pkg-config stand-in for the bundled LAME and Opus static libs.
LIBDIR="$PREFIX/lib"
INCDIR="$PREFIX/include"
mode=""
pkg=""
for a in "\$@"; do
  case "\$a" in
    --exists) mode=exists ;;
    --cflags) mode=cflags ;;
    --libs) mode=libs ;;
    --modversion) mode=ver ;;
    --atleast-version=*|--exact-version=*|--max-version=*) mode=vercheck ;;
    --version) echo "pkg-config 0.29.2 (amber shim)"; exit 0 ;;
    --*) ;;
    *) pkg="\$a" ;;
  esac
done
case "\$pkg" in
  lame) lib="-lmp3lame"; ver="3.100" ;;
  opus) lib="-lopus"; ver="1.5.2" ;;
  *) exit 1 ;;
esac
case "\$mode" in
  exists|vercheck) exit 0 ;;
  cflags) echo "-I\$INCDIR -I\$INCDIR/opus" ;;
  libs) echo "-L\$LIBDIR \$lib" ;;
  ver) echo "\$ver" ;;
esac
exit 0
EOF
chmod +x "$WORK/tools/pkg-config"
export PATH="$WORK/tools:$PATH"
cd "$SRC"

# ---------------------------------------------------------------- sources
[ -f ffmpeg-7.1.tar.xz ] || curl -fsSL -o ffmpeg-7.1.tar.xz https://ffmpeg.org/releases/ffmpeg-7.1.tar.xz
[ -f opus-1.5.2.tar.gz ] || curl -fsSL -o opus-1.5.2.tar.gz https://downloads.xiph.org/releases/opus/opus-1.5.2.tar.gz
[ -f lame-3.100.tar.gz ] || curl -fsSL -o lame-3.100.tar.gz https://downloads.sourceforge.net/project/lame/lame/3.100/lame-3.100.tar.gz
[ -d ffmpeg-7.1 ] || tar xJf ffmpeg-7.1.tar.xz
[ -d opus-1.5.2 ] || tar xzf opus-1.5.2.tar.gz
[ -d lame-3.100 ] || tar xzf lame-3.100.tar.gz

# ---------------------------------------------------------------- opus (BSD), static
cd "$SRC/opus-1.5.2"
[ -f Makefile ] || ./configure $AUTOCONF_ARGS --prefix="$PREFIX" --disable-shared --enable-static \
  --disable-doc --disable-extra-programs
make -j"$JOBS"
make install

# ---------------------------------------------------------------- LAME 3.100 (LGPL), static
cd "$SRC/lame-3.100"
[ -f Makefile ] || ./configure $AUTOCONF_ARGS --prefix="$PREFIX" --disable-shared --enable-static \
  --disable-frontend --disable-decoder --disable-gtktest
make -j"$JOBS"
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
# Link the static LAME / Opus archives from $PREFIX; everything else comes from the
# macOS SDK. x86_64 skips nasm assembly so the build only needs the Xcode toolchain.
export PKG_CONFIG_PATH="$PREFIX/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
X86ASM=""
[ "$ARCH" = "x86_64" ] && X86ASM="--disable-x86asm"
cd "$SRC/ffmpeg-7.1"
[ -f config.h ] || ./configure \
  --prefix="$WORK/out" \
  --disable-everything \
  --disable-doc --disable-debug --disable-network --disable-autodetect \
  --disable-avdevice --disable-swscale --disable-ffplay --disable-ffprobe \
  $FF_CROSS $X86ASM \
  --enable-small \
  --enable-zlib \
  --enable-libmp3lame --enable-libopus \
  --extra-cflags="$FF_CFLAGS" \
  --extra-ldflags="$FF_LDFLAGS" \
  --enable-protocol=file,pipe \
  --enable-demuxer=mp3,flac,wav,w64,ogg,aac,loas,mov,aiff,ape,wv,dsf,matroska,asf,image2,image_jpeg_pipe \
  --enable-decoder=mp3,mp3float,flac,aac,aac_latm,alac,vorbis,opus,ape,wavpack,dsd_lsbf,dsd_msbf,dsd_lsbf_planar,dsd_msbf_planar,wmav1,wmav2,wmapro,wmalossless,wmavoice,ac3,eac3,dca,pcm_s16le,pcm_s16be,pcm_s24le,pcm_s24be,pcm_s32le,pcm_s32be,pcm_f32le,pcm_f32be,pcm_f64le,pcm_f64be,pcm_u8,pcm_s8,pcm_alaw,pcm_mulaw,pcm_s16le_planar,pcm_s24le_planar,pcm_s32le_planar,mjpeg \
  --enable-encoder=libmp3lame,aac,flac,libopus,pcm_s16le,pcm_s24le \
  --enable-muxer=mp3,ipod,flac,opus,wav \
  --enable-parser=aac,aac_latm,ac3,dca,flac,mpegaudio,opus,vorbis,mjpeg \
  --enable-bsf=aac_adtstoasc,opus_metadata,extract_extradata \
  --enable-filter=aresample,anull,aformat,volume,loudnorm
make -j"$JOBS"

# Strip symbols, then ad-hoc sign (Apple Silicon refuses unsigned binaries).
BIN="$SRC/ffmpeg-7.1/ffmpeg"
strip "$BIN"
codesign --force --sign - "$BIN"
codesign --verify --verbose=2 "$BIN" 2>&1 | tail -2 || true
cp "$BIN" "$OUT/ffmpeg"
chmod 755 "$OUT/ffmpeg"
lipo -info "$OUT/ffmpeg" 2>/dev/null || true
ls -lh "$OUT/ffmpeg"
shasum -a 256 "$OUT/ffmpeg"
echo "Done. Bundled macOS ffmpeg written to $OUT/ffmpeg"
