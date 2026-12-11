use crate::audio::{list_audio_devices, start_audio_capture, AudioDeviceInfo, SPECTRUM_BANDS};
use crate::cohere_ffi::CohereEngine;
use crate::config::{
    cohere_model_download_url, default_models_dir, default_native_dir, is_model_available,
    native_runtime_download_url, preset_filename, AppSettings, COHERE_MODEL_PRESETS,
    ONNXRUNTIME_WIN_X64_URL, SUPPORTED_LANGUAGES, TARGET_LANGUAGES,
};
use crate::filters::TextDeduplicator;
use crate::i18n::UiLang;
use crate::recorder::SessionRecorder;
use crate::translate::{format_dialogue_turns, to_single_line_subtitle, OllamaTranslator};
use crate::ui_widgets::{
    apply_dark_theme, audio_waveform_card, icon_square_button, outline_button, pill_badge,
    teal_slider, toggle_switch, Theme,
};
use crate::vad::{resolve_onnxruntime_dll, VadSegmenter};

use chrono::Local;
use crossbeam_channel::{bounded, unbounded, Receiver, Sender};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Stroke, Vec2};
use log::{error, info};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct SubtitleEntry {
    pub id: u64,
    pub timestamp: String,
    pub translated_line: String,
    pub original_line: String,
    pub created_at: Instant,
}

enum UiEvent {
    Status(String, StatusKind),
    AudioFrame {
        rms: f32,
        spectrum: [f32; SPECTRUM_BANDS],
    },
    Subtitle(SubtitleEntry),
    UpdateTranslation {
        id: u64,
        translated_line: String,
    },
    OllamaStatus {
        reachable: bool,
        models: Vec<String>,
    },
    DownloadProgress {
        model: String,
        downloaded: u64,
        total: Option<u64>,
    },
    DownloadFinished {
        model: String,
        result: Result<PathBuf, String>,
    },
    NativeDownloadProgress {
        variant: String,
        downloaded: u64,
        total: Option<u64>,
        extracting: bool,
    },
    NativeDownloadFinished {
        variant: String,
        result: Result<PathBuf, String>,
    },
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusKind {
    Idle,
    Loading,
    Active,
    Error,
}

pub struct WindyAsrRsApp {
    settings: AppSettings,
    devices: Vec<AudioDeviceInfo>,
    ollama_models: Vec<String>,
    ollama_reachable: Option<bool>,
    show_advanced: bool,
    show_sidebar: bool,

    downloading_model: Option<String>,
    download_downloaded: u64,
    download_total: Option<u64>,
    download_error: Option<String>,
    download_cancel: Arc<AtomicBool>,

    downloading_native: Option<String>,
    native_dl_downloaded: u64,
    native_dl_total: Option<u64>,
    native_dl_extracting: bool,
    native_dl_error: Option<String>,
    native_dl_cancel: Arc<AtomicBool>,

    status_text: String,
    status_kind: StatusKind,
    audio_level: f32,
    audio_spectrum: [f32; SPECTRUM_BANDS],
    entries: Vec<SubtitleEntry>,
    copy_feedback_until: Option<Instant>,

    is_running: bool,
    stop_flag: Arc<AtomicBool>,
    gain_bits: Arc<AtomicU32>,
    worker_handle: Option<JoinHandle<()>>,

    ui_tx: Sender<UiEvent>,
    ui_rx: Receiver<UiEvent>,
    rt: Arc<tokio::runtime::Runtime>,
}

impl WindyAsrRsApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_cjk_fonts(&cc.egui_ctx);
        apply_dark_theme(&cc.egui_ctx);

        let mut settings = AppSettings::load();
        let devices = list_audio_devices();
        if settings.input_device.is_empty() && !devices.is_empty() {
            // 기본값으로 첫 번째 스피커 루프백 장치 우선 선택
            settings.input_device = devices[0].display_name.clone();
            let _ = settings.save();
        }

