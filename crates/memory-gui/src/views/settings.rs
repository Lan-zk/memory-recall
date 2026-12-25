//! View 5: Data, Sync, Privacy Settings & Collapsed-by-Default Developer Inspector.
//!
//! Product language rule: NO L0/L1/L2, FTS5, WAL, SQL, or MCP trace jargon appears
//! anywhere outside the collapsed `开发者透视（高级 · 底层引擎）` panel.

use gpui_kit::assets::IconName;
use gpui_kit::component::collapsible::Collapsible;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::*;

use crate::app::MemoryRecallApp;
use crate::state::{format_bytes, format_sql_meta, humanize_sql_error, short_hhmmss, ActiveView, DevTab, ProjectTab};
use crate::theme::{
    action_btn, card_surface, notice_banner, pill, spinner_action_btn, status_dot, tonal_well,
    BtnKind, PillTone, BG_CARD, BG_HOVER, BG_SOFT, BG_WELL, BORDER, BORDER_SOFT, DOT_IDLE,
    FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_BODY, FONT_MONO_META, FONT_PAGE_TITLE, FONT_UI_SM,
    INK, INK_2, INK_FOCAL, INK_MUTED, MONO_FONT, OK_DOT, OK_SWITCH, ROSE,
};

pub fn render_settings_view(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let header = h_flex()
        .w_full()
        .h(px(56.))
        .flex_shrink_0()
        .px(px(18.))
        .bg(rgb(BG_SOFT))
        .border_b_1()
        .border_color(rgb(BORDER))
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            div()
                .text_size(px(FONT_PAGE_TITLE))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(INK_FOCAL))
                .child("设置"),
        )
        .child(spinner_action_btn(
            "st-sync-all",
            if app.is_syncing {
                "同步中…"
            } else {
                "增量同步全部"
            },
            BtnKind::Primary,
            Some(IconName::RefreshCw),
            false,
            app.is_syncing,
            false,
            cx.listener(|this, _, _, cx| {
                this.run_sync_all(cx);
            }),
        ));

    let adapters_card = render_adapters_card(app, compact, cx);
    let custom_import_card = render_custom_source_card(app, cx);
    let privacy_card = render_privacy_card(app, cx);
    let backup_card = render_backup_card(app, cx);
    let split_row = if compact {
        v_flex().w_full().gap(px(10.)).child(privacy_card).child(backup_card)
    } else {
        h_flex()
            .w_full()
            .items_stretch()
            .gap(px(10.))
            .child(privacy_card)
            .child(backup_card)
    };
    let dev_card = render_dev_inspector_card(app, compact, cx);

    v_flex()
        .size_full()
        .min_h_0()
        .min_w_0()
        .overflow_hidden()
        .child(header)
        .child(
            v_flex()
                .id("settings-scroll")
                .flex_1()
                .min_h_0()
                .px(px(18.))
                .py(px(14.))
                .pb(px(32.))
                .gap(px(14.))
                .overflow_y_scroll()
                .track_scroll(&app.settings_scroll_handle)
                .child(adapters_card)
                .child(custom_import_card)
                .child(split_row)
                .child(dev_card),
        )
}

