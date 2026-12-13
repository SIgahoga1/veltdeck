use crate::audio;
use crate::config::{AccentPalette, DeckConfig, DeckTheme, RecorderQuality, ReplayBufferMode};
use crate::ui::VeltDeckStudio;
use crate::ui::palette::{CalmPalette, hex_to_u32, svg_icon};
use crate::usb_bridge::{ConnectionSnapshot, QrMatrix};
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::input::Input;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, div, px, rgb,
};

impl VeltDeckStudio {
    pub fn render_settings_view(
        &self,
        cfg: &DeckConfig,
        conn: &ConnectionSnapshot,
        pal: CalmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let autostart = audio::is_autostart_enabled();
        let caps = self.hub.recorder.capabilities();
        let replay_st = self.hub.replay.status();
        let pending_pairs = self.hub.snapshot_pending_pairings();
        let connected_devs = self.hub.snapshot_connected_devices();
        let qr = QrMatrix::generate(&conn.wifi_url).ok();

        div()
            .id("settings-scroll")
            .flex_1()
            .overflow_y_scroll()
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            // 1. Connection, QR, Wake-on-LAN & Multi-device Pairing
            .child(
                div()
                    .p_4()
                    .rounded(px(14.0))
                    .bg(rgb(pal.bg_surface))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .flex()
                    .gap_5()
                    .items_start()
                    // Left QR Code
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .child(render_qr_box(qr.as_ref()))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.text_muted))
                                    .child(conn.wifi_url.clone()),
                            ),
                    )
                    // Right Network + USB + Pairing controls
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(rgb(pal.text_primary))
                                    .child("Подключение Android (USB + Wi-Fi) · Wake-on-LAN"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id("usb-open-btn")
                                            .cursor_pointer()
                                            .px_3()
                                            .py_1p5()
                                            .rounded(px(8.0))
                                            .bg(rgb(pal.accent))
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(rgb(0xFFFFFF))
                                            .child("Открыть на Android по USB")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.trigger_usb_bridge(true, cx);
                                            })),
                                    )
                                    .child(
                                        div()
                                            .id("usb-refresh-btn")
                                            .cursor_pointer()
                                            .px_3()
                                            .py_1p5()
                                            .rounded(px(8.0))
                                            .bg(rgb(pal.bg_elevated))
                                            .border_1()
                                            .border_color(rgb(pal.border))
                                            .text_xs()
                                            .text_color(rgb(pal.text_primary))
                                            .child("Обновить сеть / ADB")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.trigger_usb_bridge(false, cx);
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.text_secondary))
                                    .child(format!(
                                        "USB: {} · MAC для Wake-on-LAN: {}",
                                        conn.usb_status_note,
                                        if self.hub.mac_address.is_empty() {
                                            "не определён"
                                        } else {
                                            &self.hub.mac_address
                                        }
                                    )),
                            )
                            // LAN Adapter picker
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_1p5()
                                    .children(conn.lan_candidates.iter().enumerate().map(|(i, c)| {
                                        let active = conn.wifi_ip.as_deref() == Some(c.ip.as_str());
                                        let ip_c = c.ip.clone();
                                        div()
                                            .id(("lan", i))
                                            .cursor_pointer()
                                            .px_2p5()
                                            .py_1()
                                            .rounded(px(7.0))
                                            .bg(rgb(if active { pal.accent_soft } else { pal.bg_app }))
                                            .border_1()
                                            .border_color(rgb(if active { pal.accent } else { pal.border }))
                                            .text_xs()
                                            .text_color(rgb(if active {
                                                pal.accent
                                            } else if c.is_vpn_or_virtual {
                                                pal.text_muted
                                            } else {
                                                pal.text_secondary
                                            }))
                                            .child(format!(
                                                "{} ({}){}",
                                                c.iface,
                                                c.ip,
                                                if c.is_vpn_or_virtual { " · VPN" } else { "" }
                                            ))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.set_preferred_ip(ip_c.clone(), cx);
                                            }))
                                    })),
                            )
                            // Wi-Fi Pairing & Connected Devices
                            .child(
                                div()
                                    .pt_2()
                                    .border_t_1()
                                    .border_color(rgb(pal.border_subtle))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.text_secondary))
                                            .child(format!(
                                                "Подтверждение новых Wi-Fi устройств (Pairing) · Онлайн: {}",
                                                connected_devs.len()
                                            )),
                                    )
                                    .child(toggle_chip(
                                        "toggle-pairing",
                                        cfg.pairing.require_pairing,
                                        pal,
                                        cx.listener(|this, _, _, cx| {
                                            let mut c = this.hub.snapshot_config();
                                            c.pairing.require_pairing = !c.pairing.require_pairing;
                                            this.hub.update_config(c);
                                            cx.notify();
                                        }),
                                    )),
                            )
                            .children(pending_pairs.into_iter().enumerate().map(|(i, p)| {
                                let did_ok = p.device_id.clone();
                                let did_no = p.device_id.clone();
                                div()
                                    .p_2()
                                    .rounded(px(8.0))
                                    .bg(rgb(pal.accent_soft))
                                    .border_1()
                                    .border_color(rgb(pal.accent))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(rgb(pal.text_primary))
                                            .child(format!("Запрос доступа: {} ({})", p.device_name, p.requested_at)),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap_1p5()
                                            .child(
                                                div()
                                                    .id(("pair-ok", i))
                                                    .cursor_pointer()
                                                    .px_2p5()
                                                    .py_1()
                                                    .rounded(px(6.0))
                                                    .bg(rgb(pal.success))
                                                    .text_xs()
                                                    .text_color(rgb(0xFFFFFF))
                                                    .child("Разрешить")
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.hub.approve_device(&did_ok);
                                                        cx.notify();
                                                    })),
                                            )
                                            .child(
                                                div()
                                                    .id(("pair-no", i))
                                                    .cursor_pointer()
                                                    .px_2p5()
                                                    .py_1()
                                                    .rounded(px(6.0))
                                                    .bg(rgb(pal.danger))
                                                    .text_xs()
                                                    .text_color(rgb(0xFFFFFF))
                                                    .child("Отклонить")
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.hub.reject_device(&did_no);
                                                        cx.notify();
                                                    })),
                                            ),
                                    )
                            })),
                    ),
            )
            // 2. Appearance (Dark/Light + 5 Calm Palettes + Dynamic Track Accent)
            .child(
                div()
                    .p_4()
                    .rounded(px(14.0))
                    .bg(rgb(pal.bg_surface))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(rgb(pal.text_primary))
                            .child("Внешний вид и палитры"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .children([DeckTheme::Dark, DeckTheme::Light].into_iter().enumerate().map(|(i, th)| {
                                        let active = cfg.theme == th;
                                        div()
                                            .id(("th", i))
                                            .cursor_pointer()
                                            .px_3()
                                            .py_1p5()
                                            .rounded(px(8.0))
                                            .bg(rgb(if active { pal.accent } else { pal.bg_app }))
                                            .border_1()
                                            .border_color(rgb(if active { pal.accent } else { pal.border }))
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(rgb(if active { 0xFFFFFF } else { pal.text_secondary }))
                                            .child(th.label())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.set_theme(th, cx);
                                            }))
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .children(AccentPalette::ALL.iter().enumerate().map(|(i, &ap)| {
                                        let active = cfg.accent_palette == ap;
                                        let col = hex_to_u32(ap.primary_hex());
                                        div()
                                            .id(("apal", i))
                                            .cursor_pointer()
                                            .px_2p5()
                                            .py_1()
                                            .rounded(px(8.0))
                                            .bg(rgb(if active { pal.bg_elevated } else { pal.bg_app }))
                                            .border_1()
                                            .border_color(rgb(if active { col } else { pal.border }))
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .text_xs()
                                            .text_color(rgb(pal.text_primary))
                                            .child(div().size(px(10.0)).rounded(px(99.0)).bg(rgb(col)))
                                            .child(ap.label())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let mut c = this.hub.snapshot_config();
                                                c.accent_palette = ap;
                                                this.hub.update_config(c);
                                                cx.notify();
                                            }))
                                    })),
                            ),
                    )
                    .child(setting_row(
                        "Мягкая подсветка интерфейса в тон обложки трека (SMTC)",
                        toggle_chip(
                            "toggle-dyn-accent",
                            cfg.dynamic_track_accent,
                            pal,
                            cx.listener(|this, _, _, cx| {
                                let mut c = this.hub.snapshot_config();
                                c.dynamic_track_accent = !c.dynamic_track_accent;
                                this.hub.update_config(c);
                                cx.notify();
                            }),
                        ),
                        pal,
                    )),
            )
            // 3. System Tray & Autostart & Auto-Switch
            .child(
                div()
                    .p_4()
                    .rounded(px(14.0))
                    .bg(rgb(pal.bg_surface))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .flex()
                    .flex_col()
                    .gap_2p5()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(rgb(pal.text_primary))
                            .child("Системный трей Windows и автоматика"),
                    )
                    .child(setting_row(
                        "Сворачивать в системный трей по крестику × (сервер продолжает работать)",
                        toggle_chip(
                            "toggle-min-tray",
                            cfg.minimize_to_tray,
                            pal,
                            cx.listener(|this, _, _, cx| {
                                let mut c = this.hub.snapshot_config();
                                c.minimize_to_tray = !c.minimize_to_tray;
                                this.hub.update_config(c);
                                cx.notify();
                            }),
                        ),
                        pal,
                    ))
                    .child(setting_row(
                        "Запускать свёрнутым в трей (--minimized)",
                        toggle_chip(
                            "toggle-start-min",
                            cfg.start_minimized,
                            pal,
                            cx.listener(|this, _, _, cx| {
                                let mut c = this.hub.snapshot_config();
                                c.start_minimized = !c.start_minimized;
                                let min = c.start_minimized;
                                this.hub.update_config(c);
                                if audio::is_autostart_enabled() {
                                    let _ = audio::set_autostart(true, min);
                                }
                                cx.notify();
                            }),
                        ),
                        pal,
                    ))
                    .child(setting_row(
                        "Автозапуск VeltDeck вместе с Windows",
                        toggle_chip(
                            "toggle-autostart",
                            autostart,
                            pal,
                            cx.listener(move |this, _, _, cx| {
                                let min = this.hub.snapshot_config().start_minimized;
                                let _ = audio::set_autostart(!autostart, min);
                                cx.notify();
                            }),
                        ),
                        pal,
                    ))
                    .child(setting_row(
                        "Авто-переключение страницы пульта под активное окно/игру",
                        toggle_chip(
                            "toggle-autoswitch",
                            cfg.auto_switch_enabled,
                            pal,
                            cx.listener(|this, _, _, cx| {
                                let mut c = this.hub.snapshot_config();
                                c.auto_switch_enabled = !c.auto_switch_enabled;
                                this.hub.update_config(c);
                                cx.notify();
                            }),
                        ),
                        pal,
                    )),
            )
            // 4. Built-in Instant Replay (RAM / Disk without NVIDIA)
            .child(
                div()
                    .p_4()
                    .rounded(px(14.0))
                    .bg(rgb(pal.bg_surface))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(svg_icon("clapperboard", 16.0, pal.success))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(rgb(pal.text_primary))
                                            .child(format!(
                                                "Встроенный Instant Replay (без NVIDIA · {})",
                                                caps.encoder_name
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .id("settings-replay-toggle")
                                    .cursor_pointer()
                                    .px_3()
                                    .py_1()
                                    .rounded(px(8.0))
                                    .bg(rgb(if replay_st.active { pal.danger } else { pal.success }))
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(rgb(0xFFFFFF))
                                    .child(if replay_st.active {
                                        "Остановить буфер"
                                    } else {
                                        "Запустить буфер"
                                    })
                                    .on_click(cx.listener(|this, _, _, _| {
                                        let h = this.hub.clone();
                                        std::thread::spawn(move || {
                                            let _ = h.toggle_replay_now("PC");
                                        });
                                    })),
                            ),
                    )
                    // Mode RAM / Disk + Duration pills
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .gap_1p5()
                                    .children([ReplayBufferMode::Ram, ReplayBufferMode::Disk].into_iter().enumerate().map(|(i, m)| {
                                        let active = cfg.replay.buffer_mode == m;
                                        div()
                                            .id(("rmode", i))
                                            .cursor_pointer()
                                            .px_2p5()
                                            .py_1()
                                            .rounded(px(7.0))
                                            .bg(rgb(if active { pal.accent } else { pal.bg_app }))
                                            .border_1()
                                            .border_color(rgb(if active { pal.accent } else { pal.border }))
                                            .text_xs()
                                            .text_color(rgb(if active { 0xFFFFFF } else { pal.text_secondary }))
                                            .child(m.label())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let mut c = this.hub.snapshot_config();
                                                c.replay.buffer_mode = m;
                                                this.hub.update_config(c);
                                                cx.notify();
                                            }))
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_1()
                                    .children([(30u32, "30с"), (60, "1м"), (180, "3м"), (300, "5м"), (600, "10м")].into_iter().enumerate().map(|(i, (sec, lbl))| {
                                        let active = cfg.replay.duration_sec == sec;
                                        div()
                                            .id(("rdur", i))
                                            .cursor_pointer()
                                            .px_2p5()
                                            .py_1()
                                            .rounded(px(7.0))
                                            .bg(rgb(if active { pal.accent_soft } else { pal.bg_app }))
                                            .border_1()
                                            .border_color(rgb(if active { pal.accent } else { pal.border }))
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(rgb(if active { pal.accent } else { pal.text_secondary }))
                                            .child(lbl)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let mut c = this.hub.snapshot_config();
                                                c.replay.duration_sec = sec;
                                                this.hub.update_config(c);
                                                cx.notify();
                                            }))
                                    })),
                            ),
                    )
                    .child(setting_row(
                        "Автоматически запускать буфер при входе в игру и выключать после выхода",
                        toggle_chip(
                            "toggle-replay-autogame",
                            cfg.replay.auto_on_game,
                            pal,
                            cx.listener(|this, _, _, cx| {
                                let mut c = this.hub.snapshot_config();
                                c.replay.auto_on_game = !c.replay.auto_on_game;
                                this.hub.update_config(c);
                                cx.notify();
                            }),
                        ),
                        pal,
                    ))
                    .child(setting_row(
                        "Писать микрофон в клип Instant Replay",
                        toggle_chip(
                            "toggle-replay-mic",
                            cfg.replay.record_mic,
                            pal,
                            cx.listener(|this, _, _, cx| {
                                let mut c = this.hub.snapshot_config();
                                c.replay.record_mic = !c.replay.record_mic;
                                this.hub.update_config(c);
                                cx.notify();
                            }),
                        ),
                        pal,
                    ))
                    .child(setting_row(
                        "Автоматически копировать сохранённый клип в буфер обмена (для Ctrl+V)",
                        toggle_chip(
                            "toggle-replay-clipcb",
                            cfg.replay.copy_to_clipboard,
                            pal,
                            cx.listener(|this, _, _, cx| {
                                let mut c = this.hub.snapshot_config();
                                c.replay.copy_to_clipboard = !c.replay.copy_to_clipboard;
                                this.hub.update_config(c);
                                cx.notify();
                            }),
                        ),
                        pal,
                    )),
            )
            // 5. Screen Recorder, Ping & OBS Settings
            .child(
                div()
                    .p_4()
                    .rounded(px(14.0))
                    .bg(rgb(pal.bg_surface))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(rgb(pal.text_primary))
                            .child("Запись экрана, Монитор (Ping) и OBS WebSocket"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .children([RecorderQuality::High, RecorderQuality::Medium, RecorderQuality::Compact].into_iter().enumerate().map(|(i, q)| {
                                let active = cfg.recorder.quality == q;
                                div()
                                    .id(("recq", i))
                                    .cursor_pointer()
                                    .px_2p5()
                                    .py_1()
                                    .rounded(px(7.0))
                                    .bg(rgb(if active { pal.accent } else { pal.bg_app }))
                                    .border_1()
                                    .border_color(rgb(if active { pal.accent } else { pal.border }))
                                    .text_xs()
                                    .text_color(rgb(if active { 0xFFFFFF } else { pal.text_secondary }))
                                    .child(q.label())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let mut c = this.hub.snapshot_config();
                                        c.recorder.quality = q;
                                        c.replay.quality = q;
                                        this.hub.update_config(c);
                                        cx.notify();
                                    }))
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(div().flex_1().child(Input::new(&self.in_rec_dir)))
                            .child(div().w(px(150.0)).child(Input::new(&self.in_ping_host)))
                            .child(div().w(px(140.0)).child(Input::new(&self.in_obs_host)))
                            .child(div().w(px(130.0)).child(Input::new(&self.in_obs_pass))),
                    )
                    .child(
                        div()
                            .id("save-settings-btn")
                            .cursor_pointer()
                            .w(px(210.0))
                            .py_2()
                            .rounded(px(9.0))
                            .bg(rgb(pal.accent))
                            .text_xs()
                            .font_semibold()
                            .text_color(rgb(0xFFFFFF))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child("Сохранить параметры")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_app_settings(cx);
                            })),
                    ),
            )
    }
}

