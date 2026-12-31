//! Live Bidirectional Memory Flow Canvas (`实时记忆流转`) for `实时总览`.
//!
//! Balanced Fusion · Aurora Starport × Phase-Change Distillation:
//! - Upper **Orbital Starport** dome: ethereal elliptical arc + 34 radial tick marks +
//!   gliding luminous sector highlight + 5 official brand-icon Agent medallions centered
//!   concentrically on the orbital arc curve with inward radial docking pull and ceiling
//!   watercolor aurora glows. Layer focus stays strictly independent (hovering/clicking an
//!   Agent highlights only that Agent ↔ L0 path, never L1 or L2).
//! - Center **12-layer 3D extruded M Core**: pure mathematical 3D perspective projection
//!   inside GPUI canvas resting at a deliberate 3/4 studio tilt so machined metallic edges
//!   read immediately before any click, with a weighted 1.65s 3-stage physical flip
//!   (anticipation → gyroscopic spin → damped settle), shockwave ring, crisp slate-rimmed
//!   front M mark, and dark-slate `L0 HOT` back telemetry dial.
//! - Middle **L1 Phase-Change Distillation**: dynamically clustered organic morphing 32-point
//!   translucent liquid droplets built strictly from real L1 + non-adopted native memories
//!   (empty state when none), fed by calm column-aligned zero-gravity L2 → L1 liquid
//!   condensation drops with concave metaball fusion necks and concentric absorption ripples.
//! - Bottom **L2 56-bar session archive horizon**: soft gradient plinth and a smooth
//!   continuous dual-crest traveling wave across all 56 bars with subtle meniscus swells
//!   under active condensation streams; glow points appear only on actual write-back landings.
//! - Ambient motion runs on constant ID `"gateway-constellation-live"` (`5600ms` linear loop,
//!   integer `TAU` harmonics), while 3D flips and click bursts drive a decoupled overlay canvas.

use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use memory_core::{
    truncate_chars, CacheEventRecord, HourlyCacheBucket, MemoryRecord, NativeMemoryRecord,
};

use crate::app::MemoryRecallApp;
use crate::state::{
    cache_channel_label, cache_tier_label, short_date, short_hhmm, ActiveView, CacheDrillLevel,
    RouteCanvasTarget,
};
use crate::theme::{
    action_btn, agent_aurora_color, agent_brand_icon, agent_dot_color, agent_short_name,
    card_surface, is_builtin_ai_source, is_dark_mode, memory_kind_label, memory_kind_tone,
    modal_shadow, pal, pill,
    status_dot, BtnKind, PillTone, FONT_CAPTION, FONT_CARD_TITLE, FONT_MONO_META, MONO_FONT,
    SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_INLINE, SPACE_WELL,
};

const CANVAS_H: f32 = 516.0;
const CANVAS_H_COMPACT: f32 = 420.0;
const DEMO_PHASE: f32 = 0.72;
const AMBIENT_CONDENSATION_SEED: u64 = 0x51a7_2026;
const L2_BAR_COUNT: usize = 56;
const MAX_L1_DROPLETS: usize = 12;
const MAX_L1_DROPLETS_COMPACT: usize = 9;
const AGENT_ANGLE_OFFSETS: [f32; 5] = [-0.87, -0.42, 0.0, 0.42, 0.87];
const LIVE_SIGNAL_WINDOW_SECS: i64 = 5 * 60;
const FLIP_DURATION_MS: f32 = 1_650.0;
const FLIP_SHOCKWAVE_MS: f32 = 1_400.0;
const FLIP_DRIVER_MS: u64 = 1_750;
const PULSE_DRIVER_MS: u64 = 2_300;
const PERSPECTIVE_D: f32 = 900.0;

fn is_event_live(event_epoch: i64, now_epoch: i64) -> bool {
    now_epoch.saturating_sub(event_epoch) <= LIVE_SIGNAL_WINDOW_SECS
}

/// Latest cache event per agent inside the live window, newest agent first.
/// Replay passes a single event; live mode surfaces every concurrently active agent.
fn live_signal_events<'a>(
    events: &[&'a CacheEventRecord],
    now_epoch: i64,
) -> Vec<&'a CacheEventRecord> {
    let mut seen: Vec<String> = Vec::new();
    let mut out: Vec<&'a CacheEventRecord> = Vec::new();
    for &ev in events {
        if !is_event_live(ev.created_epoch, now_epoch) {
            continue;
        }
        let norm = normalize_agent_id(&ev.agent);
        let key = if norm.is_empty() {
            ev.agent.trim().to_ascii_lowercase()
        } else {
            norm.to_string()
        };
        if seen.iter().any(|k| *k == key) {
            continue;
        }
        seen.push(key);
        out.push(ev);
    }
    out
}

const ALL_ROUTE_AGENTS: [&str; 16] = [
    "claude",
    "codex",
    "antigravity",
    "opencode",
    "dsh",
    "cursor",
    "gemini_cli",
    "workbuddy",
    "zcode",
    "trae_cn",
    "hermes",
    "pi",
    "omp",
    "qwen_work",
    "grok_bot",
    "orca_bot",
];

#[derive(Clone)]
struct AgentNode {
    id: &'static str,
    label: String,
    accent: u32,
    aurora: u32,
    detected: bool,
    wired: bool,
    session_id: String,
    sessions_count: i64,
    calls_7d: i64,
    writes_7d: i64,
    latest_session_title: String,
    is_active: bool,
}

#[derive(Clone)]
struct L1Orb {
    /// Normalized X inside stage width (strictly within `0.21..=0.77`).
    nx: f32,
    /// Offset relative to `layout.l1_y` in pixels.
    dy: f32,
    radius: f32,
    color: u32,
    /// Dynamic visual cluster index assigned from real non-empty kind groups.
    cluster: usize,
    /// Canonical normalized kind key (`"decision"`, `"pitfall"`, `"rule"`, `"preference"`, ...).
    kind_key: String,
    /// L2 bar index directly beneath this droplet for zero-G condensation & archive write-backs.
    l2_bar_idx: usize,
    /// Deterministic float / morph phase offset.
    phase_off: f32,
    /// Optional primary micro semantic label on each cluster's hero droplet.
    micro_label: Option<String>,
    /// Real memory metadata for tooltip and Focus Inspector Dock.
    title: String,
    summary: String,
    kind_label: String,
    project: String,
    source_agent: String,
    token_estimate: i64,
    updated_short: String,
    agent_idx: Option<usize>,
}

#[derive(Clone, Copy, Default)]
struct CoalesceDeform {
    bottom_pull: f32,
    wobble_q: f32,
    wobble_env: f32,
    swell_r: f32,
    flash: f32,
}

#[derive(Clone, Copy)]
struct RisingLiquidDrop {
    orb_idx: usize,
    bx: f32,
    by: f32,
    brx: f32,
    bry: f32,
    color: u32,
    bead_alpha: f32,
    bridge_w: Option<f32>,
    trail_alpha: f32,
}

#[derive(Clone, Copy)]
struct L2SourceSlice {
    color: u32,
}

#[derive(Clone, Copy)]
struct L2BarGeom {
    cx: f32,
    top_y: f32,
    bar_w: f32,
    bar_h: f32,
    color: u32,
    wave_crest: f32,
    launch_swell: f32,
    archive_glow: f32,
}

#[derive(Clone)]
struct ActiveSignal {
    agent_idx: Option<usize>,
    /// 0 = L0, 1 = L1, 2 = L2
    tier_idx: usize,
    orb_idx: usize,
    items_count: usize,
    is_write: bool,
    hit: bool,
    color: u32,
    pill_text: String,
}

#[derive(Clone, Copy)]
struct ActiveCondensationSlot {
    orb_idx: usize,
    src_bar_idx: usize,
    u: f32,
    size_scale: f32,
    sway_sign: f32,
}

#[derive(Clone)]
struct FlowModel {
    agents: Vec<AgentNode>,
    l0_count: usize,
    l0_tokens: i64,
    l1_top_kinds: Vec<(String, usize)>,
    l1_total: usize,
    l1_orbs: Vec<L1Orb>,
    l2_sessions: i64,
    l2_events: i64,
    l2_slices: Vec<L2SourceSlice>,
    active_project: String,
    /// Newest live signal; drives single-readout consumers (burst driver, edge pills).
    signal: Option<ActiveSignal>,
    /// Every concurrently live signal (one per active agent; a single entry in replay).
    signals: Vec<ActiveSignal>,
    inspect: Option<RouteCanvasTarget>,
    hovered: Option<RouteCanvasTarget>,
    pinned: Option<RouteCanvasTarget>,
    l2_hover_bar: Option<usize>,
    hub_flipped: bool,
}

#[derive(Clone, Copy)]
struct CoinPose {
    rot_x_rad: f32,
    rot_y_rad: f32,
    scale: f32,
    shockwave: Option<f32>,
    glint_alpha: f32,
    glint_offset: f32,
    front_nz: f32,
}

#[derive(Clone, Copy)]
struct PulseBurstRender {
    agent_idx: Option<usize>,
    orb_idx: Option<usize>,
    tier_idx: usize,
    bar_idx: Option<usize>,
    items_count: usize,
    from_l2: bool,
    is_write: bool,
    progress: f32,
    color: u32,
}

#[derive(Clone, Copy)]
struct ActiveBurstDriver {
    agent_idx: Option<usize>,
    orb_idx: Option<usize>,
    tier_idx: usize,
    bar_idx: Option<usize>,
    items_count: usize,
    from_l2: bool,
    is_write: bool,
    started_at: std::time::Instant,
    color: u32,
    manual_gen: u64,
    live_eid: i64,
}

#[derive(Clone, Copy)]
struct HubPrismBezel {
    sweep_ang: f32,
    span: f32,
    alpha: f32,
    color: Hsla,
    closure: f32,
    ripple_q: Option<f32>,
    ripple_color: Hsla,
}

#[derive(Clone, Copy, Default)]
struct WriteResonanceEval {
    ag_env: f32,
    ag_ripple_q: Option<f32>,
    bezel_env: f32,
    bezel_t: f32,
    bezel_span: f32,
    wash_in_alpha: f32,
    wash_out_alpha: f32,
    land_q: Option<f32>,
    hub_closure: f32,
    orb_swell: f32,
    orb_wobble_q: f32,
    orb_wobble_env: f32,
    orb_flash: f32,
    orb_sat_boost: f32,
    l2_wave_env: f32,
    l2_wave_q: f32,
}

fn tier_write_color(tier_idx: usize, dark: bool) -> u32 {
    let p = pal();
    match tier_idx {
        0 => p.indigo,
        1 => p.teal,
        _ => {
            if dark {
                p.ochre
            } else {
                p.ochre_border
            }
        }
    }
}

fn shortest_angle_diff(from: f32, to: f32) -> f32 {
    let mut d = (to - from) % TAU;
    if d > PI {
        d -= TAU;
    } else if d < -PI {
        d += TAU;
    }
    d
}

fn mix_hsla(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let u = t.clamp(0.0, 1.0);
    let mut dh = b.h - a.h;
    if dh > 0.5 {
        dh -= 1.0;
    } else if dh < -0.5 {
        dh += 1.0;
    }
    Hsla {
        h: (a.h + dh * u).rem_euclid(1.0),
        s: a.s + (b.s - a.s) * u,
        l: a.l + (b.l - a.l) * u,
        a: a.a + (b.a - a.a) * u,
    }
}

/// Pure 3-beat evaluator for Option C (`棱镜光韵`) write resonance.
/// Strictly returns zero active energy at `prog <= 0.0` and `prog >= 1.0` for seamless wraps.
fn eval_write_resonance(tier_idx: usize, prog: f32) -> WriteResonanceEval {
    let p = prog.clamp(0.0, 1.0);
    if p <= 0.0001 || p >= 0.9999 {
        return WriteResonanceEval::default();
    }
    let mut out = WriteResonanceEval::default();

    // Beat 1 (0.00..0.42): Source agent spring breath, aurora lean, acoustic rings
    if p < 0.42 {
        let b1 = (p / 0.42).clamp(0.0, 1.0);
        out.ag_env = (b1 * PI).sin();
        out.ag_ripple_q = Some(b1);
    }

    // Beat 2 (0.15..0.65): Dual-ring M prism bezel refraction sweep & faint caustic wash
    if p > 0.15 && p < 0.65 {
        let b2 = ((p - 0.15) / 0.50).clamp(0.0, 1.0);
        let e2 = ease_in_out_cubic(b2);
        out.bezel_env = (b2 * PI).sin();
        out.bezel_t = e2;
        out.bezel_span = if tier_idx == 0 {
            0.55 + e2 * 0.95
        } else {
            0.58
        };
        if b2 < 0.52 {
            out.wash_in_alpha = 0.042 * ((b2 / 0.52) * PI).sin();
        }
        if tier_idx >= 1 && b2 > 0.30 {
            let w2 = ((b2 - 0.30) / 0.70).clamp(0.0, 1.0);
            out.wash_out_alpha = 0.050 * (w2 * PI).sin();
        }
    }

    // Beat 3 (0.38..1.00): Target tier tactile landing isolated strictly to `tier_idx`
    if p > 0.38 {
        let q = ((p - 0.38) / 0.62).clamp(0.0, 1.0);
        let env = (q * PI).sin();
        out.land_q = Some(q);
        match tier_idx {
            0 => {
                out.hub_closure = env;
            }
            1 => {
                out.orb_swell = env * 3.5;
                out.orb_wobble_q = q;
                out.orb_wobble_env = (-3.4 * q).exp() * (1.0 - q);
                out.orb_flash = (1.0 - q).powf(1.4) * 0.50;
                out.orb_sat_boost = env;
            }
            _ => {
                out.l2_wave_env = env;
                out.l2_wave_q = q;
            }
        }
    }

    out
}

fn l2_write_bar_wave(bar_idx: usize, target_bar: usize, q: f32, env: f32) -> f32 {
    if env <= 0.001 {
        return 0.0;
    }
    let d = (bar_idx as f32 - target_bar as f32).abs();
    if d > 11.0 {
        return 0.0;
    }
    let spatial = (-(d * d) / 18.0).exp();
    let wave = ((d * 0.82 - q * 5.2).cos() * 0.55 + 0.65).max(0.0);
    wave * spatial * env
}

pub fn render_route_canvas(
    app: &MemoryRecallApp,
    compact: bool,
    active_l0_all: &[&MemoryRecord],
    active_l1_all: &[&MemoryRecord],
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let recent = &app.snapshot.cache_telemetry.recent_events;
    let hourly = &app.snapshot.cache_telemetry.hourly_24h;
    let scrub_bucket: Option<(usize, &HourlyCacheBucket)> = app
        .route_scrub_hour
        .and_then(|idx| hourly.get(idx).map(|b| (idx, b)));
    let filtered_events: Vec<&CacheEventRecord> = match scrub_bucket {
        Some((_, b)) => recent
            .iter()
            .filter(|e| e.created_epoch >= b.start_epoch && e.created_epoch < b.end_epoch)
            .collect(),
        None => recent.iter().collect(),
    };
    let now_epoch = memory_core::now_iso_and_epoch().1;
    let explicit_ev: Option<&CacheEventRecord> = app
        .route_focus_event_id
        .and_then(|fid| filtered_events.iter().copied().find(|e| e.id == fid));
    let latest_ev: Option<&CacheEventRecord> = filtered_events.first().copied();
    let is_replay = scrub_bucket.is_some() || explicit_ev.is_some();
    let active_ev: Option<&CacheEventRecord> = if scrub_bucket.is_some() {
        explicit_ev
            .or_else(|| {
                scrub_bucket
                    .and_then(|(_, b)| b.latest_event_id)
                    .and_then(|lid| filtered_events.iter().copied().find(|e| e.id == lid))
            })
            .or(latest_ev)
    } else if explicit_ev.is_some() {
        explicit_ev
    } else {
        latest_ev.filter(|e| is_event_live(e.created_epoch, now_epoch))
    };

    let live_events: Vec<&CacheEventRecord> = if is_replay {
        active_ev.into_iter().collect()
    } else {
        live_signal_events(&filtered_events, now_epoch)
    };

    let model = Arc::new(build_flow_model(
        app,
        compact,
        active_l0_all,
        active_l1_all,
        &live_events,
    ));
    let animate_live = app.route_replay_enabled && !app.is_demo_mode;
    let canvas_h = if compact { CANVAS_H_COMPACT } else { CANVAS_H };
    let layout = StageLayout::new(compact).with_agent_count(model.agents.len());

    let status_badge = if let Some((_, b)) = scrub_bucket {
        pill(
            t!("route.badge_replay", hour = b.hour_label.as_str()).into_owned(),
            PillTone::Accent,
        )
    } else if let Some(ev) = explicit_ev {
        pill(
            t!("route.badge_replay", hour = short_hhmm(&ev.created_at)).into_owned(),
            PillTone::Accent,
        )
    } else if active_ev.is_some() {
        pill(t!("route.badge_live").into_owned(), PillTone::Ok)
    } else {
        pill(t!("route.badge_standby").into_owned(), PillTone::Neutral)
    };

    let header = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .flex_wrap()
        .child(
            h_flex()
                .min_w_0()
                .items_center()
                .gap(px(SPACE_2))
                .child(
                    div()
                        .text_size(px(FONT_CARD_TITLE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(pal().ink_focal))
                        .flex_shrink_0()
                        .child(t!("route.title").into_owned()),
                )
                .child(status_badge),
        )
        .child(
            h_flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(SPACE_2))
                .when(is_replay, |el| {
                    el.child(action_btn(
                        "rc-back-live-top",
                        t!("route.back_live").into_owned(),
                        BtnKind::Secondary,
                        None,
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.set_route_scrub_hour(None, cx);
                        }),
                    ))
                })
                .child(action_btn(
                    "rc-jump-cache",
                    t!("route.open_cache").into_owned(),
                    BtnKind::Ghost,
                    Some(IconName::Layers),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.set_view(ActiveView::Project);
                        this.set_cache_drill(CacheDrillLevel::Overview, cx);
                    }),
                ))
                .when_some(
                    active_ev
                        .or(latest_ev)
                        .filter(|e| !e.session_id.is_empty())
                        .cloned(),
                    |el, ev| {
                        el.child(action_btn(
                            "rc-open-session",
                            t!("route.view_session").into_owned(),
                            BtnKind::Ghost,
                            Some(IconName::ArrowUpRight),
                            true,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.jump_to_session_event(ev.session_id.clone(), None, cx);
                            }),
                        ))
                    },
                )
                .child(action_btn(
                    "rc-toggle-anim",
                    if app.route_replay_enabled {
                        t!("route.pause_anim").into_owned()
                    } else {
                        t!("route.play_anim").into_owned()
                    },
                    BtnKind::Ghost,
                    Some(if app.route_replay_enabled {
                        IconName::CircleDot
                    } else {
                        IconName::Circle
                    }),
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.route_replay_enabled = !this.route_replay_enabled;
                        cx.notify();
                    }),
                )),
        );

    let flip_elapsed_ms = app
        .route_hub_flip_started_at
        .map(|s| s.elapsed().as_secs_f32() * 1000.0);
    let flip_active = !app.is_demo_mode
        && flip_elapsed_ms.is_some_and(|ms| ms < FLIP_DRIVER_MS as f32);

    let manual_burst = app.route_pulse_burst.and_then(|b| {
        let elapsed_ms = b.started_at.elapsed().as_secs_f32() * 1000.0;
        if !app.is_demo_mode && elapsed_ms < PULSE_DRIVER_MS as f32 {
            let color = if b.is_write {
                tier_write_color(b.tier_idx, is_dark_mode())
            } else if let Some(ai) = b.agent_idx {
                model
                    .agents
                    .get(ai)
                    .map(|a| a.aurora)
                    .unwrap_or_else(|| pal().indigo)
            } else if let Some(oi) = b.orb_idx {
                model
                    .l1_orbs
                    .get(oi)
                    .map(|o| o.color)
                    .unwrap_or_else(|| pal().teal)
            } else {
                pal().indigo
            };
            Some(ActiveBurstDriver {
                agent_idx: b.agent_idx,
                orb_idx: b.orb_idx,
                tier_idx: b.tier_idx,
                bar_idx: b.bar_idx,
                items_count: b.items_count.max(1),
                from_l2: false,
                is_write: b.is_write,
                started_at: b.started_at,
                color,
                manual_gen: b.gen,
                live_eid: 0,
            })
        } else {
            None
        }
    });
    let burst_driver = manual_burst.or_else(|| {
        if app.is_demo_mode || !app.route_replay_enabled {
            return None;
        }
        let (eid, started_at) = app.route_live_event_pulse?;
        let elapsed_ms = started_at.elapsed().as_secs_f32() * 1000.0;
        if elapsed_ms >= PULSE_DRIVER_MS as f32 {
            return None;
        }
        let sig = model.signal.as_ref()?;
        let ev = active_ev?;
        if ev.id != eid {
            return None;
        }
        let color = if sig.is_write {
            tier_write_color(sig.tier_idx, is_dark_mode())
        } else if let Some(ai) = sig.agent_idx {
            model
                .agents
                .get(ai)
                .map(|a| a.aurora)
                .unwrap_or(sig.color)
        } else {
            sig.color
        };
        let orb_idx = (sig.tier_idx >= 1 && !model.l1_orbs.is_empty()).then_some(sig.orb_idx);
        let bar_idx = (sig.tier_idx == 2).then(|| {
            model
                .l1_orbs
                .get(sig.orb_idx)
                .map(|o| o.l2_bar_idx.min(L2_BAR_COUNT - 1))
                .unwrap_or(L2_BAR_COUNT / 2)
        });
        let from_l2 = !sig.is_write && sig.tier_idx == 2;
        Some(ActiveBurstDriver {
            agent_idx: sig.agent_idx,
            orb_idx,
            tier_idx: sig.tier_idx,
            bar_idx,
            items_count: sig.items_count.max(1),
            from_l2,
            is_write: sig.is_write,
            started_at,
            color,
            manual_gen: 0,
            live_eid: eid,
        })
    });
    let has_active_burst = burst_driver.is_some();

    // Layer 1: Constant-ID ambient scene canvas (never resets on flip, hover, pin, or burst)
    let anim_epoch = app.route_anim_epoch;
    let stage_scene = if animate_live {
        let anim_model = Arc::clone(&model);
        div()
            .absolute()
            .inset_0()
            .with_animation(
                SharedString::from("gateway-constellation-live"),
                Animation::new(Duration::from_millis(5600))
                    .repeat()
                    .with_easing(linear),
                move |el, phase| {
                    let m = Arc::clone(&anim_model);
                    let cycle_secs = anim_epoch.elapsed().as_secs_f32();
                    el.child(
                        canvas(
                            |bounds, _, _| bounds,
                            move |bounds, _, window, _cx| {
                                paint_ambient_scene(
                                    bounds,
                                    &m,
                                    layout,
                                    phase,
                                    cycle_secs,
                                    true,
                                    has_active_burst,
                                    window,
                                );
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                },
            )
            .into_any_element()
    } else {
        let static_model = Arc::clone(&model);
        canvas(
            |bounds, _, _| bounds,
            move |bounds, _, window, _cx| {
                paint_ambient_scene(
                    bounds,
                    &static_model,
                    layout,
                    DEMO_PHASE,
                    DEMO_PHASE * 5.6,
                    false,
                    false,
                    window,
                );
            },
        )
        .absolute()
        .inset_0()
        .into_any_element()
    };

    // Layer 2: Decoupled 3D M Core + one-shot click/live pulse burst canvas
    let overlay_scene = render_core_and_burst_layer(
        &model,
        layout,
        animate_live,
        flip_active,
        app.route_hub_flip_gen,
        app.route_hub_flip_started_at,
        burst_driver,
    );

    let bg_clear_layer = div()
        .id("rc-stage-bg")
        .absolute()
        .inset_0()
        .on_click(cx.listener(|this, _, _, cx| {
            this.clear_route_pinned_target(cx);
        }));

    const L2_ZONES: usize = 16;
    let active_write_agent = model
        .signal
        .as_ref()
        .and_then(|s| s.agent_idx)
        .or_else(|| match model.pinned {
            Some(RouteCanvasTarget::Agent(ai)) => Some(ai),
            _ => None,
        });
    let mut l2_band_hit = h_flex()
        .id("rc-l2-band")
        .absolute()
        .bottom(px(0.0))
        .left(px(140.0))
        .right(px(176.0))
        .h(px(58.0))
        .cursor_pointer()
        .on_hover(cx.listener(|this, is_over: &bool, _, cx| {
            if !*is_over {
                this.set_route_l2_hover_bar(None, cx);
            }
        }));
    for s in 0..L2_ZONES {
        let bar_idx = ((((s as f32 + 0.5) / L2_ZONES as f32) * (L2_BAR_COUNT - 1) as f32)
            .round() as usize)
            .clamp(3, L2_BAR_COUNT - 4);
        l2_band_hit = l2_band_hit.child(
            div()
                .id(SharedString::from(format!("rc-l2-strip-{s}")))
                .flex_1()
                .h_full()
                .cursor_pointer()
                .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
                    if *is_over {
                        this.set_route_l2_hover_bar(Some(bar_idx), cx);
                    }
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_route_pinned_target(RouteCanvasTarget::L2Band, cx);
                    this.trigger_route_pulse(active_write_agent, None, 2, Some(bar_idx), 1, true, cx);
                })),
        );
    }

    let droplets_hit_layer = render_l1_droplets_hit_overlay(&model, layout, compact, cx);
    let hub_hit_size = layout.coin_size + 18.0;
    let hub_hit = div()
        .id("rc-hub-l0")
        .absolute()
        .top(px(layout.hub_y - hub_hit_size * 0.5))
        .left(relative(0.5))
        .ml(px(-hub_hit_size * 0.5))
        .size(px(hub_hit_size))
        .rounded_full()
        .cursor_pointer()
        .on_hover(cx.listener(|this, is_over: &bool, _, cx| {
            if *is_over {
                this.set_route_hover_target(Some(RouteCanvasTarget::Hub), cx);
            } else if this.route_hover_target == Some(RouteCanvasTarget::Hub) {
                this.set_route_hover_target(None, cx);
            }
        }))
        .on_click(cx.listener(|this, _, _, cx| {
            this.trigger_route_hub_flip(cx);
        }));

    let agents_overlay = render_orbital_agents_overlay(&model, layout, compact, cx);
    let edge_pills = render_edge_tier_pills(&model, layout, compact, cx);
    let tooltip_overlay = render_l1_hover_tooltip(&model, layout, compact)
        .or_else(|| render_agent_hover_tooltip(&model, layout, compact));

    let stage = div()
        .relative()
        .w_full()
        .h(px(canvas_h))
        .rounded(px(12.))
        .bg(rgb(pal().bg_soft))
        .border_1()
        .border_color(rgb(pal().border_soft))
        .overflow_hidden()
        .child(stage_scene)
        .child(overlay_scene)
        .child(bg_clear_layer)
        .child(l2_band_hit)
        .child(droplets_hit_layer)
        .child(hub_hit)
        .child(agents_overlay)
        .child(edge_pills)
        .when_some(tooltip_overlay, |el, tt| el.child(tt));

    let inspector_dock = render_stage_inspector_dock(&model, compact, cx);
    let scrubber = render_24h_scrubber(hourly, scrub_bucket, cx);
    let ticker = render_recent_ticker(&filtered_events, active_ev, scrub_bucket, cx);

    card_surface()
        .w_full()
        .gap(px(SPACE_WELL))
        .child(header)
        .child(stage)
        .child(inspector_dock)
        .child(scrubber)
        .child(ticker)
}