        let (ui_tx, ui_rx) = unbounded();
        let rt = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .build()
                .expect("tokio runtime"),
        );

        let gain_bits = Arc::new(AtomicU32::new(settings.audio_gain.to_bits()));
        let ui_lang = settings.effective_ui_lang();

        let app = Self {
            settings,
            devices,
            ollama_models: vec![
                "translategemma:4b".to_string(),
                "translategemma".to_string(),
            ],
            ollama_reachable: None,
            show_advanced: true,
            show_sidebar: true,
            downloading_model: None,
            download_downloaded: 0,
            download_total: None,
            download_error: None,
            download_cancel: Arc::new(AtomicBool::new(false)),
            downloading_native: None,
            native_dl_downloaded: 0,
            native_dl_total: None,
            native_dl_extracting: false,
            native_dl_error: None,
            native_dl_cancel: Arc::new(AtomicBool::new(false)),
            status_text: ui_lang.t("Ready", "대기 중").to_string(),
            status_kind: StatusKind::Idle,
            audio_level: 0.0,
            audio_spectrum: [0.0; SPECTRUM_BANDS],
            entries: Vec::new(),
            copy_feedback_until: None,
            is_running: false,
            stop_flag: Arc::new(AtomicBool::new(false)),
            gain_bits,
            worker_handle: None,
            ui_tx,
            ui_rx,
            rt,
        };

        app.refresh_ollama_models();
        app
    }

    #[inline]
    fn ui_lang(&self) -> UiLang {
        self.settings.effective_ui_lang()
    }

    fn refresh_ollama_models(&self) {
        let tx = self.ui_tx.clone();
        let url = self.settings.ollama_url.clone();
        self.rt.spawn(async move {
            match OllamaTranslator::check_and_list_models(&url).await {
                Ok(models) => {
                    let _ = tx.send(UiEvent::OllamaStatus {
                        reachable: true,
                        models,
                    });
                }
                Err(_) => {
                    let _ = tx.send(UiEvent::OllamaStatus {
                        reachable: false,
                        models: Vec::new(),
                    });
                }
            }
        });
    }

    fn start_model_download(&mut self, preset_name: &str) {
        if self.downloading_model.is_some() {
            return;
        }
        let Some(url) = cohere_model_download_url(preset_name) else {
            return;
        };
        let Some(filename) = preset_filename(preset_name) else {
            return;
        };

        let model = preset_name.to_string();
        let models_dir = default_models_dir();
        let final_path = models_dir.join(filename);
        let part_path = models_dir.join(format!("{filename}.part"));

        self.downloading_model = Some(model.clone());
        self.download_downloaded = 0;
        self.download_total = None;
        self.download_error = None;
        self.download_cancel.store(false, Ordering::SeqCst);

        let cancel = self.download_cancel.clone();
        let tx = self.ui_tx.clone();
        let url = url.to_string();

        self.rt.spawn(async move {
            let res: Result<PathBuf, String> = async {
                std::fs::create_dir_all(&models_dir)
                    .map_err(|e| format!("Failed to create models dir: {e}"))?;

                let client = reqwest::Client::builder()
                    .connect_timeout(Duration::from_secs(15))
                    .build()
                    .map_err(|e| format!("HTTP client error: {e}"))?;

                let mut resp = client
                    .get(&url)
                    .send()
                    .await
                    .map_err(|e| format!("Request failed: {e}"))?
                    .error_for_status()
                    .map_err(|e| format!("HTTP error: {e}"))?;

                let total = resp.content_length();
                let mut file = std::fs::File::create(&part_path)
                    .map_err(|e| format!("Cannot create file: {e}"))?;

                let mut downloaded: u64 = 0;
                let mut last_report: u64 = 0;
                while let Some(chunk) = resp
                    .chunk()
                    .await
                    .map_err(|e| format!("Download interrupted: {e}"))?
                {
                    if cancel.load(Ordering::Relaxed) {
                        drop(file);
                        let _ = std::fs::remove_file(&part_path);
                        return Err("Cancelled".to_string());
                    }
                    use std::io::Write;
                    file.write_all(&chunk)
                        .map_err(|e| format!("Write error: {e}"))?;
                    downloaded += chunk.len() as u64;
                    if downloaded.saturating_sub(last_report) >= 262_144 {
                        last_report = downloaded;
                        let _ = tx.send(UiEvent::DownloadProgress {
                            model: model.clone(),
                            downloaded,
                            total,
                        });
                    }
                }
                drop(file);
                if final_path.exists() {
                    let _ = std::fs::remove_file(&final_path);
                }
                std::fs::rename(&part_path, &final_path)
                    .map_err(|e| format!("Failed to finalize model file: {e}"))?;
                Ok(final_path)
            }
            .await;

            if res.is_err() {
                let _ = std::fs::remove_file(&part_path);
            }
            let _ = tx.send(UiEvent::DownloadFinished { model, result: res });
        });
    }

    fn start_native_download(&mut self, variant: &str) {
        if self.downloading_native.is_some() {
            return;
        }
        let is_ort_only = variant == "onnxruntime";
        let transcribe_url = if is_ort_only {
            None
        } else {
            let Some(u) = native_runtime_download_url(variant) else {
                return;
            };
            Some(u.to_string())
        };

        let variant_str = variant.to_string();
        let native_dir = if !self.settings.native_dll_dir.trim().is_empty() {
            PathBuf::from(self.settings.native_dll_dir.trim())
        } else {
            default_native_dir()
        };
        let part_path = native_dir.join(format!("transcribe-native-{variant_str}.tar.gz.part"));
        let ort_part_path = native_dir.join("onnxruntime-win-x64.zip.part");

        self.downloading_native = Some(variant_str.clone());
        self.native_dl_downloaded = 0;
        self.native_dl_total = None;
        self.native_dl_extracting = false;
        self.native_dl_error = None;
        self.native_dl_cancel.store(false, Ordering::SeqCst);

        let cancel = self.native_dl_cancel.clone();
        let tx = self.ui_tx.clone();

        self.rt.spawn(async move {
            let res: Result<PathBuf, String> = async {
                std::fs::create_dir_all(&native_dir)
                    .map_err(|e| format!("Failed to create native dir: {e}"))?;

                let client = reqwest::Client::builder()
                    .connect_timeout(Duration::from_secs(15))
                    .build()
                    .map_err(|e| format!("HTTP client error: {e}"))?;

                if let Some(url) = transcribe_url {
                    download_stream_to_file(
                        &client,
                        &url,
                        &part_path,
                        &cancel,
                        &tx,
                        &variant_str,
                    )
                    .await?;

                    let _ = tx.send(UiEvent::NativeDownloadProgress {
                        variant: variant_str.clone(),
                        downloaded: 0,
                        total: None,
                        extracting: true,
                    });

                    let archive_path = part_path.clone();
                    let dest_dir = native_dir.clone();
                    tokio::task::spawn_blocking(move || {
                        extract_tar_gz_strip_one(&archive_path, &dest_dir)
                    })
                    .await
                    .map_err(|e| format!("Extraction task failed: {e}"))??;

                    let _ = std::fs::remove_file(&part_path);
                    if !native_dir.join("transcribe.dll").is_file() {
                        return Err("transcribe.dll not found after extraction".to_string());
                    }
                }

                // Also install onnxruntime.dll for Silero VAD v5 if missing
                if is_ort_only || !native_dir.join("onnxruntime.dll").is_file() {
                    download_stream_to_file(
                        &client,
                        ONNXRUNTIME_WIN_X64_URL,
                        &ort_part_path,
                        &cancel,
                        &tx,
                        &variant_str,
                    )
                    .await?;

                    let _ = tx.send(UiEvent::NativeDownloadProgress {
                        variant: variant_str.clone(),
                        downloaded: 0,
                        total: None,
                        extracting: true,
                    });

                    let zip_path = ort_part_path.clone();
                    let dest_dir = native_dir.clone();
                    tokio::task::spawn_blocking(move || {
                        extract_onnxruntime_from_zip(&zip_path, &dest_dir)
                    })
                    .await
                    .map_err(|e| format!("ONNX Runtime extraction failed: {e}"))??;

                    let _ = std::fs::remove_file(&ort_part_path);
                }

                Ok(native_dir)
            }
            .await;

            if res.is_err() {
                let _ = std::fs::remove_file(&part_path);
                let _ = std::fs::remove_file(&ort_part_path);
            }
            let _ = tx.send(UiEvent::NativeDownloadFinished {
                variant: variant_str,
                result: res,
            });
        });
    }

    fn refresh_devices_and_models(&mut self) {
        self.devices = list_audio_devices();
        if self.settings.input_device.is_empty() && !self.devices.is_empty() {
            self.settings.input_device = self.devices[0].display_name.clone();
            let _ = self.settings.save();
        }
        self.refresh_ollama_models();
    }

    fn start_pipeline(&mut self) {
        if self.is_running {
            return;
        }
        let lang = self.ui_lang();

        let Some(native_dir) = self.settings.resolve_native_dir() else {
            self.status_text = lang
                .t(
                    "Error: transcribe.dll folder not found",
                    "오류: transcribe.dll 폴더를 찾을 수 없음",
                )
                .to_string();
            self.status_kind = StatusKind::Error;
            return;
        };

        let model_path = self.settings.resolve_model_path();
        if !model_path.is_file() {
            let name = model_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("model.gguf");
            self.status_text = format!(
                "{} ({name})",
                lang.t("Error: Cohere model not found", "오류: Cohere 모델 없음")
            );
            self.status_kind = StatusKind::Error;
            return;
        }

        self.is_running = true;
        self.stop_flag.store(false, Ordering::SeqCst);
        self.status_text = lang
            .t("Loading Cohere model...", "Cohere 모델 로딩 중...")
            .to_string();
        self.status_kind = StatusKind::Loading;

        let settings = self.settings.clone();
        let stop_flag = self.stop_flag.clone();
        let gain_bits = self.gain_bits.clone();
        let ui_tx = self.ui_tx.clone();
        let rt = self.rt.clone();

        let handle = thread::spawn(move || {
            run_pipeline_worker(
                native_dir, model_path, settings, stop_flag, gain_bits, ui_tx, rt, lang,
            );
        });
        self.worker_handle = Some(handle);
    }

    fn stop_pipeline(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(h) = self.worker_handle.take() {
            let _ = h.join();
        }
        self.is_running = false;
        self.audio_level = 0.0;
        self.audio_spectrum = [0.0; SPECTRUM_BANDS];
        self.status_text = self.ui_lang().t("Ready", "대기 중").to_string();
        self.status_kind = StatusKind::Idle;
    }

    fn drain_events(&mut self) {
        let mut got_audio = false;
        while let Ok(ev) = self.ui_rx.try_recv() {
            match ev {
                UiEvent::Status(msg, kind) => {
                    self.status_text = msg;
                    self.status_kind = kind;
                }
                UiEvent::AudioFrame { rms, spectrum } => {
                    got_audio = true;
                    self.audio_level = rms;
                    for (dst, &src) in self.audio_spectrum.iter_mut().zip(spectrum.iter()) {
                        // 상승은 빠르게(어택), 하강은 부드럽게(디케이) 보간
                        if src > *dst {
                            *dst = *dst * 0.35 + src * 0.65;
                        } else {
                            *dst = *dst * 0.78 + src * 0.22;
                        }
                    }
                }
                UiEvent::Subtitle(entry) => {
                    self.entries.push(entry);
                    if self.entries.len() > 500 {
                        self.entries.drain(0..100);
                    }
                }
                UiEvent::UpdateTranslation {
                    id,
                    translated_line,
                } => {
                    if let Some(entry) = self.entries.iter_mut().rev().find(|e| e.id == id) {
                        entry.translated_line = translated_line;
                        entry.created_at = Instant::now();
                    }
                }
                UiEvent::OllamaStatus { reachable, models } => {
                    self.ollama_reachable = Some(reachable);
                    if !models.is_empty() {
                        self.ollama_models = models;
                    }
                }
                UiEvent::DownloadProgress {
                    model,
                    downloaded,
                    total,
                } => {
                    if self.downloading_model.as_deref() == Some(model.as_str()) {
                        self.download_downloaded = downloaded;
                        self.download_total = total;
                    }
                }
                UiEvent::DownloadFinished { model, result } => {
                    self.downloading_model = None;
                    match result {
                        Ok(path) => {
                            info!("Downloaded model {} to {}", model, path.display());
                            self.download_error = None;
                            if self.status_kind == StatusKind::Error {
                                self.status_kind = StatusKind::Idle;
                                self.status_text =
                                    self.ui_lang().t("Ready", "대기 중").to_string();
                            }
                        }
                        Err(err) => {
                            if err != "Cancelled" {
                                error!("Model download failed ({}): {}", model, err);
                                self.download_error = Some(err);
                            }
                        }
                    }
                }
                UiEvent::NativeDownloadProgress {
                    variant,
                    downloaded,
                    total,
                    extracting,
                } => {
                    if self.downloading_native.as_deref() == Some(variant.as_str()) {
                        self.native_dl_downloaded = downloaded;
                        self.native_dl_total = total;
                        self.native_dl_extracting = extracting;
                    }
                }
                UiEvent::NativeDownloadFinished { variant, result } => {
                    self.downloading_native = None;
                    self.native_dl_extracting = false;
                    match result {
                        Ok(path) => {
                            info!(
                                "Installed native runtime ({}) into {}",
                                variant,
                                path.display()
                            );
                            self.native_dl_error = None;
                            if variant == "cpu-vulkan" && self.settings.cohere_backend == "cuda" {
                                self.settings.cohere_backend = "vulkan".to_string();
                                let _ = self.settings.save();
                            }
                            if self.status_kind == StatusKind::Error {
                                self.status_kind = StatusKind::Idle;
                                self.status_text =
                                    self.ui_lang().t("Ready", "대기 중").to_string();
                            }
                        }
                        Err(err) => {
                            if err != "Cancelled" {
                                error!("Native runtime download failed ({}): {}", variant, err);
                                self.native_dl_error = Some(err);
                            }
                        }
                    }
                }
                UiEvent::Stopped => {
                    self.is_running = false;
                    self.audio_level = 0.0;
                    self.audio_spectrum = [0.0; SPECTRUM_BANDS];
                }
            }
        }
        // 새 오디오 청크가 없는 프레임(무음/일시정지)에서는 자연스럽게 감쇠
        if !got_audio && self.is_running {
            self.audio_level *= 0.85;
            for dst in &mut self.audio_spectrum {
                *dst *= 0.86;
            }
        }
    }

    fn render_header(&mut self, ctx: &egui::Context) {
        let header_frame = egui::Frame::NONE
            .fill(Theme::BG_PANEL)
            .stroke(Stroke::new(1.0_f32, Theme::BORDER))
            .inner_margin(egui::Margin::symmetric(16, 10));

        egui::TopBottomPanel::top("header")
            .frame(header_frame)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;

                    ui.label(
                        egui::RichText::new("Windy ASR")
                            .size(18.0)
                            .strong()
                            .color(Theme::TEXT_PRIMARY),
                    );

                    pill_badge(
                        ui,
                        concat!("v", env!("CARGO_PKG_VERSION"), " • Cohere Transcribe 2.0 + Ollama"),
                        Theme::BG_CARD,
                        Theme::BORDER,
                        Theme::TEXT_SECONDARY,
                        None,
                        11.5,
                    );

                    let (bg, border, fg, dot) = match self.status_kind {
                        StatusKind::Idle => (
                            Theme::BG_CARD,
                            Theme::BORDER,
                            Theme::TEXT_SECONDARY,
                            Theme::TEXT_MUTED,
                        ),
                        StatusKind::Loading => {
                            (Theme::BLUE_BG, Theme::BLUE_BORDER, Theme::BLUE, Theme::BLUE)
                        }
                        StatusKind::Active => (
                            Theme::EMERALD_BG,
                            Theme::EMERALD_BORDER,
                            Theme::EMERALD,
                            Theme::EMERALD,
                        ),
                        StatusKind::Error => (
                            Theme::RED_BG,
                            Theme::RED_BORDER,
                            Theme::RED_TEXT,
                            Theme::RED_TEXT,
                        ),
                    };
                    pill_badge(ui, &self.status_text, bg, border, fg, Some(dot), 11.5);

                    // 우측 토글 & 보조 아이콘 버튼
                    let lang = self.ui_lang();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;

                        if icon_square_button(
                            ui,
                            lang.short_label(),
                            lang.t("Switch UI language (EN / KO)", "UI 언어 전환 (EN / KO)"),
                        )
                        .clicked()
                        {
                            let next = lang.toggle();
                            self.settings.ui_language = next.code().to_string();
                            let _ = self.settings.save();
                            if self.status_kind == StatusKind::Idle {
                                self.status_text = next.t("Ready", "대기 중").to_string();
                            }
                        }

                        if icon_square_button(
                            ui,
                            "↻",
                            lang.t(
                                "Refresh audio devices & Ollama models",
                                "오디오 장치 및 Ollama 모델 목록 새로고침",
                            ),
                        )
                        .clicked()
                        {
                            self.refresh_devices_and_models();
                        }

                        let sidebar_icon = if self.show_sidebar { "◧" } else { "☰" };
                        let sidebar_tip = if self.show_sidebar {
                            lang.t("Hide sidebar", "좌측 설정 패널 접기")
                        } else {
                            lang.t("Show sidebar", "좌측 설정 패널 펼치기")
                        };
                        if icon_square_button(ui, sidebar_icon, sidebar_tip).clicked() {
                            self.show_sidebar = !self.show_sidebar;
                        }

                        ui.add_space(4.0);

                        if toggle_switch(
                            ui,
                            &mut self.settings.overlay_click_through,
                            Theme::EMERALD,
                        )
                        .changed()
                        {
                            let _ = self.settings.save();
                        }
                        let ct_label = if self.settings.overlay_click_through {
                            lang.t("Click-through ON", "클릭 투과 ON")
                        } else {
                            lang.t("Click-through OFF", "클릭 투과 OFF")
                        };
                        ui.label(
                            egui::RichText::new(ct_label)
                                .size(12.0)
                                .color(Theme::TEXT_SECONDARY),
                        );

                        ui.add_space(4.0);

                        if toggle_switch(ui, &mut self.settings.overlay_enabled, Theme::EMERALD)
                            .changed()
                        {
                            let _ = self.settings.save();
                        }
                        let ov_label = if self.settings.overlay_enabled {
                            lang.t("Overlay ON", "오버레이 ON")
                        } else {
                            lang.t("Overlay OFF", "오버레이 OFF")
                        };
                        ui.label(
                            egui::RichText::new(ov_label)
                                .size(12.0)
                                .color(Theme::TEXT_SECONDARY),
                        );
                    });
                });
            });
    }

    fn render_sidebar(&mut self, ctx: &egui::Context) {
        if !self.show_sidebar {
            return;
        }

        let sidebar_frame = egui::Frame::NONE
            .fill(Theme::BG_PANEL)
            .stroke(Stroke::new(1.0_f32, Theme::BORDER))
            .inner_margin(egui::Margin::symmetric(14, 14));

        egui::SidePanel::left("controls_sidebar")
            .resizable(false)
            .exact_width(292.0)
            .frame(sidebar_frame)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let avail_w = ui.available_width();
                        let lang = self.ui_lang();

                        // 1. 시작 / 정지 액션 버튼 행
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let start_w = (avail_w - 8.0) * 0.62;
                            let stop_w = (avail_w - 8.0) - start_w;

                            let start_fill = if self.is_running {
                                Theme::TEAL_DIM
                            } else {
                                Theme::TEAL
                            };
                            let start_text_color = if self.is_running {
                                Theme::TEXT_SECONDARY
                            } else {
                                Color32::from_rgb(10, 22, 26)
                            };
                            let start_btn = egui::Button::new(
                                egui::RichText::new(lang.t("▶  Start Live ASR", "▶  실시간 인식 시작"))
                                    .size(13.5)
                                    .strong()
                                    .color(start_text_color),
                            )
                            .fill(start_fill)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(7))
                            .min_size(Vec2::new(start_w, 38.0));

                            if ui.add_enabled(!self.is_running, start_btn).clicked() {
                                self.start_pipeline();
                            }

                            let stop_fill = if self.is_running {
                                Theme::CORAL
                            } else {
                                Theme::CORAL_DIM
                            };
                            let stop_text_color = if self.is_running {
                                Color32::WHITE
                            } else {
                                Theme::TEXT_SECONDARY
                            };
                            let stop_btn = egui::Button::new(
                                egui::RichText::new(lang.t("■  Stop", "■  정지"))
                                    .size(13.5)
                                    .strong()
                                    .color(stop_text_color),
                            )
                            .fill(stop_fill)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(7))
                            .min_size(Vec2::new(stop_w, 38.0));

                            if ui.add_enabled(self.is_running, stop_btn).clicked() {
                                self.stop_pipeline();
                            }
                        });

                        ui.add_space(12.0);

                        // 1-a. Native ASR 런타임 (transcribe.dll + onnxruntime.dll) 미설치 / 다운로드 진행 카드
                        let native_missing = self.settings.resolve_native_dir().is_none();
                        let ort_missing = resolve_onnxruntime_dll().is_none();
                        if native_missing || ort_missing || self.downloading_native.is_some() {
                            egui::Frame::NONE
                                .fill(Theme::BG_CARD)
                                .stroke(Stroke::new(1.0_f32, Theme::AMBER_BORDER))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(egui::Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.set_width(avail_w - 22.0);
                                    if let Some(ref dl_var) = self.downloading_native.clone() {
                                        let mb_done =
                                            self.native_dl_downloaded as f64 / (1024.0 * 1024.0);
                                        let (frac, text) = if self.native_dl_extracting {
                                            (
                                                1.0,
                                                lang.t(
                                                    "Extracting native DLLs...",
                                                    "네이티브 DLL 압축 해제 중...",
                                                )
                                                .to_string(),
                                            )
                                        } else if let Some(tot) = self.native_dl_total {
                                            let mb_tot = tot as f64 / (1024.0 * 1024.0);
                                            let f = (self.native_dl_downloaded as f32
                                                / tot.max(1) as f32)
                                                .clamp(0.0, 1.0);
                                            (
                                                f,
                                                format!(
                                                    "{}: {mb_done:.1} / {mb_tot:.1} MB ({:.0}%)",
                                                    lang.t("Downloading", "다운로드 중"),
                                                    f * 100.0
                                                ),
                                            )
                                        } else {
                                            (
                                                0.0,
                                                format!(
                                                    "{}: {mb_done:.1} MB",
                                                    lang.t("Downloading", "다운로드 중")
                                                ),
                                            )
                                        };
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "transcribe.dll ({dl_var})"
                                            ))
                                            .size(11.5)
                                            .strong()
                                            .color(Theme::TEXT_PRIMARY),
                                        );
                                        ui.add_space(4.0);
                                        ui.add(
                                            egui::ProgressBar::new(frac)
                                                .desired_height(6.0)
                                                .fill(Theme::TEAL),
                                        );
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(text)
                                                    .size(10.5)
                                                    .color(Theme::TEXT_SECONDARY),
                                            );
                                            if !self.native_dl_extracting {
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        if ui
                                                            .small_button(lang.t("Cancel", "취소"))
                                                            .clicked()
                                                        {
                                                            self.native_dl_cancel
                                                                .store(true, Ordering::SeqCst);
                                                        }
                                                    },
                                                );
                                            }
                                        });
                                    } else if native_missing {
                                        ui.label(
                                            egui::RichText::new(lang.t(
                                                "Native ASR runtime missing",
                                                "네이티브 ASR 런타임 미설치",
                                            ))
                                            .size(11.5)
                                            .strong()
                                            .color(Theme::AMBER),
                                        );
                                        ui.add_space(4.0);
                                        let half_w = ((avail_w - 28.0) / 2.0).max(80.0);
                                        ui.horizontal(|ui| {
                                            let vk_btn = egui::Button::new(
                                                egui::RichText::new(lang.t(
                                                    "⬇ Vulkan / CPU",
                                                    "⬇ Vulkan / CPU",
                                                ))
                                                .size(11.0)
                                                .strong()
                                                .color(Color32::WHITE),
                                            )
                                            .fill(Theme::BLUE_BG)
                                            .stroke(Stroke::new(1.0_f32, Theme::BLUE_BORDER))
                                            .corner_radius(CornerRadius::same(6))
                                            .min_size(Vec2::new(half_w, 28.0));
                                            if ui.add(vk_btn).clicked() {
                                                self.start_native_download("cpu-vulkan");
                                            }

                                            let cu_btn = egui::Button::new(
                                                egui::RichText::new(lang.t(
                                                    "⬇ CUDA",
                                                    "⬇ CUDA",
                                                ))
                                                .size(11.0)
                                                .strong()
                                                .color(Color32::WHITE),
                                            )
                                            .fill(Theme::BLUE_BG)
                                            .stroke(Stroke::new(1.0_f32, Theme::BLUE_BORDER))
                                            .corner_radius(CornerRadius::same(6))
                                            .min_size(Vec2::new(half_w, 28.0));
                                            if ui.add(cu_btn).clicked() {
                                                self.start_native_download("cuda");
                                            }
                                        });
                                        if let Some(ref err) = self.native_dl_error {
                                            ui.add_space(3.0);
                                            ui.label(
                                                egui::RichText::new(err)
                                                    .size(10.5)
                                                    .color(Theme::RED_TEXT),
                                            );
                                        }
                                    } else if ort_missing {
                                        ui.label(
                                            egui::RichText::new(lang.t(
                                                "Silero VAD runtime (onnxruntime.dll) missing",
                                                "Silero VAD 런타임(onnxruntime.dll) 미설치",
                                            ))
                                            .size(11.5)
                                            .strong()
                                            .color(Theme::AMBER),
                                        );
                                        ui.add_space(4.0);
                                        let ort_btn = egui::Button::new(
                                            egui::RichText::new(lang.t(
                                                "⬇ Download onnxruntime.dll (~10 MB)",
                                                "⬇ onnxruntime.dll 다운로드 (~10 MB)",
                                            ))
                                            .size(11.0)
                                            .strong()
                                            .color(Color32::WHITE),
                                        )
                                        .fill(Theme::BLUE_BG)
                                        .stroke(Stroke::new(1.0_f32, Theme::BLUE_BORDER))
                                        .corner_radius(CornerRadius::same(6))
                                        .min_size(Vec2::new(avail_w - 22.0, 28.0));
                                        if ui.add(ort_btn).clicked() {
                                            self.start_native_download("onnxruntime");
                                        }
                                        if let Some(ref err) = self.native_dl_error {
                                            ui.add_space(3.0);
                                            ui.label(
                                                egui::RichText::new(err)
                                                    .size(10.5)
                                                    .color(Theme::RED_TEXT),
                                            );
                                        }
                                    }
                                });
                            ui.add_space(8.0);
                        }

                        // 1-b. 선택된 Cohere 모델 미설치 / 다운로드 진행 카드
                        let selected_model = self.settings.cohere_model.clone();
                        let model_missing = !is_model_available(&selected_model)
                            && cohere_model_download_url(&selected_model).is_some();
                        if model_missing || self.downloading_model.is_some() {
                            egui::Frame::NONE
                                .fill(Theme::BG_CARD)
                                .stroke(Stroke::new(1.0_f32, Theme::BLUE_BORDER))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(egui::Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.set_width(avail_w - 22.0);
                                    if let Some(ref dl_name) = self.downloading_model.clone() {
                                        let mb_done =
                                            self.download_downloaded as f64 / (1024.0 * 1024.0);
                                        let (frac, text) = if let Some(tot) = self.download_total {
                                            let mb_tot = tot as f64 / (1024.0 * 1024.0);
                                            let f = (self.download_downloaded as f32
                                                / tot.max(1) as f32)
                                                .clamp(0.0, 1.0);
                                            (
                                                f,
                                                format!(
                                                    "{}: {mb_done:.1} / {mb_tot:.1} MB ({:.0}%)",
                                                    lang.t("Downloading", "다운로드 중"),
                                                    f * 100.0
                                                ),
                                            )
                                        } else {
                                            (
                                                0.0,
                                                format!(
                                                    "{}: {mb_done:.1} MB",
                                                    lang.t("Downloading", "다운로드 중")
                                                ),
                                            )
                                        };
                                        ui.label(
                                            egui::RichText::new(dl_name)
                                                .size(11.5)
                                                .strong()
                                                .color(Theme::TEXT_PRIMARY),
                                        );
                                        ui.add_space(4.0);
                                        ui.add(
                                            egui::ProgressBar::new(frac)
                                                .desired_height(6.0)
                                                .fill(Theme::TEAL),
                                        );
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(text)
                                                    .size(10.5)
                                                    .color(Theme::TEXT_SECONDARY),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .small_button(lang.t("Cancel", "취소"))
                                                        .clicked()
                                                    {
                                                        self.download_cancel
                                                            .store(true, Ordering::SeqCst);
                                                    }
                                                },
                                            );
                                        });
                                    } else {
                                        ui.label(
                                            egui::RichText::new(lang.t(
                                                "ASR model not found locally",
                                                "ASR 모델이 설치되어 있지 않습니다",
                                            ))
                                            .size(11.5)
                                            .strong()
                                            .color(Theme::BLUE),
                                        );
                                        ui.add_space(4.0);
                                        let dl_btn = egui::Button::new(
                                            egui::RichText::new(format!(
                                                "⬇  {} ({selected_model})",
                                                lang.t("Download Model", "모델 다운로드")
                                            ))
                                            .size(11.5)
                                            .strong()
                                            .color(Color32::WHITE),
                                        )
                                        .fill(Theme::BLUE_BG)
                                        .stroke(Stroke::new(1.0_f32, Theme::BLUE_BORDER))
                                        .corner_radius(CornerRadius::same(6))
                                        .min_size(Vec2::new(avail_w - 22.0, 28.0));
                                        if ui.add(dl_btn).clicked() {
                                            self.start_model_download(&selected_model);
                                        }
                                        if let Some(ref err) = self.download_error {
                                            ui.add_space(3.0);
                                            ui.label(
                                                egui::RichText::new(err)
                                                    .size(10.5)
                                                    .color(Theme::RED_TEXT),
                                            );
                                        }
                                    }
                                });
                            ui.add_space(10.0);
                        }

                        // 2. 실시간 오디오 스펙트럼 카드
                        let rms_db = if self.audio_level > 1e-6 {
                            20.0 * self.audio_level.log10()
                        } else {
                            -60.0
                        };
                        audio_waveform_card(ui, &self.audio_spectrum, rms_db, self.is_running);

                        ui.add_space(16.0);

                        // 3. 오디오 및 언어 설정 섹션
                        ui.label(
                            egui::RichText::new(lang.t("Audio & Language", "오디오 및 언어 설정"))
                                .size(13.0)
                                .strong()
                                .color(Theme::TEXT_PRIMARY),
                        );
                        ui.add_space(6.0);

                        // 입력 언어
                        ui.label(
                            egui::RichText::new(lang.t("Input Language", "입력 언어"))
                                .size(11.5)
                                .color(Theme::TEXT_MUTED),
                        );
                        let selected_lang = SUPPORTED_LANGUAGES
                            .iter()
                            .find(|(c, _, _)| *c == self.settings.input_language)
                            .map(|(_, en, ko)| lang.t(en, ko))
                            .unwrap_or(&self.settings.input_language);
                        egui::ComboBox::from_id_salt("input_lang")
                            .width(avail_w)
                            .truncate()
                            .selected_text(selected_lang)
                            .show_ui(ui, |ui| {
                                for (code, en, ko) in SUPPORTED_LANGUAGES {
                                    if ui
                                        .selectable_value(
                                            &mut self.settings.input_language,
                                            code.to_string(),
                                            lang.t(en, ko),
                                        )
                                        .changed()
                                    {
                                        self.settings.source_language = code.to_string();
                                        let _ = self.settings.save();
                                    }
                                }
                            });

                        ui.add_space(8.0);

                        // 오디오 장치
                        ui.label(
                            egui::RichText::new(lang.t("Audio Device", "오디오 장치"))
                                .size(11.5)
                                .color(Theme::TEXT_MUTED),
                        );
                        let selected_dev_label = self
                            .devices
                            .iter()
                            .find(|d| d.display_name == self.settings.input_device)
                            .map(|d| d.localized_label(lang))
                            .unwrap_or_else(|| self.settings.input_device.clone());
                        egui::ComboBox::from_id_salt("audio_dev")
                            .width(avail_w)
                            .truncate()
                            .selected_text(selected_dev_label)
                            .show_ui(ui, |ui| {
                                for d in &self.devices {
                                    if ui
                                        .selectable_value(
                                            &mut self.settings.input_device,
                                            d.display_name.clone(),
                                            d.localized_label(lang),
                                        )
                                        .changed()
                                    {
                                        let _ = self.settings.save();
                                    }
                                }
                            });

                        ui.add_space(10.0);

                        // 증폭 슬라이더 + 청록 뱃지
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(lang.t("Gain", "증폭"))
                                    .size(12.0)
                                    .color(Theme::TEXT_SECONDARY),
                            );
                            pill_badge(
                                ui,
                                &format!("{:.1}x", self.settings.audio_gain),
                                Color32::from_rgb(18, 52, 56),
                                Color32::from_rgb(28, 108, 112),
                                Theme::TEAL_HOVER,
                                None,
                                11.0,
                            );
                        });
                        if teal_slider(ui, &mut self.settings.audio_gain, 0.5..=4.0).changed() {
                            self.gain_bits
                                .store(self.settings.audio_gain.to_bits(), Ordering::Relaxed);
                            let _ = self.settings.save();
                        }

                        ui.add_space(8.0);

                        // 토글 행: 실시간 번역 + 번역 언어 선택
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(lang.t("Live Translation", "실시간 번역"))
                                    .size(12.5)
                                    .color(Theme::TEXT_PRIMARY),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if toggle_switch(
                                        ui,
                                        &mut self.settings.translation_enabled,
                                        Theme::TEAL,
                                    )
                                    .changed()
                                    {
                                        let _ = self.settings.save();
                                        if self.settings.translation_enabled {
                                            self.refresh_ollama_models();
                                        }
                                    }
                                },
                            );
                        });

                        if self.settings.translation_enabled {
                            if self.ollama_reachable == Some(false) {
                                ui.add_space(4.0);
                                egui::Frame::NONE
                                    .fill(Theme::RED_BG)
                                    .stroke(Stroke::new(1.0_f32, Theme::RED_BORDER))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(egui::Margin::symmetric(8, 6))
                                    .show(ui, |ui| {
                                        ui.set_width(avail_w - 18.0);
                                        ui.label(
                                            egui::RichText::new(lang.t(
                                                "Ollama server not detected",
                                                "Ollama 서버가 감지되지 않았습니다",
                                            ))
                                            .size(11.0)
                                            .strong()
                                            .color(Theme::RED_TEXT),
                                        );
                                        ui.label(
                                            egui::RichText::new(&self.settings.ollama_url)
                                                .size(10.0)
                                                .monospace()
                                                .color(Theme::TEXT_SECONDARY),
                                        );
                                        ui.add_space(2.0);
                                        ui.horizontal(|ui| {
                                            ui.hyperlink_to(
                                                egui::RichText::new(
                                                    lang.t("Install Ollama", "Ollama 설치 안내"),
                                                )
                                                .size(10.5)
                                                .color(Theme::TEAL_HOVER),
                                                "https://ollama.com/download",
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .small_button(lang.t("Retry", "다시 확인"))
                                                        .clicked()
                                                    {
                                                        self.refresh_ollama_models();
                                                    }
                                                },
                                            );
                                        });
                                    });
                            }
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(lang.t("Target Language", "번역 언어"))
                                    .size(11.5)
                                    .color(Theme::TEXT_MUTED),
                            );
                            let selected_target = TARGET_LANGUAGES
                                .iter()
                                .find(|(c, _, _)| *c == self.settings.target_language)
                                .map(|(_, en, ko)| lang.t(en, ko))
                                .unwrap_or(&self.settings.target_language);
                            egui::ComboBox::from_id_salt("target_lang")
                                .width(avail_w)
                                .truncate()
                                .selected_text(selected_target)
                                .show_ui(ui, |ui| {
                                    for (code, en, ko) in TARGET_LANGUAGES {
                                        if ui
                                            .selectable_value(
                                                &mut self.settings.target_language,
                                                code.to_string(),
                                                lang.t(en, ko),
                                            )
                                            .changed()
                                        {
                                            let _ = self.settings.save();
                                        }
                                    }
                                });
                        }

                        ui.add_space(6.0);

                        // 토글 행: 세션 녹음 저장
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(lang.t("Save Session Recording", "세션 녹음 저장"))
                                    .size(12.5)
                                    .color(Theme::TEXT_PRIMARY),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if toggle_switch(
                                        ui,
                                        &mut self.settings.save_recording_enabled,
                                        Theme::TEAL,
                                    )
                                    .changed()
                                    {
                                        let _ = self.settings.save();
                                    }
                                },
                            );
                        });

                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(6.0);

                        // 4. 고급 설정 (접이식)
                        let adv_header = ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(lang.t("Advanced Settings", "고급 설정"))
                                    .size(13.0)
                                    .strong()
                                    .color(Theme::TEXT_PRIMARY),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let arrow = if self.show_advanced { "⌄" } else { "›" };
                                    ui.label(
                                        egui::RichText::new(arrow)
                                            .size(14.0)
                                            .color(Theme::TEXT_SECONDARY),
                                    );
                                },
                            );
                        });
                        if ui
                            .interact(
                                adv_header.response.rect,
                                ui.id().with("adv_toggle_area"),
                                egui::Sense::click(),
                            )
                            .clicked()
                        {
                            self.show_advanced = !self.show_advanced;
                        }

                        if self.show_advanced {
                            ui.add_space(8.0);
                            let col_gap = 8.0;
                            let left_w = (avail_w - col_gap) * 0.62;
                            let right_w = (avail_w - col_gap) - left_w;

                            // 행 1: Cohere 모델 | 백엔드
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = col_gap;
                                ui.vertical(|ui| {
                                    ui.set_width(left_w);
                                    ui.label(
                                        egui::RichText::new(lang.t("Cohere Model", "Cohere 모델"))
                                            .size(11.0)
                                            .color(Theme::TEXT_MUTED),
                                    );
                                    egui::ComboBox::from_id_salt("cohere_model")
                                        .width(left_w)
                                        .truncate()
                                        .selected_text(&self.settings.cohere_model)
                                        .show_ui(ui, |ui| {
                                            for (preset, _) in COHERE_MODEL_PRESETS {
                                                let avail = if is_model_available(preset) {
                                                    "✓"
                                                } else {
                                                    lang.t("Not installed", "미설치")
                                                };
                                                let label = format!("{preset} ({avail})");
                                                if ui
                                                    .selectable_value(
                                                        &mut self.settings.cohere_model,
                                                        preset.to_string(),
                                                        label,
                                                    )
                                                    .changed()
                                                {
                                                    let _ = self.settings.save();
                                                }
                                            }
                                        });
                                });

                                ui.vertical(|ui| {
                                    ui.set_width(right_w);
                                    ui.label(
                                        egui::RichText::new(lang.t("Backend", "백엔드"))
                                            .size(11.0)
                                            .color(Theme::TEXT_MUTED),
                                    );
                                    egui::ComboBox::from_id_salt("cohere_backend")
                                        .width(right_w)
                                        .selected_text(&self.settings.cohere_backend)
                                        .show_ui(ui, |ui| {
                                            for b in ["auto", "cuda", "vulkan", "cpu"] {
                                                if ui
                                                    .selectable_value(
                                                        &mut self.settings.cohere_backend,
                                                        b.to_string(),
                                                        b,
                                                    )
                                                    .changed()
                                                {
                                                    let _ = self.settings.save();
                                                }
                                            }
                                        });
                                });
                            });

                            ui.add_space(8.0);

                            // 행 2: Ollama 번역 모델 | 어조
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = col_gap;
                                ui.vertical(|ui| {
                                    ui.set_width(left_w);
                                    ui.label(
                                        egui::RichText::new(lang.t("Ollama Model", "Ollama 번역 모델"))
                                            .size(11.0)
                                            .color(Theme::TEXT_MUTED),
                                    );
                                    egui::ComboBox::from_id_salt("ollama_model")
                                        .width(left_w)
                                        .truncate()
                                        .selected_text(&self.settings.ollama_model)
                                        .show_ui(ui, |ui| {
                                            for m in &self.ollama_models {
                                                if ui
                                                    .selectable_value(
                                                        &mut self.settings.ollama_model,
                                                        m.clone(),
                                                        m,
                                                    )
                                                    .changed()
                                                {
                                                    let _ = self.settings.save();
                                                }
                                            }
                                        });
                                });

                                ui.vertical(|ui| {
                                    ui.set_width(right_w);
                                    ui.label(
                                        egui::RichText::new(lang.t("Tone", "어조"))
                                            .size(11.0)
                                            .color(Theme::TEXT_MUTED),
                                    );
                                    let tone_label = match self.settings.translation_tone.as_str() {
                                        "polite" => lang.t("Polite", "해요체"),
                                        "informal" => lang.t("Casual", "반말"),
                                        "as_is" => lang.t("Original", "원문 유지"),
                                        other => other,
                                    };
                                    egui::ComboBox::from_id_salt("tone")
                                        .width(right_w)
                                        .selected_text(tone_label)
                                        .show_ui(ui, |ui| {
                                            for (k, lbl) in [
                                                ("polite", lang.t("Polite", "해요체")),
                                                ("informal", lang.t("Casual", "반말")),
                                                ("as_is", lang.t("Original", "원문 유지")),
                                            ] {
                                                if ui
                                                    .selectable_value(
                                                        &mut self.settings.translation_tone,
                                                        k.to_string(),
                                                        lbl,
                                                    )
                                                    .changed()
                                                {
                                                    let _ = self.settings.save();
                                                }
                                            }
                                        });
                                });
                            });

                            ui.add_space(10.0);

                            // 침묵 대기 슬라이더
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(lang.t("Silence Wait", "침묵 대기"))
                                        .size(12.0)
                                        .color(Theme::TEXT_SECONDARY),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{:.2}s",
                                                self.settings.post_speech_silence_duration
                                            ))
                                            .size(11.5)
                                            .monospace()
                                            .color(Theme::TEXT_SECONDARY),
                                        );
                                    },
                                );
                            });
                            if teal_slider(
                                ui,
                                &mut self.settings.post_speech_silence_duration,
                                0.15..=1.5,
                            )
                            .changed()
                            {
                                let _ = self.settings.save();
                            }

                            ui.add_space(6.0);

                            // 최소 발화 슬라이더
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(lang.t("Min Utterance", "최소 발화"))
                                        .size(12.0)
                                        .color(Theme::TEXT_SECONDARY),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{:.2}s",
                                                self.settings.min_length_of_recording
                                            ))
                                            .size(11.5)
                                            .monospace()
                                            .color(Theme::TEXT_SECONDARY),
                                        );
                                    },
                                );
                            });
                            if teal_slider(
                                ui,
                                &mut self.settings.min_length_of_recording,
                                0.15..=0.8,
                            )
                            .changed()
                            {
                                let _ = self.settings.save();
                            }

                            ui.add_space(6.0);

                            // Silero VAD 임계값 슬라이더
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(
                                        lang.t("Silero VAD Threshold", "Silero VAD 임계값"),
                                    )
                                    .size(12.0)
                                    .color(Theme::TEXT_SECONDARY),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{:.2}",
                                                self.settings.vad_threshold
                                            ))
                                            .size(11.5)
                                            .monospace()
                                            .color(Theme::TEXT_SECONDARY),
                                        );
                                    },
                                );
                            });
                            if teal_slider(ui, &mut self.settings.vad_threshold, 0.10..=0.90)
                                .changed()
                            {
                                let _ = self.settings.save();
                            }
                        }
                    });
            });
    }

    fn render_timeline_panel(&mut self, ctx: &egui::Context) {
        let central_frame = egui::Frame::NONE
            .fill(Theme::BG_ROOT)
            .inner_margin(egui::Margin::symmetric(20, 14));

        egui::CentralPanel::default()
            .frame(central_frame)
            .show(ctx, |ui| {
                // 상단 타이틀 + 우측 액션 버튼
                let lang = self.ui_lang();
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(
                            lang.t("Live Transcription & Translation", "실시간 인식 및 번역 기록"),
                        )
                        .size(15.0)
                        .strong()
                        .color(Theme::TEXT_PRIMARY),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;

                        if outline_button(ui, lang.t("🗑  Clear", "🗑  기록 비우기")).clicked() {
                            self.entries.clear();
                        }

                        let copied_active = self
                            .copy_feedback_until
                            .map(|t| Instant::now() < t)
                            .unwrap_or(false);
                        let copy_label = if copied_active {
                            lang.t("✓  Copied", "✓  복사됨")
                        } else {
                            lang.t("📋  Copy All", "📋  텍스트 복사")
                        };
                        if outline_button(ui, copy_label).clicked() {
                            let all = self
                                .entries
                                .iter()
                                .map(|e| {
                                    if !e.original_line.is_empty()
                                        && e.original_line != e.translated_line
                                    {
                                        format!(
                                            "[{}] {} ({})",
                                            e.timestamp, e.translated_line, e.original_line
                                        )
                                    } else {
                                        format!("[{}] {}", e.timestamp, e.translated_line)
                                    }
                                })
                                .collect::<Vec<_>>()
                                .join("\n");
                            ctx.copy_text(all);
                            self.copy_feedback_until =
                                Some(Instant::now() + Duration::from_millis(1500));
                        }
                    });
                });

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);

                if self.entries.is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new(lang.t(
                                    "No transcription history yet",
                                    "아직 인식된 자막 기록이 없습니다",
                                ))
                                .size(14.5)
                                .strong()
                                .color(Theme::TEXT_SECONDARY),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(lang.t(
                                    "Click 'Start Live ASR' on the left to begin speech recognition and translation.",
                                    "좌측의 '실시간 인식 시작' 버튼을 눌러 음성 인식과 번역을 시작하세요.",
                                ))
                                .size(12.5)
                                .color(Theme::TEXT_MUTED),
                            );
                        });
                    });
                    return;
                }

                // 타임라인 스크롤 리스트
                let total = self.entries.len();
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut dot_centers: Vec<(Pos2, bool)> = Vec::with_capacity(total);

                        for (idx, entry) in self.entries.iter().enumerate() {
                            let is_latest = idx + 1 == total;
                            let row_res = ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;

                                // 타임라인 도트 자리 확보 (좌측 16px)
                                let (dot_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(16.0, 22.0),
                                    egui::Sense::hover(),
                                );
                                dot_centers.push((dot_rect.center(), is_latest));

                                // 타임스탬프 pill
                                egui::Frame::NONE
                                    .fill(Theme::BG_CARD)
                                    .stroke(Stroke::new(1.0_f32, Theme::BORDER))
                                    .corner_radius(CornerRadius::same(5))
                                    .inner_margin(egui::Margin::symmetric(7, 2))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(&entry.timestamp)
                                                .size(11.5)
                                                .monospace()
                                                .color(if is_latest {
                                                    Theme::TEXT_PRIMARY
                                                } else {
                                                    Theme::TEXT_SECONDARY
                                                }),
                                        );
                                    });

                                // 본문 텍스트 (번역문 + 선택적 원문 서브라인)
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 3.0;
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&entry.translated_line)
                                                .size(13.8)
                                                .color(if is_latest {
                                                    Color32::WHITE
                                                } else {
                                                    Color32::from_rgb(218, 226, 238)
                                                }),
                                        )
                                        .wrap(),
                                    );
                                    if !entry.original_line.is_empty()
                                        && entry.original_line != entry.translated_line
                                    {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(&entry.original_line)
                                                    .size(12.0)
                                                    .color(Theme::TEXT_MUTED),
                                            )
                                            .wrap(),
                                        );
                                    }
                                });
                            });

                            let _ = row_res;
                            ui.add_space(10.0);
                        }

                        // 타임라인 수직선 및 도트 오버레이 페인팅
                        let painter = ui.painter();
                        if dot_centers.len() >= 2 {
                            let first = dot_centers.first().unwrap().0;
                            let last = dot_centers.last().unwrap().0;
                            painter.line_segment(
                                [first, last],
                                Stroke::new(1.5_f32, Theme::BORDER),
                            );
                        }
                        for (center, is_latest) in dot_centers {
                            if is_latest {
                                painter.circle_filled(
                                    center,
                                    6.0,
                                    Color32::from_rgba_unmultiplied(26, 194, 179, 55),
                                );
                                painter.circle_filled(center, 3.5, Theme::TEAL);
                            } else {
                                painter.circle_filled(center, 3.2, Color32::from_rgb(78, 92, 114));
                            }
                        }
                    });
            });
    }

    fn render_overlay_viewport(&mut self, ctx: &egui::Context) {
        if !self.settings.overlay_enabled {
            return;
        }

        let click_through = self.settings.overlay_click_through;
        let autohide = self.settings.overlay_autohide_seconds;
        let is_running = self.is_running;
        let lang = self.ui_lang();

        let recent: Vec<SubtitleEntry> = self
            .entries
            .iter()
            .rev()
            .take(2)
            .filter(|e| autohide <= 0.0 || e.created_at.elapsed().as_secs_f32() <= autohide)
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();

        let builder = egui::ViewportBuilder::default()
            .with_title("Windy ASR Overlay")
            .with_inner_size([880.0, 88.0])
            .with_always_on_top()
            .with_decorations(false)
            .with_transparent(true)
            .with_mouse_passthrough(click_through);

        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("windy_asr_subtitle_overlay"),
            builder,
            |ov_ctx, _class| {
                // 실행 중 클릭 투과 ON/OFF 토글을 OS 창 속성에 즉시 반영
                ov_ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(click_through));

                // 클릭 투과 상태이고 표시할 자막이 없으면 완전 투명으로 유지
                if recent.is_empty() && click_through {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE.fill(Color32::TRANSPARENT))
                        .show(ov_ctx, |_| {});
                    return;
                }

                // 클릭 투과 OFF 상태에서 왼쪽 버튼 누름/드래그 시 즉시 창 이동 (OS 네이티브 드래그)
                if !click_through {
                    if ov_ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary)) {
                        ov_ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                    if ov_ctx.input(|i| i.pointer.has_pointer()) {
                        let cursor = if ov_ctx.input(|i| i.pointer.primary_down()) {
                            egui::CursorIcon::Grabbing
                        } else {
                            egui::CursorIcon::Grab
                        };
                        ov_ctx.set_cursor_icon(cursor);
                    }
                }

                let card_frame = egui::Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(18, 23, 32, 230))
                    .stroke(Stroke::new(
                        1.0_f32,
                        Color32::from_rgba_unmultiplied(64, 78, 102, 190),
                    ))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(egui::Margin::symmetric(18, 12));

                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(Color32::TRANSPARENT))
                    .show(ov_ctx, |ui| {
                        // 오버레이 내부 텍스트 선택이 창 드래그를 가로채지 않도록 비활성화
                        ui.style_mut().interaction.selectable_labels = false;

                        let card = card_frame.show(ui, |ui| {
                            ui.set_width(ui.available_width());

                            // 오버레이 상단 미니 헤더 (LIVE 뱃지 + 타이틀 + 드래그 힌트)
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                if is_running {
                                    pill_badge(
                                        ui,
                                        "LIVE",
                                        Theme::EMERALD_BG,
                                        Theme::EMERALD_BORDER,
                                        Theme::EMERALD,
                                        Some(Theme::EMERALD),
                                        10.0,
                                    );
                                } else {
                                    pill_badge(
                                        ui,
                                        "READY",
                                        Theme::BG_CARD,
                                        Theme::BORDER_LIGHT,
                                        Theme::TEXT_SECONDARY,
                                        Some(Theme::TEXT_MUTED),
                                        10.0,
                                    );
                                }
                                ui.label(
                                    egui::RichText::new("Windy ASR Overlay")
                                        .size(11.5)
                                        .color(Theme::TEXT_SECONDARY),
                                );
                                if !click_through {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                egui::RichText::new(
                                                    lang.t("✥ Drag to move", "✥ 드래그 이동"),
                                                )
                                                .size(10.5)
                                                .color(Theme::TEXT_MUTED),
                                            );
                                        },
                                    );
                                }
                            });

                            ui.add_space(6.0);

                            if recent.is_empty() {
                                ui.label(
                                    egui::RichText::new(lang.t(
                                        "Waiting for live subtitles...",
                                        "실시간 자막 대기 중...",
                                    ))
                                    .size(15.0)
                                    .color(Theme::TEXT_SECONDARY),
                                );
                            } else {
                                for entry in &recent {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&entry.translated_line)
                                                .size(20.0)
                                                .strong()
                                                .color(Color32::from_rgb(248, 250, 252)),
                                        )
                                        .wrap(),
                                    );
                                    if !entry.original_line.is_empty()
                                        && entry.original_line != entry.translated_line
                                    {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(&entry.original_line)
                                                    .size(13.0)
                                                    .color(Theme::TEXT_SECONDARY),
                                            )
                                            .wrap(),
                                        );
                                    }
                                    ui.add_space(3.0);
                                }
                            }
                        });

                        // 카드 실제 높이에 맞춰 오버레이 창 높이를 자동 조절 (하단 여백/검은 박스 제거)
                        let desired_h = card.response.rect.height().ceil().clamp(68.0, 240.0);
                        let current_size = ov_ctx.screen_rect().size();
                        if (current_size.y - desired_h).abs() > 2.0 {
                            ov_ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(
                                current_size.x.max(400.0),
                                desired_h,
                            )));
                        }
                    });
            },
        );
    }
}

