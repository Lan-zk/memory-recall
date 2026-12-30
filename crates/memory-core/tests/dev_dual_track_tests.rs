use std::fs;

use memory_core::{
    clone_home_for_dev, dev_home_override_path, ensure_stable_mrecall_link,
    has_prod_mrecall_backup, read_active_dev_home_override_with, restore_dev_agent_routing,
    stable_mrecall_binary_path, upsert_memory, write_dev_home_override, AppConfig,
    AutoOrganizeMode, DevAgentRoutingGuard, DevHomeOverride, MemoryDb, MemoryHome, MemoryInput,
    NewEvent, DEFAULT_DEV_HOME_DIR_NAME,
};
use tempfile::TempDir;

#[test]
fn resolve_precedence_and_dead_pid_auto_cleanup() {
    let tmp = TempDir::new().unwrap();
    let fake_user = tmp.path().join("user");
    let prod_home = MemoryHome::from_path(fake_user.join(".memory-recall"));
    let dev_override_dir = tmp.path().join("custom-dev");
    let explicit_env_dir = tmp.path().join("explicit-env");
    prod_home.ensure_dirs().unwrap();

    write_dev_home_override(
        &prod_home,
        &DevHomeOverride {
            home_dir: dev_override_dir.to_string_lossy().into_owned(),
            owner_pid: 4242,
            started_at: "2026-12-28T00:00:00Z".to_string(),
            source_bin: None,
        },
    )
    .unwrap();

    // 1. Explicit MEMORY_RECALL_HOME beats MEMORY_RECALL_DEV and .dev-home-override.
    let resolved = MemoryHome::resolve_from(
        Some(explicit_env_dir.to_str().unwrap()),
        Some("1"),
        Some(&fake_user),
        |_| true,
    )
    .unwrap();
    assert_eq!(resolved.root(), explicit_env_dir.as_path());

    // 2. MEMORY_RECALL_DEV=1 resolves to <user_home>/.memory-recall-dev.
    let resolved_dev =
        MemoryHome::resolve_from(None, Some("1"), Some(&fake_user), |_| true).unwrap();
    assert_eq!(
        resolved_dev.root(),
        fake_user.join(DEFAULT_DEV_HOME_DIR_NAME).as_path()
    );

    // 3. Live .dev-home-override redirects external processes to dev_override_dir.
    let resolved_override =
        MemoryHome::resolve_from(None, None, Some(&fake_user), |pid| pid == 4242).unwrap();
    assert_eq!(resolved_override.root(), dev_override_dir.as_path());
    assert!(dev_home_override_path(&prod_home).exists());

    // 4. Dead-PID .dev-home-override is ignored and removed automatically.
    let resolved_fallback =
        MemoryHome::resolve_from(None, None, Some(&fake_user), |_| false).unwrap();
    assert_eq!(resolved_fallback.root(), prod_home.root());
    assert!(!dev_home_override_path(&prod_home).exists());

    // 5. Self-pointing override is rejected on write and cleaned if placed on disk.
    let self_err = write_dev_home_override(
        &prod_home,
        &DevHomeOverride {
            home_dir: prod_home.root().to_string_lossy().into_owned(),
            owner_pid: std::process::id(),
            started_at: "2026-12-28T00:00:00Z".to_string(),
            source_bin: None,
        },
    );
    assert!(self_err.is_err());

    fs::write(
        dev_home_override_path(&prod_home),
        serde_json::json!({
            "home_dir": prod_home.root().to_string_lossy(),
            "owner_pid": std::process::id(),
            "started_at": "2026-12-28T00:00:00Z"
        })
        .to_string(),
    )
    .unwrap();
    assert!(read_active_dev_home_override_with(&prod_home, |_| true).is_none());
    assert!(!dev_home_override_path(&prod_home).exists());
}

