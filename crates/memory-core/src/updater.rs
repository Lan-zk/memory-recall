//! Pure-Rust GitHub Releases update checker, verified streaming downloader, and
//! safe detached installer/relauncher for macOS, Windows, and Linux.
//!
//! No Node runtime or external curl/wget required: uses `reqwest::blocking` (rustls)
//! and `sha2::Sha256` verification against `SHA256SUMS.txt` when published.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use reqwest::blocking::Client;
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, USER_AGENT};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::config::{MemoryHome, UpdateSource};
use crate::error::{MemoryError, Result};

/// Official GitHub repository slug polled for releases.
pub const UPDATE_GITHUB_REPO: &str = "Lan-zk/memory-recall";
/// Official CNB mirror repository slug polled for releases.
pub const UPDATE_CNB_REPO: &str = "waitforit-lan/memory-recall";
/// Compiled application/workspace version.
pub const CURRENT_APP_VERSION: &str = env!("CARGO_PKG_VERSION");

const CHECK_TIMEOUT_SECS: u64 = 15;
const DOWNLOAD_TIMEOUT_SECS: u64 = 300;
const PROGRESS_EMIT_BYTES: u64 = 128 * 1024;
const STREAM_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleaseAssetInfo {
    pub name: String,
    pub download_url: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub tag_name: String,
    pub title: String,
    pub notes: String,
    pub html_url: String,
    pub published_at: String,
    pub asset: Option<ReleaseAssetInfo>,
    pub checksums_url: Option<String>,
    #[serde(default)]
    pub source_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest: Option<UpdateInfo>,
    pub has_update: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateDownloadProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StagedUpdate {
    pub version: String,
    pub asset_name: String,
    pub file_path: PathBuf,
    pub sha256_verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateApplyOutcome {
    pub should_quit: bool,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedSemver {
    major: u64,
    minor: u64,
    patch: u64,
    prerelease: Option<String>,
}

fn parse_semver(raw: &str) -> Option<ParsedSemver> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let no_build = stripped.split('+').next().unwrap_or(stripped).trim();
    if no_build.is_empty() {
        return None;
    }
    let (core, prerelease) = match no_build.split_once('-') {
        Some((c, pre)) => (c, Some(pre.trim().to_string()).filter(|s| !s.is_empty())),
        None => (no_build, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(ParsedSemver {
        major,
        minor,
        patch,
        prerelease,
    })
}

fn compare_prerelease(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ia = a.split('.');
    let mut ib = b.split('.');
    loop {
        match (ia.next(), ib.next()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(pa), Some(pb)) => {
                let ord = match (pa.parse::<u64>(), pb.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => na.cmp(&nb),
                    (Ok(_), Err(_)) => std::cmp::Ordering::Less,
                    (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
                    (Err(_), Err(_)) => pa.cmp(pb),
                };
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

/// Returns `true` if `latest` is strictly newer than `current`.
/// Stable releases outrank prereleases of the same `major.minor.patch`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let (Some(cur), Some(lat)) = (parse_semver(current), parse_semver(latest)) else {
        return false;
    };
    match (cur.major, cur.minor, cur.patch).cmp(&(lat.major, lat.minor, lat.patch)) {
        std::cmp::Ordering::Less => true,
        std::cmp::Ordering::Greater => false,
        std::cmp::Ordering::Equal => match (&cur.prerelease, &lat.prerelease) {
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (None, None) => false,
            (Some(a), Some(b)) => compare_prerelease(a, b) == std::cmp::Ordering::Less,
        },
    }
}

/// Select the preferred downloadable release asset for the given OS and CPU architecture.
pub fn select_release_asset_for_platform(
    assets: &[ReleaseAssetInfo],
    os: &str,
    arch: &str,
) -> Option<ReleaseAssetInfo> {
    let norm_os = os.trim().to_ascii_lowercase();
    let norm_arch = match arch.trim().to_ascii_lowercase().as_str() {
        "aarch64" | "arm64" => "arm64",
        "x86_64" | "amd64" => "x86_64",
        other => return assets.iter().find(|a| a.name.to_ascii_lowercase().contains(other)).cloned(),
    };

    let patterns: Vec<String> = match norm_os.as_str() {
        "macos" | "darwin" => vec![
            format!("macos-{norm_arch}.tar.gz"),
            format!("macos-{norm_arch}.dmg"),
        ],
        "windows" => vec![
            format!("windows-{norm_arch}-setup.exe"),
            format!("windows-{norm_arch}-portable.zip"),
            "windows-x86_64-setup.exe".to_string(),
            "windows-x86_64-portable.zip".to_string(),
        ],
        "linux" => vec![
            format!("linux-{norm_arch}.tar.gz"),
            format!("linux-{norm_arch}.deb"),
            "linux-x86_64.tar.gz".to_string(),
            "linux-x86_64.deb".to_string(),
        ],
        _ => Vec::new(),
    };

    for suffix in patterns {
        if let Some(found) = assets
            .iter()
            .find(|a| a.name.to_ascii_lowercase().ends_with(&suffix))
        {
            return Some(found.clone());
        }
    }
    None
}

/// Parse a standard `SHA256SUMS.txt` body and return the expected lowercase hex digest for `asset_name`.
pub fn parse_sha256sums(raw: &str, asset_name: &str) -> Option<String> {
    let target = asset_name.trim();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name_raw) = parts.next() else {
            continue;
        };
        let name = name_raw.trim_start_matches('*').trim_start_matches("./");
        if name == target && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn build_http_client(timeout_secs: u64) -> Result<Client> {
    let mut headers = HeaderMap::new();
    let ua = format!("memory-recall/{CURRENT_APP_VERSION}");
    if let Ok(v) = HeaderValue::from_str(&ua) {
        headers.insert(USER_AGENT, v);
    }
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/vnd.github+json"),
    );
    Client::builder()
        .default_headers(headers)
        .connect_timeout(Duration::from_secs(timeout_secs.min(15)))
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| MemoryError::Other(format!("failed building update HTTP client: {e}")))
}

fn parse_release_payload(
    val: &Value,
    current_version: &str,
    os: &str,
    arch: &str,
    download_base_override: Option<&str>,
    source_label: &str,
) -> Result<UpdateCheckResult> {
    let raw_tag = val
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let raw_ver = val
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let tag_name = if !raw_tag.is_empty() {
        raw_tag.to_string()
    } else if !raw_ver.is_empty() {
        format!("v{}", raw_ver.trim_start_matches(['v', 'V']))
    } else {
        String::new()
    };
    let version = if !raw_ver.is_empty() {
        raw_ver.trim_start_matches(['v', 'V']).trim().to_string()
    } else {
        tag_name
            .strip_prefix('v')
            .or_else(|| tag_name.strip_prefix('V'))
            .unwrap_or(&tag_name)
            .trim()
            .to_string()
    };
    if version.is_empty() {
        return Ok(UpdateCheckResult {
            current_version: current_version.to_string(),
            latest: None,
            has_update: false,
        });
    }

    let base_trimmed = download_base_override.map(|b| b.trim_end_matches('/'));
    let title = val
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&tag_name)
        .to_string();
    let notes = val
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let html_url = val
        .get("html_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| base_trimmed.map(|b| format!("{b}/tag/{tag_name}")))
        .unwrap_or_default();
    let published_at = val
        .get("published_at")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut assets = Vec::new();
    let mut checksums_url = None;
    if let Some(arr) = val.get("assets").and_then(Value::as_array) {
        for a in arr {
            let name = a
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let raw_dl = a
                .get("browser_download_url")
                .or_else(|| a.get("url"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let download_url = if !raw_dl.is_empty() {
                raw_dl.to_string()
            } else if let Some(b) = base_trimmed {
                format!("{b}/download/{tag_name}/{name}")
            } else {
                String::new()
            };
            let size = a.get("size").and_then(Value::as_u64).unwrap_or(0);
            if name.is_empty() || download_url.is_empty() {
                continue;
            }
            if name.eq_ignore_ascii_case("SHA256SUMS.txt") {
                checksums_url = Some(download_url.clone());
            }
            assets.push(ReleaseAssetInfo {
                name,
                download_url,
                size,
            });
        }
    }

    let asset = select_release_asset_for_platform(&assets, os, arch);
    let has_update = is_newer_version(current_version, &version);

    Ok(UpdateCheckResult {
        current_version: current_version.to_string(),
        latest: Some(UpdateInfo {
            version,
            tag_name,
            title,
            notes,
            html_url,
            published_at,
            asset,
            checksums_url,
            source_label: source_label.to_string(),
        }),
        has_update,
    })
}

/// Poll an arbitrary GitHub Releases `/releases/latest` endpoint URL (used by both production and tests).
pub fn check_for_update_from_url(
    api_url: &str,
    current_version: &str,
    os: &str,
    arch: &str,
) -> Result<UpdateCheckResult> {
    check_for_update_from_candidates(
        &[(api_url, None, "GitHub")],
        current_version,
        os,
        arch,
    )
}

/// Try a prioritized list of release manifest/API endpoints: `(url, download_base_override, source_label)`.
/// Falls through on 404 or transient HTTP/network failures so mirrors remain resilient.
pub fn check_for_update_from_candidates(
    candidates: &[(&str, Option<&str>, &str)],
    current_version: &str,
    os: &str,
    arch: &str,
) -> Result<UpdateCheckResult> {
    let client = build_http_client(CHECK_TIMEOUT_SECS)?;
    let mut saw_404 = false;
    let mut errors = Vec::new();

    for &(url, download_base, label) in candidates {
        let resp = match client.get(url).send() {
            Ok(r) => r,
            Err(e) => {
                errors.push(format!("{label}: {e}"));
                continue;
            }
        };
        let status = resp.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            saw_404 = true;
            continue;
        }
        if !status.is_success() {
            errors.push(format!("{label}: HTTP {}", status.as_u16()));
            continue;
        }
        let body = match resp.text() {
            Ok(t) => t,
            Err(e) => {
                errors.push(
                    rust_i18n::t!(
                        "updater.read_response_failed",
                        locale = crate::i18n::core_locale_code(),
                        label = label,
                        error = e.to_string()
                    )
                    .into_owned(),
                );
                continue;
            }
        };
        let val: Value = match serde_json::from_str(&body) {
            Ok(v) => v,
            Err(e) => {
                errors.push(
                    rust_i18n::t!(
                        "updater.parse_response_failed",
                        locale = crate::i18n::core_locale_code(),
                        label = label,
                        error = e.to_string()
                    )
                    .into_owned(),
                );
                continue;
            }
        };
        match parse_release_payload(&val, current_version, os, arch, download_base, label) {
            Ok(res) if res.latest.is_some() => return Ok(res),
            Ok(_) => {
                saw_404 = true;
            }
            Err(e) => errors.push(format!("{label}: {e}")),
        }
    }

    if !errors.is_empty() && !saw_404 {
        let sep = if crate::i18n::current_app_locale().is_zh() {
            "；"
        } else {
            "; "
        };
        return Err(MemoryError::Other(
            rust_i18n::t!(
                "updater.check_failed",
                locale = crate::i18n::core_locale_code(),
                errors = errors.join(sep)
            )
            .into_owned(),
        ));
    }
    if saw_404 {
        return Ok(UpdateCheckResult {
            current_version: current_version.to_string(),
            latest: None,
            has_update: false,
        });
    }
    Err(MemoryError::Other(
        rust_i18n::t!(
            "updater.check_no_sources",
            locale = crate::i18n::core_locale_code()
        )
        .into_owned(),
    ))
}

/// Check releases using the selected source policy (`Auto`: CNB mirror first, then GitHub).
pub fn check_for_update_with_source(source: UpdateSource) -> Result<UpdateCheckResult> {
    let cnb_manifest = format!(
        "https://cnb.cool/{UPDATE_CNB_REPO}/-/releases/latest/download/latest.json"
    );
    let cnb_base = format!("https://cnb.cool/{UPDATE_CNB_REPO}/-/releases");
    let gh_manifest = format!(
        "https://github.com/{UPDATE_GITHUB_REPO}/releases/latest/download/latest.json"
    );
    let gh_base = format!("https://github.com/{UPDATE_GITHUB_REPO}/releases");
    let gh_api = format!("https://api.github.com/repos/{UPDATE_GITHUB_REPO}/releases/latest");

    let cnb_label = rust_i18n::t!(
        "updater.source_cnb",
        locale = crate::i18n::core_locale_code()
    );
    let candidates: Vec<(&str, Option<&str>, &str)> = match source {
        UpdateSource::Auto => vec![
            (&cnb_manifest, Some(&cnb_base), cnb_label.as_ref()),
            (&gh_manifest, Some(&gh_base), "GitHub"),
            (&gh_api, None, "GitHub"),
        ],
        UpdateSource::Cnb => vec![(&cnb_manifest, Some(&cnb_base), cnb_label.as_ref())],
        UpdateSource::Github => vec![
            (&gh_manifest, Some(&gh_base), "GitHub"),
            (&gh_api, None, "GitHub"),
        ],
    };

    check_for_update_from_candidates(
        &candidates,
        CURRENT_APP_VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

/// Check releases using the default `UpdateSource::Auto` (CNB first, GitHub fallback).
pub fn check_for_update() -> Result<UpdateCheckResult> {
    check_for_update_with_source(UpdateSource::Auto)
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn sanitize_path_segment(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect()
}

/// Stream the selected platform asset to `<home>/updates/<version>/`, verify SHA-256 against
/// `SHA256SUMS.txt` when present, and return the staged local file descriptor.
pub fn download_and_verify_update<F>(
    home: &MemoryHome,
    info: &UpdateInfo,
    cancel: Arc<AtomicBool>,
    mut on_progress: F,
) -> Result<StagedUpdate>
where
    F: FnMut(UpdateDownloadProgress),
{
    let loc = crate::i18n::core_locale_code();
    let Some(asset) = info.asset.as_ref() else {
        return Err(MemoryError::InvalidInput(
            rust_i18n::t!("updater.no_platform_asset", locale = loc).into_owned(),
        ));
    };

    let safe_ver = sanitize_path_segment(&info.version);
    let safe_name = sanitize_path_segment(&asset.name);
    if safe_ver.is_empty() || safe_name.is_empty() {
        return Err(MemoryError::InvalidInput(
            rust_i18n::t!("updater.invalid_asset_name", locale = loc).into_owned(),
        ));
    }

    let update_dir = home.root().join("updates").join(&safe_ver);
    fs::create_dir_all(&update_dir)?;
    let part_path = update_dir.join(format!("{safe_name}.part"));
    let final_path = update_dir.join(&safe_name);
    let _ = fs::remove_file(&part_path);

    let client = build_http_client(DOWNLOAD_TIMEOUT_SECS)?;
    let mut resp = client
        .get(&asset.download_url)
        .send()
        .map_err(|e| {
            MemoryError::Other(
                rust_i18n::t!("updater.download_failed", locale = loc, error = e.to_string())
                    .into_owned(),
            )
        })?;
    if !resp.status().is_success() {
        return Err(MemoryError::Other(
            rust_i18n::t!(
                "updater.download_http_failed",
                locale = loc,
                status = resp.status().as_u16()
            )
            .into_owned(),
        ));
    }
    let total_bytes = resp.content_length().unwrap_or(asset.size);

    let mut file = File::create(&part_path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; STREAM_CHUNK_BYTES];
    let mut downloaded = 0u64;
    let mut last_emitted = 0u64;

    loop {
        if cancel.load(Ordering::Relaxed) {
            drop(file);
            let _ = fs::remove_file(&part_path);
            return Err(MemoryError::Other(
                rust_i18n::t!("updater.download_cancelled", locale = loc).into_owned(),
            ));
        }
        let n = resp.read(&mut buf).map_err(|e| {
            let _ = fs::remove_file(&part_path);
            MemoryError::Other(
                rust_i18n::t!(
                    "updater.read_download_failed",
                    locale = loc,
                    error = e.to_string()
                )
                .into_owned(),
            )
        })?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
        downloaded += n as u64;
        if downloaded - last_emitted >= PROGRESS_EMIT_BYTES || downloaded == total_bytes {
            last_emitted = downloaded;
            on_progress(UpdateDownloadProgress {
                downloaded_bytes: downloaded,
                total_bytes,
            });
        }
    }
    file.flush()?;
    drop(file);

    on_progress(UpdateDownloadProgress {
        downloaded_bytes: downloaded,
        total_bytes: total_bytes.max(downloaded),
    });

    let actual_sha = bytes_to_hex(&hasher.finalize());
    let mut sha256_verified = false;
    if let Some(ref sums_url) = info.checksums_url {
        let sums_resp = client
            .get(sums_url)
            .send()
            .map_err(|e| {
                let _ = fs::remove_file(&part_path);
                MemoryError::Other(
                    rust_i18n::t!(
                        "updater.download_checksums_failed",
                        locale = loc,
                        error = e.to_string()
                    )
                    .into_owned(),
                )
            })?;
        if !sums_resp.status().is_success() {
            let _ = fs::remove_file(&part_path);
            return Err(MemoryError::Other(
                rust_i18n::t!(
                    "updater.download_checksums_http_failed",
                    locale = loc,
                    status = sums_resp.status().as_u16()
                )
                .into_owned(),
            ));
        }
        let sums_text = sums_resp
            .text()
            .map_err(|e| {
                let _ = fs::remove_file(&part_path);
                MemoryError::Other(
                    rust_i18n::t!(
                        "updater.read_checksums_failed",
                        locale = loc,
                        error = e.to_string()
                    )
                    .into_owned(),
                )
            })?;
        if let Some(expected) = parse_sha256sums(&sums_text, &asset.name) {
            if expected != actual_sha {
                let _ = fs::remove_file(&part_path);
                return Err(MemoryError::Other(
                    rust_i18n::t!(
                        "updater.checksum_mismatch",
                        locale = loc,
                        expected = expected,
                        actual = actual_sha
                    )
                    .into_owned(),
                ));
            }
            sha256_verified = true;
        }
    }

    if final_path.exists() {
        let _ = fs::remove_file(&final_path);
    }
    fs::rename(&part_path, &final_path)?;

    Ok(StagedUpdate {
        version: info.version.clone(),
        asset_name: asset.name.clone(),
        file_path: final_path,
        sha256_verified,
    })
}

fn find_macos_app_bundle(exe_path: &Path) -> Option<PathBuf> {
    for anc in exe_path.ancestors() {
        if anc
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("app"))
        {
            return Some(anc.to_path_buf());
        }
    }
    None
}

#[cfg(unix)]
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Apply a staged update package for the current OS and schedule relaunch when supported.
pub fn apply_staged_update_and_relaunch(
    home: &MemoryHome,
    staged: &StagedUpdate,
) -> Result<UpdateApplyOutcome> {
    let loc = crate::i18n::core_locale_code();
    if !staged.file_path.exists() {
        return Err(MemoryError::NotFound(
            rust_i18n::t!(
                "updater.staged_missing",
                locale = loc,
                path = staged.file_path.display().to_string()
            )
            .into_owned(),
        ));
    }

    #[cfg(target_os = "macos")]
    {
        let exe = std::env::current_exe().map_err(|e| {
            MemoryError::Other(
                rust_i18n::t!("updater.locate_exe_failed", locale = loc, error = e.to_string())
                    .into_owned(),
            )
        })?;
        if let Some(app_bundle) = find_macos_app_bundle(&exe) {
            if staged.asset_name.ends_with(".tar.gz") {
                let extract_dir = home
                    .root()
                    .join("updates")
                    .join(sanitize_path_segment(&staged.version))
                    .join("extract");
                let _ = fs::remove_dir_all(&extract_dir);
                fs::create_dir_all(&extract_dir)?;

                let status = Command::new("tar")
                    .arg("-xzf")
                    .arg(&staged.file_path)
                    .arg("-C")
                    .arg(&extract_dir)
                    .status()
                    .map_err(|e| {
                        MemoryError::Other(
                            rust_i18n::t!(
                                "updater.extract_failed_err",
                                locale = loc,
                                error = e.to_string()
                            )
                            .into_owned(),
                        )
                    })?;
                if !status.success() {
                    return Err(MemoryError::Other(
                        rust_i18n::t!("updater.extract_failed", locale = loc).into_owned(),
                    ));
                }

                let new_app = extract_dir.join("Memory Recall.app");
                if !new_app.join("Contents/MacOS/memory-recall-app").is_file() {
                    return Err(MemoryError::Other(
                        rust_i18n::t!("updater.invalid_app_bundle", locale = loc).into_owned(),
                    ));
                }

                let script_path = home.root().join("updates").join("apply-update.sh");
                let pid = std::process::id();
                let bak_app = app_bundle.with_extension("app.bak");
                let script = format!(
                    "#!/bin/sh\nset -e\nPID={pid}\ni=0\nwhile kill -0 \"$PID\" 2>/dev/null && [ $i -lt 60 ]; do sleep 0.25; i=$((i+1)); done\nrm -rf {bak}\nif [ -d {dst} ]; then mv {dst} {bak}; fi\nditto {src} {dst}\nxattr -cr {dst} 2>/dev/null || true\nopen {dst}\nrm -rf {bak}\n",
                    pid = pid,
                    bak = shell_quote(&bak_app.to_string_lossy()),
                    dst = shell_quote(&app_bundle.to_string_lossy()),
                    src = shell_quote(&new_app.to_string_lossy()),
                );
                fs::write(&script_path, script.as_bytes())?;
                Command::new("sh")
                    .arg(&script_path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|e| {
                        MemoryError::Other(
                            rust_i18n::t!(
                                "updater.launch_script_failed",
                                locale = loc,
                                error = e.to_string()
                            )
                            .into_owned(),
                        )
                    })?;

                return Ok(UpdateApplyOutcome {
                    should_quit: true,
                    message: rust_i18n::t!(
                        "updater.installing_relaunch",
                        locale = loc,
                        version = staged.version
                    )
                    .into_owned(),
                });
            }
        }
        let _ = Command::new("open").arg(&staged.file_path).spawn();
        return Ok(UpdateApplyOutcome {
            should_quit: false,
            message: rust_i18n::t!("updater.opened_dmg", locale = loc, name = staged.asset_name)
                .into_owned(),
        });
    }

    #[cfg(target_os = "windows")]
    {
        if staged
            .asset_name
            .to_ascii_lowercase()
            .ends_with("-setup.exe")
        {
            // Silent unattended install: /S skips every NSIS wizard page, and
            // /MRPID=<pid> lets the installer wait for this process to exit before
            // overwriting binaries, then relaunch the app (see installer.nsi).
            let mut cmd = Command::new(&staged.file_path);
            cmd.arg("/S")
                .arg(format!("/MRPID={}", std::process::id()))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            crate::config::configure_background_command(&mut cmd);
            cmd.spawn().map_err(|e| {
                MemoryError::Other(
                    rust_i18n::t!(
                        "updater.launch_installer_failed",
                        locale = loc,
                        error = e.to_string()
                    )
                    .into_owned(),
                )
            })?;
            return Ok(UpdateApplyOutcome {
                should_quit: true,
                message: rust_i18n::t!(
                    "updater.installing_relaunch",
                    locale = loc,
                    version = staged.version
                )
                .into_owned(),
            });
        }
        let parent = staged
            .file_path
            .parent()
            .unwrap_or(staged.file_path.as_path());
        let _ = Command::new("explorer.exe").arg(parent).spawn();
        return Ok(UpdateApplyOutcome {
            should_quit: false,
            message: rust_i18n::t!(
                "updater.opened_win_dir",
                locale = loc,
                name = staged.asset_name
            )
            .into_owned(),
        });
    }

    #[cfg(target_os = "linux")]
    {
        let exe = std::env::current_exe().map_err(|e| {
            MemoryError::Other(
                rust_i18n::t!("updater.locate_exe_failed", locale = loc, error = e.to_string())
                    .into_owned(),
            )
        })?;
        let exe_dir = exe.parent().map(Path::to_path_buf);
        let dir_writable = exe_dir
            .as_ref()
            .and_then(|d| fs::metadata(d).ok())
            .is_some_and(|m| !m.permissions().readonly());
        if staged.asset_name.ends_with(".tar.gz") && dir_writable {
            if let Some(dir) = exe_dir {
                let extract_dir = home
                    .root()
                    .join("updates")
                    .join(sanitize_path_segment(&staged.version))
                    .join("extract");
                let _ = fs::remove_dir_all(&extract_dir);
                fs::create_dir_all(&extract_dir)?;
                let status = Command::new("tar")
                    .arg("-xzf")
                    .arg(&staged.file_path)
                    .arg("-C")
                    .arg(&extract_dir)
                    .status()
                    .map_err(|e| {
                        MemoryError::Other(
                            rust_i18n::t!(
                                "updater.extract_failed_err",
                                locale = loc,
                                error = e.to_string()
                            )
                            .into_owned(),
                        )
                    })?;
                if status.success() {
                    let new_gui = extract_dir.join("Memory Recall/memory-recall-app");
                    let new_cli = extract_dir.join("Memory Recall/mrecall");
                    if new_gui.is_file() {
                        let script_path = home.root().join("updates").join("apply-update.sh");
                        let pid = std::process::id();
                        let dst_gui = dir.join("memory-recall-app");
                        let dst_cli = dir.join("mrecall");
                        let cli_line = if new_cli.is_file() {
                            format!(
                                "cp -f {} {}\nchmod +x {}\n",
                                shell_quote(&new_cli.to_string_lossy()),
                                shell_quote(&dst_cli.to_string_lossy()),
                                shell_quote(&dst_cli.to_string_lossy())
                            )
                        } else {
                            String::new()
                        };
                        let script = format!(
                            "#!/bin/sh\nset -e\nPID={pid}\ni=0\nwhile kill -0 \"$PID\" 2>/dev/null && [ $i -lt 60 ]; do sleep 0.25; i=$((i+1)); done\ncp -f {src_gui} {dst_gui}\nchmod +x {dst_gui}\n{cli_line}nohup {dst_gui} >/dev/null 2>&1 &\n",
                            pid = pid,
                            src_gui = shell_quote(&new_gui.to_string_lossy()),
                            dst_gui = shell_quote(&dst_gui.to_string_lossy()),
                            cli_line = cli_line,
                        );
                        fs::write(&script_path, script.as_bytes())?;
                        Command::new("sh")
                            .arg(&script_path)
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .spawn()
                            .map_err(|e| {
                                MemoryError::Other(
                                    rust_i18n::t!(
                                        "updater.launch_script_failed",
                                        locale = loc,
                                        error = e.to_string()
                                    )
                                    .into_owned(),
                                )
                            })?;
                        return Ok(UpdateApplyOutcome {
                            should_quit: true,
                            message: rust_i18n::t!(
                                "updater.updating_relaunch_linux",
                                locale = loc,
                                version = staged.version
                            )
                            .into_owned(),
                        });
                    }
                }
            }
        }
        let target = staged
            .file_path
            .parent()
            .unwrap_or(staged.file_path.as_path());
        let _ = Command::new("xdg-open").arg(target).spawn();
        return Ok(UpdateApplyOutcome {
            should_quit: false,
            message: rust_i18n::t!(
                "updater.opened_linux_dir",
                locale = loc,
                name = staged.asset_name
            )
            .into_owned(),
        });
    }
}

/// Safely open an `https://` URL in the OS default browser.
pub fn open_url_in_browser(url: &str) -> Result<()> {
    let loc = crate::i18n::core_locale_code();
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        return Err(MemoryError::InvalidInput(
            rust_i18n::t!("updater.invalid_url_scheme", locale = loc).into_owned(),
        ));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(MemoryError::InvalidInput(
            rust_i18n::t!("updater.invalid_url_chars", locale = loc).into_owned(),
        ));
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(trimmed).spawn().map_err(|e| {
            MemoryError::Other(
                rust_i18n::t!(
                    "updater.open_browser_failed",
                    locale = loc,
                    error = e.to_string()
                )
                .into_owned(),
            )
        })?;
    }
    #[cfg(target_os = "windows")]
    {
        use crate::config::configure_background_command;
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "start", "", trimmed]);
        configure_background_command(&mut cmd);
        cmd.spawn().map_err(|e| {
            MemoryError::Other(
                rust_i18n::t!(
                    "updater.open_browser_failed",
                    locale = loc,
                    error = e.to_string()
                )
                .into_owned(),
            )
        })?;
    }
    #[cfg(target_os = "linux")]
    {
        Command::new("xdg-open").arg(trimmed).spawn().map_err(|e| {
            MemoryError::Other(
                rust_i18n::t!(
                    "updater.open_browser_failed",
                    locale = loc,
                    error = e.to_string()
                )
                .into_owned(),
            )
        })?;
    }
    Ok(())
}