impl eframe::App for WindyAsrRsApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events();
        ctx.request_repaint_after(Duration::from_millis(50));

        self.render_header(ctx);
        self.render_sidebar(ctx);
        self.render_timeline_panel(ctx);
        self.render_overlay_viewport(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop_pipeline();
    }
}

#[allow(clippy::too_many_arguments)]
fn run_pipeline_worker(
    native_dir: PathBuf,
    model_path: PathBuf,
    settings: AppSettings,
    stop_flag: Arc<AtomicBool>,
    gain_bits: Arc<AtomicU32>,
    ui_tx: Sender<UiEvent>,
    rt: Arc<tokio::runtime::Runtime>,
    lang: UiLang,
) {
    let mut engine = match CohereEngine::load(&native_dir, &model_path, &settings.cohere_backend) {
        Ok(e) => e,
        Err(err) => {
            error!("CohereEngine load failed: {}", err);
            let _ = ui_tx.send(UiEvent::Status(
                format!("{}: {err}", lang.t("Error", "오류")),
                StatusKind::Error,
            ));
            let _ = ui_tx.send(UiEvent::Stopped);
            return;
        }
    };

    let (audio_tx, audio_rx) = bounded(64);
    let (_stream, sr, ch) = match start_audio_capture(&settings.input_device, gain_bits, audio_tx) {
        Ok(s) => s,
        Err(err) => {
            error!("Audio capture failed: {}", err);
            let _ = ui_tx.send(UiEvent::Status(
                format!("{}: {err}", lang.t("Audio error", "오디오 오류")),
                StatusKind::Error,
            ));
            let _ = ui_tx.send(UiEvent::Stopped);
            return;
        }
    };

    let recorder = Arc::new(Mutex::new(if settings.save_recording_enabled {
        SessionRecorder::start(PathBuf::from(&settings.recording_dir).as_path(), sr, ch).ok()
    } else {
        None
    }));

    let mut vad = VadSegmenter::new(
        settings.post_speech_silence_duration,
        settings.min_length_of_recording,
        settings.cohere_max_speech_duration,
        settings.vad_threshold,
    );
    let mut dedup = TextDeduplicator::new(3.0);
    let translator = Arc::new(tokio::sync::Mutex::new(OllamaTranslator::new(
        settings.ollama_url.clone(),
        settings.ollama_model.clone(),
        settings.source_language.clone(),
        settings.target_language.clone(),
        settings.translation_tone.clone(),
        settings.translation_context_history_size,
    )));
    let next_entry_id = Arc::new(AtomicU64::new(1));

    let _ = ui_tx.send(UiEvent::Status(
        format!(
            "{} (Cohere / {})",
            lang.t("Listening", "실시간 인식 중"),
            engine.active_backend()
        ),
        StatusKind::Active,
    ));

    let lang_opt = if settings.input_language == "auto" || settings.input_language.is_empty() {
        None
    } else {
        Some(settings.input_language.as_str())
    };

    while !stop_flag.load(Ordering::Relaxed) {
        match audio_rx.recv_timeout(Duration::from_millis(80)) {
            Ok(chunk) => {
                let _ = ui_tx.send(UiEvent::AudioFrame {
                    rms: chunk.rms_level,
                    spectrum: chunk.spectrum,
                });
                if let Ok(mut guard) = recorder.lock() {
                    if let Some(ref mut rec) = *guard {
                        rec.write_audio(&chunk.raw_stereo_or_mono);
                    }
                }
                let segments = vad.push_samples(&chunk.pcm_16k_mono);
                for seg in segments {
                    process_segment(
                        &mut engine,
                        &mut dedup,
                        &translator,
                        &recorder,
                        &next_entry_id,
                        &settings,
                        lang_opt,
                        &seg,
                        &ui_tx,
                        &rt,
                    );
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
        }
    }

    if let Some(last_seg) = vad.flush() {
        process_segment(
            &mut engine,
            &mut dedup,
            &translator,
            &recorder,
            &next_entry_id,
            &settings,
            lang_opt,
            &last_seg,
            &ui_tx,
            &rt,
        );
    }

    if let Ok(mut guard) = recorder.lock() {
        if let Some(ref mut rec) = *guard {
            rec.stop();
        }
    }
    info!("Pipeline worker stopped cleanly");
    let _ = ui_tx.send(UiEvent::Stopped);
}

#[allow(clippy::too_many_arguments)]
fn process_segment(
    engine: &mut CohereEngine,
    dedup: &mut TextDeduplicator,
    translator: &Arc<tokio::sync::Mutex<OllamaTranslator>>,
    recorder: &Arc<Mutex<Option<SessionRecorder>>>,
    next_entry_id: &Arc<AtomicU64>,
    settings: &AppSettings,
    lang_opt: Option<&str>,
    seg: &[f32],
    ui_tx: &Sender<UiEvent>,
    rt: &tokio::runtime::Runtime,
) {
    let text = match engine.transcribe_safe(seg, lang_opt, &settings.cohere_transcript_style) {
        Ok(t) => t,
        Err(err) => {
            error!("Cohere transcribe error: {}", err);
            return;
        }
    };

    if text.trim().is_empty() || dedup.is_duplicate(&text) {
        return;
    }

    let formatted_orig = format_dialogue_turns(&text);
    let orig_single = to_single_line_subtitle(&formatted_orig);
    let entry_id = next_entry_id.fetch_add(1, Ordering::Relaxed);

    // STT 완료 즉시 원문을 먼저 표시하여 체감 지연을 최소화
    let entry = SubtitleEntry {
        id: entry_id,
        timestamp: Local::now().format("%H:%M:%S").to_string(),
        translated_line: orig_single.clone(),
        original_line: orig_single,
        created_at: Instant::now(),
    };
    let _ = ui_tx.send(UiEvent::Subtitle(entry));

    if settings.translation_enabled {
        let translator = translator.clone();
        let recorder = recorder.clone();
        let ui_tx = ui_tx.clone();
        rt.spawn(async move {
            let translated = {
                let mut tr = translator.lock().await;
                tr.translate(&formatted_orig)
                    .await
                    .unwrap_or_else(|_| formatted_orig.clone())
            };
            if let Ok(mut guard) = recorder.lock() {
                if let Some(ref mut rec) = *guard {
                    rec.add_transcript(&translated, &formatted_orig);
                }
            }
            let _ = ui_tx.send(UiEvent::UpdateTranslation {
                id: entry_id,
                translated_line: to_single_line_subtitle(&translated),
            });
        });
    } else if let Ok(mut guard) = recorder.lock() {
        if let Some(ref mut rec) = *guard {
            rec.add_transcript(&formatted_orig, &formatted_orig);
        }
    }
}

fn configure_cjk_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let candidates = [
        ("malgun", r"C:\Windows\Fonts\malgun.ttf"),
        ("meiryo", r"C:\Windows\Fonts\meiryo.ttc"),
        ("nanum", "../NanumSquareB.ttf"),
    ];

    for (name, path) in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_owned(), egui::FontData::from_owned(bytes).into());
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push(name.to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push(name.to_owned());
        }
    }

    ctx.set_fonts(fonts);
}

