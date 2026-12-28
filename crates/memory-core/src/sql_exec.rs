use std::path::Path;
use std::time::{Duration, Instant};

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};

use crate::error::{MemoryError, Result};
use crate::models::{ColumnSchema, SqlQueryResult, TableSchema};
use crate::text::truncate_chars;

pub const DEFAULT_ROW_LIMIT: usize = 200;
pub const MAX_ROW_LIMIT: usize = 1000;
pub const DEFAULT_TIMEOUT_SECS: u64 = 5;

const FORBIDDEN_KEYWORDS: &[&str] = &[
    "ATTACH",
    "DETACH",
    "INSERT",
    "UPDATE",
    "DELETE",
    "REPLACE",
    "DROP",
    "ALTER",
    "CREATE",
    "VACUUM",
    "REINDEX",
    "ANALYZE",
    "BEGIN",
    "COMMIT",
    "ROLLBACK",
    "SAVEPOINT",
    "RELEASE",
    "PRAGMA",
];

/// Execute a read-only SQL query against `db_path` using a dedicated `SQLITE_OPEN_READ_ONLY`
/// connection with `PRAGMA query_only = ON`, `stmt.readonly()`, keyword/multi-statement guards,
/// a 5s progress-handler timeout, and strict row capping (default 200, max 1000).
pub fn execute_readonly_sql(
    db_path: &Path,
    raw_sql: &str,
    row_limit: Option<usize>,
    timeout: Option<Duration>,
) -> Result<SqlQueryResult> {
    let cleaned = validate_readonly_sql(raw_sql)?;
    let limit = row_limit.unwrap_or(DEFAULT_ROW_LIMIT).clamp(1, MAX_ROW_LIMIT);
    let max_duration = timeout.unwrap_or(Duration::from_secs(DEFAULT_TIMEOUT_SECS));

    let mut conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.execute_batch("PRAGMA query_only = ON; PRAGMA busy_timeout = 5000;")?;

    let start = Instant::now();
    conn.progress_handler(
        1000,
        Some(move || start.elapsed() > max_duration),
    )?;

    let mut stmt = conn.prepare(&cleaned)?;
    if !stmt.readonly() {
        return Err(MemoryError::QueryRejected(
            "statement is not read-only".into(),
        ));
    }

    let columns: Vec<String> = stmt.column_names().map(|s| s.to_string()).collect();
    let col_count = columns.len();
    let mut rows_out: Vec<Vec<String>> = Vec::new();
    let mut truncated = false;

    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        if rows_out.len() >= limit {
            truncated = true;
            break;
        }
        let mut vals = Vec::with_capacity(col_count);
        for i in 0..col_count {
            let v = match row.get_ref(i)? {
                ValueRef::Null => "NULL".to_string(),
                ValueRef::Integer(n) => n.to_string(),
                ValueRef::Real(f) => format!("{f}"),
                ValueRef::Text(b) => truncate_chars(&String::from_utf8_lossy(b), 500),
                ValueRef::Blob(b) => format!("<blob {} bytes>", b.len()),
            };
            vals.push(v);
        }
        rows_out.push(vals);
    }

    let elapsed_ms = start.elapsed().as_millis() as u64;
    let row_count = rows_out.len();
    let warning = truncated.then(|| {
        format!(
            "Result truncated at {limit} rows (default cap: {DEFAULT_ROW_LIMIT}, max: {MAX_ROW_LIMIT}). Pass --limit / limit (up to {MAX_ROW_LIMIT}) or paginate with SQL LIMIT/OFFSET before treating results as complete."
        )
    });
    Ok(SqlQueryResult {
        columns,
        rows: rows_out,
        row_count,
        row_limit: limit,
        truncated,
        warning,
        elapsed_ms,
    })
}

/// Inspect tables and columns on a dedicated read-only connection.
pub fn describe_schema(db_path: &Path) -> Result<Vec<TableSchema>> {
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.execute_batch("PRAGMA query_only = ON; PRAGMA busy_timeout = 5000;")?;

    let mut stmt = conn.prepare(
        "SELECT name, type FROM sqlite_master
         WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%'
         ORDER BY type, name",
    )?;
    let entries: Vec<(String, String)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;

    let mut tables = Vec::with_capacity(entries.len());
    for (name, table_type) in entries {
        let escaped = name.replace('"', "\"\"");
        let mut col_stmt = conn.prepare(&format!("PRAGMA table_info(\"{escaped}\")"))?;
        let columns = col_stmt
            .query_map([], |row| {
                Ok(ColumnSchema {
                    cid: row.get(0)?,
                    name: row.get(1)?,
                    col_type: row.get(2)?,
                    not_null: row.get::<_, i64>(3)? != 0,
                    pk: row.get::<_, i64>(5)? != 0,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        tables.push(TableSchema {
            name,
            table_type,
            columns,
        });
    }
    Ok(tables)
}

/// Strip comments and string literals to safely enforce single-statement read-only SQL.
fn validate_readonly_sql(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(MemoryError::QueryRejected("SQL query is empty".into()));
    }

    let stripped = strip_comments_and_literals(trimmed);
    let parts: Vec<&str> = stripped.split(';').collect();
    let non_empty_after_first = parts.iter().skip(1).any(|p| !p.trim().is_empty());
    if non_empty_after_first {
        return Err(MemoryError::QueryRejected(
            "multi-statement SQL is not allowed".into(),
        ));
    }

    let tokens: Vec<String> = parts[0]
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_uppercase())
        .collect();

    let Some(first) = tokens.first() else {
        return Err(MemoryError::QueryRejected("SQL query is empty".into()));
    };
    if !matches!(first.as_str(), "SELECT" | "WITH" | "EXPLAIN") {
        return Err(MemoryError::QueryRejected(format!(
            "only SELECT/WITH/EXPLAIN queries are allowed, got {first}"
        )));
    }

    for tok in &tokens {
        if FORBIDDEN_KEYWORDS.contains(&tok.as_str()) {
            return Err(MemoryError::QueryRejected(format!(
                "forbidden SQL keyword: {tok}"
            )));
        }
    }

    Ok(trimmed.trim_end_matches(';').trim().to_string())
}

fn strip_comments_and_literals(sql: &str) -> String {
    let bytes = sql.as_bytes();
    let mut out = String::with_capacity(sql.len());
    let mut i = 0;
    while i < bytes.len() {
        // Line comment --
        if i + 1 < bytes.len() && bytes[i] == b'-' && bytes[i + 1] == b'-' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            out.push(' ');
            continue;
        }
        // Block comment /* ... */
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            out.push(' ');
            continue;
        }
        // Single-quoted string literal
        if bytes[i] == b'\'' {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\'' {
                    if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.push(' ');
            continue;
        }
        // Preserve ASCII chars directly; replace multibyte UTF-8 with space to avoid breaking scanning
        let ch = sql[i..].chars().next().unwrap();
        if ch.is_ascii() {
            out.push(ch);
        } else {
            out.push(' ');
        }
        i += ch.len_utf8();
    }
    out
}