fn render_core_and_burst_layer(
    model: &Arc<FlowModel>,
    layout: StageLayout,
    animate_live: bool,
    flip_active: bool,
    flip_gen: u64,
    flip_started_at: Option<std::time::Instant>,
    burst_driver: Option<ActiveBurstDriver>,
) -> AnyElement {
    let hub_flipped = model.hub_flipped;
    let l0_tok_str = format_short_tok(model.l0_tokens);
    let back_title = t!("route.hub_back_title").into_owned();
    let coin_sz = layout.coin_size;

    let build_back_text = move |alpha: f32| -> AnyElement {
        if alpha <= 0.01 {
            return div().into_any_element();
        }
        v_flex()
            .absolute()
            .top(px(layout.hub_y - coin_sz * 0.34))
            .left(relative(0.5))
            .ml(px(-coin_sz * 0.48))
            .w(px(coin_sz * 0.96))
            .items_center()
            .justify_center()
            .gap(px(1.0))
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Hsla {
                        a: alpha,
                        ..Hsla::from(rgb(0xf1f5f9))
                    })
                    .whitespace_nowrap()
                    .child(back_title.clone()),
            )
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(Hsla {
                        a: alpha,
                        ..Hsla::from(rgb(0x38bdf8))
                    })
                    .whitespace_nowrap()
                    .child(l0_tok_str.clone()),
            )
            .into_any_element()
    };

    if flip_active || burst_driver.is_some() {
        let driver_ms = if burst_driver.is_some() && flip_active {
            PULSE_DRIVER_MS.max(FLIP_DRIVER_MS)
        } else if burst_driver.is_some() {
            PULSE_DRIVER_MS
        } else {
            FLIP_DRIVER_MS
        };
        let (manual_gen, live_eid) = burst_driver
            .map(|b| (b.manual_gen, b.live_eid))
            .unwrap_or((0, 0));
        let m = Arc::clone(model);
        let driver_id = SharedString::from(format!("rc-core-drv-{flip_gen}-{manual_gen}-{live_eid}"));
        div()
            .absolute()
            .inset_0()
            .with_animation(
                driver_id,
                Animation::new(Duration::from_millis(driver_ms)).with_easing(linear),
                move |el, anim_t| {
                    let flip_ms = flip_started_at
                        .map(|s| s.elapsed().as_secs_f32() * 1000.0)
                        .or_else(|| flip_active.then_some(anim_t * FLIP_DRIVER_MS as f32));
                    let pose = compute_coin_pose(hub_flipped, flip_ms, DEMO_PHASE, animate_live);
                    let burst = burst_driver.and_then(|b| {
                        let ems = b.started_at.elapsed().as_secs_f32() * 1000.0;
                        let prog = (ems / PULSE_DRIVER_MS as f32).clamp(0.0, 1.0);
                        (ems < PULSE_DRIVER_MS as f32).then_some(PulseBurstRender {
                            agent_idx: b.agent_idx,
                            orb_idx: b.orb_idx,
                            tier_idx: b.tier_idx,
                            bar_idx: b.bar_idx,
                            items_count: b.items_count,
                            from_l2: b.from_l2,
                            is_write: b.is_write,
                            progress: prog,
                            color: b.color,
                        })
                    });
                    let write_toast = burst
                        .filter(|b| b.is_write && animate_live)
                        .and_then(|b| build_write_toast(&m, layout, b));
                    let back_alpha = ((-pose.front_nz - 0.40) / 0.56).clamp(0.0, 1.0);
                    let mm = Arc::clone(&m);
                    el.child(
                        canvas(
                            |bounds, _, _| bounds,
                            move |bounds, _, window, _cx| {
                                paint_core_and_burst_scene(
                                    bounds,
                                    &mm,
                                    layout,
                                    pose,
                                    burst,
                                    DEMO_PHASE,
                                    animate_live,
                                    window,
                                );
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(build_back_text(back_alpha))
                    .when_some(write_toast, |el, toast| el.child(toast))
                },
            )
            .into_any_element()
    } else if animate_live {
        let m = Arc::clone(model);
        div()
            .absolute()
            .inset_0()
            .with_animation(
                SharedString::from("rc-core-idle-live"),
                Animation::new(Duration::from_millis(5600))
                    .repeat()
                    .with_easing(linear),
                move |el, phase| {
                    let pose = compute_coin_pose(hub_flipped, None, phase, true);
                    let back_alpha = ((-pose.front_nz - 0.40) / 0.56).clamp(0.0, 1.0);
                    let mm = Arc::clone(&m);
                    el.child(
                        canvas(
                            |bounds, _, _| bounds,
                            move |bounds, _, window, _cx| {
                                paint_core_and_burst_scene(
                                    bounds,
                                    &mm,
                                    layout,
                                    pose,
                                    None,
                                    phase,
                                    true,
                                    window,
                                );
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(build_back_text(back_alpha))
                },
            )
            .into_any_element()
    } else {
        let m = Arc::clone(model);
        let rest_pose = compute_coin_pose(hub_flipped, None, DEMO_PHASE, false);
        let back_alpha = ((-rest_pose.front_nz - 0.40) / 0.56).clamp(0.0, 1.0);
        div()
            .absolute()
            .inset_0()
            .child(
                canvas(
                    |bounds, _, _| bounds,
                    move |bounds, _, window, _cx| {
                        paint_core_and_burst_scene(
                            bounds,
                            &m,
                            layout,
                            rest_pose,
                            None,
                            DEMO_PHASE,
                            false,
                            window,
                        );
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(build_back_text(back_alpha))
            .into_any_element()
    }
}

// ---------------------------------------------------------------------------
// Interactive Overlays (Orbital Brand Medallions, L1 Droplets + Tooltip, Pills)
// ---------------------------------------------------------------------------

fn render_l1_droplets_hit_overlay(
    model: &FlowModel,
    layout: StageLayout,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let p = pal();
    let dark = is_dark_mode();
    let mut layer = div().absolute().inset_0();
    if model.l1_orbs.is_empty() {
        return layer.child(
            div()
                .absolute()
                .left(relative(0.5))
                .ml(px(if compact { -132.0 } else { -168.0 }))
                .top(px(layout.l1_y - 13.0))
                .w(px(if compact { 264.0 } else { 336.0 }))
                .h(px(26.0))
                .px(px(SPACE_3))
                .rounded_full()
                .bg(Hsla {
                    a: if dark { 0.80 } else { 0.86 },
                    ..Hsla::from(rgb(p.bg_card))
                })
                .border_1()
                .border_color(rgb(p.border_soft))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(FONT_MONO_META))
                .text_color(rgb(p.ink_muted))
                .whitespace_nowrap()
                .truncate()
                .child(t!("route.l1_empty_stage").into_owned()),
        );
    }
    for (i, orb) in model.l1_orbs.iter().enumerate() {
        let target = RouteCanvasTarget::Orb(i);
        let hit_sz = (orb.radius * 2.0 + 14.0).max(36.0);
        let orb_hsla = Hsla::from(rgb(orb.color));
        let label_col = if dark {
            Hsla { a: 0.94, ..orb_hsla }
        } else {
            Hsla {
                l: (orb_hsla.l * 0.72).clamp(0.18, 0.45),
                a: 0.94,
                ..orb_hsla
            }
        };

        layer = layer.child(
            div()
                .id(SharedString::from(format!("rc-orb-{i}")))
                .absolute()
                .left(relative(orb.nx))
                .ml(px(-hit_sz * 0.5))
                .top(px(layout.l1_y + orb.dy - hit_sz * 0.5))
                .size(px(hit_sz))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
                    if *is_over {
                        this.set_route_hover_target(Some(target), cx);
                    } else if this.route_hover_target == Some(target) {
                        this.set_route_hover_target(None, cx);
                    }
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_route_pinned_target(target, cx);
                    // Independent L1 -> L0 siphon burst (does not illuminate top Agents).
                    this.trigger_route_pulse(None, Some(i), 1, None, 1, false, cx);
                }))
                .when(!compact, |el| {
                    el.when_some(orb.micro_label.clone(), |el, lbl| {
                        el.child(
                            div()
                                .text_size(px(FONT_MONO_META))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(label_col)
                                .whitespace_nowrap()
                                .child(lbl),
                        )
                    })
                }),
        );
    }
    layer
}

fn render_l1_hover_tooltip(
    model: &FlowModel,
    layout: StageLayout,
    compact: bool,
) -> Option<AnyElement> {
    let Some(RouteCanvasTarget::Orb(oi)) = model.hovered else {
        return None;
    };
    let orb = model.l1_orbs.get(oi)?;
    let p = pal();
    let dark = is_dark_mode();
    let tt_w = if compact { 216.0 } else { 248.0 };
    let left_offset = if orb.nx < 0.28 {
        -tt_w * 0.26
    } else if orb.nx > 0.72 {
        -tt_w * 0.74
    } else {
        -tt_w * 0.5
    };
    let top_y = (layout.l1_y + orb.dy - orb.radius - 108.0).max(12.0);
    let snippet = if !orb.summary.trim().is_empty() {
        truncate_chars(&orb.summary, 48)
    } else {
        truncate_chars(&orb.title, 48)
    };
    let mut foot_parts = Vec::new();
    if !orb.project.is_empty() {
        foot_parts.push(orb.project.clone());
    }
    if !orb.source_agent.is_empty() && !is_builtin_ai_source(&orb.source_agent) {
        foot_parts.push(agent_short_name(&orb.source_agent).to_string());
    }
    let foot_left = if foot_parts.is_empty() {
        orb.kind_label.clone()
    } else {
        foot_parts.join(" · ")
    };
    let tok_label = if orb.token_estimate > 0 {
        t!("route.tooltip_tok", tok = orb.token_estimate).into_owned()
    } else {
        orb.updated_short.clone()
    };

    Some(
        div()
            .id("rc-l1-tooltip")
            .absolute()
            .left(relative(orb.nx))
            .ml(px(left_offset))
            .top(px(top_y))
            .w(px(tt_w))
            .p(px(SPACE_3))
            .rounded(px(12.))
            .bg(Hsla {
                a: if dark { 0.94 } else { 0.96 },
                ..Hsla::from(rgb(p.bg_card))
            })
            .border_1()
            .border_color(rgb(p.border))
            .shadow(modal_shadow())
            .flex()
            .flex_col()
            .gap(px(SPACE_1))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_2))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(SPACE_INLINE))
                            .child(status_dot(orb.color))
                            .child(
                                div()
                                    .text_size(px(FONT_MONO_META))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(p.ink_focal))
                                    .child(
                                        t!("route.tooltip_tier_prefix", kind = orb.kind_label)
                                            .into_owned(),
                                    ),
                            ),
                    )
                    .when(!tok_label.is_empty(), |el| {
                        el.child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(p.ink_muted))
                                .child(tok_label),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(px(FONT_CAPTION))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(p.ink_2))
                    .line_height(px(16.))
                    .child(snippet),
            )
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_2))
                    .pt(px(SPACE_1))
                    .border_t_1()
                    .border_color(rgb(p.border_soft))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(p.ink_muted))
                            .child(foot_left),
                    )
                    .when(!orb.updated_short.is_empty(), |el| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(p.ink_muted))
                                .child(orb.updated_short.clone()),
                        )
                    }),
            )
            .into_any_element(),
    )
}

fn render_agent_hover_tooltip(
    model: &FlowModel,
    layout: StageLayout,
    compact: bool,
) -> Option<AnyElement> {
    let Some(RouteCanvasTarget::Agent(ai)) = model.hovered else {
        return None;
    };
    let ag = model.agents.get(ai)?;
    let p = pal();
    let dark = is_dark_mode();
    let (nx, base_y, dx, dy) = layout.agent_orbital_coords(ai, 1.0);
    let tt_w = if compact { 208.0 } else { 236.0 };
    let left_offset = if nx < 0.28 {
        -tt_w * 0.22 + dx
    } else if nx > 0.72 {
        -tt_w * 0.78 + dx
    } else {
        -tt_w * 0.5 + dx
    };
    let top_y = base_y + dy + layout.medallion_size * 0.5 + 32.0;
    let status_text = if ag.wired {
        t!("route.agent_wired").into_owned()
    } else if ag.detected || ag.is_active {
        t!("route.agent_detected").into_owned()
    } else {
        t!("route.agent_missing").into_owned()
    };
    let status_tone = if ag.wired {
        PillTone::Ok
    } else if ag.detected || ag.is_active {
        PillTone::Ochre
    } else {
        PillTone::Neutral
    };
    let mut stats = vec![t!(
        "route.agent_sessions",
        count = format_int_commas(ag.sessions_count)
    )
    .into_owned()];
    if ag.calls_7d > 0 {
        stats.push(t!("route.agent_reads_7d", count = ag.calls_7d).into_owned());
    }
    if ag.writes_7d > 0 {
        stats.push(t!("route.agent_writes_7d", count = ag.writes_7d).into_owned());
    }

    Some(
        div()
            .id("rc-agent-tooltip")
            .absolute()
            .left(relative(nx))
            .ml(px(left_offset))
            .top(px(top_y))
            .w(px(tt_w))
            .p(px(SPACE_3))
            .rounded(px(12.))
            .bg(Hsla {
                a: if dark { 0.94 } else { 0.96 },
                ..Hsla::from(rgb(p.bg_card))
            })
            .border_1()
            .border_color(rgb(p.border))
            .shadow(modal_shadow())
            .flex()
            .flex_col()
            .gap(px(SPACE_1))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(SPACE_2))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(px(SPACE_INLINE))
                            .child(agent_brand_icon(ag.id, 13.0, Hsla::from(rgb(ag.accent))))
                            .child(
                                div()
                                    .text_size(px(FONT_CAPTION))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(p.ink_focal))
                                    .child(ag.label.clone()),
                            ),
                    )
                    .child(pill(status_text, status_tone)),
            )
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(p.ink_muted))
                    .child(stats.join(" · ")),
            )
            .when(!ag.latest_session_title.is_empty(), |el| {
                el.child(
                    div()
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(p.ink_2))
                        .truncate()
                        .child(
                            t!(
                                "route.agent_latest",
                                title = truncate_chars(&ag.latest_session_title, 28)
                            )
                            .into_owned(),
                        ),
                )
            })
            .into_any_element(),
    )
}

/// Official brand SVG medallions centered mathematically on `(pt.0, pt.1)` along the orbital arc.
fn render_orbital_agents_overlay(
    model: &FlowModel,
    layout: StageLayout,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let p = pal();
    let dark = is_dark_mode();
    let mut layer = div().absolute().inset_0();
    let hit_w = if compact { 88.0 } else { 108.0 };
    let med_sz = layout.medallion_size;
    let icon_sz = if compact { 15.0 } else { 18.0 };

    for (idx, ag) in model.agents.iter().enumerate() {
        let target = RouteCanvasTarget::Agent(idx);
        let is_inspect = model.inspect == Some(target);
        let is_pinned = model.pinned == Some(target);
        let is_focus = is_pinned || is_inspect || ag.is_active;
        let dock = if is_focus { 1.0 } else { 0.0 };
        let (nx, base_y, dx, dy) = layout.agent_orbital_coords(idx, dock);

        let aurora_hsla = Hsla::from(rgb(ag.aurora));
        let med_border = if is_focus {
            Hsla {
                a: 0.90,
                ..aurora_hsla
            }
        } else if ag.wired {
            Hsla {
                a: if dark { 0.50 } else { 0.42 },
                ..aurora_hsla
            }
        } else {
            Hsla::from(rgb(p.border))
        };
        let med_bg = if dark {
            Hsla {
                a: if is_focus { 0.98 } else { 0.92 },
                ..Hsla::from(rgb(p.bg_card))
            }
        } else {
            Hsla {
                a: if is_focus { 1.0 } else { 0.96 },
                ..Hsla::from(rgb(p.bg_card))
            }
        };
        let icon_col = if ag.wired || ag.detected || is_focus {
            Hsla::from(rgb(ag.accent))
        } else {
            Hsla {
                a: 0.58,
                ..Hsla::from(rgb(ag.accent))
            }
        };
        let text_col = if is_focus {
            rgb(p.ink_focal)
        } else if ag.wired {
            rgb(p.ink)
        } else if ag.detected {
            rgb(p.ink_2)
        } else {
            rgb(p.ink_muted)
        };

        layer = layer.child(
            div()
                .id(SharedString::from(format!("rc-agent-{idx}")))
                .absolute()
                .left(relative(nx))
                .ml(px(-hit_w * 0.5 + dx))
                .top(px(base_y - med_sz * 0.5 + dy))
                .w(px(hit_w))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(SPACE_1))
                .cursor_pointer()
                .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
                    if *is_over {
                        this.set_route_hover_target(Some(target), cx);
                    } else if this.route_hover_target == Some(target) {
                        this.set_route_hover_target(None, cx);
                    }
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_route_pinned_target(target, cx);
                    // Independent L0 <-> Agent recall burst (does not illuminate L1 or L2).
                    this.trigger_route_pulse(Some(idx), None, 0, None, 1, false, cx);
                }))
                // Circular brand medallion strictly centered at (pt.0, pt.1) on the orbital tick arc.
                .child(
                    div()
                        .size(px(med_sz))
                        .rounded_full()
                        .bg(med_bg)
                        .border(px(if is_focus { 1.6 } else { 1.1 }))
                        .border_color(med_border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .child(agent_brand_icon(ag.id, icon_sz, icon_col)),
                )
                // Clean borderless label + 7d count positioned neatly below the concentric ring.
                .child(
                    h_flex()
                        .items_center()
                        .justify_center()
                        .gap(px(SPACE_INLINE))
                        .child(
                            div()
                                .text_size(px(if compact { FONT_CAPTION } else { 12.0 }))
                                .font_weight(if is_focus {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(text_col)
                                .whitespace_nowrap()
                                .child(ag.label.clone()),
                        )
                        .when(!compact && ag.calls_7d > 0, |el| {
                            el.child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(FONT_MONO_META))
                                    .text_color(rgb(if is_focus {
                                        ag.aurora
                                    } else {
                                        p.ink_muted
                                    }))
                                    .whitespace_nowrap()
                                    .child(format!("{}", ag.calls_7d)),
                            )
                        }),
                ),
        );
    }

    layer
}

fn render_edge_tier_pills(
    model: &FlowModel,
    layout: StageLayout,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let p = pal();
    let dark = is_dark_mode();
    let pill_bg = Hsla {
        a: if dark { 0.88 } else { 0.92 },
        ..Hsla::from(rgb(p.bg_card))
    };

    let tier_live = |tier: usize| model.signals.iter().any(|s| s.tier_idx == tier);
    let hover_l0 = matches!(model.inspect, Some(RouteCanvasTarget::Hub));
    let hover_l1 = matches!(model.inspect, Some(RouteCanvasTarget::Orb(_)));
    let hover_l2 = matches!(model.inspect, Some(RouteCanvasTarget::L2Band));

    let (l0_right_dot, l0_right_text, l0_right_brd, l0_right_fg) = match model.signal.as_ref() {
        Some(sig) if sig.is_write || sig.hit => (
            sig.color,
            sig.pill_text.clone(),
            Hsla::from(rgb(p.border_selected)),
            p.ink_focal,
        ),
        Some(sig) => (
            p.dot_idle,
            sig.pill_text.clone(),
            Hsla::from(rgb(p.border)),
            p.ink_2,
        ),
        None => (
            p.indigo,
            t!(
                "route.l0_readout",
                count = model.l0_count,
                tok = format_short_tok(model.l0_tokens)
            )
            .into_owned(),
            Hsla::from(rgb(p.border_soft)),
            p.ink_2,
        ),
    };

    let l1_right_text = if compact || model.l1_top_kinds.is_empty() {
        t!(
            "route.l1_readout_compact",
            count = format_int_commas(model.l1_total as i64)
        )
        .into_owned()
    } else {
        let breakdown = model
            .l1_top_kinds
            .iter()
            .map(|(lbl, cnt)| format!("{lbl} {}", format_int_commas(*cnt as i64)))
            .collect::<Vec<_>>()
            .join(" · ");
        t!(
            "route.l1_readout",
            count = format_int_commas(model.l1_total as i64),
            breakdown = breakdown
        )
        .into_owned()
    };
    let l2_right_text = t!(
        "route.l2_readout",
        sessions = format_int_commas(model.l2_sessions),
        events = format_compact_count(model.l2_events)
    )
    .into_owned();

    let l1_hover_orb = model
        .signal
        .as_ref()
        .map(|s| s.orb_idx)
        .unwrap_or(0)
        .min(model.l1_orbs.len().saturating_sub(1));

    let make_left_pill = |id: &'static str,
                          label: String,
                          accent: u32,
                          wash: u32,
                          is_active: bool,
                          tier: CacheDrillLevel,
                          preview_target: RouteCanvasTarget,
                          cx: &mut Context<MemoryRecallApp>| {
        let brd = if is_active {
            Hsla::from(rgb(accent))
        } else {
            Hsla {
                a: if dark { 0.56 } else { 0.42 },
                ..Hsla::from(rgb(accent))
            }
        };
        let bg = if is_active {
            Hsla {
                a: if dark { 0.90 } else { 0.94 },
                ..Hsla::from(rgb(wash))
            }
        } else {
            pill_bg
        };
        div()
            .id(id)
            .h(px(26.))
            .px(px(SPACE_3))
            .rounded_full()
            .bg(bg)
            .border_1()
            .border_color(brd)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(SPACE_INLINE))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(pal().bg_hover)))
            .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
                if *is_over {
                    this.set_route_hover_target(Some(preview_target), cx);
                } else if this.route_hover_target == Some(preview_target) {
                    this.set_route_hover_target(None, cx);
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_view(ActiveView::Project);
                this.set_cache_drill(tier, cx);
            }))
            .child(status_dot(accent))
            .child(
                div()
                    .text_size(px(FONT_MONO_META))
                    .font_family(MONO_FONT)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.ink_focal))
                    .whitespace_nowrap()
                    .child(label),
            )
    };

    let make_right_pill = |dot: u32, text: String, brd: Hsla, fg: u32| {
        h_flex()
            .h(px(26.))
            .px(px(SPACE_3))
            .rounded_full()
            .bg(pill_bg)
            .border_1()
            .border_color(brd)
            .items_center()
            .gap(px(SPACE_INLINE))
            .child(status_dot(dot))
            .child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(fg))
                    .whitespace_nowrap()
                    .child(text),
            )
    };

    let l0_label = if compact {
        t!("route.l0_pill_compact").into_owned()
    } else {
        t!("route.l0_pill").into_owned()
    };

    div()
        .absolute()
        .inset_0()
        // Left edge tier pills
        .child(
            div()
                .absolute()
                .left(px(SPACE_4))
                .top(px(layout.hub_y - 13.0))
                .child(make_left_pill(
                    "rc-pill-l0",
                    l0_label,
                    p.indigo,
                    p.indigo_wash,
                    tier_live(0) || hover_l0,
                    CacheDrillLevel::L0,
                    RouteCanvasTarget::Hub,
                    cx,
                )),
        )
        .child(
            div()
                .absolute()
                .left(px(SPACE_4))
                .top(px(layout.l1_y - 13.0))
                .child(make_left_pill(
                    "rc-pill-l1",
                    t!("route.l1_pill").into_owned(),
                    p.teal,
                    p.teal_soft,
                    tier_live(1) || hover_l1,
                    CacheDrillLevel::L1,
                    RouteCanvasTarget::Orb(l1_hover_orb),
                    cx,
                )),
        )
        .child(
            div()
                .absolute()
                .left(px(SPACE_4))
                .bottom(px(SPACE_3))
                .child(make_left_pill(
                    "rc-pill-l2",
                    t!("route.l2_pill").into_owned(),
                    p.ochre,
                    p.ochre_soft,
                    tier_live(2) || hover_l2,
                    CacheDrillLevel::L2,
                    RouteCanvasTarget::L2Band,
                    cx,
                )),
        )
        // Right edge live readouts
        .child({
            let replay_spec = model.signal.as_ref().map(|sig| {
                let orb_opt =
                    (sig.tier_idx >= 1 && !model.l1_orbs.is_empty()).then_some(sig.orb_idx);
                let bar_opt = (sig.tier_idx == 2).then(|| {
                    model
                        .l1_orbs
                        .get(sig.orb_idx)
                        .map(|o| o.l2_bar_idx.min(L2_BAR_COUNT - 1))
                        .unwrap_or(L2_BAR_COUNT / 2)
                });
                (
                    sig.agent_idx,
                    orb_opt,
                    sig.tier_idx,
                    bar_opt,
                    sig.items_count,
                    sig.is_write,
                )
            });
            div()
                .id("rc-pill-sig-replay")
                .absolute()
                .right(px(SPACE_4))
                .top(px(layout.hub_y - 13.0))
                .rounded_full()
                .cursor_pointer()
                .hover(|s| s.opacity(0.90))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some((ai, oi, ti, bi, cnt, is_w)) = replay_spec {
                        this.trigger_route_pulse(ai, oi, ti, bi, cnt, is_w, cx);
                    } else {
                        this.trigger_route_pulse(None, None, 0, None, 1, true, cx);
                    }
                }))
                .child(make_right_pill(
                    l0_right_dot,
                    l0_right_text,
                    l0_right_brd,
                    l0_right_fg,
                ))
        })
        .child(
            div()
                .absolute()
                .right(px(SPACE_4))
                .top(px(layout.l1_y - 13.0))
                .child(make_right_pill(
                    p.teal,
                    l1_right_text,
                    Hsla::from(rgb(if tier_live(1) || hover_l1 {
                        p.teal_border
                    } else {
                        p.border_soft
                    })),
                    p.ink_2,
                )),
        )
        .child(
            div()
                .absolute()
                .right(px(SPACE_4))
                .bottom(px(SPACE_3))
                .child(make_right_pill(
                    p.ochre,
                    l2_right_text,
                    Hsla::from(rgb(if tier_live(2) || hover_l2 {
                        p.ochre_border
                    } else {
                        p.border_soft
                    })),
                    p.ink_2,
                )),
        )
}

// ---------------------------------------------------------------------------
// Reserved 36px Interactive Focus Inspector Dock (Zero Layout Shift)
// ---------------------------------------------------------------------------

