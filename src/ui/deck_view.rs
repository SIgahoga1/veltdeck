use crate::config::{ButtonAction, DeckButton, DeckConfig, FolderStyle};
use crate::telemetry::SystemTelemetry;
use crate::ui::palette::{CalmPalette, hex_to_u32, svg_icon};
use crate::ui::{DragButtonPayload, VeltDeckStudio};
use gpui_kit::base::StyledExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px, rgb,
};
use std::collections::HashMap;

impl VeltDeckStudio {
    pub fn active_buttons_slice<'a>(&self, cfg: &'a DeckConfig) -> (String, usize, &'a [DeckButton]) {
        let Some(page) = cfg.pages.get(self.selected_page) else {
            return ("Пульт".into(), 3, &[]);
        };
        let mut cur_name = page.name.clone();
        let mut cur_cols = page.columns.clamp(2, 4);
        let mut cur_slice: &[DeckButton] = &page.buttons;

        for folder_id in &self.folder_stack {
            if let Some(folder_btn) = cur_slice.iter().find(|b| &b.id == folder_id) {
                if let ButtonAction::Folder {
                    columns, buttons, ..
                } = &folder_btn.action
                {
                    cur_name = folder_btn.label.clone();
                    cur_cols = (*columns).clamp(2, 4);
                    cur_slice = buttons.as_slice();
                    continue;
                }
            }
            break;
        }
        (cur_name, cur_cols, cur_slice)
    }

    pub fn render_deck_view(
        &self,
        cfg: &DeckConfig,
        tel: &SystemTelemetry,
        toggles: &HashMap<String, bool>,
        pal: CalmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (title, cols, buttons) = self.active_buttons_slice(cfg);
        let in_folder = !self.folder_stack.is_empty();
        let np = self.hub.snapshot_now_playing();
        let replay = self.hub.replay.status();
        let logs = self.hub.snapshot_activity();

        div()
            .flex_1()
            .flex()
            .flex_col()
            .overflow_hidden()
            // Compact Top Action Bar
            .child(
                div()
                    .px_5()
                    .py_3()
                    .border_b_1()
                    .border_color(rgb(pal.border_subtle))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when(in_folder, |el| {
                                el.child(
                                    div()
                                        .id("folder-back-btn")
                                        .cursor_pointer()
                                        .px_2p5()
                                        .py_1()
                                        .rounded(px(8.0))
                                        .bg(rgb(pal.bg_elevated))
                                        .border_1()
                                        .border_color(rgb(pal.border))
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(rgb(pal.text_primary))
                                        .child(svg_icon("arrow-left", 13.0, pal.text_primary))
                                        .child("Назад")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.folder_stack.pop();
                                            this.inspector_open = false;
                                            cx.notify();
                                        })),
                                )
                            })
                            .child(
                                div()
                                    .text_base()
                                    .font_semibold()
                                    .text_color(rgb(pal.text_primary))
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.text_muted))
                                    .child("· перетаскивай кнопки мышкой, клик открывает редактор"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            // Columns switcher
                            .children([2usize, 3, 4].into_iter().map(|c| {
                                let active = cols == c;
                                div()
                                    .id(("cols", c))
                                    .cursor_pointer()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(7.0))
                                    .bg(rgb(if active {
                                        pal.accent_soft
                                    } else {
                                        pal.bg_surface
                                    }))
                                    .border_1()
                                    .border_color(rgb(if active { pal.accent } else { pal.border }))
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(rgb(if active {
                                        pal.accent
                                    } else {
                                        pal.text_secondary
                                    }))
                                    .child(format!("{c}к"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_current_columns(c, cx);
                                    }))
                            }))
                            .child(self.toolbar_pill(
                                "add-btn-simple",
                                "+ Кнопка",
                                pal,
                                cx.listener(|this, _, window, cx| {
                                    this.add_new_button(
                                        ButtonAction::OpenUrl {
                                            url: "https://".into(),
                                        },
                                        "Новая кнопка",
                                        "zap",
                                        "WEB",
                                        window,
                                        cx,
                                    );
                                }),
                            ))
                            .child(self.toolbar_pill(
                                "add-btn-toggle",
                                "+ Перекл.",
                                pal,
                                cx.listener(|this, _, window, cx| {
                                    this.add_blank_toggle(window, cx);
                                }),
                            ))
                            .child(self.toolbar_pill(
                                "add-btn-folder",
                                "+ Папка",
                                pal,
                                cx.listener(|this, _, window, cx| {
                                    this.add_new_button(
                                        ButtonAction::Folder {
                                            style: FolderStyle::Nested,
                                            auto_close: false,
                                            columns: 3,
                                            buttons: vec![],
                                        },
                                        "Новая папка",
                                        "folder",
                                        "FOLDER",
                                        window,
                                        cx,
                                    );
                                }),
                            ))
                            .child(self.toolbar_pill(
                                "add-btn-pack",
                                "+ Пак",
                                pal,
                                cx.listener(|this, _, window, cx| {
                                    this.add_new_button(
                                        ButtonAction::MultiAction { steps: vec![] },
                                        "Новый пак",
                                        "layers",
                                        "PACK",
                                        window,
                                        cx,
                                    );
                                }),
                            )),
                    ),
            )
            // Live Strip (Now Playing + Replay + Mic VU)
            .child(
                div()
                    .px_5()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(pal.border_subtle))
                    .bg(rgb(pal.bg_sidebar))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            // Mic live VU badge
                            .child(
                                div()
                                    .id("quick-mic-pill")
                                    .cursor_pointer()
                                    .px_2p5()
                                    .py_1()
                                    .rounded(px(8.0))
                                    .bg(rgb(pal.bg_surface))
                                    .border_1()
                                    .border_color(rgb(if tel.mic_muted {
                                        pal.danger
                                    } else {
                                        pal.border
                                    }))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .on_click(cx.listener(|this, _, _, _| {
                                        let h = this.hub.clone();
                                        std::thread::spawn(move || {
                                            let _ = crate::audio::toggle_mic_mute();
                                            h.broadcast_telemetry_now();
                                        });
                                    }))
                                    .child(svg_icon(
                                        if tel.mic_muted { "mic-off" } else { "mic" },
                                        13.0,
                                        if tel.mic_muted { pal.danger } else { pal.success },
                                    ))
                                    .child(
                                        div()
                                            .w(px(46.0))
                                            .h(px(5.0))
                                            .rounded(px(3.0))
                                            .bg(rgb(pal.bg_elevated))
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .h_full()
                                                    .w(px(if tel.mic_muted {
                                                        0.0
                                                    } else {
                                                        (tel.mic_peak as f32 / 100.0) * 46.0
                                                    }))
                                                    .bg(rgb(pal.success)),
                                            ),
                                    ),
                            )
                            // Instant Replay quick pill
                            .child(
                                div()
                                    .id("quick-replay-pill")
                                    .cursor_pointer()
                                    .px_2p5()
                                    .py_1()
                                    .rounded(px(8.0))
                                    .bg(rgb(if replay.active {
                                        pal.accent_soft
                                    } else {
                                        pal.bg_surface
                                    }))
                                    .border_1()
                                    .border_color(rgb(if replay.active {
                                        pal.success
                                    } else {
                                        pal.border
                                    }))
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .text_xs()
                                    .text_color(rgb(if replay.active {
                                        pal.success
                                    } else {
                                        pal.text_secondary
                                    }))
                                    .on_click(cx.listener(|this, _, _, _| {
                                        let h = this.hub.clone();
                                        std::thread::spawn(move || {
                                            let _ = h.toggle_replay_now("PC");
                                        });
                                    }))
                                    .child(svg_icon(
                                        "clapperboard",
                                        13.0,
                                        if replay.active {
                                            pal.success
                                        } else {
                                            pal.text_muted
                                        },
                                    ))
                                    .child(if replay.active {
                                        format!(
                                            "Replay {}с/{}с · {}МБ",
                                            replay.buffered_seconds,
                                            replay.max_seconds,
                                            replay.ram_mb
                                        )
                                    } else {
                                        "Replay: Выкл".into()
                                    }),
                            )
                            // Save Clip now pill when replay active
                            .when(replay.active, |el| {
                                el.child(
                                    div()
                                        .id("quick-save-clip")
                                        .cursor_pointer()
                                        .px_2p5()
                                        .py_1()
                                        .rounded(px(8.0))
                                        .bg(rgb(pal.success))
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(rgb(0xFFFFFF))
                                        .child("Сохранить клип")
                                        .on_click(cx.listener(|this, _, _, _| {
                                            let h = this.hub.clone();
                                            std::thread::spawn(move || {
                                                let _ = h.save_replay_clip_now("PC", None);
                                            });
                                        })),
                                )
                            }),
                    )
                    // SMTC Now Playing mini badge
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .text_color(rgb(pal.text_secondary))
                            .when(np.active, |el| {
                                el.child(svg_icon("music", 13.0, pal.warning))
                                    .child(format!(
                                        "{}{}",
                                        np.title.chars().take(28).collect::<String>(),
                                        if np.artist.is_empty() {
                                            String::new()
                                        } else {
                                            format!(
                                                " — {}",
                                                np.artist.chars().take(20).collect::<String>()
                                            )
                                        }
                                    ))
                            })
                            .when(!np.active, |el| {
                                el.child(format!(
                                    "CPU {}% · RAM {}%{}",
                                    tel.cpu_percent,
                                    tel.ram_percent,
                                    if tel.gpu_temp_c > 0 {
                                        format!(" · GPU {}°C", tel.gpu_temp_c)
                                    } else {
                                        String::new()
                                    }
                                ))
                            }),
                    ),
            )
            // Main Drag & Drop Button Grid
            .child(
                div()
                    .id("deck-grid-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .p_5()
                    .child(self.render_button_grid(buttons, cols, tel, toggles, pal, cx)),
            )
            // Compact Bottom Activity Line
            .child(
                div()
                    .px_5()
                    .py_2()
                    .border_t_1()
                    .border_color(rgb(pal.border_subtle))
                    .bg(rgb(pal.bg_sidebar))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_xs()
                    .text_color(rgb(pal.text_muted))
                    .child(
                        if let Some(last) = logs.first() {
                            format!(
                                "[{}] {} — {}",
                                last.time, last.label, last.detail
                            )
                        } else {
                            "Готов к работе".into()
                        },
                    )
                    .child(format!(
                        "Слотов: {} · Порт :{}",
                        buttons.len(),
                        cfg.port
                    )),
            )
    }

    fn render_button_grid(
        &self,
        buttons: &[DeckButton],
        cols: usize,
        tel: &SystemTelemetry,
        toggles: &HashMap<String, bool>,
        pal: CalmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // Compute responsive tile width cleanly based on columns & inspector state
        let tile_w = match (cols, self.inspector_open) {
            (2, false) => 270.0,
            (2, true) => 210.0,
            (3, false) => 218.0,
            (3, true) => 176.0,
            (_, false) => 172.0,
            (_, true) => 142.0,
        };
        let gap = 10.0;

        div()
            .flex()
            .flex_wrap()
            .gap(px(gap))
            .children(buttons.iter().enumerate().map(|(idx, btn)| {
                let is_selected = self.inspector_open && self.selected_button_idx == Some(idx);
                let is_folder = matches!(btn.action, ButtonAction::Folder { .. });
                let sub_count = match &btn.action {
                    ButtonAction::Folder { buttons, .. } => buttons.len(),
                    ButtonAction::MultiAction { steps } => steps.len(),
                    _ => 0,
                };

                // Live visual state for Toggle / Mic / Speaker / Recording / Replay
                let (disp_label, disp_icon, disp_accent, live_pill) = match &btn.action {
                    ButtonAction::Toggle {
                        on_label,
                        on_icon,
                        on_accent,
                        off_label,
                        off_icon,
                        off_accent,
                        ..
                    } => {
                        let on = toggles.get(&btn.id).copied().unwrap_or(false);
                        if on {
                            (on_label.clone(), on_icon.clone(), on_accent.clone(), Some("ON"))
                        } else {
                            (off_label.clone(), off_icon.clone(), off_accent.clone(), Some("OFF"))
                        }
                    }
                    ButtonAction::SystemMicMute => {
                        if tel.mic_muted {
                            ("Микрофон ВЫКЛ".into(), "mic-off".into(), "#EF4444".into(), Some("MUTED"))
                        } else {
                            (btn.label.clone(), "mic".into(), "#10B981".into(), Some("LIVE"))
                        }
                    }
                    ButtonAction::ScreenRecord => {
                        if tel.recording_active {
                            (
                                format!("REC {:02}:{:02}", tel.recording_seconds / 60, tel.recording_seconds % 60),
                                "circle-dot".into(),
                                "#EF4444".into(),
                                Some("REC"),
                            )
                        } else {
                            (btn.label.clone(), btn.icon.clone(), btn.accent.clone(), None)
                        }
                    }
                    ButtonAction::ReplayToggle => {
                        if tel.replay_active {
                            (
                                format!("Replay {}с", tel.replay_buffered_sec),
                                "radio".into(),
                                "#10B981".into(),
                                Some("ON"),
                            )
                        } else {
                            (btn.label.clone(), btn.icon.clone(), btn.accent.clone(), Some("OFF"))
                        }
                    }
                    _ => (btn.label.clone(), btn.icon.clone(), btn.accent.clone(), None),
                };

                let accent_u32 = hex_to_u32(&disp_accent);
                let span_c = btn.span_cols.clamp(1, 2) as f32;
                let w_px = tile_w * span_c + gap * (span_c - 1.0);
                let h_px = if btn.span_rows >= 2 { 154.0 } else { 112.0 };
                let btn_id_for_run = btn.id.clone();
                let folder_id_dive = btn.id.clone();
                let drag_label = disp_label.clone();

                div()
                    .id(("deck-tile", idx))
                    .cursor_pointer()
                    .w(px(w_px))
                    .h(px(h_px))
                    .p_3()
                    .rounded(px(13.0))
                    .bg(rgb(if is_selected {
                        pal.bg_elevated
                    } else {
                        pal.bg_surface
                    }))
                    .border_1()
                    .border_color(rgb(if is_selected {
                        accent_u32
                    } else {
                        pal.border
                    }))
                    .hover(|s| s.bg(rgb(pal.bg_surface_hover)))
                    .flex()
                    .flex_col()
                    .justify_between()
                    // Drag & Drop reordering!
                    .on_drag(
                        DragButtonPayload {
                            from_idx: idx,
                            label: drag_label,
                        },
                        |payload: &DragButtonPayload, _, _, cx| {
                            let label = payload.label.clone();
                            cx.new(move |_| DragGhostView { label })
                        },
                    )
                    .on_drop(cx.listener(move |this, payload: &DragButtonPayload, _, cx| {
                        this.reorder_button(payload.from_idx, idx, cx);
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_button_for_edit(idx, window, cx);
                    }))
                    // Top row: icon + badge/status + quick play/open button
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .size(px(34.0))
                                    .rounded(px(9.0))
                                    .bg(rgb(pal.bg_app))
                                    .border_1()
                                    .border_color(rgb(pal.border_subtle))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(svg_icon(&disp_icon, 17.0, accent_u32)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .when(btn.swipe_audio_process.is_some(), |el| {
                                        el.child(
                                            div()
                                                .px_1()
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(rgb(pal.bg_app))
                                                .text_xs()
                                                .text_color(rgb(pal.warning))
                                                .child("↕"),
                                        )
                                    })
                                    .when(btn.long_press.is_some(), |el| {
                                        el.child(
                                            div()
                                                .px_1()
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(rgb(pal.bg_app))
                                                .text_xs()
                                                .text_color(rgb(pal.text_muted))
                                                .child("2x"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .px_1p5()
                                            .py(px(2.0))
                                            .rounded(px(5.0))
                                            .bg(rgb(pal.bg_app))
                                            .text_xs()
                                            .text_color(rgb(if live_pill.is_some() {
                                                accent_u32
                                            } else {
                                                pal.text_muted
                                            }))
                                            .child(live_pill.map(str::to_string).unwrap_or_else(|| {
                                                if is_folder {
                                                    format!("{} ({})", btn.action.kind_label(), sub_count)
                                                } else if sub_count > 0 {
                                                    format!("PACK ({sub_count})")
                                                } else {
                                                    btn.badge.clone()
                                                }
                                            })),
                                    ),
                            ),
                    )
                    // Bottom row: title + quick run/open icon
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(rgb(pal.text_primary))
                                    .overflow_hidden()
                                    .child(disp_label),
                            )
                            .child(if is_folder {
                                div()
                                    .id(("open-folder", idx))
                                    .cursor_pointer()
                                    .px_2()
                                    .py(px(3.0))
                                    .rounded(px(6.0))
                                    .bg(rgb(pal.accent_soft))
                                    .text_xs()
                                    .text_color(rgb(pal.accent))
                                    .child("Открыть →")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.folder_stack.push(folder_id_dive.clone());
                                        this.inspector_open = false;
                                        this.selected_button_idx = None;
                                        cx.notify();
                                    }))
                            } else {
                                div()
                                    .id(("run-tile", idx))
                                    .cursor_pointer()
                                    .size(px(24.0))
                                    .rounded(px(6.0))
                                    .bg(rgb(pal.bg_app))
                                    .hover(|s| s.bg(rgb(pal.accent_soft)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(svg_icon("play", 11.0, accent_u32))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.test_trigger(btn_id_for_run.clone(), cx);
                                    }))
                            }),
                    )
            }))
    }

    fn toolbar_pill(
        &self,
        id: &'static str,
        label: &'static str,
        pal: CalmPalette,
        on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .cursor_pointer()
            .px_2p5()
            .py_1()
            .rounded(px(7.0))
            .bg(rgb(pal.bg_surface))
            .border_1()
            .border_color(rgb(pal.border))
            .hover(|s| s.bg(rgb(pal.bg_surface_hover)))
            .text_xs()
            .font_semibold()
            .text_color(rgb(pal.text_primary))
            .child(label)
            .on_click(on_click)
    }
}

struct DragGhostView {
    label: String,
}

impl gpui_kit::Render for DragGhostView {
    fn render(
        &mut self,
        _window: &mut gpui_kit::Window,
        _cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .px_3()
            .py_2()
            .rounded(px(10.0))
            .bg(rgb(0x1E2233))
            .border_1()
            .border_color(rgb(0x6366F1))
            .text_xs()
            .font_semibold()
            .text_color(rgb(0xF8FAFC))
            .child(format!("Перемещение: {}", self.label))
    }
}