#[test]
fn clone_home_for_dev_copies_sqlite_wal_cleanly_and_disables_auto_organize() {
    let tmp = TempDir::new().unwrap();
    let prod = MemoryHome::from_path(tmp.path().join("prod"));
    let dev = MemoryHome::from_path(tmp.path().join("dev"));
    prod.ensure_dirs().unwrap();

    // Open WAL-mode prod DB and keep it open while cloning.
    let prod_db = MemoryDb::open_home(&prod).unwrap();
    let (inserted, _) = prod_db
        .insert_events_batch(&[NewEvent {
            event_uid: "uid-clone-1".to_string(),
            source: "claude".to_string(),
            session_id: "sess-clone-1".to_string(),
            project: "guild".to_string(),
            project_path: "/tmp/guild".to_string(),
            title: "Clone Test".to_string(),
            role: "user".to_string(),
            content: "Keep prod untouched".to_string(),
            raw_tool_summary: String::new(),
            ts: "2026-12-28T00:00:00Z".to_string(),
            ts_epoch: 1_798_416_000,
            origin_path: "/tmp/guild.jsonl".to_string(),
            meta_json: "{}".to_string(),
        }])
        .unwrap();
    assert_eq!(inserted, 1);

    upsert_memory(
        &prod_db,
        &MemoryInput {
            id: None,
            scope: "project".to_string(),
            project: "guild".to_string(),
            tier: "l0".to_string(),
            kind: "brief".to_string(),
            title: "guild brief".to_string(),
            summary: String::new(),
            body: "Skills repo rules".to_string(),
            status: Some("active".to_string()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: None,
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap();

    let mut prod_cfg = AppConfig::default();
    prod_cfg.auto_organize.mode = AutoOrganizeMode::Auto;
    prod.save_config(&prod_cfg).unwrap();

    let self_clone_err = clone_home_for_dev(&prod, &prod, true);
    assert!(self_clone_err.is_err());

    let report = clone_home_for_dev(&prod, &dev, true).unwrap();
    assert!(report.db_cloned);
    assert!(report.config_cloned);
    assert!(report.auto_organize_disabled);

    // Production config stays unchanged.
    assert_eq!(
        prod.load_config().unwrap().auto_organize.mode,
        AutoOrganizeMode::Auto
    );
    // Cloned dev config disables auto_organize to avoid unexpected LLM calls.
    assert_eq!(
        dev.load_config().unwrap().auto_organize.mode,
        AutoOrganizeMode::Off
    );

    // Cloned dev DB opens cleanly and contains the live WAL data.
    let dev_db = MemoryDb::open_home(&dev).unwrap();
    assert_eq!(dev_db.overview_stats().unwrap().total_events, 1);
    assert_eq!(dev_db.overview_stats().unwrap().total_memories, 1);

    drop(prod_db);
}

#[test]
fn dev_agent_routing_guard_swaps_and_restores_on_drop_and_crash_recovery() {
    let tmp = TempDir::new().unwrap();
    let prod = MemoryHome::from_path(tmp.path().join("prod"));
    let dev = MemoryHome::from_path(tmp.path().join("dev"));
    prod.ensure_dirs().unwrap();
    dev.ensure_dirs().unwrap();

    let prod_v1 = tmp.path().join("mrecall-v1");
    let dev_v2 = tmp.path().join("mrecall-v2");
    fs::write(&prod_v1, b"prod-v1").unwrap();
    fs::write(&dev_v2, b"dev-v2").unwrap();

    let stable = ensure_stable_mrecall_link(&prod, &prod_v1).unwrap();
    assert_eq!(stable, stable_mrecall_binary_path(&prod));
    assert_eq!(fs::read(&stable).unwrap(), b"prod-v1");
    assert!(!has_prod_mrecall_backup(&prod));

    // Normal RAII lifecycle: drop restores override, binary, and cleans backup.
    {
        let _guard =
            DevAgentRoutingGuard::activate(prod.clone(), &dev, Some(&dev_v2), std::process::id())
                .unwrap();
        assert!(dev_home_override_path(&prod).exists());
        assert!(has_prod_mrecall_backup(&prod));
        assert_eq!(fs::read(&stable).unwrap(), b"dev-v2");
    }
    assert!(!dev_home_override_path(&prod).exists());
    assert!(!has_prod_mrecall_backup(&prod));
    assert_eq!(fs::read(&stable).unwrap(), b"prod-v1");

    // Simulated crash: forget guard, then recover via explicit restore_dev_agent_routing(None).
    let leaked =
        DevAgentRoutingGuard::activate(prod.clone(), &dev, Some(&dev_v2), std::process::id())
            .unwrap();
    assert_eq!(fs::read(&stable).unwrap(), b"dev-v2");
    assert!(has_prod_mrecall_backup(&prod));
    std::mem::forget(leaked);

    let report = restore_dev_agent_routing(&prod, None).unwrap();
    assert!(report.override_cleared);
    assert!(report.binary_restored);
    assert!(!dev_home_override_path(&prod).exists());
    assert!(!has_prod_mrecall_backup(&prod));
    assert_eq!(fs::read(&stable).unwrap(), b"prod-v1");
}
