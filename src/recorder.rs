use anyhow::Result;
use chrono::Local;
use hound::{SampleFormat, WavSpec, WavWriter};
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// 세션 동시 스트리밍 녹음기 (.wav + .txt 개행 유지 + .srt 시간 비례 분할)
pub struct SessionRecorder {
    wav_writer: Option<WavWriter<BufWriter<File>>>,
    txt_file: Option<File>,
    srt_file: Option<File>,
    start_time: Instant,
    last_transcript_sec: f64,
    srt_index: usize,
    pub base_path: PathBuf,
}

impl SessionRecorder {
    pub fn start(recording_dir: &Path, sample_rate: u32, channels: u16) -> Result<Self> {
        fs::create_dir_all(recording_dir)?;
        let stamp = Local::now().format("%Y%m%d_%H%M%S");
        let base_path = recording_dir.join(format!("recording_rs_{stamp}"));

        let wav_path = base_path.with_extension("wav");
        let txt_path = base_path.with_extension("txt");
        let srt_path = base_path.with_extension("srt");

        let spec = WavSpec {
            channels: channels.max(1),
            sample_rate,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let wav_writer = WavWriter::create(wav_path, spec)?;
        let txt_file = OpenOptions::new().create(true).append(true).open(txt_path)?;
        let srt_file = OpenOptions::new().create(true).append(true).open(srt_path)?;

        Ok(Self {
            wav_writer: Some(wav_writer),
            txt_file: Some(txt_file),
            srt_file: Some(srt_file),
            start_time: Instant::now(),
            last_transcript_sec: 0.0,
            srt_index: 0,
            base_path,
        })
    }

    pub fn write_audio(&mut self, samples_f32: &[f32]) {
        if let Some(ref mut writer) = self.wav_writer {
            for &s in samples_f32 {
                let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
                let _ = writer.write_sample(v);
            }
        }
    }

    /// 대본(.txt 개행 유지)과 자막(.srt 화자 턴별 시간 비례 분할) 동시 기록
    pub fn add_transcript(&mut self, translated: &str, original: &str) {
        let now_sec = self.start_time.elapsed().as_secs_f64();
        let start_sec = self.last_transcript_sec.max((now_sec - 4.0).max(0.0));
        let end_sec = now_sec.max(start_sec + 0.5);
        self.last_transcript_sec = end_sec;

        // 1. TXT: 개행(\n) 온전히 보존
        if let Some(ref mut txt) = self.txt_file {
            let ts = Local::now().format("%H:%M:%S");
            if !original.trim().is_empty() && original.trim() != translated.trim() {
                let _ = writeln!(txt, "[{ts}]\n{translated}\n({original})\n");
            } else {
                let _ = writeln!(txt, "[{ts}]\n{translated}\n");
            }
            let _ = txt.flush();
        }

        // 2. SRT: 개행된 화자 턴을 글자 수 비례로 시간 분할하여 독립 엔트리 부여
        if let Some(ref mut srt) = self.srt_file {
            let turns: Vec<&str> = translated
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            if turns.is_empty() {
                return;
            }
            let total_chars: usize = turns.iter().map(|t| t.chars().count().max(1)).sum();
            let total_dur = (end_sec - start_sec).max(0.4);
            let mut cur = start_sec;

            for turn in turns {
                self.srt_index += 1;
                let weight = turn.chars().count().max(1) as f64 / total_chars.max(1) as f64;
                let seg_end = (cur + total_dur * weight).min(end_sec);
                let _ = writeln!(
                    srt,
                    "{}\n{} --> {}\n{}\n",
                    self.srt_index,
                    fmt_srt_time(cur),
                    fmt_srt_time(seg_end.max(cur + 0.2)),
                    turn
                );
                cur = seg_end;
            }
            let _ = srt.flush();
        }
    }

    pub fn stop(&mut self) {
        if let Some(writer) = self.wav_writer.take() {
            let _ = writer.finalize();
        }
        self.txt_file.take();
        self.srt_file.take();
    }
}

impl Drop for SessionRecorder {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn fmt_srt_time(sec: f64) -> String {
    let ms = (sec.max(0.0) * 1000.0).round() as u64;
    let h = ms / 3_600_000;
    let m = (ms % 3_600_000) / 60_000;
    let s = (ms % 60_000) / 1_000;
    let rem = ms % 1_000;
    format!("{h:02}:{m:02}:{s:02},{rem:03}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srt_splits_multiline_turns_and_txt_preserves_newlines() {
        let tmp = std::env::temp_dir().join("windy_asr_rs_rec_test");
        let _ = fs::remove_dir_all(&tmp);
        let mut rec = SessionRecorder::start(&tmp, 16_000, 1).unwrap();
        let base = rec.base_path.clone();
        rec.add_transcript("첫 번째 질문이에요?\n네, 맞아요.", "最初の質問ですか？\nはい、そうです。");
        rec.stop();

        let txt = fs::read_to_string(base.with_extension("txt")).unwrap();
        let srt = fs::read_to_string(base.with_extension("srt")).unwrap();
        assert!(txt.contains("첫 번째 질문이에요?\n네, 맞아요."));
        assert!(srt.contains("1\n") && srt.contains("2\n"));
        let _ = fs::remove_dir_all(&tmp);
    }
}
