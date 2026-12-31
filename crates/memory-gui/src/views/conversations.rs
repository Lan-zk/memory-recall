//! View 1: Sessions & Handoff — 1+3 Fusion layout adapted natively to Mica Quiet.
//!
//! - Middle column: date-grouped IM-style session cards with brand squircle avatars,
//!   quiet live corner dots, 3px left selection bar, normalized snippets, and L1 save counts.
//! - Right column: porcelain header with clickable path copy, in-thread search hit counter,
//!   tool/system trace toggle, and saved-only filter; quiet-room two-sided chat bubbles
//!   (right glacier-blue user vs left crisp card agent) with `StyledText` inline code & search
//!   highlights, centered collapsible tool-step cards, and a bottom quick-handoff strip.

use std::collections::HashMap;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::text::{
    MarkdownExtensions, RangeHighlight, TextView, TextViewState, TextViewStyle,
};
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use memory_core::{is_synthetic_user_text, EventRecord, MemoryRecord, SessionRecord};

use crate::app::MemoryRecallApp;
use crate::state::{
    analyze_message_text, classify_tool_step, event_tool_display_text, find_ci_match_ranges,
    handoff_state_badge, is_tool_or_empty_event, parse_file_link_target, session_card_snippet,
    session_card_time_label, session_date_group_label, short_date, short_hhmm,
    shorten_display_path, summarize_turn_steps, ProjectTab, RichSpanKind, ToastTone, ToolStepKind,
};
use crate::theme::{
    action_btn, agent_brand_icon, agent_chip_colors, agent_compact_name, agent_dot_color,
    agent_short_name, empty_state_card, ghost_btn, icon_action_btn, is_dark_mode, pal, pill,
    pill_with_icon, status_dot, BtnKind, PillTone, FONT_BODY, FONT_CAPTION, FONT_CARD_TITLE,
    FONT_MONO_BODY, FONT_MONO_META, FONT_SECTION_TITLE, FONT_UI_SM, MONO_FONT, SPACE_1, SPACE_2,
    SPACE_3, SPACE_4, SPACE_GROUP, SPACE_INLINE, SPACE_PAGE, SPACE_PAGE_COMPACT, SPACE_WELL,
};

struct ReaderTurn<'a> {
    head: Vec<&'a EventRecord>,
    steps: Vec<&'a EventRecord>,
    final_msg: Option<&'a EventRecord>,
}

fn event_is_synthetic(ev: &EventRecord) -> bool {
    !is_tool_or_empty_event(ev) && ev.role == "user" && is_synthetic_user_text(&ev.content)
}

fn group_reader_turns(events: &[EventRecord]) -> Vec<ReaderTurn<'_>> {
    let mut turns: Vec<ReaderTurn> = Vec::new();
    for ev in events {
        let is_tool = is_tool_or_empty_event(ev);
        let is_synth = !is_tool && event_is_synthetic(ev);
        let asks = !is_tool && !is_synth && ev.role == "user";
        if asks {
            let needs_new = turns.last().map(|t| !t.steps.is_empty()).unwrap_or(true);
            if needs_new {
                turns.push(ReaderTurn {
                    head: Vec::new(),
                    steps: Vec::new(),
                    final_msg: None,
                });
            }
            if let Some(t) = turns.last_mut() {
                t.head.push(ev);
            }
        } else {
            if turns.is_empty() {
                turns.push(ReaderTurn {
                    head: Vec::new(),
                    steps: Vec::new(),
                    final_msg: None,
                });
            }
            if let Some(t) = turns.last_mut() {
                t.steps.push(ev);
            }
        }
    }
    // The last assistant text of a turn is its reply; everything else is a folded step.
    for turn in &mut turns {
        if let Some(idx) = turn
            .steps
            .iter()
            .rposition(|e| e.role == "assistant" && !is_tool_or_empty_event(e))
        {
            turn.final_msg = Some(turn.steps.remove(idx));
        }
    }
    turns
}

fn brand_tile_bg(dot_hex: u32, dark: bool) -> Hsla {
    let mut c = Hsla::from(rgb(dot_hex));
    c.a = if dark { 0.18 } else { 0.12 };
    c
}

fn brand_tile_border(dot_hex: u32, dark: bool) -> Hsla {
    let mut c = Hsla::from(rgb(dot_hex));
    c.a = if dark { 0.30 } else { 0.22 };
    c
}

fn agent_squircle_avatar(
    source: &str,
    size_px: f32,
    icon_px: f32,
    radius_px: f32,
    handoff_state: Option<&str>,
    ring_bg: u32,
) -> AnyElement {
    let dark = is_dark_mode();
    let dot_hex = agent_dot_color(source);
    let mut box_el = div()
        .relative()
        .size(px(size_px))
        .rounded(px(radius_px))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .bg(brand_tile_bg(dot_hex, dark))
        .border_1()
        .border_color(brand_tile_border(dot_hex, dark))
        .child(agent_brand_icon(source, icon_px, Hsla::from(rgb(dot_hex))));

    if let Some(state) = handoff_state {
        let dot_color = match state.trim() {
            "active" => Some(pal().ok_dot),
            "interrupted" => Some(pal().ochre),
            _ => None,
        };
        if let Some(dc) = dot_color {
            box_el = box_el.child(
                div()
                    .absolute()
                    .right(px(-2.))
                    .bottom(px(-2.))
                    .size(px(10.))
                    .rounded_full()
                    .bg(rgb(dc))
                    .border_2()
                    .border_color(rgb(ring_bg)),
            );
        }
    }

    box_el.into_any_element()
}

fn render_rich_text(text: &str, query: &str) -> AnyElement {
    let layout = analyze_message_text(text, query);
    if layout.highlights.is_empty() && layout.mono_ranges.is_empty() {
        return div().min_w_0().child(text.to_string()).into_any_element();
    }
    let dark = is_dark_mode();
    let code_bg: Hsla = rgba(if dark { 0xffffff18 } else { 0x0f172a12 }).into();
    let hit_bg: Hsla = rgb(pal().ochre_soft).into();
    let hit_fg: Hsla = rgb(pal().ochre).into();

    let hl_runs: Vec<_> = layout
        .highlights
        .into_iter()
        .map(|(range, kind)| {
            let style = match kind {
                RichSpanKind::InlineCode => HighlightStyle {
                    color: Some(rgb(pal().ink_focal).into()),
                    background_color: Some(code_bg),
                    ..Default::default()
                },
                RichSpanKind::SearchHit => HighlightStyle {
                    color: Some(hit_fg),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    background_color: Some(hit_bg),
                    ..Default::default()
                },
            };
            (range, style)
        })
        .collect();

    let mut styled = StyledText::new(text.to_string()).with_highlights(hl_runs);
    if !layout.mono_ranges.is_empty() {
        let mono_runs: Vec<_> = layout
            .mono_ranges
            .into_iter()
            .map(|r| (r, SharedString::from(MONO_FONT)))
            .collect();
        styled = styled.with_font_family_overrides(mono_runs);
    }
    div().min_w_0().child(styled).into_any_element()
}

/// Shared Markdown parser config: raw HTML stays literal text so XML-like tags and generics in
/// coding transcripts (`<USER_REQUEST>`, `Vec<String>`) are never swallowed or fetched.
fn chat_markdown_extensions() -> MarkdownExtensions {
    static EXT: std::sync::OnceLock<MarkdownExtensions> = std::sync::OnceLock::new();
    EXT.get_or_init(|| MarkdownExtensions::default().raw_html(false))
        .clone()
}

fn chat_markdown_style() -> TextViewStyle {
    let mut code_block = StyleRefinement::default()
        .bg(rgb(pal().bg_well))
        .border_1()
        .border_color(rgb(pal().border_soft))
        .rounded(px(8.))
        .p(px(SPACE_3))
        .font_family(MONO_FONT)
        .text_size(px(FONT_MONO_BODY));
    code_block.overflow.x = Some(Overflow::Scroll);
    let mut table = StyleRefinement::default()
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(pal().border_soft))
        .text_size(px(FONT_UI_SM));
    table.overflow.x = Some(Overflow::Scroll);
    TextViewStyle::default()
        .paragraph_gap(rems(0.5))
        .heading_font_size(|level, _| match level {
            1 => px(16.),
            2 => px(15.),
            3 => px(14.),
            _ => px(13.5),
        })
        .code_block(code_block)
        .table(table)
}

struct BubbleMdCache {
    state: Entity<TextViewState>,
    last_text: String,
    last_query: String,
    last_rendered_len: usize,
    last_dark: bool,
}

/// Heuristic: multi-line or long messages need the full bubble width for block Markdown.
fn needs_full_width(text: &str) -> bool {
    text.contains('\n') || text.chars().count() > 40
}

