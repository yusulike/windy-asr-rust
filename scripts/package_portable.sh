#!/usr/bin/env bash
# Package a portable Windows ZIP bundle containing windy-asr.exe + native DLLs.
#
# Usage:
#   WINDY_ASR_NATIVE_DIR=/path/to/transcribe_dlls \
#   ORT_DYLIB_PATH=/path/to/onnxruntime.dll \
#   ./scripts/package_portable.sh [variant_name]
#
# Example:
#   ./scripts/package_portable.sh win64-cuda12

set -euo pipefail

VARIANT="${1:-win64}"
VERSION=$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')
STAGE_NAME="windy-asr-v${VERSION}-${VARIANT}"
STAGE_DIR="dist/${STAGE_NAME}"
ZIP_PATH="dist/${STAGE_NAME}.zip"

echo "[1/4] Building release binary..."
if [[ "${SKIP_BUILD:-0}" != "1" ]]; then
  cargo build --release
else
  echo "      (SKIP_BUILD=1, reusing existing target/release/windy-asr.exe)"
fi

echo "[2/4] Staging portable directory: ${STAGE_DIR}"
rm -rf "${STAGE_DIR}" "${ZIP_PATH}"
mkdir -p "${STAGE_DIR}/native" "${STAGE_DIR}/models"

cp target/release/windy-asr.exe "${STAGE_DIR}/"
cp README.md README.ko.md LICENSE "${STAGE_DIR}/"

if [[ "${BUNDLE_NATIVE:-1}" == "1" ]]; then
  NATIVE_DIR="${WINDY_ASR_NATIVE_DIR:-./native}"
  if [[ -f "${NATIVE_DIR}/transcribe.dll" ]]; then
    echo "[3/4] Copying native ASR DLLs from ${NATIVE_DIR}..."
    cp "${NATIVE_DIR}"/*.dll "${STAGE_DIR}/native/" 2>/dev/null || true
    if [[ -d "${NATIVE_DIR}/licenses" ]]; then
      cp -r "${NATIVE_DIR}/licenses" "${STAGE_DIR}/native/"
    fi
  else
    echo "[WARN] transcribe.dll not found in '${NATIVE_DIR}'. Set WINDY_ASR_NATIVE_DIR to bundle native DLLs."
  fi

  ORT_DLL="${ORT_DYLIB_PATH:-${WINDY_ASR_ORT_DLL:-${NATIVE_DIR}/onnxruntime.dll}}"
  if [[ -f "${ORT_DLL}" ]]; then
    cp -f "${ORT_DLL}" "${STAGE_DIR}/native/onnxruntime.dll"
    echo "      Bundled onnxruntime.dll from ${ORT_DLL}"
  else
    echo "[WARN] onnxruntime.dll not found (Silero VAD will fall back to energy+ZCR VAD)."
  fi
else
  echo "[3/4] Skipping native DLL bundling (BUNDLE_NATIVE=0, min edition — download via in-app UI)."
fi

echo "[4/4] Creating ZIP archive: ${ZIP_PATH}"
if command -v powershell.exe >/dev/null 2>&1; then
  MSYS_NO_PATHCONV=1 powershell.exe -NoProfile -Command "Compress-Archive -Path '${STAGE_DIR}' -DestinationPath '${ZIP_PATH}' -Force"
elif command -v zip >/dev/null 2>&1; then
  (cd dist && zip -rq "${STAGE_NAME}.zip" "${STAGE_NAME}")
else
  echo "[ERROR] Neither powershell.exe nor zip found."
  exit 1
fi

ls -lh "${ZIP_PATH}"
echo "Done: ${ZIP_PATH}"
