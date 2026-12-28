//! Connect Agents — 中枢总线扩展坞 (Scheme 4).
//!
//! Single-page workbench: a top bus card with a horizontal cartridge rail (every local Agent
//! sits on one optical bus line), and a bottom control deck that morphs between an empty
//! onboarding card, a single-cartridge console, and a linked batch dispatch deck. The deck is
//! driven by the real `AgentConnectStatus` capabilities (no fabricated latency / hit counters),
//! while the live ping result feeds real measured round-trip latency.

use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::skeleton::Skeleton;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{h_flex, v_flex, Disableable, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use memory_core::{AgentConnectStatus, ConnectScope};

use crate::app::MemoryRecallApp;
use crate::state::{agent_has_broken_wiring, is_agent_wired, ConnectFilter};
use crate::theme::{
    action_btn, agent_brand_icon, agent_chip_colors, agent_dot_color, agent_short_name, brand_mark,
    empty_state_card, icon_action_btn, is_dark_mode, notice_banner, pal, pill, spinner_action_btn,
    BtnKind, PillTone, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_BODY, FONT_MONO_META,
    FONT_SECTION_TITLE, FONT_UI_SM, MONO_FONT, SPACE_1, SPACE_2, SPACE_3, SPACE_6, SPACE_CARD,
    SPACE_GROUP, SPACE_INLINE, SPACE_PAGE, SPACE_PAGE_COMPACT, SPACE_SECTION, SPACE_WELL,
};

fn solid_fg() -> u32 {
    if is_dark_mode() {
        0xf8fafc
    } else {
        pal().bg_card
    }
}

fn is_mcp_healthy(ag: &AgentConnectStatus) -> bool {
    ag.mcp_configured && ag.mcp_binary_valid
}

fn is_hook_healthy(ag: &AgentConnectStatus) -> bool {
    ag.hook_enabled && ag.hook_binary_valid && ag.hook_prereq_warning.is_none()
}

fn is_capture_only(ag: &AgentConnectStatus) -> bool {
    ag.detected && !ag.mcp_supported && !ag.skill_supported && !ag.hook_supported
}

fn is_online(ag: &AgentConnectStatus) -> bool {
    ag.detected
}

fn matches_filter(ag: &AgentConnectStatus, filter: ConnectFilter) -> bool {
    match filter {
        ConnectFilter::All => true,
        ConnectFilter::Online => ag.detected,
        ConnectFilter::Pending => ag.detected && !is_agent_wired(ag),
        ConnectFilter::NotInstalled => !ag.detected,
    }
}

// ---------------------------------------------------------------------------
// Small building blocks
// ---------------------------------------------------------------------------

fn filter_seg(
    id: &'static str,
    label: String,
    count: usize,
    active: bool,
    filter: ConnectFilter,
    cx: &mut Context<MemoryRecallApp>,
) -> Stateful<Div> {
    let p = pal();
    div()
        .id(id)
        .h(px(24.))
        .px(px(SPACE_2))
        .rounded_full()
        .flex()
        .items_center()
        .gap(px(SPACE_INLINE))
        .cursor_pointer()
        .border_1()
        .border_color(if active {
            rgb(p.indigo)
        } else {
            rgb(p.border_soft)
        })
        .bg(if active {
            rgb(p.indigo_soft)
        } else {
            rgb(p.bg_card)
        })
        .when(!active, |el| {
            el.hover(|s| s.border_color(rgb(pal().border_strong)))
        })
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(if active { p.indigo_meta } else { p.ink_2 }))
                .child(label),
        )
        .child(
            div()
                .text_size(px(FONT_MONO_META))
                .font_family(MONO_FONT)
                .text_color(rgb(if active { p.indigo_meta } else { p.ink_muted }))
                .child(count.to_string()),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.connect_filter = filter;
            cx.notify();
        }))
}

fn seg_btn(
    id: &'static str,
    label: String,
    active: bool,
    width: Option<f32>,
    on_click: impl Fn(&mut MemoryRecallApp, &mut Context<MemoryRecallApp>) + 'static,
    cx: &mut Context<MemoryRecallApp>,
) -> Stateful<Div> {
    let p = pal();
    div()
        .id(id)
        .h(px(26.))
        .when_some(width, |el, w| el.w(px(w)))
        .px(px(SPACE_3))
        .rounded(px(7.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .border_1()
        .border_color(if active {
            rgb(p.bg_selected)
        } else {
            rgb(p.border)
        })
        .bg(if active {
            rgb(p.bg_selected)
        } else {
            rgb(p.bg_card)
        })
        .text_size(px(FONT_UI_SM))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if active { rgb(p.ink) } else { rgb(p.ink_2) })
        .when(!active, |el| {
            el.hover(|s| s.bg(rgb(pal().bg_hover)))
        })
        .child(label)
        .on_click(cx.listener(move |this, _, _, cx| {
            on_click(this, cx);
            cx.notify();
        }))
}

fn deck_module(
    index: &'static str,
    title: String,
    desc: String,
    right: Option<AnyElement>,
    body: AnyElement,
) -> AnyElement {
    let p = pal();
    v_flex()
        .flex_1()
        .min_w(px(230.))
        .gap(px(SPACE_GROUP))
        .p(px(SPACE_WELL))
        .rounded(px(12.))
        .bg(rgb(p.bg_soft))
        .border_1()
        .border_color(rgb(p.border_soft))
        .child(
            v_flex()
                .gap(px(2.))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_2))
                        .child(
                            h_flex()
                                .items_center()
                                .gap(px(SPACE_2))
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(FONT_MONO_META))
                                        .font_family(MONO_FONT)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(p.indigo_meta))
                                        .child(index),
                                )
                                .child(
                                    div()
                                        .text_size(px(FONT_UI_SM))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(p.ink))
                                        .child(title),
                                ),
                        )
                        .when_some(right, |el, r| el.child(r)),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .line_height(px(16.))
                        .text_color(rgb(p.ink_muted))
                        .child(desc),
                ),
        )
        .child(body)
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Diff rendering helpers
// ---------------------------------------------------------------------------

fn render_diff_lines_block(id: &'static str, diff: &str) -> AnyElement {
    let p = pal();
    let mut lines = v_flex().w_full();
    for raw in diff.lines() {
        let line = raw.trim_end_matches('\r');
        let (bg, fg) = if line.starts_with('+') && !line.starts_with("+++") {
            (Some(p.diff_add_bg), p.diff_add_fg)
        } else if line.starts_with('-') && !line.starts_with("---") {
            (Some(p.diff_rem_bg), p.diff_rem_fg)
        } else if line.starts_with("### ") {
            (None, p.ink_focal)
        } else {
            (None, p.ink_2)
        };
        let mut row = div()
            .w_full()
            .px(px(SPACE_2))
            .py(px(1.))
            .rounded(px(3.))
            .font_family(MONO_FONT)
            .text_size(px(FONT_MONO_BODY))
            .text_color(rgb(fg))
            .whitespace_nowrap()
            .child(line.to_string());
        if let Some(bg) = bg {
            row = row.bg(rgb(bg));
        }
        lines = lines.child(row);
    }
    v_flex()
        .id(id)
        .w_full()
        .p(px(SPACE_WELL))
        .rounded(px(8.))
        .bg(rgb(p.bg_well))
        .border_1()
        .border_color(rgb(p.border_soft))
        .overflow_x_scrollbar()
        .child(lines)
        .into_any_element()
}

