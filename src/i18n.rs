//! Locale detection (`en-US` / `pt-BR`) for interactive UI surfaces.
//!
//! Machine-readable JSON keys and schemas stay English and locale-invariant.
//! CLI/TUI detection reads environment variables only (`DEVTRIM_LANG` >
//! `LC_ALL` > `LC_MESSAGES` > `LANG`) with zero subprocesses, keeping
//! `env_clear()` test sandboxes and `C`/`POSIX` runs strictly in `en-US`.

use std::ffi::OsString;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locale {
    #[default]
    EnUs,
    PtBr,
}

impl Locale {
    pub const fn code(self) -> &'static str {
        match self {
            Self::EnUs => "en-US",
            Self::PtBr => "pt-BR",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::EnUs => "EN",
            Self::PtBr => "PT",
        }
    }

    pub const fn toggle(self) -> Self {
        match self {
            Self::EnUs => Self::PtBr,
            Self::PtBr => Self::EnUs,
        }
    }

    /// Selects English or Brazilian Portuguese copy for interactive UI chrome.
    pub const fn text(self, english: &'static str, portuguese: &'static str) -> &'static str {
        match self {
            Self::EnUs => english,
            Self::PtBr => portuguese,
        }
    }

    /// Parses a BCP-47 or POSIX locale string (`pt_BR.UTF-8`, `pt-BR`, `pt@euro`,
    /// `en_US.UTF-8`, `C`, `POSIX`). Unknown or empty values return `None`.
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let base = trimmed
            .split(['.', '@'])
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if base.is_empty() {
            return None;
        }
        let primary = base.split(['-', '_']).next().unwrap_or("");
        match primary {
            "pt" => Some(Self::PtBr),
            "en" | "c" | "posix" => Some(Self::EnUs),
            _ => None,
        }
    }

    /// Resolves locale with precedence `DEVTRIM_LANG` > `LC_ALL` > `LC_MESSAGES` > `LANG`.
    /// Empty, unset, or unrecognized entries fall through to the next source and
    /// finally to `Locale::EnUs`.
    pub fn from_env_lookup(get: impl Fn(&str) -> Option<OsString>) -> Self {
        Self::find_in_env(get).unwrap_or(Self::EnUs)
    }

    fn find_in_env(get: impl Fn(&str) -> Option<OsString>) -> Option<Self> {
        for key in ["DEVTRIM_LANG", "LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Some(value) = get(key)
                && let Some(locale) = value.to_str().and_then(Self::parse)
            {
                return Some(locale);
            }
        }
        None
    }

    /// Fast environment-only detection for CLI and TUI surfaces.
    pub fn detect() -> Self {
        Self::from_env_lookup(|key| std::env::var_os(key))
    }

    /// Environment-first detection for the macOS Desktop companion; when launched
    /// from Finder with no locale env vars, falls back to `defaults read -g AppleLanguages`.
    pub fn detect_macos_gui() -> Self {
        if let Some(locale) = Self::find_in_env(|key| std::env::var_os(key)) {
            return locale;
        }
        #[cfg(target_os = "macos")]
        {
            use crate::process::{BoundedCommand as _, QUERY_TIMEOUT};
            if let Ok(output) = std::process::Command::new("/usr/bin/defaults")
                .args(["read", "-g", "AppleLanguages"])
                .output_within(QUERY_TIMEOUT)
                && output.status.success()
                && let Ok(stdout) = std::str::from_utf8(&output.stdout)
                && let Some(first) = parse_apple_languages(stdout)
                && let Some(locale) = Self::parse(first)
            {
                return locale;
            }
        }
        Self::EnUs
    }
}

#[cfg(any(target_os = "macos", test))]
fn parse_apple_languages(output: &str) -> Option<&str> {
    output.lines().find_map(|line| {
        let trimmed = line.trim().trim_end_matches(',').trim();
        if trimmed.is_empty() || matches!(trimmed, "(" | ")") {
            return None;
        }
        Some(trimmed.trim_matches('"'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_handles_bcp47_posix_and_unknown_values() {
        assert_eq!(Locale::parse("pt-BR"), Some(Locale::PtBr));
        assert_eq!(Locale::parse("pt_BR.UTF-8"), Some(Locale::PtBr));
        assert_eq!(Locale::parse("pt@euro"), Some(Locale::PtBr));
        assert_eq!(Locale::parse("PT-PT"), Some(Locale::PtBr));
        assert_eq!(Locale::parse("en_US.UTF-8"), Some(Locale::EnUs));
        assert_eq!(Locale::parse("C"), Some(Locale::EnUs));
        assert_eq!(Locale::parse("POSIX"), Some(Locale::EnUs));
        assert_eq!(Locale::parse("fr_FR.UTF-8"), None);
        assert_eq!(Locale::parse(""), None);
    }

    #[test]
    fn parse_apple_languages_extracts_first_tag() {
        let sample = "(\n    \"pt-BR\",\n    \"en-US\"\n)\n";
        assert_eq!(parse_apple_languages(sample), Some("pt-BR"));
        assert_eq!(parse_apple_languages("(\n)\n"), None);
    }
}
