use log::{info, warn};
use ndarray::{Array2, Array3, ArrayD};
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

pub const TARGET_SAMPLE_RATE: usize = 16_000;
/// Silero VAD v5 네이티브 16kHz 프레임 크기 (512 samples = 32ms)
pub const FRAME_SAMPLES: usize = 512;
pub const CONTEXT_SAMPLES: usize = 64;
pub const FRAME_SEC: f32 = FRAME_SAMPLES as f32 / TARGET_SAMPLE_RATE as f32; // 0.032s

const SILERO_MODEL_BYTES: &[u8] = include_bytes!("../assets/silero_vad_v5.onnx");

pub fn resolve_onnxruntime_dll() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    for env_key in ["ORT_DYLIB_PATH", "WINDY_ASR_ORT_DLL"] {
        if let Ok(val) = std::env::var(env_key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                candidates.push(PathBuf::from(trimmed));
            }
        }
    }
    if let Ok(native_dir) = std::env::var("WINDY_ASR_NATIVE_DIR") {
        let trimmed = native_dir.trim();
        if !trimmed.is_empty() {
            candidates.push(PathBuf::from(trimmed).join("onnxruntime.dll"));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            candidates.push(parent.join("onnxruntime.dll"));
            candidates.push(parent.join("native").join("onnxruntime.dll"));
        }
    }
    candidates.push(PathBuf::from("./onnxruntime.dll"));
    candidates.push(PathBuf::from("./native/onnxruntime.dll"));
    candidates.into_iter().find(|p| p.is_file())
}

/// 프로세스 내 1회만 초기화되는 동적 로드(load-dynamic) Silero VAD v5 ONNX 세션
static SILERO_SESSION: LazyLock<Result<Arc<Mutex<Session>>, String>> = LazyLock::new(|| {
    let dll_path = resolve_onnxruntime_dll().ok_or_else(|| {
        "onnxruntime.dll not found (set ORT_DYLIB_PATH or place it in ./native/)".to_string()
    })?;
    ort::init_from(dll_path.to_string_lossy().as_ref())
        .commit()
        .map_err(|e| format!("ort::init_from failed: {e}"))?;

    let session = Session::builder()
        .map_err(|e| e.to_string())?
        .with_optimization_level(GraphOptimizationLevel::Level1)
        .map_err(|e| e.to_string())?
        .with_intra_threads(1)
        .map_err(|e| e.to_string())?
        .with_inter_threads(1)
        .map_err(|e| e.to_string())?
        .commit_from_memory(SILERO_MODEL_BYTES)
        .map_err(|e| e.to_string())?;
    Ok(Arc::new(Mutex::new(session)))
});

struct SileroV5Runner {
    session: Arc<Mutex<Session>>,
    state: ArrayD<f32>,
    context: [f32; CONTEXT_SAMPLES],
}

impl SileroV5Runner {
    fn new() -> Result<Self, String> {
        let session = match &*SILERO_SESSION {
            Ok(s) => s.clone(),
            Err(e) => return Err(e.clone()),
        };
        Ok(Self {
            session,
            state: Array3::<f32>::zeros((2, 1, 128)).into_dyn(),
            context: [0.0f32; CONTEXT_SAMPLES],
        })
    }