/// Render a message body as native GFM Markdown with live in-thread search highlights.
fn render_markdown_body(
    ev_id: i64,
    content: &str,
    query: &str,
    is_user_bubble: bool,
    window: &mut Window,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let dark = is_dark_mode();
    let cache = window.use_keyed_state(
        SharedString::from(format!("conv-md-body-{ev_id}")),
        cx,
        |_, cx| {
            let content_owned = content.to_string();
            BubbleMdCache {
                state: cx.new(|cx| TextViewState::markdown(&content_owned, cx)),
                last_text: content_owned,
                last_query: String::new(),
                last_rendered_len: 0,
                last_dark: dark,
            }
        },
    );
    let state = cache.read(cx).state.clone();
    if cache.read(cx).last_text != content {
        let text = content.to_string();
        state.update(cx, |st, cx| st.set_text(&text, cx));
        cache.update(cx, |c, _| {
            c.last_text = text;
            c.last_query.clear();
            c.last_rendered_len = 0;
        });
    }

    let rendered = state.read(cx).rendered_text();
    let rendered_str = rendered.as_str();
    let rendered_len = rendered_str.len();
    let (last_query, last_len, last_dark) = {
        let c = cache.read(cx);
        (c.last_query.clone(), c.last_rendered_len, c.last_dark)
    };
    if query.is_empty() {
        if !last_query.is_empty() {
            state.update(cx, |st, cx| st.clear_range_highlights(cx));
            cache.update(cx, |c, _| {
                c.last_query.clear();
                c.last_rendered_len = rendered_len;
            });
        }
    } else if last_query != query || last_len != rendered_len || last_dark != dark {
        let ranges = find_ci_match_ranges(rendered_str, query);
        let hl_bg: Hsla = rgb(pal().ochre_soft).into();
        let hl_fg: Hsla = rgb(pal().ochre).into();
        state.update(cx, |st, cx| {
            let _ = st.set_range_highlights(
                ranges
                    .into_iter()
                    .map(|r| RangeHighlight::new(r, hl_bg).with_foreground(hl_fg)),
                cx,
            );
        });
        let q = query.to_string();
        cache.update(cx, |c, _| {
            c.last_query = q;
            c.last_rendered_len = rendered_len;
            c.last_dark = dark;
        });
    }

    let inline_bg: u32 = match (is_user_bubble, dark) {
        (true, false) => 0x2563a818,
        (true, true) => 0xffffff18,
        (false, false) => 0x0f172a0e,
        (false, true) => 0xffffff14,
    };
    let inline_code = StyleRefinement::default()
        .font_family(MONO_FONT)
        .text_size(px(FONT_MONO_BODY))
        .text_color(rgb(pal().ink_focal))
        .bg(rgba(inline_bg))
        .rounded(px(4.))
        .px(px(SPACE_1));
    let list_style = StyleRefinement::default().text_color(rgb(pal().ink_muted));
    let mut quote = StyleRefinement::default()
        .text_color(rgb(pal().ink_2))
        .border_color(rgb(pal().border));
    if !is_user_bubble {
        quote = quote.bg(rgb(pal().bg_soft));
    }

    let weak_link = cx.entity().downgrade();
    let weak_code = cx.entity().downgrade();
    let view = TextView::new(&state)
        .style(chat_markdown_style())
        .markdown_extensions(chat_markdown_extensions())
        .selectable(true)
        .inline_code_style(inline_code)
        .list_style(list_style)
        .blockquote_style(quote)
        .on_link_click(move |url, _ev, _window, cx| {
            let u = url.as_ref();
            if u.starts_with("http://") || u.starts_with("https://") {
                cx.open_url(u);
            } else if let Some((clean_url, path)) = parse_file_link_target(u) {
                if std::path::Path::new(&path).exists() {
                    cx.open_url(&clean_url);
                } else {
                    cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                    let _ = weak_link.update(cx, |this, cx| {
                        this.show_toast_tone(
                            t!("conversations.copied_path", path = path.as_str()),
                            ToastTone::Ok,
                            cx,
                        );
                    });
                }
            }
        })
        .code_block_actions(move |block, _window, _cx| {
            let code = block.code().to_string();
            let weak = weak_code.clone();
            div()
                .id(SharedString::from(format!("md-code-copy-{}", code.len())))
                .h(px(22.))
                .px(px(SPACE_2))
                .rounded(px(6.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(SPACE_INLINE))
                .cursor_pointer()
                .text_size(px(FONT_MONO_META))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(pal().ink_muted))
                .hover(|s| s.bg(rgb(pal().bg_hover)).text_color(rgb(pal().ink)))
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(code.clone()));
                    let _ = weak.update(cx, |this, cx| {
                        this.show_toast_tone(t!("common.copied"), ToastTone::Ok, cx);
                    });
                })
                .child(Icon::new(IconName::Copy).xsmall())
                .child(t!("common.copy").into_owned())
        });

    div().min_w_0().child(view).into_any_element()
}

fn step_badge(kind: ToolStepKind, label: &'static str) -> AnyElement {
    let p = pal();
    let (bg, fg, brd) = match kind {
        ToolStepKind::Git => (p.ochre_soft, p.ochre, p.ochre_subtle_border),
        ToolStepKind::Edit => (p.indigo_soft, p.indigo_active, p.indigo_border),
        ToolStepKind::Test => (p.ok_soft, p.ok, p.ok_border),
        ToolStepKind::Read => (p.bg_well, p.ink_2, p.border_soft),
        ToolStepKind::Cmd => (p.bg_well, p.ink_muted, p.border_soft),
        ToolStepKind::Notice => (p.ochre_soft, p.ochre_meta, p.ochre_subtle_border),
        ToolStepKind::Message => (p.teal_soft, p.teal, p.teal_border),
    };
    div()
        .h(px(18.))
        .min_w(px(44.))
        .px(px(SPACE_1))
        .rounded(px(4.))
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(brd))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .font_family(MONO_FONT)
        .text_size(px(FONT_MONO_META))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(fg))
        .child(label)
        .into_any_element()
}

fn pick_quick_handoff_targets(app: &MemoryRecallApp, current_source: &str) -> Vec<String> {
    let stable_order = [
        "claude",
        "codex",
        "opencode",
        "dsh",
        "cursor",
        "gemini_cli",
        "workbuddy",
        "hermes",
        "pi",
        "omp",
        "qwen_work",
    ];
    let exp_order = ["antigravity", "zcode"];
    let mut picked: Vec<String> = Vec::new();
    let is_detected = |id: &str| {
        app.snapshot
            .connect_agents
            .iter()
            .any(|a| a.agent == id && a.detected)
    };
    for id in stable_order.iter().chain(exp_order.iter()) {
        if *id == current_source || picked.iter().any(|p| p == id) {
            continue;
        }
        if is_detected(id) {
            picked.push((*id).to_string());
            if picked.len() >= 3 {
                return picked;
            }
        }
    }
    for fallback in ["claude", "codex", "opencode"] {
        if fallback == current_source || picked.iter().any(|p| p == fallback) {
            continue;
        }
        picked.push(fallback.to_string());
        if picked.len() >= 3 {
            break;
        }
    }
    picked
}

fn bubble_inline_btn(
    id: SharedString,
    label: impl Into<SharedString>,
    icon: Option<IconName>,
    hover_group: Option<SharedString>,
    rest_fg: u32,
    hover_fg: u32,
    hover_bg: Hsla,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let mut el = div()
        .id(id)
        .h(px(22.))
        .px(px(SPACE_2))
        .rounded(px(6.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(SPACE_INLINE))
        .flex_shrink_0()
        .cursor_pointer()
        .text_size(px(FONT_MONO_META))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(rest_fg))
        .hover(move |s| s.bg(hover_bg).text_color(rgb(hover_fg)))
        .on_click(on_click);
    if let Some(group) = hover_group {
        let lift_fg = if is_dark_mode() {
            pal().ink_2
        } else {
            hover_fg
        };
        el = el.group_hover(group, move |s| s.text_color(rgb(lift_fg)));
    }
    if let Some(ic) = icon {
        el = el.child(Icon::new(ic).xsmall());
    }
    el.child(label.into())
}

fn compact_status_icon_btn(
    id: &'static str,
    aria_label: String,
    icon: IconName,
    active_colors: Option<(u32, u32, u32, u32)>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    if let Some((bg, fg, brd, hover_bg)) = active_colors {
        div()
            .id(id)
            .aria_label(aria_label)
            .size(px(30.))
            .rounded(px(8.))
            .bg(rgb(bg))
            .border_1()
            .border_color(rgb(brd))
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .cursor_pointer()
            .hover(move |s| s.bg(rgb(hover_bg)))
            .on_click(on_click)
            .child(Icon::new(icon).small().text_color(rgb(fg)))
            .into_any_element()
    } else {
        icon_action_btn(id, aria_label, icon, BtnKind::Secondary, false, on_click)
            .into_any_element()
    }
}