fn extract_tar_gz_strip_one(
    archive_path: &std::path::Path,
    dest_dir: &std::path::Path,
) -> Result<(), String> {
    let file = std::fs::File::open(archive_path)
        .map_err(|e| format!("Failed to open downloaded archive: {e}"))?;
    let gz = flate2::read::GzDecoder::new(file);
    let mut archive = tar::Archive::new(gz);
    let entries = archive
        .entries()
        .map_err(|e| format!("Failed to read tar archive: {e}"))?;

    for entry_res in entries {
        let mut entry = entry_res.map_err(|e| format!("Corrupt tar entry: {e}"))?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let raw_path = entry
            .path()
            .map_err(|e| format!("Invalid tar entry path: {e}"))?;
        let mut components = raw_path.components();
        // Strip top-level archive directory (e.g. transcribe-native-windows-x86_64-...)
        let _ = components.next();
        let mut rel = PathBuf::new();
        for comp in components {
            match comp {
                std::path::Component::Normal(part) => rel.push(part),
                _ => return Err(format!("Unsafe archive entry path: {}", raw_path.display())),
            }
        }
        if rel.as_os_str().is_empty() {
            continue;
        }
        let out_path = dest_dir.join(&rel);
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create dir {}: {e}", parent.display()))?;
        }
        let mut out_file = std::fs::File::create(&out_path)
            .map_err(|e| format!("Failed to create {}: {e}", out_path.display()))?;
        std::io::copy(&mut entry, &mut out_file)
            .map_err(|e| format!("Failed to extract {}: {e}", out_path.display()))?;
    }
    Ok(())
}

