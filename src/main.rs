#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod cohere_ffi;
mod config;
mod filters;
mod i18n;
mod recorder;
mod translate;
mod ui;
mod ui_widgets;
mod vad;

use anyhow::{anyhow, Result};
use std::path::PathBuf;
use std::time::Instant;

fn run_wav_benchmark(wav_path: &PathBuf, lang: &str, model_preset: &str) -> Result<()> {
    let settings = config::AppSettings::load();
    let native_dir = settings
        .resolve_native_dir()
        .ok_or_else(|| anyhow!("transcribe.dll directory not found"))?;
    let model_path = config::resolve_cohere_model_path(model_preset, "");

    let t_load = Instant::now();
    let mut engine = cohere_ffi::CohereEngine::load(&native_dir, &model_path, "auto")?;
    let load_ms = t_load.elapsed().as_secs_f64() * 1000.0;

    let mut reader = hound::WavReader::open(wav_path)?;
    let spec = reader.spec();
    let raw_samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Int => {
            let max_val = (1i64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .filter_map(Result::ok)
                .map(|s| s as f32 / max_val)
                .collect()
        }
        hound::SampleFormat::Float => reader.samples::<f32>().filter_map(Result::ok).collect(),
    };

    let ch = spec.channels.max(1) as usize;
    let mono: Vec<f32> = raw_samples
        .chunks_exact(ch)
        .map(|f| f.iter().sum::<f32>() / ch as f32)
        .collect();
    let max_samples = spec.sample_rate as usize * 30;
    let slice = if mono.len() > max_samples {
        &mono[..max_samples]
    } else {
        &mono[..]
    };
    let audio_sec = slice.len() as f64 / spec.sample_rate as f64;
    let pcm_16k = audio::resample_linear(slice, spec.sample_rate, 16_000);

    let mut vad = vad::VadSegmenter::new(0.4, 0.2, 15.0, 0.45);
    let mut dedup = filters::TextDeduplicator::new(3.0);

    let t_run = Instant::now();
    let mut segments = vad.push_samples(&pcm_16k);
    if let Some(last) = vad.flush() {
        segments.push(last);
    }

    let mut utterances = Vec::new();
    let lang_opt = if lang == "auto" || lang.is_empty() {
        None
    } else {
        Some(lang)
    };
    for seg in &segments {
        let text = engine.transcribe_safe(seg, lang_opt, "clean")?;
        if !text.trim().is_empty() && !dedup.is_duplicate(&text) {
            utterances.push(text);
        }
    }
    let run_sec = t_run.elapsed().as_secs_f64();

    println!("=== Windy ASR Rust Benchmark ===");
    println!("Model: {} (load: {:.0} ms)", model_path.display(), load_ms);
    println!(
        "Audio: {} ({:.2}s @ {}Hz {}ch -> {} VAD segments)",
        wav_path.display(),
        audio_sec,
        spec.sample_rate,
        spec.channels,
        segments.len()
    );
    println!(
        "Elapsed: {:.3}s (RTF: {:.4}), Utterances: {}",
        run_sec,
        run_sec / audio_sec.max(0.01),
        utterances.len()
    );
    for (i, u) in utterances.iter().enumerate() {
        println!("  [{}] {}", i + 1, u);
    }
    Ok(())
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--bench-wav") {
        let wav = args
            .get(pos + 1)
            .ok_or_else(|| anyhow!("Usage: windy-asr-rs --bench-wav <file.wav> [lang] [model]"))?;
        let lang = args.get(pos + 2).map(String::as_str).unwrap_or("ja");
        let model = args
            .get(pos + 3)
            .map(String::as_str)
            .unwrap_or("cohere-2.0-nano-Q8_0");
        return run_wav_benchmark(&PathBuf::from(wav), lang, model);
    }

    let native_options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1160.0, 740.0])
            .with_min_inner_size([860.0, 560.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Windy ASR (Rust)",
        native_options,
        Box::new(|cc| Ok(Box::new(ui::WindyAsrRsApp::new(cc)))),
    )
    .map_err(|e| anyhow!("eframe error: {e}"))?;

    Ok(())
}