fn remember_action_pill(
    ev_id: i64,
    linked_mem: Option<&MemoryRecord>,
    sess: &SessionRecord,
    is_user_bubble: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let dark = is_dark_mode();
    if let Some(mem) = linked_mem {
        let proj = if mem.project.is_empty() {
            sess.project.clone()
        } else {
            mem.project.clone()
        };
        let kind_lbl = crate::theme::memory_kind_label(&mem.kind);
        div()
            .id(SharedString::from(format!("msg-jump-{ev_id}")))
            .h(px(22.))
            .px(px(SPACE_2))
            .rounded_full()
            .bg(rgb(pal().teal_soft))
            .border_1()
            .border_color(rgb(pal().teal_border))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(SPACE_INLINE))
            .flex_shrink_0()
            .cursor_pointer()
            .text_size(px(FONT_MONO_META))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(pal().teal))
            .hover(|s| s.bg(rgb(pal().teal_hover)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_project(proj.clone(), ProjectTab::Context, cx);
            }))
            .child(Icon::new(IconName::Check).xsmall().text_color(rgb(pal().teal)))
            .child(t!("conversations.remembered_kind", kind = kind_lbl.as_str()).into_owned())
            .into_any_element()
    } else {
        let proj = sess.project.clone();
        let agent = sess.source.clone();
        let sid = sess.session_id.clone();
        let (rest_fg, hover_fg) = if is_user_bubble {
            (pal().indigo_meta, pal().indigo_active)
        } else {
            (pal().ink_muted, pal().ink)
        };
        let hover_bg: Hsla = if is_user_bubble {
            rgba(if dark { 0xffffff14 } else { 0xffffff99 }).into()
        } else {
            rgb(pal().bg_hover).into()
        };
        bubble_inline_btn(
            SharedString::from(format!("msg-remember-{ev_id}")),
            t!("conversations.remember_btn").into_owned(),
            Some(IconName::BookmarkCheck),
            None,
            rest_fg,
            hover_fg,
            hover_bg,
            cx.listener(move |this, _, window, cx| {
                let quote = this
                    .snapshot
                    .active_detail
                    .as_ref()
                    .and_then(|d| d.events.iter().find(|e| e.id == ev_id))
                    .map(|e| e.content.clone())
                    .unwrap_or_default();
                this.open_remember_dialog(
                    sid.clone(),
                    ev_id,
                    agent.clone(),
                    proj.clone(),
                    quote,
                    window,
                    cx,
                );
            }),
        )
        .into_any_element()
    }
}

fn render_date_pill(label: String) -> AnyElement {
    div()
        .w_full()
        .flex()
        .justify_center()
        .child(
            div()
                .h(px(22.))
                .px(px(SPACE_3))
                .rounded_full()
                .bg(rgb(pal().bg_well))
                .border_1()
                .border_color(rgb(pal().border_soft))
                .flex()
                .items_center()
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(pal().ink_muted))
                .child(label),
        )
        .into_any_element()
}

fn render_user_bubble(
    app: &MemoryRecallApp,
    sess: &SessionRecord,
    ev: &EventRecord,
    turn_num: usize,
    linked_mem: Option<&MemoryRecord>,
    query: &str,
    window: &mut Window,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let dark = is_dark_mode();
    let is_hl = app.highlight_event_id == Some(ev.id);
    let is_rem = linked_mem.is_some();
    let (bg_col, brd_col) = if is_hl {
        (pal().ochre_soft, pal().ochre_border)
    } else if is_rem {
        (pal().indigo_wash, pal().teal_border)
    } else {
        (pal().indigo_wash, pal().indigo_border)
    };
    let foot_border: Hsla = rgba(if dark { 0x6ca3de2e } else { 0x2563a820 }).into();
    let copy_hover_bg: Hsla = rgba(if dark { 0xffffff14 } else { 0xffffff99 }).into();
    let group_name = SharedString::from(format!("msg-user-grp-{}", ev.id));
    let meta_text = t!(
        "conversations.msg_footer_meta",
        who = t!("conversations.role_me_short").into_owned(),
        num = turn_num,
        time = short_hhmm(&ev.ts)
    )
    .into_owned();
    let ev_id = ev.id;

    let mut bubble = v_flex()
        .id(SharedString::from(format!("msg-card-{}", ev.id)))
        .max_w(relative(0.80))
        .min_w_0()
        .rounded(px(14.))
        .rounded_br(px(4.))
        .px(px(SPACE_4))
        .py(px(SPACE_3))
        .gap(px(SPACE_2))
        .bg(rgb(bg_col))
        .border_1()
        .border_color(rgb(brd_col));

    if needs_full_width(&ev.content) {
        bubble = bubble.w_full();
    }

    if is_hl {
        bubble = bubble.child(
            h_flex().items_center().child(pill_with_icon(
                IconName::BookmarkCheck,
                t!("conversations.citation_badge").into_owned(),
                PillTone::Ochre,
            )),
        );
    }

    bubble = bubble
        .child(
            div()
                .min_w_0()
                .text_size(px(FONT_BODY))
                .line_height(px(21.))
                .text_color(rgb(pal().ink))
                .child(render_markdown_body(ev.id, &ev.content, query, true, window, cx)),
        )
        .child(
            h_flex()
                .pt(px(SPACE_2))
                .border_t_1()
                .border_color(foot_border)
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(if is_hl {
                            pal().ochre_meta
                        } else {
                            pal().indigo_meta
                        }))
                        .child(meta_text),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_1))
                        .child(bubble_inline_btn(
                            SharedString::from(format!("msg-copy-{}", ev.id)),
                            t!("conversations.copy_msg").into_owned(),
                            Some(IconName::Copy),
                            Some(group_name.clone()),
                            pal().indigo_meta,
                            pal().indigo_active,
                            copy_hover_bg,
                            cx.listener(move |this, _, _, cx| {
                                let copy_text = this
                                    .snapshot
                                    .active_detail
                                    .as_ref()
                                    .and_then(|d| d.events.iter().find(|e| e.id == ev_id))
                                    .map(|e| e.content.clone())
                                    .unwrap_or_default();
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_text));
                                this.show_toast_tone(
                                    t!("conversations.copied_msg"),
                                    ToastTone::Ok,
                                    cx,
                                );
                            }),
                        ))
                        .child(remember_action_pill(
                            ev.id,
                            linked_mem,
                            sess,
                            true,
                            cx,
                        )),
                ),
        );

    let avatar = div()
        .size(px(28.))
        .rounded(px(9.))
        .bg(rgb(pal().bg_card))
        .border_1()
        .border_color(rgb(pal().border))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .text_size(px(FONT_MONO_META))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(pal().ink_2))
        .child(t!("conversations.role_me_short").into_owned());

    h_flex()
        .w_full()
        .justify_end()
        .items_end()
        .gap(px(SPACE_2))
        .group(group_name)
        .child(bubble)
        .child(avatar)
        .into_any_element()
}

