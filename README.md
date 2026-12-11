# Windy ASR

<p>
  <a href="https://github.com/yusulike/windy-asr-rust/releases"><img src="https://img.shields.io/badge/Version-v0.1.0-1ac2b3" alt="Version: v0.1.0" height="20" /></a>
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue.svg" alt="License: MIT" height="20" /></a>
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust&logoColor=white" alt="Rust 2021" height="20" />
  <img src="https://img.shields.io/badge/Platform-Windows-0078D6" alt="Platform: Windows" height="20" />
  <img src="https://img.shields.io/badge/ASR-Cohere%20Transcribe%202.0-1ac2b3" alt="ASR: Cohere Transcribe 2.0" height="20" />
  <img src="https://img.shields.io/badge/Translation-Ollama-111111?logo=ollama&logoColor=white" alt="Translation: Ollama" height="20" />
  <a href="https://youtu.be/GhOZ5OPtIqI"><img src="https://img.shields.io/badge/YouTube-Demo%20Video-FF0000?logo=youtube&logoColor=white" alt="Watch Demo on YouTube" height="20" /></a>
</p>

> **Real-time Local Speech-to-Text (ASR) & Live Translation Desktop App for Windows**

[한국어 문서 (README.ko.md)](./README.ko.md)

**Windy ASR** captures your microphone or system audio (WASAPI loopback) and performs **low-latency local Speech-to-Text (Cohere Transcribe 2.0)** and **real-time local translation (Ollama)** — complete with a floating subtitle overlay and synchronized `.wav` / `.txt` / `.srt` session recording.

