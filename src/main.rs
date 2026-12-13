#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

extern crate gpui_kit as gpui;

mod analytics;
mod audio;
mod config;
mod ddc;
mod discovery;
mod exe_icon;
mod executor;
mod icons;
mod mixer;
mod monitor;
mod presets;
mod recorder;
mod remote_input;
mod replay;
mod server;
mod smtc;
mod telemetry;
mod tray;
mod ui;
mod usb_bridge;
mod window_watch;

use config::{DeckConfig, DeckTheme};
use gpui_kit::TaskExt as _;
use gpui_kit::component::{Theme, ThemeMode, TitleBar};
use gpui_kit::{AppContext as _, Bounds, Size, WindowBounds, WindowOptions, px, size};
use server::{AppHub, spawn_background_services};
use ui::VeltDeckStudio;

fn main() {
    let start_minimized_arg = std::env::args().any(|a| a == "--minimized" || a == "-m");
    let config_path = DeckConfig::default_path();
    let cfg = DeckConfig::load_or_create(&config_path).unwrap_or_default();
    let initial_theme = cfg.theme;
    let should_start_minimized = start_minimized_arg || cfg.start_minimized;
    let hub = AppHub::new(config_path, cfg);

    let _rt = spawn_background_services(hub.clone());

    if should_start_minimized {
        std::thread::spawn(|| {
            // Give GPUI window a moment to initialize HWND, then tuck cleanly into System Tray
            std::thread::sleep(std::time::Duration::from_millis(450));
            tray::hide_main_window();
        });
    }

    let hub_for_ui = hub.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let mode = match initial_theme {
                DeckTheme::Dark => ThemeMode::Dark,
                DeckTheme::Light => ThemeMode::Light,
            };
            Theme::change(mode, None, cx);

            let bounds = Bounds::centered(None, size(px(1220.0), px(790.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(Size {
                    width: px(920.0),
                    height: px(640.0),
                }),
                titlebar: Some(TitleBar::title_bar_options()),
                ..WindowOptions::default()
            };

            let hub_window = hub_for_ui.clone();
            gpui_kit::open_window(options, cx, move |window, cx| {
                window.set_window_title("VeltDeck");

                // Intercept window close (×) to minimize cleanly into Windows System Tray
                let hub_close = hub_window.clone();
                window.on_window_should_close(cx, move |_win, _cx| {
                    if tray::should_allow_quit() {
                        hub_close.shutdown_gracefully();
                        return true;
                    }
                    let min_to_tray = hub_close.snapshot_config().minimize_to_tray;
                    if min_to_tray {
                        tray::hide_main_window();
                        false
                    } else {
                        hub_close.shutdown_gracefully();
                        true
                    }
                });

                cx.new(|cx| VeltDeckStudio::new(hub_window.clone(), window, cx))
            })
            .detach_and_log_err(cx);
        });
}
