use std::borrow::Cow;
use std::sync::OnceLock;

use regex::{Captures, Regex};

struct Rule {
    re: Regex,
    replacement: &'static str,
}

const RULE_PATTERNS: &[(&str, &str)] = &[
    (
        r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
        "[REDACTED PEM BLOCK]",
    ),
    (
        r"(?i)\b(Bearer)\s+[A-Za-z0-9._\-+/=]{8,}",
        "$1 ***",
    ),
    (r"\bsk-[A-Za-z0-9_\-]{12,}", "sk-***"),
    (r"\bgh[pousr]_[A-Za-z0-9]{12,}", "ghp_***"),
    (r"\bgithub_pat_[A-Za-z0-9_]{12,}", "github_pat_***"),
    (r"\bAKIA[0-9A-Z]{16}\b", "AKIA***"),
    (
        r#"(?i)\b(api[_-]?key|secret[_-]?key|access[_-]?token|refresh[_-]?token|client[_-]?secret)(\s*[:=]\s*)(["']?)[A-Za-z0-9._~+/=\-]{4,}(["']?)"#,
        "$1$2$3***$4",
    ),
    (
        r#"(?i)\b(token)(\s*[:=]\s*)(["']?)[A-Za-z0-9._~+/=\-]{6,}(["']?)"#,
        "$1$2$3***$4",
    ),
    (
        r#"(?i)\b(password|passwd|pwd)(\s*[:=]\s*)(["']?)[A-Za-z0-9._~+/=\-!@#$%^*:?|]{3,}(["']?)"#,
        "$1$2$3***$4",
    ),
    (
        r#"(密码)(\s*[：:]\s*)([^\s，。；,;（）()\[\]{}`"']{2,})"#,
        "${1}：***",
    ),
];

fn exact_prefix_re() -> &'static Regex {
    static EXACT_PREFIX_RE: OnceLock<Regex> = OnceLock::new();
    EXACT_PREFIX_RE
        .get_or_init(|| Regex::new(r"-----BEGIN |sk-|gh[pousr]_|github_pat_|AKIA").unwrap())
}

fn rules() -> &'static [Rule] {
    static RULES: OnceLock<Vec<Rule>> = OnceLock::new();
    RULES.get_or_init(|| {
        RULE_PATTERNS
            .iter()
            .map(|(pat, replacement)| Rule {
                re: Regex::new(pat).unwrap(),
                replacement: *replacement,
            })
            .collect()
    })
}

/// Visit candidate rules in canonical order using fast SIMD literal/byte prefilters.
fn visit_candidate_rules(input: &str, mut f: impl FnMut(&Rule) -> bool) {
    let all_rules = rules();
    let has_exact = exact_prefix_re().is_match(input);
    if has_exact && !f(&all_rules[0]) {
        return;
    }
    if !f(&all_rules[1]) {
        return;
    }
    if has_exact {
        for idx in [2, 3, 4, 5] {
            if !f(&all_rules[idx]) {
                return;
            }
        }
    }
    if input.contains(':') || input.contains('=') {
        for idx in [6, 7, 8] {
            if !f(&all_rules[idx]) {
                return;
            }
        }
    }
    if input.contains("密码") {
        let _ = f(&all_rules[9]);
    }
}

/// Mask known secret formats, borrowing `input` with zero allocations when no rule matches.
pub fn redact_secrets_cow(input: &str) -> Cow<'_, str> {
    let mut out = String::new();
    let mut initialized = false;
    visit_candidate_rules(input, |rule| {
        let src = if initialized { out.as_str() } else { input };
        if let Cow::Owned(replaced) = rule.re.replace_all(src, rule.replacement) {
            out = replaced;
            initialized = true;
        }
        true
    });
    if initialized {
        Cow::Owned(out)
    } else {
        Cow::Borrowed(input)
    }
}