[![Windy ASR — Watch Demo on YouTube](./assets/screenshot_en.png)](https://youtu.be/GhOZ5OPtIqI)

▶ **[Watch Demo Video on YouTube](https://youtu.be/GhOZ5OPtIqI)** — 100% Local Real-Time ASR, Translation & Floating Overlay

<details>
<summary>Korean UI Preview (automatically selected on Korean Windows)</summary>

![Windy ASR — Korean UI](./assets/screenshot_ko.png)

</details>

---

## Features

- **Real-Time Audio Capture (`cpal`)**: Captures microphone or system audio (WASAPI loopback) with configurable gain and a 32-band live audio waveform/spectrum visualizer.
- **Voice Activity Detection (`Silero VAD v5`)**: Uses an embedded `silero_vad_v5.onnx` model (16 kHz, 512-sample frames + 64-sample context) with 320 ms pre-roll buffering and short-utterance protection (`>= 0.20s`). Automatically falls back to an adaptive Energy + ZCR VAD if `onnxruntime.dll` is not present.
- **Local Cohere Transcribe 2.0 ASR (`transcribe.dll` FFI)**: Runs quantized GGUF models (`cohere-2.0-nano-Q8_0`, `cohere-2.0-Q4_K_M`, `cohere-2.0-Q8_0`) locally with `CUDA`, `Vulkan`, `CPU`, or `auto` backends.
- **Local Translation (`Ollama`)**: Translates recognized utterances via a local Ollama server (`http://127.0.0.1:11434`) with configurable model, context window size, and tone (`as_is`, `polite`, `informal`).
- **Floating Subtitle Overlay**: Dedicated transparent overlay viewport with optional click-through mode and auto-hide timer.
- **Synchronized Session Recording**: Simultaneously streams audio to `.wav`, dialogue-formatted transcript to `.txt`, and time-split subtitles to `.srt`.
- **One-Click Runtime & Model Download**: Automatically detects missing `transcribe.dll` runtime (Vulkan/CPU or CUDA 12) and Cohere GGUF models, letting you download both directly inside the app with a live progress bar.
- **Bilingual UI (English / Korean)**: Automatically detects the Windows UI language (Korean on Korean Windows, English on all other locales) with a one-click `EN`/`KO` toggle in the header.
- **CLI WAV Benchmark**: Built-in `--bench-wav` mode to measure model load time, VAD segmentation, and real-time factor (RTF).

---

## Prerequisites (Windows)

1. **Rust Toolchain** (1.80+ recommended, edition 2021)
2. **Native ASR Runtime (`transcribe.dll`)**:
   - **Easiest**: Launch the app and click **⬇ Vulkan / CPU** or **⬇ CUDA 12** in the sidebar to download the official `transcribe.cpp` runtime into `./native/` automatically.
   - **CLI script**: Run `./scripts/fetch_native.ps1` (Vulkan/CPU) or `./scripts/fetch_native.ps1 -Variant cuda` (NVIDIA CUDA 12) before launching.
   - Or manually place `transcribe.dll` into `./native/`, set `WINDY_ASR_NATIVE_DIR`, or configure `native_dll_dir` in the app UI / `settings_rs.json`.
3. **ONNX Runtime (`onnxruntime.dll`, for Silero VAD v5)**:
   - Automatically installed alongside `transcribe.dll` via the in-app one-click download button or `./scripts/fetch_native.ps1` (also bundled in official portable ZIPs).
   - If omitted, Windy ASR automatically falls back to the built-in Energy + ZCR VAD.
4. **Cohere Transcribe 2.0 GGUF Model**:
   - Place your `.gguf` model file (e.g. `cohere-transcribe-2.0-nano-Q8_0.gguf`) into `./models/`, **or** set `WINDY_ASR_MODELS_DIR`, **or** specify `cohere_model_path` in the UI.
5. **Ollama (Optional, for Translation)**:
   - Install and run [Ollama](https://ollama.com/) locally (default: `http://127.0.0.1:11434`) and pull a translation model (e.g. `ollama pull translategemma:4b`).

---

## Quick Start

```powershell
# Clone the repository
git clone https://github.com/yusulike/windy-asr-rust.git
cd windy-asr-rust

# (Optional) Pre-fetch native ASR DLLs (or download them inside the app UI)
./scripts/fetch_native.ps1             # Vulkan / CPU (recommended)
# ./scripts/fetch_native.ps1 -Variant cuda  # NVIDIA CUDA 12

# Build and run in release mode
cargo run --release
```

### Environment Variables

| Variable | Description |
| :--- | :--- |
| `WINDY_ASR_MODELS_DIR` | Directory containing Cohere Transcribe `.gguf` model files |
| `WINDY_ASR_NATIVE_DIR` | Directory containing `transcribe.dll` (and optionally `onnxruntime.dll`) |
| `ORT_DYLIB_PATH` / `WINDY_ASR_ORT_DLL` | Direct path to `onnxruntime.dll` for Silero VAD v5 |
| `RUST_LOG` | Log verbosity (default: `info`, e.g. `RUST_LOG=debug`) |

### WAV Benchmark Mode

```powershell
cargo run --release -- --bench-wav sample.wav ja cohere-2.0-nano-Q8_0
```

### Packaging a Portable Windows ZIP

Bundle `windy-asr.exe` together with your `native/` DLLs (`transcribe.dll`, `onnxruntime.dll`) into a ready-to-run portable archive:

```bash
WINDY_ASR_NATIVE_DIR=/path/to/native_dlls \
ORT_DYLIB_PATH=/path/to/onnxruntime.dll \
./scripts/package_portable.sh win64-cuda12
```

### Running Tests

```powershell
cargo test
```

---

## Project Structure

```text
windy-asr-rust/
├── Cargo.toml
├── LICENSE
├── assets/
│   └── silero_vad_v5.onnx   # Embedded Silero VAD v5 ONNX model (MIT)
└── src/
    ├── main.rs              # Entrypoint & --bench-wav CLI mode
    ├── config.rs            # Persistent settings (settings_rs.json) & path resolution
    ├── audio.rs             # cpal WASAPI capture, resampling, 32-band spectrum
    ├── vad.rs               # Silero VAD v5 (ort) & Energy+ZCR fallback segmenter
    ├── cohere_ffi.rs        # Dynamic FFI bindings for transcribe.dll
    ├── filters.rs           # Consecutive duplicate utterance suppressor
    ├── i18n.rs              # English/Korean UI localization with Windows locale auto-detection
    ├── translate.rs         # Local Ollama translation client & dialogue turn formatter
    ├── recorder.rs          # Synchronized .wav / .txt / .srt session recorder
    ├── ui.rs                # egui main dashboard, pipeline worker & subtitle overlay viewport
    └── ui_widgets.rs        # Custom dark theme & audio waveform widgets
```

---

## Configuration & Outputs

- **`settings_rs.json`**: Created automatically in the working directory on first launch (gitignored).
- **`./recording/`**: Default output directory for session `.wav`, `.txt`, and `.srt` pairs.

---

## References

- **ASR Engine**: [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) — Local C++ / `ggml` inference engine (`transcribe.dll`)
- **ASR Models**: [Cohere Transcribe 2.0 GGUF Models on Hugging Face](https://huggingface.co/models?search=cohere-transcribe-2.0)
- **VAD**: [Silero VAD](https://github.com/snakers4/silero-vad) — Embedded `silero_vad_v5.onnx` voice activity detection model
- **Local Translation**: [Ollama](https://ollama.com/) & [TranslateGemma](https://ollama.com/library/translategemma)
- **ONNX Runtime**: [ONNX Runtime](https://onnxruntime.ai/) & [ort (Rust bindings)](https://github.com/pykeio/ort)
- **GUI & Audio**: [egui / eframe](https://github.com/emilk/egui), [cpal](https://github.com/RustAudio/cpal)
- **Original Python Version**: [yusulike/windy-asr](https://github.com/yusulike/windy-asr)

---

## License & Third-Party Notices

- Licensed under the [MIT License](./LICENSE).
- Includes `assets/silero_vad_v5.onnx` from [Silero VAD](https://github.com/snakers4/silero-vad), licensed under the MIT License.
