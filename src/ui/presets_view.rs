use crate::presets::{self, PRESET_CATEGORIES};
use crate::ui::VeltDeckStudio;
use crate::ui::palette::{CalmPalette, hex_to_u32, svg_icon};
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::input::Input;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, div, px, rgb,
};

impl VeltDeckStudio {
    pub fn render_presets_view(&self, pal: CalmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.in_preset_search.read(cx).value().to_lowercase();
        let all = presets::all_presets();
        let filtered: Vec<_> = all
            .into_iter()
            .filter(|p| {
                let cat_ok = self.preset_category == "Все" || p.category == self.preset_category;
                let q_ok = query.is_empty()
                    || p.title.to_lowercase().contains(&query)
                    || p.subtitle.to_lowercase().contains(&query)
                    || p.category.to_lowercase().contains(&query);
                cat_ok && q_ok
            })
            .collect();
        let templates = presets::page_templates();

        div()
            .id("presets-scroll")
            .flex_1()
            .overflow_y_scroll()
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            // Page templates
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(rgb(pal.text_primary))
                            .child("Готовые шаблоны страниц"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .children(templates.into_iter().enumerate().map(|(i, (name, icon, ids))| {
                                div()
                                    .id(("tpl", i))
                                    .cursor_pointer()
                                    .px_3p5()
                                    .py_2()
                                    .rounded(px(10.0))
                                    .bg(rgb(pal.bg_surface))
                                    .border_1()
                                    .border_color(rgb(pal.border))
                                    .hover(|s| s.bg(rgb(pal.bg_surface_hover)))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(svg_icon(icon, 15.0, pal.accent))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(rgb(pal.text_primary))
                                            .child(format!("+ {name}")),
                                    )
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.add_template_page(name, icon, &ids, window, cx);
                                    }))
                            })),
                    ),
            )
            // Search & categories
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .flex_wrap()
                    .child(
                        div()
                            .w(px(260.0))
                            .child(Input::new(&self.in_preset_search)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_1p5()
                            .children(PRESET_CATEGORIES.iter().enumerate().map(|(i, &cat)| {
                                let active = self.preset_category == cat;
                                div()
                                    .id(("pcat", i))
                                    .cursor_pointer()
                                    .px_3()
                                    .py_1()
                                    .rounded(px(8.0))
                                    .bg(rgb(if active { pal.accent } else { pal.bg_surface }))
                                    .border_1()
                                    .border_color(rgb(if active { pal.accent } else { pal.border }))
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(rgb(if active { 0xFFFFFF } else { pal.text_secondary }))
                                    .child(cat)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.preset_category = cat.to_string();
                                        cx.notify();
                                    }))
                            })),
                    ),
            )
            // Preset cards
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2p5()
                    .children(filtered.into_iter().enumerate().map(|(i, item)| {
                        let accent_col = hex_to_u32(item.accent);
                        let item_c = item.clone();
                        div()
                            .id(("preset-card", i))
                            .cursor_pointer()
                            .w(px(250.0))
                            .p_3()
                            .rounded(px(12.0))
                            .bg(rgb(pal.bg_surface))
                            .border_1()
                            .border_color(rgb(pal.border))
                            .hover(|s| s.bg(rgb(pal.bg_surface_hover)))
                            .flex()
                            .items_center()
                            .gap_3()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.add_preset_to_active_page(&item_c, window, cx);
                            }))
                            .child(
                                div()
                                    .size(px(36.0))
                                    .rounded(px(9.0))
                                    .bg(rgb(pal.bg_elevated))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(svg_icon(item.icon, 17.0, accent_col)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(rgb(pal.text_primary))
                                            .child(item.title),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.text_muted))
                                            .child(item.subtitle),
                                    ),
                            )
                    })),
            )
    }
}
