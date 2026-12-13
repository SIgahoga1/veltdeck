use crate::audio;
use crate::config::{
    AccentPalette, ButtonAction, DeckButton, DeckConfig, DeckTheme, FolderConfig, FolderStyle,
    RecorderQuality, ReplayBufferMode,
};
use crate::icons::ICON_CATALOG;
use crate::presets::{self, PRESET_CATEGORIES};
use crate::system::SystemTelemetry;
use crate::ui::widgets::{
    BUTTON_ACCENTS, CalmPalette, card, chip, field_label, hex_to_u32, render_qr_box, svg_icon,
    toggle_row,
};
use crate::ui::{DraftActionKind, DragButtonPayload, VeltDeckStudio};
use crate::usb_bridge::{ConnectionSnapshot, QrMatrix};
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px, rgb,
};
use std::collections::HashMap;

struct DragGhostView(String);
impl gpui_kit::Render for DragGhostView {
    fn render(&mut self, _: &mut gpui_kit::Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3().py_2().rounded(px(10.0)).bg(rgb(0x1E2233))
            .border_1().border_color(rgb(0x6366F1))
            .text_xs().font_semibold().text_color(rgb(0xF8FAFC))
            .child(format!("Перемещение: {}", self.0))
    }
}

impl VeltDeckStudio {
    pub fn active_buttons_slice<'a>(&self, cfg: &'a DeckConfig) -> (String, usize, &'a [DeckButton]) {
        let Some(page) = cfg.pages.get(self.selected_page) else {
            return ("Пульт".into(), 3, &[]);
        };
        let (mut name, mut cols, mut slice) = (page.name.clone(), page.columns.clamp(2, 4), page.buttons.as_slice());
        for fid in &self.folder_stack {
            if let Some(ButtonAction::Folder(f)) = slice.iter().find(|b| &b.id == fid).map(|b| &b.action) {
                name = slice.iter().find(|b| &b.id == fid).map(|b| b.label.clone()).unwrap_or(name);
                cols = f.columns.clamp(2, 4);
                slice = &f.buttons;
            } else {
                break;
            }
        }
        (name, cols, slice)
    }

    // === 1. COMPACT DECK VIEW (Drag & Drop + Folders + Live Mic VU / Replay / SMTC) ===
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
        let np = self.hub.now_playing_arc();
        let replay = self.hub.capture.replay_status();
        let logs = self.hub.snapshot_activity();
        let tile_w = match (cols, self.inspector_open) {
            (2, false) => 270.0, (2, true) => 210.0,
            (3, false) => 218.0, (3, true) => 176.0,
            (_, false) => 172.0, (_, true) => 142.0,
        };

        div().flex_1().flex().flex_col().overflow_hidden()
            // Top Toolbar
            .child(
                div().px_5().py_3().border_b_1().border_color(rgb(pal.border_subtle))
                    .flex().items_center().justify_between().gap_3()
                    .child(
                        div().flex().items_center().gap_2()
                            .when(in_folder, |el| {
                                el.child(chip("fback", "← Назад", false, pal, cx.listener(|t, _, _, cx| {
                                    t.folder_stack.pop(); t.inspector_open = false; cx.notify();
                                })))
                            })
                            .child(div().text_base().font_semibold().text_color(rgb(pal.text_primary)).child(title))
                            .child(div().text_xs().text_color(rgb(pal.text_muted)).child("· Drag&Drop перестановка · клик = редактор")),
                    )
                    .child(
                        div().flex().items_center().gap_1p5()
                            .children([2usize, 3, 4].into_iter().map(|c| {
                                chip(("cols", c), format!("{c}к"), cols == c, pal, cx.listener(move |t, _, _, cx| t.set_current_columns(c, cx)))
                            }))
                            .child(chip("add-s", "+ Кнопка", false, pal, cx.listener(|t, _, w, cx| {
                                t.add_new_button(ButtonAction::OpenUrl { url: "https://".into() }, "Новая кнопка", "zap", "WEB", w, cx);
                            })))
                            .child(chip("add-t", "+ Перекл.", false, pal, cx.listener(|t, _, w, cx| t.add_blank_toggle(w, cx))))
                            .child(chip("add-f", "+ Папка", false, pal, cx.listener(|t, _, w, cx| {
                                t.add_new_button(ButtonAction::Folder(Box::new(FolderConfig { style: FolderStyle::Nested, auto_close: false, columns: 3, buttons: vec![] })), "Новая папка", "folder", "FOLDER", w, cx);
                            })))
                            .child(chip("add-p", "+ Пак", false, pal, cx.listener(|t, _, w, cx| {
                                t.add_new_button(ButtonAction::MultiAction { steps: vec![] }, "Новый пак", "layers", "PACK", w, cx);
                            }))),
                    ),
            )
            // Live Status Strip (Mic VU + Replay + Now Playing / Telemetry)
            .child(
                div().px_5().py_2().border_b_1().border_color(rgb(pal.border_subtle)).bg(rgb(pal.bg_sidebar))
                    .flex().items_center().justify_between().gap_3()
                    .child(
                        div().flex().items_center().gap_2p5()
                            .child(
                                div().id("q-mic").cursor_pointer().px_2p5().py_1().rounded(px(8.0)).bg(rgb(pal.bg_surface))
                                    .border_1().border_color(rgb(if tel.mic_muted { pal.danger } else { pal.border }))
                                    .flex().items_center().gap_2()
                                    .on_click(cx.listener(|t, _, _, _| {
                                        t.hub.spawn_blocking(|h| { let _ = audio::toggle_mic_mute(); h.broadcast_telemetry_now(); });
                                    }))
                                    .child(svg_icon(if tel.mic_muted { "mic-off" } else { "mic" }, 13.0, if tel.mic_muted { pal.danger } else { pal.success }))
                                    .child(
                                        div().w(px(46.0)).h(px(5.0)).rounded(px(3.0)).bg(rgb(pal.bg_elevated)).overflow_hidden()
                                            .child(div().h_full().w(px(if tel.mic_muted { 0.0 } else { (tel.mic_peak as f32 / 100.0) * 46.0 })).bg(rgb(pal.success))),
                                    ),
                            )
                            .child(chip(
                                "q-rep",
                                if replay.active { format!("Replay {}с/{}с · {}МБ", replay.buffered_seconds, replay.max_seconds, replay.ram_mb) } else { "Replay: Выкл".into() },
                                replay.active,
                                pal,
                                cx.listener(|t, _, _, _| t.hub.spawn_blocking(|h| { let _ = h.toggle_replay_now("PC"); })),
                            ))
                            .when(replay.active, |el| {
                                el.child(chip("q-clip", "Сохранить клип", true, pal, cx.listener(|t, _, _, _| {
                                    t.hub.spawn_blocking(|h| { let _ = h.save_replay_clip_now("PC", None); });
                                })))
                            }),
                    )
                    .child(
                        div().flex().items_center().gap_2().text_xs().text_color(rgb(pal.text_secondary))
                            .child(if np.active {
                                format!("♪ {}{}", np.title.chars().take(28).collect::<String>(),
                                    if np.artist.is_empty() { String::new() } else { format!(" — {}", np.artist.chars().take(20).collect::<String>()) })
                            } else {
                                format!("CPU {}% · RAM {}%{}", tel.cpu_percent, tel.ram_percent,
                                    if tel.gpu_temp_c > 0 { format!(" · GPU {}°C", tel.gpu_temp_c) } else { String::new() })
                            }),
                    ),
            )
            // Drag & Drop Grid
            .child(
                div().id("deck-scroll").flex_1().overflow_y_scroll().p_5().child(
                    div().flex().flex_wrap().gap(px(10.0)).children(buttons.iter().enumerate().map(|(idx, btn)| {
                        let sel = self.inspector_open && self.selected_button_idx == Some(idx);
                        let is_folder = matches!(btn.action, ButtonAction::Folder(_));
                        let (lbl, ico, acc, live) = live_tile_visuals(btn, tel, toggles);
                        let acc_u32 = hex_to_u32(&acc);
                        let sc = btn.span_cols.clamp(1, 2) as f32;
                        let w_px = tile_w * sc + 10.0 * (sc - 1.0);
                        let h_px = if btn.span_rows >= 2 { 154.0 } else { 112.0 };
                        let (run_id, div_id, ghost) = (btn.id.clone(), btn.id.clone(), lbl.clone());

                        div().id(("tile", idx)).cursor_pointer().w(px(w_px)).h(px(h_px)).p_3().rounded(px(13.0))
                            .bg(rgb(if sel { pal.bg_elevated } else { pal.bg_surface }))
                            .border_1().border_color(rgb(if sel { acc_u32 } else { pal.border }))
                            .hover(|s| s.bg(rgb(pal.bg_surface_hover)))
                            .flex().flex_col().justify_between()
                            .on_drag(DragButtonPayload { from_idx: idx, label: ghost }, |p, _, _, cx| cx.new(|_| DragGhostView(p.label.clone())))
                            .on_drop(cx.listener(move |t, p: &DragButtonPayload, _, cx| t.reorder_button(p.from_idx, idx, cx)))
                            .on_click(cx.listener(move |t, _, w, cx| t.select_button_for_edit(idx, w, cx)))
                            .child(
                                div().flex().items_center().justify_between()
                                    .child(div().size(px(34.0)).rounded(px(9.0)).bg(rgb(pal.bg_app)).flex().items_center().justify_center().child(svg_icon(&ico, 17.0, acc_u32)))
                                    .child(div().px_1p5().py(px(2.0)).rounded(px(5.0)).bg(rgb(pal.bg_app)).text_xs()
                                        .text_color(rgb(if live.is_some() { acc_u32 } else { pal.text_muted }))
                                        .child(live.unwrap_or_else(|| btn.badge.clone()))),
                            )
                            .child(
                                div().flex().items_center().justify_between().gap_2()
                                    .child(div().flex_1().text_xs().font_semibold().text_color(rgb(pal.text_primary)).overflow_hidden().child(lbl))
                                    .child(if is_folder {
                                        chip(("open-f", idx), "Открыть →", false, pal, cx.listener(move |t, _, _, cx| {
                                            t.folder_stack.push(div_id.clone()); t.inspector_open = false; t.selected_button_idx = None; cx.notify();
                                        })).into_any_element()
                                    } else {
                                        div().id(("run-b", idx)).cursor_pointer().size(px(24.0)).rounded(px(6.0)).bg(rgb(pal.bg_app))
                                            .flex().items_center().justify_center().child(svg_icon("play", 11.0, acc_u32))
                                            .on_click(cx.listener(move |t, _, _, cx| t.test_trigger(run_id.clone(), cx)))
                                            .into_any_element()
                                    }),
                            )
                    })),
                ),
            )
            // Bottom Activity Strip
            .child(
                div().px_5().py_2().border_t_1().border_color(rgb(pal.border_subtle)).bg(rgb(pal.bg_sidebar))
                    .flex().items_center().justify_between().text_xs().text_color(rgb(pal.text_muted))
                    .child(logs.first().map(|l| format!("[{}] {} — {}", l.time, l.label, l.detail)).unwrap_or_else(|| "Готов к работе".into()))
                    .child(format!("Слотов: {} · Порт :{}", buttons.len(), cfg.port)),
            )
    }

    // === 2. SLIDE-OUT RIGHT INSPECTOR ===
    pub fn render_inspector_drawer(&self, pal: CalmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        div().w(px(330.0)).h_full().bg(rgb(pal.bg_sidebar)).border_l_1().border_color(rgb(pal.border)).flex().flex_col()
            .child(
                div().px_4().py_3().border_b_1().border_color(rgb(pal.border_subtle)).flex().items_center().justify_between()
                    .child(div().text_sm().font_semibold().text_color(rgb(pal.text_primary)).child("Настройка кнопки"))
                    .child(div().id("cls-ins").cursor_pointer().size(px(26.0)).rounded(px(7.0)).bg(rgb(pal.bg_surface))
                        .flex().items_center().justify_center().child(svg_icon("x", 14.0, pal.text_secondary))
                        .on_click(cx.listener(|t, _, _, cx| { t.inspector_open = false; cx.notify(); }))),
            )
            .child(
                div().id("ins-scroll").flex_1().overflow_y_scroll().p_4().flex().flex_col().gap_3()
                    .child(div().flex().gap_2()
                        .child(div().flex_1().flex().flex_col().gap_1().child(field_label("Название", pal)).child(Input::new(&self.in_label)))
                        .child(div().w(px(90.0)).flex().flex_col().gap_1().child(field_label("Бейдж", pal)).child(Input::new(&self.in_badge))))
                    .child(div().flex().flex_col().gap_1().child(field_label("Размер плитки", pal)).child(
                        div().flex().gap_1p5().children([(1u8, 1u8, "1×1"), (2, 1, "2×1 Широкая"), (2, 2, "2×2 Крупная")].into_iter().enumerate().map(|(i, (sc, sr, l))| {
                            chip(("sp", i), l, self.draft_span_cols == sc && self.draft_span_rows == sr, pal, cx.listener(move |t, _, _, cx| {
                                t.draft_span_cols = sc; t.draft_span_rows = sr; cx.notify();
                            }))
                        })),
                    ))
                    .child(div().flex().flex_col().gap_1().child(field_label("Тип действия", pal)).child(
                        div().flex().flex_wrap().gap_1().children(DraftActionKind::ALL.iter().enumerate().map(|(i, &k)| {
                            chip(("kd", i), k.label(), self.draft_kind == k, pal, cx.listener(move |t, _, _, cx| { t.draft_kind = k; cx.notify(); }))
                        })),
                    ))
                    .when(self.draft_kind.needs_target_input(), |el| {
                        el.child(div().flex().flex_col().gap_1().child(field_label(self.draft_kind.target_hint(), pal)).child(Input::new(&self.in_target)))
                    })
                    .when(self.draft_kind == DraftActionKind::Folder, |el| {
                        el.child(card(pal)
                            .child(field_label("Режим папки", pal))
                            .child(div().flex().gap_1p5().children([FolderStyle::Nested, FolderStyle::Popup].into_iter().enumerate().map(|(i, st)| {
                                chip(("fs", i), st.label(), self.draft_folder_style == st, pal, cx.listener(move |t, _, _, cx| { t.draft_folder_style = st; cx.notify(); }))
                            })))
                            .child(toggle_row("f-ac", "Автовозврат после тапа", self.draft_folder_auto_close, pal, cx.listener(|t, _, _, cx| {
                                t.draft_folder_auto_close = !t.draft_folder_auto_close; cx.notify();
                            }))))
                    })
                    .when(self.draft_kind == DraftActionKind::Toggle, |el| {
                        el.child(card(pal)
                            .child(field_label("ВКЛ (текст / хоткей)", pal)).child(Input::new(&self.in_toggle_on_label)).child(Input::new(&self.in_toggle_on_keys))
                            .child(field_label("ВЫКЛ (текст / хоткей)", pal)).child(Input::new(&self.in_toggle_off_label)).child(Input::new(&self.in_toggle_off_keys)))
                    })
                    .child(card(pal)
                        .child(field_label("Свайп ↕ громкости процесса (напр. yamusic-rs)", pal)).child(Input::new(&self.in_swipe_proc))
                        .child(field_label("Долгое нажатие 400 мс (хоткей / URL / .exe)", pal)).child(Input::new(&self.in_long_press)))
                    .child(div().flex().flex_col().gap_1().child(field_label("Акцент", pal)).child(
                        div().flex().flex_wrap().gap_2().children(BUTTON_ACCENTS.iter().enumerate().map(|(i, &hex)| {
                            let col = hex_to_u32(hex);
                            let act = self.draft_accent.eq_ignore_ascii_case(hex);
                            div().id(("ba", i)).cursor_pointer().size(px(22.0)).rounded(px(99.0)).bg(rgb(col))
                                .border_2().border_color(rgb(if act { 0xFFFFFF } else { col }))
                                .on_click(cx.listener(move |t, _, _, cx| { t.draft_accent = hex.into(); cx.notify(); }))
                        })),
                    ))
                    .child(div().flex().flex_col().gap_1().child(field_label("Иконка Lucide", pal)).child(
                        div().flex().flex_wrap().gap_1().children(ICON_CATALOG.iter().enumerate().map(|(i, &(key, _))| {
                            let act = self.draft_icon == key;
                            div().id(("ic", i)).cursor_pointer().size(px(28.0)).rounded(px(7.0))
                                .bg(rgb(if act { pal.accent_soft } else { pal.bg_surface }))
                                .border_1().border_color(rgb(if act { pal.accent } else { pal.border_subtle }))
                                .flex().items_center().justify_center()
                                .child(svg_icon(key, 14.0, if act { pal.accent } else { pal.text_secondary }))
                                .on_click(cx.listener(move |t, _, _, cx| { t.draft_icon = key.into(); cx.notify(); }))
                        })),
                    )),
            )
            .child(
                div().p_3().border_t_1().border_color(rgb(pal.border_subtle)).flex().gap_2()
                    .child(div().id("sv-b").cursor_pointer().flex_1().py_2().rounded(px(9.0)).bg(rgb(pal.accent))
                        .text_xs().font_semibold().text_color(rgb(0xFFFFFF)).flex().items_center().justify_center()
                        .child("Сохранить и обновить").on_click(cx.listener(|t, _, _, cx| t.save_selected_button(cx))))
                    .child(div().id("dl-b").cursor_pointer().px_3().py_2().rounded(px(9.0)).bg(rgb(pal.bg_surface))
                        .border_1().border_color(rgb(pal.danger)).text_xs().font_semibold().text_color(rgb(pal.danger))
                        .child("Удалить").on_click(cx.listener(|t, _, w, cx| t.delete_selected_button(w, cx)))),
            )
    }

    // === 3. SMART PC & FORK ANALYZER ===
    pub fn render_analyzer_view(&self, pal: CalmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let report_opt = self.hub.discovery_arc();
        let cfg = self.hub.config_arc();
        let opt = self.hub.analytics.analyze(&cfg);

        div().id("an-scroll").flex_1().overflow_y_scroll().p_5().flex().flex_col().gap_4()
            .child(
                card(pal).child(
                    div().flex().items_center().justify_between().gap_4()
                        .child(div().flex().flex_col().gap_1()
                            .child(div().text_base().font_semibold().text_color(rgb(pal.text_primary)).child("Умный анализатор ПК и форков"))
                            .child(div().text_xs().text_color(rgb(pal.text_secondary)).child("Находит ярлыки, Gravecord / Vesktop / AyuGram / yamusic-rs, игры Steam, извлекает иконки .exe и собирает пульт.")))
                        .child(chip("scan-go", if report_opt.is_some() { "Пересканировать ПК" } else { "Проанализировать ПК" }, true, pal, cx.listener(|t, _, _, cx| t.run_smart_scan(cx)))),
                ),
            )
            .when_some(report_opt, |el, rep| {
                el.child(
                    card(pal)
                        .child(div().flex().items_center().justify_between()
                            .child(div().text_sm().font_semibold().text_color(rgb(pal.text_primary)).child(rep.summary.clone()))
                            .child(chip("apply-sm", "Собрать пульт под мой ПК", true, pal, cx.listener(|t, _, w, cx| t.apply_smart_build(w, cx)))))
                        .child(div().flex().flex_wrap().gap_2().children(rep.apps.iter().enumerate().map(|(i, app)| {
                            let fam = app.family.clone();
                            let sel = self.selected_discovery_families.is_empty() || self.selected_discovery_families.contains(&fam);
                            let col = hex_to_u32(&app.accent);
                            div().id(("da", i)).cursor_pointer().w(px(250.0)).p_2p5().rounded(px(10.0))
                                .bg(rgb(if sel { pal.bg_elevated } else { pal.bg_app }))
                                .border_1().border_color(rgb(if sel { col } else { pal.border_subtle }))
                                .flex().items_center().gap_2p5()
                                .on_click(cx.listener(move |t, _, _, cx| t.toggle_discovery_family(&fam, cx)))
                                .child(svg_icon(&app.icon_lucide, 16.0, col))
                                .child(div().flex_1().flex().flex_col().overflow_hidden()
                                    .child(div().text_xs().font_semibold().text_color(rgb(pal.text_primary))
                                        .child(format!("{}{}", app.display_name, if app.is_fork { " [ФОРК]" } else { "" })))
                                    .child(div().text_xs().text_color(rgb(pal.text_muted)).child(format!("{} · {}", app.process_stem, app.source))))
                        })))
                        .when(!rep.steam_games.is_empty(), |e| {
                            let list: Vec<_> = rep.steam_games.iter().take(8).map(|g| g.name.as_str()).collect();
                            e.child(div().text_xs().text_color(rgb(pal.text_secondary)).child(format!("Steam ({} игр → папка «Игры»): {}", rep.steam_games.len(), list.join(", "))))
                        }),
                )
            })
            .child(
                card(pal)
                    .child(div().flex().justify_between()
                        .child(div().text_sm().font_semibold().text_color(rgb(pal.text_primary)).child("Оптимизация 1-го экрана по статистике кликов"))
                        .child(div().text_xs().text_color(rgb(pal.text_muted)).child(format!("Нажатий: {}", opt.total_clicks))))
                    .when(opt.promote_to_main.is_empty() && opt.archive_to_folder.is_empty(), |el| {
                        el.child(div().text_xs().text_color(rgb(pal.text_secondary)).child("После нескольких нажатий алгоритм предложит поднять частые кнопки на 1-й экран, а редкие убрать в папку."))
                    })
                    .children(opt.promote_to_main.into_iter().enumerate().map(|(i, s)| {
                        let bid = s.button_id.clone();
                        div().flex().items_center().justify_between().p_2().rounded(px(8.0)).bg(rgb(pal.bg_app))
                            .child(div().text_xs().text_color(rgb(pal.text_primary)).child(format!("↑ {} ({}) — {}", s.label, s.page_name, s.reason)))
                            .child(chip(("pr", i), "На 1-й экран", true, pal, cx.listener(move |t, _, _, cx| t.promote_button_to_main(&bid, cx))))
                    })),
            )
    }

    // === 4. PRESETS (69+) & TEMPLATES ===
    pub fn render_presets_view(&self, pal: CalmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let q = self.in_preset_search.read(cx).value().to_lowercase();
        let filtered: Vec<_> = presets::all_presets().into_iter().filter(|p| {
            (self.preset_category == "Все" || p.category == self.preset_category)
                && (q.is_empty() || p.title.to_lowercase().contains(&q) || p.subtitle.to_lowercase().contains(&q))
        }).collect();

        div().id("pre-scroll").flex_1().overflow_y_scroll().p_5().flex().flex_col().gap_4()
            .child(div().flex().flex_wrap().gap_2().children(presets::page_templates().into_iter().enumerate().map(|(i, (name, icon, ids))| {
                chip(("tpl", i), format!("+ Шаблон «{name}»"), false, pal, cx.listener(move |t, _, w, cx| t.add_template_page(name, icon, &ids, w, cx)))
            })))
            .child(div().flex().items_center().gap_3().flex_wrap()
                .child(div().w(px(250.0)).child(Input::new(&self.in_preset_search)))
                .child(div().flex().flex_wrap().gap_1p5().children(PRESET_CATEGORIES.iter().enumerate().map(|(i, &cat)| {
                    chip(("pc", i), cat, self.preset_category == cat, pal, cx.listener(move |t, _, _, cx| { t.preset_category = cat.into(); cx.notify(); }))
                }))))
            .child(div().flex().flex_wrap().gap_2p5().children(filtered.into_iter().enumerate().map(|(i, item)| {
                let col = hex_to_u32(item.accent);
                let c = item.clone();
                div().id(("pcard", i)).cursor_pointer().w(px(248.0)).p_3().rounded(px(12.0)).bg(rgb(pal.bg_surface))
                    .border_1().border_color(rgb(pal.border)).hover(|s| s.bg(rgb(pal.bg_surface_hover)))
                    .flex().items_center().gap_3()
                    .on_click(cx.listener(move |t, _, w, cx| t.add_preset_to_active_page(&c, w, cx)))
                    .child(div().size(px(34.0)).rounded(px(9.0)).bg(rgb(pal.bg_elevated)).flex().items_center().justify_center().child(svg_icon(item.icon, 16.0, col)))
                    .child(div().flex_1().flex().flex_col().overflow_hidden()
                        .child(div().text_xs().font_semibold().text_color(rgb(pal.text_primary)).child(item.title))
                        .child(div().text_xs().text_color(rgb(pal.text_muted)).child(item.subtitle)))
            })))
    }

    // === 5. SETTINGS, QR, PAIRING, TRAY & INSTANT REPLAY ===
    pub fn render_settings_view(&self, cfg: &DeckConfig, conn: &ConnectionSnapshot, pal: CalmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let autostart = audio::is_autostart_enabled();
        let caps = self.hub.capture.capabilities();
        let rep = self.hub.capture.replay_status();
        let pending = self.hub.snapshot_pending_pairings();
        let qr = QrMatrix::generate(&conn.wifi_url).ok();

        div().id("set-scroll").flex_1().overflow_y_scroll().p_5().flex().flex_col().gap_4()
            // Connection & Pairing
            .child(
                card(pal).child(
                    div().flex().gap_5().items_start()
                        .child(div().flex().flex_col().items_center().gap_1p5()
                            .child(render_qr_box(qr.as_ref()))
                            .child(div().text_xs().text_color(rgb(pal.text_muted)).child(conn.wifi_url.clone())))
                        .child(div().flex_1().flex().flex_col().gap_2p5()
                            .child(div().text_sm().font_semibold().text_color(rgb(pal.text_primary)).child("Подключение Android (USB / Wi-Fi) · Wake-on-LAN"))
                            .child(div().flex().gap_2()
                                .child(chip("usb-o", "Открыть на Android по USB", true, pal, cx.listener(|t, _, _, cx| t.trigger_usb_bridge(true, cx))))
                                .child(chip("usb-r", "Обновить сеть / ADB", false, pal, cx.listener(|t, _, _, cx| t.trigger_usb_bridge(false, cx)))))
                            .child(div().text_xs().text_color(rgb(pal.text_secondary))
                                .child(format!("USB: {} · MAC (WoL): {}", conn.usb_status_note, if self.hub.mac_address.is_empty() { "—" } else { &self.hub.mac_address })))
                            .child(div().flex().flex_wrap().gap_1p5().children(conn.lan_candidates.iter().enumerate().map(|(i, c)| {
                                let ip = c.ip.clone();
                                chip(("lan", i), format!("{} ({}){}", c.iface, c.ip, if c.is_vpn_or_virtual { " VPN" } else { "" }), conn.wifi_ip.as_deref() == Some(c.ip.as_str()), pal, cx.listener(move |t, _, _, cx| t.set_preferred_ip(ip.clone(), cx)))
                            })))
                            .child(toggle_row("t-pair", &format!("Подтверждение новых Wi-Fi устройств · Онлайн: {}", self.hub.connected_count()), cfg.pairing.require_pairing, pal, cx.listener(|t, _, _, cx| {
                                t.mutate_cfg(cx, |c| c.pairing.require_pairing = !c.pairing.require_pairing);
                            })))
                            .children(pending.into_iter().enumerate().map(|(i, p)| {
                                let (d1, d2) = (p.device_id.clone(), p.device_id.clone());
                                div().p_2().rounded(px(8.0)).bg(rgb(pal.accent_soft)).flex().items_center().justify_between()
                                    .child(div().text_xs().font_semibold().child(format!("Запрос: {} ({})", p.device_name, p.requested_at)))
                                    .child(div().flex().gap_1p5()
                                        .child(chip(("pok", i), "Разрешить", true, pal, cx.listener(move |t, _, _, cx| { t.hub.approve_device(&d1); cx.notify(); })))
                                        .child(chip(("pno", i), "Отклонить", false, pal, cx.listener(move |t, _, _, cx| { t.hub.reject_device(&d2); cx.notify(); }))))
                            }))),
                ),
            )
            // Appearance
            .child(
                card(pal)
                    .child(div().text_sm().font_semibold().text_color(rgb(pal.text_primary)).child("Тема и 5 спокойных акцентных палитр"))
                    .child(div().flex().justify_between().flex_wrap().gap_2()
                        .child(div().flex().gap_1p5().children([DeckTheme::Dark, DeckTheme::Light].into_iter().enumerate().map(|(i, th)| {
                            chip(("th", i), th.label(), cfg.theme == th, pal, cx.listener(move |t, _, _, cx| t.set_theme(th, cx)))
                        })))
                        .child(div().flex().gap_1p5().children(AccentPalette::ALL.iter().enumerate().map(|(i, &ap)| {
                            chip(("ap", i), ap.label(), cfg.accent_palette == ap, pal, cx.listener(move |t, _, _, cx| t.mutate_cfg(cx, |c| c.accent_palette = ap)))
                        }))))
                    .child(toggle_row("t-dyn", "Мягкая подсветка в тон обложки трека (SMTC)", cfg.dynamic_track_accent, pal, cx.listener(|t, _, _, cx| t.mutate_cfg(cx, |c| c.dynamic_track_accent = !c.dynamic_track_accent)))),
            )
            // Tray & Automation
            .child(
                card(pal)
                    .child(div().text_sm().font_semibold().text_color(rgb(pal.text_primary)).child("Системный трей Windows и автоматика"))
                    .child(toggle_row("t-min", "Сворачивать в трей по × (сервер продолжает работать)", cfg.minimize_to_tray, pal, cx.listener(|t, _, _, cx| t.mutate_cfg(cx, |c| c.minimize_to_tray = !c.minimize_to_tray))))
                    .child(toggle_row("t-smin", "Запускать свёрнутым в трей (--minimized)", cfg.start_minimized, pal, cx.listener(|t, _, _, cx| {
                        let next = !t.hub.config_arc().start_minimized;
                        t.mutate_cfg(cx, |c| c.start_minimized = next);
                        if audio::is_autostart_enabled() { let _ = audio::set_autostart(true, next); }
                    })))
                    .child(toggle_row("t-auto", "Автозапуск VeltDeck вместе с Windows", autostart, pal, cx.listener(move |t, _, _, cx| {
                        let _ = audio::set_autostart(!autostart, t.hub.config_arc().start_minimized); cx.notify();
                    })))
                    .child(toggle_row("t-sw", "Авто-переключение страницы пульта под активное окно/игру", cfg.auto_switch_enabled, pal, cx.listener(|t, _, _, cx| t.mutate_cfg(cx, |c| c.auto_switch_enabled = !c.auto_switch_enabled)))),
            )
            // Built-in Instant Replay
            .child(
                card(pal)
                    .child(div().flex().items_center().justify_between()
                        .child(div().text_sm().font_semibold().text_color(rgb(pal.text_primary)).child(format!("Встроенный Instant Replay (без NVIDIA · {})", caps.encoder_name)))
                        .child(chip("s-rep", if rep.active { "Остановить буфер" } else { "Запустить буфер" }, rep.active, pal, cx.listener(|t, _, _, _| {
                            t.hub.spawn_blocking(|h| { let _ = h.toggle_replay_now("PC"); });
                        }))))
                    .child(div().flex().justify_between().flex_wrap().gap_2()
                        .child(div().flex().gap_1p5().children([ReplayBufferMode::Ram, ReplayBufferMode::Disk].into_iter().enumerate().map(|(i, m)| {
                            chip(("rm", i), m.label(), cfg.replay.buffer_mode == m, pal, cx.listener(move |t, _, _, cx| t.mutate_cfg(cx, |c| c.replay.buffer_mode = m)))
                        })))
                        .child(div().flex().gap_1().children([(30u32, "30с"), (60, "1м"), (180, "3м"), (300, "5м"), (600, "10м")].into_iter().enumerate().map(|(i, (s, l))| {
                            chip(("rd", i), l, cfg.replay.duration_sec == s, pal, cx.listener(move |t, _, _, cx| t.mutate_cfg(cx, |c| c.replay.duration_sec = s)))
                        }))))
                    .child(toggle_row("t-rg", "Автозапуск буфера при входе в игру", cfg.replay.auto_on_game, pal, cx.listener(|t, _, _, cx| t.mutate_cfg(cx, |c| c.replay.auto_on_game = !c.replay.auto_on_game))))
                    .child(toggle_row("t-rmic", "Писать микрофон в клип Replay", cfg.replay.record_mic, pal, cx.listener(|t, _, _, cx| t.mutate_cfg(cx, |c| c.replay.record_mic = !c.replay.record_mic))))
                    .child(toggle_row("t-rcb", "Автокопирование клипа в буфер Windows (Ctrl+V)", cfg.replay.copy_to_clipboard, pal, cx.listener(|t, _, _, cx| t.mutate_cfg(cx, |c| c.replay.copy_to_clipboard = !c.replay.copy_to_clipboard)))),
            )
            // Recorder, Ping & OBS
            .child(
                card(pal)
                    .child(div().text_sm().font_semibold().text_color(rgb(pal.text_primary)).child("Качество записи, Ping и OBS WebSocket"))
                    .child(div().flex().gap_1p5().children([RecorderQuality::High, RecorderQuality::Medium, RecorderQuality::Compact].into_iter().enumerate().map(|(i, q)| {
                        chip(("rq", i), q.label(), cfg.recorder.quality == q, pal, cx.listener(move |t, _, _, cx| t.mutate_cfg(cx, |c| { c.recorder.quality = q; c.replay.quality = q; })))
                    })))
                    .child(div().flex().gap_2()
                        .child(div().flex_1().child(Input::new(&self.in_rec_dir)))
                        .child(div().w(px(140.0)).child(Input::new(&self.in_ping_host)))
                        .child(div().w(px(140.0)).child(Input::new(&self.in_obs_host)))
                        .child(div().w(px(130.0)).child(Input::new(&self.in_obs_pass))))
                    .child(chip("sv-set", "Сохранить параметры", true, pal, cx.listener(|t, _, _, cx| t.save_app_settings(cx)))),
            )
    }
}

