use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::OnceLock;
use std::time::Duration;

#[derive(Debug, Deserialize)]
struct OllamaTagsResponse {
    models: Option<Vec<OllamaModelEntry>>,
}

#[derive(Debug, Deserialize)]
struct OllamaModelEntry {
    name: Option<String>,
    model: Option<String>,
}

#[derive(Debug, Serialize)]
struct OllamaGenerateRequest<'a> {
    model: &'a str,
    prompt: &'a str,
    stream: bool,
    options: OllamaOptions,
}

#[derive(Debug, Serialize)]
struct OllamaOptions {
    temperature: f32,
}

#[derive(Debug, Deserialize)]
struct OllamaGenerateResponse {
    response: Option<String>,
}

fn lang_display_name(code: &str) -> &'static str {
    match code {
        "auto" => "the detected source language",
        "ja" => "Japanese",
        "ko" => "Korean",
        "en" => "English",
        "zh" | "yue" => "Simplified Chinese",
        "zh-TW" => "Traditional Chinese",
        "es" => "Spanish",
        "fr" => "French",
        "de" => "German",
        "vi" => "Vietnamese",
        "th" => "Thai",
        _ => "source language",
    }
}

/// 순수 규칙 기반 화자 교대(문답) 줄바꿈 포맷터 (Laya 제외)
/// 예: "元気ですか？ はい、元気です。" -> "元気ですか？\nはい、元気です。"
pub fn format_dialogue_turns(text: &str) -> String {
    static Q_SPLIT: OnceLock<Regex> = OnceLock::new();
    let re = Q_SPLIT.get_or_init(|| Regex::new(r"([?？])\s*(\S)").unwrap());

    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.contains('\n') {
        return trimmed.to_string();
    }

    re.replace_all(trimmed, "$1\n$2").into_owned()
}

/// 화면/오버레이용 1줄 변환 (`\n` -> ` / `)
pub fn to_single_line_subtitle(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" / ")
}

pub struct OllamaTranslator {
    client: reqwest::Client,
    base_url: String,
    model: String,
    source_lang: String,
    target_lang: String,
    tone: String,
    history_size: usize,
    history: VecDeque<(String, String)>,
}

impl OllamaTranslator {
    pub fn new(
        base_url: String,
        model: String,
        source_lang: String,
        target_lang: String,
        tone: String,
        history_size: usize,
    ) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .unwrap_or_default();
        Self {
            client,
            base_url: base_url.trim_end_matches('/').to_string(),
            model,
            source_lang,
            target_lang,
            tone,
            history_size,
            history: VecDeque::new(),
        }
    }

    pub fn clear_context(&mut self) {
        self.history.clear();
    }

    pub async fn check_and_list_models(base_url: &str) -> Result<Vec<String>> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(3))
            .build()?;
        let url = format!("{}/api/tags", base_url.trim_end_matches('/'));
        let resp = client.get(url).send().await?.error_for_status()?;
        let parsed = resp.json::<OllamaTagsResponse>().await?;
        let mut names: Vec<String> = parsed
            .models
            .unwrap_or_default()
            .into_iter()
            .filter_map(|m| m.model.or(m.name))
            .map(|n| n.trim_end_matches(":latest").to_string())
            .collect();
        names.sort();
        names.dedup();
        Ok(names)
    }

    #[allow(dead_code)]
    pub async fn list_models(base_url: &str) -> Vec<String> {
        Self::check_and_list_models(base_url)
            .await
            .unwrap_or_default()
    }

    pub async fn translate(&mut self, text: &str) -> Result<String> {
        let formatted_src = format_dialogue_turns(text);
        if formatted_src.is_empty() {
            return Ok(String::new());
        }
        if self.source_lang != "auto" && self.source_lang == self.target_lang {
            return Ok(formatted_src);
        }

        let src_name = lang_display_name(&self.source_lang);
        let tgt_name = lang_display_name(&self.target_lang);
        let tone_hint = match (self.target_lang.as_str(), self.tone.as_str()) {
            ("ko", "informal") => "Use natural casual/informal Korean (반말).",
            ("ko", "as_is") => "Preserve the original speaker's exact tone and register.",
            ("ko", _) => "Use natural polite Korean (해요체).",
            ("ja", "informal") => "Use natural casual Japanese (タメ口).",
            ("ja", "as_is") => "Preserve the original speaker's exact tone and register.",
            ("ja", _) => "Use natural polite Japanese (です・ます調).",
            (_, "informal") => "Use natural casual and conversational tone.",
            (_, "as_is") => "Preserve the original speaker's exact tone and register.",
            (_, _) => "Use natural polite and clear tone.",
        };

        let mut context_block = String::new();
        if self.history_size > 0 && !self.history.is_empty() {
            context_block.push_str("Previous dialogue context (for reference only, do NOT repeat):\n");
            for (orig, tr) in &self.history {
                context_block.push_str(&format!("- {orig} => {tr}\n"));
            }
            context_block.push('\n');
        }

        let prompt = format!(
            "You are a professional {src_name} ({}) to {tgt_name} ({}) translator.\n\
             {tone_hint}\n\
             Preserve line breaks if there are multiple speaker turns.\n\
             Output ONLY the {tgt_name} translation without explanations or quotes.\n\n\
             {context_block}Text to translate:\n{formatted_src}",
            self.source_lang, self.target_lang
        );

        let url = format!("{}/api/generate", self.base_url);
        let req = OllamaGenerateRequest {
            model: &self.model,
            prompt: &prompt,
            stream: false,
            options: OllamaOptions { temperature: 0.1 },
        };

        let resp = self.client.post(url).json(&req).send().await?;
        let resp = resp.error_for_status()?;
        let body: OllamaGenerateResponse = resp.json().await?;
        let translated = body.response.unwrap_or_default().trim().to_string();

        if self.history_size > 0 && !translated.is_empty() {
            if self.history.len() >= self.history_size {
                self.history.pop_front();
            }
            self.history
                .push_back((formatted_src, translated.clone()));
        }

        Ok(translated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_dialogue_turns_and_formats_screen_subtitle() {
        let turns = format_dialogue_turns("最初の質問ですか？ はい、そうです。");
        assert_eq!(turns, "最初の質問ですか？\nはい、そうです。");
        assert_eq!(
            to_single_line_subtitle(&turns),
            "最初の質問ですか？ / はい、そうです。"
        );
    }
}
