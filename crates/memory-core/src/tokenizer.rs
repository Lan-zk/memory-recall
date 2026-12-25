use std::collections::HashSet;

use crate::text::is_cjk;

/// Deterministic CJK overlapping bigram + preserved ASCII + split identifier tokenizer for FTS5.
pub fn tokenize_for_fts(input: &str) -> String {
    let mut tokens = Vec::new();
    let mut cjk_buf = Vec::new();
    let mut ascii_buf = String::new();

    let flush_cjk = |buf: &mut Vec<char>, out: &mut Vec<String>| {
        if buf.is_empty() {
            return;
        }
        if buf.len() == 1 {
            out.push(buf[0].to_string());
        } else {
            for pair in buf.windows(2) {
                let mut s = String::with_capacity(pair[0].len_utf8() + pair[1].len_utf8());
                s.push(pair[0]);
                s.push(pair[1]);
                out.push(s);
            }
        }
        buf.clear();
    };

    let flush_ascii = |buf: &mut String, out: &mut Vec<String>| {
        if buf.is_empty() {
            return;
        }
        let raw = std::mem::take(buf);
        let lower = raw.to_ascii_lowercase();
        out.push(lower);

        // Split compound identifiers on separators and camelCase boundaries
        let mut parts = Vec::new();
        let mut cur = String::new();
        let chars: Vec<char> = raw.chars().collect();
        for (i, &ch) in chars.iter().enumerate() {
            if matches!(ch, '_' | '-' | '.' | '/' | ':' | '\\') {
                if !cur.is_empty() {
                    parts.push(cur.to_ascii_lowercase());
                    cur.clear();
                }
                continue;
            }
            if i > 0
                && ch.is_ascii_uppercase()
                && !cur.is_empty()
                && (chars[i - 1].is_ascii_lowercase() || chars[i - 1].is_ascii_digit())
            {
                parts.push(cur.to_ascii_lowercase());
                cur.clear();
            }
            cur.push(ch);
        }
        if !cur.is_empty() {
            parts.push(cur.to_ascii_lowercase());
        }
        if parts.len() > 1 {
            for part in parts {
                if part.len() >= 2 {
                    out.push(part);
                }
            }
        }
    };

    for ch in input.chars() {
        if is_cjk(ch) {
            flush_ascii(&mut ascii_buf, &mut tokens);
            cjk_buf.push(ch);
        } else if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | '/' | ':') {
            flush_cjk(&mut cjk_buf, &mut tokens);
            // Skip standalone punctuation
            if ascii_buf.is_empty() && !ch.is_ascii_alphanumeric() {
                continue;
            }
            ascii_buf.push(ch);
        } else {
            flush_cjk(&mut cjk_buf, &mut tokens);
            flush_ascii(&mut ascii_buf, &mut tokens);
        }
    }
    flush_cjk(&mut cjk_buf, &mut tokens);
    flush_ascii(&mut ascii_buf, &mut tokens);

    // Trim trailing punctuation from preserved tokens and drop empties
    let cleaned: Vec<String> = tokens
        .into_iter()
        .map(|t| {
            t.trim_matches(|c: char| matches!(c, '.' | '-' | '_' | '/' | ':'))
                .to_string()
        })
        .filter(|t| !t.is_empty())
        .collect();

    cleaned.join(" ")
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
