//! Shared localization preference, OS locale detection, and locale switching for `memory-core`.
//!
//! When `set_app_locale` has not been called explicitly (e.g., CLI/MCP/core integration tests),
//! `current_app_locale()` defaults to `AppLocale::ZhCn` to preserve existing core outputs and
//! tests while allowing GUI frontends to switch dynamically between `zh-CN` and `en`.

use std::sync::atomic::{AtomicU8, Ordering};

/// Explicit locale override state: `0 = Unset (default ZhCn)`, `1 = ZhCn`, `2 = En`.
static EXPLICIT_LOCALE: AtomicU8 = AtomicU8::new(0);

/// Persisted UI language preference (`AppConfig.ui.language`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LanguagePreference {
    #[default]
    System,
    ZhCn,
    En,
}

impl LanguagePreference {
    pub fn as_config_str(self) -> &'static str {
        match self {
            LanguagePreference::System => "system",
            LanguagePreference::ZhCn => "zh-CN",
            LanguagePreference::En => "en",
        }
    }

    pub fn index(self) -> usize {
        match self {
            LanguagePreference::System => 0,
            LanguagePreference::ZhCn => 1,
            LanguagePreference::En => 2,
        }
    }

    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => LanguagePreference::ZhCn,
            2 => LanguagePreference::En,
            _ => LanguagePreference::System,
        }
    }
}

/// Active resolved application locale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppLocale {
    ZhCn,
    En,
}

impl AppLocale {
    pub fn as_code(self) -> &'static str {
        match self {
            AppLocale::ZhCn => "zh-CN",
            AppLocale::En => "en",
        }
    }

    pub fn is_zh(self) -> bool {
        matches!(self, AppLocale::ZhCn)
    }
}

/// Parse a config value or CLI flag into a `LanguagePreference`.
pub fn parse_language_preference(raw: &str) -> LanguagePreference {
    match raw.trim().to_ascii_lowercase().as_str() {
        "zh" | "zh-cn" | "zh_cn" | "zh-hans" | "zh_hans" | "chinese" => LanguagePreference::ZhCn,
        "en" | "en-us" | "en_us" | "en-gb" | "en_gb" | "english" => LanguagePreference::En,
        _ => LanguagePreference::System,
    }
}

fn parse_locale_tag(tag: &str) -> Option<AppLocale> {
    let norm = tag.trim().to_ascii_lowercase();
    if norm.is_empty() || norm == "c" || norm == "posix" {
        return None;
    }
    if norm.starts_with("zh") {
        Some(AppLocale::ZhCn)
    } else {
        Some(AppLocale::En)
    }
}

/// Detect the host OS locale via `sys-locale` with standard POSIX env fallbacks.
pub fn resolve_system_locale() -> AppLocale {
    if let Some(tag) = sys_locale::get_locale() {
        if let Some(loc) = parse_locale_tag(&tag) {
            return loc;
        }
    }
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            if let Some(loc) = parse_locale_tag(&val) {
                return loc;
            }
        }
    }
    AppLocale::En
}

/// Resolve a preference into a concrete `AppLocale`.
pub fn resolve_locale(pref: LanguagePreference) -> AppLocale {
    match pref {
        LanguagePreference::System => resolve_system_locale(),
        LanguagePreference::ZhCn => AppLocale::ZhCn,
        LanguagePreference::En => AppLocale::En,
    }
}

/// Explicitly set the active locale across `memory-core` and `rust-i18n` consumers.
pub fn set_app_locale(locale: AppLocale) {
    let code = match locale {
        AppLocale::ZhCn => 1,
        AppLocale::En => 2,
    };
    EXPLICIT_LOCALE.store(code, Ordering::Release);
    rust_i18n::set_locale(locale.as_code());
}

/// Return the currently active `AppLocale` (defaults to `ZhCn` when unset).
pub fn current_app_locale() -> AppLocale {
    match EXPLICIT_LOCALE.load(Ordering::Acquire) {
        2 => AppLocale::En,
        _ => AppLocale::ZhCn,
    }
}

