use gpui_kit::{Image, ImageFormat};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

pub const ICON_CATALOG: &[(&str, &str)] = &[
    ("discord", "Discord"),
    ("youtube", "YouTube"),
    ("clip", "Клип"),
    ("record", "Запись"),
    ("mic", "Микрофон"),
    ("screenshot", "Скриншот"),
    ("twitch", "Twitch"),
    ("telegram", "Telegram"),
    ("system", "Система"),
    ("media", "Медиа"),
    ("sound", "Звук"),
    ("folder", "Папка"),
];

pub fn png_bytes(key: &str) -> Option<&'static [u8]> {
    let clean = key.trim().trim_end_matches(".png").to_ascii_lowercase();
    match clean.as_str() {
        "logo" => Some(include_bytes!("../assets/icons/logo.png")),
        "discord" => Some(include_bytes!("../assets/icons/discord.png")),
        "youtube" => Some(include_bytes!("../assets/icons/youtube.png")),
        "clip" => Some(include_bytes!("../assets/icons/clip.png")),
        "record" => Some(include_bytes!("../assets/icons/record.png")),
        "mic" => Some(include_bytes!("../assets/icons/mic.png")),
        "screenshot" => Some(include_bytes!("../assets/icons/screenshot.png")),
        "twitch" => Some(include_bytes!("../assets/icons/twitch.png")),
        "telegram" => Some(include_bytes!("../assets/icons/telegram.png")),
        "system" => Some(include_bytes!("../assets/icons/system.png")),
        "media" => Some(include_bytes!("../assets/icons/media.png")),
        "sound" => Some(include_bytes!("../assets/icons/sound.png")),
        "folder" => Some(include_bytes!("../assets/icons/folder.png")),
        _ => None,
    }
}

pub fn gpui_image(key: &str) -> Option<Arc<Image>> {
    static CACHE: OnceLock<HashMap<&'static str, Arc<Image>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        let mut map = HashMap::new();
        let all_keys = [
            "logo",
            "discord",
            "youtube",
            "clip",
            "record",
            "mic",
            "screenshot",
            "twitch",
            "telegram",
            "system",
            "media",
            "sound",
            "folder",
        ];
        for k in all_keys {
            if let Some(bytes) = png_bytes(k) {
                map.insert(k, Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec())));
            }
        }
        map
    });
    let clean = key.trim().trim_end_matches(".png").to_ascii_lowercase();
    cache.get(clean.as_str()).cloned()
}
