use regex::Regex;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

fn strip_punct_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"[\s.,!?;:~\-—_…·'"`^/\\()\[\]{}<>。、！？～…]+"#).unwrap()
    })
}

/// Suppresses rapid duplicate utterances within a short time window.
pub struct TextDeduplicator {
    window: Duration,
    last_text: String,
    last_time: Option<Instant>,
}

impl TextDeduplicator {
    pub fn new(window_secs: f32) -> Self {
        Self {
            window: Duration::from_secs_f32(window_secs.max(0.1)),
            last_text: String::new(),
            last_time: None,
        }
    }

    pub fn is_duplicate(&mut self, text: &str) -> bool {
        let now = Instant::now();
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return true;
        }
        let normalized = strip_punct_regex()
            .replace_all(trimmed, "")
            .to_lowercase();
        if normalized.is_empty() {
            return false;
        }

        if let Some(prev_t) = self.last_time {
            if now.duration_since(prev_t) <= self.window && normalized == self.last_text {
                return true;
            }
        }

        self.last_text = normalized;
        self.last_time = Some(now);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suppresses_immediate_duplicates() {
        let mut dedup = TextDeduplicator::new(3.0);
        assert!(!dedup.is_duplicate("Hello, world!"));
        assert!(dedup.is_duplicate("hello world"));
        assert!(!dedup.is_duplicate("Next sentence."));
    }
}
