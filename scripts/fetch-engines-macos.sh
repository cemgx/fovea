#!/usr/bin/env bash
# =============================================================================
# Fovea Engine Fetcher for macOS (Apple Silicon / Metal + MoltenVK)
#
# Idempotently downloads, SHA-256 verifies, and extracts pinned AI engines and
# BSD-3-Clause ncnn models for Fovea on macOS (e.g., Mac mini M4 / M1-M4):
#   - upscayl-bin 20251207-174704 (macOS universal Metal/MoltenVK) -> <TargetDir>/upscayl-bin/
#   - Real-ESRGAN v0.2.5.0 BSD-3 ncnn models (10 files)            -> <TargetDir>/models/
#
# Also checks for Homebrew/PATH `ffmpeg` & `ffprobe` (and `hevc_videotoolbox`).
#
# Usage:
#   ./scripts/fetch-engines-macos.sh [TARGET_DIR] [--cache-dir DIR] [--force] [--clean-cache]
#
# Examples:
#   ./scripts/fetch-engines-macos.sh
#   ./scripts/fetch-engines-macos.sh "$HOME/Tools" --clean-cache
#   ./scripts/fetch-engines-macos.sh "./src-tauri/sidecars" --force
# =============================================================================
set -euo pipefail

TARGET_DIR="${HOME}/Tools"
CACHE_DIR=""
FORCE=0
CLEAN_CACHE=0

POSITIONAL_SET=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --target-dir)
      TARGET_DIR="$2"
      POSITIONAL_SET=1
      shift 2
      ;;
    --cache-dir)
      CACHE_DIR="$2"
      shift 2
      ;;
    --force|-f)
      FORCE=1
      shift
      ;;
    --clean-cache)
      CLEAN_CACHE=1
      shift
      ;;
    -h|--help)
      sed -n '2,20p' "$0"
      exit 0
      ;;
    -*)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
    *)
      if [[ "$POSITIONAL_SET" -eq 0 ]]; then
        TARGET_DIR="$1"
        POSITIONAL_SET=1
      else
        echo "Unexpected positional argument: $1" >&2
        exit 1
      fi
      shift
      ;;
  esac
done

if [[ -z "$CACHE_DIR" ]]; then
  CACHE_DIR="${TARGET_DIR}/downloads"
fi

# Pinned official GitHub releases (verified SHA-256 digests & exact byte lengths)
UPSCAYL_ID="upscayl-bin-macos"
UPSCAYL_VERSION="20251207-174704"
UPSCAYL_ARCHIVE="upscayl-bin-20251207-174704-macos.zip"
UPSCAYL_URL="https://github.com/upscayl/upscayl-ncnn/releases/download/20251207-174704/upscayl-bin-20251207-174704-macos.zip"
UPSCAYL_SHA256="277419791281a56eae0c739c70120b974d7267cf7c2de8e86dc09798d4b314db"
UPSCAYL_SIZE=9338240

MODELS_ID="realesrgan-models"
MODELS_VERSION="v0.2.5.0-20220424"
MODELS_ARCHIVE="realesrgan-ncnn-vulkan-20220424-windows.zip"
MODELS_URL="https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/realesrgan-ncnn-vulkan-20220424-windows.zip"
MODELS_SHA256="abc02804e17982a3be33675e4d471e91ea374e65b70167abc09e31acb412802d"
MODELS_SIZE=45474481

ALLOWED_MODELS=(
  "realesrgan-x4plus.bin"
  "realesrgan-x4plus.param"
  "realesrgan-x4plus-anime.bin"
  "realesrgan-x4plus-anime.param"
  "realesr-animevideov3-x2.bin"
  "realesr-animevideov3-x2.param"
  "realesr-animevideov3-x3.bin"
  "realesr-animevideov3-x3.param"
  "realesr-animevideov3-x4.bin"
  "realesr-animevideov3-x4.param"
)

require_cmd() {
  if ! command -v "$1" >/dev/null 2>&1; then
    echo "Error: required command '$1' not found in PATH." >&2
    exit 1
  fi
}

require_cmd curl
require_cmd unzip

sha256_lower() {
  local file="$1"
  if command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$file" | awk '{print tolower($1)}'
  elif command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$file" | awk '{print tolower($1)}'
  else
    echo "Error: neither 'shasum' nor 'sha256sum' found." >&2
    exit 1
  fi
}