fn render_stage_inspector_dock(
    model: &FlowModel,
    compact: bool,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let p = pal();
    let is_pinned = model.pinned.is_some();

    let mut left = h_flex().min_w_0().flex_1().items_center().gap(px(SPACE_2));
    let mut right = h_flex().flex_shrink_0().items_center().gap(px(SPACE_2));

    match model.inspect {
        Some(RouteCanvasTarget::Agent(idx)) => {
            if let Some(ag) = model.agents.get(idx) {
                let status_text = if ag.wired {
                    t!("route.agent_wired").into_owned()
                } else if ag.detected || ag.is_active {
                    t!("route.agent_detected").into_owned()
                } else {
                    t!("route.agent_missing").into_owned()
                };
                let status_tone = if ag.wired {
                    PillTone::Ok
                } else if ag.detected || ag.is_active {
                    PillTone::Ochre
                } else {
                    PillTone::Neutral
                };
                let mut parts = vec![t!(
                    "route.agent_sessions",
                    count = format_int_commas(ag.sessions_count)
                )
                .into_owned()];
                if ag.calls_7d > 0 {
                    parts.push(t!("route.agent_reads_7d", count = ag.calls_7d).into_owned());
                }
                if ag.writes_7d > 0 {
                    parts.push(t!("route.agent_writes_7d", count = ag.writes_7d).into_owned());
                }
                if !compact && !ag.latest_session_title.is_empty() {
                    parts.push(
                        t!(
                            "route.agent_latest",
                            title = truncate_chars(&ag.latest_session_title, 20)
                        )
                        .into_owned(),
                    );
                }

                left = left
                    .child(agent_brand_icon(
                        ag.id,
                        14.0,
                        Hsla::from(rgb(ag.accent)),
                    ))
                    .child(
                        div()
                            .text_size(px(FONT_CAPTION))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.ink_focal))
                            .flex_shrink_0()
                            .child(ag.label.clone()),
                    )
                    .child(pill(status_text, status_tone))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(p.ink_muted))
                            .child(parts.join(" · ")),
                    );

                let ag_id = ag.id.to_string();
                let ag_sid = if ag.session_id.is_empty() {
                    None
                } else {
                    Some(ag.session_id.clone())
                };
                if ag.detected || ag.sessions_count > 0 {
                    right = right.child(action_btn(
                        "rc-dock-agent-sess",
                        t!("route.agent_view_sessions", agent = ag.label).into_owned(),
                        BtnKind::Secondary,
                        None,
                        true,
                        false,
                        cx.listener(move |this, _, _, cx| {
                            this.open_agent_conversations(ag_id.clone(), ag_sid.clone(), cx);
                        }),
                    ));
                }
                if !ag.wired {
                    right = right.child(action_btn(
                        "rc-dock-agent-connect",
                        t!("route.agent_configure").into_owned(),
                        if ag.detected || ag.sessions_count > 0 {
                            BtnKind::Ghost
                        } else {
                            BtnKind::Secondary
                        },
                        Some(IconName::Plug),
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.set_view(ActiveView::Connect);
                            this.refresh_connect_preview(cx);
                            cx.notify();
                        }),
                    ));
                }
            }
        }
        Some(RouteCanvasTarget::Hub) => {
            left = left
                .child(status_dot(p.indigo))
                .child(pill(t!("route.l0_pill").into_owned(), PillTone::Accent))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(p.ink_muted))
                        .child(
                            t!(
                                "route.dock_l0_meta",
                                count = model.l0_count,
                                tok = format_short_tok(model.l0_tokens)
                            )
                            .into_owned(),
                        ),
                );
            right = right.child(action_btn(
                "rc-dock-l0",
                t!("route.dock_l0_btn").into_owned(),
                BtnKind::Secondary,
                None,
                true,
                false,
                cx.listener(|this, _, _, cx| {
                    this.set_view(ActiveView::Project);
                    this.set_cache_drill(CacheDrillLevel::L0, cx);
                }),
            ));
        }
        Some(RouteCanvasTarget::Orb(oi)) => {
            if let Some(orb) = model.l1_orbs.get(oi) {
                let mut meta_parts = Vec::new();
                if !orb.project.is_empty() {
                    meta_parts.push(orb.project.clone());
                }
                if !orb.source_agent.is_empty() && !is_builtin_ai_source(&orb.source_agent) {
                    meta_parts.push(agent_short_name(&orb.source_agent).to_string());
                }
                left = left
                    .child(status_dot(orb.color))
                    .child(pill(orb.kind_label.clone(), memory_kind_tone(&orb.kind_key)))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(FONT_CAPTION))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.ink_focal))
                            .child(truncate_chars(&orb.title, if compact { 24 } else { 42 })),
                    )
                    .when(!compact && !meta_parts.is_empty(), |el| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(p.ink_muted))
                                .child(meta_parts.join(" · ")),
                        )
                    });
                right = right.child(action_btn(
                    "rc-dock-l1",
                    t!("route.dock_l1_btn").into_owned(),
                    BtnKind::Secondary,
                    None,
                    true,
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.set_view(ActiveView::Project);
                        this.cache_l1_cat = "all".to_string();
                        this.set_cache_drill(CacheDrillLevel::L1, cx);
                    }),
                ));
            }
        }
        Some(RouteCanvasTarget::L2Band) => {
            left = left
                .child(status_dot(p.ochre))
                .child(pill(t!("route.l2_pill").into_owned(), PillTone::Ochre))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(MONO_FONT)
                        .text_size(px(FONT_MONO_META))
                        .text_color(rgb(p.ink_muted))
                        .child(
                            t!(
                                "route.dock_l2_meta",
                                sessions = format_int_commas(model.l2_sessions),
                                events = format_int_commas(model.l2_events)
                            )
                            .into_owned(),
                        ),
                );
            right = right.child(action_btn(
                "rc-dock-l2",
                t!("route.dock_l2_btn").into_owned(),
                BtnKind::Secondary,
                None,
                true,
                false,
                cx.listener(|this, _, _, cx| {
                    this.set_view(ActiveView::Project);
                    this.set_cache_drill(CacheDrillLevel::L2, cx);
                }),
            ));
        }
        None => {
            left = left.child(status_dot(if !model.signals.is_empty() {
                p.ok_dot
            } else {
                p.dot_idle
            }));
            right = right.child(
                div()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .text_color(rgb(p.ink_muted))
                    .whitespace_nowrap()
                    .child(t!("route.hub_flip_hint").into_owned()),
            );
        }
    }

    if is_pinned {
        right = right.child(action_btn(
            "rc-dock-unpin",
            t!("route.dock_unpin").into_owned(),
            BtnKind::Ghost,
            None,
            true,
            false,
            cx.listener(|this, _, _, cx| {
                this.clear_route_pinned_target(cx);
            }),
        ));
    }

    h_flex()
        .w_full()
        .min_h(px(36.))
        .px(px(SPACE_3))
        .py(px(SPACE_1))
        .rounded(px(9.))
        .bg(rgb(if is_pinned { p.indigo_wash } else { p.bg_soft }))
        .border_1()
        .border_color(rgb(if is_pinned {
            p.indigo_border
        } else {
            p.border_soft
        }))
        .items_center()
        .justify_between()
        .gap(px(SPACE_3))
        .child(left)
        .child(right)
}

// ---------------------------------------------------------------------------
// Data Model Builder
// ---------------------------------------------------------------------------

