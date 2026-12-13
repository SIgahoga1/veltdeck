use crate::config::FolderStyle;
use crate::icons::ICON_CATALOG;
use crate::ui::palette::{BUTTON_ACCENTS, CalmPalette, hex_to_u32, svg_icon};
use crate::ui::{DraftActionKind, VeltDeckStudio};
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, div, px, rgb,
};

impl VeltDeckStudio {
    /// Compact slide-out right inspector panel — shown ONLY when a button is clicked.
    pub fn render_inspector_drawer(
        &self,
        pal: CalmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_toggle = self.draft_kind == DraftActionKind::Toggle;
        let is_folder = self.draft_kind == DraftActionKind::Folder;

        div()
            .w(px(330.0))
            .h_full()
            .bg(rgb(pal.bg_sidebar))
            .border_l_1()
            .border_color(rgb(pal.border))
            .flex()
            .flex_col()
            // Header
            .child(
                div()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(rgb(pal.border_subtle))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(rgb(pal.text_primary))
                            .child("Настройка кнопки"),
                    )
                    .child(
                        div()
                            .id("close-inspector")
                            .cursor_pointer()
                            .size(px(26.0))
                            .rounded(px(7.0))
                            .bg(rgb(pal.bg_surface))
                            .hover(|s| s.bg(rgb(pal.bg_surface_hover)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(svg_icon("x", 14.0, pal.text_secondary))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.inspector_open = false;
                                cx.notify();
                            })),
                    ),
            )
            // Body scroll
            .child(
                div()
                    .id("inspector-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    // Name & Badge
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(field_label("Название", pal))
                                    .child(Input::new(&self.in_label)),
                            )
                            .child(
                                div()
                                    .w(px(90.0))
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(field_label("Бейдж", pal))
                                    .child(Input::new(&self.in_badge)),
                            ),
                    )
                    // Tile Span (1x1 / 2x1 / 2x2)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(field_label("Размер плитки", pal))
                            .child(
                                div()
                                    .flex()
                                    .gap_1p5()
                                    .children([(1u8, 1u8, "1×1"), (2, 1, "2×1 Широкая"), (2, 2, "2×2 Крупная")].into_iter().enumerate().map(|(i, (sc, sr, lbl))| {
                                        let active = self.draft_span_cols == sc && self.draft_span_rows == sr;
                                        div()
                                            .id(("span", i))
                                            .cursor_pointer()
                                            .px_2p5()
                                            .py_1()
                                            .rounded(px(7.0))
                                            .bg(rgb(if active { pal.accent } else { pal.bg_surface }))
                                            .border_1()
                                            .border_color(rgb(if active { pal.accent } else { pal.border }))
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(rgb(if active { 0xFFFFFF } else { pal.text_secondary }))
                                            .child(lbl)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.draft_span_cols = sc;
                                                this.draft_span_rows = sr;
                                                cx.notify();
                                            }))
                                    })),
                            ),
                    )
                    // Action kind selector
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(field_label("Тип действия", pal))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_1()
                                    .children(DraftActionKind::ALL.iter().enumerate().map(|(i, &k)| {
                                        let active = self.draft_kind == k;
                                        div()
                                            .id(("kind", i))
                                            .cursor_pointer()
                                            .px_2()
                                            .py(px(4.0))
                                            .rounded(px(6.0))
                                            .bg(rgb(if active { pal.accent } else { pal.bg_surface }))
                                            .border_1()
                                            .border_color(rgb(if active { pal.accent } else { pal.border }))
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(rgb(if active { 0xFFFFFF } else { pal.text_secondary }))
                                            .child(k.label())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.draft_kind = k;
                                                cx.notify();
                                            }))
                                    })),
                            ),
                    )
                    // Target input when applicable
                    .when(self.draft_kind.needs_target_input(), |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(field_label(self.draft_kind.target_hint(), pal))
                                .child(Input::new(&self.in_target)),
                        )
                    })
                    // Folder options
                    .when(is_folder, |el| {
                        let style = self.draft_folder_style;
                        let auto_close = self.draft_folder_auto_close;
                        el.child(
                            div()
                                .p_3()
                                .rounded(px(10.0))
                                .bg(rgb(pal.bg_app))
                                .border_1()
                                .border_color(rgb(pal.border_subtle))
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(field_label("Режим папки", pal))
                                .child(
                                    div()
                                        .flex()
                                        .gap_1p5()
                                        .children([FolderStyle::Nested, FolderStyle::Popup].into_iter().enumerate().map(|(i, st)| {
                                            let active = style == st;
                                            div()
                                                .id(("fstyle", i))
                                                .cursor_pointer()
                                                .flex_1()
                                                .py_1p5()
                                                .rounded(px(7.0))
                                                .bg(rgb(if active { pal.accent } else { pal.bg_surface }))
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(rgb(if active { 0xFFFFFF } else { pal.text_secondary }))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(st.label())
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.draft_folder_style = st;
                                                    cx.notify();
                                                }))
                                        })),
                                )
                                .child(
                                    div()
                                        .id("toggle-folder-autoclose")
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .text_xs()
                                        .text_color(rgb(pal.text_secondary))
                                        .child("Автовозврат после тапа")
                                        .child(
                                            div()
                                                .px_2()
                                                .py(px(2.0))
                                                .rounded(px(6.0))
                                                .bg(rgb(if auto_close { pal.success } else { pal.bg_surface }))
                                                .text_color(rgb(if auto_close { 0xFFFFFF } else { pal.text_muted }))
                                                .child(if auto_close { "ВКЛ" } else { "ВЫКЛ" }),
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.draft_folder_auto_close = !this.draft_folder_auto_close;
                                            cx.notify();
                                        })),
                                ),
                        )
                    })
                    // Toggle ON/OFF editor
                    .when(is_toggle, |el| {
                        el.child(
                            div()
                                .p_3()
                                .rounded(px(10.0))
                                .bg(rgb(pal.bg_app))
                                .border_1()
                                .border_color(rgb(pal.border_subtle))
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(field_label("Состояние ВКЛ (текст / хоткей)", pal))
                                .child(Input::new(&self.in_toggle_on_label))
                                .child(Input::new(&self.in_toggle_on_keys))
                                .child(field_label("Состояние ВЫКЛ (текст / хоткей)", pal))
                                .child(Input::new(&self.in_toggle_off_label))
                                .child(Input::new(&self.in_toggle_off_keys)),
                        )
                    })
                    // Swipe Volume & Long-press 2nd action
                    .child(
                        div()
                            .p_3()
                            .rounded(px(10.0))
                            .bg(rgb(pal.bg_app))
                            .border_1()
                            .border_color(rgb(pal.border_subtle))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(field_label("Свайп ↕ громкости процесса (напр. yamusic-rs)", pal))
                            .child(Input::new(&self.in_swipe_proc))
                            .child(field_label("Долгое нажатие 400 мс (хоткей / путь / URL)", pal))
                            .child(Input::new(&self.in_long_press)),
                    )
                    // Accent color picker
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(field_label("Акцент плитки", pal))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .children(BUTTON_ACCENTS.iter().enumerate().map(|(i, &(_, hex))| {
                                        let active = self.draft_accent.eq_ignore_ascii_case(hex);
                                        let col = hex_to_u32(hex);
                                        div()
                                            .id(("bacc", i))
                                            .cursor_pointer()
                                            .size(px(24.0))
                                            .rounded(px(99.0))
                                            .bg(rgb(col))
                                            .border_2()
                                            .border_color(rgb(if active { 0xFFFFFF } else { col }))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.draft_accent = hex.to_string();
                                                cx.notify();
                                            }))
                                    })),
                            ),
                    )
                    // Lucide vector icon picker
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(field_label("Векторная иконка (Lucide)", pal))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_1()
                                    .children(ICON_CATALOG.iter().enumerate().map(|(i, &(key, _))| {
                                        let active = self.draft_icon == key;
                                        div()
                                            .id(("ico", i))
                                            .cursor_pointer()
                                            .size(px(30.0))
                                            .rounded(px(7.0))
                                            .bg(rgb(if active { pal.accent_soft } else { pal.bg_surface }))
                                            .border_1()
                                            .border_color(rgb(if active { pal.accent } else { pal.border_subtle }))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(svg_icon(
                                                key,
                                                15.0,
                                                if active { pal.accent } else { pal.text_secondary },
                                            ))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.draft_icon = key.to_string();
                                                cx.notify();
                                            }))
                                    })),
                            ),
                    ),
            )
            // Sticky Footer Save / Delete
            .child(
                div()
                    .p_3()
                    .border_t_1()
                    .border_color(rgb(pal.border_subtle))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("save-selected-btn")
                            .cursor_pointer()
                            .flex_1()
                            .py_2()
                            .rounded(px(9.0))
                            .bg(rgb(pal.accent))
                            .text_xs()
                            .font_semibold()
                            .text_color(rgb(0xFFFFFF))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child("Сохранить и обновить")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_selected_button(cx);
                            })),
                    )
                    .child(
                        div()
                            .id("delete-selected-btn")
                            .cursor_pointer()
                            .px_3()
                            .py_2()
                            .rounded(px(9.0))
                            .bg(rgb(pal.bg_surface))
                            .border_1()
                            .border_color(rgb(pal.danger))
                            .text_xs()
                            .font_semibold()
                            .text_color(rgb(pal.danger))
                            .child("Удалить")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.delete_selected_button(window, cx);
                            })),
                    ),
            )
    }
}

fn field_label(text: &str, pal: CalmPalette) -> impl IntoElement {
    div()
        .text_xs()
        .font_semibold()
        .text_color(rgb(pal.text_secondary))
        .child(text.to_string())
}
