use crate::config::{AccentPalette, DeckTheme};
use crate::icons;
use crate::usb_bridge::QrMatrix;
use gpui_kit::base::StyledExt as _;
use gpui_kit::{
    App, ClickEvent, Div, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, div, px, rgb, svg,
};

pub const BUTTON_ACCENTS: &[&str] = &[
    "#6366F1", "#3B82F6", "#0EA5E9", "#10B981", "#F59E0B", "#EF4444", "#8B5CF6", "#64748B",
];

#[derive(Clone, Copy)]
pub struct CalmPalette {
    pub bg_app: u32,
    pub bg_sidebar: u32,
    pub bg_surface: u32,
    pub bg_surface_hover: u32,
    pub bg_elevated: u32,
    pub border: u32,
    pub border_subtle: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_muted: u32,
    pub accent: u32,
    pub accent_soft: u32,
    pub success: u32,
    pub danger: u32,
}

pub fn palette_for(theme: DeckTheme, ap: AccentPalette, dyn_hex: Option<&str>) -> CalmPalette {
    let accent = dyn_hex.map(hex_to_u32).unwrap_or_else(|| hex_to_u32(ap.primary_hex()));
    match theme {
        DeckTheme::Dark => CalmPalette {
            bg_app: 0x0E0F12, bg_sidebar: 0x121419, bg_surface: 0x171920,
            bg_surface_hover: 0x1E212B, bg_elevated: 0x222633,
            border: 0x262A36, border_subtle: 0x1D202A,
            text_primary: 0xF3F4F6, text_secondary: 0x9CA3AF, text_muted: 0x6B7280,
            accent, accent_soft: 0x1E2233, success: 0x10B981, danger: 0xEF4444,
        },
        DeckTheme::Light => CalmPalette {
            bg_app: 0xF6F7F9, bg_sidebar: 0xFFFFFF, bg_surface: 0xFFFFFF,
            bg_surface_hover: 0xF1F3F6, bg_elevated: 0xECEEF2,
            border: 0xE2E5EC, border_subtle: 0xEDF0F5,
            text_primary: 0x111827, text_secondary: 0x4B5563, text_muted: 0x9CA3AF,
            accent, accent_soft: 0xEEF2FF, success: 0x059669, danger: 0xDC2626,
        },
    }
}

pub fn hex_to_u32(hex: &str) -> u32 {
    u32::from_str_radix(hex.trim().trim_start_matches('#'), 16).unwrap_or(0x6366F1)
}

pub fn svg_icon(key: &str, sz: f32, color: u32) -> impl IntoElement {
    svg().path(icons::svg_asset_path(key)).size(px(sz)).text_color(rgb(color))
}

pub fn card(pal: CalmPalette) -> Div {
    div()
        .p_4()
        .rounded(px(14.0))
        .bg(rgb(pal.bg_surface))
        .border_1()
        .border_color(rgb(pal.border))
        .flex()
        .flex_col()
        .gap_3()
}

pub fn field_label(text: &str, pal: CalmPalette) -> impl IntoElement {
    div().text_xs().font_semibold().text_color(rgb(pal.text_secondary)).child(text.to_string())
}

pub fn chip(
    id: impl Into<gpui_kit::ElementId>,
    label: impl Into<String>,
    active: bool,
    pal: CalmPalette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor_pointer()
        .px_2p5()
        .py_1()
        .rounded(px(7.0))
        .bg(rgb(if active { pal.accent } else { pal.bg_app }))
        .border_1()
        .border_color(rgb(if active { pal.accent } else { pal.border }))
        .hover(|s| s.bg(rgb(if active { pal.accent } else { pal.bg_surface_hover })))
        .text_xs()
        .font_semibold()
        .text_color(rgb(if active { 0xFFFFFF } else { pal.text_secondary }))
        .child(label.into())
        .on_click(on_click)
}

pub fn toggle_row(
    id: &'static str,
    label: &str,
    on: bool,
    pal: CalmPalette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(div().text_xs().text_color(rgb(pal.text_secondary)).child(label.to_string()))
        .child(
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
                .on_click(on_click),
        )
}

pub fn render_qr_box(qr: Option<&QrMatrix>) -> impl IntoElement {
    let Some(m) = qr else {
        return div().size(px(144.0)).rounded(px(12.0)).bg(rgb(0xFFFFFF)).flex().items_center().justify_center().text_xs().text_color(rgb(0x111827)).child("QR");
    };
    let cell = (128.0 / m.size as f32).floor().max(2.0);
    div().p_2().rounded(px(12.0)).bg(rgb(0xFFFFFF)).flex().flex_col().children((0..m.size).map(|y| {
        div().flex().children((0..m.size).map(|x| {
            div().size(px(cell)).bg(rgb(if m.is_dark(x, y) { 0x0B0C10 } else { 0xFFFFFF }))
        }))
    }))
}