fn agent_idx_from_str(agent: &str, selected: &[&'static str]) -> Option<usize> {
    let norm = normalize_agent_id(agent);
    selected.iter().position(|&id| id == norm)
}

fn select_top_agents(
    app: &MemoryRecallApp,
    active_external_agents: &[&'static str],
) -> Vec<&'static str> {
    let orca_bot_sessions: i64 = app
        .snapshot
        .projects
        .iter()
        .filter(|p| memory_core::is_orca_bot_project(&p.project, &p.project_path))
        .map(|p| p.session_count)
        .sum();
    let mut ranked: Vec<(&'static str, i64, bool, bool, i64, usize)> = ALL_ROUTE_AGENTS
        .iter()
        .enumerate()
        .map(|(rank, &id)| {
            let calls_7d = app
                .snapshot
                .cache_telemetry
                .by_agent
                .iter()
                .find(|u| normalize_agent_id(&u.agent) == id)
                .map(|u| u.calls_7d)
                .unwrap_or(0);
            let (detected, wired, sessions_count) = if id == "orca_bot" {
                let det = orca_bot_sessions > 0 || calls_7d > 0;
                (det, det, orca_bot_sessions)
            } else {
                let st = app
                    .snapshot
                    .connect_agents
                    .iter()
                    .find(|a| normalize_agent_id(&a.agent) == id);
                let det = st.map(|s| s.detected).unwrap_or(false);
                let wir = det
                    && st
                        .map(|s| s.mcp_configured || s.hook_enabled || s.skill_installed)
                        .unwrap_or(false);
                let cnt = app
                    .snapshot
                    .sources
                    .iter()
                    .find(|s| normalize_agent_id(&s.source) == id)
                    .map(|s| s.session_count)
                    .unwrap_or(0);
                (det, wir, cnt)
            };
            (id, calls_7d, wired, detected, sessions_count, rank)
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| b.3.cmp(&a.3))
            .then_with(|| b.4.cmp(&a.4))
            .then_with(|| a.5.cmp(&b.5))
    });
    let rank_order: Vec<&'static str> = ranked.iter().map(|x| x.0).collect();
    let detected_ids: Vec<&'static str> = ranked
        .iter()
        .filter(|x| x.3 || active_external_agents.contains(&x.0))
        .map(|x| x.0)
        .collect();
    pick_orbit_seats(&rank_order, &detected_ids, active_external_agents)
}

/// Pick at most 5 orbit seats: active agents first (recency order), then remaining detected
/// agents in rank order. Uninstalled/undetected agents never occupy a seat, so fewer than 5
/// agents simply leaves empty arc slots; the result is re-sorted into stable rank order.
fn pick_orbit_seats(
    rank_order: &[&'static str],
    detected_ids: &[&'static str],
    active_external_agents: &[&'static str],
) -> Vec<&'static str> {
    let mut picked: Vec<&'static str> = Vec::with_capacity(5);
    for &id in active_external_agents {
        if picked.len() >= 5 {
            break;
        }
        if ALL_ROUTE_AGENTS.contains(&id) && !picked.contains(&id) {
            picked.push(id);
        }
    }
    for &id in detected_ids {
        if picked.len() >= 5 {
            break;
        }
        if !picked.contains(&id) {
            picked.push(id);
        }
    }
    // Restore the stable 7d ranking order so orbit slots do not jump between frames.
    picked.sort_by_key(|id| {
        rank_order
            .iter()
            .position(|r| r == id)
            .unwrap_or(usize::MAX)
    });
    picked
}

fn resolve_signal_orb_idx(
    ev: &CacheEventRecord,
    l1_orbs: &[L1Orb],
    agent_idx: Option<usize>,
) -> usize {
    if l1_orbs.is_empty() {
        return 0;
    }
    let pick_slot = |matches: &[usize]| -> usize {
        matches[ev.id.unsigned_abs() as usize % matches.len()]
    };
    if !ev.project.is_empty() {
        if agent_idx.is_some() {
            let exact: Vec<usize> = l1_orbs
                .iter()
                .enumerate()
                .filter(|(_, orb)| {
                    orb.project.eq_ignore_ascii_case(&ev.project) && orb.agent_idx == agent_idx
                })
                .map(|(i, _)| i)
                .collect();
            if !exact.is_empty() {
                return pick_slot(&exact);
            }
        }
        let by_proj: Vec<usize> = l1_orbs
            .iter()
            .enumerate()
            .filter(|(_, orb)| orb.project.eq_ignore_ascii_case(&ev.project))
            .map(|(i, _)| i)
            .collect();
        if !by_proj.is_empty() {
            return pick_slot(&by_proj);
        }
    } else if agent_idx.is_some() {
        let by_agent: Vec<usize> = l1_orbs
            .iter()
            .enumerate()
            .filter(|(_, orb)| orb.agent_idx == agent_idx)
            .map(|(i, _)| i)
            .collect();
        if !by_agent.is_empty() {
            return pick_slot(&by_agent);
        }
    }
    (ev.id.unsigned_abs() as usize + agent_idx.unwrap_or(0) * 2) % l1_orbs.len()
}

fn normalize_l1_kind(kind: &str) -> String {
    let k = kind.trim().to_ascii_lowercase();
    if k.is_empty() {
        "other".to_string()
    } else {
        k
    }
}

fn l1_kind_short_label(kind: &str) -> String {
    match kind {
        "decision" => t!("route.cluster_decision").into_owned(),
        "pitfall" => t!("route.cluster_pitfall").into_owned(),
        "rule" => t!("route.cluster_rule").into_owned(),
        "preference" => t!("route.cluster_preference").into_owned(),
        "verify" => t!("route.cluster_verify").into_owned(),
        "handoff" => t!("route.cluster_handoff").into_owned(),
        "convention" => t!("route.cluster_convention").into_owned(),
        "fact" => t!("route.cluster_fact").into_owned(),
        _ => t!("route.cluster_other").into_owned(),
    }
}

fn l1_kind_tooltip_label(kind: &str) -> String {
    match kind {
        "decision" | "pitfall" | "rule" | "verify" | "handoff" | "brief" | "preference" => {
            memory_kind_label(kind)
        }
        "convention" | "fact" => l1_kind_short_label(kind),
        _ => memory_kind_label(kind),
    }
}

fn l1_kind_color(kind: &str, slot: usize, dark: bool) -> u32 {
    let p = pal();
    match kind {
        "decision" => {
            if slot % 2 == 0 {
                p.teal
            } else {
                p.ok_dot
            }
        }
        "pitfall" => {
            if dark {
                p.ochre
            } else {
                p.ochre_border
            }
        }
        "rule" => {
            if slot % 2 == 0 {
                p.indigo
            } else {
                p.bar_palette[2]
            }
        }
        "preference" => {
            if dark {
                0x9b8ee8
            } else {
                0x626ca8
            }
        }
        "verify" => {
            if dark {
                0x38bdf8
            } else {
                0x0284c7
            }
        }
        "handoff" => p.rose,
        "convention" => p.bar_palette[2],
        "fact" => {
            if dark {
                0x56b3a7
            } else {
                0x1f7a72
            }
        }
        _ => {
            if dark {
                0x8b95a5
            } else {
                0x64748b
            }
        }
    }
}

struct L1SourceItem {
    kind_key: String,
    title: String,
    summary: String,
    project: String,
    source_agent: String,
    token_estimate: i64,
    updated_at: String,
}

/// Group real L1 memories + non-dismissed, non-adopted native memories dynamically by kind.
/// Never synthesizes fake placeholder droplets when the L1 pool is empty.
fn build_l1_orbs(
    active_l1_all: &[&MemoryRecord],
    native_memories: &[NativeMemoryRecord],
    compact: bool,
    dark: bool,
    selected_agents: &[&'static str],
) -> (Vec<L1Orb>, Vec<(String, usize)>) {
    let mut pool: Vec<L1SourceItem> = Vec::with_capacity(active_l1_all.len() + native_memories.len());
    for rec in active_l1_all {
        pool.push(L1SourceItem {
            kind_key: normalize_l1_kind(&rec.kind),
            title: if rec.title.trim().is_empty() {
                rec.summary.clone()
            } else {
                rec.title.clone()
            },
            summary: rec.summary.clone(),
            project: rec.project.clone(),
            source_agent: rec.source_agent.clone().unwrap_or_default(),
            token_estimate: rec.token_estimate,
            updated_at: rec.updated_at.clone(),
        });
    }
    for nm in native_memories {
        if nm.dismissed || nm.adopted_memory_id.is_some() {
            continue;
        }
        pool.push(L1SourceItem {
            kind_key: normalize_l1_kind(&nm.kind),
            title: if nm.title.trim().is_empty() {
                nm.summary.clone()
            } else {
                nm.title.clone()
            },
            summary: nm.summary.clone(),
            project: nm.project.clone(),
            source_agent: nm.source_agent.clone(),
            token_estimate: nm.token_estimate,
            updated_at: nm.updated_at.clone(),
        });
    }

    if pool.is_empty() {
        return (Vec::new(), Vec::new());
    }

    let total_items = pool.len();
    let mut grouped_map: BTreeMap<String, Vec<L1SourceItem>> = BTreeMap::new();
    for item in pool {
        grouped_map
            .entry(item.kind_key.clone())
            .or_default()
            .push(item);
    }

    let mut groups: Vec<(String, Vec<L1SourceItem>)> = grouped_map.into_iter().collect();
    for (_, items) in &mut groups {
        items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    }
    groups.sort_by(|a, b| {
        let a_newest = a.1.first().map(|x| x.updated_at.as_str()).unwrap_or("");
        let b_newest = b.1.first().map(|x| x.updated_at.as_str()).unwrap_or("");
        b.1.len()
            .cmp(&a.1.len())
            .then_with(|| b_newest.cmp(a_newest))
            .then_with(|| a.0.cmp(&b.0))
    });

    let top_kinds: Vec<(String, usize)> = groups
        .iter()
        .take(2)
        .map(|(k, items)| (l1_kind_short_label(k), items.len()))
        .collect();

    let max_groups = if compact { 3 } else { 4 };
    if groups.len() > max_groups {
        let tail = groups.split_off(max_groups - 1);
        let mut merged: Vec<L1SourceItem> = Vec::new();
        for (_, mut items) in tail {
            merged.append(&mut items);
        }
        merged.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        groups.push(("other".to_string(), merged));
    }

    let g_count = groups.len();
    let total_budget = total_items.min(if compact {
        MAX_L1_DROPLETS_COMPACT
    } else {
        MAX_L1_DROPLETS
    });
    let max_per_cluster = match g_count {
        1 => 7usize,
        2 => 5,
        3 => 4,
        _ => 3,
    };

    // Every non-empty displayed cluster gets at least 1 droplet; distribute remaining slots
    // proportionally by largest remainder within each cluster's real item count & cap.
    let mut alloc: Vec<usize> = vec![1; g_count];
    let mut remaining = total_budget.saturating_sub(g_count);
    let ideal_total: usize = groups
        .iter()
        .map(|(_, items)| items.len().min(max_per_cluster))
        .sum();
    if remaining > 0 && ideal_total > g_count {
        let capped_budget = total_budget.min(ideal_total);
        remaining = capped_budget.saturating_sub(g_count);
        let raw_weights: Vec<f32> = groups
            .iter()
            .enumerate()
            .map(|(_g, (_, items))| {
                let cap = items.len().min(max_per_cluster);
                if cap <= 1 {
                    0.0
                } else {
                    items.len() as f32
                }
            })
            .collect();
        let w_sum: f32 = raw_weights.iter().sum();
        if w_sum > 0.0 {
            let mut remainders: Vec<(usize, f32)> = Vec::with_capacity(g_count);
            for (g, (_, items)) in groups.iter().enumerate() {
                let cap = items.len().min(max_per_cluster);
                if cap <= 1 {
                    continue;
                }
                let exact = (remaining as f32) * (raw_weights[g] / w_sum);
                let add = (exact.floor() as usize).min(cap - alloc[g]);
                alloc[g] += add;
                remainders.push((g, exact - add as f32));
            }
            let used: usize = alloc.iter().sum();
            let mut left = capped_budget.saturating_sub(used);
            remainders.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let mut idx = 0usize;
            while left > 0 && idx < remainders.len() {
                let g = remainders[idx].0;
                let cap = groups[g].1.len().min(max_per_cluster);
                if alloc[g] < cap {
                    alloc[g] += 1;
                    left -= 1;
                }
                idx += 1;
                if idx == remainders.len() && left > 0 {
                    let any_room = groups
                        .iter()
                        .enumerate()
                        .any(|(gi, (_, items))| alloc[gi] < items.len().min(max_per_cluster));
                    if !any_room {
                        break;
                    }
                    idx = 0;
                }
            }
        }
    }

    let centers: &[f32] = match g_count {
        1 => &[0.50],
        2 => &[0.36, 0.63],
        3 => &[0.28, 0.49, 0.70],
        _ => &[0.24, 0.40, 0.56, 0.72],
    };
    let dx_scale = match g_count {
        1 => 1.25_f32,
        2 => 1.05,
        3 => 0.90,
        _ => 0.72,
    };
    let dy_scale = if compact { 0.72 } else { 1.0 };
    let r_scale = if compact { 0.78 } else { 1.0 };

    const SAT_OFFSETS: [(f32, f32, f32); 7] = [
        (0.0, 0.0, 1.0),
        (0.056, -24.0, 0.76),
        (-0.054, 24.0, 0.72),
        (0.058, 24.0, 0.62),
        (-0.056, -24.0, 0.60),
        (0.008, -32.0, 0.56),
        (-0.010, 31.0, 0.54),
    ];

    let mut orbs = Vec::with_capacity(alloc.iter().sum());
    let mut seq = 0usize;
    for (g, (kind_key, items)) in groups.into_iter().enumerate() {
        let count = alloc[g].min(items.len());
        let cx = centers[g.min(centers.len() - 1)];
        let share = items.len() as f32 / total_items as f32;
        let hero_r = (19.0 + share.sqrt() * 6.5).clamp(19.5, 24.5) * r_scale;

        for (slot, item) in items.into_iter().take(count).enumerate() {
            let (dx_frac, raw_dy, r_mult) = SAT_OFFSETS[slot.min(SAT_OFFSETS.len() - 1)];
            let base_dy = if slot == 0 {
                if g % 2 == 0 {
                    -4.0
                } else {
                    10.0
                }
            } else {
                raw_dy
            };
            let nx = (cx + dx_frac * dx_scale).clamp(0.21, 0.77);
            let dy = (base_dy * dy_scale).clamp(-34.0, 32.0);
            let radius = (hero_r * r_mult).max(11.5);
            let l2_bar_idx = (((nx - 0.02) / 0.96) * L2_BAR_COUNT as f32 - 0.5)
                .round()
                .clamp(8.0, (L2_BAR_COUNT - 9) as f32) as usize;
            let micro_label = if slot == 0 {
                Some(l1_kind_short_label(&kind_key))
            } else {
                None
            };
            let a_idx = agent_idx_from_str(&item.source_agent, selected_agents);
            let updated_short = if item.updated_at.trim().is_empty() {
                String::new()
            } else {
                short_date(&item.updated_at)
            };
            let color = l1_kind_color(&kind_key, seq, dark);
            let kind_label = l1_kind_tooltip_label(&kind_key);
            seq += 1;

            orbs.push(L1Orb {
                nx,
                dy,
                radius,
                color,
                cluster: g,
                kind_key: kind_key.clone(),
                l2_bar_idx,
                phase_off: (seq as f32) * 0.71,
                micro_label,
                title: item.title,
                summary: item.summary,
                kind_label,
                project: item.project,
                source_agent: item.source_agent,
                token_estimate: item.token_estimate,
                updated_short,
                agent_idx: a_idx,
            });
        }
    }

    (orbs, top_kinds)
}

fn build_active_signal(
    ev: &CacheEventRecord,
    agents: &[AgentNode],
    l1_orbs: &[L1Orb],
    dark: bool,
) -> ActiveSignal {
    let p = pal();
    let norm_ag = normalize_agent_id(&ev.agent);
    let agent_idx = agents.iter().position(|a| a.id == norm_ag);
    let tier_idx = match ev.tier.to_ascii_lowercase().as_str() {
        "l0" => 0,
        "l1" => 1,
        _ => 2,
    };
    let is_write = ev.operation == "write" || ev.operation == "sync";
    let color = match tier_idx {
        0 => p.indigo,
        1 => p.teal,
        _ => {
            if dark {
                p.ochre
            } else {
                p.ochre_border
            }
        }
    };
    let orb_idx = resolve_signal_orb_idx(ev, l1_orbs, agent_idx);
    let pill_text = if is_write {
        t!(
            "route.sig_write",
            tier = cache_tier_label(&ev.tier),
            count = ev.items_returned.max(1)
        )
        .into_owned()
    } else if ev.hit {
        if ev.tokens_served > 0 {
            t!("route.sig_hit_tok", tok = format_int_commas(ev.tokens_served)).into_owned()
        } else {
            t!(
                "route.sig_hit_items",
                tier = cache_tier_label(&ev.tier),
                count = ev.items_returned.max(1)
            )
            .into_owned()
        }
    } else {
        t!("route.sig_miss", tier = cache_tier_label(&ev.tier)).into_owned()
    };

    ActiveSignal {
        agent_idx,
        tier_idx,
        orb_idx,
        items_count: ev.items_returned.max(1) as usize,
        is_write,
        hit: ev.hit,
        color,
        pill_text,
    }
}

fn build_flow_model(
    app: &MemoryRecallApp,
    compact: bool,
    active_l0_all: &[&MemoryRecord],
    active_l1_all: &[&MemoryRecord],
    active_events: &[&CacheEventRecord],
) -> FlowModel {
    let p = pal();
    let dark = is_dark_mode();
    // Active agents in recency order, deduped by normalized id.
    let active_ids: Vec<&'static str> = active_events
        .iter()
        .filter_map(|ev| {
            let norm = normalize_agent_id(&ev.agent);
            ALL_ROUTE_AGENTS.iter().copied().find(|&id| id == norm)
        })
        .fold(Vec::new(), |mut acc, id| {
            if !acc.contains(&id) {
                acc.push(id);
            }
            acc
        });

    let selected_agents = select_top_agents(app, &active_ids);
    let orca_bot_sessions_total: i64 = app
        .snapshot
        .projects
        .iter()
        .filter(|p| memory_core::is_orca_bot_project(&p.project, &p.project_path))
        .map(|p| p.session_count)
        .sum();
    let agents: Vec<AgentNode> = selected_agents
        .iter()
        .map(|&id| {
            let calls_7d = app
                .snapshot
                .cache_telemetry
                .by_agent
                .iter()
                .find(|u| normalize_agent_id(&u.agent) == id)
                .map(|u| u.calls_7d)
                .unwrap_or(0);
            let writes_7d = app
                .snapshot
                .cache_telemetry
                .recent_events
                .iter()
                .filter(|e| {
                    normalize_agent_id(&e.agent) == id
                        && (e.operation == "write" || e.operation == "sync")
                })
                .count() as i64;
            let (detected, wired, sessions_count, latest_sess) = if id == "orca_bot" {
                let det = orca_bot_sessions_total > 0 || calls_7d > 0 || writes_7d > 0;
                let latest = app.snapshot.sessions.iter().find(|s| {
                    memory_core::is_orca_bot_project(&s.project, &s.project_path) && !s.is_private
                });
                (det, det, orca_bot_sessions_total, latest)
            } else {
                let st = app
                    .snapshot
                    .connect_agents
                    .iter()
                    .find(|a| normalize_agent_id(&a.agent) == id);
                let det = st.map(|s| s.detected).unwrap_or(false);
                let wir = det
                    && st
                        .map(|s| s.mcp_configured || s.hook_enabled || s.skill_installed)
                        .unwrap_or(false);
                let cnt = app
                    .snapshot
                    .sources
                    .iter()
                    .find(|s| normalize_agent_id(&s.source) == id)
                    .map(|s| s.session_count)
                    .unwrap_or(0);
                let latest = app
                    .snapshot
                    .sessions
                    .iter()
                    .find(|s| normalize_agent_id(&s.source) == id && !s.is_private);
                (det, wir, cnt, latest)
            };
            let session_id = latest_sess
                .map(|s| s.session_id.clone())
                .unwrap_or_default();
            let latest_session_title = latest_sess.map(|s| s.title.clone()).unwrap_or_default();
            AgentNode {
                id,
                label: short_agent_terminal_label(id),
                accent: agent_dot_color(id),
                aurora: agent_aurora_color(id),
                detected,
                wired,
                session_id,
                sessions_count,
                calls_7d,
                writes_7d,
                latest_session_title,
                is_active: active_ids.contains(&id),
            }
        })
        .collect();

    let l0_tokens: i64 = active_l0_all.iter().map(|m| m.token_estimate.max(0)).sum();

    let native_unadopted = app
        .snapshot
        .all_native_memories
        .iter()
        .filter(|n| !n.dismissed && n.adopted_memory_id.is_none())
        .count();
    let l1_total = active_l1_all.len() + native_unadopted;
    let (l1_orbs, l1_top_kinds) = build_l1_orbs(
        active_l1_all,
        &app.snapshot.all_native_memories,
        compact,
        dark,
        &selected_agents,
    );

    let mut sorted_sources: Vec<(&str, f32)> = app
        .snapshot
        .overview
        .sources
        .iter()
        .map(|s| (s.source.as_str(), s.event_count.max(s.session_count).max(0) as f32))
        .filter(|(_, w)| *w > 0.0)
        .collect();
    sorted_sources.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let l2_slices: Vec<L2SourceSlice> = sorted_sources
        .into_iter()
        .take(5)
        .enumerate()
        .map(|(idx, (src, _weight))| {
            let norm = normalize_agent_id(src);
            let col = if norm.is_empty() {
                p.bar_palette[idx % p.bar_palette.len()]
            } else {
                agent_aurora_color(norm)
            };
            L2SourceSlice { color: col }
        })
        .collect();

    let signals: Vec<ActiveSignal> = active_events
        .iter()
        .map(|ev| build_active_signal(ev, &agents, &l1_orbs, dark))
        .collect();
    let signal = signals.first().cloned();

    let inspect = app.route_hover_target.or(app.route_pinned_target);
    let active_project = active_events
        .first()
        .map(|e| e.project.clone())
        .unwrap_or_default();

    FlowModel {
        agents,
        l0_count: active_l0_all.len(),
        l0_tokens,
        l1_top_kinds,
        l1_total,
        l1_orbs,
        l2_sessions: app.snapshot.overview.total_sessions,
        l2_events: app.snapshot.overview.total_events,
        l2_slices,
        active_project,
        signal,
        signals,
        inspect,
        hovered: app.route_hover_target,
        pinned: app.route_pinned_target,
        l2_hover_bar: app.route_l2_hover_bar,
        hub_flipped: app.route_hub_flipped,
    }
}

fn normalize_agent_id(agent: &str) -> &str {
    match agent.trim().to_ascii_lowercase().as_str() {
        "claude" | "claude-code" | "claude_code" => "claude",
        "codex" | "codex-cli" | "codex_cli" => "codex",
        "antigravity" | "agy" | "orca" => "antigravity",
        "orca_bot" | "orca-bot" | "orcabot" => "orca_bot",
        "opencode" | "open-code" | "open_code" => "opencode",
        "dsh" | "deepseek_harness" | "deepseek-harness" => "dsh",
        "zcode" => "zcode",
        "cursor" => "cursor",
        "gemini_cli" | "gemini-cli" | "geminicli" => "gemini_cli",
        "workbuddy" | "work-buddy" | "work_buddy" => "workbuddy",
        "hermes" => "hermes",
        "pi" | "pi-cli" | "pi_cli" => "pi",
        "omp" | "oh-my-pi" | "oh_my_pi" => "omp",
        "qwen_work" | "qwen-work" | "qwenwork" | "qwenworkcn" => "qwen_work",
        "trae_cn" | "trae-cn" | "trae" | "traecn" => "trae_cn",
        "grok_bot" | "grok-bot" | "grokbot" => "grok_bot",
        s if s == "builtin" || s.starts_with("builtin:") => "builtin",
        _ => "",
    }
}

fn short_agent_terminal_label(agent: &str) -> String {
    match agent {
        "claude" => "Claude".to_string(),
        "codex" => "Codex".to_string(),
        "antigravity" => "AGY".to_string(),
        "opencode" => "OpenCode".to_string(),
        "dsh" => "DSH".to_string(),
        "zcode" => "ZCode".to_string(),
        "cursor" => "Cursor".to_string(),
        "gemini_cli" => "Gemini".to_string(),
        "workbuddy" => "WorkBuddy".to_string(),
        "hermes" => "Hermes".to_string(),
        "pi" => "Pi".to_string(),
        "omp" => "omp".to_string(),
        "qwen_work" => t!("agent.qwen_work").into_owned(),
        "trae_cn" => "Trae".to_string(),
        "grok_bot" => "Grok".to_string(),
        "orca_bot" => "Orca Bot".to_string(),
        "builtin" => t!("agent.builtin_ai_short").into_owned(),
        _ => "Agent".to_string(),
    }
}

fn format_int_commas(n: i64) -> String {
    let neg = n < 0;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if neg {
        out.push('-');
    }
    let len = digits.len();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn format_compact_count(n: i64) -> String {
    let n = n.max(0);
    if n < 1_000 {
        n.to_string()
    } else if n < 100_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else if n < 1_000_000 {
        format!("{}k", (n as f64 / 1_000.0).round() as i64)
    } else {
        format!("{:.1}m", n as f64 / 1_000_000.0)
    }
}

fn format_short_tok(tok: i64) -> String {
    let tok = tok.max(0);
    if tok >= 1_000 {
        format!("~{:.1}k tok", tok as f64 / 1_000.0)
    } else {
        format!("~{tok} tok")
    }
}

// ---------------------------------------------------------------------------
// Single-Source Orbital Starport Geometry (0.0px drift across canvas & overlays)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct StageLayout {
    hub_y: f32,
    coin_size: f32,
    medallion_size: f32,
    ring_r_inner: f32,
    ring_r_outer: f32,
    orbit_rx_frac: f32,
    orbit_ry: f32,
    dock_pull: f32,
    l1_y: f32,
    l2_max_bar_h: f32,
    agent_count: usize,
}

impl StageLayout {
    const fn new(compact: bool) -> Self {
        if compact {
            Self {
                hub_y: 182.0,
                coin_size: 66.0,
                medallion_size: 28.0,
                ring_r_inner: 52.0,
                ring_r_outer: 67.0,
                orbit_rx_frac: 0.36,
                orbit_ry: 122.0,
                dock_pull: 0.0,
                l1_y: 294.0,
                l2_max_bar_h: 42.0,
                agent_count: AGENT_ANGLE_OFFSETS.len(),
            }
        } else {
            Self {
                hub_y: 222.0,
                coin_size: 80.0,
                medallion_size: 34.0,
                ring_r_inner: 64.0,
                ring_r_outer: 82.0,
                orbit_rx_frac: 0.36,
                orbit_ry: 152.0,
                dock_pull: 0.0,
                l1_y: 362.0,
                l2_max_bar_h: 54.0,
                agent_count: AGENT_ANGLE_OFFSETS.len(),
            }
        }
    }

    /// Spread `count` medallions symmetrically around the top of the orbital arc.
    const fn with_agent_count(mut self, count: usize) -> Self {
        self.agent_count = count;
        self
    }

    fn agent_angle(self, idx: usize) -> f32 {
        let count = self.agent_count.clamp(1, AGENT_ANGLE_OFFSETS.len());
        let last = count - 1;
        let offset = if count == AGENT_ANGLE_OFFSETS.len() {
            AGENT_ANGLE_OFFSETS[idx.min(last)]
        } else if last == 0 {
            0.0
        } else {
            let span =
                AGENT_ANGLE_OFFSETS[AGENT_ANGLE_OFFSETS.len() - 1] - AGENT_ANGLE_OFFSETS[0];
            AGENT_ANGLE_OFFSETS[0] + span * (idx.min(last) as f32) / (last as f32)
        };
        -FRAC_PI_2 + offset
    }

    /// Exact `(base_nx, base_y, dock_dx, dock_dy)` matching both canvas and `relative()` overlays.
    fn agent_orbital_coords(self, idx: usize, dock: f32) -> (f32, f32, f32, f32) {
        let ang = self.agent_angle(idx);
        let nx = 0.5 + self.orbit_rx_frac * ang.cos();
        let base_y = self.hub_y + self.orbit_ry * ang.sin();
        let dx = -ang.cos() * dock * self.dock_pull;
        let dy = -ang.sin() * dock * self.dock_pull;
        (nx, base_y, dx, dy)
    }
}

struct StageGeom {
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    cx: f32,
    hub_y: f32,
    l1_y: f32,
    orbit_rx: f32,
    orbit_ry: f32,
    layout: StageLayout,
}

impl StageGeom {
    fn from_bounds(bounds: Bounds<Pixels>, layout: StageLayout) -> Self {
        let ox = bounds.origin.x.as_f32();
        let oy = bounds.origin.y.as_f32();
        let w = bounds.size.width.as_f32().max(320.0);
        let h = bounds.size.height.as_f32().max(260.0);
        Self {
            ox,
            oy,
            w,
            h,
            cx: ox + w * 0.5,
            hub_y: oy + layout.hub_y,
            l1_y: oy + layout.l1_y,
            orbit_rx: w * layout.orbit_rx_frac,
            orbit_ry: layout.orbit_ry,
            layout,
        }
    }

    fn agent_pos(&self, idx: usize, dock: f32) -> (f32, f32) {
        let (nx, base_y, dx, dy) = self.layout.agent_orbital_coords(idx, dock);
        (self.ox + self.w * nx + dx, self.oy + base_y + dy)
    }

    fn agent_base_pos(&self, idx: usize) -> (f32, f32) {
        self.agent_pos(idx, 0.0)
    }

    fn droplet_pos(&self, orb: &L1Orb, phase: f32, animate_live: bool) -> (f32, f32) {
        let dy_bob = if animate_live {
            (phase * TAU + orb.phase_off).sin() * 3.0
        } else {
            0.0
        };
        (self.ox + self.w * orb.nx, self.l1_y + orb.dy + dy_bob)
    }
}

// ---------------------------------------------------------------------------
// 3D Extruded M Core Physics & Perspective Projection (3/4 Resting Hero Tilt)
// ---------------------------------------------------------------------------

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
    }
}

/// Pure 3-stage physical flip state resting at a crisp 3/4 studio angle so all 12 metallic
/// thickness slices read immediately BEFORE clicking.
fn compute_coin_pose(
    flipped: bool,
    flip_elapsed_ms: Option<f32>,
    ambient_phase: f32,
    animate_live: bool,
) -> CoinPose {
    let breath_y = if animate_live {
        (ambient_phase * TAU).sin() * 2.0
    } else {
        0.0
    };
    let breath_x = if animate_live {
        (ambient_phase * TAU).cos() * 1.2
    } else {
        0.0
    };

    const FRONT_REST_Y: f32 = -11.5;
    const FRONT_REST_X: f32 = 8.5;
    const BACK_REST_Y: f32 = 191.5;
    const BACK_REST_X: f32 = 7.5;

    let (target_y, target_x, base_y, base_x) = if flipped {
        (BACK_REST_Y, BACK_REST_X, FRONT_REST_Y, FRONT_REST_X)
    } else {
        (FRONT_REST_Y, FRONT_REST_X, BACK_REST_Y, BACK_REST_X)
    };
    let delta = target_y - base_y;
    let sign = if delta >= 0.0 { 1.0 } else { -1.0 };

    let (rot_y_deg, rot_x_deg, scale, shockwave, animating) = match flip_elapsed_ms {
        Some(e) if e >= 0.0 && e < FLIP_DURATION_MS => {
            let sw = (e < FLIP_SHOCKWAVE_MS).then_some((e / FLIP_SHOCKWAVE_MS).clamp(0.0, 1.0));
            if e < 210.0 {
                // Stage 1: tactile anticipation compression
                let p = ease_out_cubic(e / 210.0);
                (
                    base_y - sign * 11.0 * p,
                    base_x + 5.5 * p,
                    1.0 - 0.075 * p,
                    sw,
                    true,
                )
            } else if e < 1_220.0 {
                // Stage 2: slow tilted gyroscopic spin revealing all 12 metallic slices
                let p = ease_in_out_cubic((e - 210.0) / 1_010.0);
                let start_y = base_y - sign * 11.0;
                let end_y = target_y + sign * 10.0;
                let y = start_y + (end_y - start_y) * p;
                let x = base_x + (target_x - base_x) * p + (p * PI).sin() * 14.0;
                let sc = 0.925 + (p * PI).sin() * 0.21 + 0.075 * p;
                (y, x, sc, sw, true)
            } else {
                // Stage 3: magnetic damped settle into opposite face 3/4 tilt
                let p = (e - 1_220.0) / (FLIP_DURATION_MS - 1_220.0);
                let damped = (-5.4 * p).exp() * (p * PI * 2.1).cos();
                (
                    target_y + sign * 10.0 * damped,
                    target_x + 2.2 * damped,
                    1.0 + 0.02 * damped,
                    sw,
                    true,
                )
            }
        }
        _ => (target_y + breath_y, target_x + breath_x, 1.0, None, false),
    };

    let rot_y_rad = rot_y_deg.to_radians();
    let rot_x_rad = rot_x_deg.to_radians();
    let front_nz = rot_y_rad.cos() * rot_x_rad.cos();
    let norm = rot_y_deg.rem_euclid(360.0);
    let glint_offset = (norm / 180.0 - 0.5) * 1.45;
    let glint_alpha = if animating {
        ((norm / 180.0) * PI).sin().abs() * 0.72
    } else {
        0.0
    };

    CoinPose {
        rot_x_rad,
        rot_y_rad,
        scale,
        shockwave,
        glint_alpha,
        glint_offset,
        front_nz,
    }
}

/// Project a local 3D point `(x, y, z)` around `(cx, cy)` using perspective camera `D = 900.0`.
#[allow(clippy::too_many_arguments)]
fn project_3d(
    cx: f32,
    cy: f32,
    x: f32,
    y: f32,
    z: f32,
    rot_x: f32,
    rot_y: f32,
    scale: f32,
) -> (f32, f32, f32) {
    let sy = rot_y.sin();
    let cy_r = rot_y.cos();
    let x1 = x * cy_r + z * sy;
    let z1 = -x * sy + z * cy_r;

    let sx = rot_x.sin();
    let cx_r = rot_x.cos();
    let y2 = y * cx_r - z1 * sx;
    let z2 = y * sx + z1 * cx_r;

    let k = (PERSPECTIVE_D / (PERSPECTIVE_D - z2).max(120.0)) * scale;
    (cx + x1 * k, cy + y2 * k, z2)
}

fn rounded_square_local_pts(half: f32, r: f32) -> Vec<(f32, f32)> {
    let r = r.min(half * 0.45);
    let inner = half - r;
    let corners = [
        (inner, -inner, -FRAC_PI_2, 0.0_f32),
        (inner, inner, 0.0_f32, FRAC_PI_2),
        (-inner, inner, FRAC_PI_2, PI),
        (-inner, -inner, PI, 1.5 * PI),
    ];
    let mut pts = Vec::with_capacity(28);
    for (lu, lv, a0, a1) in corners {
        for i in 0..=6 {
            let ang = a0 + (a1 - a0) * (i as f32 / 6.0);
            pts.push((lu + r * ang.cos(), lv + r * ang.sin()));
        }
    }
    pts
}

// ---------------------------------------------------------------------------
// Low-level Vector Primitives
// ---------------------------------------------------------------------------

fn paint_disc(window: &mut Window, x: f32, y: f32, r: f32, color: Hsla) {
    if r <= 0.1 || color.a <= 0.002 {
        return;
    }
    window.paint_quad(
        fill(
            Bounds::centered_at(point(px(x), px(y)), size(px(r * 2.0), px(r * 2.0))),
            color,
        )
        .corner_radii(px(r)),
    );
}

fn fill_ellipse(window: &mut Window, cx: f32, cy: f32, rx: f32, ry: f32, color: Hsla) {
    if rx <= 0.5 || ry <= 0.5 || color.a <= 0.002 {
        return;
    }
    const SEGMENTS: usize = 24;
    let mut pb = PathBuilder::fill();
    for i in 0..SEGMENTS {
        let ang = (i as f32 / SEGMENTS as f32) * TAU;
        let pt = point(px(cx + ang.cos() * rx), px(cy + ang.sin() * ry));
        if i == 0 {
            pb.move_to(pt);
        } else {
            pb.line_to(pt);
        }
    }
    pb.close();
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

#[allow(clippy::too_many_arguments)]
fn stroke_ellipse_arc(
    window: &mut Window,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    start_ang: f32,
    end_ang: f32,
    steps: usize,
    width: f32,
    color: Hsla,
) {
    if color.a <= 0.002 || steps < 2 {
        return;
    }
    let mut pb = PathBuilder::stroke(px(width));
    for i in 0..=steps {
        let ang = start_ang + (end_ang - start_ang) * (i as f32 / steps as f32);
        let pt = point(px(cx + ang.cos() * rx), px(cy + ang.sin() * ry));
        if i == 0 {
            pb.move_to(pt);
        } else {
            pb.line_to(pt);
        }
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn fill_poly(window: &mut Window, pts: &[(f32, f32)], color: Hsla) {
    if pts.len() < 3 || color.a <= 0.002 {
        return;
    }
    let mut pb = PathBuilder::fill();
    pb.move_to(point(px(pts[0].0), px(pts[0].1)));
    for &(x, y) in &pts[1..] {
        pb.line_to(point(px(x), px(y)));
    }
    pb.close();
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn stroke_poly_closed(window: &mut Window, pts: &[(f32, f32)], width: f32, color: Hsla) {
    if pts.len() < 2 || color.a <= 0.002 {
        return;
    }
    let mut pb = PathBuilder::stroke(px(width));
    pb.move_to(point(px(pts[0].0), px(pts[0].1)));
    for &(x, y) in &pts[1..] {
        pb.line_to(point(px(x), px(y)));
    }
    pb.close();
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn stroke_open_polyline(window: &mut Window, pts: &[(f32, f32)], width: f32, color: Hsla) {
    if pts.len() < 2 || color.a <= 0.002 {
        return;
    }
    let mut pb = PathBuilder::stroke(px(width));
    pb.move_to(point(px(pts[0].0), px(pts[0].1)));
    for &(x, y) in &pts[1..] {
        pb.line_to(point(px(x), px(y)));
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn hub_ripple_progress(phase: f32) -> Option<f32> {
    const START: f32 = 0.42;
    const END: f32 = 0.84;
    if (START..=END).contains(&phase) {
        Some(((phase - START) / (END - START)).clamp(0.0, 1.0))
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Smooth Continuous 56-Bar L2 Session Archive Horizon Wave (Zero Choppy Blinks)
// ---------------------------------------------------------------------------

/// Periodic wrapped Gaussian crest in `[0, 1]`; identical at `phase = 0.0` and `1.0`.
fn l2_traveling_crest(nx: f32, phase: f32) -> f32 {
    let wrap_gauss = |center: f32, sigma: f32| -> f32 {
        let d = (nx - center).abs();
        let wd = d.min(1.0 - d);
        (-(wd * wd) / (2.0 * sigma * sigma)).exp()
    };
    let c1 = wrap_gauss(phase.rem_euclid(1.0), 0.085);
    let c2 = wrap_gauss((phase + 0.5).rem_euclid(1.0), 0.075) * 0.72;
    (c1 + c2).clamp(0.0, 1.0)
}

fn l2_bar_height(
    idx: usize,
    max_h: f32,
    phase: f32,
    animate_live: bool,
    launch_swell: f32,
    archive_lift: f32,
) -> f32 {
    let nx = idx as f32 / (L2_BAR_COUNT - 1) as f32;
    let motion = if animate_live { phase * TAU } else { 0.0 };
    let env = 0.78 + 0.22 * (nx * PI).sin();
    let base = 18.0 + (nx * TAU * 1.5 + motion).sin() * 6.5 + (nx * TAU * 2.5 - motion).cos() * 2.5;
    let crest = if animate_live {
        l2_traveling_crest(nx, phase) * 9.0
    } else {
        l2_traveling_crest(nx, DEMO_PHASE) * 7.5
    };
    (base * env + crest + launch_swell * 10.0 + archive_lift * 12.0).clamp(12.0, max_h + 12.0)
}

fn compute_l2_bars(
    g: &StageGeom,
    model: &FlowModel,
    t: f32,
    animate_live: bool,
    dark: bool,
    launch_swell: &[f32; L2_BAR_COUNT],
    archive_glow: &[f32; L2_BAR_COUNT],
) -> Vec<L2BarGeom> {
    let pad = 20.0;
    let span_w = (g.w - pad * 2.0).max(100.0);
    let step = span_w / L2_BAR_COUNT as f32;
    let bar_w = (step * 0.50).clamp(3.5, 9.5);
    let fallback = [
        agent_aurora_color("claude"),
        agent_aurora_color("codex"),
        agent_aurora_color("antigravity"),
        agent_aurora_color("opencode"),
        agent_aurora_color("dsh"),
    ];

    let mut out = Vec::with_capacity(L2_BAR_COUNT);
    let wave_phase = if animate_live { t } else { DEMO_PHASE };
    for i in 0..L2_BAR_COUNT {
        let nx = i as f32 / (L2_BAR_COUNT - 1) as f32;
        let crest = l2_traveling_crest(nx, wave_phase);
        let l_swell = launch_swell[i];
        let ag_glow = archive_glow[i];
        let col_hex = if model.l2_slices.is_empty() {
            fallback[i % fallback.len()]
        } else {
            model.l2_slices[i % model.l2_slices.len()].color
        };
        let bar_h = l2_bar_height(i, g.layout.l2_max_bar_h, t, animate_live, l_swell, ag_glow);
        let cx = g.ox + pad + (i as f32 + 0.5) * step;
        let top_y = g.oy + g.h - 6.0 - bar_h;
        out.push(L2BarGeom {
            cx,
            top_y,
            bar_w,
            bar_h,
            color: col_hex,
            wave_crest: crest,
            launch_swell: l_swell,
            archive_glow: ag_glow,
        });
    }
    let _ = dark;
    out
}

fn paint_l2_spectrum(
    g: &StageGeom,
    bars: &[L2BarGeom],
    emphasize_all: bool,
    dark: bool,
    window: &mut Window,
) {
    let p = pal();
    let base_tint = Hsla::from(rgb(if dark { p.border_strong } else { p.border }));
    for (h, a) in [(62.0, 0.05), (38.0, 0.10), (18.0, 0.16)] {
        window.paint_quad(fill(
            Bounds::new(point(px(g.ox), px(g.oy + g.h - h)), size(px(g.w), px(h))),
            Hsla {
                a: a * if emphasize_all { 1.35 } else { 1.0 },
                ..base_tint
            },
        ));
    }

    let idle_col = Hsla::from(rgb(if dark { 0x4b5563 } else { 0x94a3b8 }));
    let wave_col = Hsla::from(rgb(if dark { p.teal } else { p.indigo }));
    let swell_col = Hsla::from(rgb(p.teal));
    let amber = Hsla::from(rgb(if dark { p.ochre } else { p.ochre_border }));

    for b in bars {
        let fill_col = if b.archive_glow > 0.12 {
            Hsla {
                a: 0.34 + b.archive_glow * 0.44,
                ..amber
            }
        } else if emphasize_all {
            Hsla {
                a: if dark {
                    0.34 + b.wave_crest * 0.24
                } else {
                    0.28 + b.wave_crest * 0.22
                },
                ..Hsla::from(rgb(b.color))
            }
        } else {
            // Smooth continuous blend from quiet horizon slate into subtle teal/indigo crest,
            // with calm hydrodynamic brightening where a liquid droplet buds upward.
            let mix = (b.wave_crest * 0.55).clamp(0.0, 1.0);
            let mut h = idle_col.h + (wave_col.h - idle_col.h) * mix;
            let mut s = idle_col.s + (wave_col.s - idle_col.s) * mix;
            let mut l = idle_col.l + (wave_col.l - idle_col.l) * mix;
            if b.launch_swell > 0.02 {
                let sm = (b.launch_swell * 0.68).clamp(0.0, 0.72);
                h += (swell_col.h - h) * sm;
                s += (swell_col.s - s) * sm;
                l += (swell_col.l - l) * sm;
            }
            Hsla {
                h,
                s,
                l,
                a: if dark {
                    0.22 + b.wave_crest * 0.22 + b.launch_swell * 0.22
                } else {
                    0.20 + b.wave_crest * 0.20 + b.launch_swell * 0.20
                },
            }
        };

        window.paint_quad(
            fill(
                Bounds::new(
                    point(px(b.cx - b.bar_w * 0.5), px(b.top_y)),
                    size(px(b.bar_w), px(b.bar_h.max(8.0))),
                ),
                fill_col,
            )
            .corner_radii(Corners {
                top_left: px(3.5),
                top_right: px(3.5),
                bottom_right: px(0.0),
                bottom_left: px(0.0),
            }),
        );

        // Sleek meniscus crown + pinpoint warm specular tip ONLY when a write wave crests here.
        if b.archive_glow > 0.22 {
            let cap_r = (b.bar_w * 0.34).clamp(1.2, 2.2);
            paint_disc(
                window,
                b.cx,
                b.top_y + 1.4,
                cap_r * 2.1,
                Hsla {
                    a: 0.22 * b.archive_glow,
                    ..amber
                },
            );
            paint_disc(
                window,
                b.cx,
                b.top_y + 1.4,
                cap_r,
                Hsla {
                    h: amber.h,
                    s: (amber.s * 0.45).min(1.0),
                    l: if dark { 0.88 } else { 0.97 },
                    a: 0.86 * b.archive_glow,
                },
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Layer 1: Ambient Aurora Starport + Organic Droplets + Evaporation
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn paint_ambient_scene(
    bounds: Bounds<Pixels>,
    model: &FlowModel,
    layout: StageLayout,
    phase: f32,
    cycle_secs: f32,
    animate_live: bool,
    suppress_ambient_signal: bool,
    window: &mut Window,
) {
    let g = StageGeom::from_bounds(bounds, layout);
    let p = pal();
    let dark = is_dark_mode();
    let t = phase.clamp(0.0, 1.0);
    let inspect = model.inspect;
    let active_sigs: &[ActiveSignal] = if suppress_ambient_signal {
        &[]
    } else {
        &model.signals
    };

    // Strictly decoupled layer focus masks (Point 3.3).
    let mut focus_agent = [0.0_f32; 5];
    let mut focus_agent_lean = [0.0_f32; 5];
    let mut focus_orb = vec![0.0_f32; model.l1_orbs.len()];
    let mut archive_glow = [0.0_f32; L2_BAR_COUNT];
    let mut read_l2_bars: Vec<usize> = Vec::new();
    let mut emphasize_all_l2 = false;
    let mut sector_targets: Vec<(f32, u32, f32)> = Vec::new();
    let mut write_flows: Vec<(usize, WriteResonanceEval, u32)> = Vec::new();
    let mut read_flows: Vec<(usize, f32)> = Vec::new();

    match inspect {
        Some(RouteCanvasTarget::Agent(ai)) => {
            if ai < 5 {
                focus_agent[ai] = 1.0;
                if let Some(ag) = model.agents.get(ai) {
                    sector_targets.push((layout.agent_angle(ai), ag.aurora, 0.22));
                }
            }
        }
        Some(RouteCanvasTarget::Hub) => {
            // Only the center hub rings boost; leave top Agents, L1, and L2 calm.
        }
        Some(RouteCanvasTarget::Orb(oi)) => {
            if oi < focus_orb.len() {
                focus_orb[oi] = 1.0;
            }
        }
        Some(RouteCanvasTarget::L2Band) => {
            emphasize_all_l2 = true;
        }
        None => {
            // Several agents can be live at once: accumulate each one's masks and flows.
            for (sig_idx, sig) in active_sigs.iter().enumerate() {
                let phase_off = sig
                    .agent_idx
                    .map(|i| i as f32 * 0.137 + 0.05)
                    .unwrap_or(0.0);
                let prog = if animate_live {
                    (t + phase_off).fract()
                } else {
                    DEMO_PHASE
                };
                if sig.is_write {
                    let wr = eval_write_resonance(sig.tier_idx, prog);
                    let tw_hex = tier_write_color(sig.tier_idx, dark);
                    write_flows.push((sig_idx, wr, tw_hex));
                    if let Some(ai) = sig.agent_idx {
                        if ai < 5 {
                            focus_agent[ai] = focus_agent[ai].max(0.28_f32.max(wr.ag_env));
                            focus_agent_lean[ai] = focus_agent_lean[ai].max(wr.ag_env * 8.0);
                            if let Some(ag) = model.agents.get(ai) {
                                let blended = mix_hsla(
                                    Hsla::from(rgb(ag.aurora)),
                                    Hsla::from(rgb(tw_hex)),
                                    (wr.ag_env * 0.72).clamp(0.0, 1.0),
                                );
                                sector_targets.push((
                                    layout.agent_angle(ai),
                                    hsla_to_u32_rgb(blended),
                                    0.22 + wr.ag_env * 0.12,
                                ));
                            }
                        }
                    }
                    if sig.tier_idx == 1 && sig.orb_idx < focus_orb.len() {
                        focus_orb[sig.orb_idx] =
                            focus_orb[sig.orb_idx].max((wr.orb_sat_boost * 0.90).max(0.0));
                        let target_cluster = model.l1_orbs[sig.orb_idx].cluster;
                        for (j, orb) in model.l1_orbs.iter().enumerate() {
                            if j != sig.orb_idx && orb.cluster == target_cluster {
                                focus_orb[j] = focus_orb[j].max(wr.orb_sat_boost * 0.42);
                            }
                        }
                    }
                    if sig.tier_idx == 2 {
                        let bi = if sig.orb_idx < model.l1_orbs.len() {
                            model.l1_orbs[sig.orb_idx]
                                .l2_bar_idx
                                .min(L2_BAR_COUNT - 1)
                        } else {
                            L2_BAR_COUNT / 2
                        };
                        for (i, slot) in archive_glow.iter_mut().enumerate() {
                            *slot = (*slot).max(l2_write_bar_wave(
                                i,
                                bi,
                                wr.l2_wave_q,
                                wr.l2_wave_env,
                            ));
                        }
                    }
                } else {
                    read_flows.push((sig_idx, prog));
                    if let Some(ai) = sig.agent_idx {
                        if ai < 5 {
                            focus_agent[ai] = 1.0;
                            if let Some(ag) = model.agents.get(ai) {
                                sector_targets.push((layout.agent_angle(ai), ag.aurora, 0.22));
                            }
                        }
                    }
                    if sig.tier_idx >= 1 && sig.orb_idx < focus_orb.len() {
                        focus_orb[sig.orb_idx] = 0.90;
                    }
                    if sig.tier_idx == 2 {
                        let bi = if sig.orb_idx < model.l1_orbs.len() {
                            model.l1_orbs[sig.orb_idx]
                                .l2_bar_idx
                                .min(L2_BAR_COUNT - 1)
                        } else {
                            L2_BAR_COUNT / 2
                        };
                        read_l2_bars.push(bi);
                    }
                }
            }
        }
    }

    // Smooth magnetic meniscus lift across L2 bars when hovering L2 strip
    if let Some(hb) = model.l2_hover_bar {
        let hbf = hb.min(L2_BAR_COUNT - 1) as f32;
        for (i, slot) in archive_glow.iter_mut().enumerate() {
            let d = (i as f32 - hbf).abs();
            if d <= 10.0 {
                let mag = (-(d * d) / 14.0).exp() * 0.68;
                *slot = (*slot).max(mag);
            }
        }
    }

    // 1. Upper ceiling aurora watercolor light fields (6 concentric ellipses with 3x alpha)
    let aurora_bloom: f32 = if dark { 0.42 } else { 0.34 };
    let aurora_idle: f32 = if dark { 0.08 } else { 0.06 };
    for (idx, ag) in model.agents.iter().enumerate() {
        let base = g.agent_base_pos(idx);
        let intensity = aurora_idle.max(focus_agent[idx]);
        let lean_y = focus_agent_lean[idx];
        let shimmer_x = if animate_live {
            (t * TAU + idx as f32 * 1.7).sin() * 7.0
        } else {
            0.0
        };
        let rx_base = 104.0 + intensity * 120.0;
        let ry_base = 64.0 + intensity * 74.0;
        let ag_hsla = Hsla::from(rgb(ag.aurora));
        for step in 0..6 {
            let frac = 1.0 - step as f32 / 6.0;
            let falloff = (1.0 - frac).powi(3);
            let a = (intensity * aurora_bloom * (0.024 + falloff * 0.132)).min(0.95);
            fill_ellipse(
                window,
                base.0 + shimmer_x,
                base.1 - 12.0 + lean_y,
                rx_base * frac,
                ry_base * frac,
                Hsla { a, ..ag_hsla },
            );
        }
    }

    // 2. Ethereal Orbital Starport Arc (fade-ended segmented ellipse) + 34 radial tick marks
    let start_ang = -FRAC_PI_2 - 1.06;
    let end_ang = -FRAC_PI_2 + 1.06;
    let arc_base_a = if dark { 0.34 } else { 0.28 };
    let arc_hsla = Hsla::from(rgb(if dark { p.border_strong } else { 0x94a3b8 }));
    const ARC_SEGS: usize = 36;
    for s in 0..ARC_SEGS {
        let f0 = s as f32 / ARC_SEGS as f32;
        let f1 = (s + 1) as f32 / ARC_SEGS as f32;
        let mid = (f0 + f1) * 0.5;
        let edge_fade = (mid * PI).sin().powf(0.8);
        let a0 = start_ang + (end_ang - start_ang) * f0;
        let a1 = start_ang + (end_ang - start_ang) * f1;
        stroke_ellipse_arc(
            window,
            g.cx,
            g.hub_y,
            g.orbit_rx,
            g.orbit_ry,
            a0,
            a1,
            2,
            1.05,
            Hsla {
                a: arc_base_a * edge_fade,
                ..arc_hsla
            },
        );
    }

    let tick_count = 34usize;
    let mut major_pb = PathBuilder::stroke(px(1.0));
    let mut minor_pb = PathBuilder::stroke(px(1.0));
    let mut has_major = false;
    let mut has_minor = false;
    for i in 2..(tick_count - 1) {
        let frac = i as f32 / tick_count as f32;
        let ang = start_ang + (end_ang - start_ang) * frac;
        let major = i % 5 == 0;
        let half_len = if major { 3.8 } else { 2.0 };
        let x1 = g.cx + ang.cos() * (g.orbit_rx - half_len);
        let y1 = g.hub_y + ang.sin() * (g.orbit_ry - half_len);
        let x2 = g.cx + ang.cos() * (g.orbit_rx + half_len);
        let y2 = g.hub_y + ang.sin() * (g.orbit_ry + half_len);
        if major {
            major_pb.move_to(point(px(x1), px(y1)));
            major_pb.line_to(point(px(x2), px(y2)));
            has_major = true;
        } else {
            minor_pb.move_to(point(px(x1), px(y1)));
            minor_pb.line_to(point(px(x2), px(y2)));
            has_minor = true;
        }
    }
    if has_minor {
        if let Ok(path) = minor_pb.build() {
            window.paint_path(
                path,
                Hsla {
                    a: arc_base_a * 0.72,
                    ..arc_hsla
                },
            );
        }
    }
    if has_major {
        if let Ok(path) = major_pb.build() {
            window.paint_path(
                path,
                Hsla {
                    a: arc_base_a * 1.25,
                    ..arc_hsla
                },
            );
        }
    }

    // Gliding luminous arc sector highlights behind active/inspected agents
    for &(ang, col_hex, span) in &sector_targets {
        let sec_col = Hsla::from(rgb(col_hex));
        stroke_ellipse_arc(
            window,
            g.cx,
            g.hub_y,
            g.orbit_rx,
            g.orbit_ry,
            ang - span,
            ang + span,
            16,
            2.4,
            Hsla {
                a: if dark { 0.88 } else { 0.80 },
                ..sec_col
            },
        );
    }

    // Pre-pass: sample asynchronous real-data-weighted L2 -> L1 condensation slots & meniscus swells.
    let compact_flag = layout.coin_size < 72.0;
    let slots = sample_condensation_slots(
        &model.l1_orbs,
        &model.active_project,
        compact_flag,
        cycle_secs,
        AMBIENT_CONDENSATION_SEED,
    );
    let mut launch_swell = [0.0_f32; L2_BAR_COUNT];
    for slot in &slots {
        if slot.u < 0.14 {
            let s = ((slot.u / 0.14) * PI).sin() * slot.size_scale;
            let bi = slot.src_bar_idx.min(L2_BAR_COUNT - 1);
            launch_swell[bi] = (launch_swell[bi] + s * 0.55).min(1.0);
            if bi > 0 {
                launch_swell[bi - 1] = (launch_swell[bi - 1] + s * 0.22).min(1.0);
            }
            if bi + 1 < L2_BAR_COUNT {
                launch_swell[bi + 1] = (launch_swell[bi + 1] + s * 0.22).min(1.0);
            }
        }
    }
    for &bi in &read_l2_bars {
        let bi = bi.min(L2_BAR_COUNT - 1);
        launch_swell[bi] = launch_swell[bi].max(0.85);
        if bi > 0 {
            launch_swell[bi - 1] = launch_swell[bi - 1].max(0.32);
        }
        if bi + 1 < L2_BAR_COUNT {
            launch_swell[bi + 1] = launch_swell[bi + 1].max(0.32);
        }
    }

    // 3. Bottom L2 56-bar smooth traveling-wave horizon
    let l2_bars = compute_l2_bars(&g, model, t, animate_live, dark, &launch_swell, &archive_glow);
    paint_l2_spectrum(&g, &l2_bars, emphasize_all_l2, dark, window);

    // Precompute droplet centers
    let orb_positions: Vec<(f32, f32)> = model
        .l1_orbs
        .iter()
        .map(|o| g.droplet_pos(o, t, animate_live))
        .collect();

    // 4. Asynchronous Zero-G Condensation Drops & Metaball Fusion Pre-pass
    let (drops, mut deforms) =
        eval_condensation_streams(&model.l1_orbs, &orb_positions, &l2_bars, &slots);

    // Inject Option C Beat 2 whisper caustic washes & Beat 3 L1 droplet resonance for ambient writes
    for &(sig_idx, wr, tw_hex) in &write_flows {
        let Some(sig) = active_sigs.get(sig_idx) else {
            continue;
        };
        let tier_col = Hsla::from(rgb(tw_hex));
        if wr.wash_in_alpha > 0.003 {
            if let Some(ai) = sig.agent_idx {
                let ag_pt = g.agent_pos(ai, 1.0);
                let ag_col = model
                    .agents
                    .get(ai)
                    .map(|a| Hsla::from(rgb(a.aurora)))
                    .unwrap_or(tier_col);
                paint_caustic_wash(
                    window,
                    ag_pt.0,
                    ag_pt.1 + 18.0,
                    g.cx,
                    g.hub_y,
                    ag_col,
                    wr.wash_in_alpha,
                    58.0,
                );
            }
        }
        if wr.wash_out_alpha > 0.003 && sig.tier_idx >= 1 {
            let dest = if sig.tier_idx == 1 {
                orb_positions.get(sig.orb_idx).copied()
            } else {
                let bi = model
                    .l1_orbs
                    .get(sig.orb_idx)
                    .map(|o| o.l2_bar_idx.min(l2_bars.len().saturating_sub(1)))
                    .unwrap_or(l2_bars.len() / 2);
                l2_bars.get(bi).map(|b| (b.cx, b.top_y))
            };
            if let Some(d_pt) = dest {
                paint_caustic_wash(
                    window,
                    g.cx,
                    g.hub_y,
                    d_pt.0,
                    d_pt.1,
                    tier_col,
                    wr.wash_out_alpha,
                    66.0,
                );
            }
        }
        if sig.tier_idx == 1 && sig.orb_idx < deforms.len() {
            let target_oi = sig.orb_idx;
            deforms[target_oi].swell_r = deforms[target_oi].swell_r.max(wr.orb_swell);
            deforms[target_oi].flash = deforms[target_oi].flash.max(wr.orb_flash);
            if wr.orb_wobble_env > deforms[target_oi].wobble_env {
                deforms[target_oi].wobble_q = wr.orb_wobble_q;
                deforms[target_oi].wobble_env = wr.orb_wobble_env;
            }
            let target_cluster = model.l1_orbs[target_oi].cluster;
            for (j, orb) in model.l1_orbs.iter().enumerate() {
                if j != target_oi && orb.cluster == target_cluster {
                    deforms[j].swell_r += wr.orb_sat_boost * 1.1;
                }
            }
            if wr.orb_sat_boost > 0.04 {
                if let Some(&opt) = orb_positions.get(target_oi) {
                    let r = model.l1_orbs[target_oi].radius;
                    for (mul, a) in [(2.15, 0.045), (1.45, 0.065)] {
                        paint_disc(
                            window,
                            opt.0,
                            opt.1 + 4.0,
                            r * mul,
                            Hsla {
                                a: a * wr.orb_sat_boost * if dark { 1.35 } else { 1.0 },
                                ..tier_col
                            },
                        );
                    }
                }
            }
        }
    }

    // Render rising water droplets & concave metaball fusion bridges underneath host droplets.
    for drop in &drops {
        let orb = &model.l1_orbs[drop.orb_idx];
        let dest = orb_positions[drop.orb_idx];
        if let Some(w) = drop.bridge_w {
            paint_metaball_neck(
                window,
                dest,
                orb.radius,
                drop.bx,
                drop.by,
                drop.brx,
                w,
                drop.color,
                dark,
            );
        }
        paint_rising_liquid_drop(window, drop, dark);
    }

    // 5. Same-cluster viscosity bridge haze (ONLY when droplets themselves are energized)
    for i in 0..model.l1_orbs.len() {
        for j in (i + 1)..model.l1_orbs.len() {
            let a = &model.l1_orbs[i];
            let b = &model.l1_orbs[j];
            if a.cluster != b.cluster {
                continue;
            }
            let combined = focus_orb[i] + focus_orb[j];
            if combined < 0.25 {
                continue;
            }
            let pa = orb_positions[i];
            let pb = orb_positions[j];
            let dist = (pa.0 - pb.0).hypot(pa.1 - pb.1);
            if dist < 130.0 {
                let mx = (pa.0 + pb.0) * 0.5;
                let my = (pa.1 + pb.1) * 0.5;
                let col = Hsla::from(rgb(a.color));
                for (frac, al) in [(0.62, 0.05), (0.38, 0.09), (0.20, 0.13)] {
                    paint_disc(
                        window,
                        mx,
                        my,
                        dist * frac,
                        Hsla {
                            a: al * combined.min(1.5),
                            ..col
                        },
                    );
                }
            }
        }
    }

    // 6. Data-driven organic breathing translucent liquid droplets
    for (i, orb) in model.l1_orbs.iter().enumerate() {
        let energy = focus_orb[i];
        let is_hover = model.hovered == Some(RouteCanvasTarget::Orb(i));
        let stretch = if energy > 0.35 && !is_hover {
            (energy - 0.35) * 0.8
        } else {
            0.0
        };
        paint_organic_droplet(
            window,
            orb_positions[i].0,
            orb_positions[i].1,
            orb.radius,
            orb.color,
            orb.phase_off,
            t,
            animate_live,
            energy,
            stretch,
            is_hover,
            1.0,
            (g.cx, g.hub_y),
            deforms[i],
            dark,
        );
    }

    // 7. Ambient live flow layer: concurrent write resonances vs recall aurora beams
    for &(sig_idx, wr, tw_hex) in &write_flows {
        let Some(sig) = active_sigs.get(sig_idx) else {
            continue;
        };
        let tier_col = Hsla::from(rgb(tw_hex));
        if let (Some(ai), Some(rq)) = (sig.agent_idx, wr.ag_ripple_q) {
            let ag_pt = g.agent_pos(ai, 1.0);
            paint_agent_acoustic_rings(
                window,
                ag_pt.0,
                ag_pt.1,
                layout.medallion_size * 0.5 + 4.0,
                rq,
                tier_col,
            );
        }
        if sig.tier_idx == 1 {
            if let (Some(rq), Some(&opt), Some(orb)) = (
                wr.land_q,
                orb_positions.get(sig.orb_idx),
                model.l1_orbs.get(sig.orb_idx),
            ) {
                paint_l1_water_rings(window, opt.0, opt.1, orb.radius, rq, tier_col);
            }
        }
    }
    for &(sig_idx, prog) in &read_flows {
        let Some(sig) = active_sigs.get(sig_idx) else {
            continue;
        };
        let color = if let Some(ai) = sig.agent_idx {
            model
                .agents
                .get(ai)
                .map(|a| a.aurora)
                .unwrap_or(sig.color)
        } else {
            sig.color
        };
        let orb_opt = if sig.tier_idx == 0 {
            None
        } else if !model.l1_orbs.is_empty() {
            Some(sig.orb_idx)
        } else {
            None
        };
        paint_recall_aurora_beam(
            window,
            &g,
            &orb_positions,
            &l2_bars,
            model,
            sig.agent_idx,
            orb_opt,
            sig.tier_idx == 2,
            prog,
            t,
            color,
            dark,
        );
    }

    // 8. Concentric selection rings & micro-docking cradles centered strictly on (pt.0, pt.1)
    let med_r = layout.medallion_size * 0.5;
    for (idx, ag) in model.agents.iter().enumerate() {
        let active = focus_agent[idx];
        let pt = g.agent_pos(idx, active);
        let to_hub = (g.hub_y - pt.1).atan2(g.cx - pt.0);
        let ag_hsla = Hsla::from(rgb(ag.aurora));

        if active > 0.14 {
            // Outer concentric radar focus ring strictly centered at the orbital arc point.
            stroke_ellipse_arc(
                window,
                pt.0,
                pt.1,
                med_r + 10.0 + active * 2.0,
                med_r + 10.0 + active * 2.0,
                0.0,
                TAU,
                36,
                1.1,
                Hsla {
                    a: active * 0.30,
                    ..ag_hsla
                },
            );
            stroke_ellipse_arc(
                window,
                pt.0,
                pt.1,
                med_r + 5.5,
                med_r + 5.5,
                0.0,
                TAU,
                36,
                1.4,
                Hsla {
                    a: active * 0.54,
                    ..ag_hsla
                },
            );
        }

        // Hairline micro-docking cradle curving around the bottom-hub side of the medallion.
        stroke_ellipse_arc(
            window,
            pt.0,
            pt.1,
            med_r + 4.0,
            med_r + 4.0,
            to_hub - 0.80,
            to_hub + 0.80,
            18,
            if active > 0.2 { 2.0 } else { 1.4 },
            Hsla {
                a: 0.24 + active * 0.68,
                ..ag_hsla
            },
        );
    }
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn hash_unit_f32(slot: usize, gen: u64, salt: u64) -> f32 {
    let h = splitmix64(((slot as u64) << 40) ^ gen.wrapping_mul(0x517c_c1b7_2722_0a95) ^ salt);
    ((h >> 40) as f32) / ((1u64 << 24) as f32)
}

/// Sample asynchronous, real-data-weighted L2 -> L1 condensation slots over monotonic time.
/// Each slot re-rolls a target L1 orb (weighted by cluster prominence, token size, and active
/// project) and a source L2 bar inside that orb's local capillary basin (`±3` bars) every cycle.
fn sample_condensation_slots(
    orbs: &[L1Orb],
    active_project: &str,
    compact: bool,
    cycle_secs: f32,
    data_seed: u64,
) -> Vec<ActiveCondensationSlot> {
    if orbs.is_empty() {
        return Vec::new();
    }
    const SLOT_PERIODS: [f32; 14] = [
        3.35, 3.68, 3.94, 4.21, 4.49, 4.78, 5.06, 3.52, 3.81, 4.09, 4.36, 4.64, 4.92, 5.18,
    ];
    let max_slots = if compact { 9 } else { 14 };
    let slot_count = (orbs.len() * 3).min(max_slots);

    let weights: Vec<f32> = orbs
        .iter()
        .map(|orb| {
            1.0 + (orb.radius - 11.5).max(0.0) * 0.16
                + if orb.micro_label.is_some() { 0.85 } else { 0.0 }
                + if orb.token_estimate > 80 { 0.35 } else { 0.0 }
                + if !active_project.is_empty() && orb.project.eq_ignore_ascii_case(active_project) {
                    1.10
                } else {
                    0.0
                }
        })
        .collect();
    let total_w: f32 = weights.iter().sum();

    let mut out = Vec::with_capacity(slot_count);
    for slot in 0..slot_count {
        let period = SLOT_PERIODS[slot % SLOT_PERIODS.len()];
        let seed_off = ((slot as f32) * 0.618_034 + 0.11).rem_euclid(1.0) * period;
        let total = cycle_secs.max(0.0) + seed_off;
        let gen = (total / period).floor() as u64;
        let u = (total / period).fract();

        let pick_r = hash_unit_f32(slot, gen, 0x11u64 ^ data_seed) * total_w;
        let mut acc = 0.0_f32;
        let mut orb_idx = orbs.len() - 1;
        for (i, &w) in weights.iter().enumerate() {
            acc += w;
            if pick_r <= acc {
                orb_idx = i;
                break;
            }
        }

        let r_bar = hash_unit_f32(slot, gen, 0x29u64 ^ data_seed);
        let delta = ((r_bar * 7.0).floor() as i32).clamp(0, 6) - 3;
        let src_bar_idx =
            ((orbs[orb_idx].l2_bar_idx as i32) + delta).clamp(6, (L2_BAR_COUNT - 7) as i32) as usize;
        let size_scale = 0.78 + hash_unit_f32(slot, gen, 0x47u64 ^ data_seed) * 0.40;
        let sway_sign = if hash_unit_f32(slot, gen, 0x63) > 0.5 {
            1.0
        } else {
            -1.0
        };

        out.push(ActiveCondensationSlot {
            orb_idx,
            src_bar_idx,
            u,
            size_scale,
            sway_sign,
        });
    }
    out
}

fn eval_condensation_streams(
    orbs: &[L1Orb],
    orb_positions: &[(f32, f32)],
    l2_bars: &[L2BarGeom],
    slots: &[ActiveCondensationSlot],
) -> (Vec<RisingLiquidDrop>, Vec<CoalesceDeform>) {
    let mut drops = Vec::with_capacity(slots.len());
    let mut deforms = vec![CoalesceDeform::default(); orbs.len()];

    for slot in slots {
        let oi = slot.orb_idx;
        let Some(orb) = orbs.get(oi) else {
            continue;
        };
        let Some(&dest) = orb_positions.get(oi) else {
            continue;
        };
        let bi = slot.src_bar_idx.min(l2_bars.len().saturating_sub(1));
        let Some(&bar) = l2_bars.get(bi) else {
            continue;
        };
        let u = slot.u;
        let sz = slot.size_scale;
        let entry_dx = ((bar.cx - dest.0) * 0.08).clamp(-4.5, 4.5);

        if (0.04..0.14).contains(&u) {
            // Stage A2: Teardrop detachment rising cleanly off the meniscus bar
            let a = (u - 0.04) / 0.10;
            let brx = (2.3 + 1.4 * a) * sz;
            let bry = brx * (1.38 - 0.24 * a);
            drops.push(RisingLiquidDrop {
                orb_idx: oi,
                bx: bar.cx,
                by: (bar.top_y - 1.5) - a * 9.5,
                brx,
                bry,
                color: orb.color,
                bead_alpha: (a * 1.4).min(1.0),
                bridge_w: None,
                trail_alpha: 0.0,
            });
        } else if (0.14..0.68).contains(&u) {
            // Stage B: Smooth curved capillary buoyancy inside local basin
            let v = (u - 0.14) / 0.54;
            let e = 0.5 - 0.5 * (v * PI).cos();
            let start_y = bar.top_y - 11.0;
            let capture_y = dest.1 + orb.radius + 9.0;
            let by = start_y + (capture_y - start_y) * e;
            let bx = bar.cx
                + ((dest.0 + entry_dx) - bar.cx) * e
                + (v * PI).sin() * (v * TAU).sin() * 2.4 * slot.sway_sign;
            let brx = (3.7 + v * 1.4) * sz;
            let bry = brx * (1.06 + (v * TAU).cos() * 0.05);
            drops.push(RisingLiquidDrop {
                orb_idx: oi,
                bx,
                by,
                brx,
                bry,
                color: orb.color,
                bead_alpha: 1.0,
                bridge_w: None,
                trail_alpha: (v * PI).sin(),
            });
        } else if (0.68..0.80).contains(&u) {
            // Stage C: Surface-tension capture & metaball capillary fusion
            let w = (u - 0.68) / 0.12;
            let w_acc = w * w;
            let y0 = dest.1 + orb.radius + 9.0;
            let y1 = dest.1 + orb.radius * 0.36;
            let brx = 5.1 * sz * (1.0 - w * 0.24);
            let bry = brx * (1.08 + (w * PI).sin() * 0.28);
            let bead_alpha = 1.0 - ((w - 0.45) / 0.40).clamp(0.0, 1.0);
            let bridge_w = if (0.06..0.88).contains(&w) {
                Some(w)
            } else {
                None
            };
            deforms[oi].bottom_pull = deforms[oi]
                .bottom_pull
                .max((w * PI).sin().powf(0.75) * 6.8 * sz.min(1.15));
            drops.push(RisingLiquidDrop {
                orb_idx: oi,
                bx: dest.0 + entry_dx * (1.0 - w),
                by: y0 + (y1 - y0) * w_acc,
                brx,
                bry,
                color: orb.color,
                bead_alpha,
                bridge_w,
                trail_alpha: 0.0,
            });
        }

        if u >= 0.76 {
            // Stage D: Zero-G absorption, volume swell & damped jelly wobble (exact 0 at u=1)
            let q = ((u - 0.76) / 0.24).clamp(0.0, 1.0);
            let env = (-4.0 * q).exp() * (1.0 - q) * sz.min(1.15);
            if env >= deforms[oi].wobble_env {
                deforms[oi].wobble_q = q;
                deforms[oi].wobble_env = env;
            }
            deforms[oi].swell_r = deforms[oi]
                .swell_r
                .max((q * PI).sin() * 2.6 * (1.0 - q * 0.4) * sz.min(1.15));
            deforms[oi].flash = deforms[oi].flash.max(env * 0.52);
        }
    }

    (drops, deforms)
}

#[allow(clippy::too_many_arguments)]
fn paint_metaball_neck(
    window: &mut Window,
    dest: (f32, f32),
    host_r: f32,
    bead_x: f32,
    bead_y: f32,
    brx: f32,
    w: f32,
    color_hex: u32,
    dark: bool,
) {
    let y_top = dest.1 + host_r * 0.72;
    let y_bot = bead_y;
    if y_bot <= y_top + 2.0 {
        return;
    }
    let cx_top = dest.0 + (bead_x - dest.0) * 0.40;
    let cx_bot = bead_x;
    let col = Hsla::from(rgb(color_hex));
    let host_w = host_r * 0.46;
    let bead_w = brx * 0.90;
    let waist = brx * (0.62 + 0.52 * (w * PI).sin());
    let steps = 8usize;
    let mut left_pts = Vec::with_capacity(steps + 1);
    let mut right_pts = Vec::with_capacity(steps + 1);
    let mut center_xs = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let f = i as f32 / steps as f32;
        let y = y_top + (y_bot - y_top) * f;
        let cx = cx_top + (cx_bot - cx_top) * f;
        let end_w = host_w + (bead_w - host_w) * f;
        let pinch = (f * PI).sin().powf(0.85);
        let half_w = (end_w + (waist - end_w) * pinch).max(1.2);
        center_xs.push(cx);
        left_pts.push((cx - half_w, y));
        right_pts.push((cx + half_w, y));
    }
    let mut poly = Vec::with_capacity((steps + 1) * 2);
    poly.extend_from_slice(&left_pts);
    for &pt in right_pts.iter().rev() {
        poly.push(pt);
    }

    let fade = (w / 0.14).min(1.0) * ((0.90 - w) / 0.18).clamp(0.0, 1.0);
    fill_poly(
        window,
        &poly,
        Hsla {
            a: (if dark { 0.28 } else { 0.20 }) * fade,
            ..col
        },
    );
    let core_col = if dark {
        Hsla {
            l: (col.l + 0.20).min(0.88),
            a: 0.24 * fade,
            ..col
        }
    } else {
        Hsla {
            a: 0.46 * fade,
            ..Hsla::from(rgb(0xffffff))
        }
    };
    let mut core_poly = Vec::with_capacity((steps + 1) * 2);
    for (i, &(lx, y)) in left_pts.iter().enumerate() {
        let cx = center_xs[i];
        core_poly.push((cx + (lx - cx) * 0.46, y));
    }
    for (i, &(rx, y)) in right_pts.iter().enumerate().rev() {
        let cx = center_xs[i];
        core_poly.push((cx + (rx - cx) * 0.46, y));
    }
    fill_poly(window, &core_poly, core_col);
    let rim = Hsla {
        a: 0.44 * fade,
        ..col
    };
    stroke_open_polyline(window, &left_pts, 1.0, rim);
    stroke_open_polyline(window, &right_pts, 1.0, rim);
}

fn paint_rising_liquid_drop(window: &mut Window, drop: &RisingLiquidDrop, dark: bool) {
    let col = Hsla::from(rgb(drop.color));
    let a = drop.bead_alpha.clamp(0.0, 1.0);
    if a <= 0.01 {
        return;
    }

    // At most 2 subtle trailing micro-pearls strictly beneath the ascending droplet.
    if drop.trail_alpha > 0.04 {
        let r1 = (drop.brx * 0.34).clamp(1.1, 1.8);
        let r2 = (drop.brx * 0.22).clamp(0.8, 1.2);
        for (dy, rad, mul) in [(7.5_f32, r1, 0.34_f32), (13.0, r2, 0.18)] {
            paint_disc(
                window,
                drop.bx,
                drop.by + dy,
                rad,
                Hsla {
                    a: drop.trail_alpha * mul * a,
                    ..col
                },
            );
        }
    }

    // Soft translucent water bead body
    fill_ellipse(
        window,
        drop.bx,
        drop.by,
        drop.brx,
        drop.bry,
        Hsla {
            a: (if dark { 0.30 } else { 0.22 }) * a,
            ..col
        },
    );
    // Offset luminous inner droplet refraction core
    let core_base = if dark {
        Hsla {
            l: (col.l + 0.22).min(0.92),
            a: 1.0,
            ..col
        }
    } else {
        Hsla::from(rgb(0xffffff))
    };
    fill_ellipse(
        window,
        drop.bx - drop.brx * 0.20,
        drop.by - drop.bry * 0.20,
        drop.brx * 0.56,
        drop.bry * 0.50,
        Hsla {
            a: (if dark { 0.36 } else { 0.66 }) * a,
            ..core_base
        },
    );
    // Crisp tinted surface-tension contour
    stroke_ellipse_arc(
        window,
        drop.bx,
        drop.by,
        drop.brx,
        drop.bry,
        0.0,
        TAU,
        18,
        1.0,
        Hsla {
            a: 0.52 * a,
            ..col
        },
    );
    // Tiny top-left white specular highlight arc
    stroke_ellipse_arc(
        window,
        drop.bx - drop.brx * 0.22,
        drop.by - drop.bry * 0.20,
        drop.brx * 0.42,
        drop.bry * 0.38,
        PI * 1.05,
        PI * 1.55,
        5,
        1.1,
        Hsla {
            a: (if dark { 0.68 } else { 0.88 }) * a,
            ..Hsla::from(rgb(0xffffff))
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_organic_droplet(
    window: &mut Window,
    cx: f32,
    cy: f32,
    base_radius: f32,
    color_hex: u32,
    phase_off: f32,
    t: f32,
    animate_live: bool,
    energy: f32,
    stretch: f32,
    is_hover: bool,
    dim: f32,
    hub_pt: (f32, f32),
    coalesce: CoalesceDeform,
    dark: bool,
) {
    let base_r = base_radius
        + coalesce.swell_r
        + (energy + coalesce.flash * 0.6).min(1.2) * 3.6
        + if is_hover { 3.0 } else { 0.0 };
    let to_hub = (hub_pt.1 - cy).atan2(hub_pt.0 - cx);
    let motion = if animate_live { t * TAU } else { 0.0 };
    const PTS: usize = 32;
    let mut poly = Vec::with_capacity(PTS);
    for i in 0..PTS {
        let ang = (i as f32 / PTS as f32) * TAU;
        let morph = (ang * 3.0 + motion + phase_off).sin() * 1.8
            + (ang * 2.0 - motion + phase_off).cos() * 1.3;
        let pull_hub = (ang - to_hub).cos().max(0.0).powi(4) * stretch * 11.0;
        let pull_down = (ang - FRAC_PI_2).cos().max(0.0).powi(4) * coalesce.bottom_pull;
        let jelly_wobble = if coalesce.wobble_env > 0.001 {
            let q = coalesce.wobble_q;
            (((ang - FRAC_PI_2) * 2.0).cos() * (q * TAU * 2.2).sin() * 3.8
                + ((ang - FRAC_PI_2) * 3.0).cos() * (q * TAU * 3.0).sin() * 1.8)
                * coalesce.wobble_env
        } else {
            0.0
        };
        let r = (base_r + morph + pull_hub + pull_down + jelly_wobble).max(6.0);
        poly.push((cx + ang.cos() * r, cy + ang.sin() * r * 0.88));
    }

    let col = Hsla::from(rgb(color_hex));
    fill_poly(
        window,
        &poly,
        Hsla {
            a: (if dark { 0.24 } else { 0.16 }
                + energy * 0.18
                + coalesce.flash * 0.12
                + if is_hover { 0.10 } else { 0.0 })
                * dim,
            ..col
        },
    );
    let core_base = if dark {
        Hsla {
            l: (col.l + 0.18).min(0.88),
            a: 1.0,
            ..col
        }
    } else {
        Hsla::from(rgb(0xffffff))
    };
    let flash_boost = coalesce.flash * 0.24;
    let (a1, a2) = if dark {
        (0.16 + energy * 0.10 + flash_boost * 0.6, 0.26 + energy * 0.12 + flash_boost)
    } else {
        (0.32 + energy * 0.10 + flash_boost * 0.6, 0.50 + energy * 0.12 + flash_boost)
    };
    fill_ellipse(
        window,
        cx - base_r * 0.14,
        cy - base_r * 0.14,
        base_r * 0.66,
        base_r * 0.56,
        Hsla {
            a: (a1 * dim).min(0.92),
            ..core_base
        },
    );
    fill_ellipse(
        window,
        cx - base_r * 0.24,
        cy - base_r * 0.24,
        base_r * 0.40,
        base_r * 0.34,
        Hsla {
            a: (a2 * dim).min(0.95),
            ..core_base
        },
    );
    stroke_poly_closed(
        window,
        &poly,
        if is_hover { 1.7 } else { 1.15 },
        Hsla {
            a: (0.34 + energy * 0.42 + coalesce.flash * 0.24 + if is_hover { 0.34 } else { 0.0 })
                * dim,
            ..col
        },
    );
    stroke_ellipse_arc(
        window,
        cx - base_r * 0.24,
        cy - base_r * 0.22,
        base_r * 0.34,
        base_r * 0.30,
        PI * 1.05,
        PI * 1.55,
        8,
        1.45,
        Hsla {
            a: (if dark { 0.52 } else { 0.80 }) * dim,
            ..Hsla::from(rgb(0xffffff))
        },
    );

    // Concentric zero-gravity absorption ripple expanding upward from the impact pole.
    if coalesce.wobble_q > 0.02 && coalesce.wobble_q < 0.90 {
        let q = coalesce.wobble_q;
        let ripple_y = cy + base_r * 0.36 * (1.0 - q);
        let ripple_r = 3.0 + q * base_r * 0.78;
        let ripple_a = (1.0 - q).powi(2) * 0.52 * dim;
        let ripple_col = Hsla {
            h: col.h,
            s: col.s * 0.45,
            l: if dark { 0.82 } else { 0.96 },
            a: ripple_a,
        };
        stroke_ellipse_arc(
            window,
            cx,
            ripple_y,
            ripple_r,
            ripple_r * 0.78,
            0.0,
            TAU,
            24,
            1.25,
            ripple_col,
        );
    }
}

/// Independent or chained recall beam:
/// - `from_l2 = true` → Phase 0 L2 bar → L1 droplet (or L0 hub if L1 empty), then L1 → L0 → Agent.
/// - `orb_idx = Some, agent_idx = None` → pure L1 Droplet → L0 M Core liquid siphon.
/// - `orb_idx = None, agent_idx = Some` → pure L0 M Core → Agent Dual-Helix Silk Aurora.
/// - Both `Some` → Phase 1 siphon followed by Phase 2 Dual-Helix Silk Aurora.
#[allow(clippy::too_many_arguments)]
fn paint_recall_aurora_beam(
    window: &mut Window,
    g: &StageGeom,
    orb_positions: &[(f32, f32)],
    l2_bars: &[L2BarGeom],
    model: &FlowModel,
    agent_idx: Option<usize>,
    orb_idx: Option<usize>,
    from_l2: bool,
    prog: f32,
    t: f32,
    color_hex: u32,
    dark: bool,
) {
    let col = Hsla::from(rgb(color_hex));
    let has_orb = orb_idx.is_some_and(|oi| oi < orb_positions.len());
    let has_agent = agent_idx.is_some();

    // L2 -> L1 (or L0 hub when L1 pool is empty) ascending luminous pearl stream
    if from_l2 && !l2_bars.is_empty() {
        let p0_end = if has_orb { 0.38 } else { 0.52 };
        if prog <= p0_end {
            let p0 = (prog / p0_end).clamp(0.0, 1.0);
            let bi = orb_idx
                .and_then(|oi| model.l1_orbs.get(oi))
                .map(|o| o.l2_bar_idx)
                .unwrap_or(L2_BAR_COUNT / 2)
                .min(l2_bars.len() - 1);
            let bar = l2_bars[bi];
            let start = (bar.cx, bar.top_y - 4.0);
            let end = if let Some(oi) = orb_idx.filter(|&i| i < orb_positions.len()) {
                orb_positions[oi]
            } else {
                (g.cx, g.hub_y + 24.0)
            };
            let fade = (p0 / 0.12).min(1.0) * ((1.0 - p0) / 0.16).min(1.0);
            for k in 0..10 {
                let u = (p0 - k as f32 * 0.036).max(0.0);
                if u <= 0.001 {
                    continue;
                }
                let x = start.0 + (end.0 - start.0) * u + (u * PI).sin() * 6.0;
                let y = start.1 + (end.1 - start.1) * u;
                paint_disc(
                    window,
                    x,
                    y,
                    (4.8 - k as f32 * 0.40).max(1.0),
                    Hsla {
                        a: (1.0 - k as f32 / 10.0) * 0.58 * fade,
                        ..col
                    },
                );
            }
        }
    }

    // L1 -> L0 silky liquid siphon pearls
    if let Some(oi) = orb_idx.filter(|&i| i < orb_positions.len()) {
        let p1_opt = if from_l2 {
            (0.26..=0.64).contains(&prog).then_some(((prog - 0.26) / 0.38).clamp(0.0, 1.0))
        } else if !has_agent {
            Some(prog.clamp(0.0, 1.0))
        } else if prog < 0.52 {
            Some((prog / 0.48).clamp(0.0, 1.0))
        } else {
            None
        };
        if let Some(p1) = p1_opt {
            let targets: Vec<usize> = if has_agent && !from_l2 {
                vec![oi, (oi + 3) % model.l1_orbs.len().max(1)]
            } else {
                vec![oi]
            };
            for (n, target_oi) in targets.into_iter().enumerate() {
                let Some(&start) = orb_positions.get(target_oi) else {
                    continue;
                };
                let ocol = Hsla::from(rgb(model
                    .l1_orbs
                    .get(target_oi)
                    .map(|o| o.color)
                    .unwrap_or(color_hex)));
                let bend = if start.0 < g.cx { -24.0 } else { 24.0 };
                let end = (g.cx, g.hub_y + 24.0);
                let local_t = (p1 - n as f32 * 0.08).clamp(0.0, 1.0);
                let fade = if !has_agent || from_l2 {
                    (local_t / 0.12).min(1.0) * ((1.0 - local_t) / 0.15).min(1.0)
                } else {
                    1.0
                };
                for k in 0..10 {
                    let u = (local_t - k as f32 * 0.032).max(0.0);
                    if u <= 0.001 {
                        continue;
                    }
                    let x = start.0 + (end.0 - start.0) * u + (u * PI).sin() * bend;
                    let y = start.1 + (end.1 - start.1) * u;
                    paint_disc(
                        window,
                        x,
                        y,
                        (5.2 - k as f32 * 0.44).max(1.1),
                        Hsla {
                            a: (1.0 - k as f32 / 10.0) * 0.54 * fade,
                            ..ocol
                        },
                    );
                }
            }
        }
    }

    // L0 -> Agent Dual-Helix Silk Aurora plume landing at the concentric docking cradle
    if let Some(ai) = agent_idx {
        let p2_raw_opt = if from_l2 {
            let start_p2 = if has_orb { 0.50 } else { 0.42 };
            (prog >= start_p2).then_some(((prog - start_p2) / (1.0 - start_p2)).clamp(0.0, 1.0))
        } else if !has_orb {
            Some(prog.clamp(0.0, 1.0))
        } else if prog >= 0.34 {
            Some(((prog - 0.34) / 0.66).clamp(0.0, 1.0))
        } else {
            None
        };
        if let Some(p2_raw) = p2_raw_opt {
            let ag_pt = g.agent_pos(ai, 1.0);
            let med_r = g.layout.medallion_size * 0.5;
            let coin_r = g.layout.coin_size * 0.5;
            let dir_x = ag_pt.0 - g.cx;
            let dir_y = ag_pt.1 - g.hub_y;
            let dist = dir_x.hypot(dir_y).max(1.0);
            let ux = dir_x / dist;
            let uy = dir_y / dist;
            let p2 = ease_in_out_cubic(p2_raw);
            let edge_fade = (p2_raw / 0.12).min(1.0) * ((1.0 - p2_raw) / 0.14).min(1.0);
            // Edge-to-edge radial line between M Core rim and Agent medallion outer cradle.
            let x0 = g.cx + ux * (coin_r + 8.0);
            let y0 = g.hub_y + uy * (coin_r + 8.0);
            let x1 = ag_pt.0 - ux * (med_r + 7.0);
            let y1 = ag_pt.1 - uy * (med_r + 7.0);

            // Subtle ambient tether spanning the full radial path so the beam never floats detached.
            stroke_open_polyline(
                window,
                &[(x0, y0), (x1, y1)],
                1.0,
                Hsla {
                    a: if dark { 0.16 } else { 0.14 },
                    ..col
                },
            );

            let mist_gain = if dark { 0.044 } else { 0.036 };
            for k in 0..18 {
                let k_frac = k as f32 / 18.0;
                let u = (p2 - k as f32 * 0.022).max(0.0);
                if u <= 0.001 {
                    continue;
                }
                let x = x0 + (x1 - x0) * u + (u * TAU + t * TAU).sin() * 5.0;
                let y = y0 + (y1 - y0) * u;
                let base_rad = (9.0 + u * 14.0 - k_frac * 5.0).max(3.5);
                let tail_fade = (1.0 - k_frac).powf(1.3) * edge_fade;
                for (rm, am) in [(1.45, 0.40), (1.0, 0.68), (0.58, 1.0)] {
                    paint_disc(
                        window,
                        x,
                        y,
                        base_rad * rm,
                        Hsla {
                            a: tail_fade * mist_gain * am,
                            ..col
                        },
                    );
                }
            }

            let perp_x = -(y1 - y0);
            let perp_y = x1 - x0;
            let len = perp_x.hypot(perp_y).max(1.0);
            for strand in [-1.0_f32, 1.0_f32] {
                let mut pts = Vec::with_capacity(28);
                for k in 0..=26 {
                    let u = (p2 - k as f32 * 0.028).max(0.0);
                    let bx = x0 + (x1 - x0) * u;
                    let by = y0 + (y1 - y0) * u;
                    let env = (u * PI).sin();
                    let wave = (u * 14.0 + t * TAU * 2.0).sin() * 6.5 * strand * env;
                    pts.push((bx + (perp_x / len) * wave, by + (perp_y / len) * wave));
                }
                stroke_open_polyline(
                    window,
                    &pts,
                    if strand > 0.0 { 2.0 } else { 1.3 },
                    Hsla {
                        a: (if strand > 0.0 { 0.78 } else { 0.42 }) * edge_fade,
                        ..col
                    },
                );
            }
        }
    }
}

fn hsla_to_u32_rgb(c: Hsla) -> u32 {
    let rgba: gpui_kit::Rgba = c.into();
    let r = (rgba.r.clamp(0.0, 1.0) * 255.0).round() as u32;
    let g = (rgba.g.clamp(0.0, 1.0) * 255.0).round() as u32;
    let b = (rgba.b.clamp(0.0, 1.0) * 255.0).round() as u32;
    (r << 16) | (g << 8) | b
}

/// Whisper-faint directional caustic wash drawn via stacked soft translucent discs (zero hard lines).
#[allow(clippy::too_many_arguments)]
fn paint_caustic_wash(
    window: &mut Window,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    color: Hsla,
    max_alpha: f32,
    radius: f32,
) {
    if max_alpha <= 0.003 {
        return;
    }
    const STEPS: usize = 5;
    for i in 0..STEPS {
        let f = (i as f32 + 0.5) / STEPS as f32;
        let bell = (f * PI).sin();
        let px_ = x0 + (x1 - x0) * f;
        let py_ = y0 + (y1 - y0) * f;
        let r = radius * (0.68 + bell * 0.36);
        let a = max_alpha * (0.42 + bell * 0.58) * 0.46;
        paint_disc(window, px_, py_, r, Hsla { a, ..color });
    }
}

/// Dual staggered whisper-thin concentric glass rings around the writing Agent medallion.
fn paint_agent_acoustic_rings(
    window: &mut Window,
    cx: f32,
    cy: f32,
    base_r: f32,
    q: f32,
    color: Hsla,
) {
    let q = q.clamp(0.0, 1.0);
    if q <= 0.01 || q >= 0.99 {
        return;
    }
    stroke_ellipse_arc(
        window,
        cx,
        cy,
        base_r + q * 24.0,
        base_r + q * 24.0,
        0.0,
        TAU,
        36,
        1.1,
        Hsla {
            a: (1.0 - q).powf(1.75) * 0.46,
            ..color
        },
    );
    if q > 0.22 {
        let q2 = (q - 0.22) / 0.78;
        stroke_ellipse_arc(
            window,
            cx,
            cy,
            base_r + q2 * 18.0,
            base_r + q2 * 18.0,
            0.0,
            TAU,
            32,
            0.85,
            Hsla {
                a: (1.0 - q2).powf(1.9) * 0.28,
                ..color
            },
        );
    }
}

/// Dual staggered concentric elliptical water rings matching organic L1 droplet aspect ratio (`0.89`).
fn paint_l1_water_rings(
    window: &mut Window,
    cx: f32,
    cy: f32,
    base_r: f32,
    q: f32,
    color: Hsla,
) {
    let q = q.clamp(0.0, 1.0);
    if q <= 0.01 || q >= 0.99 {
        return;
    }
    let r1 = base_r * 0.96 + q * base_r * 1.25;
    stroke_ellipse_arc(
        window,
        cx,
        cy,
        r1,
        r1 * 0.89,
        0.0,
        TAU,
        36,
        1.2,
        Hsla {
            a: (1.0 - q).powf(1.75) * 0.54,
            ..color
        },
    );
    if q > 0.18 {
        let q2 = (q - 0.18) / 0.82;
        let r2 = base_r * 0.96 + q2 * base_r * 0.98;
        stroke_ellipse_arc(
            window,
            cx,
            cy,
            r2,
            r2 * 0.89,
            0.0,
            TAU,
            32,
            0.95,
            Hsla {
                a: (1.0 - q2).powf(1.85) * 0.32,
                ..color
            },
        );
    }
}

fn compute_hub_prism_bezel(
    g: &StageGeom,
    model: &FlowModel,
    orb_positions: &[(f32, f32)],
    l2_bars: &[L2BarGeom],
    burst: Option<PulseBurstRender>,
    t: f32,
    animate_live: bool,
    dark: bool,
) -> Option<HubPrismBezel> {
    let resolve_write_bezel = |agent_idx: Option<usize>,
                               tier_idx: usize,
                               orb_idx: Option<usize>,
                               bar_idx: Option<usize>,
                               prog: f32|
     -> Option<HubPrismBezel> {
        let wr = eval_write_resonance(tier_idx, prog);
        let tier_col = Hsla::from(rgb(tier_write_color(tier_idx, dark)));
        let ag_pt = agent_idx.map(|ai| g.agent_pos(ai, 1.0));
        let from_ang = ag_pt
            .map(|p| (p.1 - g.hub_y).atan2(p.0 - g.cx))
            .unwrap_or(-FRAC_PI_2);
        let ag_col = agent_idx
            .and_then(|ai| model.agents.get(ai))
            .map(|a| Hsla::from(rgb(a.aurora)))
            .unwrap_or(tier_col);
        let to_ang = match tier_idx {
            0 => from_ang + wr.bezel_t * 0.15,
            1 => orb_idx
                .and_then(|oi| orb_positions.get(oi).copied())
                .map(|p| (p.1 - g.hub_y).atan2(p.0 - g.cx))
                .unwrap_or(FRAC_PI_2),
            _ => {
                let bi = bar_idx
                    .or_else(|| {
                        orb_idx
                            .and_then(|oi| model.l1_orbs.get(oi))
                            .map(|o| o.l2_bar_idx)
                    })
                    .unwrap_or(L2_BAR_COUNT / 2)
                    .min(l2_bars.len().saturating_sub(1));
                l2_bars
                    .get(bi)
                    .map(|b| (b.top_y - g.hub_y).atan2(b.cx - g.cx))
                    .unwrap_or(FRAC_PI_2)
            }
        };
        let sweep_ang = if tier_idx == 0 {
            to_ang
        } else {
            from_ang + shortest_angle_diff(from_ang, to_ang) * wr.bezel_t
        };
        let sweep_col = mix_hsla(ag_col, tier_col, (wr.bezel_t * 1.25).clamp(0.0, 1.0));
        let ripple_q = if tier_idx == 0 { wr.land_q } else { None };
        (wr.bezel_env > 0.01 || wr.hub_closure > 0.01 || ripple_q.is_some()).then_some(
            HubPrismBezel {
                sweep_ang,
                span: wr.bezel_span,
                alpha: wr.bezel_env * 0.90,
                color: sweep_col,
                closure: wr.hub_closure,
                ripple_q,
                ripple_color: tier_col,
            },
        )
    };

    if let Some(b) = burst {
        if b.is_write {
            return resolve_write_bezel(b.agent_idx, b.tier_idx, b.orb_idx, b.bar_idx, b.progress);
        }
    } else if animate_live {
        if let Some(sig) = model.signals.iter().find(|s| s.is_write) {
            return resolve_write_bezel(sig.agent_idx, sig.tier_idx, Some(sig.orb_idx), None, t);
        }
    }

    // Subtle directional bezel echo when hovering an Agent or L1 droplet
    match model.hovered {
        Some(RouteCanvasTarget::Agent(ai)) => {
            let ag = model.agents.get(ai)?;
            let pt = g.agent_pos(ai, 1.0);
            let col = Hsla::from(rgb(ag.aurora));
            Some(HubPrismBezel {
                sweep_ang: (pt.1 - g.hub_y).atan2(pt.0 - g.cx),
                span: 0.46,
                alpha: 0.44,
                color: col,
                closure: 0.0,
                ripple_q: None,
                ripple_color: col,
            })
        }
        Some(RouteCanvasTarget::Orb(oi)) => {
            let orb = model.l1_orbs.get(oi)?;
            let pt = orb_positions.get(oi).copied()?;
            let col = Hsla::from(rgb(orb.color));
            Some(HubPrismBezel {
                sweep_ang: (pt.1 - g.hub_y).atan2(pt.0 - g.cx),
                span: 0.46,
                alpha: 0.44,
                color: col,
                closure: 0.0,
                ripple_q: None,
                ripple_color: col,
            })
        }
        _ => None,
    }
}

/// Floating frosted semantic micro-toast rendered during Beat 3 (`0.38..0.99`) of write bursts.
fn build_write_toast(
    model: &FlowModel,
    layout: StageLayout,
    b: PulseBurstRender,
) -> Option<AnyElement> {
    let wr = eval_write_resonance(b.tier_idx, b.progress);
    let q = wr.land_q?;
    if q <= 0.01 || q >= 0.96 {
        return None;
    }
    let alpha = ((q / 0.88).min(1.0) * PI).sin().clamp(0.0, 1.0);
    if alpha <= 0.04 {
        return None;
    }
    let rise = ease_out_cubic((q * 1.15).min(1.0)) * 16.0;
    let dark = is_dark_mode();
    let p = pal();
    let tier_hsla = Hsla::from(rgb(tier_write_color(b.tier_idx, dark)));
    let text_col = if dark {
        Hsla {
            l: (tier_hsla.l + 0.16).min(0.92),
            a: alpha,
            ..tier_hsla
        }
    } else {
        Hsla {
            a: alpha,
            ..tier_hsla
        }
    };
    let (label, nx, base_y): (String, f32, f32) = match b.tier_idx {
        0 => (
            t!("route.write_toast_l0", count = b.items_count).into_owned(),
            0.5,
            layout.hub_y - layout.coin_size * 0.56 - 24.0,
        ),
        1 => {
            let orb = b.orb_idx.and_then(|oi| model.l1_orbs.get(oi))?;
            let kind_short = l1_kind_short_label(&orb.kind_key);
            (
                t!(
                    "route.write_toast_l1",
                    count = b.items_count,
                    kind = kind_short
                )
                .into_owned(),
                orb.nx,
                layout.l1_y + orb.dy - orb.radius - 26.0,
            )
        }
        _ => {
            let bi = b
                .bar_idx
                .or_else(|| {
                    b.orb_idx
                        .and_then(|oi| model.l1_orbs.get(oi))
                        .map(|o| o.l2_bar_idx)
                })
                .unwrap_or(L2_BAR_COUNT / 2)
                .min(L2_BAR_COUNT - 1);
            let frac = 0.04 + 0.92 * ((bi as f32 + 0.5) / L2_BAR_COUNT as f32);
            (
                t!("route.write_toast_l2", count = b.items_count).into_owned(),
                frac,
                layout.hub_y * 2.0 - 18.0,
            )
        }
    };

    let top_y = (base_y - rise).max(12.0);
    let container_w = 104.0;
    Some(
        div()
            .absolute()
            .left(relative(nx))
            .ml(px(-container_w * 0.5))
            .top(px(top_y))
            .w(px(container_w))
            .flex()
            .justify_center()
            .child(
                div()
                    .h(px(20.))
                    .px(px(SPACE_2))
                    .rounded_full()
                    .bg(Hsla {
                        a: if dark { 0.90 * alpha } else { 0.92 * alpha },
                        ..Hsla::from(rgb(p.bg_card))
                    })
                    .border_1()
                    .border_color(Hsla {
                        a: 0.52 * alpha,
                        ..tier_hsla
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family(MONO_FONT)
                    .text_size(px(FONT_MONO_META))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(text_col)
                    .whitespace_nowrap()
                    .child(label),
            )
            .into_any_element(),
    )
}

// ---------------------------------------------------------------------------
// Layer 2: 3D Extruded M Core + Click-Triggered Pulse Burst
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn paint_core_and_burst_scene(
    bounds: Bounds<Pixels>,
    model: &FlowModel,
    layout: StageLayout,
    coin_pose: CoinPose,
    burst: Option<PulseBurstRender>,
    phase: f32,
    animate_live: bool,
    window: &mut Window,
) {
    let g = StageGeom::from_bounds(bounds, layout);
    let dark = is_dark_mode();
    let t = phase.clamp(0.0, 1.0);
    let orb_positions: Vec<(f32, f32)> = model
        .l1_orbs
        .iter()
        .map(|o| g.droplet_pos(o, t, animate_live))
        .collect();
    let need_bars = burst.is_some_and(|b| b.is_write || b.from_l2)
        || model
            .signals
            .iter()
            .any(|s| s.is_write && s.tier_idx == 2);
    let l2_bars = if need_bars {
        compute_l2_bars(
            &g,
            model,
            t,
            animate_live,
            dark,
            &[0.0; L2_BAR_COUNT],
            &[0.0; L2_BAR_COUNT],
        )
    } else {
        Vec::new()
    };

    if let Some(b) = burst {
        if b.is_write {
            let wr = eval_write_resonance(b.tier_idx, b.progress);
            let tier_col = Hsla::from(rgb(tier_write_color(b.tier_idx, dark)));
            // Beat 2 whisper caustic wash under M Core
            if wr.wash_in_alpha > 0.003 {
                if let Some(ai) = b.agent_idx {
                    let ag_pt = g.agent_pos(ai, 1.0);
                    let ag_col = model
                        .agents
                        .get(ai)
                        .map(|a| Hsla::from(rgb(a.aurora)))
                        .unwrap_or(tier_col);
                    paint_caustic_wash(
                        window,
                        ag_pt.0,
                        ag_pt.1 + 18.0,
                        g.cx,
                        g.hub_y,
                        ag_col,
                        wr.wash_in_alpha,
                        58.0,
                    );
                }
            }
            if wr.wash_out_alpha > 0.003 && b.tier_idx >= 1 {
                let dest = match b.tier_idx {
                    1 => b.orb_idx.and_then(|oi| orb_positions.get(oi).copied()),
                    _ => {
                        let bi = b
                            .bar_idx
                            .or_else(|| {
                                b.orb_idx
                                    .and_then(|oi| model.l1_orbs.get(oi))
                                    .map(|o| o.l2_bar_idx)
                            })
                            .unwrap_or(L2_BAR_COUNT / 2)
                            .min(l2_bars.len().saturating_sub(1));
                        l2_bars.get(bi).map(|bar| (bar.cx, bar.top_y))
                    }
                };
                if let Some(d_pt) = dest {
                    paint_caustic_wash(
                        window,
                        g.cx,
                        g.hub_y,
                        d_pt.0,
                        d_pt.1,
                        tier_col,
                        wr.wash_out_alpha,
                        66.0,
                    );
                }
            }
            // Beat 1 expanding acoustic glass rings around source Agent
            if let (Some(ai), Some(rq)) = (b.agent_idx, wr.ag_ripple_q) {
                let ag_pt = g.agent_pos(ai, 1.0);
                paint_agent_acoustic_rings(
                    window,
                    ag_pt.0,
                    ag_pt.1,
                    layout.medallion_size * 0.5 + 4.0,
                    rq,
                    tier_col,
                );
            }
            // Beat 3 target-tier landing rings & subtle wave glint
            match b.tier_idx {
                1 => {
                    if let (Some(oi), Some(rq)) = (b.orb_idx, wr.land_q) {
                        if let (Some(&opt), Some(orb)) = (orb_positions.get(oi), model.l1_orbs.get(oi)) {
                            for (mul, a) in [(2.05, 0.045), (1.38, 0.070)] {
                                paint_disc(
                                    window,
                                    opt.0,
                                    opt.1 + 4.0,
                                    orb.radius * mul,
                                    Hsla {
                                        a: a * wr.orb_sat_boost * if dark { 1.35 } else { 1.0 },
                                        ..tier_col
                                    },
                                );
                            }
                            paint_l1_water_rings(window, opt.0, opt.1, orb.radius, rq, tier_col);
                        }
                    }
                }
                2 => {
                    if wr.l2_wave_env > 0.02 && !l2_bars.is_empty() {
                        let bi = b
                            .bar_idx
                            .or_else(|| {
                                b.orb_idx
                                    .and_then(|oi| model.l1_orbs.get(oi))
                                    .map(|o| o.l2_bar_idx)
                            })
                            .unwrap_or(L2_BAR_COUNT / 2)
                            .min(l2_bars.len().saturating_sub(1));
                        for (i, bar) in l2_bars.iter().enumerate() {
                            let wv = l2_write_bar_wave(i, bi, wr.l2_wave_q, wr.l2_wave_env);
                            if wv > 0.10 {
                                let lift = wv * 11.0;
                                let top_y = bar.top_y - lift;
                                window.paint_quad(
                                    fill(
                                        Bounds::new(
                                            point(px(bar.cx - bar.bar_w * 0.5), px(top_y)),
                                            size(px(bar.bar_w), px(bar.bar_h + lift)),
                                        ),
                                        Hsla {
                                            a: (0.28 + wv * 0.52).min(0.86),
                                            ..tier_col
                                        },
                                    )
                                    .corner_radii(Corners {
                                        top_left: px(3.5),
                                        top_right: px(3.5),
                                        bottom_right: px(0.0),
                                        bottom_left: px(0.0),
                                    }),
                                );
                                if wv > 0.28 {
                                    paint_disc(
                                        window,
                                        bar.cx,
                                        top_y + 1.4,
                                        (bar.bar_w * 0.34).clamp(1.2, 2.2),
                                        Hsla {
                                            h: tier_col.h,
                                            s: tier_col.s * 0.45,
                                            l: if dark { 0.90 } else { 0.97 },
                                            a: 0.85 * wv,
                                        },
                                    );
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        } else {
            paint_recall_aurora_beam(
                window,
                &g,
                &orb_positions,
                &l2_bars,
                model,
                b.agent_idx,
                b.orb_idx,
                b.from_l2,
                b.progress,
                b.progress,
                b.color,
                dark,
            );
        }
    }

    let bezel = compute_hub_prism_bezel(&g, model, &orb_positions, &l2_bars, burst, t, animate_live, dark);
    paint_3d_m_core(&g, model, coin_pose, bezel, t, animate_live, dark, window);
}

#[allow(clippy::too_many_arguments)]
fn paint_3d_m_core(
    g: &StageGeom,
    model: &FlowModel,
    pose: CoinPose,
    bezel: Option<HubPrismBezel>,
    t: f32,
    animate_live: bool,
    dark: bool,
    window: &mut Window,
) {
    let p = pal();
    let hub_boost = matches!(model.inspect, Some(RouteCanvasTarget::Hub));
    let indigo = Hsla::from(rgb(p.indigo));
    let breath = if animate_live {
        (t * TAU).sin() * 0.5 + 0.5
    } else {
        0.4
    };

    let r_out = g.layout.ring_r_outer;
    let r_prism = r_out + 7.5;
    let base_ring_col = Hsla::from(rgb(if dark { p.border_strong } else { 0x94a3b8 }));

    // 0. Faint outer prism bezel track + directional sweeping refraction crescent
    stroke_ellipse_arc(
        window,
        g.cx,
        g.hub_y,
        r_prism,
        r_prism,
        0.0,
        TAU,
        56,
        1.0,
        Hsla {
            a: if dark { 0.16 } else { 0.14 },
            ..base_ring_col
        },
    );
    if let Some(bz) = bezel {
        if bz.alpha > 0.02 {
            stroke_ellipse_arc(
                window,
                g.cx,
                g.hub_y,
                r_prism,
                r_prism,
                bz.sweep_ang - bz.span,
                bz.sweep_ang + bz.span,
                20,
                4.2,
                Hsla {
                    a: bz.alpha * 0.22,
                    ..bz.color
                },
            );
            let core_col = if dark {
                Hsla {
                    l: (bz.color.l + 0.16).min(0.92),
                    a: bz.alpha * 0.86,
                    ..bz.color
                }
            } else {
                Hsla {
                    a: bz.alpha * 0.86,
                    ..bz.color
                }
            };
            stroke_ellipse_arc(
                window,
                g.cx,
                g.hub_y,
                r_prism,
                r_prism,
                bz.sweep_ang - bz.span * 0.76,
                bz.sweep_ang + bz.span * 0.76,
                20,
                1.45,
                core_col,
            );
        }
    }

    // 1. Outer slow dashed ring (36 dashes batched into 1 stroke when unboosted)
    let dash_count = 36usize;
    let spin_off = if animate_live {
        t * (TAU / dash_count as f32)
    } else {
        0.0
    };
    let dash_col = Hsla {
        a: if dark { 0.28 } else { 0.24 },
        ..base_ring_col
    };
    let active_bz = bezel.filter(|b| b.alpha > 0.02);
    let mut base_dash_pb = PathBuilder::stroke(px(1.0));
    let mut has_base_dash = false;
    for i in 0..dash_count {
        let a0 = (i as f32 / dash_count as f32) * TAU + spin_off;
        let a1 = a0 + (TAU / dash_count as f32) * 0.44;
        let a_mid = (a0 + a1) * 0.5;
        if let Some(bz) = active_bz {
            let d = shortest_angle_diff(a_mid, bz.sweep_ang).abs();
            let range = bz.span * 1.15;
            if d < range {
                let boost = (1.0 - d / range).powf(1.6) * bz.alpha * 0.76;
                let col = Hsla {
                    a: (dash_col.a + boost * 0.72).min(0.96),
                    ..bz.color
                };
                stroke_ellipse_arc(
                    window,
                    g.cx,
                    g.hub_y,
                    r_out,
                    r_out,
                    a0,
                    a1,
                    3,
                    1.0 + boost * 1.0,
                    col,
                );
                continue;
            }
        }
        for s in 0..=3 {
            let ang = a0 + (a1 - a0) * (s as f32 / 3.0);
            let pt = point(px(g.cx + ang.cos() * r_out), px(g.hub_y + ang.sin() * r_out));
            if s == 0 {
                base_dash_pb.move_to(pt);
            } else {
                base_dash_pb.line_to(pt);
            }
        }
        has_base_dash = true;
    }
    if has_base_dash {
        if let Ok(path) = base_dash_pb.build() {
            window.paint_path(path, dash_col);
        }
    }

    // 2. Inner breathing ring (closes into full 360° halo on L0 write arrival)
    let bz_closure = bezel.map(|b| b.closure).unwrap_or(0.0);
    let r_in = g.layout.ring_r_inner * (0.97 + 0.06 * breath);
    let inner_col = if bz_closure > 0.02 {
        Hsla {
            a: 0.24 + bz_closure * 0.56,
            ..bezel.map(|b| b.ripple_color).unwrap_or(indigo)
        }
    } else {
        Hsla {
            a: if hub_boost { 0.48 } else { 0.16 + 0.14 * breath },
            ..indigo
        }
    };
    stroke_ellipse_arc(
        window,
        g.cx,
        g.hub_y,
        r_in,
        r_in,
        0.0,
        TAU,
        44,
        if hub_boost || bz_closure > 0.02 { 1.5 } else { 1.1 },
        inner_col,
    );

    // Dual staggered harmonic glass ripples for L0 write arrival
    if let Some(bz) = bezel {
        if let Some(rq) = bz.ripple_q {
            if rq > 0.01 && rq < 0.99 {
                let rr1 = g.layout.coin_size * 0.56 + rq * g.layout.coin_size * 0.92;
                stroke_ellipse_arc(
                    window,
                    g.cx,
                    g.hub_y,
                    rr1,
                    rr1,
                    0.0,
                    TAU,
                    48,
                    1.25,
                    Hsla {
                        a: (1.0 - rq).powf(1.75) * 0.56,
                        ..bz.ripple_color
                    },
                );
                if rq > 0.17 {
                    let q2 = (rq - 0.17) / 0.83;
                    let rr2 = g.layout.coin_size * 0.56 + q2 * g.layout.coin_size * 0.74;
                    stroke_ellipse_arc(
                        window,
                        g.cx,
                        g.hub_y,
                        rr2,
                        rr2,
                        0.0,
                        TAU,
                        44,
                        0.95,
                        Hsla {
                            a: (1.0 - q2).powf(1.9) * 0.34,
                            ..bz.ripple_color
                        },
                    );
                }
            }
        }
    }

    // 3. Subtle recessed glass halo disc + machined hairline ring (keeps coin rim razor-sharp)
    let halo_r = g.layout.coin_size * 0.70;
    let halo_base = Hsla::from(rgb(if dark { p.bg_card } else { 0xffffff }));
    for (mul, a) in [(1.12, 0.06), (1.0, 0.14), (0.86, 0.20)] {
        paint_disc(
            window,
            g.cx,
            g.hub_y,
            halo_r * mul,
            Hsla {
                a: a * if dark { 0.34 } else { 1.0 },
                ..halo_base
            },
        );
    }
    stroke_ellipse_arc(
        window,
        g.cx,
        g.hub_y,
        halo_r,
        halo_r,
        0.0,
        TAU,
        48,
        1.0,
        Hsla {
            a: if dark { 0.34 } else { 0.30 },
            ..Hsla::from(rgb(if dark { 0x475569 } else { 0x94a3b8 }))
        },
    );

    // 4. Shockwave ring (flip 0..1400ms OR live signal hub ripple)
    let sw_opt = pose.shockwave.or_else(|| {
        if !model.signals.is_empty() && animate_live {
            hub_ripple_progress(t)
        } else {
            None
        }
    });
    if let Some(sw) = sw_opt {
        let e = ease_out_cubic(sw);
        let sw_r = g.layout.coin_size * (0.56 + e * 1.42);
        let sw_a = (1.0 - sw).powi(2) * 0.56;
        stroke_ellipse_arc(
            window,
            g.cx,
            g.hub_y,
            sw_r,
            sw_r,
            0.0,
            TAU,
            48,
            2.0 - sw * 1.3,
            Hsla { a: sw_a, ..indigo },
        );
    }

    // 5. Offset soft ground contact shadow matching the -11.5° studio tilt
    let lift = (pose.scale - 1.0).max(0.0);
    let sh_x = g.cx + 3.0;
    let sh_y = g.hub_y + g.layout.coin_size * 0.62;
    let sh_rx = g.layout.coin_size * (0.48 + lift * 0.9);
    let sh_ry = 7.5 + lift * 12.0;
    let sh_col = Hsla::from(rgb(if dark { 0x000000 } else { 0x0f172a }));
    let sh_steps: [(f32, f32); 3] = if dark {
        [(1.35, 0.06), (1.0, 0.12), (0.68, 0.16)]
    } else {
        [(1.35, 0.03), (1.0, 0.055), (0.68, 0.08)]
    };
    for (m, a) in sh_steps {
        fill_ellipse(
            window,
            sh_x,
            sh_y,
            sh_rx * m,
            sh_ry * m,
            Hsla {
                a: a * (1.0 - lift * 2.1).max(0.35),
                ..sh_col
            },
        );
    }

    // 6. Brushed metallic Z-depth slices (17.2px thickness; 3 slices when flat & stationary).
    let half = g.layout.coin_size * 0.5;
    let corner_r = g.layout.coin_size * 0.27;
    let local_outline = rounded_square_local_pts(half, corner_r);
    let half_thick = 8.6_f32;
    let slice_indices: &[usize] =
        if pose.shockwave.is_none() && pose.glint_alpha <= 0.02 && pose.front_nz.abs() > 0.992 {
            &[0, 5, 11]
        } else {
            &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]
        };
    let mut slices: Vec<(f32, f32, usize)> = slice_indices
        .iter()
        .map(|&i| {
            let z = -half_thick + (i as f32 / 11.0) * (half_thick * 2.0);
            let (_, _, z2) = project_3d(
                g.cx,
                g.hub_y,
                0.0,
                0.0,
                z,
                pose.rot_x_rad,
                pose.rot_y_rad,
                pose.scale,
            );
            (z2, z, i)
        })
        .collect();
    slices.sort_by(|a, b| a.0.total_cmp(&b.0));

    let slice_edge = Hsla::from(rgb(if dark { 0x64748b } else { 0x475569 }));
    for &(_, z, idx) in &slices {
        let pts: Vec<(f32, f32)> = local_outline
            .iter()
            .map(|&(lx, ly)| {
                let (px_, py_, _) = project_3d(
                    g.cx,
                    g.hub_y,
                    lx,
                    ly,
                    z,
                    pose.rot_x_rad,
                    pose.rot_y_rad,
                    pose.scale,
                );
                (px_, py_)
            })
            .collect();
        let depth_u = idx as f32 / 11.0;
        let brushed = (depth_u * PI).sin();
        let lum = if dark {
            0.20 + depth_u * 0.16 + brushed * 0.12
        } else {
            0.46 + depth_u * 0.24 + brushed * 0.14
        };
        let body = Hsla {
            h: 0.59,
            s: 0.16,
            l: lum.min(0.86),
            a: 0.99,
        };
        fill_poly(window, &pts, body);
        stroke_poly_closed(
            window,
            &pts,
            0.9,
            Hsla {
                a: if dark { 0.58 } else { 0.52 },
                ..slice_edge
            },
        );
    }

    // 7. Front or Back visible face
    if pose.front_nz >= 0.0 {
        let z = half_thick + 0.7;
        let face_pts: Vec<(f32, f32)> = local_outline
            .iter()
            .map(|&(lx, ly)| {
                let (x, y, _) = project_3d(
                    g.cx,
                    g.hub_y,
                    lx,
                    ly,
                    z,
                    pose.rot_x_rad,
                    pose.rot_y_rad,
                    pose.scale,
                );
                (x, y)
            })
            .collect();
        let face_bg = if dark {
            Hsla::from(rgb(0xeef2f7))
        } else {
            Hsla::from(rgb(0xffffff))
        };
        fill_poly(window, &face_pts, face_bg);

        // Crisp machined slate-silver outer rim so the edge pops cleanly against the halo.
        stroke_poly_closed(
            window,
            &face_pts,
            1.6,
            Hsla {
                a: if dark { 0.78 } else { 0.62 },
                ..Hsla::from(rgb(if dark { 0x94a3b8 } else { 0x64748b }))
            },
        );

        // Subtle inset white specular lip for genuine milled-porcelain edge definition.
        let inner_outline = rounded_square_local_pts(half - 1.8, (corner_r - 1.2).max(2.0));
        let inner_pts: Vec<(f32, f32)> = inner_outline
            .iter()
            .map(|&(lx, ly)| {
                let (x, y, _) = project_3d(
                    g.cx,
                    g.hub_y,
                    lx,
                    ly,
                    z + 0.15,
                    pose.rot_x_rad,
                    pose.rot_y_rad,
                    pose.scale,
                );
                (x, y)
            })
            .collect();
        stroke_poly_closed(
            window,
            &inner_pts,
            1.0,
            Hsla {
                a: 0.90,
                ..Hsla::from(rgb(0xffffff))
            },
        );

        // Project the 4 iconic Memory Recall M-mark polygons in 3D space
        let m_span = g.layout.coin_size * 0.72;
        let proj_m = |nx: f32, ny: f32| -> (f32, f32) {
            let lx = (nx - 0.5) * m_span;
            let ly = (ny - 0.5) * m_span;
            let (x, y, _) = project_3d(
                g.cx,
                g.hub_y,
                lx,
                ly,
                z + 0.5,
                pose.rot_x_rad,
                pose.rot_y_rad,
                pose.scale,
            );
            (x, y)
        };
        let stem = [
            proj_m(0.18, 0.26),
            proj_m(0.35, 0.43),
            proj_m(0.35, 0.78),
            proj_m(0.18, 0.78),
        ];
        fill_poly(window, &stem, Hsla::from(rgb(0x0f172a)));
        let crown = [
            proj_m(0.18, 0.26),
            proj_m(0.28, 0.16),
            proj_m(0.60, 0.46),
            proj_m(0.47, 0.60),
            proj_m(0.18, 0.34),
        ];
        fill_poly(window, &crown, Hsla::from(rgb(0x334155)));
        let wing = [
            proj_m(0.41, 0.54),
            proj_m(0.74, 0.20),
            proj_m(0.84, 0.28),
            proj_m(0.55, 0.67),
        ];
        fill_poly(window, &wing, Hsla::from(rgb(0x2b6cb0)));
        let chev = [
            proj_m(0.61, 0.78),
            proj_m(0.82, 0.50),
            proj_m(0.82, 0.78),
        ];
        fill_poly(window, &chev, Hsla::from(rgb(0x0ea5e9)));

        // Flip glint band
        if pose.glint_alpha > 0.02 {
            let gx = pose.glint_offset * half * 1.4;
            let glint = [
                (gx - half * 0.25, -half * 0.92),
                (gx + half * 0.15, -half * 0.92),
                (gx - half * 0.10, half * 0.92),
                (gx - half * 0.50, half * 0.92),
            ]
            .map(|(lx, ly)| {
                let (x, y, _) = project_3d(
                    g.cx,
                    g.hub_y,
                    lx,
                    ly,
                    z + 0.8,
                    pose.rot_x_rad,
                    pose.rot_y_rad,
                    pose.scale,
                );
                (x, y)
            });
            fill_poly(
                window,
                &glint,
                Hsla {
                    a: pose.glint_alpha * 0.55,
                    ..Hsla::from(rgb(0xffffff))
                },
            );
        }
    } else {
        // Dark-slate L0 HOT telemetry back face
        let z = -(half_thick + 0.7);
        let face_pts: Vec<(f32, f32)> = local_outline
            .iter()
            .map(|&(lx, ly)| {
                let (x, y, _) = project_3d(
                    g.cx,
                    g.hub_y,
                    lx,
                    ly,
                    z,
                    pose.rot_x_rad,
                    pose.rot_y_rad,
                    pose.scale,
                );
                (x, y)
            })
            .collect();
        fill_poly(window, &face_pts, Hsla::from(rgb(0x141e2e)));
        stroke_poly_closed(
            window,
            &face_pts,
            1.6,
            Hsla {
                a: 0.62,
                ..Hsla::from(rgb(0x94a3b8))
            },
        );

        let r_dial_out = half * 0.84;
        for i in 0..24 {
            let a0 = (i as f32 / 24.0) * TAU;
            let a1 = a0 + (TAU / 24.0) * 0.48;
            let mut seg = Vec::with_capacity(3);
            for s in 0..=2 {
                let a = a0 + (a1 - a0) * (s as f32 / 2.0);
                let (x, y, _) = project_3d(
                    g.cx,
                    g.hub_y,
                    a.cos() * r_dial_out,
                    a.sin() * r_dial_out,
                    z - 0.5,
                    pose.rot_x_rad,
                    pose.rot_y_rad,
                    pose.scale,
                );
                seg.push((x, y));
            }
            stroke_open_polyline(
                window,
                &seg,
                1.0,
                Hsla {
                    a: 0.30,
                    ..Hsla::from(rgb(0x94a3b8))
                },
            );
        }

        let r_dial_in = half * 0.68;
        let mut inner = Vec::with_capacity(28);
        for i in 0..28 {
            let a = (i as f32 / 28.0) * TAU;
            let (x, y, _) = project_3d(
                g.cx,
                g.hub_y,
                a.cos() * r_dial_in,
                a.sin() * r_dial_in,
                z - 0.6,
                pose.rot_x_rad,
                pose.rot_y_rad,
                pose.scale,
            );
            inner.push((x, y));
        }
        stroke_poly_closed(
            window,
            &inner,
            1.1,
            Hsla {
                a: 0.42,
                ..Hsla::from(rgb(0x38bdf8))
            },
        );

        let mut wave_pts = Vec::with_capacity(17);
        let w_half = half * 0.36;
        let w_y_base = half * 0.50;
        for i in 0..=16 {
            let u = i as f32 / 16.0;
            let lx = -w_half + u * w_half * 2.0;
            let ly = w_y_base + (u * TAU * 2.0 + t * TAU * 2.0).sin() * 2.0;
            let (x, y, _) = project_3d(
                g.cx,
                g.hub_y,
                lx,
                ly,
                z - 0.7,
                pose.rot_x_rad,
                pose.rot_y_rad,
                pose.scale,
            );
            wave_pts.push((x, y));
        }
        stroke_open_polyline(window, &wave_pts, 1.5, Hsla::from(rgb(0x22d3ee)));
    }
}

// ---------------------------------------------------------------------------
// 24h Hit Timeline Scrubber & Clickable Recent-Flow Ticker
// ---------------------------------------------------------------------------

fn render_24h_scrubber(
    hourly: &[HourlyCacheBucket],
    scrub_bucket: Option<(usize, &HourlyCacheBucket)>,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let total_24h_reads: i64 = hourly.iter().map(|b| b.read_calls).sum();
    let total_24h_writes: i64 = hourly.iter().map(|b| b.writes).sum();
    let max_activity = hourly
        .iter()
        .map(|b| b.read_calls + b.writes)
        .max()
        .unwrap_or(0)
        .max(1);

    let summary_text = if let Some((_, b)) = scrub_bucket {
        if b.read_calls == 0 && b.writes == 0 {
            t!("route.timeline_bucket_empty", hour = b.hour_label.as_str()).into_owned()
        } else {
            let ag = if b.top_agent.is_empty() {
                String::new()
            } else {
                t!(
                    "route.timeline_bucket_agent",
                    agent = agent_short_name(&b.top_agent)
                )
                .into_owned()
            };
            t!(
                "route.timeline_bucket_summary",
                hour = b.hour_label.as_str(),
                reads = b.read_calls,
                hits = b.hits,
                writes = b.writes,
                agent = ag.as_str()
            )
            .into_owned()
        }
    } else {
        t!(
            "route.timeline_summary_all",
            reads = total_24h_reads,
            writes = total_24h_writes
        )
        .into_owned()
    };

    let mut bars = h_flex().w_full().h(px(34.)).items_end().gap(px(SPACE_1));
    for (idx, b) in hourly.iter().enumerate() {
        let activity = b.read_calls + b.writes;
        let is_active = scrub_bucket.map(|(si, _)| si == idx).unwrap_or(false);
        let bar_h = if activity <= 0 {
            3.0
        } else {
            6.0 + ((activity as f32 / max_activity as f32) * 24.0).round()
        };
        let bar_col = if activity <= 0 {
            pal().border
        } else if b.read_calls == 0 && b.writes > 0 {
            pal().ochre
        } else {
            match b.top_tier.as_str() {
                "l0" => pal().indigo,
                "l1" => pal().teal,
                _ => pal().ochre,
            }
        };

        bars = bars.child(
            div()
                .id(SharedString::from(format!("rc-hr-{idx}")))
                .flex_1()
                .min_w_0()
                .h_full()
                .py(px(SPACE_1))
                .rounded(px(4.))
                .bg(if is_active {
                    rgb(pal().indigo_wash).into()
                } else {
                    gpui::transparent_black()
                })
                .border_1()
                .border_color(if is_active {
                    rgb(pal().indigo_border).into()
                } else {
                    gpui::transparent_black()
                })
                .flex()
                .items_end()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(rgb(pal().bg_hover)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let next = if this.route_scrub_hour == Some(idx) {
                        None
                    } else {
                        Some(idx)
                    };
                    this.set_route_scrub_hour(next, cx);
                }))
                .child(
                    div()
                        .w_full()
                        .h(px(bar_h))
                        .rounded(px(2.))
                        .bg(rgb(bar_col)),
                ),
        );
    }

    let axis = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .font_family(MONO_FONT)
        .text_size(px(FONT_MONO_META))
        .text_color(rgb(pal().ink_muted))
        .child("-24h")
        .child("-18h")
        .child("-12h")
        .child("-6h")
        .child(t!("route.timeline_now").into_owned());

    v_flex()
        .w_full()
        .gap(px(SPACE_2))
        .pt(px(SPACE_3))
        .border_t_1()
        .border_color(rgb(pal().border_soft))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(SPACE_2))
                .flex_wrap()
                .child(
                    h_flex()
                        .items_center()
                        .gap(px(SPACE_2))
                        .child(
                            div()
                                .text_size(px(FONT_CAPTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(pal().ink_2))
                                .child(t!("route.timeline_title").into_owned()),
                        )
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(FONT_MONO_META))
                                .text_color(rgb(if scrub_bucket.is_some() {
                                    pal().indigo_active
                                } else {
                                    pal().ink_muted
                                }))
                                .child(summary_text),
                        ),
                )
                .when(scrub_bucket.is_some(), |el| {
                    el.child(action_btn(
                        "rc-back-live-bar",
                        t!("route.back_live").into_owned(),
                        BtnKind::Ghost,
                        None,
                        true,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.set_route_scrub_hour(None, cx);
                        }),
                    ))
                }),
        )
        .child(bars)
        .child(axis)
}

fn render_recent_ticker(
    filtered_events: &[&CacheEventRecord],
    active_ev: Option<&CacheEventRecord>,
    scrub_bucket: Option<(usize, &HourlyCacheBucket)>,
    cx: &mut Context<MemoryRecallApp>,
) -> impl IntoElement {
    let hop_items: Vec<CacheEventRecord> = filtered_events
        .iter()
        .take(4)
        .map(|e| (*e).clone())
        .collect();
    let active_id = active_ev.map(|e| e.id);

    let mut ticker = h_flex()
        .w_full()
        .pt(px(SPACE_3))
        .border_t_1()
        .border_color(rgb(pal().border_soft))
        .items_center()
        .gap(px(SPACE_2))
        .flex_wrap();

    if hop_items.is_empty() {
        ticker = ticker.child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .child(if let Some((_, b)) = scrub_bucket {
                    t!("route.ticker_empty_bucket", hour = b.hour_label.as_str()).into_owned()
                } else {
                    t!("route.ticker_empty_live").into_owned()
                }),
        );
    } else {
        ticker = ticker.child(
            div()
                .text_size(px(FONT_CAPTION))
                .text_color(rgb(pal().ink_muted))
                .flex_shrink_0()
                .child(if let Some((_, b)) = scrub_bucket {
                    t!("route.ticker_label_bucket", hour = b.hour_label.as_str()).into_owned()
                } else {
                    t!("route.ticker_label_recent").into_owned()
                }),
        );
        let in_scrub = scrub_bucket.is_some();
        for ev in hop_items {
            let selected = active_id == Some(ev.id);
            let is_w = ev.operation == "write" || ev.operation == "sync";
            let arrow = if is_w { "→" } else { "←" };
            let label = format!(
                "{} {} {} {} · {}",
                agent_short_name(&ev.agent),
                arrow,
                cache_tier_label(&ev.tier),
                cache_channel_label(&ev.channel),
                short_hhmm(&ev.created_at)
            );
            let eid = ev.id;
            ticker = ticker.child(
                div()
                    .id(SharedString::from(format!("rc-hop-{eid}")))
                    .h(px(24.))
                    .px(px(SPACE_2))
                    .rounded_full()
                    .bg(rgb(if selected {
                        pal().indigo_soft
                    } else {
                        pal().bg_well
                    }))
                    .border_1()
                    .border_color(rgb(if selected {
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
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !in_scrub && this.route_focus_event_id == Some(eid) {
                            this.route_focus_event_id = None;
                            this.route_live_event_pulse = None;
                        } else {
                            this.route_focus_event_id = Some(eid);
                            this.route_live_event_pulse = Some((eid, std::time::Instant::now()));
                            this.route_replay_enabled = true;
                        }
                        cx.notify();
                    }))
                    .child(status_dot(if is_w {
                        pal().indigo
                    } else if ev.hit {
                        pal().ok_dot
                    } else {
                        pal().dot_idle
                    }))
                    .child(
                        div()
                            .font_family(MONO_FONT)
                            .text_size(px(FONT_MONO_META))
                            .text_color(rgb(if selected {
                                pal().indigo_active
                            } else {
                                pal().ink_2
                            }))
                            .whitespace_nowrap()
                            .child(label),
                    ),
            );
        }
    }

    ticker
}

#[cfg(test)]
mod tests {
    use super::{
        build_l1_orbs, compute_coin_pose, compute_l2_bars, eval_condensation_streams,
        eval_write_resonance, format_compact_count, format_int_commas, hub_ripple_progress,
        is_event_live, l2_bar_height, l2_traveling_crest, live_signal_events,
        normalize_agent_id, pick_orbit_seats, project_3d,
        resolve_signal_orb_idx, sample_condensation_slots, shortest_angle_diff, tier_write_color,
        ActiveCondensationSlot, FlowModel, StageGeom, StageLayout, AMBIENT_CONDENSATION_SEED,
        CANVAS_H, L2_BAR_COUNT, LIVE_SIGNAL_WINDOW_SECS,
    };
    use crate::theme::pal;
    use std::f32::consts::PI;
    use gpui_kit::{point, px, size, Bounds};
    use memory_core::{CacheEventRecord, MemoryRecord, NativeMemoryRecord};

    const TEST_AGENTS: [&str; 5] = ["claude", "codex", "antigravity", "opencode", "dsh"];

    fn mk_mem(id: &str, kind: &str, project: &str, updated_at: &str) -> MemoryRecord {
        MemoryRecord {
            id: id.into(),
            scope: "project".into(),
            project: project.into(),
            tier: "l1".into(),
            kind: kind.into(),
            title: format!("{kind}-{id}"),
            summary: format!("summary {id}"),
            body: String::new(),
            status: "active".into(),
            conflict_with_id: None,
            auto_load: false,
            source_session_id: None,
            source_event_id: None,
            source_agent: Some("claude".into()),
            token_estimate: 40,
            created_at: updated_at.into(),
            updated_at: updated_at.into(),
            invalidated_at: None,
            anchors: Vec::new(),
            superseded_by_id: None,
        }
    }

    fn mk_native(
        id: &str,
        kind: &str,
        project: &str,
        adopted_memory_id: Option<&str>,
    ) -> NativeMemoryRecord {
        NativeMemoryRecord {
            id: id.into(),
            source_agent: "codex".into(),
            scope: "project".into(),
            project: project.into(),
            project_path: String::new(),
            kind: kind.into(),
            title: format!("native-{id}"),
            summary: format!("native summary {id}"),
            body: String::new(),
            origin_path: String::new(),
            section_key: String::new(),
            origin_session_id: None,
            file_mtime: 100,
            token_estimate: 25,
            adopted_memory_id: adopted_memory_id.map(str::to_string),
            dismissed: false,
            updated_at: "2026-12-27T10:00:00Z".into(),
        }
    }

    #[test]
    fn stage_geom_orbital_symmetry_and_dock_inward_pull() {
        let layout = StageLayout::new(false);
        let bounds = Bounds::new(point(px(10.0), px(20.0)), size(px(1000.0), px(CANVAS_H)));
        let g = StageGeom::from_bounds(bounds, layout);

        let p0 = g.agent_base_pos(0);
        let p1 = g.agent_base_pos(1);
        let p2 = g.agent_base_pos(2);
        let p3 = g.agent_base_pos(3);
        let p4 = g.agent_base_pos(4);

        assert!((p2.0 - g.cx).abs() < 1e-3);
        assert!((p0.0 + p4.0 - 2.0 * g.cx).abs() < 1e-2);
        assert!((p1.0 + p3.0 - 2.0 * g.cx).abs() < 1e-2);
        assert!((p0.1 - p4.1).abs() < 1e-2);
        assert!((p1.1 - p3.1).abs() < 1e-2);
        assert!(p0.1 > p1.1 && p1.1 > p2.1);

        for i in 0..5 {
            let base = g.agent_pos(i, 0.0);
            let docked = g.agent_pos(i, 1.0);
            assert!(
                (docked.0 - base.0).abs() < 1e-3 && (docked.1 - base.1).abs() < 1e-3,
                "agent {i} drifted off orbital tick center"
            );
            let nx = (base.0 - g.cx) / g.orbit_rx;
            let ny = (base.1 - g.hub_y) / g.orbit_ry;
            assert!(
                (nx * nx + ny * ny - 1.0).abs() < 1e-3,
                "agent {i} not centered on orbital arc ellipse"
            );
        }
    }

    #[test]
    fn l1_orbs_reflect_real_kinds_only_and_handle_empty() {
        let (empty_orbs, empty_kinds) = build_l1_orbs(&[], &[], false, true, &TEST_AGENTS);
        assert!(empty_orbs.is_empty());
        assert!(empty_kinds.is_empty());

        let m1 = mk_mem("1", "decision", "alpha", "2026-12-27T12:00:00Z");
        let m2 = mk_mem("2", "decision", "alpha", "2026-12-27T11:00:00Z");
        let m3 = mk_mem("3", "preference", "beta", "2026-12-27T10:00:00Z");
        let m4 = mk_mem("4", "verify", "gamma", "2026-12-27T09:00:00Z");
        let refs = [&m1, &m2, &m3, &m4];
        let natives = [
            mk_native("n1", "fact", "alpha", None),
            mk_native("n2", "decision", "alpha", Some("1")), // already adopted, must not duplicate
        ];
        let (orbs, top_kinds) = build_l1_orbs(&refs, &natives, false, true, &TEST_AGENTS);
        assert_eq!(orbs.len(), 5, "adopted native memory should not duplicate");
        assert_eq!(top_kinds.len(), 2);
        assert_eq!(top_kinds[0].1, 2);

        for orb in &orbs {
            assert_ne!(orb.kind_key, "pitfall", "must not synthesize pitfall orb");
            assert_ne!(orb.kind_key, "rule", "must not synthesize rule orb");
            assert!(
                (0.20..=0.80).contains(&orb.nx),
                "orb nx {} outside safe center band",
                orb.nx
            );
            assert!(
                (-38.0..=34.0).contains(&orb.dy),
                "orb dy {} outside vertical band",
                orb.dy
            );
            assert!(
                orb.l2_bar_idx >= 8 && orb.l2_bar_idx <= L2_BAR_COUNT - 9,
                "orb l2_bar_idx {} outside safe bar band",
                orb.l2_bar_idx
            );
        }
        assert!(orbs.iter().any(|o| o.kind_key == "fact"));
        assert!(orbs.iter().any(|o| o.kind_key == "preference"));
        assert!(orbs.iter().any(|o| o.kind_key == "verify"));
    }

    #[test]
    fn hub_3d_flip_physics_stages_and_projection_symmetry() {
        // Resting front pose has intentional 3/4 studio tilt so thickness slices show immediately.
        let front = compute_coin_pose(false, None, 0.0, false);
        assert!(front.front_nz > 0.90);
        assert!(front.rot_y_rad.abs() > 0.15);
        assert!(front.rot_x_rad > 0.10);
        assert!((front.scale - 1.0).abs() < 1e-4);

        let back = compute_coin_pose(true, None, 0.0, false);
        assert!(back.front_nz < -0.90);
        assert!((back.scale - 1.0).abs() < 1e-4);

        // Stage 1 compresses slightly with anticipation counter-rotation
        let s1 = compute_coin_pose(true, Some(150.0), 0.0, true);
        assert!(s1.scale < 0.97);
        assert!(s1.rot_y_rad < -0.20);

        // Stage 2 lifts upward during gyroscopic mid-flip
        let s2 = compute_coin_pose(true, Some(720.0), 0.0, true);
        assert!(s2.scale > 1.08);
        assert!(s2.shockwave.is_some());
        assert!(s2.glint_alpha > 0.1);

        // 3D projection symmetry for front-facing plane
        let (lx, ly, lz) = project_3d(500.0, 200.0, -30.0, 12.0, 7.0, 0.0, 0.0, 1.0);
        let (rx, ry, rz) = project_3d(500.0, 200.0, 30.0, 12.0, 7.0, 0.0, 0.0, 1.0);
        assert!(((lx + rx) * 0.5 - 500.0).abs() < 1e-3);
        assert!((ly - ry).abs() < 1e-3);
        assert!((lz - rz).abs() < 1e-3);
    }

    #[test]
    fn resolve_signal_orb_matches_project_and_live_window() {
        let recs: Vec<MemoryRecord> = (0..8)
            .map(|i| {
                let proj = if i == 5 { "ardea" } else { "other" };
                let kind = if i % 2 == 0 { "decision" } else { "rule" };
                mk_mem(&i.to_string(), kind, proj, &format!("2026-12-27T1{i}:00:00Z"))
            })
            .collect();
        let refs: Vec<&MemoryRecord> = recs.iter().collect();
        let (orbs, _) = build_l1_orbs(&refs, &[], false, false, &TEST_AGENTS);
        let ardea_idx = orbs.iter().position(|o| o.project == "ardea").unwrap();
        let ev = CacheEventRecord {
            id: 42,
            tier: "l1".into(),
            channel: "builtin-api".into(),
            agent: "builtin:openai-compatible".into(),
            project: "ardea".into(),
            session_id: "s1".into(),
            session_title: String::new(),
            operation: "write".into(),
            action: "organize:cards".into(),
            hit: true,
            items_returned: 2,
            tokens_served: 0,
            latency_ms: 100,
            detail: String::new(),
            created_at: String::new(),
            created_epoch: 1_000,
        };
        assert_eq!(resolve_signal_orb_idx(&ev, &orbs, None), ardea_idx);

        let now = 2_000;
        assert!(is_event_live(now - LIVE_SIGNAL_WINDOW_SECS, now));
        assert!(is_event_live(now - 60, now));
        assert!(!is_event_live(now - LIVE_SIGNAL_WINDOW_SECS - 1, now));
    }

    #[test]
    fn live_signal_events_keeps_latest_per_agent_inside_window() {
        let mk_ev = |id: i64, agent: &str, epoch: i64| CacheEventRecord {
            id,
            tier: "l1".into(),
            channel: "hook".into(),
            agent: agent.into(),
            project: "proj".into(),
            session_id: "s".into(),
            session_title: String::new(),
            operation: "read".into(),
            action: "recall".into(),
            hit: true,
            items_returned: 1,
            tokens_served: 0,
            latency_ms: 10,
            detail: String::new(),
            created_at: String::new(),
            created_epoch: epoch,
        };
        let now = 10_000;
        let stale = mk_ev(1, "claude", now - LIVE_SIGNAL_WINDOW_SECS - 5);
        let claude_new = mk_ev(2, "claude-code", now - 10);
        let claude_old = mk_ev(3, "claude", now - 40);
        let orca = mk_ev(4, "orca_bot", now - 20);
        let events: Vec<&CacheEventRecord> = vec![&claude_new, &orca, &claude_old, &stale];
        let live = live_signal_events(&events, now);
        let ids: Vec<i64> = live.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![2, 4]);

        let all_stale: Vec<&CacheEventRecord> = vec![&stale];
        assert!(live_signal_events(&all_stale, now).is_empty());
    }

    #[test]
    fn periodic_loop_continuity_zero_seam() {
        let layout = StageLayout::new(false);
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(1024.0), px(CANVAS_H)));
        let g = StageGeom::from_bounds(bounds, layout);
        let m1 = mk_mem("1", "decision", "a", "2026-12-27T12:00:00Z");
        let m2 = mk_mem("2", "verify", "b", "2026-12-27T11:00:00Z");
        let refs = [&m1, &m2];
        let (orbs, _) = build_l1_orbs(&refs, &[], false, true, &TEST_AGENTS);

        for orb in &orbs {
            let p0 = g.droplet_pos(orb, 0.0, true);
            let p1 = g.droplet_pos(orb, 1.0, true);
            assert!(
                (p0.0 - p1.0).abs() < 1e-4 && (p0.1 - p1.1).abs() < 1e-4,
                "droplet wrap discontinuity: {p0:?} vs {p1:?}"
            );
        }

        let c0 = compute_coin_pose(false, None, 0.0, true);
        let c1 = compute_coin_pose(false, None, 1.0, true);
        assert!((c0.rot_y_rad - c1.rot_y_rad).abs() < 1e-5);
        assert!((c0.rot_x_rad - c1.rot_x_rad).abs() < 1e-5);

        for idx in 0..L2_BAR_COUNT {
            let nx = idx as f32 / (L2_BAR_COUNT - 1) as f32;
            let w0 = l2_traveling_crest(nx, 0.0);
            let w1 = l2_traveling_crest(nx, 1.0);
            assert!((w0 - w1).abs() < 1e-5, "crest {idx} wrap discontinuity");
            let h0 = l2_bar_height(idx, layout.l2_max_bar_h, 0.0, true, 0.0, 0.0);
            let h1 = l2_bar_height(idx, layout.l2_max_bar_h, 1.0, true, 0.0, 0.0);
            assert!(
                (h0 - h1).abs() < 1e-4,
                "L2 bar {idx} wrap discontinuity: {h0} vs {h1}"
            );
        }
    }

    #[test]
    fn condensation_slots_are_varied_real_weighted_and_continuous() {
        use std::collections::BTreeSet;

        let layout = StageLayout::new(false);
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(1024.0), px(CANVAS_H)));
        let g = StageGeom::from_bounds(bounds, layout);
        let recs: Vec<MemoryRecord> = (0..8)
            .map(|i| {
                let kind = match i % 4 {
                    0 => "decision",
                    1 => "rule",
                    2 => "preference",
                    _ => "verify",
                };
                let proj = if i == 4 { "hot-proj" } else { "other" };
                mk_mem(&i.to_string(), kind, proj, &format!("2026-12-27T1{i}:00:00Z"))
            })
            .collect();
        let refs: Vec<&MemoryRecord> = recs.iter().collect();
        let (orbs, _) = build_l1_orbs(&refs, &[], false, true, &TEST_AGENTS);

        let dummy_model = FlowModel {
            agents: Vec::new(),
            l0_count: 0,
            l0_tokens: 0,
            l1_top_kinds: Vec::new(),
            l1_total: orbs.len(),
            l1_orbs: orbs.clone(),
            l2_sessions: 0,
            l2_events: 0,
            l2_slices: Vec::new(),
            active_project: "hot-proj".into(),
            signal: None,
            signals: Vec::new(),
            inspect: None,
            hovered: None,
            pinned: None,
            l2_hover_bar: None,
            hub_flipped: false,
        };
        let bars = compute_l2_bars(
            &g,
            &dummy_model,
            0.0,
            true,
            true,
            &[0.0; L2_BAR_COUNT],
            &[0.0; L2_BAR_COUNT],
        );
        let orb_pos: Vec<(f32, f32)> = orbs.iter().map(|o| g.droplet_pos(o, 0.0, true)).collect();

        // 1. Multiple distinct (orb_idx, src_bar_idx) pairs over time (not fixed bar -> fixed orb)
        let mut pairs = BTreeSet::new();
        for secs in [0.0_f32, 5.0, 10.0, 15.0] {
            let slots = sample_condensation_slots(&orbs, "hot-proj", false, secs, 42);
            assert_eq!(slots.len(), 14);
            for s in &slots {
                pairs.insert((s.orb_idx, s.src_bar_idx));
                let bar_x = bars[s.src_bar_idx].cx;
                let dest_x = orb_pos[s.orb_idx].0;
                assert!(
                    (bar_x - dest_x).abs() <= 68.0,
                    "launch bar drifted {:.1}px from orb basin",
                    bar_x - dest_x
                );
            }
            let (drops, _) = eval_condensation_streams(&orbs, &orb_pos, &bars, &slots);
            for d in &drops {
                if d.bridge_w.is_some() {
                    let dest_x = orb_pos[d.orb_idx].0;
                    assert!(
                        (d.bx - dest_x).abs() <= 6.0,
                        "capture bead drifted {:.1}px from host center",
                        d.bx - dest_x
                    );
                }
            }
        }
        assert!(
            pairs.len() >= 18,
            "expected varied (orb, bar) pairings, got {}",
            pairs.len()
        );

        // 2. Real-data weighting favors active-project hero orb over tiny non-matching satellite
        let hero_idx = orbs
            .iter()
            .position(|o| o.project == "hot-proj" && o.micro_label.is_some())
            .unwrap();
        let sat_idx = orbs
            .iter()
            .position(|o| o.project == "other" && o.micro_label.is_none())
            .unwrap();
        let mut hero_hits = 0usize;
        let mut sat_hits = 0usize;
        for step in 0..200 {
            let slots = sample_condensation_slots(&orbs, "hot-proj", false, step as f32 * 4.5, 99);
            for s in &slots {
                if s.orb_idx == hero_idx {
                    hero_hits += 1;
                } else if s.orb_idx == sat_idx {
                    sat_hits += 1;
                }
            }
        }
        assert!(
            hero_hits > sat_hits,
            "expected active-project hero ({hero_hits}) to receive more drops than satellite ({sat_hits})"
        );

        // 3. Exact continuity at generation wrap (zero pop when switching orb/bar)
        let s0 = [ActiveCondensationSlot {
            orb_idx: 0,
            src_bar_idx: orbs[0].l2_bar_idx,
            u: 0.0,
            size_scale: 1.0,
            sway_sign: 1.0,
        }];
        let s_end = [ActiveCondensationSlot {
            orb_idx: 0,
            src_bar_idx: orbs[0].l2_bar_idx,
            u: 0.9999,
            size_scale: 1.0,
            sway_sign: 1.0,
        }];
        let (_, d0) = eval_condensation_streams(&orbs, &orb_pos, &bars, &s0);
        let (_, d_end) = eval_condensation_streams(&orbs, &orb_pos, &bars, &s_end);
        assert!(
            d0[0].swell_r.abs() < 1e-4 && d0[0].wobble_env.abs() < 1e-4 && d0[0].bottom_pull == 0.0
        );
        assert!(
            d_end[0].swell_r < 0.02 && d_end[0].wobble_env < 0.02 && d_end[0].bottom_pull == 0.0
        );
    }

    #[test]
    fn ambient_condensation_seed_is_independent_of_event_totals() {
        let recs: Vec<MemoryRecord> = (0..6)
            .map(|i| mk_mem(&i.to_string(), "decision", "proj-a", &format!("2026-12-27T1{i}:00:00Z")))
            .collect();
        let refs: Vec<&MemoryRecord> = recs.iter().collect();
        let (orbs, _) = build_l1_orbs(&refs, &[], false, true, &TEST_AGENTS);
        let s1 = sample_condensation_slots(&orbs, "proj-a", false, 3.25, AMBIENT_CONDENSATION_SEED);
        let s2 = sample_condensation_slots(&orbs, "proj-a", false, 3.25, AMBIENT_CONDENSATION_SEED);
        assert_eq!(s1.len(), s2.len());
        for (a, b) in s1.iter().zip(s2.iter()) {
            assert_eq!(a.orb_idx, b.orb_idx);
            assert_eq!(a.src_bar_idx, b.src_bar_idx);
            assert!((a.u - b.u).abs() < 1e-6);
        }
        // Volatile seeds derived from changing event counts alter launch bars mid-cycle.
        let volatile_a = sample_condensation_slots(&orbs, "proj-a", false, 3.25, 100 * 31 ^ 6);
        let volatile_b = sample_condensation_slots(&orbs, "proj-a", false, 3.25, 101 * 31 ^ 6);
        assert!(
            volatile_a
                .iter()
                .zip(volatile_b.iter())
                .any(|(a, b)| a.orb_idx != b.orb_idx || a.src_bar_idx != b.src_bar_idx)
        );
    }

    #[test]
    fn write_prism_resonance_zero_seam_and_tier_isolation() {
        for tier in 0..=2 {
            let z0 = eval_write_resonance(tier, 0.0);
            let z1 = eval_write_resonance(tier, 1.0);
            assert_eq!(z0.ag_env, 0.0);
            assert_eq!(z0.bezel_env, 0.0);
            assert!(z0.land_q.is_none());
            assert_eq!(z1.ag_env, 0.0);
            assert_eq!(z1.bezel_env, 0.0);
            assert!(z1.land_q.is_none());

            let mid_land = eval_write_resonance(tier, 0.68);
            match tier {
                0 => {
                    assert!(mid_land.hub_closure > 0.5);
                    assert_eq!(mid_land.orb_swell, 0.0);
                    assert_eq!(mid_land.l2_wave_env, 0.0);
                }
                1 => {
                    assert_eq!(mid_land.hub_closure, 0.0);
                    assert!(mid_land.orb_swell > 1.5);
                    assert_eq!(mid_land.l2_wave_env, 0.0);
                }
                _ => {
                    assert_eq!(mid_land.hub_closure, 0.0);
                    assert_eq!(mid_land.orb_swell, 0.0);
                    assert!(mid_land.l2_wave_env > 0.5);
                }
            }
        }
    }

    #[test]
    fn tier_write_color_follows_three_tier_grammar() {
        let p = pal();
        assert_eq!(tier_write_color(0, false), p.indigo);
        assert_eq!(tier_write_color(1, false), p.teal);
        assert_eq!(tier_write_color(2, false), p.ochre_border);
        assert_eq!(tier_write_color(2, true), p.ochre);
    }

    #[test]
    fn shortest_angle_diff_wraps_into_pi() {
        assert!((shortest_angle_diff(0.1, -0.1) + 0.2).abs() < 1e-4);
        assert!((shortest_angle_diff(PI - 0.1, -PI + 0.1) - 0.2).abs() < 1e-4);
        assert!((shortest_angle_diff(-PI + 0.1, PI - 0.1) + 0.2).abs() < 1e-4);
    }

    #[test]
    fn formatting_and_helpers() {
        assert_eq!(format_int_commas(1889), "1,889");
        assert_eq!(format_compact_count(47_910), "47.9k");
        assert!(hub_ripple_progress(0.40).is_none());
        assert!((hub_ripple_progress(0.63).unwrap() - 0.5).abs() < 1e-6);
        assert_eq!(normalize_agent_id("agy"), "antigravity");
        assert_eq!(normalize_agent_id("builtin:openai"), "builtin");
        assert_eq!(normalize_agent_id("builtin"), "builtin");
    }

    #[test]
    fn orbit_seats_only_include_detected_or_active_agents() {
        let rank = [
            "claude",
            "codex",
            "antigravity",
            "opencode",
            "dsh",
            "zcode",
            "pi",
        ];
        // Only claude and pi are installed: uninstalled zcode/dsh must not fill empty seats.
        let picked = pick_orbit_seats(&rank, &["pi", "claude"], &[]);
        assert_eq!(picked, vec!["claude", "pi"]);
        // No detected or active agents leaves the orbit empty.
        assert!(pick_orbit_seats(&rank, &[], &[]).is_empty());
        // Active agents claim seats first even if detection missed them.
        let picked = pick_orbit_seats(
            &rank,
            &[
                "claude",
                "codex",
                "antigravity",
                "opencode",
                "dsh",
                "pi",
            ],
            &["pi"],
        );
        assert_eq!(
            picked,
            vec!["claude", "codex", "antigravity", "opencode", "pi"]
        );
        // Unknown ids never take a seat.
        assert!(pick_orbit_seats(&rank, &[], &["unknown"]).is_empty());
    }

    #[test]
    fn stage_layout_spreads_variable_agent_counts_symmetrically() {
        let top = -std::f32::consts::FRAC_PI_2;
        let full = StageLayout::new(false);

        let single = StageLayout::new(false).with_agent_count(1);
        assert!((single.agent_angle(0) - top).abs() < 1e-6);

        let two = StageLayout::new(false).with_agent_count(2);
        assert!((two.agent_angle(0) - full.agent_angle(0)).abs() < 1e-6);
        assert!((two.agent_angle(1) - full.agent_angle(4)).abs() < 1e-6);

        let three = StageLayout::new(false).with_agent_count(3);
        assert!((three.agent_angle(1) - top).abs() < 1e-6);
        assert!(((three.agent_angle(0) - top) + (three.agent_angle(2) - top)).abs() < 1e-5);

        let four = StageLayout::new(false).with_agent_count(4);
        assert!((four.agent_angle(0) - full.agent_angle(0)).abs() < 1e-6);
        assert!((four.agent_angle(3) - full.agent_angle(4)).abs() < 1e-6);
        assert!(((four.agent_angle(1) - top) + (four.agent_angle(2) - top)).abs() < 1e-5);

        // Five agents keep the original fixed template offsets.
        for idx in 0..5 {
            assert!((full.agent_angle(idx) - StageLayout::new(true).with_agent_count(5).agent_angle(idx)).abs() < 1e-6);
        }
    }
}
