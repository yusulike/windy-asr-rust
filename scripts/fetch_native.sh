#!/usr/bin/env bash
# Download official transcribe.cpp Windows native runtime DLLs (MIT) into ./native.
#
# Usage:
#   ./scripts/fetch_native.sh [cpu-vulkan|cuda] [out_dir] [version]
#
# Example:
#   ./scripts/fetch_native.sh cpu-vulkan ./native
#   ./scripts/fetch_native.sh cuda ./native

set -euo pipefail

VARIANT="${1:-cpu-vulkan}"
OUT_DIR="${2:-./native}"
VERSION="${3:-0.6.0}"

case "${VARIANT}" in
  cpu-vulkan|cuda) ;;
  *)
    echo "[ERROR] Invalid variant '${VARIANT}'. Expected 'cpu-vulkan' or 'cuda'." >&2
    exit 1
    ;;
esac

ASSET_NAME="transcribe-native-${VERSION}-windows-x86_64-${VARIANT}.tar.gz"
URL="https://github.com/handy-computer/transcribe.cpp/releases/download/v${VERSION}/${ASSET_NAME}"
TMP_ARCHIVE="$(mktemp -t "${ASSET_NAME}.XXXXXX")"
trap 'rm -f "${TMP_ARCHIVE}"' EXIT

echo "[1/3] Downloading ${ASSET_NAME}..."
curl -fSL --retry 3 --retry-delay 2 "${URL}" -o "${TMP_ARCHIVE}"

echo "[2/3] Extracting into ${OUT_DIR}..."
mkdir -p "${OUT_DIR}"
tar -xzf "${TMP_ARCHIVE}" --strip-components=1 -C "${OUT_DIR}"

echo "[3/3] Verifying installation..."
if [[ ! -f "${OUT_DIR}/transcribe.dll" ]]; then
  echo "[ERROR] transcribe.dll not found in ${OUT_DIR} after extraction." >&2
  exit 1
fi

ls -lh "${OUT_DIR}"/*.dll
echo "Done: native runtime (${VARIANT}, v${VERSION}) installed in ${OUT_DIR}"