fn render_agent_bubble(
    app: &MemoryRecallApp,
    sess: &SessionRecord,
    ev: &EventRecord,
    linked_mem: Option<&MemoryRecord>,
    allow_remember: bool,
    query: &str,
    window: &mut Window,
    cx: &mut Context<MemoryRecallApp>,
) -> AnyElement {
    let is_hl = app.highlight_event_id == Some(ev.id);
    let is_rem = linked_mem.is_some();
    let (bg_col, brd_col) = if is_hl {
        (pal().ochre_soft, pal().ochre_border)
    } else if is_rem {
        (pal().bg_card, pal().teal_border)
    } else {
        (pal().bg_card, pal().border_soft)
    };
    let group_name = SharedString::from(format!("msg-agent-grp-{}", ev.id));
    let ev_id = ev.id;

    let mut left_meta = h_flex()
        .items_center()
        .gap(px(SPACE_1))
        .flex_wrap()
        .child(
            div()
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(pal().ink_focal))
                .child(agent_short_name(&sess.source)),
        )
        .child(
            div()
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(pal().ink_muted))
                .child(format!("· {}", short_hhmm(&ev.ts))),
        );
    if is_hl {
        left_meta = left_meta.child(pill_with_icon(
            IconName::BookmarkCheck,
            t!("conversations.citation_badge").into_owned(),
            PillTone::Ochre,
        ));
    }

    let mut right_actions = h_flex()
        .items_center()
        .gap(px(SPACE_1))
        .flex_wrap()
        .child(bubble_inline_btn(
            SharedString::from(format!("msg-copy-{}", ev.id)),
            t!("conversations.copy_msg").into_owned(),
            Some(IconName::Copy),
            Some(group_name.clone()),
            pal().ink_muted,
            pal().ink,
            rgb(pal().bg_hover).into(),
            cx.listener(move |this, _, _, cx| {
                let copy_text = this
                    .snapshot
                    .active_detail
                    .as_ref()
                    .and_then(|d| d.events.iter().find(|e| e.id == ev_id))
                    .map(|e| e.content.clone())
                    .unwrap_or_default();
                cx.write_to_clipboard(ClipboardItem::new_string(copy_text));
                this.show_toast_tone(t!("conversations.copied_msg"), ToastTone::Ok, cx);
            }),
        ))
        .child(bubble_inline_btn(
            SharedString::from(format!("msg-handoff-{}", ev.id)),
            t!("conversations.handoff_from_here").into_owned(),
            Some(IconName::ArrowRightLeft),
            Some(group_name.clone()),
            pal().ink_muted,
            pal().indigo_active,
            rgb(pal().bg_hover).into(),
            cx.listener(move |this, _, _, cx| {
                this.open_transfer_from_event(ev_id, cx);
            }),
        ));

    if allow_remember || is_rem {
        right_actions = right_actions.child(remember_action_pill(
            ev.id,
            linked_mem,
            sess,
            false,
            cx,
        ));
    }

    let bubble = v_flex()
        .id(SharedString::from(format!("msg-card-{}", ev.id)))
        .max_w(relative(0.84))
        .min_w_0()
        .when(needs_full_width(&ev.content), |b| b.w_full())
        .rounded(px(14.))
        .rounded_bl(px(4.))
        .px(px(SPACE_4))
        .py(px(SPACE_3))
        .gap(px(SPACE_2))
        .bg(rgb(bg_col))
        .border_1()
        .border_color(rgb(brd_col))
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap(px(SPACE_3))
                .flex_wrap()
                .child(left_meta)
                .child(right_actions),
        )
        .child(
            div()
                .min_w_0()
                .text_size(px(FONT_BODY))
                .line_height(px(21.))
                .text_color(rgb(pal().ink))
                .child(render_markdown_body(ev.id, &ev.content, query, false, window, cx)),
        );

    let avatar = agent_squircle_avatar(&sess.source, 28.0, 15.0, 9.0, None, pal().bg_soft);

    h_flex()
        .w_full()
        .justify_start()
        .items_end()
        .gap(px(SPACE_2))
        .group(group_name)
        .child(avatar)
        .child(bubble)
        .into_any_element()
}

fn render_step_item(
    app: &MemoryRecallApp,
    ev: &EventRecord,
    is_tool: bool,
    is_synth: bool,
    display_text: String,
    query: &str,
    is_first: bool,
) -> AnyElement {
    let is_hl = app.highlight_event_id == Some(ev.id);
    let (kind, badge_lbl) = classify_tool_step(ev, is_tool, is_synth);
    let mut row = h_flex()
        .id(SharedString::from(format!("msg-card-{}", ev.id)))
        .w_full()
        .items_start()
        .gap(px(SPACE_2))
        .px(px(SPACE_2))
        .py(px(SPACE_1))
        .rounded(px(8.))
        .bg(if is_hl {
            rgb(pal().ochre_soft).into()
        } else {
            gpui::transparent_black()
        })
        .border_1()
        .border_color(if is_hl {
            rgb(pal().ochre_border).into()
        } else {
            gpui::transparent_black()
        })
        .child(step_badge(kind, badge_lbl));

    let mut content_col = v_flex().flex_1().min_w_0().gap(px(SPACE_1));
    let mut body = div()
        .min_w_0()
        .text_color(rgb(if is_tool { pal().ink } else { pal().ink_2 }))
        .child(render_rich_text(&display_text, query));
    if is_tool {
        body = body
            .font_family(MONO_FONT)
            .text_size(px(FONT_UI_SM))
            .line_height(px(17.));
    } else {
        body = body.text_size(px(FONT_UI_SM)).line_height(px(18.));
    }
    content_col = content_col.child(body);
    if is_tool && !ev.raw_tool_summary.trim().is_empty() && ev.raw_tool_summary.trim() != display_text.trim() {
        content_col = content_col.child(
            div()
                .min_w_0()
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(pal().ink_muted))
                .truncate()
                .child(ev.raw_tool_summary.trim().to_string()),
        );
    }
    row = row.child(content_col).child(
        div()
            .flex_shrink_0()
            .font_family(MONO_FONT)
            .text_size(px(FONT_MONO_META))
            .text_color(rgb(pal().ink_muted))
            .child(short_hhmm(&ev.ts)),
    );
    if is_first {
        row.into_any_element()
    } else {
        div()
            .w_full()
            .border_t_1()
            .border_color(rgb(pal().border_soft))
            .pt(px(SPACE_2))
            .child(row)
            .into_any_element()
    }
}

fn render_turn_steps_divider(
    app: &MemoryRecallApp,
    sess: &SessionRecord,
    turn_idx: usize,
    steps: &[&EventRecord],
    query: &str,
    cx: &mut Context<MemoryRecallApp>,
) -> Option<AnyElement> {
    let display_steps: Vec<(&EventRecord, bool, bool, String)> = steps
        .iter()
        .filter_map(|&ev| {
            let is_tool = is_tool_or_empty_event(ev);
            let is_synth = !is_tool && event_is_synthetic(ev);
            if is_tool {
                event_tool_display_text(ev).map(|txt| (ev, true, false, txt))
            } else {
                Some((ev, false, is_synth, ev.content.clone()))
            }
        })
        .collect();
    if display_steps.is_empty() {
        return None;
    }

    let key = format!("{}#{}", sess.session_id, turn_idx);
    let focus_in_steps = app
        .highlight_event_id
        .map(|id| display_steps.iter().any(|(e, _, _, _)| e.id == id))
        .unwrap_or(false);
    let open = app.show_tool_calls || app.open_turns.contains(&key) || focus_in_steps;
    let summary_refs: Vec<&EventRecord> = display_steps.iter().map(|(e, _, _, _)| *e).collect();
    let summary = summarize_turn_steps(&summary_refs);
    let key_click = key.clone();

    let mut pill_btn = div()
        .id(SharedString::from(format!("turn-fold-{turn_idx}")))
        .h(px(26.))
        .px(px(SPACE_3))
        .rounded_full()
        .bg(rgb(pal().bg_card))
        .border_1()
        .border_color(rgb(if open {
            pal().border
        } else {
            pal().border_soft
        }))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(SPACE_1))
        .cursor_pointer()
        .hover(|s| s.border_color(rgb(pal().border)))
        .on_click(cx.listener(move |this, _, _, cx| {
            if this.open_turns.contains(&key_click) {
                this.open_turns.remove(&key_click);
            } else {
                this.open_turns.insert(key_click.clone());
            }
            cx.notify();
        }))
        .child(
            Icon::new(if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .xsmall()
            .text_color(rgb(if open {
                pal().indigo_active
            } else {
                pal().ink_muted
            })),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(pal().ink_2))
                .child(t!("conversations.steps_count", count = display_steps.len()).into_owned()),
        );
    if !summary.is_empty() {
        pill_btn = pill_btn.child(
            div()
                .min_w_0()
                .max_w(px(420.))
                .truncate()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .child(format!("· {summary}")),
        );
    }

    let mut col = v_flex().w_full().items_center().gap(px(SPACE_2)).child(pill_btn);
    if open {
        let mut card = v_flex()
            .w_full()
            .max_w(px(680.))
            .rounded(px(12.))
            .bg(rgb(pal().bg_card))
            .border_1()
            .border_color(rgb(pal().border_soft))
            .p(px(SPACE_3))
            .gap(px(SPACE_2));
        for (idx, (ev, is_tool, is_synth, txt)) in display_steps.into_iter().enumerate() {
            card = card.child(render_step_item(
                app,
                ev,
                is_tool,
                is_synth,
                txt,
                query,
                idx == 0,
            ));
        }
        col = col.child(card);
    }

    Some(col.into_any_element())
}

pub fn render_conversations_view(
    app: &MemoryRecallApp,
    compact: bool,
    _short: bool,
    window: &mut Window,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let list_width = if compact { px(236.) } else { px(336.) };

    v_flex()
        .size_full()
        .min_h_0()
        .min_w_0()
        .overflow_hidden()
        .child(
            h_flex()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .rounded(px(11.))
                .bg(rgb(pal().bg_soft))
                .child(render_session_list_col(app, list_width, compact, cx))
                .child(render_reader_col(app, compact, window, cx)),
        )
}

