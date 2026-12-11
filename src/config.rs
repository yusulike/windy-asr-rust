use crate::i18n::UiLang;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const COHERE_MODEL_PRESETS: &[(&str, &str)] = &[
    ("cohere-2.0-nano-Q8_0", "cohere-transcribe-2.0-nano-Q8_0.gguf"),
    ("cohere-2.0-Q4_K_M", "cohere-transcribe-2.0-Q4_K_M.gguf"),
    ("cohere-2.0-Q8_0", "cohere-transcribe-2.0-Q8_0.gguf"),
];

pub fn cohere_model_download_url(preset_name: &str) -> Option<&'static str> {
    match preset_name.trim() {
        "cohere-2.0-nano-Q8_0" => Some(
            "https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf/resolve/main/cohere-transcribe-2.0-nano-Q8_0.gguf",
        ),
        "cohere-2.0-Q4_K_M" => Some(
            "https://huggingface.co/handy-computer/cohere-transcribe-2.0-gguf/resolve/main/cohere-transcribe-2.0-Q4_K_M.gguf",
        ),
        "cohere-2.0-Q8_0" => Some(
            "https://huggingface.co/handy-computer/cohere-transcribe-2.0-gguf/resolve/main/cohere-transcribe-2.0-Q8_0.gguf",
        ),
        _ => None,
    }
}

pub fn default_models_dir() -> PathBuf {
    if let Ok(env_dir) = std::env::var("WINDY_ASR_MODELS_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    PathBuf::from("./models")
}

pub const NATIVE_RUNTIME_VERSION: &str = "0.6.0";
pub const ONNXRUNTIME_WIN_X64_URL: &str =
    "https://github.com/microsoft/onnxruntime/releases/download/v1.22.0/onnxruntime-win-x64-1.22.0.zip";

pub fn native_runtime_download_url(variant: &str) -> Option<&'static str> {
    match variant.trim() {
        "cpu-vulkan" => Some(
            "https://github.com/handy-computer/transcribe.cpp/releases/download/v0.6.0/transcribe-native-0.6.0-windows-x86_64-cpu-vulkan.tar.gz",
        ),
        "cuda" => Some(
            "https://github.com/handy-computer/transcribe.cpp/releases/download/v0.6.0/transcribe-native-0.6.0-windows-x86_64-cuda.tar.gz",
        ),
        _ => None,
    }
}

pub fn default_native_dir() -> PathBuf {
    if let Ok(env_dir) = std::env::var("WINDY_ASR_NATIVE_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            return parent.join("native");
        }
    }
    PathBuf::from("./native")
}

pub fn preset_filename(preset_name: &str) -> Option<&'static str> {
    COHERE_MODEL_PRESETS
        .iter()
        .find(|(k, _)| *k == preset_name.trim())
        .map(|(_, f)| *f)
}

pub const SUPPORTED_LANGUAGES: &[(&str, &str, &str)] = &[
    ("auto", "Auto Detect", "자동 감지 (Auto)"),
    ("ja", "Japanese (日本語)", "일본어 (日本語)"),
    ("ko", "Korean (한국어)", "한국어 (한국어)"),
    ("en", "English", "영어 (English)"),
    ("zh", "Chinese (简体中文)", "중국어 (简体中文)"),
];

