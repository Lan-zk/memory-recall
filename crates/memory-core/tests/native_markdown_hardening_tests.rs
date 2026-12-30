use std::fs;

use memory_core::{
    adopt_native_memory, estimate_tokens, get_memory, invalidate_memory, list_native_memories,
    sync_native_memories, sync_project_markdown, upsert_memory, write_l0, MemoryDb, MemoryInput,
    NativeMemoryRoots,
};
use tempfile::TempDir;

const EXPECTED_L0_GUARDRAIL: &str =
    "> 以下记忆为历史工作参考，可能随代码演进过期；如与当前仓库代码或 git 状态冲突，请以当前代码为准。";

#[test]
fn cursor_mdc_globs_and_always_apply_control_header_and_cold_adoption() {
    let tmp = TempDir::new().unwrap();
    let roots = NativeMemoryRoots::under_root(tmp.path().join("nm"));
    let rules_dir = &roots.cursor_rules_dir;
    fs::create_dir_all(rules_dir).unwrap();

    // 1. Scalar globs string (with brace pattern comma) + omitted alwaysApply -> false, cold
    fs::write(
        rules_dir.join("ts-components.mdc"),
        "---\ndescription: TS Components\nglobs: \"src/**/*.{ts,tsx}\"\n---\nUse strict props.\n",
    )
    .unwrap();

    // 2. Inline YAML flow list globs + explicit alwaysApply: true -> still conditional (non-empty globs), cold
    fs::write(
        rules_dir.join("rust-flow.mdc"),
        "---\nname: Rust Flow Globs\nglobs: [\"**/*.rs\", \"Cargo.toml\"]\nalwaysApply: true\n---\nKeep zero warnings.\n",
    )
    .unwrap();

    // 3. Block YAML list globs + explicit alwaysApply: false -> conditional, cold
    fs::write(
        rules_dir.join("sql-block.mdc"),
        "---\nname: SQL Block Globs\nglobs:\n  - \"*.sql\"\n  - \"migrations/*.rs\"\nalwaysApply: false\n---\nUse parameterized queries.\n",
    )
    .unwrap();

    // 4. .mdc with omitted alwaysApply and no globs -> defaults to false, cold
    fs::write(
        rules_dir.join("agent-req.mdc"),
        "---\ndescription: Agent Requested Rule\n---\nPrefer small diffs.\n",
    )
    .unwrap();

    // 5. .mdc with alwaysApply: true and empty globs -> unconditional, honors auto_load=true
    fs::write(
        rules_dir.join("always-on.mdc"),
        "---\nname: Always On MDC\nglobs: []\nalwaysApply: true\n---\nAlways run cargo test.\n",
    )
    .unwrap();

    // 6. Plain .md with omitted alwaysApply and no globs -> defaults to true, honors auto_load=true
    fs::write(
        rules_dir.join("plain-always.md"),
        "---\nname: Plain Always MD\n---\nFollow repo formatting.\n",
    )
    .unwrap();

    let db = MemoryDb::open_in_memory().unwrap();
    let stats = sync_native_memories(&db, &roots).unwrap();
    assert_eq!(stats.upserted, 6);

    let rules = list_native_memories(&db, Some("global"), None, Some("cursor"), false).unwrap();
    let by_title = |t: &str| rules.iter().find(|r| r.title == t).unwrap();

    let ts = by_title("TS Components");
    assert!(
        ts.body.starts_with("[适用范围: globs=src/**/*.{ts,tsx} | alwaysApply=false]\n"),
        "unexpected ts body: {}",
        ts.body
    );
    let ts_card = adopt_native_memory(&db, &ts.id, true).unwrap();
    assert!(!ts_card.auto_load);
    // Re-adopting with auto_load=true must stay false.
    let ts_card_again = adopt_native_memory(&db, &ts.id, true).unwrap();
    assert_eq!(ts_card.id, ts_card_again.id);
    assert!(!ts_card_again.auto_load);

    let rust = by_title("Rust Flow Globs");
    assert!(
        rust.body
            .starts_with("[适用范围: globs=**/*.rs, Cargo.toml | alwaysApply=true]\n"),
        "unexpected rust body: {}",
        rust.body
    );
    let rust_card = adopt_native_memory(&db, &rust.id, true).unwrap();
    assert!(!rust_card.auto_load);

    let sql = by_title("SQL Block Globs");
    assert!(
        sql.body
            .starts_with("[适用范围: globs=*.sql, migrations/*.rs | alwaysApply=false]\n"),
        "unexpected sql body: {}",
        sql.body
    );
    let sql_card = adopt_native_memory(&db, &sql.id, true).unwrap();
    assert!(!sql_card.auto_load);

    let agent_req = by_title("Agent Requested Rule");
    assert!(
        agent_req.body.starts_with("[适用范围: alwaysApply=false]\n"),
        "unexpected agent_req body: {}",
        agent_req.body
    );
    let agent_req_card = adopt_native_memory(&db, &agent_req.id, true).unwrap();
    assert!(!agent_req_card.auto_load);

    let always_on = by_title("Always On MDC");
    assert!(!always_on.body.starts_with("[适用范围:"));
    let always_on_card = adopt_native_memory(&db, &always_on.id, true).unwrap();
    assert!(always_on_card.auto_load);

    let plain_md = by_title("Plain Always MD");
    assert!(!plain_md.body.starts_with("[适用范围:"));
    let plain_md_card = adopt_native_memory(&db, &plain_md.id, true).unwrap();
    assert!(plain_md_card.auto_load);
}

