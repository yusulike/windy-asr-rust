use crate::i18n::UiLang;
use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use crossbeam_channel::Sender;
use log::{error, info};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct AudioDeviceInfo {
    pub display_name: String,
    pub raw_name: String,
    pub is_loopback: bool,
}

impl AudioDeviceInfo {
    pub fn localized_label(&self, lang: UiLang) -> String {
        if self.is_loopback {
            format!("{} {}", lang.t("[Loopback]", "[스피커 루프백]"), self.raw_name)
        } else {
            format!("{} {}", lang.t("[Mic]", "[마이크]"), self.raw_name)
        }
    }
}

pub const SPECTRUM_BANDS: usize = 32;

pub struct AudioChunk {
    pub pcm_16k_mono: Vec<f32>,
    pub raw_stereo_or_mono: Vec<f32>,
    pub raw_sample_rate: u32,
    pub raw_channels: u16,
    pub rms_level: f32,
    pub spectrum: [f32; SPECTRUM_BANDS],
}

/// 16kHz PCM 샘플에서 32개 로그 간격 주파수 대역(85Hz~6800Hz)의 dB 정규화 스펙트럼 계산 (Goertzel)
pub fn compute_spectrum_32(samples_16k: &[f32]) -> [f32; SPECTRUM_BANDS] {
    let mut bands = [0.0f32; SPECTRUM_BANDS];
    let n = samples_16k.len();
    if n < 32 {
        return bands;
    }

    let sample_rate = 16_000.0f32;
    let min_freq = 85.0f32;
    let max_freq = 6_800.0f32;
    let inv_n_minus_1 = 1.0 / (n - 1) as f32;
    let norm_div = (n as f32) * 0.25;

    // Hann 윈도우 사전 적용
    let mut windowed = Vec::with_capacity(n);
    for (i, &s) in samples_16k.iter().enumerate() {
        let w = 0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 * inv_n_minus_1).cos());
        windowed.push(s * w);
    }

    for (b, slot) in bands.iter_mut().enumerate() {
        let ratio = b as f32 / (SPECTRUM_BANDS - 1) as f32;
        let freq = min_freq * (max_freq / min_freq).powf(ratio);
        let omega = 2.0 * std::f32::consts::PI * freq / sample_rate;
        let coeff = 2.0 * omega.cos();

        let mut s_prev = 0.0f32;
        let mut s_prev2 = 0.0f32;
        for &x in &windowed {
            let s = x + coeff * s_prev - s_prev2;
            s_prev2 = s_prev;
            s_prev = s;
        }
        let power = (s_prev2 * s_prev2 + s_prev * s_prev - coeff * s_prev * s_prev2).max(0.0);
        let mag = power.sqrt() / norm_div;
        let db = 20.0 * mag.max(1e-6).log10();
        // -48 dB (무음) ~ -4 dB (최대) 범위를 0.0 ~ 1.0으로 매핑
        *slot = ((db + 48.0) / 44.0).clamp(0.0, 1.0);
    }

    bands
}

/// Windows WASAPI 스피커 루프백(출력 장치) + 마이크(입력 장치) 열거
pub fn list_audio_devices() -> Vec<AudioDeviceInfo> {
    let host = cpal::default_host();
    let mut devices = Vec::new();

    if let Ok(outputs) = host.output_devices() {
        for dev in outputs {
            if let Ok(name) = dev.name() {
                devices.push(AudioDeviceInfo {
                    display_name: format!("[스피커 루프백] {name}"),
                    raw_name: name,
                    is_loopback: true,
                });
            }
        }
    }

    if let Ok(inputs) = host.input_devices() {
        for dev in inputs {
            if let Ok(name) = dev.name() {
                devices.push(AudioDeviceInfo {
                    display_name: format!("[마이크] {name}"),
                    raw_name: name,
                    is_loopback: false,
                });
            }
        }
    }

    devices
}

/// 실시간 선형 보간 리샘플러 (44.1kHz / 48kHz -> 16kHz mono f32)
pub fn resample_linear(input: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    if input.is_empty() {
        return Vec::new();
    }
    if src_rate == dst_rate {
        return input.to_vec();
    }
    let ratio = src_rate as f64 / dst_rate as f64;
    let out_len = ((input.len() as f64) / ratio).round().max(1.0) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = pos.floor() as usize;
        let frac = (pos - idx as f64) as f32;
        let s0 = input[idx.min(input.len() - 1)];
        let s1 = input[(idx + 1).min(input.len() - 1)];
        out.push(s0 + (s1 - s0) * frac);
    }
    out
}

