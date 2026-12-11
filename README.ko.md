# Windy ASR (Rust)

<p>
  <a href="https://github.com/yusulike/windy-asr-rust/releases"><img src="https://img.shields.io/badge/Version-v0.1.0-1ac2b3" alt="Version: v0.1.0" height="20" /></a>
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-MIT-blue.svg" alt="License: MIT" height="20" /></a>
  <img src="https://img.shields.io/badge/Rust-2021-orange?logo=rust&logoColor=white" alt="Rust 2021" height="20" />
  <img src="https://img.shields.io/badge/Platform-Windows-0078D6" alt="Platform: Windows" height="20" />
  <img src="https://img.shields.io/badge/ASR-Cohere%20Transcribe%202.0-1ac2b3" alt="ASR: Cohere Transcribe 2.0" height="20" />
  <img src="https://img.shields.io/badge/Translation-Ollama-111111?logo=ollama&logoColor=white" alt="Translation: Ollama" height="20" />
  <a href="https://youtu.be/GhOZ5OPtIqI"><img src="https://img.shields.io/badge/YouTube-Demo%20Video-FF0000?logo=youtube&logoColor=white" alt="YouTube 데모 영상 보기" height="20" /></a>
</p>

> **Windows용 실시간 로컬 음성 인식(ASR) 및 실시간 번역 데스크톱 앱**

[English Documentation (README.md)](./README.md)

**Windy ASR (Rust)**는 PC 마이크 또는 시스템 사운드(WASAPI 루프백)를 캡처해 **저지연 로컬 음성 인식(Cohere Transcribe 2.0)**과 **실시간 로컬 번역(Ollama)**을 수행하며, 반투명 플로팅 자막 오버레이와 `.wav` / `.txt` / `.srt` 동시 세션 녹음을 제공하는 Rust(`egui`) 데스크톱 애플리케이션입니다.

