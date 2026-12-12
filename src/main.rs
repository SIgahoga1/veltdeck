#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

extern crate gpui_kit as gpui;

mod config;
mod executor;
mod icons;
mod server;
mod ui;
mod usb_bridge;

use config::DeckConfig;
use gpui_kit::TaskExt as _;
use gpui_kit::component::{Theme, ThemeMode, TitleBar};
use gpui_kit::{AppContext as _, Bounds, Size, WindowBounds, WindowOptions, px, size};
use server::{AppHub, spawn_background_services};
use ui::VeltDeckStudio;

fn main() {
    let config_path = DeckConfig::default_path();
    let cfg = DeckConfig::load_or_create(&config_path).unwrap_or_default();
    let hub = AppHub::new(config_path, cfg);

    let _rt = spawn_background_services(hub.clone());

    let hub_for_ui = hub.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);

            let bounds = Bounds::centered(None, size(px(1360.0), px(850.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(Size {
                    width: px(1080.0),
                    height: px(700.0),
                }),
                titlebar: Some(TitleBar::title_bar_options()),
                ..WindowOptions::default()
            };

            let hub_window = hub_for_ui.clone();
            gpui_kit::open_window(options, cx, move |window, cx| {
                window.set_window_title("VeltDeck Studio");
                cx.new(|cx| VeltDeckStudio::new(hub_window.clone(), window, cx))
            })
            .detach_and_log_err(cx);
        });
}