fn render_adapters_card(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let cols = if compact { 2 } else { 3 };
    let mut grid = v_flex().gap(px(8.));
    let mut row = h_flex().w_full().gap(px(8.));

    for (idx, ag) in app.snapshot.connect_agents.iter().enumerate() {
        let stats = app.snapshot.sources.iter().find(|s| s.source == ag.agent);
        let sess_cnt = stats.map(|s| s.session_count).unwrap_or(0);
        let ev_cnt = stats.map(|s| s.event_count).unwrap_or(0);
        let has_data = ag.detected || sess_cnt > 0;
        let src_id = ag.agent.clone();

        // Borderless tonal well inside card (NO nested bordered cards!)
        let cell = tonal_well()
            .flex_1()
            .min_w(px(180.))
            .p(px(8.))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .gap(px(3.))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(status_dot(if has_data { OK_DOT } else { DOT_IDLE }))
                                    .child(
                                        div()
                                            .text_size(px(FONT_UI_SM))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(INK))
                                            .child(ag.display_name.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(FONT_MONO_META))
                                    .text_color(rgb(INK_MUTED))
                                    .child(if has_data {
                                        format!("{sess_cnt} 会话 / {ev_cnt} 条")
                                    } else {
                                        "本机未安装".to_string()
                                    }),
                            ),
                    )
                    .child(spinner_action_btn(
                        SharedString::from(format!("st-rescan-{src_id}")),
                        if app.syncing_source.as_deref() == Some(src_id.as_str()) {
                            "扫描中…"
                        } else {
                            "重扫"
                        },
                        BtnKind::Secondary,
                        None,
                        true,
                        app.syncing_source.as_deref() == Some(src_id.as_str()),
                        !has_data || app.is_syncing,
                        cx.listener(move |this, _, _, cx| {
                            this.rescan_single_source(src_id.clone(), cx);
                        }),
                    )),
            );

        row = row.child(cell);
        if (idx + 1) % cols == 0 || idx + 1 == app.snapshot.connect_agents.len() {
            grid = grid.child(row);
            row = h_flex().w_full().gap(px(8.));
        }
    }

    card_surface()
        .p(px(11.))
        .gap(px(8.))
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .flex_wrap()
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(INK))
                        .child("本地来源"),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(7.))
                        .child(
                            Switch::new("st-watch-switch")
                                .checked(app.snapshot.config.watch_enabled)
                                .color(Hsla::from(rgb(OK_SWITCH)))
                                .accessibility_label("文件监听")
                                .on_change(cx.listener(|this, val: &bool, _, cx| {
                                    this.set_watch_enabled(*val, cx);
                                })),
                        )
                        .child(
                            div()
                                .text_size(px(FONT_UI_SM))
                                .text_color(rgb(INK_2))
                                .child("文件监听"),
                        ),
                ),
        )
        .child(grid)
}

fn render_custom_source_card(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let mut existing = v_flex().gap(px(6.));
    for rs in &app.snapshot.registered_sources {
        let rid = rs.id.clone();
        existing = existing.child(
            h_flex()
                .px(px(10.))
                .py(px(6.))
                .rounded(px(8.))
                .bg(rgb(BG_SOFT))
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    h_flex()
                        .min_w_0()
                        .flex_1()
                        .items_center()
                        .gap(px(8.))
                        .child(pill(rs.name.clone(), PillTone::Accent))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(INK_MUTED))
                                .child(rs.path.clone()),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(8.))
                        .flex_shrink_0()
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(INK_MUTED))
                                .child(format!("{} 条", rs.event_count)),
                        )
                        .child(action_btn(
                            SharedString::from(format!("rs-del-{rid}")),
                            "移除",
                            BtnKind::Ghost,
                            Some(IconName::Trash),
                            true,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.remove_custom_source(rid.clone(), cx);
                            }),
                        )),
                ),
        );
    }

    card_surface()
        .p(px(11.))
        .gap(px(7.))
        .child(
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(INK))
                .child("导入自定义对话来源"),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(8.))
                .flex_wrap()
                .child(
                    div().w(px(196.)).child(
                        Input::new(&app.custom_source_name_input)
                            .h(px(30.))
                            .aria_label("来源名称"),
                    ),
                )
                .child(
                    div().flex_1().min_w(px(220.)).child(
                        Input::new(&app.custom_source_path_input)
                            .h(px(30.))
                            .cleanable(true)
                            .aria_label("文件或目录路径"),
                    ),
                )
                .child(action_btn(
                    "st-import-custom",
                    "登记并导入",
                    BtnKind::Secondary,
                    Some(IconName::Upload),
                    false,
                    false,
                    cx.listener(|this, _, window, cx| {
                        this.import_custom_source(window, cx);
                    }),
                )),
        )
        .child(existing)
}