fn render_diff_skeleton(id: &'static str) -> AnyElement {
    let p = pal();
    v_flex()
        .id(id)
        .w_full()
        .gap(px(SPACE_2))
        .p(px(SPACE_WELL))
        .rounded(px(8.))
        .bg(rgb(p.bg_well))
        .border_1()
        .border_color(rgb(p.border_soft))
        .child(Skeleton::new().h(px(12.)).w(relative(0.45)).rounded(px(4.)))
        .child(Skeleton::new().h(px(12.)).w(relative(0.72)).rounded(px(4.)))
        .child(Skeleton::new().h(px(12.)).w(relative(0.36)).rounded(px(4.)))
        .child(Skeleton::new().h(px(12.)).w(relative(0.58)).rounded(px(4.)))
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Rail cartridge
// ---------------------------------------------------------------------------

fn render_slot(
    app: &MemoryRecallApp,
    ag: &AgentConnectStatus,
    is_single: bool,
    is_checked: bool,
    in_batch: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let p = pal();
    let pin_color = if is_checked {
        p.indigo
    } else if !ag.detected {
        p.border_soft
    } else {
        p.border
    };
    v_flex()
        .w(px(114.))
        .flex_shrink_0()
        .items_center()
        .child(
            div()
                .w(px(2.))
                .h(px(10.))
                .rounded_full()
                .bg(rgb(pin_color)),
        )
        .child(render_cartridge(app, ag, is_single, is_checked, in_batch, cx))
        .into_any_element()
}

fn render_cartridge(
    app: &MemoryRecallApp,
    ag: &AgentConnectStatus,
    is_single: bool,
    is_checked: bool,
    in_batch: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let p = pal();
    let fg_solid = solid_fg();
    let aid = ag.agent.clone();
    let detected = ag.detected;
    let broken = agent_has_broken_wiring(ag);
    let wired_ok = is_agent_wired(ag);
    let multi_checked = is_checked && in_batch;
    let single_sel = is_single && !multi_checked;
    let hoverable = detected && !multi_checked && !single_sel;

    let (card_bg, card_border) = if multi_checked {
        (rgb(p.indigo), rgb(p.indigo))
    } else if single_sel {
        (rgb(p.bg_selected), rgb(p.border_selected))
    } else if !detected {
        (rgb(p.bg_soft), rgb(p.border))
    } else if broken {
        (rgb(p.bg_card), rgb(p.ochre_subtle_border))
    } else {
        (rgb(p.bg_card), rgb(p.border_soft))
    };
    let name_color = if multi_checked {
        rgb(fg_solid)
    } else if !detected {
        rgb(p.ink_disabled)
    } else {
        rgb(p.ink)
    };

    // --- corner checkbox ---
    let cb_bg = if is_checked {
        if multi_checked {
            rgb(0xffffff)
        } else {
            rgb(p.indigo)
        }
    } else {
        rgb(p.bg_card)
    };
    let cb_border = if is_checked {
        if multi_checked {
            rgb(0xffffff)
        } else {
            rgb(p.indigo)
        }
    } else {
        rgb(p.border_strong)
    };
    let cb_fg = if multi_checked {
        rgb(p.indigo)
    } else {
        rgb(fg_solid)
    };
    let group_name = SharedString::from(format!("cn-card-{aid}"));
    let cb_aid = ag.agent.clone();
    let checkbox = div()
        .id(SharedString::from(format!("cn-check-{aid}")))
        .absolute()
        .top(px(6.))
        .left(px(6.))
        .size(px(16.))
        .rounded(px(4.))
        .border_1()
        .border_color(cb_border)
        .bg(cb_bg)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(!in_batch && !is_checked, |el| {
            el.opacity(0.0)
                .group_hover(group_name.clone(), |s| s.opacity(1.0))
        })
        .when(is_checked, |el| {
            el.child(Icon::new(IconName::Check).xsmall().text_color(cb_fg))
        })
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            toggle_batch_select(this, &cb_aid, cx);
        }));

    // --- top-right status dot ---
    let dot_color = if multi_checked {
        0xffffff
    } else if !detected {
        p.dot_idle
    } else if broken {
        p.ochre
    } else if is_hook_healthy(ag) || wired_ok {
        p.ok_dot
    } else {
        p.indigo_border
    };

    // --- logo tile ---
    let (chip_bg, chip_fg, chip_border) = agent_chip_colors(&ag.agent);
    let logo = div()
        .size(px(32.))
        .rounded(px(10.))
        .border_1()
        .border_color(if multi_checked {
            rgb(0xffffff).opacity(0.22)
        } else {
            rgb(chip_border)
        })
        .bg(if multi_checked {
            rgb(0xffffff).opacity(0.16)
        } else {
            rgb(chip_bg)
        })
        .flex()
        .items_center()
        .justify_center()
        .child(agent_brand_icon(
            &ag.agent,
            18.,
            Hsla::from(rgb(if multi_checked { fg_solid } else { chip_fg })),
        ));

    // --- status/latency line ---
    let latency = app.connect_latency_ms.get(&ag.agent).copied();
    let (status_text, status_color) = if !detected {
        (
            t!("connect.not_installed").into_owned(),
            if multi_checked {
                rgb(fg_solid).opacity(0.78)
            } else {
                rgb(p.ink_disabled)
            },
        )
    } else if let Some(ms) = latency {
        (
            format!("{ms}ms"),
            if multi_checked {
                rgb(fg_solid).opacity(0.82)
            } else {
                rgb(p.ink_muted)
            },
        )
    } else if broken {
        (
            t!("connect.status_broken").into_owned(),
            if multi_checked {
                rgb(fg_solid).opacity(0.82)
            } else {
                rgb(p.ochre)
            },
        )
    } else if wired_ok {
        (
            t!("connect.status_connected").into_owned(),
            if multi_checked {
                rgb(fg_solid).opacity(0.82)
            } else {
                rgb(p.ok)
            },
        )
    } else if is_capture_only(ag) {
        (
            t!("connect.local_capture_only").into_owned(),
            if multi_checked {
                rgb(fg_solid).opacity(0.82)
            } else {
                rgb(p.teal)
            },
        )
    } else {
        (
            t!("connect.needs_setup").into_owned(),
            if multi_checked {
                rgb(fg_solid).opacity(0.78)
            } else {
                rgb(p.ink_muted)
            },
        )
    };

    // --- hooks micro badge ---
    let mut badges = h_flex()
        .w_full()
        .h(px(14.))
        .items_center()
        .justify_center()
        .gap(px(SPACE_INLINE));
    if detected && ag.hook_supported {
        let hooks_on = ag.hook_enabled;
        let (h_bg, h_fg, h_border) = if multi_checked {
            (
                rgb(0xffffff).opacity(0.16),
                rgb(fg_solid),
                rgb(0xffffff).opacity(0.24),
            )
        } else if hooks_on {
            (rgb(p.ok_soft), rgb(p.ok_meta), rgb(p.ok_border))
        } else {
            (rgb(p.bg_well), rgb(p.ink_muted), rgb(p.border_soft))
        };
        badges = badges.child(
            div()
                .h(px(16.))
                .px(px(4.))
                .rounded(px(4.))
                .border_1()
                .border_color(h_border)
                .bg(h_bg)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(FONT_MONO_META))
                .font_family(MONO_FONT)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(h_fg)
                .child(if hooks_on { "H" } else { "h" }),
        );
    }

    let name = agent_short_name(&ag.agent);
    let click_aid = ag.agent.clone();
    let card = div()
        .id(SharedString::from(format!("cn-card-{aid}")))
        .group(group_name)
        .relative()
        .w_full()
        .flex_shrink_0()
        .px(px(SPACE_2))
        .pt(px(SPACE_3))
        .pb(px(SPACE_2))
        .rounded(px(12.))
        .border_1()
        .border_color(card_border)
        .bg(card_bg)
        .cursor_pointer()
        .when(!detected && !multi_checked, |el| el.border_dashed())
        .when(hoverable, |el| {
            el.hover(|s| s.border_color(rgb(pal().indigo_border)))
        })
        .child(checkbox)
        .child(
            div()
                .absolute()
                .top(px(7.))
                .right(px(7.))
                .size(px(6.))
                .rounded_full()
                .bg(rgb(dot_color)),
        )
        .child(
            v_flex()
                .w_full()
                .items_center()
                .gap(px(SPACE_1))
                .child(logo)
                .child(
                    div()
                        .w_full()
                        .text_center()
                        .truncate()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(name_color)
                        .child(name),
                )
                .child(
                    div()
                        .w_full()
                        .text_center()
                        .truncate()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(status_color)
                        .child(status_text),
                )
                .child(badges),
        )
        .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
            let mods = ev.modifiers();
            let cmd = mods.control || mods.platform || mods.shift;
            if this.connect_batch_mode || cmd {
                toggle_batch_select(this, &click_aid, cx);
            } else {
                this.connect_agent_id = click_aid.clone();
                this.connect_ping = None;
                this.connect_diff_open = false;
                this.refresh_connect_preview(cx);
                cx.notify();
            }
        }));
    card.into_any_element()
}

fn toggle_batch_select(
    this: &mut MemoryRecallApp,
    agent: &str,
    cx: &mut Context<MemoryRecallApp>,
) {
    this.connect_batch_mode = true;
    if this.connect_batch_selected.contains(agent) {
        this.connect_batch_selected.remove(agent);
    } else {
        this.connect_batch_selected.insert(agent.to_string());
    }
    this.connect_batch_diff = None;
    this.connect_batch_diff_loading = false;
    if this.connect_batch_selected.len() == 1 {
        let only = this.connect_batch_selected.iter().next().cloned().unwrap_or_default();
        this.connect_agent_id = only;
        this.connect_ping = None;
        this.refresh_connect_preview(cx);
    }
    cx.notify();
}

