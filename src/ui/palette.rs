use crate::config::{AccentPalette, DeckTheme};
use crate::icons;
use gpui_kit::{IntoElement, Styled as _, px, rgb, svg};

pub const BUTTON_ACCENTS: &[(&str, &str)] = &[
    ("Индиго", "#6366F1"),
    ("Синий", "#3B82F6"),
    ("Голубой", "#0EA5E9"),
    ("Изумруд", "#10B981"),
    ("Янтарь", "#F59E0B"),
    ("Красный", "#EF4444"),
    ("Фиолет", "#8B5CF6"),
    ("Графит", "#64748B"),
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
    pub warning: u32,
}

pub fn palette_for(
    theme: DeckTheme,
    accent_palette: AccentPalette,
    dynamic_track_hex: Option<&str>,
) -> CalmPalette {
    let accent = dynamic_track_hex
        .map(hex_to_u32)
        .unwrap_or_else(|| hex_to_u32(accent_palette.primary_hex()));

    match theme {
        DeckTheme::Dark => CalmPalette {
            bg_app: 0x0E0F12,
            bg_sidebar: 0x121419,
            bg_surface: 0x171920,
            bg_surface_hover: 0x1E212B,
            bg_elevated: 0x222633,
            border: 0x262A36,
            border_subtle: 0x1D202A,
            text_primary: 0xF3F4F6,
            text_secondary: 0x9CA3AF,
            text_muted: 0x6B7280,
            accent,
            accent_soft: 0x1E2233,
            success: 0x10B981,
            danger: 0xEF4444,
            warning: 0xF59E0B,
        },
        DeckTheme::Light => CalmPalette {
            bg_app: 0xF6F7F9,
            bg_sidebar: 0xFFFFFF,
            bg_surface: 0xFFFFFF,
            bg_surface_hover: 0xF1F3F6,
            bg_elevated: 0xECEEF2,
            border: 0xE2E5EC,
            border_subtle: 0xEDF0F5,
            text_primary: 0x111827,
            text_secondary: 0x4B5563,
            text_muted: 0x9CA3AF,
            accent,
            accent_soft: 0xEEF2FF,
            success: 0x059669,
            danger: 0xDC2626,
            warning: 0xD97706,
        },
    }
}

pub fn hex_to_u32(hex: &str) -> u32 {
    u32::from_str_radix(hex.trim().trim_start_matches('#'), 16).unwrap_or(0x6366F1)
}

pub fn svg_icon(key: &str, size_px: f32, color: u32) -> impl IntoElement {
    svg()
        .path(icons::svg_asset_path(key))
        .size(px(size_px))
        .text_color(rgb(color))
}