fn render_privacy_card(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    card_surface()
        .flex_1()
        .min_w(px(260.))
        .p(px(11.))
        .gap(px(7.))
        .child(
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(INK))
                .child("隐私、脱敏与引导"),
        )
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .child(
                    div()
                        .text_size(px(FONT_UI_SM))
                        .text_color(rgb(INK_2))
                        .child("暂停采集"),
                )
                .child(
                    Switch::new("st-privacy-pause")
                        .checked(app.snapshot.config.privacy_paused)
                        .color(Hsla::from(rgb(OK_SWITCH)))
                        .accessibility_label("暂停采集")
                        .on_change(cx.listener(|this, val: &bool, _, cx| {
                            this.set_privacy_paused(*val, cx);
                        })),
                ),
        )
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .line_height(px(16.))
                .text_color(rgb(INK_MUTED))
                .child("自动脱敏：Bearer · sk- · ghp_ · api_key · password · PEM"),
        )
        .child(
            h_flex().child(action_btn(
                "st-restore-onb",
                "重新显示引导条",
                BtnKind::Secondary,
                Some(IconName::Info),
                true,
                false,
                cx.listener(|this, _, _, cx| {
                    this.show_onboarding = true;
                    this.set_view(ActiveView::Conversations);
                    cx.notify();
                }),
            )),
        )
}

fn render_backup_card(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let db_path = app.home.db_path().to_string_lossy().into_owned();
    let db_size = format_bytes(app.snapshot.overview.db_size_bytes);

    card_surface()
        .flex_1()
        .min_w(px(260.))
        .p(px(11.))
        .gap(px(7.))
        .child(
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(INK))
                .child("备份与数据边界"),
        )
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .line_height(px(17.))
                .text_color(rgb(INK_MUTED))
                .child(format!("本地存储 · {db_size}")),
        )
        .child(
            div()
                .px(px(9.))
                .py(px(5.))
                .rounded(px(6.))
                .bg(rgb(BG_WELL))
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(INK_2))
                .truncate()
                .child(db_path),
        )
        .child(
            h_flex()
                .gap(px(8.))
                .flex_wrap()
                .child(action_btn(
                    "st-backup-db",
                    "创建快照备份",
                    BtnKind::Secondary,
                    Some(IconName::ShieldCheck),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.create_db_backup(cx);
                    }),
                ))
                .child(action_btn(
                    "st-export-json",
                    "导出 JSON 快照",
                    BtnKind::Secondary,
                    Some(IconName::Download),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.export_json_snapshot(cx);
                    }),
                )),
        )
}