    /// 공식 Silero VAD v5 추론: [64샘플 컨텍스트 + 512샘플 프레임] = 576샘플 입력
    fn predict(&mut self, frame: &[f32]) -> f32 {
        // 작은 볼륨의 루프백/마이크 음성도 놓치지 않도록 VAD 판정용 입력만 부드럽게 정규화
        let sum_sq: f32 = frame.iter().map(|&x| x * x).sum();
        let rms = (sum_sq / frame.len().max(1) as f32).sqrt();
        let vad_gain = if rms >= 0.002 {
            (0.12 / rms).clamp(1.0, 6.0)
        } else {
            1.0
        };

        let mut input = Array2::<f32>::zeros((1, CONTEXT_SAMPLES + FRAME_SAMPLES));
        for (i, &c) in self.context.iter().enumerate() {
            input[[0, i]] = c;
        }
        let mut scaled_tail = [0.0f32; CONTEXT_SAMPLES];
        let tail_start = FRAME_SAMPLES.saturating_sub(CONTEXT_SAMPLES);
        for (i, &s) in frame.iter().take(FRAME_SAMPLES).enumerate() {
            let v = (s * vad_gain).clamp(-1.0, 1.0);
            input[[0, CONTEXT_SAMPLES + i]] = v;
            if i >= tail_start {
                scaled_tail[i - tail_start] = v;
            }
        }
        self.context = scaled_tail;

        let sr = ndarray::arr0::<i64>(TARGET_SAMPLE_RATE as i64);
        let state_in = std::mem::replace(&mut self.state, Array3::<f32>::zeros((2, 1, 128)).into_dyn());

        let Ok(t_input) = Tensor::from_array(input) else {
            return 0.0;
        };
        let Ok(t_state) = Tensor::from_array(state_in) else {
            return 0.0;
        };
        let Ok(t_sr) = Tensor::from_array(sr) else {
            return 0.0;
        };

        let Ok(mut session) = self.session.lock() else {
            return 0.0;
        };
        let Ok(outputs) = session.run(ort::inputs![t_input, t_state, t_sr]) else {
            return 0.0;
        };

        if let Some(st) = outputs.get("stateN") {
            if let Ok(arr) = st.try_extract_array::<f32>() {
                self.state = arr.to_owned();
            }
        }
        if let Some(out) = outputs.get("output") {
            if let Ok(arr) = out.try_extract_array::<f32>() {
                return arr[[0, 0]];
            }
        }
        0.0
    }
}

/// Silero VAD v5(512샘플/32ms + 64샘플 컨텍스트) 기반 발화 구간 버퍼러 (+ 에너지 VAD 자동 폴백)
/// - 320ms(10프레임) pre-roll 버퍼로 단답형 초성/자음 잘림 방지
/// - 단답형(>= min_length_sec, 기본 0.20s) 보호 및 초단기 클릭 잡음 차단
/// - 최대 발화 길이 상한(max_speech_sec) 도달 시 강제 flush
pub struct VadSegmenter {
    silero: Option<SileroV5Runner>,
    vad_threshold: f32,
    post_speech_silence_sec: f32,
    min_length_sec: f32,
    max_speech_sec: f32,

    // 폴백(에너지+ZCR) 전용 상태
    noise_floor_rms: f32,
    base_rms_threshold: f32,

    pending: Vec<f32>,
    pre_roll: VecDeque<Vec<f32>>,
    speech_frames: Vec<Vec<f32>>,
    in_speech: bool,
    active_speech_frames: usize,
    silence_frames: usize,
}

impl VadSegmenter {
    pub fn new(
        post_speech_silence_sec: f32,
        min_length_sec: f32,
        max_speech_sec: f32,
        vad_threshold: f32,
    ) -> Self {
        let silero = match SileroV5Runner::new() {
            Ok(v) => {
                info!(
                    "Silero VAD v5 initialized (16kHz, {}+{} samples, threshold={:.2})",
                    CONTEXT_SAMPLES, FRAME_SAMPLES, vad_threshold
                );
                Some(v)
            }
            Err(err) => {
                warn!("Silero VAD init failed ({err}); falling back to energy+ZCR VAD");
                None
            }
        };

        Self {
            silero,
            vad_threshold: vad_threshold.clamp(0.05, 0.95),
            post_speech_silence_sec: post_speech_silence_sec.max(0.1),
            min_length_sec: min_length_sec.max(0.1),
            max_speech_sec: max_speech_sec.max(2.0),
            noise_floor_rms: 0.003,
            base_rms_threshold: 0.008,
            pending: Vec::with_capacity(FRAME_SAMPLES * 4),
            pre_roll: VecDeque::with_capacity(11),
            speech_frames: Vec::new(),
            in_speech: false,
            active_speech_frames: 0,
            silence_frames: 0,
        }
    }

    #[cfg(test)]
    pub fn is_using_silero(&self) -> bool {
        self.silero.is_some()
    }

