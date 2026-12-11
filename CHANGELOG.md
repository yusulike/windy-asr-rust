# Changelog

All notable changes to this project will be documented in this file.

## [0.1.0] - 2026-12-11

### Added
- Real-time local Speech-to-Text (ASR) via Cohere Transcribe 2.0 GGUF (`transcribe.dll` FFI, CUDA/Vulkan/CPU backends)
- Real-time local translation via Ollama (`translategemma` and any local Ollama model) with tone and context history options
- Embedded Silero VAD v5 (`silero_vad_v5.onnx`) with automatic Energy+ZCR fallback
- WASAPI microphone & system audio loopback capture (`cpal`) with 32-band live spectrum visualizer
- Transparent floating subtitle overlay viewport with click-through toggle and auto-hide
- Synchronized session recording (`.wav`, `.txt`, `.srt`)
- Bilingual UI (English / Korean) with Windows locale auto-detection and header `EN`/`KO` toggle
- In-app one-click Cohere GGUF model downloader with live progress bar and cancellation
- Ollama server connectivity notice with install link and retry button
- Portable Windows ZIP packaging script (`scripts/package_portable.sh`)
- CLI WAV benchmark mode (`--bench-wav`)
