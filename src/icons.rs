use gpui_kit::AssetSource;
use gpui_kit::assets::AllAssets;
use std::borrow::Cow;

/// Clean flat Lucide vector icon catalog (Apple / Linear / Raycast style).
pub const ICON_CATALOG: &[(&str, &str)] = &[
    ("mic", "Микрофон"),
    ("mic-off", "Микрофон выкл"),
    ("headphones", "Наушники"),
    ("headphone-off", "Звук выкл"),
    ("message-circle", "Чат / Discord"),
    ("send", "Telegram"),
    ("video", "Запись видео"),
    ("circle-dot", "REC / Запись"),
    ("clapperboard", "Клип"),
    ("camera", "Скриншот"),
    ("scissors", "Ножницы"),
    ("radio", "Стрим / Live"),
    ("tv", "Twitch / ТВ"),
    ("play", "Плей / YouTube"),
    ("pause", "Пауза"),
    ("skip-forward", "Вперёд"),
    ("skip-back", "Назад"),
    ("music", "Музыка"),
    ("volume-2", "Громче"),
    ("volume-1", "Тише"),
    ("volume-x", "Без звука"),
    ("bell", "Звук SFX"),
    ("globe", "Браузер / Сайт"),
    ("search", "Поиск"),
    ("mail", "Почта"),
    ("languages", "Переводчик"),
    ("sparkles", "ИИ / ChatGPT"),
    ("gamepad-2", "Игры"),
    ("folder", "Папка"),
    ("terminal", "Терминал"),
    ("code", "Код / IDE"),
    ("monitor", "Экран / ПК"),
    ("cpu", "Система"),
    ("activity", "Мониторинг"),
    ("calculator", "Калькулятор"),
    ("file-text", "Блокнот"),
    ("clipboard", "Буфер обмена"),
    ("copy", "Копировать"),
    ("save", "Сохранить"),
    ("undo-2", "Отменить"),
    ("lock", "Блокировка"),
    ("power", "Питание"),
    ("settings", "Настройки"),
    ("sliders-horizontal", "Микшер"),
    ("layers", "Окна"),
    ("layout-grid", "Сетка"),
    ("zap", "Макрос"),
    ("x", "Закрыть"),
    ("clock", "Часы"),
    ("wifi", "Wi-Fi"),
    ("sun", "Светлая тема"),
    ("moon", "Тёмная тема"),
    ("shield", "Защита"),
    ("refresh-cw", "Обновить"),
    ("trash", "Удалить"),
    ("plus", "Добавить"),
    ("check", "Готово"),
    ("chevron-right", "Далее"),
    ("arrow-left", "Назад"),
    ("keyboard", "Клавиатура"),
    ("speaker", "Колонки"),
];

/// Map any legacy icon name or emoji to a verified Lucide SVG icon key.
pub fn normalize_icon_key(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches(".svg").trim_end_matches(".png");
    let lower = trimmed.to_ascii_lowercase();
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

    if load_svg_bytes(mapped).is_some() {
        mapped.to_string()
    } else {
        "zap".to_string()
    }
}

pub fn svg_asset_path(key: &str) -> String {
    let clean = normalize_icon_key(key);
    format!("icons/{clean}.svg")
}

pub fn load_svg_bytes(key: &str) -> Option<Cow<'static, [u8]>> {
    let clean = key.trim().trim_end_matches(".svg").to_ascii_lowercase();
    if clean.is_empty() || clean.contains("..") || clean.contains('/') || clean.contains('\\') {
        return None;
    }
    let path = format!("icons/{clean}.svg");
    AllAssets.load(&path).ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_catalog_icons_exist_in_lucide_assets() {
        for (key, _) in ICON_CATALOG {
            assert!(
                load_svg_bytes(key).is_some(),
                "missing bundled Lucide SVG for icon '{key}'"
            );
        }
        // Also verify every icon referenced in Android UI HTML
        for key in [
            "keyboard",
            "settings",
            "skip-back",
            "play",
            "skip-forward",
            "layout-grid",
            "sliders-horizontal",
            "activity",
            "clock",
            "x",
            "shield",
            "mic",
            "mic-off",
            "volume-2",
            "volume-x",
        ] {
            assert!(
                load_svg_bytes(key).is_some(),
                "missing bundled Lucide SVG for Android UI icon '{key}'"
            );
        }
    }
}
