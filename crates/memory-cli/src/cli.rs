use clap::{Arg, ArgAction, Command};

pub fn build_cli() -> Command {
    Command::new("mrecall")
        .about("Cross-agent local conversation archive, project memory, handoff, and MCP server")
        .version(env!("CARGO_PKG_VERSION"))
        .subcommand_required(true)
        .arg_required_else_help(true)
        .arg(
            Arg::new("home")
                .long("home")
                .value_name("PATH")
                .global(true)
                .help("Override MEMORY_RECALL_HOME directory (default: ~/.memory-recall)"),
        )
        .arg(
            Arg::new("project")
                .long("project")
                .short('p')
                .value_name("PATH_OR_NAME")
                .global(true)
                .help("Project path or name scope (used by context, search, memory, mcp, etc.)"),
        )
        .arg(
            Arg::new("json")
                .long("json")
                .global(true)
                .action(ArgAction::SetTrue)
                .help("Emit structured JSON output"),
        )
        .arg(
            Arg::new("caller")
                .long("caller")
                .value_name("AGENT")
                .global(true)
                .help("Tag caller agent name for cache hit telemetry (auto-detected if omitted)"),
        )
        .arg(
            Arg::new("all-projects")
                .long("all-projects")
                .global(true)
                .action(ArgAction::SetTrue)
                .help("Query across all projects instead of auto-scoping to current project directory"),
        )
        .subcommand(
            Command::new("sync")
                .about("Run incremental watermark sync across agent session stores")
                .arg(
                    Arg::new("source")
                        .long("source")
                        .value_name("SOURCE")
                        .help("Sync only one source (claude, codex, dsh, opencode, antigravity, zcode)"),
                ),
        )
        .subcommand(
            Command::new("watch")
                .about("Watch agent session directories and sync incrementally on changes")
                .arg(
                    Arg::new("debounce-ms")
                        .long("debounce-ms")
                        .value_name("MS")
                        .value_parser(clap::value_parser!(u64))
                        .default_value("800")
                        .help("Debounce interval in milliseconds"),
                ),
        )
        .subcommand(
            Command::new("discover")
                .about("Discover local agent session roots, connect status, or unknown logs by phrase")
                .arg(
                    Arg::new("needle")
                        .long("needle")
                        .value_name("PHRASE")
                        .help("Search local files modified recently for a unique phrase"),
                )
                .arg(
                    Arg::new("days")
                        .long("days")
                        .value_name("N")
                        .value_parser(clap::value_parser!(u64))
                        .default_value("7")
                        .help("Maximum file age in days when using --needle"),
                ),
        )
        .subcommand(
            Command::new("register")
                .about("Register a custom JSON/JSONL session source")
                .arg(Arg::new("name").long("name").required(true).value_name("NAME"))
                .arg(Arg::new("path").long("path").required(true).value_name("PATH"))
                .arg(
                    Arg::new("format")
                        .long("format")
                        .value_name("FORMAT")
                        .default_value("jsonl")
                        .value_parser(["jsonl", "json"]),
                )
                .arg(
                    Arg::new("sync")
                        .long("sync")
                        .action(ArgAction::SetTrue)
                        .help("Immediately sync the registered source"),
                ),
        )
        .subcommand(
            Command::new("import")
                .about("Import a generic JSON/JSONL file or directory")
                .arg(Arg::new("path").required(true).value_name("PATH"))
                .arg(
                    Arg::new("source")
                        .long("source")
                        .value_name("LABEL")
                        .default_value("generic"),
                ),
        )
        .subcommand(
            Command::new("save")
                .about("Manually capture a single conversation turn into the archive")
                .arg(
                    Arg::new("content")
                        .long("content")
                        .short('c')
                        .value_name("TEXT")
                        .help("Turn content (omit or pass '-' to read from stdin)"),
                )
                .arg(
                    Arg::new("role")
                        .long("role")
                        .value_name("ROLE")
                        .default_value("user"),
                )
                .arg(Arg::new("session-id").long("session-id").value_name("ID"))
                .arg(Arg::new("title").long("title").value_name("TITLE"))
                .arg(
                    Arg::new("source")
                        .long("source")
                        .value_name("SOURCE")
                        .default_value("manual"),
                ),
        )
        .subcommand(
            Command::new("search")
                .about("Search both curated L1 memory cards and L2 archived conversations (CJK + EN BM25)")
                .arg(Arg::new("query").required(true).value_name("QUERY"))
                .arg(
                    Arg::new("tier")
                        .long("tier")
                        .value_name("TIER")
                        .default_value("all")
                        .value_parser(["all", "l1", "l2"])
                        .help("Search scope: all (L1 + L2), l1 (memory cards only), or l2 (sessions only)"),
                )
                .arg(Arg::new("source").long("source").value_name("SOURCE"))
                .arg(Arg::new("role").long("role").value_name("ROLE"))
                .arg(
                    Arg::new("since")
                        .long("since")
                        .value_name("DATE")
                        .help("Filter events on/after YYYY-MM-DD or RFC3339 timestamp"),
                )
                .arg(
                    Arg::new("until")
                        .long("until")
                        .value_name("DATE")
                        .help("Filter events on/before YYYY-MM-DD or RFC3339 timestamp"),
                )
                .arg(
                    Arg::new("sort")
                        .long("sort")
                        .value_name("MODE")
                        .default_value("relevance")
                        .value_parser(["relevance", "time"])
                        .help("Sort by relevance (BM25) or newest timestamp"),
                )
                .arg(
                    Arg::new("limit")
                        .long("limit")
                        .short('n')
                        .value_name("N")
                        .value_parser(clap::value_parser!(usize))
                        .default_value("20"),
                )
                .arg(
                    Arg::new("per-session")
                        .long("per-session")
                        .value_name("N")
                        .value_parser(clap::value_parser!(usize))
                        .default_value("2")
                        .help("Max hits returned per session (0 = unlimited)"),
                )
                .arg(
                    Arg::new("include-private")
                        .long("include-private")
                        .action(ArgAction::SetTrue),
                ),
        )
        .subcommand(
            Command::new("overview")
                .about("Show archive stats, sources, projects, and recent sessions")
                .arg(
                    Arg::new("since")
                        .long("since")
                        .value_name("DATE")
                        .help("Filter recent sessions on/after YYYY-MM-DD or RFC3339 timestamp"),
                )
                .arg(
                    Arg::new("until")
                        .long("until")
                        .value_name("DATE")
                        .help("Filter recent sessions on/before YYYY-MM-DD or RFC3339 timestamp"),
                )
                .arg(Arg::new("source").long("source").value_name("SRC"))
                .arg(
                    Arg::new("limit")
                        .long("limit")
                        .short('n')
                        .value_name("N")
                        .value_parser(clap::value_parser!(usize))
                        .default_value("20"),
                )
                .arg(
                    Arg::new("include-subagents")
                        .long("include-subagents")
                        .action(ArgAction::SetTrue)
                        .help("Include subagent sessions (sess_subagent_* / agent-*)"),
                ),
        )
        .subcommand(
            Command::new("session")
                .about("Inspect a session's turns or list recent sessions")
                .args_conflicts_with_subcommands(true)
                .arg(Arg::new("session_id").value_name("SESSION_ID"))
                .arg(Arg::new("query").long("query").value_name("FILTER"))
                .arg(
                    Arg::new("around")
                        .long("around")
                        .value_name("N")
                        .value_parser(clap::value_parser!(usize))
                        .default_value("0")
                        .help("Include N neighboring turns before/after each --query match"),
                )
                .arg(
                    Arg::new("offset")
                        .long("offset")
                        .value_parser(clap::value_parser!(usize))
                        .default_value("0"),
                )
                .arg(
                    Arg::new("limit")
                        .long("limit")
                        .short('n')
                        .value_parser(clap::value_parser!(usize))
                        .default_value("100"),
                )
                .arg(Arg::new("star").long("star").action(ArgAction::SetTrue))
                .arg(Arg::new("unstar").long("unstar").action(ArgAction::SetTrue))
                .arg(Arg::new("private").long("private").action(ArgAction::SetTrue))
                .arg(Arg::new("public").long("public").action(ArgAction::SetTrue))
                .arg(Arg::new("tags").long("tags").value_name("TAG1,TAG2"))
                .subcommand(
                    Command::new("list")
                        .about("List recent sessions")
                        .arg(Arg::new("source").long("source").value_name("SOURCE"))
                        .arg(Arg::new("starred").long("starred").action(ArgAction::SetTrue))
                        .arg(Arg::new("query").long("query").value_name("QUERY"))
                        .arg(
                            Arg::new("include-private")
                                .long("include-private")
                                .action(ArgAction::SetTrue),
                        )
                        .arg(
                            Arg::new("limit")
                                .long("limit")
                                .short('n')
                                .value_parser(clap::value_parser!(usize))
                                .default_value("20"),
                        ),
                ),
        )
        .subcommand(
            Command::new("handoff")
                .about("Build or save a selective redacted handoff draft")
                .args_conflicts_with_subcommands(true)
                .arg(Arg::new("target").long("target").value_name("AGENT"))
                .arg(Arg::new("title").long("title").value_name("TITLE").allow_hyphen_values(true))
                .arg(Arg::new("sessions").long("sessions").value_name("ID1,ID2"))
                .arg(Arg::new("events").long("events").value_name("E1,E2"))
                .arg(Arg::new("memories").long("memories").value_name("M1,M2"))
                .arg(Arg::new("next-steps").long("next-steps").value_name("TEXT").allow_hyphen_values(true))
                .arg(
                    Arg::new("open-questions")
                        .long("open-questions")
                        .action(ArgAction::SetTrue),
                )
                .arg(Arg::new("save").long("save").action(ArgAction::SetTrue))
                .arg(Arg::new("active").long("active").action(ArgAction::SetTrue))
                .arg(Arg::new("write-repo").long("write-repo").value_name("DIR"))
                .subcommand(Command::new("list").about("List saved handoffs")),
        )
        .subcommand(
            Command::new("transfer")
                .about("Preview (dry-run) or execute native session migration to another agent")
                .arg(Arg::new("session_id").required(true).value_name("SESSION_ID"))
                .arg(Arg::new("to").long("to").required(true).value_name("AGENT"))
                .arg(Arg::new("events").long("events").value_name("E1,E2"))
                .arg(Arg::new("force-new").long("force-new").action(ArgAction::SetTrue))
                .arg(
                    Arg::new("allow-experimental")
                        .long("allow-experimental")
                        .action(ArgAction::SetTrue),
                )
                .arg(
                    Arg::new("execute")
                        .long("execute")
                        .action(ArgAction::SetTrue)
                        .help("Perform migration with backup & redaction (default is dry-run)"),
                ),
        )
        .subcommand(
            Command::new("context")
                .about("Print auto-loaded project context (global prefs, L0, active handoff, hot L1 cards)")
                .arg(
                    Arg::new("budget")
                        .long("budget")
                        .value_name("TOKENS")
                        .value_parser(clap::value_parser!(usize)),
                )
                .arg(
                    Arg::new("include-cold")
                        .long("include-cold")
                        .action(ArgAction::SetTrue)
                        .help("Also include active L1 cards with auto_load=false within budget"),
                ),
        )
        .subcommand(
            Command::new("memory")
                .about("Manage L0/L1 curated project and global memory cards")
                .subcommand_required(true)
                .subcommand(
                    Command::new("list")
                        .about("List memory cards")
                        .arg(Arg::new("scope").long("scope").value_name("project|global"))
                        .arg(Arg::new("tier").long("tier").value_name("l0|l1"))
                        .arg(
                            Arg::new("status")
                                .long("status")
                                .value_name("active|pending|conflict|stale|archived"),
                        ),
                )
                .subcommand(
                    Command::new("add")
                        .about("Upsert a memory card directly (warns on similar existing cards)")
                        .arg(Arg::new("title").long("title").required(true).allow_hyphen_values(true))
                        .arg(
                            Arg::new("body")
                                .long("body")
                                .allow_hyphen_values(true)
                                .required_unless_present("body-file")
                                .conflicts_with("body-file")
                                .help("Card body text (supports leading `-`; use `-` for stdin or --body-file)"),
                        )
                        .arg(
                            Arg::new("body-file")
                                .long("body-file")
                                .value_name("PATH")
                                .help("Read card body from file (use `-` for stdin)"),
                        )
                        .arg(Arg::new("id").long("id"))
                        .arg(Arg::new("scope").long("scope").default_value("project"))
                        .arg(Arg::new("tier").long("tier").default_value("l1"))
                        .arg(Arg::new("kind").long("kind").default_value("decision"))
                        .arg(Arg::new("summary").long("summary").default_value("").allow_hyphen_values(true))
                        .arg(Arg::new("status").long("status").default_value("active"))
                        .arg(Arg::new("auto-load").long("auto-load").action(ArgAction::SetTrue))
                        .arg(Arg::new("source-session").long("source-session"))
                        .arg(
                            Arg::new("source-event")
                                .long("source-event")
                                .value_parser(clap::value_parser!(i64)),
                        )
                        .arg(Arg::new("source-agent").long("source-agent"))
                        .arg(
                            Arg::new("anchor")
                                .long("anchor")
                                .action(ArgAction::Append)
                                .value_name("PATH[:SYMBOL]")
                                .help("Bind a repo-relative file path and optional symbol anchor (repeatable, max 3)"),
                        ),
                )
                .subcommand(
                    Command::new("propose")
                        .about("Propose a memory card with overlap conflict detection")
                        .arg(Arg::new("title").long("title").required(true).allow_hyphen_values(true))
                        .arg(
                            Arg::new("body")
                                .long("body")
                                .allow_hyphen_values(true)
                                .required_unless_present("body-file")
                                .conflicts_with("body-file")
                                .help("Card body text (supports leading `-`; use `-` for stdin or --body-file)"),
                        )
                        .arg(
                            Arg::new("body-file")
                                .long("body-file")
                                .value_name("PATH")
                                .help("Read card body from file (use `-` for stdin)"),
                        )
                        .arg(Arg::new("scope").long("scope").default_value("project"))
                        .arg(Arg::new("tier").long("tier").default_value("l1"))
                        .arg(Arg::new("kind").long("kind").default_value("decision"))
                        .arg(Arg::new("summary").long("summary").default_value("").allow_hyphen_values(true))
                        .arg(Arg::new("auto-load").long("auto-load").action(ArgAction::SetTrue))
                        .arg(Arg::new("source-session").long("source-session"))
                        .arg(
                            Arg::new("source-event")
                                .long("source-event")
                                .value_parser(clap::value_parser!(i64)),
                        )
                        .arg(Arg::new("source-agent").long("source-agent"))
                        .arg(
                            Arg::new("anchor")
                                .long("anchor")
                                .action(ArgAction::Append)
                                .value_name("PATH[:SYMBOL]")
                                .help("Bind a repo-relative file path and optional symbol anchor (repeatable, max 3)"),
                        ),
                )
                .subcommand(
                    Command::new("approve")
                        .about("Approve a pending memory proposal")
                        .arg(Arg::new("id").required(true)),
                )
                .subcommand(
                    Command::new("resolve")
                        .about("Resolve a conflicting memory proposal")
                        .arg(Arg::new("id").required(true))
                        .arg(
                            Arg::new("action")
                                .long("action")
                                .required(true)
                                .value_parser(["keep_existing", "replace", "merge"]),
                        )
                        .arg(Arg::new("merged-body").long("merged-body").allow_hyphen_values(true)),
                )
                .subcommand(
                    Command::new("invalidate")
                        .about("Mark a memory card as stale")
                        .arg(Arg::new("id").required(true)),
                )
                .subcommand(
                    Command::new("archive")
                        .about("Archive a memory card")
                        .arg(Arg::new("id").required(true)),
                )
                .subcommand(
                    Command::new("delete")
                        .about("Delete a memory card permanently")
                        .arg(Arg::new("id").required(true)),
                )
                .subcommand(Command::new("l0-read").about("Read the active L0 brief for a project"))
                .subcommand(
                    Command::new("l0-write")
                        .about("Write or update the active L0 brief for a project")
                        .arg(
                            Arg::new("body")
                                .long("body")
                                .allow_hyphen_values(true)
                                .required_unless_present("body-file")
                                .conflicts_with("body-file")
                                .help("Brief body text (supports leading `-`; use `-` for stdin or --body-file)"),
                        )
                        .arg(
                            Arg::new("body-file")
                                .long("body-file")
                                .value_name("PATH")
                                .help("Read brief body from file (use `-` for stdin)"),
                        )
                        .arg(Arg::new("source-agent").long("source-agent")),
                )
                .subcommand(
                    Command::new("l1-read")
                        .about("Read L1 memory cards for a project or single ID")
                        .arg(Arg::new("id").long("id"))
                        .arg(Arg::new("scope").long("scope"))
                        .arg(Arg::new("status").long("status").default_value("active")),
                )
                .subcommand(
                    Command::new("l1-write")
                        .about("Write or update an L1 memory card directly (warns on similar existing cards)")
                        .arg(Arg::new("id").long("id"))
                        .arg(Arg::new("title").long("title").required(true).allow_hyphen_values(true))
                        .arg(
                            Arg::new("body")
                                .long("body")
                                .allow_hyphen_values(true)
                                .required_unless_present("body-file")
                                .conflicts_with("body-file")
                                .help("Card body text (supports leading `-`; use `-` for stdin or --body-file)"),
                        )
                        .arg(
                            Arg::new("body-file")
                                .long("body-file")
                                .value_name("PATH")
                                .help("Read card body from file (use `-` for stdin)"),
                        )
                        .arg(Arg::new("scope").long("scope").default_value("project"))
                        .arg(Arg::new("kind").long("kind").default_value("decision"))
                        .arg(Arg::new("summary").long("summary").default_value("").allow_hyphen_values(true))
                        .arg(Arg::new("status").long("status").default_value("active"))
                        .arg(Arg::new("auto-load").long("auto-load").action(ArgAction::SetTrue))
                        .arg(Arg::new("source-session").long("source-session"))
                        .arg(
                            Arg::new("source-event")
                                .long("source-event")
                                .value_parser(clap::value_parser!(i64)),
                        )
                        .arg(Arg::new("source-agent").long("source-agent"))
                        .arg(
                            Arg::new("anchor")
                                .long("anchor")
                                .action(ArgAction::Append)
                                .value_name("PATH[:SYMBOL]")
                                .help("Bind a repo-relative file path and optional symbol anchor (repeatable, max 3)"),
                        ),
                )
                .subcommand(
                    Command::new("audit")
                        .about("Audit active L1 cards against the current git worktree's files and symbols")
                        .arg(
                            Arg::new("apply")
                                .long("apply")
                                .action(ArgAction::SetTrue)
                                .help("Mark mismatched cards as stale (default is read-only dry-run)"),
                        ),
                )
                .subcommand(
                    Command::new("prune-noise")
                        .about("Preview or archive active L1 cards matching skill-header / echo / git-status noise")
                        .arg(
                            Arg::new("apply")
                                .long("apply")
                                .action(ArgAction::SetTrue)
                                .help("Archive matched noise cards (default is read-only dry-run)"),
                        ),
                ),
        )
        .subcommand(Command::new("describe").about("Describe database schema and archive counts"))
        .subcommand(
            Command::new("sql")
                .about("Run a read-only SELECT/WITH/EXPLAIN SQL query against memory.db (default cap 200 rows, max 1000)")
                .arg(Arg::new("query").required(true).value_name("SQL"))
                .arg(
                    Arg::new("limit")
                        .long("limit")
                        .value_parser(clap::value_parser!(usize))
                        .help("Max rows to return (default 200, max 1000); use LIMIT/OFFSET to paginate"),
                ),
        )
        .subcommand(
            Command::new("sync-md")
                .about("Export project memory into <repo>/.ai-memory/ Markdown files (with backup & redaction)")
                .arg(Arg::new("repo").long("repo").value_name("DIR")),
        )
        .subcommand(
            Command::new("connect")
                .about("Detect agents, preview/apply MCP patches, test MCP binary, install Skill, manage hooks")
                .subcommand_required(true)
                .subcommand(Command::new("detect").about("Detect installed coding agents and configuration state"))
                .subcommand(
                    Command::new("diff")
                        .about("Preview unified diff for an agent MCP config patch")
                        .arg(Arg::new("agent").long("agent").required(true))
                        .arg(
                            Arg::new("scope")
                                .long("scope")
                                .default_value("full")
                                .value_parser(["full", "project"]),
                        )
                        .arg(Arg::new("project-dir").long("project-dir"))
                        .arg(Arg::new("binary").long("binary")),
                )
                .subcommand(
                    Command::new("apply")
                        .about("Back up and atomically apply an agent MCP config patch")
                        .arg(Arg::new("agent").long("agent").required(true))
                        .arg(
                            Arg::new("scope")
                                .long("scope")
                                .default_value("full")
                                .value_parser(["full", "project"]),
                        )
                        .arg(Arg::new("project-dir").long("project-dir"))
                        .arg(Arg::new("binary").long("binary")),
                )
                .subcommand(
                    Command::new("test-mcp")
                        .about("Spawn mrecall mcp and verify JSON-RPC initialize handshake")
                        .arg(Arg::new("binary").long("binary"))
                        .arg(
                            Arg::new("timeout-ms")
                                .long("timeout-ms")
                                .value_parser(clap::value_parser!(u64))
                                .default_value("3000"),
                        ),
                )
                .subcommand(
                    Command::new("guide")
                        .about("Generate a ready-to-send prompt that lets an agent configure memory-recall itself")
                        .arg(
                            Arg::new("agent")
                                .long("agent")
                                .default_value("generic")
                                .help("Agent id or alias, or 'generic' for a custom client"),
                        ),
                )
                .subcommand(
                    Command::new("install-skill")
                        .about("Install memory-recall SKILL.md into an agent's skills directory")
                        .arg(Arg::new("agent").long("agent").required(true))
                        .arg(Arg::new("skill").long("skill").value_name("SKILL_MD_PATH")),
                )
                .subcommand(
                    Command::new("hooks")
                        .about("Inspect or toggle agent lifecycle hooks")
                        .subcommand(Command::new("list"))
                        .subcommand(
                            Command::new("enable")
                                .arg(Arg::new("agent").long("agent").required(true)),
                        )
                        .subcommand(
                            Command::new("disable")
                                .arg(Arg::new("agent").long("agent").required(true)),
                        ),
                ),
        )
        .subcommand(
            Command::new("hook")
                .about("Agent lifecycle hook handlers (reads optional JSON payload on stdin)")
                .subcommand_required(true)
                .arg(
                    Arg::new("agent")
                        .long("agent")
                        .value_name("ID")
                        .global(true)
                        .help("Caller agent ID (claude, codex, antigravity, zcode, etc.) for cache hit telemetry"),
                )
                .subcommand(Command::new("session-start").about("Load compact project context on session start"))
                .subcommand(
                    Command::new("user-prompt-submit")
                        .about("Extract keywords from user prompt and emit compact project-scoped recall hits"),
                )
                .subcommand(Command::new("stop").about("Run quiet incremental sync on session stop"))
                .subcommand(Command::new("compact").about("Emit compact L0 + active handoff reminder on compaction"))
                .subcommand(Command::new("trae-capture").about("Capture redacted Trae CN UserPromptSubmit/Stop hook event")),
        )
        .subcommand(
            Command::new("install-hooks")
                .about("Install or remove memory-recall hooks without clobbering existing hooks")
                .arg(
                    Arg::new("agent")
                        .long("agent")
                        .default_value("all")
                        .help("Agent name (claude, codex, antigravity, dsh, zcode, or all)"),
                )
                .arg(
                    Arg::new("with-prompt-recall")
                        .long("with-prompt-recall")
                        .action(ArgAction::SetTrue)
                        .help("Also install the optional UserPromptSubmit auto-recall hook"),
                )
                .arg(
                    Arg::new("disable")
                        .long("disable")
                        .action(ArgAction::SetTrue),
                ),
        )
        .subcommand(
            Command::new("uninstall")
                .about("Cleanly remove memory-recall agent integrations, CLI links, and optionally data")
                .arg(
                    Arg::new("dry-run")
                        .long("dry-run")
                        .action(ArgAction::SetTrue)
                        .help("Preview what would be removed without mutating anything (default without --yes)"),
                )
                .arg(
                    Arg::new("yes")
                        .long("yes")
                        .action(ArgAction::SetTrue)
                        .help("Execute uninstall actions"),
                )
                .arg(
                    Arg::new("keep-cli")
                        .long("keep-cli")
                        .action(ArgAction::SetTrue)
                        .help("Do not remove CLI symlinks or Windows User PATH entries"),
                )
                .arg(
                    Arg::new("purge-data")
                        .long("purge-data")
                        .action(ArgAction::SetTrue)
                        .help("Also delete the MEMORY_RECALL_HOME archive directory (irreversible)"),
                ),
        )
        .subcommand(
            Command::new("distill")
                .about("Deterministically distill L0 brief and L1 candidate memories from L2 history (zero-LLM)")
                .arg(
                    Arg::new("auto-approve")
                        .long("auto-approve")
                        .action(ArgAction::SetTrue)
                        .help("Directly activate distilled L1 cards instead of queuing for review"),
                ),
        )
        .subcommand(
            Command::new("organize")
                .about("Organize project L0 brief, L1 cards, and obsolete memories using a headless CLI agent")
                .arg(
                    Arg::new("agent")
                        .long("agent")
                        .value_name("ID")
                        .default_value("claude")
                        .help("Headless CLI agent (claude, codex, opencode, dsh)"),
                )
                .arg(Arg::new("model").long("model").value_name("MODEL"))
                .arg(Arg::new("effort").long("effort").value_name("EFFORT"))
                .arg(
                    Arg::new("days")
                        .long("days")
                        .value_name("DAYS")
                        .value_parser(clap::value_parser!(u32))
                        .default_value("30"),
                )
                .arg(
                    Arg::new("source")
                        .long("source")
                        .value_name("SRC")
                        .action(ArgAction::Append)
                        .help("Restrict to source(s); repeatable"),
                )
                .arg(
                    Arg::new("max-sessions")
                        .long("max-sessions")
                        .value_name("N")
                        .value_parser(clap::value_parser!(usize))
                        .default_value("25"),
                )
                .arg(
                    Arg::new("token-cap")
                        .long("token-cap")
                        .value_name("TOKENS")
                        .value_parser(clap::value_parser!(usize))
                        .default_value("24000"),
                )
                .arg(
                    Arg::new("apply")
                        .long("apply")
                        .action(ArgAction::SetTrue)
                        .help("Write L0 brief and activate non-conflicting L1 cards directly (default: pending review)"),
                )
                .arg(
                    Arg::new("dry-run")
                        .long("dry-run")
                        .action(ArgAction::SetTrue)
                        .help("Preview scope, token estimate, and redacted digest without spawning any agent"),
                )
                .arg(
                    Arg::new("no-native-memories")
                        .long("no-native-memories")
                        .action(ArgAction::SetTrue)
                        .help("Exclude indexed cross-agent native memories from the organize digest"),
                )
                .arg(
                    Arg::new("auto")
                        .long("auto")
                        .action(ArgAction::SetTrue)
                        .help("Run one autonomous incremental organize tick (combine with --dry-run to inspect candidates)"),
                )
                .arg(
                    Arg::new("history")
                        .long("history")
                        .action(ArgAction::SetTrue)
                        .help("List recent organize run audit records"),
                )
                .arg(
                    Arg::new("rollback")
                        .long("rollback")
                        .value_name("RUN_ID")
                        .help("Restore the project L0 brief saved prior to RUN_ID"),
                ),
        )
        .subcommand(
            Command::new("native-memories")
                .about("Sync, inspect, or adopt read-only native memories from coding agents")
                .arg(
                    Arg::new("global")
                        .long("global")
                        .action(ArgAction::SetTrue)
                        .help("Filter to global-scoped native memories"),
                )
                .arg(
                    Arg::new("agent")
                        .long("agent")
                        .value_name("ID")
                        .help("Filter by source agent (claude, zcode, codex, antigravity, dsh, opencode)"),
                )
                .arg(
                    Arg::new("sync")
                        .long("sync")
                        .action(ArgAction::SetTrue)
                        .help("Re-scan all agents' native memory files read-only before listing"),
                )
                .arg(
                    Arg::new("adopt")
                        .long("adopt")
                        .value_name("NATIVE_ID")
                        .help("Idempotently adopt a native memory into active L1 memories"),
                )
                .arg(
                    Arg::new("auto-load")
                        .long("auto-load")
                        .action(ArgAction::SetTrue)
                        .help("Set auto_load=true when adopting a native memory"),
                ),
        )
        .subcommand(
            Command::new("cache-stats")
                .about("Show multi-tier cache hit counts, per-agent coverage, and recent telemetry events")
                .arg(
                    Arg::new("recent")
                        .long("recent")
                        .value_name("N")
                        .value_parser(clap::value_parser!(usize))
                        .default_value("10")
                        .help("Maximum recent telemetry events to include"),
                ),
        )
        .subcommand(
            Command::new("dev")
                .about("Manage dual-track development home, prod snapshots, and temporary Agent routing")
                .subcommand_required(true)
                .subcommand(
                    Command::new("status")
                        .about("Inspect active home resolution, .dev-home-override, and mrecall binary backup"),
                )
                .subcommand(
                    Command::new("clone")
                        .about("Safely snapshot production memory.db and config.json into a dev home")
                        .arg(
                            Arg::new("from")
                                .long("from")
                                .value_name("PATH")
                                .help("Source home directory (default: ~/.memory-recall)"),
                        )
                        .arg(
                            Arg::new("to")
                                .long("to")
                                .value_name("PATH")
                                .help("Target dev home directory (default: ~/.memory-recall-dev)"),
                        )
                        .arg(
                            Arg::new("keep-auto-organize")
                                .long("keep-auto-organize")
                                .action(ArgAction::SetTrue)
                                .help("Keep auto_organize.mode unchanged in the cloned config (default sets it to off)"),
                        ),
                )
                .subcommand(
                    Command::new("restore")
                        .about("Clear .dev-home-override and restore ~/.memory-recall/bin/mrecall from backup"),
                ),
        )
        .subcommand(Command::new("mcp").about("Run the stdio JSON-RPC 2.0 MCP server"))
}