fn live_tile_visuals(
    btn: &DeckButton,
    tel: &SystemTelemetry,
    toggles: &HashMap<String, bool>,
) -> (String, String, String, Option<String>) {
    match &btn.action {
        ButtonAction::Toggle(t) => {
            if toggles.get(&btn.id).copied().unwrap_or(false) {
                (t.on_label.clone(), t.on_icon.clone(), t.on_accent.clone(), Some("ON".into()))
            } else {
                (t.off_label.clone(), t.off_icon.clone(), t.off_accent.clone(), Some("OFF".into()))
            }
        }
        ButtonAction::SystemMicMute => {
            if tel.mic_muted { ("Микрофон ВЫКЛ".into(), "mic-off".into(), "#EF4444".into(), Some("MUTED".into())) }
            else { (btn.label.clone(), "mic".into(), "#10B981".into(), Some("LIVE".into())) }
        }
        ButtonAction::ScreenRecord if tel.recording_active => (
            format!("REC {:02}:{:02}", tel.recording_seconds / 60, tel.recording_seconds % 60),
            "circle-dot".into(), "#EF4444".into(), Some("REC".into()),
        ),
        ButtonAction::ReplayToggle => {
            if tel.replay_active { (format!("Replay {}с", tel.replay_buffered_sec), "radio".into(), "#10B981".into(), Some("ON".into())) }
            else { (btn.label.clone(), btn.icon.clone(), btn.accent.clone(), Some("OFF".into())) }
        }
        ButtonAction::Folder(f) => (
            btn.label.clone(), btn.icon.clone(), btn.accent.clone(),
            Some(format!("{} ({})", btn.action.kind_label(), f.buttons.len())),
        ),
        ButtonAction::MultiAction { steps } => (
            btn.label.clone(), btn.icon.clone(), btn.accent.clone(),
            Some(format!("PACK ({})", steps.len())),
        ),
        _ => (btn.label.clone(), btn.icon.clone(), btn.accent.clone(), None),
    }
}
