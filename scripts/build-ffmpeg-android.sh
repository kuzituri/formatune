#!/usr/bin/env bash
set -euo pipefail

# Build audio-full static FFmpeg libraries (libavformat, libavcodec, libswresample, libavutil)
# for Android NDK ABIs (arm64-v8a, x86_64).
# Output: rust/prebuilt/ffmpeg/<abi>/{include,lib}

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

FFMPEG_VERSION="${FFMPEG_VERSION:-7.1.1}"
API_LEVEL="${API_LEVEL:-26}"
ABIS="${ABIS:-arm64-v8a x86_64}"
OUT_ROOT="${FFMPEG_OUT_ROOT:-$REPO_ROOT/rust/prebuilt/ffmpeg}"
CACHE_DIR="${FFMPEG_CACHE_DIR:-/tmp/formatune-ffmpeg-build}"
FORCE_REBUILD="${FORCE_REBUILD:-0}"

if [ -z "${ANDROID_NDK_HOME:-}" ]; then
  echo "ERROR: ANDROID_NDK_HOME is not set." >&2
  exit 1
fi

HOST_TAG="linux-x86_64"
if [ "$(uname -s)" = "Darwin" ]; then
  HOST_TAG="darwin-x86_64"
fi

TOOLCHAIN="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/$HOST_TAG"
if [ ! -d "$TOOLCHAIN" ]; then
  echo "ERROR: NDK LLVM toolchain not found at $TOOLCHAIN" >&2
  exit 1
fi

# Check if all ABIs are already built
ALL_BUILT=1
for ABI in $ABIS; do
  for LIB in libavformat.a libavcodec.a libswresample.a libavutil.a; do
    if [ ! -f "$OUT_ROOT/$ABI/lib/$LIB" ]; then
      ALL_BUILT=0
    fi
  done
done
if [ "$ALL_BUILT" = "1" ] && [ "$FORCE_REBUILD" != "1" ]; then
  echo "FFmpeg prebuilt libraries already exist in $OUT_ROOT (set FORCE_REBUILD=1 to rebuild)."
  exit 0
fi

mkdir -p "$CACHE_DIR"
TARBALL="$CACHE_DIR/ffmpeg-${FFMPEG_VERSION}.tar.xz"
SRC_DIR="$CACHE_DIR/ffmpeg-${FFMPEG_VERSION}"

if [ ! -f "$TARBALL" ]; then
  echo "Downloading FFmpeg ${FFMPEG_VERSION}..."
  curl -fL --retry 3 "https://ffmpeg.org/releases/ffmpeg-${FFMPEG_VERSION}.tar.xz" -o "$TARBALL"
fi

if [ ! -d "$SRC_DIR" ]; then
  echo "Extracting FFmpeg ${FFMPEG_VERSION}..."
  tar -xf "$TARBALL" -C "$CACHE_DIR"
fi

# Extract all native audio decoders from FFmpeg's allcodecs.c + codec_desc.c
AUDIO_DECODERS="$(python3 - "$SRC_DIR" <<'PY'
import re, sys, pathlib

src = pathlib.Path(sys.argv[1])
allcodecs = (src / "libavcodec" / "allcodecs.c").read_text(encoding="utf-8", errors="ignore")
codec_desc = (src / "libavcodec" / "codec_desc.c").read_text(encoding="utf-8", errors="ignore")

# 1. Find all AV_CODEC_ID_* with AVMEDIA_TYPE_AUDIO
audio_ids = set()
audio_names = set()
for block in re.split(r'\{\s*\.id\s*=\s*', codec_desc)[1:]:
    m_id = re.match(r'(AV_CODEC_ID_[A-Z0-9_]+)', block)
    m_type = re.search(r'\.type\s*=\s*(AVMEDIA_TYPE_[A-Z]+)', block)
    m_name = re.search(r'\.name\s*=\s*"([^"]+)"', block)
    if m_id and m_type and m_type.group(1) == "AVMEDIA_TYPE_AUDIO":
        cid = m_id.group(1).replace("AV_CODEC_ID_", "").lower()
        audio_ids.add(cid)
        if m_name:
            audio_names.add(m_name.group(1).lower())

# 2. Collect all native decoders from allcodecs.c that belong to audio
decoders = re.findall(r'extern\s+const\s+FFCodec\s+ff_([a-z0-9_]+)_decoder;', allcodecs)
skip_suffixes = ("_mediacodec", "_at", "_mf", "_cuvid", "_qsv", "_v4l2m2m", "_omx", "_rkmpp", "_amf", "_nvdec", "_vaapi", "_vdpau", "_videotoolbox", "_dxva2", "_d3d11va")

