use crate::util::{self, read_or_recover, write_or_recover};
use gpui_kit::AssetSource;
use gpui_kit::assets::AllAssets;
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{OnceLock, RwLock};

pub const ICON_CATALOG: &[(&str, &str)] = &[
    ("mic", "Микрофон"), ("mic-off", "Микрофон выкл"), ("headphones", "Наушники"),
    ("headphone-off", "Звук выкл"), ("message-circle", "Чат / Discord"), ("send", "Telegram"),
    ("video", "Запись видео"), ("circle-dot", "REC / Запись"), ("clapperboard", "Клип"),
    ("camera", "Скриншот"), ("scissors", "Ножницы"), ("radio", "Стрим / Live"),
    ("tv", "Twitch / ТВ"), ("play", "Плей / YouTube"), ("pause", "Пауза"),
    ("skip-forward", "Вперёд"), ("skip-back", "Назад"), ("music", "Музыка"),
    ("volume-2", "Громче"), ("volume-1", "Тише"), ("volume-x", "Без звука"),
    ("bell", "Звук SFX"), ("globe", "Браузер / Сайт"), ("search", "Поиск"),
    ("mail", "Почта"), ("languages", "Переводчик"), ("sparkles", "ИИ / Мастер"),
    ("gamepad-2", "Игры"), ("folder", "Папка"), ("terminal", "Терминал"),
    ("code", "Код / IDE"), ("monitor", "Экран / ПК"), ("cpu", "Система"),
    ("activity", "Мониторинг"), ("calculator", "Калькулятор"), ("file-text", "Блокнот"),
    ("clipboard", "Буфер обмена"), ("copy", "Копировать"), ("save", "Сохранить"),
    ("undo-2", "Отменить"), ("lock", "Блокировка"), ("power", "Питание"),
    ("settings", "Настройки"), ("sliders-horizontal", "Микшер"), ("layers", "Окна"),
    ("layout-grid", "Сетка"), ("zap", "Макрос"), ("x", "Закрыть"),
    ("clock", "Часы"), ("wifi", "Wi-Fi"), ("sun", "Светлая тема"),
    ("moon", "Тёмная тема"), ("shield", "Защита"), ("refresh-cw", "Обновить"),
    ("trash", "Удалить"), ("plus", "Добавить"), ("check", "Готово"),
    ("chevron-right", "Далее"), ("arrow-left", "Назад"), ("keyboard", "Клавиатура"),
    ("speaker", "Колонки"),
];

pub fn normalize_icon_key(raw: &str) -> String {
    let lower = raw.trim().trim_end_matches(".svg").trim_end_matches(".png").to_ascii_lowercase();
    let mapped = match lower.as_str() {
        "discord" | "💬" => "message-circle",
        "youtube" | "▶" | "⏯" => "play",
        "clip" | "🎬" | "🎉" => "clapperboard",
        "record" | "⏺" | "🔴" | "🎥" => "circle-dot",
        "🎙" => "mic",
        "🔇" => "volume-x",
        "screenshot" | "📸" => "camera",
        "twitch" | "📺" => "tv",
        "📡" => "radio",
        "telegram" | "✈" => "send",
        "system" | "📊" | "🟢" => "cpu",
        "media" | "🎵" => "music",
        "⏮" => "skip-back",
        "⏭" => "skip-forward",
        "sound" | "🔊" | "🔔" => "bell",
        "🔉" => "volume-1",
        "📁" => "folder",
        "🎮" => "gamepad-2",
        "⚡" | "✨" => "zap",
        "🎛" => "sliders-horizontal",
        other => other,
    };
    if load_svg_bytes(mapped).is_some() { mapped.into() } else { "zap".into() }
}

pub fn svg_asset_path(key: &str) -> String {
    format!("icons/{}.svg", normalize_icon_key(key))
}

pub fn load_svg_bytes(key: &str) -> Option<Cow<'static, [u8]>> {
    let clean = key.trim().trim_end_matches(".svg").to_ascii_lowercase();
    if clean.is_empty() || clean.contains("..") || clean.contains('/') || clean.contains('\\') {
        return None;
    }
    AllAssets.load(&format!("icons/{clean}.svg")).ok().flatten()
}

// === Native .exe PNG icon cache (unified here instead of a separate exe_icon.rs) ===