    fn is_speech_frame(&mut self, frame: &[f32]) -> bool {
        if let Some(ref mut vad) = self.silero {
            let prob = vad.predict(frame);
            return prob >= self.vad_threshold;
        }

        // 폴백: 적응형 에너지 + ZCR
        let sum_sq: f32 = frame.iter().map(|&x| x * x).sum();
        let rms = (sum_sq / frame.len() as f32).sqrt();

        let mut zc = 0usize;
        for w in frame.windows(2) {
            if (w[0] >= 0.0) != (w[1] >= 0.0) {
                zc += 1;
            }
        }
        let zcr = zc as f32 / frame.len() as f32;

        let dynamic_thresh = (self.noise_floor_rms * 2.8).max(self.base_rms_threshold);
        let is_speech = rms >= dynamic_thresh && zcr < 0.45;

        if !is_speech {
            self.noise_floor_rms = (self.noise_floor_rms * 0.96 + rms * 0.04).clamp(0.001, 0.02);
        }

        is_speech
    }

    /// 16kHz mono f32 샘플을 입력하고, 완성된 발화 세그먼트 목록을 반환
    pub fn push_samples(&mut self, samples: &[f32]) -> Vec<Vec<f32>> {
        self.pending.extend_from_slice(samples);
        let mut completed = Vec::new();

        let n_frames = self.pending.len() / FRAME_SAMPLES;
        if n_frames == 0 {
            return completed;
        }

        let consumed = n_frames * FRAME_SAMPLES;
        let frames_data: Vec<f32> = self.pending.drain(..consumed).collect();

        let silence_limit = ((self.post_speech_silence_sec / FRAME_SEC).round() as usize).max(1);
        let max_frames = ((self.max_speech_sec / FRAME_SEC).round() as usize).max(10);

        for chunk in frames_data.chunks_exact(FRAME_SAMPLES) {
            let is_speech = self.is_speech_frame(chunk);
            let frame_vec = chunk.to_vec();

            if !self.in_speech {
                if self.pre_roll.len() >= 10 {
                    self.pre_roll.pop_front();
                }
                self.pre_roll.push_back(frame_vec);

                if is_speech {
                    self.in_speech = true;
                    self.speech_frames = self.pre_roll.drain(..).collect();
                    self.active_speech_frames = 1;
                    self.silence_frames = 0;
                }
            } else {
                self.speech_frames.push(frame_vec);
                if is_speech {
                    self.active_speech_frames += 1;
                    self.silence_frames = 0;
                } else {
                    self.silence_frames += 1;
                }

                if self.silence_frames >= silence_limit || self.speech_frames.len() >= max_frames {
                    if let Some(seg) = self.take_segment() {
                        completed.push(seg);
                    }
                }
            }
        }

        completed
    }

    /// 스트림 종료 시 남은 발화 버퍼를 강제 flush
    pub fn flush(&mut self) -> Option<Vec<f32>> {
        self.take_segment()
    }

    fn take_segment(&mut self) -> Option<Vec<f32>> {
        if !self.in_speech || self.speech_frames.is_empty() {
            self.reset_speech_state();
            return None;
        }

        // 끝부분 과도한 침묵은 최대 160ms(5프레임)만 유지
        let trim_tail = self.silence_frames.saturating_sub(5);
        let keep_len = self.speech_frames.len().saturating_sub(trim_tail);
        let active_sec = self.active_speech_frames as f32 * FRAME_SEC;
        let total_sec = keep_len as f32 * FRAME_SEC;

        // 단답형(>= 0.20s) 보호, 초단기 클릭(< 0.12s 활성 음성) 차단
        let min_active = (self.min_length_sec - 0.06).max(0.12);
        let result = if keep_len > 0 && active_sec >= min_active && total_sec >= self.min_length_sec
        {
            let mut out = Vec::with_capacity(keep_len * FRAME_SAMPLES);
            for f in self.speech_frames.iter().take(keep_len) {
                out.extend_from_slice(f);
            }
            Some(out)
        } else {
            None
        };

        self.reset_speech_state();
        result
    }

    fn reset_speech_state(&mut self) {
        self.in_speech = false;
        self.speech_frames.clear();
        self.active_speech_frames = 0;
        self.silence_frames = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_silero_vad_init_and_silence() {
        let mut vad = VadSegmenter::new(0.4, 0.2, 8.0, 0.45);
        if resolve_onnxruntime_dll().is_some() {
            assert!(vad.is_using_silero(), "Silero VAD v5 should initialize when onnxruntime.dll is present");
        }
        let silence = vec![0.0f32; TARGET_SAMPLE_RATE];
        let segs = vad.push_samples(&silence);
        assert!(segs.is_empty());
        assert!(vad.flush().is_none());
    }
}
