//! Native cross-platform desktop workbench (`memory-recall-app`) built on `gpui-kit = "1.1.0"`.

#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

extern crate gpui_kit as gpui;

mod app;
mod demo;
mod paths;
mod state;
mod theme;
mod views;

use gpui_kit::assets::AllAssets;
use gpui_kit::component::TitleBar;
use gpui_kit::*;

use memory_core::{MemoryDb, MemoryHome};

use crate::app::{
    parse_view_arg, should_seed_demo_from_args_or_env, ClosePalette, MemoryRecallApp, PaletteDown,
    PaletteEnter, PaletteUp, TogglePalette,
};
use crate::demo::seed_demo_workspace;
use crate::state::is_demo_mode_from_args;
use crate::theme::apply_nordic_mist_theme;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let home = MemoryHome::resolve().expect("failed to resolve MEMORY_RECALL_HOME");
    home.ensure_dirs().expect("failed to create memory-recall home directory");

    if should_seed_demo_from_args_or_env(&args) {
        let db = MemoryDb::open_home(&home).expect("failed to open memory.db for demo seeding");
        seed_demo_workspace(&home, &db).expect("failed to seed demo workspace");
    }

    let initial_view = parse_view_arg(&args);
    // `--demo`, `--seed-demo`, or any `--view` driver flag => NEVER spawn real CLI agents.
    let is_demo_mode =
        should_seed_demo_from_args_or_env(&args)
            || is_demo_mode_from_args(&args, initial_view.as_deref());

    gpui_kit::application()
        .with_assets(AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            apply_nordic_mist_theme(cx);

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

            let mut options = TitleBar::window_options();
            if let Some(ref mut tb) = options.titlebar {
                tb.title = Some("Memory Recall".into());
            }
            options.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1360.), px(860.)),
                cx,
            )));
            options.window_min_size = Some(size(px(960.), px(640.)));

            let home_for_win = home.clone();
            let view_for_win = initial_view.clone();
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| MemoryRecallApp::new(home_for_win, view_for_win, is_demo_mode, window, cx))
            })
            .detach_and_log_err(cx);

            let driver_headless = cfg!(feature = "driver")
                && std::env::var("GPUI_KIT_DRIVER").is_ok()
                && std::env::var("GPUI_KIT_DRIVER_FOREGROUND").as_deref() != Ok("1");
            if !driver_headless {
                cx.activate(true);
            }
        });
}