fn render_dev_inspector_card(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let open = app.dev_inspector_open;
    let tab_idx = match app.dev_tab {
        DevTab::Tiers => 0,
        DevTab::Sql => 1,
        DevTab::Mcp => 2,
    };

    let trigger = div()
        .id("st-dev-toggle")
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .cursor_pointer()
        .rounded(px(8.))
        .p(px(4.))
        .hover(|s| s.bg(rgb(BG_HOVER)))
        .on_click(cx.listener(|this, _, _, cx| {
            this.dev_inspector_open = !this.dev_inspector_open;
            if this.dev_inspector_open {
                if this.sql_result.is_none() && this.sql_error.is_none() {
                    this.run_readonly_sql(cx);
                }
                this.settings_scroll_handle.scroll_to_bottom();
            }
            cx.notify();
        }))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(INK))
                        .child("开发者透视（高级 · 底层引擎）"),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(INK_MUTED))
                        .child("L0/L1/L2 指标 · 只读 SQL · MCP 日志"),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(6.))
                .flex_shrink_0()
                .child(pill(if open { "收起" } else { "展开" }, PillTone::Neutral))
                .child(
                    Icon::new(if open {
                        IconName::ChevronUp
                    } else {
                        IconName::ChevronDown
                    })
                    .small()
                    .text_color(rgb(INK_MUTED)),
                ),
        );

    let panel_body = match app.dev_tab {
        DevTab::Tiers => render_dev_tiers(app, compact, cx).into_any_element(),
        DevTab::Sql => render_dev_sql(app, cx).into_any_element(),
        DevTab::Mcp => render_dev_mcp(app, cx).into_any_element(),
    };

    let content = v_flex()
        .w_full()
        .min_w_0()
        .pt(px(9.))
        .mt(px(6.))
        .border_t_1()
        .border_color(rgb(BORDER_SOFT))
        .gap(px(9.))
        .child(
            h_flex().w_full().child(
                TabBar::new("dev-inspector-tabs")
                    .segmented()
                    .selected_index(tab_idx)
                    .child(Tab::new().label("三层引擎（L0 / L1 / L2）"))
                    .child(Tab::new().label("只读 SQL 控制台"))
                    .child(Tab::new().label("MCP 实时调用"))
                    .on_click(cx.listener(|this, idx: &usize, _, cx| {
                        this.dev_tab = match *idx {
                            0 => DevTab::Tiers,
                            1 => {
                                if this.sql_result.is_none() && this.sql_error.is_none() {
                                    this.run_readonly_sql(cx);
                                }
                                DevTab::Sql
                            }
                            _ => {
                                this.reload_snapshot(cx);
                                DevTab::Mcp
                            }
                        };
                        cx.notify();
                    })),
            ),
        )
        .child(div().w_full().min_w_0().child(panel_body));

    card_surface().p(px(11.)).w_full().child(
        Collapsible::new()
            .w_full()
            .open(open)
            .motion_id("dev-inspector-collapse")
            .child(trigger)
            .content(content),
    )
}

fn render_dev_tiers(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let l0_cnt = app
        .snapshot
        .all_memories
        .iter()
        .filter(|m| m.status == "active" && m.tier == "l0")
        .count();
    let l1_cnt = app
        .snapshot
        .all_memories
        .iter()
        .filter(|m| m.status == "active" && m.tier == "l1")
        .count();
    let ov = &app.snapshot.overview;

    let tier_well = |icon: IconName,
                     title: &'static str,
                     metric: String,
                     sub: String,
                     footer: Option<AnyElement>| {
        let mut w = tonal_well()
            .flex_1()
            .min_w(px(180.))
            .bg(rgb(BG_WELL))
            .gap(px(6.))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(6.))
                    .child(Icon::new(icon).xsmall().text_color(rgb(INK_2)))
                    .child(
                        div()
                            .text_size(px(FONT_UI_SM))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(INK))
                            .child(title),
                    ),
            )
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_CARD_TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(INK))
                    .child(metric),
            )
            .child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(INK_MUTED))
                    .child(sub),
            );
        if let Some(f) = footer {
            w = w.child(div().mt(px(4.)).child(f));
        }
        w
    };

    let c1 = tier_well(
        IconName::Layers,
        "L0 热缓存（0-Hop）",
        format!("{l0_cnt} 份项目简报"),
        "开场直接装载，低 Token 占用".to_string(),
        Some(
            h_flex()
                .child(action_btn(
                    "dv-l0-go",
                    "前往项目记忆",
                    BtnKind::Ghost,
                    Some(IconName::ArrowUpRight),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.open_project(this.active_project.clone(), ProjectTab::Context, cx);
                    }),
                ))
                .into_any_element(),
        ),
    );
    let c2 = tier_well(
        IconName::BookOpen,
        "L1 高气味索引（1-Hop）",
        format!("{l1_cnt} 条卡片 / {} 主会话", ov.total_sessions),
        format!(
            "待审 {} · 冲突 {} · 交接 {}",
            ov.pending_memories, ov.conflict_memories, ov.total_handoffs
        ),
        Some(
            h_flex()
                .child(spinner_action_btn(
                    "dv-l1-distill",
                    if app.is_distilling {
                        "提炼中…"
                    } else {
                        "从当前项目提炼"
                    },
                    BtnKind::Secondary,
                    Some(IconName::Sparkles),
                    true,
                    app.is_distilling,
                    app.active_project.is_empty(),
                    cx.listener(|this, _, _, cx| {
                        this.distill_active_project(cx);
                    }),
                ))
                .into_any_element(),
        ),
    );
    let c3 = tier_well(
        IconName::Database,
        "L2 不可变事件日志",
        format!("{} 条事件", ov.total_events),
        format!(
            "SQLite WAL + FTS5 Bigram · {} 表 · {}",
            app.snapshot.schema_tables.len(),
            format_bytes(ov.db_size_bytes)
        ),
        None,
    );

    let grid = if compact {
        v_flex().w_full().gap(px(8.)).child(c1).child(c2).child(c3)
    } else {
        h_flex().w_full().items_stretch().gap(px(10.)).child(c1).child(c2).child(c3)
    };

    v_flex().w_full().pb(px(12.)).gap(px(8.)).child(grid).child(
        div()
            .text_size(px(FONT_CAPTION))
            .text_color(rgb(INK_MUTED))
            .child("来源：自动提炼 · 对话「记住」· MCP 沉淀"),
    )
}

