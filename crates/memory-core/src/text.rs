use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};

/// UTF-8 char-boundary-safe truncation. Never byte-slices CJK or emoji.
pub fn truncate_chars(input: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = input.chars().count();
    if count <= max_chars {
        return input.to_string();
    }
    if max_chars == 1 {
        return "…".to_string();
    }
    let end = input
        .char_indices()
        .nth(max_chars - 1)
        .map(|(idx, _)| idx)
        .unwrap_or(input.len());
    let mut out = String::with_capacity(end + 3);
    out.push_str(&input[..end]);
    out.push('…');
    out
}

/// UTF-8 char-boundary-safe substring slice by character indices.
pub fn slice_chars(input: &str, start_char: usize, max_chars: usize) -> &str {
    if max_chars == 0 {
        return "";
    }
    let mut iter = input.char_indices();
    let start_byte = match iter.nth(start_char) {
        Some((idx, _)) => idx,
        None => return "",
    };
    let end_byte = input[start_byte..]
        .char_indices()
        .nth(max_chars)
        .map(|(rel, _)| start_byte + rel)
        .unwrap_or(input.len());
    &input[start_byte..end_byte]
}

/// Collapse runs of whitespace into single spaces and trim.
pub fn compact_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Return true if `c` belongs to common CJK/Kana/Hangul Unicode blocks.
pub fn is_cjk(c: char) -> bool {
    matches!(
        c as u32,
        0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0x20000..=0x2A6DF
            | 0x3040..=0x309F
            | 0x30A0..=0x30FF
            | 0xAC00..=0xD7AF
    )
}

/// CJK-aware approximate token count used for budget previews.
pub fn estimate_tokens(input: &str) -> usize {
    if input.is_empty() {
        return 0;
    }
    let mut cjk = 0usize;
    let mut other = 0usize;
    for ch in input.chars() {
        if is_cjk(ch) {
            cjk += 1;
        } else if !ch.is_whitespace() {
            other += 1;
        }
    }
    // ~1.0 token per CJK char (conservative for Claude/GPT/DeepSeek tokenizers), ~1 token per 4 non-CJK chars
    let non_cjk_tokens = (other + 3) / 4;
    let cjk_tokens = (cjk * 3 + 1) / 2;
    (non_cjk_tokens + cjk_tokens).max(1)
}

/// Extract a char-boundary-safe snippet centered around the first match of any query term.
pub fn snippet_around(text: &str, query: &str, max_chars: usize) -> String {
    let compact = compact_whitespace(text);
    if compact.chars().count() <= max_chars {
        return compact;
    }
    let lower = compact.to_lowercase();
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();

    let match_char_idx = terms.iter().find_map(|term| {
        lower.find(term).map(|byte_idx| lower[..byte_idx].chars().count())
    });

    match match_char_idx {
        Some(pos) => {
            let lead = max_chars / 3;
            let start = pos.saturating_sub(lead);
            let total = compact.chars().count();
            let adjusted_start = if start + max_chars > total {
                total.saturating_sub(max_chars)
            } else {
                start
            };
            let body = slice_chars(&compact, adjusted_start, max_chars);
            let mut out = String::new();
            if adjusted_start > 0 {
                out.push('…');
            }
            out.push_str(body.trim());
            if adjusted_start + max_chars < total {
                out.push('…');
            }
            out
        }
        None => truncate_chars(&compact, max_chars),
    }
}

/// Derive a short human-readable project name from a directory path.
pub fn project_name_from_path(path: &str) -> String {
    let trimmed = path.trim().trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return "general".to_string();
    }
    trimmed
        .rsplit(['/', '\\'])
        .find(|seg| !seg.is_empty())
        .unwrap_or("general")
        .to_string()
}

/// Encode a filesystem path into Claude Code's project directory naming style (`/a/b_c` -> `-a-b-c`).
pub fn encode_claude_project_dir(path: &str) -> String {
    path.trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c
            } else {
                '-'
            }
        })
        .collect()
}

/// Slugify a title for safe filenames (keeps ASCII alnum/dash/underscore, hashes non-ASCII fallback).
pub fn slugify(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for c in input.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= 48 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        let hash = fnv1a_64(input.as_bytes());
        format!("card-{hash:08x}")
    } else {
        trimmed
    }
}

pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Parse an ISO-8601 / RFC3339 timestamp string or unix seconds/millis into `(iso_string, epoch_secs)`.
pub fn normalize_timestamp(raw: Option<&str>, epoch_hint: Option<i64>) -> (String, i64) {
    if let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
            let utc = dt.with_timezone(&Utc);
            return (utc.to_rfc3339(), utc.timestamp());
        }
        if let Ok(num) = s.parse::<i64>() {
            return epoch_to_iso_and_secs(num);
        }
        for fmt in [
            "%Y-%m-%d %H:%M:%S",
            "%Y-%m-%dT%H:%M:%S",
            "%Y-%m-%d %H:%M:%S%.f",
            "%Y-%m-%dT%H:%M:%S%.f",
        ] {
            if let Ok(ndt) = NaiveDateTime::parse_from_str(s, fmt) {
                let utc = Utc.from_utc_datetime(&ndt);
                return (utc.to_rfc3339(), utc.timestamp());
            }
        }
    }
    if let Some(ep) = epoch_hint {
        return epoch_to_iso_and_secs(ep);
    }
    let now = Utc::now();
    (now.to_rfc3339(), now.timestamp())
}

pub fn epoch_to_iso_and_secs(raw: i64) -> (String, i64) {
    let secs = if raw.abs() > 100_000_000_000 {
        raw / 1000
    } else {
        raw
    };
    let dt = Utc
        .timestamp_opt(secs, 0)
        .single()
        .unwrap_or_else(Utc::now);
    (dt.to_rfc3339(), dt.timestamp())
}

pub fn now_iso_and_epoch() -> (String, i64) {
    let now = Utc::now();
    (now.to_rfc3339(), now.timestamp())
}