fn render_session_list_col(
    app: &MemoryRecallApp,
    width: Pixels,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let has_filters = app.conv_starred_only
        || app.conv_source_filter.is_some()
        || app.conv_project_filter.is_some()
        || !app.conv_search_query.trim().is_empty();

    let session_l1_counts = &app.cached_session_l1_counts;
    let today = chrono::Local::now().date_naive();

    let mut list_body = v_flex()
        .id("conv-list-scroll")
        .flex_1()
        .min_h_0()
        .p(px(SPACE_2))
        .gap(px(SPACE_3))
        .overflow_y_scrollbar();

    if app.snapshot.sessions.is_empty() {
        let empty = if has_filters {
            empty_state_card(
                IconName::Search,
                t!("conversations.empty_filtered_title").into_owned(),
                t!("conversations.empty_filtered_desc").into_owned(),
                Some(
                    action_btn(
                        "conv-empty-clear",
                        t!("conversations.clear_filters").into_owned(),
                        BtnKind::Secondary,
                        Some(IconName::X),
                        true,
                        false,
                        cx.listener(|this, _, window, cx| {
                            this.clear_conv_filters(window, cx);
                        }),
                    )
                    .into_any_element(),
                ),
            )
        } else {
            empty_state_card(
                IconName::Inbox,
                t!("conversations.empty_all_title").into_owned(),
                t!("conversations.empty_all_desc").into_owned(),
                Some(
                    action_btn(
                        "conv-empty-rescan",
                        t!("conversations.rescan").into_owned(),
                        BtnKind::Primary,
                        Some(IconName::RefreshCw),
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.run_sync_all(cx);
                        }),
                    )
                    .into_any_element(),
                ),
            )
        };
        list_body = list_body.child(empty);
    } else {
        // Group contiguous sessions preserving upstream sort order (time or handoff-first).
        let mut groups: Vec<(String, Vec<&SessionRecord>)> = Vec::new();
        for sess in &app.snapshot.sessions {
            let label = if app.conv_handoff_first
                && matches!(sess.handoff_state.as_str(), "active" | "interrupted")
            {
                t!("conversations.group_handoff_priority").into_owned()
            } else {
                session_date_group_label(&sess.last_ts, today)
            };
            if let Some((last_lbl, items)) = groups.last_mut() {
                if *last_lbl == label {
                    items.push(sess);
                    continue;
                }
            }
            groups.push((label, vec![sess]));
        }

        for (group_label, items) in groups {
            let mut group_col = v_flex().w_full().gap(px(SPACE_1)).child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .px(px(SPACE_2))
                    .child(
                        div()
                            .text_size(px(FONT_MONO_META))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(pal().ink_muted))
                            .child(group_label),
                    )
                    .child(
                        div()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(pal().ink_disabled))
                            .child(items.len().to_string()),
                    ),
            );

            for sess in items {
                let sid = sess.session_id.clone();
                let active = app.active_session_id.as_deref() == Some(sess.session_id.as_str());
                let rem_cnt = session_l1_counts
                    .get(sess.session_id.as_str())
                    .copied()
                    .unwrap_or(0);
                let avatar_size = if compact { 32.0 } else { 36.0 };
                let icon_size = if compact { 16.0 } else { 18.0 };
                let ring_bg = if active {
                    pal().indigo_wash
                } else {
                    pal().bg_card
                };
                let avatar = agent_squircle_avatar(
                    &sess.source,
                    avatar_size,
                    icon_size,
                    10.0,
                    Some(sess.handoff_state.as_str()),
                    ring_bg,
                );

                let title_row = h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_2))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(FONT_CARD_TITLE))
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .line_height(px(18.))
                            .text_color(rgb(if active { pal().ink_focal } else { pal().ink }))
                            .child(sess.title.clone()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(if active {
                                pal().indigo_active
                            } else {
                                pal().ink_muted
                            }))
                            .child(session_card_time_label(&sess.last_ts, today)),
                    );

                let snippet_opt = if compact {
                    None
                } else {
                    session_card_snippet(&sess.title, &sess.summary)
                };

                let mut meta_left = h_flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(SPACE_1))
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(pal().ink_muted))
                            .child(agent_compact_name(&sess.source)),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(pal().ink_disabled))
                            .child("·"),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .px(px(SPACE_1))
                            .rounded(px(4.))
                            .bg(rgb(if active {
                                pal().bg_card
                            } else {
                                pal().bg_well
                            }))
                            .border_1()
                            .border_color(if active {
                                rgb(pal().indigo_border).into()
                            } else {
                                gpui::transparent_black()
                            })
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(if active {
                                pal().indigo_active
                            } else {
                                pal().ink_2
                            }))
                            .child(crate::state::display_project_label(
                                &sess.project,
                                &app.snapshot.orca_bot_names,
                            )),
                    );
                if sess.is_subagent {
                    meta_left = meta_left.child(
                        div()
                            .flex_shrink_0()
                            .px(px(SPACE_1))
                            .rounded(px(4.))
                            .bg(rgb(pal().teal_soft))
                            .text_size(px(FONT_MONO_META))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(pal().teal))
                            .child(t!("conversations.subagent_badge").into_owned()),
                    );
                }

                let mut meta_right = h_flex().flex_shrink_0().items_center().gap(px(SPACE_1));
                if rem_cnt > 0 {
                    meta_right = meta_right.child(
                        h_flex()
                            .items_center()
                            .gap(px(SPACE_INLINE))
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(pal().teal))
                            .child(
                                Icon::new(IconName::BookmarkCheck)
                                    .xsmall()
                                    .text_color(rgb(pal().teal)),
                            )
                            .child(rem_cnt.to_string()),
                    );
                }
                if sess.is_private {
                    meta_right = meta_right.child(
                        Icon::new(IconName::Lock)
                            .xsmall()
                            .text_color(rgb(pal().rose))
                            .flex_shrink_0(),
                    );
                }
                if sess.is_starred {
                    meta_right = meta_right.child(
                        Icon::new(IconName::Star)
                            .xsmall()
                            .text_color(rgb(pal().star_gold))
                            .flex_shrink_0(),
                    );
                }

                let mut info_col = v_flex().flex_1().min_w_0().gap(px(SPACE_1)).child(title_row);
                if let Some(snip) = snippet_opt {
                    info_col = info_col.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(FONT_CAPTION))
                            .text_color(rgb(pal().ink_muted))
                            .child(snip),
                    );
                }
                info_col = info_col.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap(px(SPACE_1))
                        .child(meta_left)
                        .child(meta_right),
                );

                let card = div()
                    .id(SharedString::from(format!("thread-{}", sess.session_id)))
                    .w_full()
                    .min_w_0()
                    .px(px(SPACE_3))
                    .py(px(SPACE_2))
                    .rounded(px(10.))
                    .border_1()
                    .bg(if active {
                        rgb(pal().indigo_wash).into()
                    } else {
                        gpui::transparent_black()
                    })
                    .border_color(if active {
                        rgb(pal().border_selected).into()
                    } else {
                        gpui::transparent_black()
                    })
                    .cursor_pointer()
                    .hover(move |s| {
                        if active {
                            s
                        } else {
                            s.bg(rgb(pal().bg_soft))
                                .border_color(rgb(pal().border_soft))
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_session(sid.clone(), None, cx);
                    }))
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .items_start()
                            .gap(px(SPACE_2))
                            .child(avatar)
                            .child(info_col),
                    );

                group_col = group_col.child(card);
            }

            list_body = list_body.child(group_col);
        }
    }

    let mut head = v_flex()
        .p(px(SPACE_WELL))
        .gap(px(SPACE_GROUP))
        .border_b_1()
        .border_color(rgb(pal().border_soft))
        .child(
            Input::new(&app.conv_search_input)
                .h(px(30.))
                .cleanable(true)
                .aria_label(t!("conversations.search_aria").into_owned())
                .prefix(
                    Icon::new(IconName::Search)
                        .small()
                        .text_color(rgb(pal().ink_muted)),
                ),
        );

    let starred_cnt = app.snapshot.starred_count;
    let handoff_first = app.conv_handoff_first;
    let include_subagents = app.conv_include_subagents;
    let mut filter_row = h_flex()
        .items_center()
        .gap(px(SPACE_1))
        .child(
            div()
                .id("conv-toggle-starred")
                .h(px(24.))
                .px(px(SPACE_2))
                .rounded_full()
                .flex_shrink_0()
                .bg(rgb(if app.conv_starred_only {
                    pal().ochre_soft
                } else {
                    pal().bg_soft
                }))
                .border_1()
                .border_color(rgb(if app.conv_starred_only {
                    pal().ochre_border
                } else {
                    pal().border_soft
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(SPACE_INLINE))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().bg_hover)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.conv_starred_only = !this.conv_starred_only;
                    this.refresh_sessions_async(cx);
                    cx.notify();
                }))
                .child(
                    Icon::new(IconName::Star)
                        .xsmall()
                        .text_color(rgb(if app.conv_starred_only {
                            pal().ochre
                        } else {
                            pal().star_gold
                        })),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(if app.conv_starred_only {
                            pal().ochre
                        } else {
                            pal().ink_2
                        }))
                        .child(
                            t!("conversations.starred_count", count = starred_cnt).into_owned(),
                        ),
                ),
        )
        .child(
            div()
                .id("conv-toggle-handoff-first")
                .h(px(24.))
                .px(px(SPACE_2))
                .rounded_full()
                .flex_shrink_0()
                .bg(rgb(if handoff_first {
                    pal().indigo_soft
                } else {
                    pal().bg_soft
                }))
                .border_1()
                .border_color(rgb(if handoff_first {
                    pal().indigo_border
                } else {
                    pal().border_soft
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(SPACE_INLINE))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().bg_hover)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.conv_handoff_first = !this.conv_handoff_first;
                    this.refresh_sessions_async(cx);
                    cx.notify();
                }))
                .child(
                    Icon::new(if handoff_first {
                        IconName::ArrowRightLeft
                    } else {
                        IconName::Clock
                    })
                    .xsmall()
                    .text_color(rgb(if handoff_first {
                        pal().indigo_active
                    } else {
                        pal().ink_muted
                    })),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(if handoff_first {
                            pal().indigo_active
                        } else {
                            pal().ink_2
                        }))
                        .child(if handoff_first {
                            t!("conversations.handoff_first").into_owned()
                        } else {
                            t!("conversations.sort_by_time").into_owned()
                        }),
                ),
        )
        .child(
            div()
                .id("conv-toggle-subagents")
                .h(px(24.))
                .px(px(SPACE_2))
                .rounded_full()
                .flex_shrink_0()
                .bg(rgb(if include_subagents {
                    pal().teal_soft
                } else {
                    pal().bg_soft
                }))
                .border_1()
                .border_color(rgb(if include_subagents {
                    pal().teal_border
                } else {
                    pal().border_soft
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(SPACE_INLINE))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().bg_hover)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.conv_include_subagents = !this.conv_include_subagents;
                    this.refresh_sessions_async(cx);
                    cx.notify();
                }))
                .child(
                    Icon::new(IconName::Layers)
                        .xsmall()
                        .text_color(rgb(if include_subagents {
                            pal().teal
                        } else {
                            pal().ink_muted
                        })),
                )
                .child(
                    div()
                        .text_size(px(FONT_CAPTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(if include_subagents {
                            pal().teal
                        } else {
                            pal().ink_2
                        }))
                        .child(t!("conversations.include_subagents").into_owned()),
                ),
        );
    if compact {
        filter_row = filter_row.flex_wrap();
    }
    head = head.child(filter_row);

    if has_filters {
        let mut active_strip = h_flex().w_full().items_center().gap(px(SPACE_1)).flex_wrap();
        if let Some(ref src) = app.conv_source_filter {
            let (chip_bg, chip_fg, chip_brd) = agent_chip_colors(src);
            active_strip = active_strip.child(
                div()
                    .id("conv-chip-clear-source")
                    .h(px(22.))
                    .px(px(SPACE_2))
                    .rounded_full()
                    .bg(rgb(chip_bg))
                    .border_1()
                    .border_color(rgb(chip_brd))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(SPACE_INLINE))
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.88))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.conv_source_filter = None;
                        this.reload_snapshot(cx);
                    }))
                    .child(
                        div()
                            .text_size(px(FONT_MONO_META))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(chip_fg))
                            .child(
                                t!(
                                    "conversations.filter_source_prefix",
                                    agent = agent_compact_name(src)
                                )
                                .into_owned(),
                            ),
                    )
                    .child(
                        Icon::new(IconName::X)
                            .xsmall()
                            .text_color(rgb(chip_fg)),
                    ),
            );
        }
        if let Some(ref proj) = app.conv_project_filter {
            let label =
                crate::state::display_project_label(proj, &app.snapshot.orca_bot_names);
            active_strip = active_strip.child(
                div()
                    .id("conv-chip-clear-project")
                    .h(px(22.))
                    .px(px(SPACE_2))
                    .rounded_full()
                    .bg(rgb(pal().indigo_soft))
                    .border_1()
                    .border_color(rgb(pal().indigo_border))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(SPACE_INLINE))
                    .max_w(px(176.))
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.88))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.conv_project_filter = None;
                        this.reload_snapshot(cx);
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(pal().indigo_active))
                            .child(
                                t!(
                                    "conversations.filter_project_prefix",
                                    project = label
                                )
                                .into_owned(),
                            ),
                    )
                    .child(
                        Icon::new(IconName::X)
                            .xsmall()
                            .text_color(rgb(pal().indigo_active))
                            .flex_shrink_0(),
                    ),
            );
        }
        active_strip = active_strip.child(div().flex_1()).child(ghost_btn(
            "conv-clear-chips",
            t!("conversations.clear_all_filters").into_owned(),
            Some(IconName::X),
            true,
            cx.listener(|this, _, window, cx| {
                this.clear_conv_filters(window, cx);
            }),
        ));
        head = head.child(active_strip);
    }

    v_flex()
        .w(width)
        .min_w(px(220.))
        .h_full()
        .min_h_0()
        .flex_shrink_0()
        .rounded_l(px(11.))
        .bg(rgb(pal().bg_card))
        .border_r_1()
        .border_color(rgb(pal().border_soft))
        .child(head)
        .child(list_body)
}