/// Mask known secret formats in-place, returning the redacted string and count of rule matches.
pub fn redact_with_count(input: &str) -> (String, usize) {
    let mut out = String::new();
    let mut initialized = false;
    let mut count = 0usize;
    visit_candidate_rules(input, |rule| {
        let src = if initialized { out.as_str() } else { input };
        let mut rule_hits = 0usize;
        let replaced = rule.re.replace_all(src, |caps: &Captures<'_>| {
            rule_hits += 1;
            let mut dst = String::new();
            caps.expand(rule.replacement, &mut dst);
            dst
        });
        if rule_hits > 0 {
            count += rule_hits;
            if let Cow::Owned(next) = replaced {
                out = next;
                initialized = true;
            }
        }
        true
    });
    if initialized {
        (out, count)
    } else {
        (input.to_string(), 0)
    }
}

/// Mask known secret formats (Bearer, sk-, ghp_, AKIA, api_key=, token=, password=, 密码：, PEM).
pub fn redact_secrets(input: &str) -> String {
    redact_secrets_cow(input).into_owned()
}

pub fn contains_secret(input: &str) -> bool {
    let mut found = false;
    visit_candidate_rules(input, |rule| {
        if rule.re.is_match(input) {
            found = true;
            return false;
        }
        true
    });
    found
}

/// Replace a closing XML tag inside untrusted text with escaped text so the
/// payload cannot break out of its surrounding prompt boundary.
pub fn neutralize_xml_closing_tag(input: &str, tag: &str) -> String {
    let needle = format!("</{tag}>");
    let lower = input.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut last = 0usize;
    let mut cursor = 0usize;
    while let Some(rel) = lower[cursor..].find(&needle) {
        let idx = cursor + rel;
        out.push_str(&input[last..idx]);
        out.push_str(&format!("&lt;/{}&gt;", tag));
        last = idx + needle.len();
        cursor = last;
    }
    out.push_str(&input[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_secret_identifiers_shas_and_uuids_are_not_redacted() {
        let samples = [
            "commit 27d99f0123456789abcdef0123456789abcdef01 on main",
            "session_id = 550e8400-e29b-41d4-a716-446655440000",
            "let token_estimate = 1234;",
            "max_output_tokens: 8192",
            "prompt_tokens=4096 completion_tokens=512",
        ];
        for sample in samples {
            assert!(!contains_secret(sample), "false positive on: {sample}");
            let (out, count) = redact_with_count(sample);
            assert_eq!(out, sample, "unexpected redaction on: {sample}");
            assert_eq!(count, 0, "unexpected count on: {sample}");
        }
    }

    #[test]
    fn redaction_stops_at_punctuation_backticks_ampersand_and_cjk() {
        assert_eq!(
            redact_secrets("`?token=local`（选用 8078 避开端口冲突）"),
            "`?token=local`（选用 8078 避开端口冲突）"
        );
        assert_eq!(
            redact_secrets("`?token=dev-token`），sqlite 用临时数据目录"),
            "`?token=***`），sqlite 用临时数据目录"
        );
        assert_eq!(
            redact_secrets("/production/?token=abc12345（token 见 文档）"),
            "/production/?token=***（token 见 文档）"
        );
        assert_eq!(
            redact_secrets("https://example.com/?token=secret123&page=2"),
            "https://example.com/?token=***&page=2"
        );
        assert_eq!(
            redact_secrets("密码：my_secret123）下一句"),
            "密码：***）下一句"
        );
    }

    #[test]
    fn known_secret_formats_are_redacted() {
        let cases = [
            (
                "Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.payload",
                "eyJhbGciOi",
            ),
            ("OPENAI_KEY=sk-proj1234567890abcdef", "sk-proj1234567890abcdef"),
            ("GH=ghp_1234567890abcdef1234", "ghp_1234567890abcdef1234"),
            ("AWS=AKIAIOSFODNN7EXAMPLE", "AKIAIOSFODNN7EXAMPLE"),
            ("api_key=\"supersecretvalue\"", "supersecretvalue"),
            ("token=abcdef123456", "abcdef123456"),
            ("password=hunter2!", "hunter2!"),
            ("数据库密码：mySecret99", "mySecret99"),
            (
                "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA\n-----END RSA PRIVATE KEY-----",
                "MIIEowIBAAKCAQEA",
            ),
        ];
        for (input, needle) in cases {
            assert!(contains_secret(input), "expected secret match on: {input}");
            let redacted = redact_secrets(input);
            assert!(
                !redacted.contains(needle),
                "secret leaked in `{redacted}` from `{input}`"
            );
        }
    }
}
