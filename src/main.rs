#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

extern crate gpui_kit as gpui;

mod audio;
mod capture;
mod config;
mod discovery;
mod executor;
mod icons;
mod input;
mod presets;
mod server;
mod system;
mod tray;
mod ui;
mod usb_bridge;
mod util;

use config::{DeckConfig, DeckTheme};
use gpui_kit::TaskExt as _;
use gpui_kit::component::{Theme, ThemeMode, TitleBar};
use gpui_kit::{AppContext as _, Bounds, Size, WindowBounds, WindowOptions, px, size};
use server::{AppHub, spawn_background_services};
use ui::VeltDeckStudio;

fn main() {
    let min_arg = std::env::args().any(|a| a == "--minimized" || a == "-m");
    let config_path = DeckConfig::default_path();
    let cfg = DeckConfig::load_or_create(&config_path).unwrap_or_default();
    let initial_theme = cfg.theme;
    let start_minimized = min_arg || cfg.start_minimized;
    let hub = AppHub::new(config_path, cfg);

    let _rt = spawn_background_services(hub.clone());

    if start_minimized {
        // Retry until GPUI creates its HWND (fixes 450ms cold-start race!)
        std::thread::spawn(|| {
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                if tray::hide_main_window() {
                    break;
                }
            }
        });
    }

    let hub_ui = hub.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            Theme::change(
                if initial_theme == DeckTheme::Dark { ThemeMode::Dark } else { ThemeMode::Light },
                None,
                cx,
            );
            let bounds = Bounds::centered(None, size(px(1220.0), px(790.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(Size { width: px(920.0), height: px(640.0) }),
                titlebar: Some(TitleBar::title_bar_options()),
                ..WindowOptions::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                window.set_window_title("VeltDeck");
                let hc = hub_ui.clone();
                window.on_window_should_close(cx, move |_, _| {
                    if !tray::should_allow_quit() && hc.config_arc().minimize_to_tray {
                        tray::hide_main_window();
                        false
                    } else {
                        hc.shutdown_gracefully();
                        true
                    }
                });
                cx.new(|cx| VeltDeckStudio::new(hub_ui.clone(), window, cx))
            })
            .detach_and_log_err(cx);
        });
}
