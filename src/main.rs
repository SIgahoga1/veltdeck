#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

extern crate gpui_kit as gpui;

mod audio;
mod config;
mod executor;
mod icons;
mod presets;
mod recorder;
mod server;
mod telemetry;
mod ui;
mod usb_bridge;

use config::{DeckConfig, DeckTheme};
use gpui_kit::TaskExt as _;
use gpui_kit::component::{Theme, ThemeMode, TitleBar};
use gpui_kit::{AppContext as _, Bounds, Size, WindowBounds, WindowOptions, px, size};
use server::{AppHub, spawn_background_services};
use ui::VeltDeckStudio;

fn main() {
    let config_path = DeckConfig::default_path();
    let cfg = DeckConfig::load_or_create(&config_path).unwrap_or_default();
    let initial_theme = cfg.theme;
    let hub = AppHub::new(config_path, cfg);

    let _rt = spawn_background_services(hub.clone());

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

            let bounds = Bounds::centered(None, size(px(1340.0), px(840.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(Size {
                    width: px(1060.0),
                    height: px(700.0),
                }),
                titlebar: Some(TitleBar::title_bar_options()),
                ..WindowOptions::default()
            };

            let hub_window = hub_for_ui.clone();
            gpui_kit::open_window(options, cx, move |window, cx| {
                window.set_window_title("VeltDeck");
                cx.new(|cx| VeltDeckStudio::new(hub_window.clone(), window, cx))
            })
            .detach_and_log_err(cx);
        });
}