// ---------------------------------------------------------------------------
// Top bus card
// ---------------------------------------------------------------------------

fn render_bus_card(
    app: &MemoryRecallApp,
    agents: &[AgentConnectStatus],
    in_batch: bool,
    single_agent: Option<&AgentConnectStatus>,
    filtered: &[&AgentConnectStatus],
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let p = pal();
    let total_count = agents.len();
    let active_count = agents.iter().filter(|a| is_online(a)).count();
    let online_detected: Vec<String> = agents
        .iter()
        .filter(|a| a.detected)
        .map(|a| a.agent.clone())
        .collect();
    let hooks_off_agents: Vec<String> = agents
        .iter()
        .filter(|a| a.detected && a.hook_supported && !a.hook_enabled)
        .map(|a| a.agent.clone())
        .collect();
    let skill_pending: Vec<String> = agents
        .iter()
        .filter(|a| a.detected && a.skill_supported && !a.skill_installed)
        .map(|a| a.agent.clone())
        .collect();
    let skill_update_count = skill_pending.len();
    let selected_count = app.connect_batch_selected.len();

    let glow = if in_batch && selected_count >= 2 {
        p.indigo
    } else if let Some(ag) = single_agent {
        agent_dot_color(&ag.agent)
    } else {
        p.indigo_border
    };

    // --- Row 1: hub identity + quick actions ---
    let batch_label = if selected_count > 0 {
        t!("connect.bus_batch_mode_n", count = selected_count).into_owned()
    } else {
        t!("connect.bus_batch_mode").into_owned()
    };
    let expand_label = if app.connect_rail_expanded {
        t!("connect.bus_collapse").into_owned()
    } else {
        t!("connect.bus_expand", count = total_count).into_owned()
    };

    let skill_pill: AnyElement = if skill_update_count > 0 {
        let pending = skill_pending.clone();
        div()
            .id("cn-bus-skill-pill")
            .cursor_pointer()
            .child(pill(
                t!("connect.bus_skill_pill", count = skill_update_count).into_owned(),
                PillTone::Ochre,
            ))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.connect_batch_mode = true;
                this.connect_batch_selected = pending.iter().cloned().collect();
                this.connect_batch_diff = None;
                this.connect_batch_diff_loading = false;
                if this.connect_batch_selected.len() == 1 {
                    let only = this.connect_batch_selected.iter().next().cloned().unwrap_or_default();
                    this.connect_agent_id = only;
                    this.refresh_connect_preview(cx);
                }
                cx.notify();
            }))
            .into_any_element()
    } else {
        div().into_any_element()
    };

    let row1 = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .flex_wrap()
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .flex_wrap()
                .child(brand_mark(26.))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.ink))
                        .child(t!("connect.bus_heading").into_owned()),
                )
                .child(pill(
                    t!("connect.bus_online", active = active_count, total = total_count).into_owned(),
                    PillTone::Ok,
                ))
                .when(skill_update_count > 0, |el| el.child(skill_pill)),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .flex_wrap()
                .child(action_btn(
                    "cn-bus-batch-mode",
                    batch_label,
                    if app.connect_batch_mode || in_batch {
                        BtnKind::Primary
                    } else {
                        BtnKind::Secondary
                    },
                    Some(IconName::List),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        if this.connect_batch_mode || !this.connect_batch_selected.is_empty() {
                            this.connect_batch_mode = false;
                            this.connect_batch_selected.clear();
                            this.connect_batch_diff = None;
                            this.connect_batch_diff_loading = false;
                        } else {
                            this.connect_batch_mode = true;
                        }
                        cx.notify();
                    }),
                ))
                .child(action_btn(
                    "cn-bus-expand",
                    expand_label,
                    BtnKind::Secondary,
                    Some(if app.connect_rail_expanded {
                        IconName::Minimize2
                    } else {
                        IconName::Maximize2
                    }),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.connect_rail_expanded = !this.connect_rail_expanded;
                        cx.notify();
                    }),
                ))
                .child(spinner_action_btn(
                    "cn-bus-ping-all",
                    t!("connect.bus_all_ping").into_owned(),
                    BtnKind::Secondary,
                    Some(IconName::Zap),
                    true,
                    app.connect_batch_pinging,
                    false,
                    cx.listener(|this, _, _, cx| this.test_batch_connections(false, cx)),
                ))
                .child(action_btn(
                    "cn-bus-scan",
                    t!("connect.bus_scan").into_owned(),
                    BtnKind::Secondary,
                    Some(IconName::RefreshCw),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.reload_snapshot(cx);
                        if let Some(ag) = this
                            .snapshot
                            .connect_agents
                            .iter()
                            .find(|a| a.agent == this.connect_agent_id && a.detected)
                        {
                            let _ = ag;
                            this.refresh_connect_preview(cx);
                        }
                        this.show_toast(t!("connect.refreshed_toast").into_owned(), cx);
                    }),
                )),
        );

    // --- Row 2: filter pills + quick select ---
    let all_count = agents.len();
    let not_installed_count = agents.iter().filter(|a| !a.detected).count();
    let pending_count = agents
        .iter()
        .filter(|a| a.detected && !is_agent_wired(a))
        .count();
    let online_count = agents.iter().filter(|a| a.detected).count();

    let filter_row = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_2))
        .flex_wrap()
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_1))
                .flex_wrap()
                .child(filter_seg(
                    "cn-f-all",
                    t!("connect.bus_filter_all").into_owned(),
                    all_count,
                    app.connect_filter == ConnectFilter::All,
                    ConnectFilter::All,
                    cx,
                ))
                .child(filter_seg(
                    "cn-f-online",
                    t!("connect.bus_filter_online").into_owned(),
                    online_count,
                    app.connect_filter == ConnectFilter::Online,
                    ConnectFilter::Online,
                    cx,
                ))
                .child(filter_seg(
                    "cn-f-pending",
                    t!("connect.bus_filter_pending").into_owned(),
                    pending_count,
                    app.connect_filter == ConnectFilter::Pending,
                    ConnectFilter::Pending,
                    cx,
                ))
                .child(filter_seg(
                    "cn-f-notinstalled",
                    t!("connect.bus_filter_not_installed").into_owned(),
                    not_installed_count,
                    app.connect_filter == ConnectFilter::NotInstalled,
                    ConnectFilter::NotInstalled,
                    cx,
                )),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .flex_wrap()
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(p.ink_muted))
                        .child(t!("connect.bus_quick_select").into_owned()),
                )
                .child(action_btn(
                    "cn-q-online",
                    t!("connect.bus_quick_online", count = online_detected.len()).into_owned(),
                    BtnKind::Ghost,
                    None,
                    true,
                    online_detected.is_empty(),
                    cx.listener(move |this, _, _, cx| {
                        this.connect_batch_mode = true;
                        this.connect_batch_selected = online_detected.iter().cloned().collect();
                        this.connect_batch_diff = None;
                        this.connect_batch_diff_loading = false;
                        if this.connect_batch_selected.len() == 1 {
                            let only = this.connect_batch_selected.iter().next().cloned().unwrap_or_default();
                            this.connect_agent_id = only;
                            this.refresh_connect_preview(cx);
                        }
                        cx.notify();
                    }),
                ))
                .child(action_btn(
                    "cn-q-hooks-off",
                    t!("connect.bus_quick_hooks_off").into_owned(),
                    BtnKind::Ghost,
                    None,
                    true,
                    hooks_off_agents.is_empty(),
                    cx.listener(move |this, _, _, cx| {
                        this.connect_batch_mode = true;
                        this.connect_batch_selected = hooks_off_agents.iter().cloned().collect();
                        this.connect_batch_diff = None;
                        this.connect_batch_diff_loading = false;
                        if this.connect_batch_selected.len() == 1 {
                            let only = this.connect_batch_selected.iter().next().cloned().unwrap_or_default();
                            this.connect_agent_id = only;
                            this.refresh_connect_preview(cx);
                        }
                        cx.notify();
                    }),
                ))
                .when(in_batch, |el| {
                    el.child(action_btn(
                        "cn-q-invert",
                        t!("connect.bus_quick_invert").into_owned(),
                        BtnKind::Ghost,
                        None,
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            let ids: Vec<String> = this
                                .snapshot
                                .connect_agents
                                .iter()
                                .map(|a| a.agent.clone())
                                .collect();
                            let mut next = std::collections::BTreeSet::new();
                            for id in ids {
                                if !this.connect_batch_selected.contains(&id) {
                                    next.insert(id);
                                }
                            }
                            this.connect_batch_selected = next;
                            this.connect_batch_diff = None;
                            this.connect_batch_diff_loading = false;
                            if this.connect_batch_selected.len() == 1 {
                                let only = this.connect_batch_selected.iter().next().cloned().unwrap_or_default();
                                this.connect_agent_id = only;
                                this.refresh_connect_preview(cx);
                            }
                            cx.notify();
                        }),
                    ))
                    .child(action_btn(
                        "cn-q-exit",
                        t!("connect.bus_quick_exit").into_owned(),
                        BtnKind::Danger,
                        None,
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.connect_batch_mode = false;
                            this.connect_batch_selected.clear();
                            this.connect_batch_diff = None;
                            this.connect_batch_diff_loading = false;
                            cx.notify();
                        }),
                    ))
                })
                .when(!in_batch, |el| {
                    el.child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(p.ink_muted))
                            .child(format!("· {}", t!("connect.bus_select_hint").into_owned())),
                    )
                }),
        );

    // --- Row 3: optical bus line + cartridge rail ---
    let bus_line = v_flex()
        .w_full()
        .items_center()
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_center()
                .h(px(2.))
                .rounded_full()
                .bg(rgb(p.border_soft))
                .child(
                    div()
                        .w(px(180.))
                        .h(px(2.))
                        .rounded_full()
                        .bg(rgb(glow))
                        .opacity(0.7),
                ),
        );

    let cards_area: AnyElement = if app.connect_rail_expanded {
        h_flex()
            .w_full()
            .flex_wrap()
            .items_start()
            .gap(px(SPACE_2))
            .px(px(SPACE_1))
            .pt(px(SPACE_1))
            .children(filtered.iter().map(|ag| {
                let in_batch_card = in_batch;
                let checked = in_batch && app.connect_batch_selected.contains(&ag.agent);
                let single = !in_batch && single_agent.map(|s| s.agent == ag.agent).unwrap_or(false);
                render_slot(app, ag, single, checked, in_batch_card, cx)
            }))
            .into_any_element()
    } else {
        let left_btn = rail_arrow("cn-rail-left", IconName::ChevronLeft, -260.0, t!("connect.bus_scroll_left").into_owned(), cx);
        let right_btn = rail_arrow("cn-rail-right", IconName::ChevronRight, 260.0, t!("connect.bus_scroll_right").into_owned(), cx);
        let track = div()
            .id("cn-bus-rail")
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .overflow_y_hidden()
            .track_scroll(&app.connect_rail_scroll_handle)
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                let dx = match ev.delta {
                    ScrollDelta::Lines(pt) => pt.y * 20.0,
                    ScrollDelta::Pixels(pt) => pt.y.as_f32(),
                };
                if dx.abs() < 0.01 {
                    return;
                }
                let handle = &this.connect_rail_scroll_handle;
                let cur = handle.offset().x.as_f32();
                let max = handle.max_offset().x.as_f32();
                let next = (cur + dx).clamp(max.min(0.0), 0.0);
                if (next - cur).abs() > 0.01 {
                    handle.set_offset(Point::new(px(next), px(0.)));
                    cx.stop_propagation();
                }
            }))
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(px(SPACE_2))
                    .pb(px(SPACE_1))
                    .children(filtered.iter().map(|ag| {
                        let checked = in_batch && app.connect_batch_selected.contains(&ag.agent);
                        let single = !in_batch && single_agent.map(|s| s.agent == ag.agent).unwrap_or(false);
                        render_slot(app, ag, single, checked, in_batch, cx)
                    })),
            );
        h_flex()
            .w_full()
            .items_center()
            .gap(px(SPACE_1))
            .child(left_btn)
            .child(track)
            .child(right_btn)
            .into_any_element()
    };

    let empty_filter: Option<AnyElement> = if filtered.is_empty() {
        Some(
            v_flex()
                .w_full()
                .items_center()
                .justify_center()
                .py(px(SPACE_6))
                .gap(px(SPACE_1))
                .child(
                    div()
                        .text_size(px(FONT_UI_SM))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(p.ink_2))
                        .child(t!("connect.bus_filter_empty").into_owned()),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(p.ink_muted))
                        .child(t!("connect.empty_desc").into_owned()),
                )
                .into_any_element(),
        )
    } else {
        None
    };

    v_flex()
        .w_full()
        .gap(px(SPACE_3))
        .p(px(SPACE_CARD))
        .rounded(px(12.))
        .bg(rgb(p.bg_card))
        .border_1()
        .border_color(rgb(p.border_soft))
        .child(row1)
        .child(
            div()
                .w_full()
                .pt(px(SPACE_3))
                .border_t_1()
                .border_color(rgb(p.border_soft))
                .child(filter_row),
        )
        .child(
            v_flex()
                .w_full()
                .gap(px(SPACE_1))
                .child(bus_line)
                .when_some(empty_filter, |el, e| el.child(e))
                .when(filtered.is_empty(), |el| el)
                .when(!filtered.is_empty(), |el| el.child(cards_area)),
        )
        .into_any_element()
}

