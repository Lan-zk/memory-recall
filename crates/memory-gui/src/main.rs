//! Native cross-platform desktop workbench (`memory-recall-app`) built on `gpui-kit = "1.1.0"`.

#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

extern crate gpui_kit as gpui;
#[macro_use]
extern crate rust_i18n;

rust_i18n::i18n!("locales", fallback = "en");

mod app;
mod demo;
mod i18n;
mod paths;
mod state;
mod theme;
mod tray;
mod views;

use std::path::Path;
use std::sync::{Arc, Mutex};

use gpui_kit::assets::AllAssets;
use gpui_kit::*;

use memory_core::{
    clone_home_for_dev, parse_language_preference, resolve_locale, DevAgentRoutingGuard,
    LanguagePreference, MemoryDb, MemoryHome, MEMORY_RECALL_DEV_ENV, MEMORY_RECALL_HOME_ENV,
};

use crate::app::{
    parse_view_arg, should_seed_demo_from_args_or_env, ClosePalette, PaletteDown, PaletteEnter,
    PaletteUp, TogglePalette,
};
use crate::demo::seed_demo_workspace;
use crate::state::is_demo_mode_from_args;
use crate::theme::{
    apply_mica_quiet_theme, parse_theme_preference, resolve_is_dark, ThemePreference,
};
use crate::tray::{
    handle_window_closed, open_or_activate_main_window, open_tray_capsule, start_tray_event_loop,
    TrayAppController,
};

fn parse_theme_arg(args: &[String]) -> Option<ThemePreference> {
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--theme" {
            if let Some(val) = args.get(i + 1) {
                return Some(match val.trim().to_ascii_lowercase().as_str() {
                    "light" => ThemePreference::Light,
                    "dark" => ThemePreference::Dark,
                    _ => ThemePreference::System,
                });
            }
        }
        if let Some(rest) = args[i].strip_prefix("--theme=") {
            return Some(match rest.trim().to_ascii_lowercase().as_str() {
                "light" => ThemePreference::Light,
                "dark" => ThemePreference::Dark,
                _ => ThemePreference::System,
            });
        }
        i += 1;
    }
    None
}

fn parse_lang_arg(args: &[String]) -> Option<LanguagePreference> {
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--lang" {
            if let Some(val) = args.get(i + 1) {
                return Some(parse_language_preference(val));
            }
        }
        if let Some(rest) = args[i].strip_prefix("--lang=") {
            return Some(parse_language_preference(rest));
        }
        i += 1;
    }
    None
}