fn render_dev_sql(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let mut wrap = v_flex().w_full().min_w_0().gap(px(8.)).child(
        h_flex()
            .w_full()
            .items_center()
            .gap(px(8.))
            .flex_wrap()
            .child(
                div().flex_1().min_w(px(260.)).child(
                    Input::new(&app.sql_query_input)
                        .h(px(30.))
                        .aria_label("只读 SQL 查询"),
                ),
            )
            .child(action_btn(
                "dv-sql-run",
                "运行",
                BtnKind::Primary,
                Some(IconName::Database),
                true,
                false,
                cx.listener(|this, _, _, cx| {
                    this.run_readonly_sql(cx);
                }),
            ))
            .child(action_btn(
                "dv-sql-test-del",
                "测试 DELETE 拦截",
                BtnKind::Secondary,
                Some(IconName::ShieldCheck),
                true,
                false,
                cx.listener(|this, _, window, cx| {
                    this.test_sql_write_rejection(window, cx);
                }),
            )),
    );

    if let Some(ref err) = app.sql_error {
        wrap = wrap
            .child(notice_banner(
                IconName::CircleX,
                PillTone::Rose,
                humanize_sql_error(err),
            ))
            .child(
                h_flex().child(action_btn(
                    "dv-sql-restore",
                    "恢复安全示例查询",
                    BtnKind::Secondary,
                    None,
                    true,
                    false,
                    cx.listener(|this, _, window, cx| {
                        this.restore_sample_sql(window, cx);
                    }),
                )),
            );
    }

    if let Some(ref res) = app.sql_result {
        let mut table = v_flex()
            .id("sql-result-scroll")
            .w_full()
            .rounded(px(8.))
            .bg(rgb(BG_CARD))
            .border_1()
            .border_color(rgb(BORDER))
            .overflow_x_scrollbar();

        // Header row
        let mut head = h_flex()
            .w_full()
            .bg(rgb(BG_WELL))
            .border_b_1()
            .border_color(rgb(BORDER))
            .px(px(10.))
            .py(px(6.))
            .gap(px(12.));
        for col in &res.columns {
            head = head.child(
                div()
                    .flex_1()
                    .min_w(px(96.))
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(INK_2))
                    .child(col.clone()),
            );
        }
        table = table.child(head);

        for (r_idx, r) in res.rows.iter().enumerate() {
            let mut tr = h_flex()
                .w_full()
                .bg(rgb(if r_idx % 2 == 1 { BG_SOFT } else { BG_CARD }))
                .border_b_1()
                .border_color(rgb(BORDER_SOFT))
                .px(px(10.))
                .py(px(5.))
                .gap(px(12.));
            for val in r {
                tr = tr.child(
                    div()
                        .flex_1()
                        .min_w(px(96.))
                        .truncate()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_BODY))
                        .text_color(rgb(INK))
                        .child(val.clone()),
                );
            }
            table = table.child(tr);
        }

        wrap = wrap
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(INK_MUTED))
                    .child(format_sql_meta(res)),
            )
            .child(table);
    }

    wrap
}