[![Windy ASR (Rust) — YouTube 데모 영상 보기](./assets/screenshot_ko.png)](https://youtu.be/GhOZ5OPtIqI)

▶ **[YouTube에서 데모 영상 보기](https://youtu.be/GhOZ5OPtIqI)** — 100% 로컬 실시간 음성 인식·번역 및 플로팅 오버레이

<details>
<summary>English UI 미리보기 (영문/기타 로캘 Windows에서 자동 선택)</summary>

![Windy ASR (Rust) — English UI](./assets/screenshot_en.png)

</details>

---

## 주요 기능

- **실시간 오디오 캡처 (`cpal`)**: 마이크 및 시스템 사운드(WASAPI 루프백) 캡처, 입력 게인 조절, 32밴드 실시간 오디오 파형/스펙트럼 시각화.
- **음성 구간 감지 (`Silero VAD v5`)**: 바이너리에 내장된 `silero_vad_v5.onnx` 모델(16kHz, 512샘플 프레임 + 64샘플 컨텍스트)을 사용하며, 320ms pre-roll 버퍼링과 단답형 발화 보호(`>= 0.20s`)를 지원합니다. `onnxruntime.dll`이 없는 환경에서는 에너지+ZCR VAD로 자동 폴백됩니다.
- **로컬 Cohere Transcribe 2.0 음성 인식 (`transcribe.dll` FFI)**: `cohere-2.0-nano-Q8_0`, `cohere-2.0-Q4_K_M`, `cohere-2.0-Q8_0` GGUF 모델을 `CUDA` / `Vulkan` / `CPU` / `auto` 백엔드로 로컬 추론합니다.
- **실시간 로컬 번역 (`Ollama`)**: 로컬 Ollama 서버(`http://127.0.0.1:11434`)와 연동해 문맥 히스토리 유지 및 말투(`as_is`, `polite`, `informal`) 옵션을 지원합니다.
- **플로팅 자막 오버레이**: 반투명 독립 오버레이 뷰포트, 클릭 투과(Click-through), 자동 숨김 타이머 지원.
- **세션 동시 녹음**: 오디오(`.wav`), 화자 턴 개행을 유지한 대본(`.txt`), 발화 시간에 맞춰 분할된 자막(`.srt`)을 동시에 기록합니다.
- **앱 내 원클릭 런타임 및 모델 다운로드**: 로컬에 `transcribe.dll`(Vulkan/CPU 또는 CUDA 12)이나 Cohere GGUF 모델이 없으면 앱 화면에서 버튼 한 번으로 실시간 진행률 바와 함께 자동 다운로드·설치할 수 있습니다.
- **한/영 UI 자동 지원**: Windows 시스템 언어를 자동 감지하여 한글 Windows에서는 한국어, 그 외 환경에서는 영어로 표시하며 헤더의 `EN`/`KO` 버튼으로 즉시 전환할 수 있습니다.
- **WAV 벤치마크 CLI**: `--bench-wav` 모드로 모델 로드 시간, VAD 세그먼트 수, RTF(Real-Time Factor)를 측정할 수 있습니다.

---

## 사전 준비 (Windows)

1. **Rust 툴체인** (1.80 이상 권장, edition 2021)
2. **네이티브 ASR 런타임 (`transcribe.dll`)**:
   - **가장 쉬운 방법**: 앱 실행 후 사이드바의 **⬇ Vulkan / CPU** 또는 **⬇ CUDA 12** 버튼을 클릭하면 공식 `transcribe.cpp` 런타임이 `./native/`에 자동 다운로드·설치됩니다.
   - **CLI 스크립트**: `./scripts/fetch_native.ps1` (Vulkan/CPU) 또는 `./scripts/fetch_native.ps1 -Variant cuda` (NVIDIA CUDA 12) 실행.
   - 또는 `transcribe.dll`을 `./native/`에 직접 배치하거나 `WINDY_ASR_NATIVE_DIR` 환경 변수 / `settings_rs.json`의 `native_dll_dir`을 지정합니다.
3. **ONNX Runtime (`onnxruntime.dll`, Silero VAD v5 사용 시 권장)**:
   - `onnxruntime.dll`을 `./native/` 또는 `./`에 배치하거나 `ORT_DYLIB_PATH` / `WINDY_ASR_ORT_DLL` 환경 변수를 지정합니다.
   - 파일이 없어도 내장 에너지+ZCR VAD로 정상 동작합니다.
4. **Cohere Transcribe 2.0 GGUF 모델**:
   - `.gguf` 모델 파일(예: `cohere-transcribe-2.0-nano-Q8_0.gguf`)을 `./models/` 폴더에 배치하거나, `WINDY_ASR_MODELS_DIR` 환경 변수 또는 UI의 모델 경로를 지정합니다.
5. **Ollama (번역 기능 사용 시 선택)**:
   - [Ollama](https://ollama.com/)를 로컬(`http://127.0.0.1:11434`)에 실행하고 번역 모델(예: `ollama pull translategemma:4b`)을 준비합니다.

---

## 빠른 시작

```powershell
# 저장소 클론
git clone https://github.com/yusulike/windy-asr-rust.git
cd windy-asr-rust

# (선택) 네이티브 ASR DLL 미리 받기 (앱 실행 후 UI에서도 원클릭 다운로드 가능)
./scripts/fetch_native.ps1             # Vulkan / CPU (권장)
# ./scripts/fetch_native.ps1 -Variant cuda  # NVIDIA CUDA 12

# 릴리스 빌드 및 실행
cargo run --release
```

### 지원 환경 변수

| 환경 변수 | 설명 |
| :--- | :--- |
| `WINDY_ASR_MODELS_DIR` | Cohere Transcribe `.gguf` 모델이 위치한 디렉터리 |
| `WINDY_ASR_NATIVE_DIR` | `transcribe.dll` (및 `onnxruntime.dll`)이 위치한 디렉터리 |
| `ORT_DYLIB_PATH` / `WINDY_ASR_ORT_DLL` | Silero VAD v5용 `onnxruntime.dll` 직접 경로 |
| `RUST_LOG` | 로그 레벨 설정 (기본값: `info`, 예: `RUST_LOG=debug`) |

### WAV 벤치마크 실행

```powershell
cargo run --release -- --bench-wav sample.wav ja cohere-2.0-nano-Q8_0
```

### 포터블 Windows ZIP 패키징

`windy-asr-rs.exe`와 `native/` DLL(`transcribe.dll`, `onnxruntime.dll`)을 하나의 포터블 ZIP으로 묶어 배포할 수 있습니다:

```bash
WINDY_ASR_NATIVE_DIR=/path/to/native_dlls \
ORT_DYLIB_PATH=/path/to/onnxruntime.dll \
./scripts/package_portable.sh win64-cuda12
```

### 테스트 실행

```powershell
cargo test
```

---

## 프로젝트 구조

```text
windy-asr-rust/
├── Cargo.toml
├── LICENSE
├── assets/
│   └── silero_vad_v5.onnx   # 내장 Silero VAD v5 ONNX 모델 (MIT)
└── src/
    ├── main.rs              # 진입점 및 --bench-wav CLI 모드
    ├── config.rs            # 설정 영속화 (settings_rs.json) 및 모델/DLL 경로 탐색
    ├── audio.rs             # cpal WASAPI 캡처, 리샘플링, 32밴드 스펙트럼
    ├── vad.rs               # Silero VAD v5 (ort) 및 에너지+ZCR 폴백 세그멘터
    ├── cohere_ffi.rs        # transcribe.dll 동적 FFI 바인딩
    ├── filters.rs           # 연속 중복 발화 억제기
    ├── i18n.rs              # Windows 로캘 자동 감지 기반 한/영 UI 다국어 지원
    ├── translate.rs         # 로컬 Ollama 번역 클라이언트 및 화자 턴 포매터
    ├── recorder.rs          # .wav / .txt / .srt 동시 세션 레코더
    ├── ui.rs                # egui 메인 대시보드, 파이프라인 워커, 자막 오버레이
    └── ui_widgets.rs        # 커스텀 다크 테마 및 오디오 파형 위젯
```

---

## 참고 링크 (References)

- **ASR 엔진**: [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) — 로컬 C++ / `ggml` 음성 인식 추론 엔진 (`transcribe.dll`)
- **ASR 모델**: [Hugging Face Cohere Transcribe 2.0 GGUF 모델 검색](https://huggingface.co/models?search=cohere-transcribe-2.0)
- **VAD**: [Silero VAD](https://github.com/snakers4/silero-vad) — 내장 `silero_vad_v5.onnx` 음성 구간 감지 모델
- **로컬 번역**: [Ollama](https://ollama.com/) 및 [TranslateGemma](https://ollama.com/library/translategemma)
- **ONNX Runtime**: [ONNX Runtime](https://onnxruntime.ai/) 및 [ort (Rust 바인딩)](https://github.com/pykeio/ort)
- **GUI 및 오디오**: [egui / eframe](https://github.com/emilk/egui), [cpal](https://github.com/RustAudio/cpal)
- **원본 Python 버전**: [yusulike/windy-asr](https://github.com/yusulike/windy-asr)

---

## 라이선스 및 서드파티 고지

- 본 프로젝트는 [MIT License](./LICENSE)를 따릅니다.
- 포함된 `assets/silero_vad_v5.onnx`는 MIT 라이선스로 배포되는 [Silero VAD](https://github.com/snakers4/silero-vad) 모델입니다.
