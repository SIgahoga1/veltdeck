use crate::ui::VeltDeckStudio;
use crate::ui::palette::{CalmPalette, hex_to_u32, svg_icon};
use gpui_kit::base::StyledExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, div, px, rgb,
};

impl VeltDeckStudio {
    pub fn render_analyzer_view(&self, pal: CalmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let report_opt = self.hub.snapshot_discovery();
        let cfg = self.hub.snapshot_config();
        let opt_report = self.hub.analytics.analyze(&cfg);

        div()
            .id("analyzer-scroll")
            .flex_1()
            .overflow_y_scroll()
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            // Header Card
            .child(
                div()
                    .p_4()
                    .rounded(px(14.0))
                    .bg(rgb(pal.bg_surface))
                    .border_1()
                    .border_color(rgb(pal.border))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(svg_icon("sparkles", 18.0, pal.accent))
                                    .child(
                                        div()
                                            .text_base()
                                            .font_semibold()
                                            .text_color(rgb(pal.text_primary))
                                            .child("Умный анализатор ПК и форков"),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.text_secondary))
                                    .child("Находит ярлыки, Gravecord / Vesktop / AyuGram / yamusic-rs, игры Steam, извлекает родные иконки .exe и собирает оптимальный пульт."),
                            ),
                    )
                    .child(
                        div()
                            .id("run-pc-scan-btn")
                            .cursor_pointer()
                            .px_4()
                            .py_2()
                            .rounded(px(9.0))
                            .bg(rgb(pal.accent))
                            .text_xs()
                            .font_semibold()
                            .text_color(rgb(0xFFFFFF))
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(svg_icon("search", 14.0, 0xFFFFFF))
                            .child(if report_opt.is_some() {
                                "Пересканировать ПК"
                            } else {
                                "Проанализировать ПК"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.run_smart_scan(cx);
                            })),
                    ),
            )
            // Discovery Results
            .when_some(report_opt, |el, report| {
                el.child(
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
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_semibold()
                                                .text_color(rgb(pal.text_primary))
                                                .child(report.summary.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(pal.text_muted))
                                                .child("Выберите нужные семейства программ — VeltDeck создаст страницы, поп-апы и паки запуска (с бэкапом текущего deck.toml)."),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("apply-smart-build")
                                        .cursor_pointer()
                                        .px_4()
                                        .py_2()
                                        .rounded(px(9.0))
                                        .bg(rgb(pal.success))
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(rgb(0xFFFFFF))
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(svg_icon("check", 14.0, 0xFFFFFF))
                                        .child("Собрать пульт под мой ПК")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.apply_smart_build(window, cx);
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_2()
                                .children(report.apps.iter().enumerate().map(|(i, app)| {
                                    let fam = app.family.clone();
                                    let selected = self.selected_discovery_families.is_empty()
                                        || self.selected_discovery_families.contains(&fam);
                                    let accent_col = hex_to_u32(&app.accent);
                                    div()
                                        .id(("disc-app", i))
                                        .cursor_pointer()
                                        .w(px(265.0))
                                        .p_3()
                                        .rounded(px(11.0))
                                        .bg(rgb(if selected {
                                            pal.bg_elevated
                                        } else {
                                            pal.bg_app
                                        }))
                                        .border_1()
                                        .border_color(rgb(if selected {
                                            accent_col
                                        } else {
                                            pal.border_subtle
                                        }))
                                        .flex()
                                        .items_center()
                                        .gap_3()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_discovery_family(&fam, cx);
                                        }))
                                        .child(
                                            div()
                                                .size(px(34.0))
                                                .rounded(px(9.0))
                                                .bg(rgb(pal.bg_surface))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(svg_icon(&app.icon_lucide, 16.0, accent_col)),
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
                                                        .flex()
                                                        .items_center()
                                                        .gap_2()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_semibold()
                                                                .text_color(rgb(pal.text_primary))
                                                                .child(app.display_name.clone()),
                                                        )
                                                        .when(app.is_fork, |el| {
                                                            el.child(
                                                                div()
                                                                    .px_1p5()
                                                                    .py(px(1.0))
                                                                    .rounded(px(4.0))
                                                                    .bg(rgb(pal.accent_soft))
                                                                    .text_xs()
                                                                    .text_color(rgb(pal.accent))
                                                                    .child("ФОРК"),
                                                            )
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(rgb(pal.text_muted))
                                                        .child(format!(
                                                            "{} · {}",
                                                            app.process_stem, app.source
                                                        )),
                                                ),
                                        )
                                })),
                        )
                        .when(!report.steam_games.is_empty(), |el| {
                            let names: Vec<String> = report
                                .steam_games
                                .iter()
                                .take(8)
                                .map(|g| g.name.clone())
                                .collect();
                            el.child(
                                div()
                                    .p_3()
                                    .rounded(px(10.0))
                                    .bg(rgb(pal.bg_app))
                                    .border_1()
                                    .border_color(rgb(pal.border_subtle))
                                    .text_xs()
                                    .text_color(rgb(pal.text_secondary))
                                    .child(format!(
                                        "Steam-игры ({} шт., соберутся в папку «Игры»): {}",
                                        report.steam_games.len(),
                                        names.join(", ")
                                    )),
                            )
                        }),
                )
            })
            // Local Usage Analytics & Smart Optimization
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
                                    .child(svg_icon("activity", 16.0, pal.success))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(rgb(pal.text_primary))
                                            .child("Умная оптимизация 1-го экрана (по твоим нажатиям)"),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.text_muted))
                                    .child(format!("Всего нажатий: {}", opt_report.total_clicks)),
                            ),
                    )
                    .when(
                        opt_report.promote_to_main.is_empty()
                            && opt_report.archive_to_folder.is_empty(),
                        |el| {
                            el.child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.text_secondary))
                                    .child("Попользуйся пультом немного — локальный алгоритм соберёт статистику и предложит поднять частые кнопки на 1-й экран, а редкие свернуть в папку."),
                            )
                        },
                    )
                    .children(opt_report.promote_to_main.into_iter().enumerate().map(|(i, s)| {
                        let bid = s.button_id.clone();
                        div()
                            .p_2p5()
                            .rounded(px(9.0))
                            .bg(rgb(pal.bg_app))
                            .border_1()
                            .border_color(rgb(pal.border_subtle))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(rgb(pal.text_primary))
                                            .child(format!("↑ {} (из «{}»)", s.label, s.page_name)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.text_muted))
                                            .child(s.reason),
                                    ),
                            )
                            .child(
                                div()
                                    .id(("promote-btn", i))
                                    .cursor_pointer()
                                    .px_3()
                                    .py_1()
                                    .rounded(px(7.0))
                                    .bg(rgb(pal.accent_soft))
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(rgb(pal.accent))
                                    .child("На 1-й экран")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.promote_button_to_main(&bid, cx);
                                    })),
                            )
                    }))
                    .children(opt_report.archive_to_folder.into_iter().map(|s| {
                        div()
                            .p_2p5()
                            .rounded(px(9.0))
                            .bg(rgb(pal.bg_app))
                            .border_1()
                            .border_color(rgb(pal.border_subtle))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(rgb(pal.text_secondary))
                                    .child(format!("↓ {} (Главное)", s.label)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.text_muted))
                                    .child(s.reason),
                            )
                    })),
            )
    }
}