fn rail_arrow(
    id: &'static str,
    icon: IconName,
    delta: f32,
    aria_label: String,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    icon_action_btn(id, aria_label, icon, BtnKind::Secondary, false, cx.listener(move |this, _, _, cx| {
        let handle = &this.connect_rail_scroll_handle;
        let cur = handle.offset().x.as_f32();
        let max = handle.max_offset().x.as_f32();
        let next = (cur + delta).clamp(max.min(0.0), 0.0);
        handle.set_offset(Point::new(px(next), px(0.)));
        cx.notify();
    }))
    .into_any_element()
}

// ---------------------------------------------------------------------------
// Bottom deck: empty
// ---------------------------------------------------------------------------

fn render_batch_empty(
    app: &MemoryRecallApp,
    online_ids: &[String],
    online_count: usize,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let p = pal();
    let select_all_ids = online_ids.to_vec();
    v_flex()
        .w_full()
        .items_center()
        .justify_center()
        .gap(px(SPACE_GROUP))
        .p(px(SPACE_PAGE))
        .rounded(px(12.))
        .bg(rgb(p.bg_card))
        .border_1()
        .border_dashed()
        .border_color(rgb(p.border))
        .child(
            div()
                .text_size(px(FONT_CARD_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.ink_2))
                .child(t!("connect.deck_diff_empty").into_owned()),
        )
        .child(
            div()
                .text_size(px(FONT_UI_SM))
                .text_color(rgb(p.ink_muted))
                .child(t!("connect.deck_diff_empty_desc").into_owned()),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .flex_wrap()
                .justify_center()
                .child(action_btn(
                    "cn-empty-select-all",
                    t!("connect.deck_empty_select_online", count = online_count).into_owned(),
                    BtnKind::Primary,
                    Some(IconName::Check),
                    true,
                    online_count == 0,
                    cx.listener(move |this, _, _, cx| {
                        this.connect_batch_mode = true;
                        this.connect_batch_selected = select_all_ids.iter().cloned().collect();
                        this.connect_batch_diff = None;
                        this.connect_batch_diff_loading = false;
                        if this.connect_batch_selected.len() == 1 {
                            let only = this.connect_batch_selected.iter().next().cloned().unwrap_or_default();
                            this.connect_agent_id = only;
                            this.refresh_connect_preview(cx);
                        }
                        cx.notify();
                    }),
                ))
                .child(action_btn(
                    "cn-empty-view-claude",
                    t!("connect.deck_empty_view_claude").into_owned(),
                    BtnKind::Secondary,
                    Some(IconName::SquareTerminal),
                    true,
                    !app
                        .snapshot
                        .connect_agents
                        .iter()
                        .any(|a| a.agent == "claude" && a.detected),
                    cx.listener(|this, _, _, cx| {
                        if this
                            .snapshot
                            .connect_agents
                            .iter()
                            .any(|a| a.agent == "claude" && a.detected)
                        {
                            this.connect_agent_id = "claude".into();
                            this.connect_ping = None;
                            this.connect_diff_open = false;
                            this.connect_batch_mode = false;
                            this.connect_batch_selected.clear();
                            this.refresh_connect_preview(cx);
                        } else if let Some(ag) =
                            this.snapshot.connect_agents.iter().find(|a| a.agent == "claude")
                        {
                            let msg = t!(
                                "connect.agent_missing",
                                name = ag.display_name.as_str()
                            )
                            .into_owned();
                            this.show_toast(msg, cx);
                        }
                        cx.notify();
                    }),
                )),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Bottom deck: single cartridge console
// ---------------------------------------------------------------------------

fn render_single_diff_panel(
    app: &MemoryRecallApp,
    ag: &AgentConnectStatus,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let p = pal();
    let aid = ag.agent.clone();
    let preview_opt = app
        .connect_preview
        .as_ref()
        .filter(|pv| pv.agent == ag.agent && pv.scope == app.connect_scope);
    let body: AnyElement = match preview_opt {
        None => render_diff_skeleton("cn-single-diff-loading"),
        Some(pv) => match &pv.preview {
            Ok(cfg) => {
                if cfg.unified_diff.trim().is_empty() {
                    v_flex()
                        .id("cn-single-diff-empty")
                        .w_full()
                        .p(px(SPACE_WELL))
                        .rounded(px(8.))
                        .bg(rgb(p.bg_well))
                        .border_1()
                        .border_color(rgb(p.border_soft))
                        .text_size(px(FONT_UI_SM))
                        .text_color(rgb(p.ink_muted))
                        .child(t!("connect.diff_none").into_owned())
                        .into_any_element()
                } else {
                    render_diff_lines_block("cn-single-diff-lines", &cfg.unified_diff)
                }
            }
            Err(err) => notice_banner(
                IconName::CircleX,
                PillTone::Rose,
                t!("connect.preview_failed", error = err.as_str()).into_owned(),
            )
            .into_any_element(),
        },
    };
    v_flex()
        .w_full()
        .gap(px(SPACE_2))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .child(
                    div()
                        .text_size(px(FONT_UI_SM))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.ink_2))
                        .child(t!("connect.deck_single_diff").into_owned()),
                )
                .child(action_btn(
                    "cn-diff-refresh",
                    t!("connect.deck_batch_diff_refresh").into_owned(),
                    BtnKind::Ghost,
                    Some(IconName::RefreshCw),
                    true,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.connect_agent_id = aid.clone();
                        this.refresh_connect_preview(cx);
                    }),
                )),
        )
        .child(body)
        .into_any_element()
}