/// cpal 스트림 생성 (스피커 루프백 또는 마이크)
pub fn start_audio_capture(
    device_display: &str,
    gain_bits: Arc<AtomicU32>,
    tx: Sender<AudioChunk>,
) -> Result<(Stream, u32, u16)> {
    let host = cpal::default_host();
    let is_loopback = device_display.starts_with("[스피커 루프백] ")
        || device_display.starts_with("[Loopback] ");
    let raw_target = device_display
        .trim_start_matches("[스피커 루프백] ")
        .trim_start_matches("[Loopback] ")
        .trim_start_matches("[마이크] ")
        .trim_start_matches("[Mic] ");

    let (device, config_supported) = if is_loopback {
        let dev = host
            .output_devices()?
            .find(|d| d.name().ok().as_deref() == Some(raw_target))
            .or_else(|| host.default_output_device())
            .ok_or_else(|| anyhow!("No output loopback device found"))?;
        let cfg = dev.default_output_config()?;
        (dev, cfg)
    } else {
        let dev = host
            .input_devices()?
            .find(|d| d.name().ok().as_deref() == Some(raw_target))
            .or_else(|| host.default_input_device())
            .ok_or_else(|| anyhow!("No input microphone device found"))?;
        let cfg = dev.default_input_config()?;
        (dev, cfg)
    };

    let sample_rate = config_supported.sample_rate().0;
    let channels = config_supported.channels();
    let sample_format = config_supported.sample_format();
    let stream_config: StreamConfig = config_supported.into();

    info!(
        "Opening audio capture: {} (loopback={}, {}Hz, {}ch, {:?})",
        device.name().unwrap_or_default(),
        is_loopback,
        sample_rate,
        channels,
        sample_format
    );

    let err_fn = |err| error!("Audio stream error: {}", err);

    let mut ring_16k: Vec<f32> = Vec::with_capacity(512);
    let mut build_handler = move |samples_f32: Vec<f32>| {
        if samples_f32.is_empty() {
            return;
        }
        let gain = f32::from_bits(gain_bits.load(Ordering::Relaxed)).clamp(0.1, 4.0);
        let ch = channels.max(1) as usize;
        let frames = samples_f32.len() / ch;
        let mut mono = Vec::with_capacity(frames);
        let mut sq_sum = 0.0f32;
        for frame in samples_f32.chunks_exact(ch) {
            let avg = frame.iter().sum::<f32>() / ch as f32;
            let amplified = (avg * gain).clamp(-1.0, 1.0);
            sq_sum += amplified * amplified;
            mono.push(amplified);
        }
        let rms = (sq_sum / mono.len().max(1) as f32).sqrt();
        let pcm_16k = resample_linear(&mono, sample_rate, 16_000);

        // 최근 512샘플(32ms @ 16kHz) 윈도우 유지 후 실제 32밴드 스펙트럼 계산
        ring_16k.extend_from_slice(&pcm_16k);
        if ring_16k.len() > 512 {
            let excess = ring_16k.len() - 512;
            ring_16k.drain(0..excess);
        }
        let spectrum = compute_spectrum_32(&ring_16k);

        let _ = tx.try_send(AudioChunk {
            pcm_16k_mono: pcm_16k,
            raw_stereo_or_mono: samples_f32,
            raw_sample_rate: sample_rate,
            raw_channels: channels,
            rms_level: rms,
            spectrum,
        });
    };

    let stream = match sample_format {
        SampleFormat::F32 => device.build_input_stream(
            &stream_config,
            move |data: &[f32], _| build_handler(data.to_vec()),
            err_fn,
            None,
        )?,
        SampleFormat::I16 => device.build_input_stream(
            &stream_config,
            move |data: &[i16], _| {
                let f32s = data.iter().map(|&s| s as f32 / 32768.0).collect();
                build_handler(f32s);
            },
            err_fn,
            None,
        )?,
        SampleFormat::U16 => device.build_input_stream(
            &stream_config,
            move |data: &[u16], _| {
                let f32s = data
                    .iter()
                    .map(|&s| (s as f32 / 32768.0) - 1.0)
                    .collect();
                build_handler(f32s);
            },
            err_fn,
            None,
        )?,
        other => return Err(anyhow!("Unsupported sample format: {:?}", other)),
    };

    stream.play()?;
    Ok((stream, sample_rate, channels))
}
