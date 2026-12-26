//! Desktop GUI i18n glue and automated translation-completeness guard tests.

use memory_core::AppLocale;

/// Synchronize the active locale across `memory-core`, `memory-gui`, and `gpui-component`.
///
/// All three crates share the same `rust-i18n 4.x` global locale slot, so calling this
/// updates every UI label, core message, and built-in widget string in one shot.
pub fn apply_locale(locale: AppLocale) {
    memory_core::set_app_locale(locale);
    gpui_kit::component::set_locale(locale.as_code());
}

#[cfg(test)]
pub static TEST_LOCALE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::path::{Path, PathBuf};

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
                assert!(
                    out.insert(full.clone(), unquoted).is_none(),
                    "duplicate YAML key {full} at line {}",
                    line_no + 1
                );
            }
        }
        out
    }

    fn contains_cjk(s: &str) -> bool {
        s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
    }

    fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
        if let Ok(entries) = fs::read_dir(dir) {
            let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            paths.sort();
            for p in paths {
                if p.is_dir() {
                    collect_rs_files(&p, out);
                } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                    out.push(p);
                }
            }
        }
    }

    /// Return the source prefix before `#[cfg(test)]` (stripping line/block comments).
    fn prod_source_without_comments(src: &str) -> String {
        let cutoff = src.find("#[cfg(test)]").unwrap_or(src.len());
        let slice = &src[..cutoff];
        let bytes = slice.as_bytes();
        let mut out = String::with_capacity(slice.len());
        let mut i = 0;
        while i < bytes.len() {
            // Line comment
            if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            // Block comment (non-nested handling sufficient for Rust source headers)
            if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                let mut depth = 1usize;
                i += 2;
                while i < bytes.len() && depth > 0 {
                    if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                        depth += 1;
                        i += 2;
                    } else if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                        depth -= 1;
                        i += 2;
                    } else {
                        if bytes[i] == b'\n' {
                            out.push('\n');
                        }
                        i += 1;
                    }
                }
                continue;
            }
            // Raw string literal r#"..."#
            if bytes[i] == b'r' {
                let mut j = i + 1;
                let mut hashes = 0usize;
                while j < bytes.len() && bytes[j] == b'#' {
                    hashes += 1;
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'"' {
                    out.push_str(&slice[i..=j]);
                    i = j + 1;
                    while i < bytes.len() {
                        if bytes[i] == b'"' {
                            let mut h = 0usize;
                            while h < hashes
                                && i + 1 + h < bytes.len()
                                && bytes[i + 1 + h] == b'#'
                            {
                                h += 1;
                            }
                            if h == hashes {
                                out.push_str(&slice[i..=i + hashes]);
                                i += 1 + hashes;
                                break;
                            }
                        }
                        let ch = slice[i..].chars().next().unwrap();
                        out.push(ch);
                        i += ch.len_utf8();
                    }
                    continue;
                }
            }
            // Normal string literal "..."
            if bytes[i] == b'"' {
                out.push('"');
                i += 1;
                while i < bytes.len() {
                    let ch = slice[i..].chars().next().unwrap();
                    out.push(ch);
                    i += ch.len_utf8();
                    if ch == '\\' && i < bytes.len() {
                        let esc = slice[i..].chars().next().unwrap();
                        out.push(esc);
                        i += esc.len_utf8();
                    } else if ch == '"' {
                        break;
                    }
                }
                continue;
            }
            // Char literal '\'' or '"'
            if bytes[i] == b'\'' {
                if i + 2 < bytes.len() && bytes[i + 1] == b'\\' {
                    let ch1 = slice[i + 2..].chars().next().unwrap_or('\0');
                    let end = i + 2 + ch1.len_utf8();
                    if end < bytes.len() && bytes[end] == b'\'' {
                        out.push_str(&slice[i..=end]);
                        i = end + 1;
                        continue;
                    }
                } else if i + 1 < bytes.len() {
                    let ch1 = slice[i + 1..].chars().next().unwrap_or('\0');
                    let end = i + 1 + ch1.len_utf8();
                    if end < bytes.len() && bytes[end] == b'\'' {
                        out.push_str(&slice[i..=end]);
                        i = end + 1;
                        continue;
                    }
                }
            }
            let ch = slice[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    fn extract_string_literals(code: &str) -> Vec<(usize, String)> {
        let mut out = Vec::new();
        let bytes = code.as_bytes();
        let mut line = 1usize;
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'\n' {
                line += 1;
                i += 1;
                continue;
            }
            if bytes[i] == b'"' {
                let start_line = line;
                i += 1;
                let mut lit = String::new();
                while i < bytes.len() {
                    let ch = code[i..].chars().next().unwrap();
                    i += ch.len_utf8();
                    if ch == '\n' {
                        line += 1;
                    }
                    if ch == '\\' && i < bytes.len() {
                        let esc = code[i..].chars().next().unwrap();
                        i += esc.len_utf8();
                        lit.push('\\');
                        lit.push(esc);
                    } else if ch == '"' {
                        break;
                    } else {
                        lit.push(ch);
                    }
                }
                out.push((start_line, lit));
                continue;
            }
            let ch = code[i..].chars().next().unwrap();
            i += ch.len_utf8();
        }
        out
    }

    /// Parse `t!("key", arg1 = expr1, arg2 = expr2)` invocations from comment-stripped source.
    fn extract_t_calls(code: &str) -> Vec<(usize, String, BTreeSet<String>)> {
        let mut out = Vec::new();
        let bytes = code.as_bytes();
        let mut i = 0usize;
        let mut line = 1usize;
        while i < bytes.len() {
            if bytes[i] == b'\n' {
                line += 1;
                i += 1;
                continue;
            }
            // Skip string literals so we never match `t!("...")` inside another string.
            if bytes[i] == b'"' {
                i += 1;
                while i < bytes.len() {
                    let ch = code[i..].chars().next().unwrap();
                    i += ch.len_utf8();
                    if ch == '\n' {
                        line += 1;
                    }
                    if ch == '\\' && i < bytes.len() {
                        let esc = code[i..].chars().next().unwrap();
                        i += esc.len_utf8();
                    } else if ch == '"' {
                        break;
                    }
                }
                continue;
            }
            // Match `t!(` when not preceded by an identifier character.
            let prev_is_ident = i > 0
                && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            if !prev_is_ident && code[i..].starts_with("t!(") {
                let start_line = line;
                let mut j = i + 3;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    if bytes[j] == b'\n' {
                        line += 1;
                    }
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'"' {
                    j += 1;
                    let key_start = j;
                    while j < bytes.len() && bytes[j] != b'"' {
                        j += 1;
                    }
                    let key = code[key_start..j].to_string();
                    if j < bytes.len() {
                        j += 1;
                    }
                    let mut depth = 1usize;
                    let mut args = BTreeSet::new();
                    let mut segment = String::new();
                    let mut in_str = false;
                    while j < bytes.len() && depth > 0 {
                        let ch = code[j..].chars().next().unwrap();
                        j += ch.len_utf8();
                        if ch == '\n' {
                            line += 1;
                        }
                        if in_str {
                            if ch == '\\' && j < bytes.len() {
                                let esc = code[j..].chars().next().unwrap();
                                j += esc.len_utf8();
                                segment.push(ch);
                                segment.push(esc);
                            } else {
                                if ch == '"' {
                                    in_str = false;
                                }
                                segment.push(ch);
                            }
                            continue;
                        }
                        match ch {
                            '"' => {
                                in_str = true;
                                segment.push(ch);
                            }
                            '(' | '[' | '{' => {
                                depth += 1;
                                segment.push(ch);
                            }
                            ')' => {
                                depth -= 1;
                                if depth == 0 {
                                    if let Some(name) = parse_arg_name(&segment) {
                                        args.insert(name);
                                    }
                                } else {
                                    segment.push(ch);
                                }
                            }
                            ']' | '}' => {
                                depth = depth.saturating_sub(1);
                                segment.push(ch);
                            }
                            ',' if depth == 1 => {
                                if let Some(name) = parse_arg_name(&segment) {
                                    args.insert(name);
                                }
                                segment.clear();
                            }
                            _ => segment.push(ch),
                        }
                    }
                    out.push((start_line, key, args));
                    i = j;
                    continue;
                }
            }
            let ch = code[i..].chars().next().unwrap();
            i += ch.len_utf8();
        }
        out
    }

    fn parse_arg_name(segment: &str) -> Option<String> {
        let s = segment.trim();
        let (lhs, rhs) = s.split_once('=')?;
        if rhs.starts_with('=') {
            return None;
        }
        let name = lhs.trim();
        if !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            Some(name.to_string())
        } else {
            None
        }
    }

    #[test]
    fn locale_files_have_exact_key_and_placeholder_parity() {
        let zh = parse_simple_yaml(include_str!("../locales/zh-CN.yml"));
        let en = parse_simple_yaml(include_str!("../locales/en.yml"));
        let zh_keys: BTreeSet<_> = zh.keys().cloned().collect();
        let en_keys: BTreeSet<_> = en.keys().cloned().collect();

        let only_zh: Vec<_> = zh_keys.difference(&en_keys).collect();
        let only_en: Vec<_> = en_keys.difference(&zh_keys).collect();
        assert!(
            only_zh.is_empty() && only_en.is_empty(),
            "locale key mismatch:\n  only in zh-CN: {only_zh:?}\n  only in en: {only_en:?}"
        );

        for (k, zv) in &zh {
            let ev = &en[k];
            assert!(!zv.trim().is_empty(), "empty zh-CN value for {k}");
            assert!(!ev.trim().is_empty(), "empty en value for {k}");
            assert_eq!(
                extract_placeholders(zv),
                extract_placeholders(ev),
                "placeholder mismatch for key {k}:\n  zh-CN: {zv}\n  en: {ev}"
            );
            if ev != "简体中文" {
                assert!(!contains_cjk(ev), "stray CJK in en.yml key {k}: {ev}");
            }
        }
    }

    #[test]
    fn all_t_macro_keys_exist_and_match_placeholders() {
        let zh = parse_simple_yaml(include_str!("../locales/zh-CN.yml"));
        let en = parse_simple_yaml(include_str!("../locales/en.yml"));
        let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        collect_rs_files(&src_dir, &mut files);

        let mut errors = Vec::new();
        for file in files {
            if file.file_name().and_then(|n| n.to_str()) == Some("i18n.rs") {
                continue;
            }
            let raw = fs::read_to_string(&file).unwrap();
            let code = prod_source_without_comments(&raw);
            let rel = file.strip_prefix(&src_dir).unwrap_or(&file);
            for (line, key, args) in extract_t_calls(&code) {
                let Some(zv) = zh.get(&key) else {
                    errors.push(format!("{}:{line}: missing key `{key}` in zh-CN.yml", rel.display()));
                    continue;
                };
                if !en.contains_key(&key) {
                    errors.push(format!("{}:{line}: missing key `{key}` in en.yml", rel.display()));
                    continue;
                }
                let required = extract_placeholders(zv);
                for req in &required {
                    if !args.contains(req) {
                        errors.push(format!(
                            "{}:{line}: key `{key}` requires placeholder `{req}` (passed: {args:?})",
                            rel.display()
                        ));
                    }
                }
            }
        }
        assert!(
            errors.is_empty(),
            "t!() key/placeholder errors:\n{}",
            errors.join("\n")
        );
    }

    #[test]
    fn no_untranslated_cjk_literals_in_gui_ui() {
        let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        collect_rs_files(&src_dir, &mut files);

        let mut leaks = Vec::new();
        for file in files {
            let fname = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if matches!(fname, "demo.rs" | "i18n.rs") {
                continue;
            }
            let raw = fs::read_to_string(&file).unwrap();
            let code = prod_source_without_comments(&raw);
            let rel = file.strip_prefix(&src_dir).unwrap_or(&file);
            for (line, lit) in extract_string_literals(&code) {
                if lit == "简体中文" {
                    continue;
                }
                if contains_cjk(&lit) {
                    leaks.push(format!("{}:{line}: \"{lit}\"", rel.display()));
                }
            }
        }
        assert!(
            leaks.is_empty(),
            "untranslated CJK literals found in memory-gui UI code ({}):\n{}",
            leaks.len(),
            leaks.join("\n")
        );
    }
}