fn render_single_deck(
    app: &MemoryRecallApp,
    ag: &AgentConnectStatus,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let p = pal();
    let is_trae = ag.agent == "trae_cn";
    let broken = agent_has_broken_wiring(ag);
    let wired_ok = is_agent_wired(ag);
    let mcp_supported = ag.mcp_supported;
    let mcp_connected = ag.mcp_configured;
    let mcp_healthy = is_mcp_healthy(ag);
    let skill_supported = ag.skill_supported;
    let skill_installed = ag.skill_installed;
    let hook_supported = ag.hook_supported;
    let hook_enabled = ag.hook_enabled;
    let hook_healthy = is_hook_healthy(ag);

    // Undetected agent selected → minimal empty state.
    if !ag.detected {
        return v_flex()
            .w_full()
            .p(px(SPACE_CARD))
            .rounded(px(12.))
            .bg(rgb(p.bg_card))
            .border_1()
            .border_color(rgb(p.border_soft))
            .child(empty_state_card(
                IconName::Plug,
                t!("connect.agent_missing", name = ag.display_name.as_str()).into_owned(),
                ag.config_path.clone(),
                Some(
                    action_btn(
                        "cn-redetect",
                        t!("connect.redetect").into_owned(),
                        BtnKind::Secondary,
                        Some(IconName::RefreshCw),
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.reload_snapshot(cx);
                            this.show_toast(t!("connect.refreshed_toast").into_owned(), cx);
                        }),
                    )
                    .into_any_element(),
                ),
            ))
            .into_any_element();
    }

    let preview_opt = app
        .connect_preview
        .as_ref()
        .filter(|pv| pv.agent == ag.agent && pv.scope == app.connect_scope);
    let manual_text: Option<String> = preview_opt.and_then(|pv| match &pv.preview {
        Ok(cfg) => Some(cfg.proposed_content.clone()),
        Err(_) => None,
    });
    let preview_error: Option<String> = preview_opt.and_then(|pv| match &pv.preview {
        Ok(_) => None,
        Err(err) => Some(err.clone()),
    });

    let status_label = if broken {
        t!("connect.status_broken").into_owned()
    } else if mcp_supported {
        if mcp_healthy {
            t!("connect.status_connected").into_owned()
        } else if wired_ok {
            t!("connect.status_partial").into_owned()
        } else {
            t!("connect.status_pending").into_owned()
        }
    } else if is_trae {
        if hook_healthy {
            t!("connect.status_hook_active").into_owned()
        } else {
            t!("connect.status_hook_pending").into_owned()
        }
    } else {
        t!("connect.local_capture_only").into_owned()
    };
    let status_tone = if broken {
        PillTone::Ochre
    } else if mcp_supported && mcp_healthy {
        PillTone::Ok
    } else if !mcp_supported && is_trae && hook_healthy {
        PillTone::Ok
    } else if is_capture_only(ag) {
        PillTone::Teal
    } else {
        PillTone::Neutral
    };

    // --- header ---
    let (chip_bg, chip_fg, chip_border) = agent_chip_colors(&ag.agent);
    let copy_path = ag.config_path.clone();
    let header_left = h_flex()
        .items_center()
        .gap(px(SPACE_3))
        .min_w(px(240.))
        .flex_1()
        .child(
            div()
                .size(px(40.))
                .flex_shrink_0()
                .rounded(px(12.))
                .border_1()
                .border_color(rgb(chip_border))
                .bg(rgb(chip_bg))
                .flex()
                .items_center()
                .justify_center()
                .child(agent_brand_icon(&ag.agent, 22., Hsla::from(rgb(chip_fg)))),
        )
        .child(
            v_flex()
                .min_w_0()
                .gap(px(2.))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(
                            div()
                                .text_size(px(FONT_SECTION_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.ink_focal))
                                .child(ag.display_name.clone()),
                        )
                        .child(pill(status_label, status_tone)),
                )
                .child(
                    div()
                        .id("cn-copy-path")
                        .cursor_pointer()
                        .min_w_0()
                        .truncate()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(p.ink_muted))
                        .child(copy_path.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_path.clone()));
                            this.show_toast(t!("connect.copied_cfg").into_owned(), cx);
                        })),
                ),
        );

    let test_aid = ag.agent.clone();
    let test_label = if app.connect_pinging {
        t!("connect.deck_single_testing").into_owned()
    } else if let Some(ms) = app.connect_latency_ms.get(&ag.agent) {
        t!("connect.deck_single_latency", ms = *ms).into_owned()
    } else {
        t!("connect.deck_single_test").into_owned()
    };
    let write_aid = ag.agent.clone();
    let header_right = h_flex()
        .items_center()
        .gap(px(SPACE_2))
        .flex_wrap()
        .flex_shrink_0()
        .child(action_btn(
            "cn-deck-diff",
            if app.connect_diff_open {
                t!("connect.hide_diff").into_owned()
            } else {
                t!("connect.deck_single_diff").into_owned()
            },
            BtnKind::Secondary,
            Some(IconName::GitCompare),
            true,
            !mcp_supported,
            cx.listener(move |this, _, _, cx| {
                this.connect_diff_open = !this.connect_diff_open;
                if this.connect_diff_open && this.connect_preview.is_none() {
                    this.refresh_connect_preview(cx);
                }
                cx.notify();
            }),
        ))
        .child(spinner_action_btn(
            "cn-deck-test",
            test_label,
            BtnKind::Secondary,
            Some(IconName::Activity),
            true,
            app.connect_pinging,
            !mcp_supported,
            cx.listener(move |this, _, _, cx| {
                this.connect_agent_id = test_aid.clone();
                this.test_mcp_connection(cx);
            }),
        ))
        .child(spinner_action_btn(
            "cn-deck-write",
            t!("connect.deck_single_write").into_owned(),
            BtnKind::Primary,
            Some(if mcp_connected {
                IconName::Check
            } else {
                IconName::ShieldCheck
            }),
            true,
            app.connect_applying,
            app.connect_applying || !mcp_supported,
            cx.listener(move |this, _, _, cx| {
                this.apply_mcp_config(write_aid.clone(), cx);
            }),
        ));

    // --- repair banner ---
    let repair_banner: Option<AnyElement> = if broken {
        let mut issues: Vec<String> = Vec::new();
        if ag.mcp_configured && !ag.mcp_binary_valid {
            issues.push(
                t!(
                    "connect.warn_mcp_missing",
                    path = ag.mcp_binary_path.as_deref().unwrap_or("mrecall")
                )
                .into_owned(),
            );
        }
        if ag.hook_enabled && !ag.hook_binary_valid {
            issues.push(
                t!(
                    "connect.warn_hook_missing",
                    path = ag.hook_binary_path.as_deref().unwrap_or("mrecall")
                )
                .into_owned(),
            );
        }
        if let Some(warn) = ag.hook_prereq_warning.as_deref() {
            let text = match warn {
                "codex_hooks_feature_disabled" => t!("connect.warn_codex_hooks_disabled").into_owned(),
                "hook_command_unquoted_backslash" => {
                    t!("connect.warn_hook_command_unquoted_backslash").into_owned()
                }
                _ => warn.to_string(),
            };
            issues.push(text);
        }
        let repair_aid = ag.agent.clone();
        Some(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(
                    notice_banner(
                        IconName::TriangleAlert,
                        PillTone::Ochre,
                        issues.join(" · "),
                    )
                    .flex_1()
                    .min_w(px(200.)),
                )
                .child(spinner_action_btn(
                    "cn-deck-repair",
                    if app.connect_applying {
                        t!("connect.repairing").into_owned()
                    } else {
                        t!("connect.repair_btn").into_owned()
                    },
                    BtnKind::Ochre,
                    Some(IconName::RefreshCw),
                    true,
                    app.connect_applying,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.repair_agent_connection(repair_aid.clone(), cx);
                    }),
                ))
                .into_any_element(),
        )
    } else {
        None
    };

    // --- module 01: MCP channel ---
    let mcp_body: AnyElement = if !mcp_supported {
        div()
            .text_size(px(FONT_UI_SM))
            .line_height(px(17.))
            .text_color(rgb(p.teal))
            .child(if is_trae {
                t!("connect.mcp_trae_note").into_owned()
            } else {
                t!("connect.mcp_capture_note").into_owned()
            })
            .into_any_element()
    } else {
        let copy_text = manual_text.clone();
        let mcp_status_color = if mcp_healthy {
            p.ok
        } else if mcp_connected && !ag.mcp_binary_valid {
            p.ochre
        } else {
            p.ink_muted
        };
        let mcp_status_text = if mcp_connected {
            format!("● {}", t!("connect.deck_mcp_channel_written"))
        } else {
            format!("○ {}", t!("connect.deck_mcp_channel_unwritten"))
        };
        v_flex()
            .gap(px(SPACE_2))
            .child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(mcp_status_color))
                    .child(mcp_status_text),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(px(SPACE_1))
                    .flex_wrap()
                    .child(seg_btn(
                        "cn-scope-project",
                        t!("connect.scope_project").into_owned(),
                        app.connect_scope == ConnectScope::ProjectScoped,
                        Some(72.),
                        |this, cx| {
                            if this.connect_scope != ConnectScope::ProjectScoped {
                                this.connect_scope = ConnectScope::ProjectScoped;
                                this.refresh_connect_preview(cx);
                            }
                        },
                        cx,
                    ))
                    .child(seg_btn(
                        "cn-scope-all",
                        t!("connect.scope_all").into_owned(),
                        app.connect_scope == ConnectScope::FullArchive,
                        Some(72.),
                        |this, cx| {
                            if this.connect_scope != ConnectScope::FullArchive {
                                this.connect_scope = ConnectScope::FullArchive;
                                this.refresh_connect_preview(cx);
                            }
                        },
                        cx,
                    ))
                    .child(icon_action_btn(
                        "cn-copy-cfg",
                        t!("connect.copy_cfg").into_owned(),
                        IconName::Copy,
                        BtnKind::Ghost,
                        copy_text.is_none(),
                        cx.listener(move |this, _, _, cx| {
                            if let Some(text) = copy_text.clone() {
                                cx.write_to_clipboard(ClipboardItem::new_string(text));
                                this.show_toast(t!("connect.copied_cfg").into_owned(), cx);
                            }
                        }),
                    )),
            )
            .into_any_element()
    };

    // --- module 02: CLI skill ---
    let skill_body: AnyElement = if skill_supported {
        if skill_installed {
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .flex_wrap()
                .child(pill(
                    t!("connect.installed").into_owned(),
                    PillTone::Ok,
                ))
                .child(action_btn(
                    "cn-skill-btn",
                    t!("connect.deck_skill_recheck").into_owned(),
                    BtnKind::Secondary,
                    Some(IconName::RefreshCw),
                    true,
                    false,
                    cx.listener({
                        let aid = ag.agent.clone();
                        move |this, _, _, cx| this.install_agent_skill(aid.clone(), cx)
                    }),
                ))
                .into_any_element()
        } else {
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .flex_wrap()
                .child(pill(
                    t!("connect.not_installed_skill").into_owned(),
                    PillTone::Neutral,
                ))
                .child(action_btn(
                    "cn-skill-btn",
                    t!("connect.install").into_owned(),
                    BtnKind::Primary,
                    Some(IconName::Download),
                    true,
                    false,
                    cx.listener({
                        let aid = ag.agent.clone();
                        move |this, _, _, cx| this.install_agent_skill(aid.clone(), cx)
                    }),
                ))
                .into_any_element()
        }
    } else {
        div()
            .text_size(px(FONT_UI_SM))
            .text_color(rgb(p.ink_muted))
            .child(t!("connect.unsupported").into_owned())
            .into_any_element()
    };

    // --- module 03: session hooks ---
    let hooks_right: Option<AnyElement> = if hook_supported {
        let sw_aid = ag.agent.clone();
        Some(
            Switch::new("sw-cn-hooks")
                .checked(hook_enabled)
                .disabled(false)
                .color(Hsla::from(rgb(p.ok_switch)))
                .accessibility_label(t!("connect.session_hooks").into_owned())
                .on_change(cx.listener(move |this, val: &bool, _, cx| {
                    this.toggle_agent_hook(sw_aid.clone(), *val, cx);
                }))
                .into_any_element(),
        )
    } else {
        None
    };
    let hooks_body: AnyElement = if hook_supported {
        let (tone, text) = if hook_enabled && hook_healthy {
            (PillTone::Ok, t!("connect.deck_hooks_active").into_owned())
        } else if hook_enabled {
            (PillTone::Ochre, t!("connect.status_broken").into_owned())
        } else {
            (PillTone::Neutral, t!("connect.deck_hooks_pending").into_owned())
        };
        h_flex()
            .items_center()
            .gap(px(SPACE_2))
            .child(pill(text, tone))
            .into_any_element()
    } else {
        div()
            .text_size(px(FONT_UI_SM))
            .text_color(rgb(p.ink_muted))
            .child(t!("connect.unsupported").into_owned())
            .into_any_element()
    };

    let modules = h_flex()
        .w_full()
        .flex_wrap()
        .items_stretch()
        .gap(px(SPACE_2))
        .child(deck_module(
            "01",
            t!("connect.deck_mcp_channel").into_owned(),
            t!("connect.deck_mcp_desc").into_owned(),
            None,
            mcp_body,
        ))
        .child(deck_module(
            "02",
            t!("connect.deck_skill_title").into_owned(),
            t!("connect.deck_skill_desc").into_owned(),
            None,
            skill_body,
        ))
        .child(deck_module(
            "03",
            if is_trae {
                t!("connect.deck_hooks_capture_title").into_owned()
            } else {
                t!("connect.deck_hooks_title").into_owned()
            },
            if is_trae {
                t!("connect.deck_hooks_capture_desc").into_owned()
            } else {
                t!("connect.deck_hooks_desc").into_owned()
            },
            hooks_right,
            hooks_body,
        ));

    let backup_note = h_flex()
        .items_center()
        .gap(px(SPACE_INLINE))
        .text_size(px(FONT_CAPTION))
        .text_color(rgb(p.ink_muted))
        .child(Icon::new(IconName::ShieldCheck).xsmall().text_color(rgb(p.ink_muted)))
        .child(t!("connect.deck_backup_note").into_owned());

    let mut deck = v_flex()
        .w_full()
        .gap(px(SPACE_3))
        .p(px(SPACE_CARD))
        .rounded(px(12.))
        .bg(rgb(p.bg_card))
        .border_1()
        .border_color(rgb(p.border_soft))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(header_left)
                .child(header_right),
        )
        .when_some(repair_banner, |el, b| el.child(b))
        .child(modules)
        .when(app.connect_diff_open && mcp_supported, |el| {
            el.child(render_single_diff_panel(app, ag, cx))
        })
        .child(backup_note);

    if let Some(ping) = &app.connect_ping {
        if !ping.ok {
            let msg = if let Some(err) = ping.error.as_deref() {
                t!("connect.ping_failed", error = err).into_owned()
            } else {
                t!("connect.ping_timeout").into_owned()
            };
            deck = deck.child(notice_banner(IconName::TriangleAlert, PillTone::Ochre, msg));
        }
    }
    if let Some(err) = preview_error {
        deck = deck.child(notice_banner(
            IconName::CircleX,
            PillTone::Rose,
            t!("connect.preview_failed", error = err).into_owned(),
        ));
    }
    deck.into_any_element()
}