#[test]
fn sync_native_memories_refreshes_unedited_adopted_cards_only() {
    let tmp = TempDir::new().unwrap();
    let roots = NativeMemoryRoots::under_root(tmp.path().join("nm"));
    let rules_dir = &roots.cursor_rules_dir;
    fs::create_dir_all(rules_dir).unwrap();

    let unedited_path = rules_dir.join("unedited.md");
    let edited_path = rules_dir.join("edited.md");
    let stale_path = rules_dir.join("stale.md");
    fs::write(&unedited_path, "---\nname: Rule One\n---\nInitial body one.\n").unwrap();
    fs::write(&edited_path, "---\nname: Rule Two\n---\nInitial body two.\n").unwrap();
    fs::write(&stale_path, "---\nname: Rule Three\n---\nInitial body three.\n").unwrap();

    let db = MemoryDb::open_in_memory().unwrap();
    sync_native_memories(&db, &roots).unwrap();
    let all = list_native_memories(&db, Some("global"), None, Some("cursor"), false).unwrap();
    let nm_one = all.iter().find(|r| r.title == "Rule One").unwrap().clone();
    let nm_two = all.iter().find(|r| r.title == "Rule Two").unwrap().clone();
    let nm_three = all.iter().find(|r| r.title == "Rule Three").unwrap().clone();

    let card_one = adopt_native_memory(&db, &nm_one.id, true).unwrap();
    let card_two = adopt_native_memory(&db, &nm_two.id, true).unwrap();
    let card_three = adopt_native_memory(&db, &nm_three.id, true).unwrap();

    // Manually edit card_two's body in L1; invalidate card_three.
    db.conn()
        .execute(
            "UPDATE memories SET body = 'User manual override.', updated_at = '2026-01-01T00:00:00Z' WHERE id = ?1",
            rusqlite::params![&card_two.id],
        )
        .unwrap();
    invalidate_memory(&db, &card_three.id).unwrap();

    // Force an older updated_at on card_one so refresh is unambiguously observable.
    db.conn()
        .execute(
            "UPDATE memories SET updated_at = '2026-01-01T00:00:00Z' WHERE id = ?1",
            rusqlite::params![&card_one.id],
        )
        .unwrap();

    // Update all three source files.
    fs::write(
        &unedited_path,
        "---\nname: Rule One Revised\n---\nUpdated body from source file.\n",
    )
    .unwrap();
    fs::write(
        &edited_path,
        "---\nname: Rule Two Revised\n---\nNew upstream body should not clobber.\n",
    )
    .unwrap();
    fs::write(
        &stale_path,
        "---\nname: Rule Three Revised\n---\nShould not revive stale card.\n",
    )
    .unwrap();

    sync_native_memories(&db, &roots).unwrap();

    let refreshed = get_memory(&db, &card_one.id).unwrap().unwrap();
    assert_eq!(refreshed.title, "Rule One Revised");
    assert_eq!(refreshed.body, "Updated body from source file.");
    assert_eq!(refreshed.summary, "Updated body from source file.");
    assert_eq!(
        refreshed.token_estimate,
        estimate_tokens(&format!(
            "{}\n{}\n{}",
            refreshed.title, refreshed.summary, refreshed.body
        )) as i64
    );
    assert_ne!(refreshed.updated_at, "2026-01-01T00:00:00Z");

    // Title-only change while body stays identical also propagates.
    fs::write(
        &unedited_path,
        "---\nname: Rule One Renamed Again\n---\nUpdated body from source file.\n",
    )
    .unwrap();
    sync_native_memories(&db, &roots).unwrap();
    let renamed = get_memory(&db, &card_one.id).unwrap().unwrap();
    assert_eq!(renamed.title, "Rule One Renamed Again");
    assert_eq!(renamed.body, "Updated body from source file.");

    // Manually edited L1 card keeps its manual body (and title).
    let kept_manual = get_memory(&db, &card_two.id).unwrap().unwrap();
    assert_eq!(kept_manual.title, "Rule Two");
    assert_eq!(kept_manual.body, "User manual override.");
    assert_eq!(kept_manual.updated_at, "2026-01-01T00:00:00Z");

    // Stale L1 card is untouched.
    let kept_stale = get_memory(&db, &card_three.id).unwrap().unwrap();
    assert_eq!(kept_stale.status, "stale");
    assert_eq!(kept_stale.body, "Initial body three.");
}