static EXE_ICON_CACHE: OnceLock<RwLock<HashMap<String, Vec<u8>>>> = OnceLock::new();
fn exe_cache() -> &'static RwLock<HashMap<String, Vec<u8>>> {
    EXE_ICON_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

pub fn get_cached_exe_icon(key: &str) -> Option<Vec<u8>> {
    read_or_recover(exe_cache()).get(key).cloned()
}

pub fn extract_and_cache_exe_icon(raw_path: &str) -> Option<String> {
    let expanded = util::expand_env_vars(raw_path.trim());
    let path = Path::new(&expanded);
    if !path.exists() {
        return None;
    }
    let key: String = util::clean_exe_stem(&expanded)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c.to_ascii_lowercase() } else { '_' })
        .collect();
    if key.is_empty() {
        return None;
    }
    if get_cached_exe_icon(&key).is_some() {
        return Some(key);
    }
    #[cfg(windows)]
    if let Some(png) = win_exe_icon::extract_png(path) {
        write_or_recover(exe_cache()).insert(key.clone(), png);
        return Some(key);
    }
    None
}

#[cfg(windows)]
mod win_exe_icon {
    use crate::util::wide_null;
    use std::path::Path;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, GetDIBits, GetObjectW, HGDIOBJ,
    };
    use windows::Win32::UI::Shell::ExtractIconExW;
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
    use windows::core::PCWSTR;

    struct GdiObjGuard(HGDIOBJ);
    impl Drop for GdiObjGuard {
        fn drop(&mut self) {
            if !self.0.0.is_null() {
                unsafe { let _ = DeleteObject(self.0); }
            }
        }
    }

    pub fn extract_png(path: &Path) -> Option<Vec<u8>> {
        let wide = wide_null(&path.to_string_lossy());
        unsafe {
            let mut large = HICON::default();
            if ExtractIconExW(PCWSTR(wide.as_ptr()), 0, Some(&mut large), None, 1) == 0 || large.0.is_null() {
                return None;
            }
            let mut info = ICONINFO::default();
            let ok = GetIconInfo(large, &mut info).is_ok();
            let _ = DestroyIcon(large);
            let _color_guard = GdiObjGuard(HGDIOBJ(info.hbmColor.0));
            let _mask_guard = GdiObjGuard(HGDIOBJ(info.hbmMask.0));
            if !ok || info.hbmColor.0.is_null() {
                return None;
            }

            let mut bmp = BITMAP::default();
            if GetObjectW(HGDIOBJ(info.hbmColor.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bmp as *mut _ as *mut _)) == 0
                || bmp.bmWidth <= 0 || bmp.bmHeight <= 0
            {
                return None;
            }
            let (w, h) = (bmp.bmWidth as u32, bmp.bmHeight as u32);
            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bgra = vec![0u8; (w * h * 4) as usize];
            let hdc = CreateCompatibleDC(None);
            let lines = GetDIBits(hdc, info.hbmColor, 0, h, Some(bgra.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS);
            let _ = DeleteDC(hdc);
            if lines == 0 {
                return None;
            }

            let (chunks, _) = bgra.as_chunks::<4>();
            let any_alpha = chunks.iter().any(|p| p[3] != 0);
            let mut rgba = Vec::with_capacity(bgra.len());
            for p in chunks {
                let a = if any_alpha { p[3] } else if p[0] == 0 && p[1] == 0 && p[2] == 0 { 0 } else { 255 };
                rgba.extend_from_slice(&[p[2], p[1], p[0], a]);
            }
            let mut out = Vec::new();
            let mut enc = png::Encoder::new(&mut out, w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().ok()?.write_image_data(&rgba).ok()?;
            Some(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_catalog_and_mobile_icons_exist_in_lucide_assets() {
        for (key, _) in ICON_CATALOG {
            assert!(load_svg_bytes(key).is_some(), "missing SVG '{key}'");
        }
        for key in ["keyboard", "settings", "skip-back", "play", "skip-forward", "layout-grid", "sliders-horizontal", "activity", "clock", "x", "shield", "mic", "mic-off", "volume-2", "volume-x"] {
            assert!(load_svg_bytes(key).is_some(), "missing mobile SVG '{key}'");
        }
        assert!(load_svg_bytes("../etc/passwd").is_none());
        assert!(load_svg_bytes("icons/mic").is_none());
        assert!(load_svg_bytes("").is_none());
    }
}
