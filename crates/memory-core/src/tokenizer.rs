use std::collections::HashSet;

use crate::text::is_cjk;

#[inline]
fn is_trim_punct(b: u8) -> bool {
    matches!(b, b'.' | b'-' | b'_' | b'/' | b':' | b'\\')
}

#[inline]
fn is_token_trim_punct(b: u8) -> bool {
    matches!(b, b'.' | b'-' | b'_' | b'/' | b':')
}

#[inline]
fn push_token_lower_trimmed(out: &mut String, raw: &str) {
    let bytes = raw.as_bytes();
    let mut start = 0usize;
    let mut end = bytes.len();
    while start < end && is_token_trim_punct(bytes[start]) {
        start += 1;
    }
    while end > start && is_token_trim_punct(bytes[end - 1]) {
        end -= 1;
    }
    if start < end {
        if !out.is_empty() {
            out.push(' ');
        }
        for &b in &bytes[start..end] {
            out.push(b.to_ascii_lowercase() as char);
        }
    }
}

/// Deterministic CJK overlapping bigram + preserved ASCII + split identifier tokenizer for FTS5.
pub fn tokenize_for_fts(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + input.len() / 2);
    let mut cjk_buf: Vec<char> = Vec::with_capacity(16);
    let mut ascii_buf = String::with_capacity(32);

    let flush_cjk = |buf: &mut Vec<char>, out: &mut String| {
        match buf.len() {
            0 => return,
            1 => {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push(buf[0]);
            }
            _ => {
                for pair in buf.windows(2) {
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.push(pair[0]);
                    out.push(pair[1]);
                }
            }
        }
        buf.clear();
    };

    let flush_ascii = |buf: &mut String, out: &mut String| {
        if buf.is_empty() {
            return;
        }
        // Emit full lowercased token (trimmed of leading/trailing separators)
        push_token_lower_trimmed(out, buf);

        // Split compound identifiers on separators and camelCase boundaries
        let bytes = buf.as_bytes();
        let mut parts: small_parts::Parts<'_> = small_parts::Parts::new();
        let mut part_start: Option<usize> = None;
        for (i, &b) in bytes.iter().enumerate() {
            if is_trim_punct(b) {
                if let Some(s) = part_start.take() {
                    parts.push(&buf[s..i]);
                }
                continue;
            }
            if i > 0
                && b.is_ascii_uppercase()
                && part_start.is_some()
                && (bytes[i - 1].is_ascii_lowercase() || bytes[i - 1].is_ascii_digit())
            {
                let s = part_start.take().unwrap();
                parts.push(&buf[s..i]);
            }
            if part_start.is_none() {
                part_start = Some(i);
            }
        }
        if let Some(s) = part_start {
            parts.push(&buf[s..]);
        }
        if parts.len() > 1 {
            for part in parts.iter() {
                if part.len() >= 2 {
                    push_token_lower_trimmed(out, part);
                }
            }
        }
        buf.clear();
    };

    for ch in input.chars() {
        if is_cjk(ch) {
            flush_ascii(&mut ascii_buf, &mut out);
            cjk_buf.push(ch);
        } else if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | '/' | ':') {
            flush_cjk(&mut cjk_buf, &mut out);
            // Skip standalone punctuation
            if ascii_buf.is_empty() && !ch.is_ascii_alphanumeric() {
                continue;
            }
            ascii_buf.push(ch);
        } else {
            flush_cjk(&mut cjk_buf, &mut out);
            flush_ascii(&mut ascii_buf, &mut out);
        }
    }
    flush_cjk(&mut cjk_buf, &mut out);
    flush_ascii(&mut ascii_buf, &mut out);
    out
}

mod small_parts {
    pub struct Parts<'a> {
        inline: [&'a str; 8],
        inline_len: usize,
        overflow: Vec<&'a str>,
    }

    impl<'a> Parts<'a> {
        #[inline]
        pub fn new() -> Self {
            Self {
                inline: [""; 8],
                inline_len: 0,
                overflow: Vec::new(),
            }
        }

        #[inline]
        pub fn push(&mut self, s: &'a str) {
            if self.inline_len < self.inline.len() {
                self.inline[self.inline_len] = s;
                self.inline_len += 1;
            } else {
                self.overflow.push(s);
            }
        }

        #[inline]
        pub fn len(&self) -> usize {
            self.inline_len + self.overflow.len()
        }

        #[inline]
        pub fn iter(&self) -> impl Iterator<Item = &'a str> + '_ {
            self.inline[..self.inline_len]
                .iter()
                .copied()
                .chain(self.overflow.iter().copied())
        }
    }
}

/// Build an FTS5 MATCH query safely quoting every token so special operators
/// (`AND`, `OR`, `NOT`, `NEAR`, `*`, `^`, `"`, `:`, `(`, `)`) are never interpreted.
pub fn build_fts_query(raw: &str) -> Option<String> {
    build_fts_query_with_op(raw, " ")
}

/// Build an OR-joined FTS5 MATCH query for broader recall fallback.
pub fn build_fts_query_any(raw: &str) -> Option<String> {
    build_fts_query_with_op(raw, " OR ")
}

fn build_fts_query_with_op(raw: &str, joiner: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut terms = Vec::new();
    let mut seen = HashSet::new();

    for chunk in trimmed.split_whitespace() {
        // Strip outer quotes/operator symbols so raw syntax like `"foo"` or `foo*` becomes literal
        let stripped = chunk.trim_matches(|c: char| {
            matches!(c, '"' | '\'' | '*' | '^' | '(' | ')' | '{' | '}' | '[' | ']' | '+' | '~')
        });
        if stripped.is_empty() {
            continue;
        }
        // Check if chunk is strictly CJK or ASCII word
        let tokenized = tokenize_for_fts(stripped);
        for tok in tokenized.split_whitespace() {
            if tok.is_empty() {
                continue;
            }
            if seen.insert(tok.to_string()) {
                let escaped = tok.replace('"', "\"\"");
                terms.push(format!("\"{escaped}\""));
            }
        }
    }

    if terms.is_empty() {
        None
    } else {
        Some(terms.join(joiner))
    }
}