file_size_bytes() {
  local file="$1"
  if stat -f%z "$file" >/dev/null 2>&1; then
    stat -f%z "$file"
  else
    stat -c%s "$file"
  fi
}

download_verified() {
  local url="$1"
  local archive_path="$2"
  local expected_sha="$3"
  local expected_size="$4"
  local archive_name
  archive_name="$(basename "$archive_path")"

  if [[ -f "$archive_path" ]]; then
    local existing_sha
    existing_sha="$(sha256_lower "$archive_path")"
    if [[ "$existing_sha" == "$expected_sha" ]]; then
      echo "  [cache] ${archive_name} SHA-256 verified (${existing_sha})"
      return 0
    fi
    echo "  [cache] Hash mismatch on cached ${archive_name} (got ${existing_sha}); re-downloading."
    rm -f "$archive_path"
  fi

  local part_path="${archive_path}.part"
  rm -f "$part_path"

  echo "  [download] ${url}"
  curl -fL --retry 3 --retry-delay 2 -o "$part_path" "$url"

  local actual_size
  actual_size="$(file_size_bytes "$part_path")"
  if [[ "$actual_size" -ne "$expected_size" ]]; then
    rm -f "$part_path"
    echo "Error: size mismatch for ${archive_name}: expected ${expected_size} bytes, got ${actual_size} bytes." >&2
    exit 1
  fi

  local actual_sha
  actual_sha="$(sha256_lower "$part_path")"
  if [[ "$actual_sha" != "$expected_sha" ]]; then
    rm -f "$part_path"
    echo "Error: SHA-256 mismatch for ${archive_name}: expected ${expected_sha}, got ${actual_sha}." >&2
    exit 1
  fi

  mv -f "$part_path" "$archive_path"
  echo "  [verified] SHA-256 OK (${actual_sha}, ${actual_size} bytes)"
}

marker_matches() {
  local marker="$1"
  local expected_sha="$2"
  [[ -f "$marker" ]] && grep -q "\"sha256\": \"${expected_sha}\"" "$marker"
}

write_marker() {
  local dest_dir="$1"
  local id="$2"
  local version="$3"
  local url="$4"
  local sha="$5"
  local size="$6"
  local license="$7"
  local ts
  ts="$(date -u +"%Y-%m-%dT%H:%M:%SZ")"
  cat > "${dest_dir}/.fovea-component.json" <<EOF
{
  "id": "${id}",
  "version": "${version}",
  "url": "${url}",
  "sha256": "${sha}",
  "size": ${size},
  "license": "${license}",
  "installedAt": "${ts}"
}
EOF
}

mkdir -p "$TARGET_DIR" "$CACHE_DIR"
echo "Fovea macOS Engine Fetcher -> TargetDir: ${TARGET_DIR}"

# ---- 1. upscayl-bin (macOS universal Metal/MoltenVK) ----
UPSCAYL_DEST="${TARGET_DIR}/upscayl-bin"
echo ""
echo "[${UPSCAYL_ID} ${UPSCAYL_VERSION}]"
if [[ "$FORCE" -eq 0 && -x "${UPSCAYL_DEST}/upscayl-bin" ]] && marker_matches "${UPSCAYL_DEST}/.fovea-component.json" "$UPSCAYL_SHA256"; then
  echo "  [skip] Already installed and matches pinned version/SHA-256 at ${UPSCAYL_DEST}"
else
  UPSCAYL_ZIP="${CACHE_DIR}/${UPSCAYL_ARCHIVE}"
  download_verified "$UPSCAYL_URL" "$UPSCAYL_ZIP" "$UPSCAYL_SHA256" "$UPSCAYL_SIZE"

  mkdir -p "$UPSCAYL_DEST"
  echo "  [extract] -> ${UPSCAYL_DEST}"
  unzip -j -o -q "$UPSCAYL_ZIP" -d "$UPSCAYL_DEST"
  chmod +x "${UPSCAYL_DEST}/upscayl-bin"
  if command -v xattr >/dev/null 2>&1; then
    xattr -d com.apple.quarantine "${UPSCAYL_DEST}/upscayl-bin" 2>/dev/null || true
  fi
  write_marker "$UPSCAYL_DEST" "$UPSCAYL_ID" "$UPSCAYL_VERSION" "$UPSCAYL_URL" "$UPSCAYL_SHA256" "$UPSCAYL_SIZE" "MIT / AGPL-3.0 (upscayl-ncnn)"

  if [[ "$CLEAN_CACHE" -eq 1 ]]; then
    rm -f "$UPSCAYL_ZIP"
    echo "  [clean] Removed cached archive ${UPSCAYL_ZIP}"
  fi