fn parse_dev_home_arg(args: &[String]) -> Option<String> {
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--dev-home" {
            if let Some(val) = args.get(i + 1) {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
        if let Some(rest) = args[i].strip_prefix("--dev-home=") {
            let trimmed = rest.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
        i += 1;
    }
    None
}

fn is_dev_mode_from_args_or_env(args: &[String], env_dev: Option<&str>) -> bool {
    args.iter().any(|a| a == "--dev")
        || matches!(
            env_dev.map(|v| v.trim().to_ascii_lowercase()).as_deref(),
            Some("1") | Some("true")
        )
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let initial_view = parse_view_arg(&args);
    let cli_theme_override = parse_theme_arg(&args);
    let cli_lang_override = parse_lang_arg(&args);
    // `--demo`, `--seed-demo`, or any `--view` driver flag => NEVER spawn real CLI agents or real OS tray icons.
    let is_demo_mode = should_seed_demo_from_args_or_env(&args)
        || is_demo_mode_from_args(&args, initial_view.as_deref());
    let env_dev = std::env::var(MEMORY_RECALL_DEV_ENV).ok();
    let is_dev_mode = !is_demo_mode && is_dev_mode_from_args_or_env(&args, env_dev.as_deref());
    let dev_home_arg = parse_dev_home_arg(&args);
    let clone_prod = is_dev_mode && args.iter().any(|a| a == "--clone-prod");
    let dev_route_agents = is_dev_mode && args.iter().any(|a| a == "--route-agents");

    let home = if is_dev_mode {
        if let Some(ref custom) = dev_home_arg {
            MemoryHome::from_path(custom)
        } else if let Ok(val) = std::env::var(MEMORY_RECALL_HOME_ENV) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                MemoryHome::from_path(trimmed)
            } else {
                MemoryHome::resolve_default_dev()
                    .expect("failed to resolve default dev memory home")
            }
        } else {
            MemoryHome::resolve_default_dev().expect("failed to resolve default dev memory home")
        }
    } else {
        // Formal and demo launches ignore MEMORY_RECALL_DEV and .dev-home-override.
        MemoryHome::resolve_direct().expect("failed to resolve MEMORY_RECALL_HOME")
    };

    if clone_prod {
        let prod_home =
            MemoryHome::resolve_default_prod().expect("failed to resolve production memory home");
        if let Err(err) = clone_home_for_dev(&prod_home, &home, true) {
            eprintln!("failed cloning production home into dev home: {err}");
            std::process::exit(1);
        }
    }

    home.ensure_dirs()
        .expect("failed to create memory-recall home directory");

    if should_seed_demo_from_args_or_env(&args) {
        let db = MemoryDb::open_home(&home).expect("failed to open memory.db for demo seeding");
        seed_demo_workspace(&home, &db).expect("failed to seed demo workspace");
    }

    let dev_routing_guard: Arc<Mutex<Option<DevAgentRoutingGuard>>> = if dev_route_agents {
        let prod_home =
            MemoryHome::resolve_default_prod().expect("failed to resolve production memory home");
        let bundled = crate::paths::resolve_bundled_mrecall();
        let bundled_path = Path::new(&bundled);
        let dev_bin = bundled_path.is_file().then_some(bundled_path);
        match DevAgentRoutingGuard::activate(prod_home, &home, dev_bin, std::process::id()) {
            Ok(guard) => Arc::new(Mutex::new(Some(guard))),
            Err(err) => {
                eprintln!("failed activating dev Agent routing: {err}");
                std::process::exit(1);
            }
        }
    } else {
        Arc::new(Mutex::new(None))
    };
    let guard_for_app = Arc::clone(&dev_routing_guard);

    let driver_headless = cfg!(feature = "driver")
        && std::env::var("GPUI_KIT_DRIVER").is_ok()
        && std::env::var("GPUI_KIT_DRIVER_FOREGROUND").as_deref() != Ok("1");

    let cfg = home.load_config().unwrap_or_default();
    let minimize_to_tray = cfg.ui.minimize_to_tray;
    let initial_pref = cli_theme_override.unwrap_or_else(|| parse_theme_preference(&cfg.ui.theme));
    let initial_lang_pref =
        cli_lang_override.unwrap_or_else(|| parse_language_preference(&cfg.ui.language));
    let initial_locale = resolve_locale(initial_lang_pref);
    crate::i18n::apply_locale(initial_locale);
    let stay_resident = minimize_to_tray && !is_demo_mode && !is_dev_mode && !driver_headless;

    gpui_kit::application()
        .with_assets(AllAssets)
        .with_quit_mode(if stay_resident {
            QuitMode::Explicit
        } else {
            QuitMode::LastWindowClosed
        })
        .run(move |cx| {
            gpui_kit::init(cx);
            crate::i18n::apply_locale(initial_locale);

            let win_appearance = match initial_pref {
                ThemePreference::System => None,
                ThemePreference::Light => Some(WindowAppearance::Light),
                ThemePreference::Dark => Some(WindowAppearance::Dark),
            };
            cx.set_window_appearance(win_appearance);
            let dark = resolve_is_dark(initial_pref, cx.window_appearance());
            apply_mica_quiet_theme(dark, cx);

            #[cfg(target_os = "macos")]
            let palette_binding = KeyBinding::new("cmd-k", TogglePalette, Some("MemoryRecall"));
            #[cfg(not(target_os = "macos"))]
            let palette_binding = KeyBinding::new("ctrl-k", TogglePalette, Some("MemoryRecall"));

            cx.bind_keys([
                palette_binding,
                KeyBinding::new("escape", ClosePalette, Some("MemoryRecall")),
                KeyBinding::new("up", PaletteUp, Some("MemoryRecall")),
                KeyBinding::new("down", PaletteDown, Some("MemoryRecall")),
                KeyBinding::new("enter", PaletteEnter, Some("MemoryRecall")),
            ]);

            let controller = TrayAppController::new(
                home.clone(),
                is_demo_mode,
                is_dev_mode,
                dev_route_agents,
                driver_headless,
                minimize_to_tray,
                cli_theme_override,
                guard_for_app,
            );
            controller.init_os_tray();
            cx.set_global(controller);

            cx.on_window_closed(|cx, closed_id| {
                handle_window_closed(cx, closed_id);
            })
            .detach();

            if initial_view.as_deref() == Some("tray-capsule") {
                open_tray_capsule(cx, true);
            } else {
                open_or_activate_main_window(cx, initial_view.clone(), None, None);
                start_tray_event_loop(cx);
            }
        });

    if let Ok(mut guard) = dev_routing_guard.lock() {
        drop(guard.take());
    };
}