fn render_reader_col(
    app: &MemoryRecallApp,
    compact: bool,
    window: &mut Window,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let page_px = if compact {
        SPACE_PAGE_COMPACT
    } else {
        SPACE_PAGE
    };
    let Some(detail) = app.snapshot.active_detail.as_ref() else {
        return v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded_r(px(11.))
            .bg(rgb(pal().bg_soft))
            .p(px(SPACE_PAGE))
            .items_center()
            .justify_center()
            .child(empty_state_card(
                IconName::MessageSquare,
                t!("conversations.pick_title").into_owned(),
                t!("conversations.pick_desc").into_owned(),
                None,
            ))
            .into_any_element();
    };

    let sess = &detail.session;
    let sid_star = sess.session_id.clone();
    let sid_priv = sess.session_id.clone();
    let is_starred = sess.is_starred;
    let is_private = sess.is_private;
    let in_q_raw = app.in_thread_query.trim();
    let in_q = in_q_raw.to_lowercase();
    let today = chrono::Local::now().date_naive();

    // Map active L1 memories linked to events in this session for O(1) lookup.
    let mut linked_map: HashMap<i64, &MemoryRecord> = HashMap::new();
    let mut session_total_l1 = 0usize;
    for m in &app.snapshot.all_memories {
        if m.status == "active" {
            if m.source_session_id.as_deref() == Some(sess.session_id.as_str()) {
                session_total_l1 += 1;
            }
            if let Some(eid) = m.source_event_id {
                linked_map.entry(eid).or_insert(m);
            }
        }
    }
    let remembered_ev_count = detail
        .events
        .iter()
        .filter(|ev| linked_map.contains_key(&ev.id))
        .count();
    let footer_saved_count = session_total_l1.max(remembered_ev_count);

    let title_row = div()
        .min_w_0()
        .text_size(px(FONT_SECTION_TITLE))
        .font_weight(FontWeight::SEMIBOLD)
        .line_height(px(24.))
        .text_color(rgb(pal().ink_focal))
        .child(sess.title.clone());

    let path_label = if sess.project_path.is_empty() {
        sess.project.clone()
    } else {
        sess.project_path.clone()
    };
    let path_display = shorten_display_path(&path_label);
    let path_for_copy = path_label.clone();

    let hidden_tool_cnt = detail
        .events
        .iter()
        .filter(|ev| is_tool_or_empty_event(ev) && event_tool_display_text(ev).is_some())
        .count();
    let hidden_synth_cnt = detail
        .events
        .iter()
        .filter(|ev| event_is_synthetic(ev))
        .count();
    let hidden_noise_cnt = hidden_tool_cnt + hidden_synth_cnt;

    // Single pass for search hits + display text across eligible events.
    let (total_search_hits, search_hits_map): (usize, HashMap<i64, Option<String>>) =
        if in_q.is_empty() {
            (0, HashMap::new())
        } else {
            let mut hits_total = 0usize;
            let mut hits_map = HashMap::new();
            for ev in &detail.events {
                let is_tool = is_tool_or_empty_event(ev);
                let is_synth = !is_tool && event_is_synthetic(ev);
                if app.conv_only_remembered && !linked_map.contains_key(&ev.id) {
                    continue;
                }
                if (is_tool || is_synth) && !app.show_tool_calls && !app.conv_only_remembered {
                    continue;
                }
                let (tool_txt, txt_ref) = if is_tool {
                    let Some(txt) = event_tool_display_text(ev) else {
                        continue;
                    };
                    (Some(txt), None)
                } else {
                    (None, Some(ev.content.as_str()))
                };
                let target = tool_txt.as_deref().or(txt_ref).unwrap_or("");
                let hits = analyze_message_text(target, in_q_raw).hit_count;
                if hits > 0 {
                    hits_total += hits;
                    hits_map.insert(ev.id, tool_txt);
                }
            }
            (hits_total, hits_map)
        };

    let mut meta_row = h_flex()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .items_center()
        .gap(px(SPACE_1))
        .text_size(px(FONT_CAPTION))
        .text_color(rgb(pal().ink_muted))
        .child(
            div()
                .flex_shrink_0()
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(pal().ink_2))
                .child(agent_short_name(&sess.source)),
        );
    if let Some((lbl, tone)) = handoff_state_badge(&sess.handoff_state) {
        meta_row = meta_row.child(pill(lbl, tone).h(px(20.)));
    }
    if is_private {
        meta_row = meta_row.child(
            pill_with_icon(
                IconName::Lock,
                t!("conversations.private_label").into_owned(),
                PillTone::Rose,
            )
            .h(px(20.)),
        );
    }
    meta_row = meta_row
        .child(div().flex_shrink_0().child("·"))
        .child(
            div()
                .id("rd-copy-path")
                .min_w_0()
                .flex_shrink_1()
                .overflow_hidden()
                .px(px(SPACE_1))
                .rounded(px(4.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(SPACE_INLINE))
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .cursor_pointer()
                .hover(|s| {
                    s.bg(rgb(pal().bg_hover))
                        .text_color(rgb(pal().indigo_active))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(path_for_copy.clone()));
                    this.show_toast_tone(
                        t!(
                            "conversations.copied_path",
                            path = path_for_copy.as_str()
                        ),
                        ToastTone::Ok,
                        cx,
                    );
                }))
                .child(div().min_w_0().flex_shrink_1().truncate().child(path_display))
                .child(
                    Icon::new(IconName::Copy)
                        .xsmall()
                        .text_color(rgb(pal().ink_muted))
                        .flex_shrink_0(),
                ),
        )
        .child(div().flex_shrink_0().child("·"))
        .child(
            div()
                .flex_shrink_0()
                .whitespace_nowrap()
                .font_family(MONO_FONT)
                .text_size(px(FONT_MONO_META))
                .child(format!(
                    "{} {}",
                    short_date(&sess.last_ts),
                    short_hhmm(&sess.last_ts)
                )),
        );

    let star_btn: AnyElement = if compact {
        compact_status_icon_btn(
            "rd-star",
            if is_starred {
                t!("conversations.starred").into_owned()
            } else {
                t!("conversations.star").into_owned()
            },
            IconName::Star,
            is_starred.then_some((
                pal().ochre_soft,
                pal().ochre,
                pal().ochre_border,
                pal().ochre_hover,
            )),
            cx.listener(move |this, _, _, cx| {
                this.toggle_session_star(sid_star.clone(), !is_starred, cx);
            }),
        )
    } else {
        action_btn(
            "rd-star",
            if is_starred {
                t!("conversations.starred").into_owned()
            } else {
                t!("conversations.star").into_owned()
            },
            if is_starred {
                BtnKind::Ochre
            } else {
                BtnKind::Secondary
            },
            Some(IconName::Star),
            false,
            false,
            cx.listener(move |this, _, _, cx| {
                this.toggle_session_star(sid_star.clone(), !is_starred, cx);
            }),
        )
        .into_any_element()
    };

    let private_btn: AnyElement = if compact {
        compact_status_icon_btn(
            "rd-private",
            if is_private {
                t!("conversations.unprivate_label").into_owned()
            } else {
                t!("conversations.private_label").into_owned()
            },
            if is_private {
                IconName::LockOpen
            } else {
                IconName::Lock
            },
            is_private.then_some((
                pal().rose_soft,
                pal().rose,
                pal().rose_border,
                pal().rose_hover,
            )),
            cx.listener(move |this, _, _, cx| {
                this.toggle_session_private(sid_priv.clone(), !is_private, cx);
            }),
        )
    } else {
        action_btn(
            "rd-private",
            if is_private {
                t!("conversations.unprivate_label").into_owned()
            } else {
                t!("conversations.private_label").into_owned()
            },
            if is_private {
                BtnKind::Danger
            } else {
                BtnKind::Secondary
            },
            Some(if is_private {
                IconName::LockOpen
            } else {
                IconName::Lock
            }),
            false,
            false,
            cx.listener(move |this, _, _, cx| {
                this.toggle_session_private(sid_priv.clone(), !is_private, cx);
            }),
        )
        .into_any_element()
    };

    let header_top = h_flex()
        .w_full()
        .items_start()
        .justify_between()
        .gap(px(SPACE_3))
        .flex_wrap()
        .child(
            h_flex()
                .flex_1()
                .min_w(px(220.))
                .items_start()
                .gap(px(SPACE_3))
                .child(agent_squircle_avatar(
                    &sess.source,
                    36.0,
                    19.0,
                    10.0,
                    Some(sess.handoff_state.as_str()),
                    pal().bg_card,
                ))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(SPACE_1))
                        .child(title_row)
                        .child(meta_row),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_GROUP))
                .flex_wrap()
                .flex_shrink_0()
                .child(star_btn)
                .child(private_btn)
                .child(action_btn(
                    "rd-transfer",
                    t!("conversations.continue_in_agent").into_owned(),
                    BtnKind::Primary,
                    Some(IconName::ArrowRightLeft),
                    false,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.open_transfer_for_active(cx);
                    }),
                )),
        );

    let mut sub_left = h_flex()
        .items_center()
        .gap(px(SPACE_2))
        .flex_wrap()
        .child(
            div().w(if compact { px(176.) } else { px(236.) }).child(
                Input::new(&app.in_thread_search_input)
                    .h(px(26.))
                    .cleanable(true)
                    .aria_label(t!("conversations.find_in_thread_aria").into_owned())
                    .prefix(
                        Icon::new(IconName::Search)
                            .xsmall()
                            .text_color(rgb(pal().ink_muted)),
                    ),
            ),
        );

    if !in_q.is_empty() {
        let hit_tone = if total_search_hits > 0 {
            PillTone::Ochre
        } else {
            PillTone::Neutral
        };
        sub_left = sub_left.child(
            pill(
                t!("conversations.search_hits", count = total_search_hits).into_owned(),
                hit_tone,
            )
            .font_family(MONO_FONT),
        );
    }

    if hidden_noise_cnt > 0 {
        let showing = app.show_tool_calls;
        let toggle_label = if showing {
            t!("conversations.show_all_tools", count = hidden_noise_cnt).into_owned()
        } else {
            t!("conversations.hidden_tools", count = hidden_noise_cnt).into_owned()
        };
        sub_left = sub_left.child(
            div()
                .id("rd-toggle-tools")
                .h(px(26.))
                .px(px(SPACE_2))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(if showing {
                    pal().indigo_border
                } else {
                    pal().border_soft
                }))
                .bg(rgb(if showing {
                    pal().indigo_soft
                } else {
                    pal().bg_soft
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(SPACE_INLINE))
                .text_color(rgb(if showing {
                    pal().indigo_active
                } else {
                    pal().ink_muted
                }))
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(rgb(if showing {
                        pal().indigo_wash
                    } else {
                        pal().bg_hover
                    }))
                    .text_color(rgb(if showing {
                        pal().indigo_active
                    } else {
                        pal().ink
                    }))
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.show_tool_calls = !this.show_tool_calls;
                    cx.notify();
                }))
                .child(
                    Icon::new(if showing {
                        IconName::Wrench
                    } else {
                        IconName::EyeOff
                    })
                    .xsmall()
                    .text_color(rgb(if showing {
                        pal().indigo_active
                    } else {
                        pal().ink_muted
                    })),
                )
                .child(toggle_label),
        );
    }

    let mut sub_toolbar = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_2))
        .flex_wrap()
        .child(sub_left);

    if remembered_ev_count > 0 || app.conv_only_remembered {
        let only_rem = app.conv_only_remembered;
        sub_toolbar = sub_toolbar.child(
            div()
                .id("rd-toggle-only-remembered")
                .h(px(26.))
                .px(px(SPACE_2))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(if only_rem {
                    pal().teal_border
                } else {
                    pal().border_soft
                }))
                .bg(rgb(if only_rem {
                    pal().teal_soft
                } else {
                    pal().bg_soft
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(SPACE_INLINE))
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(if only_rem {
                    pal().teal
                } else {
                    pal().ink_muted
                }))
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(rgb(if only_rem {
                        pal().teal_hover
                    } else {
                        pal().bg_hover
                    }))
                    .text_color(rgb(if only_rem { pal().teal } else { pal().ink }))
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.conv_only_remembered = !this.conv_only_remembered;
                    cx.notify();
                }))
                .child(Icon::new(IconName::BookmarkCheck).xsmall().text_color(rgb(
                    if only_rem {
                        pal().teal
                    } else {
                        pal().ink_muted
                    },
                )))
                .child(
                    t!(
                        "conversations.only_remembered",
                        count = remembered_ev_count
                    )
                    .into_owned(),
                ),
        );
    }

    let header = v_flex()
        .w_full()
        .px(px(page_px))
        .py(px(SPACE_3))
        .gap(px(SPACE_3))
        .rounded_tr(px(11.))
        .bg(rgb(pal().bg_card))
        .border_b_1()
        .border_color(rgb(pal().border_soft))
        .child(header_top)
        .child(sub_toolbar);

    let mut feed = v_flex().w_full().max_w(px(860.)).gap(px(SPACE_4));
    let mut visible_count = 0usize;
    let mut last_date_label: Option<String> = None;
    let turns = group_reader_turns(&detail.events);
    let footer_turn_count = sess.turn_count.max(turns.len() as i64).max(0);

    let total_events = detail.session.event_count.max(0) as usize;
    let loaded_events = detail.events.len();
    let has_more_events = total_events > loaded_events;

    let mut emit_date = |feed: &mut Div, ts: &str| {
        let lbl = session_date_group_label(ts, today);
        if last_date_label.as_deref() != Some(lbl.as_str()) {
            last_date_label = Some(lbl.clone());
            let next = std::mem::replace(feed, div()).child(render_date_pill(lbl));
            *feed = next;
        }
    };

    if in_q.is_empty() && !app.conv_only_remembered {
        let mut user_seq = 0usize;
        for (turn_idx, turn) in turns.iter().enumerate() {
            for ev in &turn.head {
                emit_date(&mut feed, &ev.ts);
                user_seq += 1;
                let linked = linked_map.get(&ev.id).copied();
                feed = feed.child(render_user_bubble(
                    app, sess, ev, user_seq, linked, in_q_raw, window, cx,
                ));
                visible_count += 1;
            }
            if !turn.steps.is_empty() {
                if let Some(step_el) =
                    render_turn_steps_divider(app, sess, turn_idx, &turn.steps, in_q_raw, cx)
                {
                    if let Some(first_step) = turn.steps.first() {
                        emit_date(&mut feed, &first_step.ts);
                    }
                    feed = feed.child(step_el);
                    visible_count += 1;
                }
            }
            if let Some(ev) = turn.final_msg {
                emit_date(&mut feed, &ev.ts);
                let linked = linked_map.get(&ev.id).copied();
                feed = feed.child(render_agent_bubble(
                    app, sess, ev, linked, true, in_q_raw, window, cx,
                ));
                visible_count += 1;
            }
        }
    } else {
        let mut user_seq = 0usize;
        for ev in &detail.events {
            let is_tool = is_tool_or_empty_event(ev);
            let is_synth = !is_tool && event_is_synthetic(ev);
            let is_rem = linked_map.contains_key(&ev.id);

            if app.conv_only_remembered && !is_rem {
                continue;
            }
            if (is_tool || is_synth) && !app.show_tool_calls && !app.conv_only_remembered {
                continue;
            }
            let display_text = if !in_q.is_empty() {
                let Some(tool_txt) = search_hits_map.get(&ev.id) else {
                    continue;
                };
                tool_txt.clone().unwrap_or_else(|| ev.content.clone())
            } else if is_tool {
                let Some(txt) = event_tool_display_text(ev) else {
                    continue;
                };
                txt
            } else {
                ev.content.clone()
            };

            emit_date(&mut feed, &ev.ts);
            visible_count += 1;

            if is_tool || is_synth {
                let step_card = v_flex()
                    .w_full()
                    .items_center()
                    .child(
                        v_flex()
                            .w_full()
                            .max_w(px(680.))
                            .rounded(px(12.))
                            .bg(rgb(pal().bg_card))
                            .border_1()
                            .border_color(rgb(pal().border_soft))
                            .p(px(SPACE_3))
                            .child(render_step_item(
                                app,
                                ev,
                                is_tool,
                                is_synth,
                                display_text,
                                in_q_raw,
                                true,
                            )),
                    );
                feed = feed.child(step_card);
            } else if ev.role == "user" {
                user_seq += 1;
                let linked = linked_map.get(&ev.id).copied();
                feed = feed.child(render_user_bubble(
                    app, sess, ev, user_seq, linked, in_q_raw, window, cx,
                ));
            } else {
                let linked = linked_map.get(&ev.id).copied();
                feed = feed.child(render_agent_bubble(
                    app, sess, ev, linked, true, in_q_raw, window, cx,
                ));
            }
        }
    }

    if has_more_events {
        let label = t!(
            "conversations.load_more",
            shown = loaded_events,
            total = total_events
        )
        .into_owned();
        feed = feed.child(
            div().w_full().flex().justify_center().child(
                div()
                    .id("load-more-events")
                    .h(px(30.))
                    .px(px(SPACE_4))
                    .rounded_full()
                    .bg(rgb(pal().bg_card))
                    .border_1()
                    .border_color(rgb(pal().border))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .text_size(px(FONT_UI_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(pal().indigo_active))
                    .hover(|s| {
                        s.bg(rgb(pal().bg_hover))
                            .border_color(rgb(pal().border_strong))
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.load_more_events(cx);
                    }))
                    .child(label),
            ),
        );
    }

    if visible_count == 0 {
        let (title, msg, cta) = if app.conv_only_remembered && in_q.is_empty() {
            (
                t!("conversations.no_match_title").into_owned(),
                t!("conversations.no_remembered_in_session").into_owned(),
                Some(
                    action_btn(
                        "rd-show-all-msgs",
                        t!("conversations.show_all_messages").into_owned(),
                        BtnKind::Secondary,
                        None,
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.conv_only_remembered = false;
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
                ),
            )
        } else if !in_q.is_empty() {
            (
                t!("conversations.no_match_title").into_owned(),
                t!("conversations.no_match_query", query = in_q_raw).into_owned(),
                Some(
                    action_btn(
                        "rd-clear-in-q",
                        t!("conversations.clear_find").into_owned(),
                        BtnKind::Secondary,
                        Some(IconName::X),
                        true,
                        false,
                        cx.listener(|this, _, window, cx| {
                            this.in_thread_query.clear();
                            this.in_thread_search_input.update(cx, |s, cx| {
                                s.set_value("", window, cx);
                            });
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
                ),
            )
        } else {
            (
                t!("conversations.no_match_title").into_owned(),
                t!("conversations.no_match_filter").into_owned(),
                None,
            )
        };
        feed = feed.child(empty_state_card(IconName::Search, title, msg, cta));
    }

    let quick_targets = pick_quick_handoff_targets(app, &sess.source);
    let mut quick_row = h_flex().items_center().gap(px(SPACE_2)).flex_wrap();
    if !compact {
        quick_row = quick_row.child(
            div()
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(pal().ink_muted))
                .child(t!("conversations.quick_handoff_to").into_owned()),
        );
    }
    for tid in quick_targets {
        let dot_hex = agent_dot_color(&tid);
        let tid_click = tid.clone();
        quick_row = quick_row.child(
            div()
                .id(SharedString::from(format!("rd-quick-handoff-{tid}")))
                .h(px(24.))
                .px(px(SPACE_2))
                .rounded(px(7.))
                .bg(rgb(pal().bg_soft))
                .border_1()
                .border_color(rgb(pal().border_soft))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(SPACE_INLINE))
                .cursor_pointer()
                .text_size(px(FONT_CAPTION))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(pal().ink_2))
                .hover(|s| {
                    s.bg(rgb(pal().bg_hover))
                        .border_color(rgb(pal().border))
                        .text_color(rgb(pal().ink))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_transfer_for_active_with_target(tid_click.clone(), cx);
                }))
                .child(agent_brand_icon(&tid, 12.0, Hsla::from(rgb(dot_hex))))
                .child(agent_compact_name(&tid)),
        );
    }

    let footer = h_flex()
        .w_full()
        .px(px(page_px))
        .py(px(SPACE_2))
        .gap(px(SPACE_3))
        .rounded_br(px(11.))
        .bg(rgb(pal().bg_card))
        .border_t_1()
        .border_color(rgb(pal().border_soft))
        .items_center()
        .justify_between()
        .flex_wrap()
        .child(
            h_flex()
                .items_center()
                .gap(px(SPACE_2))
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(pal().ink_muted))
                .child(status_dot(pal().ochre))
                .child(
                    t!(
                        "conversations.footer_archived",
                        turns = footer_turn_count,
                        saved = footer_saved_count
                    )
                    .into_owned(),
                ),
        )
        .child(quick_row);

    v_flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .min_h_0()
        .rounded_r(px(11.))
        .bg(rgb(pal().bg_soft))
        .child(header)
        .child(
            v_flex()
                .id("reader-scroll")
                .flex_1()
                .min_h_0()
                .bg(rgb(pal().bg_soft))
                .overflow_y_scrollbar()
                .child(
                    v_flex()
                        .w_full()
                        .items_center()
                        .px(px(page_px))
                        .py(px(SPACE_4))
                        .child(feed),
                ),
        )
        .child(footer)
        .into_any_element()
}