selected = []
for dec in decoders:
    if dec.startswith("lib") or dec.endswith(skip_suffixes):
        continue
    # Match exact codec id/name or common audio prefixes/variants (e.g. mp3float, pcm_*, adpcm_*, aac_fixed, etc.)
    base = re.sub(r'(float|fixed|_latm|_adu|_on2)$', '', dec)
    if (
        dec in audio_ids
        or dec in audio_names
        or base in audio_ids
        or base in audio_names
        or dec.startswith(("pcm_", "adpcm_", "dpcm_", "g72", "amr", "aac", "mp1", "mp2", "mp3", "wma", "atrac", "xma", "binkaudio", "flac", "alac", "opus", "vorbis", "ac3", "eac3", "dca", "ape", "wavpack", "tta", "tak", "cook", "sipr", "ralf", "imc", "iac", "mlp", "truehd", "speex", "gsm", "ilbc", "s302m", "dsd_", "dst", "evrc", "qcelp", "qdm", "ra_", "real_", "shorten", "sonic", "twinvq", "vmdaudio", "westwood_snd1", "ws_snd1", "mace", "metasound", "musepack", "mpc", "nellymoser", "on2avc", "paf_audio", "qoa", "roq_dpcm", "sdx2_dpcm", "sol_dpcm", "xan_dpcm", "truespeech", "vima", "wavarc", "aptx", "sbc", "lc3", "dfpwm", "bonk", "ftr", "misc4", "osq", "rka", "wady_dpcm", "cbd2_dpcm"))
    ):
        selected.append(dec)

print(",".join(sorted(set(selected))))
PY
)"

echo "Selected $(echo "$AUDIO_DECODERS" | tr ',' '\n' | wc -l) audio decoders."

JOBS="$(nproc 2>/dev/null || echo 4)"

for ABI in $ABIS; do
  case "$ABI" in
    arm64-v8a)
      ARCH="aarch64"
      CPU="armv8-a"
      TARGET_TRIPLE="aarch64-linux-android"
      EXTRA_FLAGS="--enable-neon"
      ;;
    x86_64)
      ARCH="x86_64"
      CPU="x86-64"
      TARGET_TRIPLE="x86_64-linux-android"
      if command -v nasm >/dev/null 2>&1 || command -v yasm >/dev/null 2>&1; then
        EXTRA_FLAGS=""
      else
        EXTRA_FLAGS="--disable-x86asm"
      fi
      ;;
    *)
      echo "ERROR: Unsupported ABI: $ABI" >&2
      exit 1
      ;;
  esac

  PREFIX="$OUT_ROOT/$ABI"
  BUILD_DIR="$CACHE_DIR/build-$ABI"
  rm -rf "$BUILD_DIR" "$PREFIX"
  mkdir -p "$BUILD_DIR" "$PREFIX"

  CC="$TOOLCHAIN/bin/${TARGET_TRIPLE}${API_LEVEL}-clang"
  CXX="$TOOLCHAIN/bin/${TARGET_TRIPLE}${API_LEVEL}-clang++"
  AR="$TOOLCHAIN/bin/llvm-ar"
  RANLIB="$TOOLCHAIN/bin/llvm-ranlib"
  STRIP="$TOOLCHAIN/bin/llvm-strip"
  NM="$TOOLCHAIN/bin/llvm-nm"

  echo "=== Building FFmpeg ${FFMPEG_VERSION} (audio-full) for ${ABI} ==="
  pushd "$BUILD_DIR" >/dev/null

  "$SRC_DIR/configure" \
    --prefix="$PREFIX" \
    --target-os=android \
    --arch="$ARCH" \
    --cpu="$CPU" \
    --enable-cross-compile \
    --cc="$CC" \
    --cxx="$CXX" \
    --ar="$AR" \
    --ranlib="$RANLIB" \
    --strip="$STRIP" \
    --nm="$NM" \
    --sysroot="$TOOLCHAIN/sysroot" \
    --extra-cflags="-O3 -fPIC -DANDROID" \
    --enable-static \
    --disable-shared \
    --enable-pic \
    --disable-programs \
    --disable-doc \
    --disable-debug \
    --disable-symver \
    --disable-avdevice \
    --disable-avfilter \
    --disable-swscale \
    --disable-postproc \
    --disable-network \
    --disable-autodetect \
    --disable-encoders \
    --disable-muxers \
    --disable-bsfs \
    --disable-protocols \
    --disable-indevs \
    --disable-outdevs \
    --disable-hwaccels \
    --disable-decoders \
    --enable-decoder="$AUDIO_DECODERS" \
    --enable-demuxers \
    --enable-parsers \
    --enable-zlib \
    $EXTRA_FLAGS

  make -j"$JOBS"
  make install

  popd >/dev/null
  echo "=== Built ${ABI}: ==="
  ls -lh "$PREFIX/lib/"*.a
done

echo "All FFmpeg Android static libraries built successfully in $OUT_ROOT"