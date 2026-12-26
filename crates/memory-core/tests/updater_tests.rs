use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{atomic::AtomicBool, Arc};
use std::thread;

use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use memory_core::{
    check_for_update_from_candidates, check_for_update_from_url, download_and_verify_update,
    is_newer_version, parse_sha256sums, select_release_asset_for_platform, MemoryHome,
    ReleaseAssetInfo, UpdateInfo,
};

fn spawn_mock_server(responses: Vec<(u16, String, Vec<u8>)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        for (status, content_type, body) in responses {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut req_buf = [0u8; 4096];
                let _ = stream.read(&mut req_buf);
                let reason = match status {
                    200 => "OK",
                    404 => "Not Found",
                    _ => "Error",
                };
                let head = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
                let _ = stream.flush();
            }
        }
    });
    format!("http://{addr}")
}

fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

#[test]
fn semver_comparison_handles_v_prefix_and_prerelease() {
    assert!(is_newer_version("0.1.0", "0.1.1"));
    assert!(is_newer_version("v0.1.0", "v0.2.0"));
    assert!(is_newer_version("0.1.0", "1.0.0"));
    assert!(is_newer_version("0.2.0-beta.1", "0.2.0"));
    assert!(is_newer_version("0.2.0-beta.1", "0.2.0-beta.2"));
    assert!(!is_newer_version("0.1.0", "0.1.0"));
    assert!(!is_newer_version("0.2.0", "0.1.9"));
    assert!(!is_newer_version("0.2.0", "0.2.0-rc.1"));
    assert!(!is_newer_version("invalid", "0.2.0"));
}

#[test]
fn asset_selection_picks_best_package_per_os_and_arch() {
    let assets = vec![
        ReleaseAssetInfo {
            name: "Memory-Recall-0.2.0-macos-arm64.dmg".into(),
            download_url: "https://example.com/arm.dmg".into(),
            size: 100,
        },
        ReleaseAssetInfo {
            name: "Memory-Recall-0.2.0-macos-arm64.tar.gz".into(),
            download_url: "https://example.com/arm.tar.gz".into(),
            size: 90,
        },
        ReleaseAssetInfo {
            name: "Memory-Recall-0.2.0-windows-x86_64-portable.zip".into(),
            download_url: "https://example.com/win.zip".into(),
            size: 110,
        },
        ReleaseAssetInfo {
            name: "Memory-Recall-0.2.0-windows-x86_64-setup.exe".into(),
            download_url: "https://example.com/win-setup.exe".into(),
            size: 120,
        },
        ReleaseAssetInfo {
            name: "Memory-Recall-0.2.0-linux-x86_64.deb".into(),
            download_url: "https://example.com/linux.deb".into(),
            size: 130,
        },
        ReleaseAssetInfo {
            name: "Memory-Recall-0.2.0-linux-x86_64.tar.gz".into(),
            download_url: "https://example.com/linux.tar.gz".into(),
            size: 125,
        },
    ];

    assert_eq!(
        select_release_asset_for_platform(&assets, "macos", "aarch64")
            .unwrap()
            .name,
        "Memory-Recall-0.2.0-macos-arm64.tar.gz"
    );
    assert_eq!(
        select_release_asset_for_platform(&assets, "windows", "x86_64")
            .unwrap()
            .name,
        "Memory-Recall-0.2.0-windows-x86_64-setup.exe"
    );
    assert_eq!(
        select_release_asset_for_platform(&assets, "linux", "x86_64")
            .unwrap()
            .name,
        "Memory-Recall-0.2.0-linux-x86_64.tar.gz"
    );
}

#[test]
fn parse_sha256sums_handles_plain_and_binary_marker() {
    let hash = "a".repeat(64);
    let text = format!(
        "{hash}  Memory-Recall-0.2.0-macos-arm64.tar.gz\n{hash} *./Memory-Recall-0.2.0-linux-x86_64.deb\n"
    );
    assert_eq!(
        parse_sha256sums(&text, "Memory-Recall-0.2.0-macos-arm64.tar.gz"),
        Some(hash.clone())
    );
    assert_eq!(
        parse_sha256sums(&text, "Memory-Recall-0.2.0-linux-x86_64.deb"),
        Some(hash)
    );
    assert_eq!(parse_sha256sums(&text, "missing.dmg"), None);
}

#[test]
fn check_for_update_handles_404_and_newer_release() {
    let url_404 = spawn_mock_server(vec![(404, "application/json".into(), b"{}".to_vec())]);
    let res_404 = check_for_update_from_url(&url_404, "0.1.0", "macos", "aarch64").unwrap();
    assert!(!res_404.has_update);
    assert!(res_404.latest.is_none());

    let payload = json!({
        "tag_name": "v0.2.0",
        "name": "Memory Recall v0.2.0",
        "body": "## What's New\n- Auto updater",
        "html_url": "https://github.com/Lan-zk/memory-recall/releases/tag/v0.2.0",
        "published_at": "2026-12-26T00:00:00Z",
        "assets": [
            {
                "name": "Memory-Recall-0.2.0-macos-arm64.tar.gz",
                "browser_download_url": "https://example.com/mac.tar.gz",
                "size": 12345
            },
            {
                "name": "SHA256SUMS.txt",
                "browser_download_url": "https://example.com/SHA256SUMS.txt",
                "size": 120
            }
        ]
    });
    let url_ok = spawn_mock_server(vec![(
        200,
        "application/json".into(),
        serde_json::to_vec(&payload).unwrap(),
    )]);
    let res_ok = check_for_update_from_url(&url_ok, "0.1.0", "macos", "aarch64").unwrap();
    assert!(res_ok.has_update);
    let info = res_ok.latest.unwrap();
    assert_eq!(info.version, "0.2.0");
    assert_eq!(
        info.asset.unwrap().name,
        "Memory-Recall-0.2.0-macos-arm64.tar.gz"
    );
    assert!(info.checksums_url.is_some());
}