pub(crate) fn core_locale_code() -> &'static str {
    current_app_locale().as_code()
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    fn extract_placeholders(s: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let bytes = s.as_bytes();
        let mut i = 0;
        while i + 2 < bytes.len() {
            if bytes[i] == b'%' && bytes[i + 1] == b'{' {
                if let Some(end) = s[i + 2..].find('}') {
                    let name = s[i + 2..i + 2 + end].trim();
                    if !name.is_empty() {
                        out.insert(name.to_string());
                    }
                    i = i + 2 + end + 1;
                    continue;
                }
            }
            i += 1;
        }
        out
    }

    fn parse_simple_yaml(raw: &str) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        let mut stack: Vec<(usize, String)> = Vec::new();
        for (line_no, line) in raw.lines().enumerate() {
            let trimmed_end = line.trim_end();
            let trimmed = trimmed_end.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("_version:") {
                continue;
            }
            let indent = trimmed_end.len() - trimmed.len();
            let Some((k, rest)) = trimmed.split_once(':') else {
                panic!("invalid YAML line {}: {line}", line_no + 1);
            };
            let key = k.trim();
            while stack.last().is_some_and(|(ind, _)| *ind >= indent) {
                stack.pop();
            }
            let val_raw = rest.trim();
            if val_raw.is_empty() {
                stack.push((indent, key.to_string()));
            } else {
                let mut full = stack
                    .iter()
                    .map(|(_, s)| s.as_str())
                    .collect::<Vec<_>>()
                    .join(".");
                if !full.is_empty() {
                    full.push('.');
                }
                full.push_str(key);
                let unquoted = if val_raw.starts_with('"') && val_raw.ends_with('"') {
                    serde_json::from_str::<String>(val_raw).unwrap_or_else(|e| {
                        panic!("invalid quoted YAML value at line {} ({full}): {e}", line_no + 1)
                    })
                } else {
                    val_raw.to_string()
                };
                out.insert(full, unquoted);
            }
        }
        out
    }

    fn contains_cjk(s: &str) -> bool {
        s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
    }

    #[test]
    fn parse_and_resolve_language_preferences() {
        assert_eq!(parse_language_preference("system"), LanguagePreference::System);
        assert_eq!(parse_language_preference(""), LanguagePreference::System);
        assert_eq!(parse_language_preference("zh"), LanguagePreference::ZhCn);
        assert_eq!(parse_language_preference("zh-CN"), LanguagePreference::ZhCn);
        assert_eq!(parse_language_preference("zh_Hans"), LanguagePreference::ZhCn);
        assert_eq!(parse_language_preference("en"), LanguagePreference::En);
        assert_eq!(parse_language_preference("en-US"), LanguagePreference::En);
        assert_eq!(parse_language_preference("english"), LanguagePreference::En);

        assert_eq!(resolve_locale(LanguagePreference::ZhCn), AppLocale::ZhCn);
        assert_eq!(resolve_locale(LanguagePreference::En), AppLocale::En);
        assert_eq!(LanguagePreference::from_index(0), LanguagePreference::System);
        assert_eq!(LanguagePreference::from_index(1), LanguagePreference::ZhCn);
        assert_eq!(LanguagePreference::from_index(2), LanguagePreference::En);
        assert_eq!(AppLocale::ZhCn.as_code(), "zh-CN");
        assert_eq!(AppLocale::En.as_code(), "en");
    }

    #[test]
    fn core_locale_files_have_exact_key_and_placeholder_parity() {
        let zh = parse_simple_yaml(include_str!("../locales/zh-CN.yml"));
        let en = parse_simple_yaml(include_str!("../locales/en.yml"));
        let zh_keys: BTreeSet<_> = zh.keys().cloned().collect();
        let en_keys: BTreeSet<_> = en.keys().cloned().collect();
        assert_eq!(zh_keys, en_keys, "core locale keys diverged between zh-CN.yml and en.yml");

        for (k, zv) in &zh {
            let ev = &en[k];
            assert!(!zv.trim().is_empty(), "empty zh-CN value for {k}");
            assert!(!ev.trim().is_empty(), "empty en value for {k}");
            assert_eq!(
                extract_placeholders(zv),
                extract_placeholders(ev),
                "placeholder mismatch for key {k}"
            );
            assert!(!contains_cjk(ev), "stray CJK in en.yml key {k}: {ev}");
        }
    }

    #[test]
    fn core_translations_work_for_both_locales_without_mutating_global() {
        assert_eq!(
            rust_i18n::t!("updater.source_cnb", locale = "zh-CN").as_ref(),
            "CNB 镜像"
        );
        assert_eq!(
            rust_i18n::t!("updater.source_cnb", locale = "en").as_ref(),
            "CNB Mirror"
        );
        assert_eq!(
            rust_i18n::t!("ai_provider.magpie_local_gateway", locale = "en", addr = "127.0.0.1:3425")
                .as_ref(),
            "Magpie Local Gateway (127.0.0.1:3425)"
        );
        assert_eq!(
            rust_i18n::t!(
                "organizer.truncated_recovered",
                locale = "zh-CN"
            )
            .as_ref(),
            "模型输出被截断，已自动恢复完整部分"
        );
    }
}
