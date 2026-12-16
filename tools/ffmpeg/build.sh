#!/bin/sh
# Builds the small FFmpeg that Open TDLM ships to decode the game's videos (Indeo Video 5 in AVI).
#
# It is an LGPL build (no --enable-gpl, no --enable-nonfree, no external libraries) with only what
# the game asks of it (crates/lm24-data/src/video_avi.rs): read an AVI file, decode Indeo 5, raw
# video and 8/16-bit PCM, and write raw RGBA frames and 16-bit PCM to a pipe.
#
# Runs on Linux (the release workflow uses Ubuntu) with a MinGW-w64 cross compiler:
#
#   CROSS=x86_64-w64-mingw32- tools/ffmpeg/build.sh <work folder> <output folder>
#
# The output folder receives:
#   ffmpeg/ffmpeg.exe          the program (static: no DLLs)
#   ffmpeg/COPYING.LGPLv2.1    FFmpeg's licence
#   ffmpeg/README.txt          version, source and the exact configure line
#   ffmpeg-<version>.tar.xz    the unmodified source the program was built from
set -eu

VERSION=9.1
SHA256=1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433
URL="https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz"
CROSS="${CROSS:-x86_64-w64-mingw32-}"
# The compiler for the build machine itself (configure checks it). Empty: configure's default.
HOST_CC="${HOST_CC:-}"

[ $# -eq 2 ] || { echo "usage: $0 <work folder> <output folder>" >&2; exit 2; }
mkdir -p "$1" "$2"
WORK=$(cd "$1" && pwd)
OUT=$(cd "$2" && pwd)
TARBALL="$WORK/ffmpeg-$VERSION.tar.xz"

[ -f "$TARBALL" ] || curl -sSfL -o "$TARBALL" "$URL"
echo "$SHA256  $TARBALL" | sha256sum -c -

rm -rf "$WORK/ffmpeg-$VERSION"
tar -xJf "$TARBALL" -C "$WORK"
cd "$WORK/ffmpeg-$VERSION"

set -- \
    --target-os=mingw32 --arch=x86_64 --enable-cross-compile --cross-prefix="$CROSS" \
    --pkg-config=false --extra-ldflags=-static \
    --disable-everything --disable-autodetect --disable-x86asm \
    --disable-doc --disable-debug --disable-network \
    --disable-ffplay --disable-ffprobe --disable-avdevice \
    --enable-protocol=file,pipe \
    --enable-demuxer=avi \
    --enable-decoder=indeo5,rawvideo,pcm_u8,pcm_s16le \
    --enable-encoder=rawvideo,pcm_s16le \
    --enable-muxer=rawvideo,pcm_s16le \
    --enable-filter=scale,format,null,aformat,aresample,anull
[ -z "$HOST_CC" ] || set -- "$@" --host-cc="$HOST_CC"
./configure "$@"
make -j"$(nproc)"

mkdir -p "$OUT/ffmpeg"
cp ffmpeg.exe "$OUT/ffmpeg/ffmpeg.exe"
cp COPYING.LGPLv2.1 "$OUT/ffmpeg/COPYING.LGPLv2.1"
cp "$TARBALL" "$OUT/ffmpeg-$VERSION.tar.xz"
{
    echo "This folder holds FFmpeg $VERSION (https://ffmpeg.org), which Open TDLM uses to decode the"
    echo "videos of the original game. FFmpeg is licensed under the GNU Lesser General Public License"
    echo "version 2.1 or later (COPYING.LGPLv2.1). It is a separate program: Open TDLM runs it and reads"
    echo "its output."
    echo
    echo "Source: ffmpeg-$VERSION.tar.xz, unmodified, published with each Open TDLM release and at"
    echo "$URL"
    echo "SHA-256 of the source: $SHA256"
    echo
    echo "Built by tools/ffmpeg/build.sh of Open TDLM with $(${CROSS}gcc --version | head -n 1)"
    echo "and this configure line:"
    echo
    echo "./configure $*"
} | sed 's/$/\r/' > "$OUT/ffmpeg/README.txt"
echo "built $OUT/ffmpeg/ffmpeg.exe"