#[test]
fn markdown_sync_writes_l0_guardrail_removes_stale_handoff_disambiguates_and_prunes_cards() {
    let tmp = TempDir::new().unwrap();
    let db = MemoryDb::open_in_memory().unwrap();
    let repo = tmp.path().join("repo");
    let backups = tmp.path().join("backups");
    let mem_dir = repo.join(".ai-memory");
    let cards_dir = mem_dir.join("cards");
    fs::create_dir_all(&cards_dir).unwrap();

    write_l0(&db, "demo", "Pure Rust local memory workbench.", Some("claude")).unwrap();

    // Seed an active handoff directly so first sync writes HANDOFF.md.
    db.conn()
        .execute(
            "INSERT INTO handoffs (
                id, project, title, mode, target_agent, content_md, is_active_next, created_at
            ) VALUES ('ho-1', 'demo', 'Active Handoff', 'selective_handoff', 'codex', '# Active Handoff\nResume step 2.\n', 1, '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();

    // Two active cards with the exact same title must not collide on filename.
    let card_a = upsert_memory(
        &db,
        &MemoryInput {
            id: Some("card-aaa1-1111-2222".into()),
            scope: "project".into(),
            project: "demo".into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: "Build Policy".into(),
            summary: "First policy".into(),
            body: "Keep compiler warnings at zero.".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: Some("claude".into()),
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap();
    let card_b = upsert_memory(
        &db,
        &MemoryInput {
            id: Some("card-bbb2-3333-4444".into()),
            scope: "project".into(),
            project: "demo".into(),
            tier: "l1".into(),
            kind: "decision".into(),
            title: "Build Policy".into(),
            summary: "Second policy".into(),
            body: "Isolate tests in TempDir.".into(),
            status: Some("active".into()),
            auto_load: true,
            source_session_id: None,
            source_event_id: None,
            source_agent: Some("codex".into()),
            anchors: Vec::new(),
            superseded_by_id: None,
        },
    )
    .unwrap();

    // Unmanaged user-authored markdown files inside cards/ (must NEVER be deleted).
    let user_plain = cards_dir.join("my-notes.md");
    let user_fm_no_id = cards_dir.join("custom-frontmatter.md");
    let user_unclosed = cards_dir.join("unclosed.md");
    fs::write(&user_plain, "# Personal scratchpad\nDo not delete.\n").unwrap();
    fs::write(
        &user_fm_no_id,
        "---\ntitle: User Doc\ntags: [keep]\n---\nOwned by user.\n",
    )
    .unwrap();
    fs::write(&user_unclosed, "---\nid: ghost-unclosed\nno closing fence\n").unwrap();

    // Pre-existing stale managed card with CRLF frontmatter (must be backed up and deleted).
    let stale_crlf = cards_dir.join("legacy-deadbeef.md");
    fs::write(
        &stale_crlf,
        "---\r\nid: deadbeef-0000\r\nkind: decision\r\n---\r\n\r\nOld card.\r\n",
    )
    .unwrap();

    let report1 = sync_project_markdown(&db, "demo", &repo, &backups).unwrap();
    assert_eq!(report1.card_count, 2);

    // L0.md begins with exact anti-anchoring guardrail callout.
    let l0_md = fs::read_to_string(mem_dir.join("L0.md")).unwrap();
    assert!(
        l0_md.starts_with(EXPECTED_L0_GUARDRAIL),
        "L0.md missing guardrail at top: {l0_md}"
    );

    // Active HANDOFF.md exists after first sync.
    let handoff_path = mem_dir.join("HANDOFF.md");
    assert!(handoff_path.is_file());

    // Disambiguated filenames {slug}-{short_id}.md exist and match L1-index.md links.
    let expected_a = "build-policy-cardaaa1.md";
    let expected_b = "build-policy-cardbbb2.md";
    assert!(cards_dir.join(expected_a).is_file());
    assert!(cards_dir.join(expected_b).is_file());
    let index_md = fs::read_to_string(mem_dir.join("L1-index.md")).unwrap();
    assert!(index_md.contains(&format!("(cards/{expected_a})")));
    assert!(index_md.contains(&format!("(cards/{expected_b})")));
    assert!(fs::read_to_string(cards_dir.join(expected_a))
        .unwrap()
        .contains(&card_a.id));
    assert!(fs::read_to_string(cards_dir.join(expected_b))
        .unwrap()
        .contains(&card_b.id));

    // Stale CRLF managed card was backed up & pruned; user files remain untouched.
    assert!(!stale_crlf.exists());
    assert!(user_plain.is_file());
    assert!(user_fm_no_id.is_file());
    assert!(user_unclosed.is_file());
    assert!(report1
        .backups_created
        .iter()
        .any(|p| p.contains("legacy-deadbeef")));

    // Clear active handoff and invalidate card_b, then re-sync.
    db.conn()
        .execute("UPDATE handoffs SET is_active_next = 0", [])
        .unwrap();
    invalidate_memory(&db, &card_b.id).unwrap();

    let report2 = sync_project_markdown(&db, "demo", &repo, &backups).unwrap();
    assert_eq!(report2.card_count, 1);

    // Stale HANDOFF.md was backed up and removed.
    assert!(!handoff_path.exists());
    let handoff_backup = report2
        .backups_created
        .iter()
        .find(|p| p.contains("HANDOFF-stale"))
        .expect("expected backup for stale HANDOFF.md");
    assert!(fs::read_to_string(handoff_backup)
        .unwrap()
        .contains("Resume step 2."));

    // Invalidated card_b's managed file was backed up and removed; card_a & user files stay.
    assert!(cards_dir.join(expected_a).is_file());
    assert!(!cards_dir.join(expected_b).exists());
    assert!(report2
        .backups_created
        .iter()
        .any(|p| p.contains("cardbbb2")));
    assert!(user_plain.is_file());
    assert!(user_fm_no_id.is_file());
    assert!(user_unclosed.is_file());
}
