#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiLang {
    En,
    Ko,
}

#[cfg(windows)]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

impl UiLang {
    /// Detect system UI language: Korean Windows (primary lang ID 0x12) -> Ko, all others -> En.
    pub fn detect_system() -> Self {
        #[cfg(windows)]
        {
            const LANG_KOREAN: u16 = 0x12;
            let lang_id = unsafe { GetUserDefaultUILanguage() };
            if (lang_id & 0x03FF) == LANG_KOREAN {
                return Self::Ko;
            }
            Self::En
        }

        #[cfg(not(windows))]
        {
            for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
                if let Ok(val) = std::env::var(key) {
                    if val.to_ascii_lowercase().starts_with("ko") {
                        return Self::Ko;
                    }
                    if !val.trim().is_empty() {
                        break;
                    }
                }
            }
            Self::En
        }
    }

    /// Resolve UI language from user preference ("auto" | "en" | "ko").
    pub fn resolve(pref: &str) -> Self {
        match pref.trim().to_ascii_lowercase().as_str() {
            "ko" | "korean" => Self::Ko,
            "en" | "english" => Self::En,
            _ => Self::detect_system(),
        }
    }

    #[inline]
    pub fn t<'a>(self, en: &'a str, ko: &'a str) -> &'a str {
        match self {
            Self::En => en,
            Self::Ko => ko,
        }
    }

    #[inline]
    pub fn toggle(self) -> Self {
        match self {
            Self::En => Self::Ko,
            Self::Ko => Self::En,
        }
    }

    #[inline]
    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ko => "ko",
        }
    }

    #[inline]
    pub fn short_label(self) -> &'static str {
        match self {
            Self::En => "EN",
            Self::Ko => "KO",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_explicit_and_translates() {
        assert_eq!(UiLang::resolve("en"), UiLang::En);
        assert_eq!(UiLang::resolve("ko"), UiLang::Ko);
        assert_eq!(UiLang::En.t("Ready", "대기 중"), "Ready");
        assert_eq!(UiLang::Ko.t("Ready", "대기 중"), "대기 중");
        assert_eq!(UiLang::En.toggle(), UiLang::Ko);
        assert_eq!(UiLang::Ko.toggle(), UiLang::En);
    }
}