// ---------------------------------------------------------------------------
// Bottom deck: linked batch console
// ---------------------------------------------------------------------------

fn render_batch_deck(
    app: &MemoryRecallApp,
    selected_agents: &[&AgentConnectStatus],
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let p = pal();
    let count = selected_agents.len();
    let detected = selected_agents.iter().filter(|a| a.detected).count();
    let mcp_applicable = selected_agents
        .iter()
        .filter(|a| a.detected && a.mcp_supported)
        .count();
    let skill_applicable = selected_agents
        .iter()
        .filter(|a| a.detected && a.skill_supported)
        .count();
    let skill_missing = selected_agents
        .iter()
        .filter(|a| a.detected && a.skill_supported && !a.skill_installed)
        .count();
    let skill_installed = skill_applicable.saturating_sub(skill_missing);
    let hook_applicable = selected_agents
        .iter()
        .filter(|a| a.detected && a.hook_supported)
        .count();
    let hooks_enabled = selected_agents
        .iter()
        .filter(|a| a.detected && a.hook_supported && a.hook_enabled)
        .count();
    let hooks_disabled = hook_applicable.saturating_sub(hooks_enabled);
    let hooks_unsupported = count.saturating_sub(hook_applicable);

    let effective_scope = app.connect_batch_scope.unwrap_or(ConnectScope::FullArchive);
    let mut global_count = 0usize;
    let mut project_count = 0usize;
    for ag in selected_agents.iter().filter(|a| a.detected && a.mcp_supported) {
        let is_project = match app.connect_batch_scope {
            Some(scope) => scope == ConnectScope::ProjectScoped,
            None => ag.configured_scope.as_deref() == Some("project_scoped"),
        };
        if is_project {
            project_count += 1;
        } else {
            global_count += 1;
        }
    }
    let skip_count = count.saturating_sub(mcp_applicable);

    // --- avatars ---
    let mut avatars = h_flex().items_center();
    for (i, ag) in selected_agents.iter().take(5).enumerate() {
        let (bg, fg, _brd) = agent_chip_colors(&ag.agent);
        avatars = avatars.child(
            div()
                .size(px(30.))
                .flex_shrink_0()
                .rounded(px(9.))
                .bg(rgb(bg))
                .border_2()
                .border_color(rgb(p.bg_card))
                .when(i > 0, |el| el.ml(px(-8.)))
                .flex()
                .items_center()
                .justify_center()
                .child(agent_brand_icon(&ag.agent, 16., Hsla::from(rgb(fg)))),
        );
    }
    if count > 5 {
        avatars = avatars.child(
            div()
                .h(px(30.))
                .px(px(SPACE_2))
                .ml(px(-8.))
                .rounded(px(9.))
                .bg(rgb(p.indigo_soft))
                .border_2()
                .border_color(rgb(p.bg_card))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.indigo_meta))
                .child(format!("+{}", count - 5)),
        );
    }

    let names = selected_agents
        .iter()
        .map(|a| a.display_name.clone())
        .collect::<Vec<_>>()
        .join(" · ");

    let header_left = h_flex()
        .items_start()
        .gap(px(SPACE_3))
        .min_w(px(240.))
        .flex_1()
        .child(avatars)
        .child(
            v_flex()
                .min_w_0()
                .gap(px(2.))
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .flex_wrap()
                        .child(
                            div()
                                .text_size(px(FONT_CARD_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.ink_focal))
                                .child(t!("connect.deck_batch_title").into_owned()),
                        )
                        .child(pill(
                            t!("connect.deck_batch_linked", count = count).into_owned(),
                            PillTone::Accent,
                        )),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(p.ink_muted))
                        .child(names),
                ),
        );

    let header_right = h_flex()
        .items_center()
        .gap(px(SPACE_2))
        .flex_wrap()
        .flex_shrink_0()
        .child(spinner_action_btn(
            "cn-batch-diff",
            t!("connect.deck_batch_merge_diff", count = mcp_applicable).into_owned(),
            BtnKind::Secondary,
            Some(IconName::GitCompare),
            true,
            app.connect_batch_diff_loading,
            mcp_applicable == 0,
            cx.listener(move |this, _, _, cx| {
                if this.connect_batch_diff.is_some() && !this.connect_batch_diff_loading {
                    this.connect_batch_diff = None;
                    this.connect_batch_diff_loading = false;
                    cx.notify();
                } else {
                    this.refresh_batch_diff(cx);
                }
            }),
        ))
        .child(spinner_action_btn(
            "cn-batch-ping",
            if app.connect_batch_pinging {
                t!("connect.deck_batch_pinging").into_owned()
            } else {
                t!("connect.deck_batch_ping", count = mcp_applicable).into_owned()
            },
            BtnKind::Secondary,
            Some(IconName::Zap),
            true,
            app.connect_batch_pinging,
            mcp_applicable == 0,
            cx.listener(|this, _, _, cx| this.test_batch_connections(true, cx)),
        ))
        .child(spinner_action_btn(
            "cn-batch-write",
            t!("connect.deck_batch_write", count = detected).into_owned(),
            BtnKind::Primary,
            Some(IconName::Check),
            true,
            app.connect_batch_running,
            detected == 0,
            cx.listener(|this, _, _, cx| this.open_batch_connect_modal(cx)),
        ));

    // --- module 01: batch MCP ---
    let batch_mcp_body = v_flex()
        .gap(px(SPACE_2))
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_INLINE))
                .flex_wrap()
                .child(pill(
                    t!("connect.deck_batch_chip_global", count = global_count).into_owned(),
                    PillTone::Neutral,
                ))
                .child(pill(
                    t!("connect.deck_batch_chip_project", count = project_count).into_owned(),
                    PillTone::Neutral,
                ))
                .child(pill(
                    t!("connect.deck_batch_chip_skip", count = skip_count).into_owned(),
                    PillTone::Neutral,
                )),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_INLINE))
                .flex_wrap()
                .child(seg_btn(
                    "cn-bmcp-project",
                    t!("connect.deck_batch_btn_project").into_owned(),
                    app.connect_batch_scope == Some(ConnectScope::ProjectScoped),
                    None,
                    |this, _cx| {
                        this.connect_batch_scope = Some(ConnectScope::ProjectScoped);
                        this.connect_batch_diff = None;
                        this.connect_batch_diff_loading = false;
                    },
                    cx,
                ))
                .child(seg_btn(
                    "cn-bmcp-global",
                    t!("connect.deck_batch_btn_global").into_owned(),
                    app.connect_batch_scope == Some(ConnectScope::FullArchive),
                    None,
                    |this, _cx| {
                        this.connect_batch_scope = Some(ConnectScope::FullArchive);
                        this.connect_batch_diff = None;
                        this.connect_batch_diff_loading = false;
                    },
                    cx,
                ))
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .text_color(rgb(p.ink_muted))
                        .child(
                            t!(
                                "connect.deck_batch_support",
                                supported = mcp_applicable,
                                total = count
                            )
                            .into_owned(),
                        ),
                ),
        )
        .into_any_element();

    // --- module 02: batch skill ---
    let batch_skill_body = v_flex()
        .gap(px(SPACE_2))
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_INLINE))
                .flex_wrap()
                .child(pill(
                    t!(
                        "connect.deck_batch_chip_installed",
                        count = skill_installed
                    )
                    .into_owned(),
                    if skill_missing == 0 && skill_applicable > 0 {
                        PillTone::Ok
                    } else {
                        PillTone::Neutral
                    },
                ))
                .child(pill(
                    t!("connect.deck_batch_chip_missing", count = skill_missing).into_owned(),
                    if skill_missing > 0 {
                        PillTone::Ochre
                    } else {
                        PillTone::Neutral
                    },
                )),
        )
        .child(spinner_action_btn(
            "cn-bskill-sync",
            if skill_missing > 0 {
                t!("connect.deck_batch_skill_sync", count = skill_missing).into_owned()
            } else {
                t!("connect.deck_batch_skill_all_ready").into_owned()
            },
            if skill_missing > 0 {
                BtnKind::Ochre
            } else {
                BtnKind::Secondary
            },
            Some(if skill_missing > 0 {
                IconName::Download
            } else {
                IconName::RefreshCw
            }),
            true,
            app.connect_batch_running,
            skill_applicable == 0 || skill_missing == 0,
            cx.listener(|this, _, _, cx| this.sync_batch_skills(cx)),
        ))
        .into_any_element();

    // --- module 03: batch hooks ---
    let batch_hooks_body = v_flex()
        .gap(px(SPACE_2))
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_INLINE))
                .flex_wrap()
                .child(pill(
                    t!("connect.deck_batch_chip_enabled", count = hooks_enabled).into_owned(),
                    if hooks_enabled > 0 && hooks_disabled == 0 {
                        PillTone::Ok
                    } else {
                        PillTone::Neutral
                    },
                ))
                .child(pill(
                    t!("connect.deck_batch_chip_disabled", count = hooks_disabled).into_owned(),
                    PillTone::Neutral,
                ))
                .child(pill(
                    t!(
                        "connect.deck_batch_chip_unsupported",
                        count = hooks_unsupported
                    )
                    .into_owned(),
                    PillTone::Neutral,
                )),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_INLINE))
                .flex_wrap()
                .child(action_btn(
                    "cn-bhooks-on",
                    t!("connect.deck_batch_hooks_enable").into_owned(),
                    if hook_applicable > 0 && hooks_disabled == 0 {
                        BtnKind::Ok
                    } else {
                        BtnKind::Secondary
                    },
                    None,
                    true,
                    app.connect_batch_running || hooks_disabled == 0,
                    cx.listener(|this, _, _, cx| this.set_batch_hooks(true, cx)),
                ))
                .child(action_btn(
                    "cn-bhooks-off",
                    t!("connect.deck_batch_hooks_disable").into_owned(),
                    if hook_applicable > 0 && hooks_enabled == 0 {
                        BtnKind::Ok
                    } else {
                        BtnKind::Secondary
                    },
                    None,
                    true,
                    app.connect_batch_running || hooks_enabled == 0,
                    cx.listener(|this, _, _, cx| this.set_batch_hooks(false, cx)),
                )),
        )
        .into_any_element();

    let modules = h_flex()
        .w_full()
        .flex_wrap()
        .items_stretch()
        .gap(px(SPACE_2))
        .child(deck_module(
            "01",
            t!("connect.deck_batch_mcp_title").into_owned(),
            t!("connect.deck_batch_mcp_desc").into_owned(),
            None,
            batch_mcp_body,
        ))
        .child(deck_module(
            "02",
            t!("connect.deck_batch_skill_title").into_owned(),
            t!("connect.deck_batch_skill_desc").into_owned(),
            None,
            batch_skill_body,
        ))
        .child(deck_module(
            "03",
            t!("connect.deck_batch_hooks_title").into_owned(),
            t!("connect.deck_batch_hooks_desc").into_owned(),
            None,
            batch_hooks_body,
        ));

    let mut deck = v_flex()
        .w_full()
        .gap(px(SPACE_3))
        .p(px(SPACE_CARD))
        .rounded(px(12.))
        .bg(rgb(p.bg_card))
        .border_2()
        .border_color(rgb(p.indigo_border))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(header_left)
                .child(header_right),
        )
        .child(modules)
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_INLINE))
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(p.ink_muted))
                .child(Icon::new(IconName::ShieldCheck).xsmall().text_color(rgb(p.ink_muted)))
                .child(t!("connect.batch_backup_note").into_owned()),
        );

    // Batch merged diff panel
    if app.connect_batch_diff_loading {
        deck = deck.child(
            v_flex()
                .w_full()
                .gap(px(SPACE_2))
                .child(
                    div()
                        .text_size(px(FONT_UI_SM))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.ink_2))
                        .child(t!("connect.deck_batch_diff_title").into_owned()),
                )
                .child(render_diff_skeleton("cn-batch-diff-loading")),
        );
    } else if let Some(result) = &app.connect_batch_diff {
        let scope_label = if effective_scope == ConnectScope::ProjectScoped {
            t!("connect.scope_project").into_owned()
        } else {
            t!("connect.scope_all").into_owned()
        };
        let batch_diff_title = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(SPACE_2))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(SPACE_2))
                    .child(
                        div()
                            .text_size(px(FONT_UI_SM))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.ink_2))
                            .child(t!("connect.deck_batch_diff_title").into_owned()),
                    )
                    .child(pill(
                        t!("connect.deck_batch_diff_scope", scope = scope_label).into_owned(),
                        PillTone::Accent,
                    )),
            )
            .child(action_btn(
                "cn-batch-diff-refresh",
                t!("connect.deck_batch_diff_refresh").into_owned(),
                BtnKind::Ghost,
                Some(IconName::RefreshCw),
                true,
                false,
                cx.listener(|this, _, _, cx| this.refresh_batch_diff(cx)),
            ));
        let body: AnyElement = match result {
            Ok(text) => {
                if text.trim().is_empty() {
                    div()
                        .text_size(px(FONT_UI_SM))
                        .text_color(rgb(p.ink_muted))
                        .child(t!("connect.diff_none").into_owned())
                        .into_any_element()
                } else {
                    render_diff_lines_block("cn-batch-diff-lines", text)
                }
            }
            Err(err) => notice_banner(
                IconName::CircleX,
                PillTone::Rose,
                t!("connect.preview_failed", error = err.as_str()).into_owned(),
            )
            .into_any_element(),
        };
        deck = deck.child(v_flex().w_full().gap(px(SPACE_2)).child(batch_diff_title).child(body));
    }

    deck.into_any_element()
}