fn setting_row(label: &str, control: impl IntoElement, pal: CalmPalette) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .text_xs()
                .text_color(rgb(pal.text_secondary))
                .child(label.to_string()),
        )
        .child(control)
}

fn toggle_chip(
    id: &'static str,
    on: bool,
    pal: CalmPalette,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor_pointer()
        .px_3()
        .py_1()
        .rounded(px(99.0))
        .bg(rgb(if on { pal.success } else { pal.bg_app }))
        .border_1()
        .border_color(rgb(if on { pal.success } else { pal.border }))
        .text_xs()
        .font_semibold()
        .text_color(rgb(if on { 0xFFFFFF } else { pal.text_muted }))
        .child(if on { "ВКЛ" } else { "ВЫКЛ" })
        .on_click(on_click)
}

fn render_qr_box(qr: Option<&QrMatrix>) -> impl IntoElement {
    let Some(matrix) = qr else {
        return div()
            .size(px(148.0))
            .rounded(px(12.0))
            .bg(rgb(0xFFFFFF))
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .text_color(rgb(0x111827))
            .child("QR");
    };
    let cell = (132.0 / matrix.size as f32).floor().max(2.0);
    div()
        .p_2()
        .rounded(px(12.0))
        .bg(rgb(0xFFFFFF))
        .flex()
        .flex_col()
        .children((0..matrix.size).map(|y| {
            div()
                .flex()
                .children((0..matrix.size).map(|x| {
                    div()
                        .size(px(cell))
                        .bg(rgb(if matrix.is_dark(x, y) {
                            0x0B0C10
                        } else {
                            0xFFFFFF
                        }))
                }))
        }))
}