fn render_dev_mcp(
    app: &MemoryRecallApp,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let mut wrap = v_flex().gap(px(8.)).child(
        h_flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .text_color(rgb(INK_MUTED))
                    .child("最近 MCP 工具调用记录（来自本地 SQLite）"),
            )
            .child(action_btn(
                "dv-mcp-refresh",
                "刷新",
                BtnKind::Secondary,
                Some(IconName::RefreshCw),
                true,
                false,
                cx.listener(|this, _, _, cx| {
                    this.reload_snapshot(cx);
                }),
            )),
    );

    if app.snapshot.mcp_traces.is_empty() {
        wrap = wrap.child(
            tonal_well()
                .bg(rgb(BG_SOFT))
                .child(
                    div()
                        .text_size(px(FONT_UI_SM))
                        .text_color(rgb(INK_MUTED))
                        .child("暂无 MCP 调用记录。接入 Agent 并在会话中调用 memory_* 工具后将在此实时显示。"),
                ),
        );
        return wrap;
    }

    let mut table = v_flex()
        .id("mcp-traces-scroll")
        .w_full()
        .rounded(px(8.))
        .bg(rgb(BG_CARD))
        .border_1()
        .border_color(rgb(BORDER))
        .overflow_x_scrollbar()
        .child(
            h_flex()
                .w_full()
                .bg(rgb(BG_WELL))
                .border_b_1()
                .border_color(rgb(BORDER))
                .px(px(10.))
                .py(px(6.))
                .gap(px(10.))
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(INK_2))
                .child(div().w(px(68.)).flex_shrink_0().child("时间"))
                .child(div().w(px(110.)).flex_shrink_0().child("项目"))
                .child(div().w(px(148.)).flex_shrink_0().child("Tool"))
                .child(div().flex_1().min_w(px(160.)).child("参数 / 结果摘要"))
                .child(div().w(px(58.)).flex_shrink_0().child("耗时")),
        );

    for (idx, tr) in app.snapshot.mcp_traces.iter().take(20).enumerate() {
        table = table.child(
            h_flex()
                .w_full()
                .bg(rgb(if idx % 2 == 1 { BG_SOFT } else { BG_CARD }))
                .border_b_1()
                .border_color(rgb(BORDER_SOFT))
                .px(px(10.))
                .py(px(5.))
                .gap(px(10.))
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(if tr.is_error { ROSE } else { INK }))
                .child(
                    div()
                        .w(px(68.))
                        .flex_shrink_0()
                        .text_color(rgb(INK_MUTED))
                        .child(short_hhmmss(&tr.created_at)),
                )
                .child(
                    div()
                        .w(px(110.))
                        .flex_shrink_0()
                        .truncate()
                        .child(tr.project.clone().unwrap_or_else(|| "—".into())),
                )
                .child(
                    div()
                        .w(px(148.))
                        .flex_shrink_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(tr.tool_name.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(160.))
                        .truncate()
                        .text_color(rgb(if tr.is_error { ROSE } else { INK_2 }))
                        .child(format!("{} → {}", tr.args_json, tr.result_summary)),
                )
                .child(
                    div()
                        .w(px(58.))
                        .flex_shrink_0()
                        .text_color(rgb(INK_MUTED))
                        .child(format!("{}ms", tr.duration_ms)),
                ),
        );
    }

    wrap.child(table)
}