// ---------------------------------------------------------------------------
// Entry
// ---------------------------------------------------------------------------

pub fn render_connect_view(
    app: &MemoryRecallApp,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let p = pal();
    let page_pad = if compact {
        SPACE_PAGE_COMPACT
    } else {
        SPACE_PAGE
    };
    let agents = &app.snapshot.connect_agents;

    let in_batch = app.connect_batch_mode || app.connect_batch_selected.len() >= 2;
    let selected_agents: Vec<&AgentConnectStatus> = agents
        .iter()
        .filter(|a| app.connect_batch_selected.contains(&a.agent))
        .collect();
    let single_agent: Option<&AgentConnectStatus> = agents
        .iter()
        .find(|a| a.agent == app.connect_agent_id);
    let effective_single: Option<&AgentConnectStatus> = if !in_batch {
        single_agent
    } else if selected_agents.len() == 1 {
        selected_agents.first().copied()
    } else {
        single_agent
    };

    let filtered: Vec<&AgentConnectStatus> = agents
        .iter()
        .filter(|a| matches_filter(a, app.connect_filter))
        .collect();

    let online_detected: Vec<String> = agents
        .iter()
        .filter(|a| a.detected)
        .map(|a| a.agent.clone())
        .collect();

    let bus_card = render_bus_card(
        app,
        agents,
        in_batch,
        effective_single,
        &filtered,
        cx,
    );

    let deck: AnyElement = if in_batch {
        if selected_agents.is_empty() {
            render_batch_empty(app, &online_detected, online_detected.len(), cx)
        } else if selected_agents.len() >= 2 {
            render_batch_deck(app, &selected_agents, cx)
        } else if let Some(ag) = selected_agents.first().copied() {
            render_single_deck(app, ag, cx)
        } else {
            render_batch_empty(app, &online_detected, online_detected.len(), cx)
        }
    } else if let Some(ag) = effective_single {
        render_single_deck(app, ag, cx)
    } else {
        render_batch_empty(app, &online_detected, online_detected.len(), cx)
    };

    v_flex()
        .id("connect-page-scroll")
        .size_full()
        .min_h_0()
        .min_w_0()
        .overflow_y_scrollbar()
        .bg(rgb(p.bg_canvas))
        .child(
            v_flex()
                .w_full()
                .p(px(page_pad))
                .gap(px(SPACE_SECTION))
                .child(bus_card)
                .child(deck),
        )
        .into_any_element()
}