pub const TARGET_LANGUAGES: &[(&str, &str, &str)] = &[
    ("ko", "Korean (한국어)", "한국어 (Korean)"),
    ("en", "English", "영어 (English)"),
    ("ja", "Japanese (日本語)", "일본어 (日本語)"),
    ("zh", "Chinese Simplified (简体中文)", "중국어 간체 (简体中文)"),
    ("zh-TW", "Chinese Traditional (繁體中文)", "중국어 번체 (繁體中文)"),
    ("es", "Spanish (Español)", "스페인어 (Español)"),
    ("fr", "French (Français)", "프랑스어 (Français)"),
    ("de", "German (Deutsch)", "독일어 (Deutsch)"),
    ("vi", "Vietnamese (Tiếng Việt)", "베트남어 (Tiếng Việt)"),
    ("th", "Thai (ไทย)", "태국어 (ไทย)"),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub cohere_model: String,
    pub cohere_model_path: String,
    pub cohere_backend: String,          // "auto" | "cuda" | "vulkan" | "cpu"
    pub cohere_transcript_style: String, // "clean" | "default" | "verbatim"
    pub cohere_max_speech_duration: f32,
    pub post_speech_silence_duration: f32,
    pub min_length_of_recording: f32,
    pub vad_threshold: f32,
    pub input_language: String,
    pub source_language: String,
    pub target_language: String,
    pub translation_enabled: bool,
    pub ollama_url: String,
    pub ollama_model: String,
    pub translation_tone: String, // "polite" | "informal" | "as_is"
    pub translation_context_history_size: usize,
    pub input_device: String,
    pub audio_gain: f32,
    pub overlay_enabled: bool,
    pub overlay_click_through: bool,
    pub overlay_autohide_seconds: f32,
    pub save_recording_enabled: bool,
    pub recording_dir: String,
    pub native_dll_dir: String,
    pub ui_language: String, // "auto" | "en" | "ko"
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            cohere_model: "cohere-2.0-nano-Q8_0".to_string(),
            cohere_model_path: String::new(),
            cohere_backend: "cuda".to_string(),
            cohere_transcript_style: "clean".to_string(),
            cohere_max_speech_duration: 8.0,
            post_speech_silence_duration: 0.4,
            min_length_of_recording: 0.2,
            vad_threshold: 0.45,
            input_language: "en".to_string(),
            source_language: "en".to_string(),
            target_language: "ko".to_string(),
            translation_enabled: false,
            ollama_url: "http://127.0.0.1:11434".to_string(),
            ollama_model: "translategemma:4b".to_string(),
            translation_tone: "as_is".to_string(),
            translation_context_history_size: 2,
            input_device: String::new(),
            audio_gain: 1.0,
            overlay_enabled: false,
            overlay_click_through: false,
            overlay_autohide_seconds: 8.0,
            save_recording_enabled: true,
            recording_dir: "./recording".to_string(),
            native_dll_dir: String::new(),
            ui_language: "auto".to_string(),
        }
    }
}

impl AppSettings {
    pub fn settings_path() -> PathBuf {
        PathBuf::from("settings_rs.json")
    }

    pub fn load() -> Self {
        let path = Self::settings_path();
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(parsed) = serde_json::from_str::<Self>(&content) {
                return parsed;
            }
        }
        let defaults = Self::default();
        let _ = defaults.save();
        defaults
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let json = serde_json::to_string_pretty(self)?;
        fs::write(Self::settings_path(), json)?;
        Ok(())
    }

    pub fn resolve_model_path(&self) -> PathBuf {
        resolve_cohere_model_path(&self.cohere_model, &self.cohere_model_path)
    }

    pub fn resolve_native_dir(&self) -> Option<PathBuf> {
        resolve_native_dll_dir(&self.native_dll_dir)
    }

    pub fn effective_ui_lang(&self) -> UiLang {
        UiLang::resolve(&self.ui_language)
    }
}

pub fn resolve_cohere_model_path(model_name: &str, custom_path: &str) -> PathBuf {
    if !custom_path.trim().is_empty() {
        let p = PathBuf::from(custom_path.trim());
        if p.is_file() {
            return p;
        }
    }

    let direct = PathBuf::from(model_name.trim());
    if direct.is_file() {
        return direct;
    }

    let filename = COHERE_MODEL_PRESETS
        .iter()
        .find(|(k, _)| *k == model_name.trim())
        .map(|(_, f)| *f)
        .unwrap_or(model_name.trim());

    let mut candidate_dirs: Vec<PathBuf> = Vec::new();
    if let Ok(env_dir) = std::env::var("WINDY_ASR_MODELS_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            candidate_dirs.push(PathBuf::from(trimmed));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            candidate_dirs.push(parent.join("models"));
        }
    }
    candidate_dirs.push(PathBuf::from("./models"));
    candidate_dirs.push(PathBuf::from("./models/cohere"));
    candidate_dirs.push(PathBuf::from("../models"));
    candidate_dirs.push(PathBuf::from("../models/cohere"));

    for dir in &candidate_dirs {
        let cand = dir.join(filename);
        if cand.is_file() {
            return cand;
        }
    }

    PathBuf::from("./models").join(filename)
}

pub fn resolve_native_dll_dir(custom_dir: &str) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if !custom_dir.trim().is_empty() {
        candidates.push(PathBuf::from(custom_dir.trim()));
    }
    if let Ok(env_dir) = std::env::var("WINDY_ASR_NATIVE_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            candidates.push(PathBuf::from(trimmed));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            candidates.push(parent.to_path_buf());
            candidates.push(parent.join("native"));
        }
    }
    candidates.push(PathBuf::from("./native"));
    candidates.push(PathBuf::from("."));

    candidates
        .into_iter()
        .find(|dir| dir.join("transcribe.dll").is_file())
}

pub fn is_model_available(preset_name: &str) -> bool {
    Path::new(&resolve_cohere_model_path(preset_name, "")).is_file()
}