fi

# ---- 2. Real-ESRGAN BSD-3-Clause ncnn models ----
MODELS_DEST="${TARGET_DIR}/models"
echo ""
echo "[${MODELS_ID} ${MODELS_VERSION}]"

ALL_MODELS_OK=1
for f in "${ALLOWED_MODELS[@]}"; do
  if [[ ! -f "${MODELS_DEST}/${f}" ]]; then
    ALL_MODELS_OK=0
    break
  fi
done

if [[ "$FORCE" -eq 0 && "$ALL_MODELS_OK" -eq 1 ]] && marker_matches "${MODELS_DEST}/.fovea-component.json" "$MODELS_SHA256"; then
  echo "  [skip] Already installed and matches pinned version/SHA-256 at ${MODELS_DEST}"
else
  MODELS_ZIP="${CACHE_DIR}/${MODELS_ARCHIVE}"
  download_verified "$MODELS_URL" "$MODELS_ZIP" "$MODELS_SHA256" "$MODELS_SIZE"

  mkdir -p "$MODELS_DEST"
  echo "  [extract] -> ${MODELS_DEST} (10 allowlisted BSD-3-Clause model files)"
  ZIP_ARGS=()
  for f in "${ALLOWED_MODELS[@]}"; do
    ZIP_ARGS+=("models/${f}")
  done
  unzip -j -o -q "$MODELS_ZIP" "${ZIP_ARGS[@]}" -d "$MODELS_DEST"

  for f in "${ALLOWED_MODELS[@]}"; do
    if [[ ! -f "${MODELS_DEST}/${f}" ]]; then
      echo "Error: expected model file missing after extraction: ${MODELS_DEST}/${f}" >&2
      exit 1
    fi
  done
  write_marker "$MODELS_DEST" "$MODELS_ID" "$MODELS_VERSION" "$MODELS_URL" "$MODELS_SHA256" "$MODELS_SIZE" "BSD-3-Clause"

  if [[ "$CLEAN_CACHE" -eq 1 ]]; then
    rm -f "$MODELS_ZIP"
    echo "  [clean] Removed cached archive ${MODELS_ZIP}"
  fi
fi

# ---- 3. Check FFmpeg / FFprobe + VideoToolbox ----
echo ""
echo "[ffmpeg / ffprobe check]"
FFMPEG_BIN=""
FFPROBE_BIN=""
for candidate in "$(command -v ffmpeg 2>/dev/null || true)" "/opt/homebrew/bin/ffmpeg" "/usr/local/bin/ffmpeg"; do
  if [[ -n "$candidate" && -x "$candidate" ]]; then
    FFMPEG_BIN="$candidate"
    break
  fi
done
for candidate in "$(command -v ffprobe 2>/dev/null || true)" "/opt/homebrew/bin/ffprobe" "/usr/local/bin/ffprobe"; do
  if [[ -n "$candidate" && -x "$candidate" ]]; then
    FFPROBE_BIN="$candidate"
    break
  fi
done

if [[ -n "$FFMPEG_BIN" && -n "$FFPROBE_BIN" ]]; then
  echo "  [ok] ffmpeg:  ${FFMPEG_BIN} ($("$FFMPEG_BIN" -version | head -n 1))"
  echo "  [ok] ffprobe: ${FFPROBE_BIN}"
  if "$FFMPEG_BIN" -hide_banner -encoders 2>/dev/null | grep -q "hevc_videotoolbox"; then
    echo "  [ok] Apple VideoToolbox hardware encoder (hevc_videotoolbox) available."
  else
    echo "  [warn] hevc_videotoolbox encoder not reported by ${FFMPEG_BIN}; Fovea will fall back to libx265/libx264."
  fi
else
  echo "  [missing] ffmpeg and/or ffprobe not found."
  echo "  Install with Homebrew:"
  echo "    brew install ffmpeg"
fi

echo ""
echo "Done. Installed macOS engines and BSD-3 models under ${TARGET_DIR}"
