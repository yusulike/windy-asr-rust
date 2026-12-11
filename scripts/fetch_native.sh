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
ORT_VERSION="1.22.0"
ORT_ZIP="onnxruntime-win-x64-${ORT_VERSION}.zip"
ORT_URL="https://github.com/microsoft/onnxruntime/releases/download/v${ORT_VERSION}/${ORT_ZIP}"
TMP_ARCHIVE="$(mktemp -t "${ASSET_NAME}.XXXXXX")"
TMP_ORT_ZIP="$(mktemp -t "${ORT_ZIP}.XXXXXX")"
TMP_ORT_DIR="$(mktemp -d -t "ort-extract.XXXXXX")"
trap 'rm -rf "${TMP_ARCHIVE}" "${TMP_ORT_ZIP}" "${TMP_ORT_DIR}"' EXIT

echo "[1/4] Downloading ${ASSET_NAME}..."
curl -fSL --retry 3 --retry-delay 2 "${URL}" -o "${TMP_ARCHIVE}"

echo "[2/4] Extracting transcribe.cpp runtime into ${OUT_DIR}..."
mkdir -p "${OUT_DIR}"
tar -xzf "${TMP_ARCHIVE}" --strip-components=1 -C "${OUT_DIR}"

echo "[3/4] Downloading ONNX Runtime (${ORT_VERSION}) for Silero VAD v5..."
curl -fSL --retry 3 --retry-delay 2 "${ORT_URL}" -o "${TMP_ORT_ZIP}"
if command -v unzip >/dev/null 2>&1; then
  unzip -qo "${TMP_ORT_ZIP}" "onnxruntime-win-x64-${ORT_VERSION}/lib/onnxruntime.dll" -d "${TMP_ORT_DIR}"
else
  tar -xf "${TMP_ORT_ZIP}" -C "${TMP_ORT_DIR}" "onnxruntime-win-x64-${ORT_VERSION}/lib/onnxruntime.dll"
fi
cp -f "${TMP_ORT_DIR}/onnxruntime-win-x64-${ORT_VERSION}/lib/onnxruntime.dll" "${OUT_DIR}/onnxruntime.dll"

echo "[4/4] Verifying installation..."
if [[ ! -f "${OUT_DIR}/transcribe.dll" || ! -f "${OUT_DIR}/onnxruntime.dll" ]]; then
  echo "[ERROR] transcribe.dll or onnxruntime.dll not found in ${OUT_DIR} after extraction." >&2
  exit 1
fi

ls -lh "${OUT_DIR}"/*.dll
echo "Done: native runtime (${VARIANT}, v${VERSION}) + onnxruntime.dll (${ORT_VERSION}) installed in ${OUT_DIR}"