async fn download_stream_to_file(
    client: &reqwest::Client,
    url: &str,
    part_path: &std::path::Path,
    cancel: &Arc<AtomicBool>,
    tx: &Sender<UiEvent>,
    variant: &str,
) -> Result<(), String> {
    let mut resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Request failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("HTTP error: {e}"))?;

    let total = resp.content_length();
    let mut file = std::fs::File::create(part_path)
        .map_err(|e| format!("Cannot create archive file: {e}"))?;

    let mut downloaded: u64 = 0;
    let mut last_report: u64 = 0;
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Download interrupted: {e}"))?
    {
        if cancel.load(Ordering::Relaxed) {
            drop(file);
            let _ = std::fs::remove_file(part_path);
            return Err("Cancelled".to_string());
        }
        use std::io::Write;
        file.write_all(&chunk)
            .map_err(|e| format!("Write error: {e}"))?;
        downloaded += chunk.len() as u64;
        if downloaded.saturating_sub(last_report) >= 262_144 {
            last_report = downloaded;
            let _ = tx.send(UiEvent::NativeDownloadProgress {
                variant: variant.to_string(),
                downloaded,
                total,
                extracting: false,
            });
        }
    }
    Ok(())
}

fn extract_onnxruntime_from_zip(
    zip_path: &std::path::Path,
    dest_dir: &std::path::Path,
) -> Result<(), String> {
    let file = std::fs::File::open(zip_path)
        .map_err(|e| format!("Failed to open ONNX Runtime zip: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Invalid ONNX Runtime zip: {e}"))?;
    let mut found_dll = false;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Corrupt zip entry: {e}"))?;
        let name = entry.name().replace('\\', "/");
        if name.ends_with("/lib/onnxruntime.dll") || name == "onnxruntime.dll" {
            let out_path = dest_dir.join("onnxruntime.dll");
            let mut out_file = std::fs::File::create(&out_path)
                .map_err(|e| format!("Failed to create onnxruntime.dll: {e}"))?;
            std::io::copy(&mut entry, &mut out_file)
                .map_err(|e| format!("Failed to extract onnxruntime.dll: {e}"))?;
            found_dll = true;
            break;
        }
    }
    if !found_dll {
        return Err("onnxruntime.dll not found inside downloaded archive".to_string());
    }
    Ok(())
}