#[test]
fn download_and_verify_update_checks_sha256_and_rejects_tamper() {
    let tmp = TempDir::new().unwrap();
    let home = MemoryHome::from_path(tmp.path().join("home"));
    home.ensure_dirs().unwrap();

    let payload = b"fake-tarball-bytes-for-testing-sha256".to_vec();
    let valid_sha = sha256_hex(&payload);
    let asset_name = "Memory-Recall-0.2.0-macos-arm64.tar.gz";

    // 1. Valid checksum succeeds
    let sums_ok = format!("{valid_sha}  {asset_name}\n").into_bytes();
    let base_ok = spawn_mock_server(vec![
        (200, "application/octet-stream".into(), payload.clone()),
        (200, "text/plain".into(), sums_ok),
    ]);
    let info_ok = UpdateInfo {
        version: "0.2.0".into(),
        tag_name: "v0.2.0".into(),
        title: "v0.2.0".into(),
        notes: String::new(),
        html_url: String::new(),
        published_at: String::new(),
        asset: Some(ReleaseAssetInfo {
            name: asset_name.into(),
            download_url: format!("{base_ok}/asset"),
            size: payload.len() as u64,
        }),
        checksums_url: Some(format!("{base_ok}/sums")),
        source_label: "GitHub".into(),
    };
    let mut saw_progress = false;
    let staged = download_and_verify_update(
        &home,
        &info_ok,
        Arc::new(AtomicBool::new(false)),
        |p| {
            if p.downloaded_bytes > 0 {
                saw_progress = true;
            }
        },
    )
    .unwrap();
    assert!(saw_progress);
    assert!(staged.sha256_verified);
    assert!(staged.file_path.exists());

    // 2. Bad checksum deletes file and returns Err
    let bad_sha = "0".repeat(64);
    let sums_bad = format!("{bad_sha}  {asset_name}\n").into_bytes();
    let base_bad = spawn_mock_server(vec![
        (200, "application/octet-stream".into(), payload.clone()),
        (200, "text/plain".into(), sums_bad),
    ]);
    let info_bad = UpdateInfo {
        asset: Some(ReleaseAssetInfo {
            name: asset_name.into(),
            download_url: format!("{base_bad}/asset"),
            size: payload.len() as u64,
        }),
        checksums_url: Some(format!("{base_bad}/sums")),
        ..info_ok
    };
    let err = download_and_verify_update(
        &home,
        &info_bad,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap_err();
    assert!(err.to_string().contains("SHA-256"));
}

#[test]
fn cnb_manifest_resolution_and_mirror_fallback() {
    let manifest = json!({
        "version": "0.2.0",
        "tag_name": "v0.2.0",
        "name": "Memory Recall v0.2.0",
        "body": "Mirror release notes",
        "published_at": "2026-12-26T00:00:00Z",
        "assets": [
            { "name": "Memory-Recall-0.2.0-macos-arm64.tar.gz", "size": 2048 },
            { "name": "SHA256SUMS.txt", "size": 128 }
        ]
    });
    let primary_500 = spawn_mock_server(vec![(500, "text/plain".into(), b"down".to_vec())]);
    let secondary_ok = spawn_mock_server(vec![(
        200,
        "application/json".into(),
        serde_json::to_vec(&manifest).unwrap(),
    )]);
    let cnb_base = "https://cnb.cool/waitforit-lan/memory-recall/-/releases";
    let res = check_for_update_from_candidates(
        &[
            (&primary_500, None, "GitHub"),
            (&secondary_ok, Some(cnb_base), "CNB 镜像"),
        ],
        "0.1.0",
        "macos",
        "aarch64",
    )
    .unwrap();
    assert!(res.has_update);
    let info = res.latest.unwrap();
    assert_eq!(info.source_label, "CNB 镜像");
    assert_eq!(
        info.html_url,
        "https://cnb.cool/waitforit-lan/memory-recall/-/releases/tag/v0.2.0"
    );
    assert_eq!(
        info.asset.unwrap().download_url,
        "https://cnb.cool/waitforit-lan/memory-recall/-/releases/download/v0.2.0/Memory-Recall-0.2.0-macos-arm64.tar.gz"
    );
    assert_eq!(
        info.checksums_url.as_deref(),
        Some("https://cnb.cool/waitforit-lan/memory-recall/-/releases/download/v0.2.0/SHA256SUMS.txt")
    );
}
