use crate::config::{
    AudioTarget, ButtonAction, DeckButton, DeckPage, FolderConfig, FolderStyle, MediaCommand,
    ObsAction, SimpleAction, ToggleConfig, VolumeOp,
};

#[derive(Debug, Clone)]
pub struct PresetItem {
    pub id: &'static str,
    pub category: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub icon: &'static str,
    pub badge: &'static str,
    pub accent: &'static str,
    pub action: ButtonAction,
}

impl PresetItem {
    pub fn to_button(&self) -> DeckButton {
        let suffix = chrono::Local::now().timestamp_millis() % 1_000_000;
        DeckButton::simple(
            format!("{}_{suffix}", self.id),
            self.title,
            self.icon,
            self.badge,
            self.accent,
            self.action.clone(),
        )
    }
}

pub const PRESET_CATEGORIES: &[&str] = &["Все", "Общение", "Запись", "Сайты", "Медиа", "Система", "Игры", "Работа"];

#[allow(clippy::too_many_arguments)]
fn p(
    id: &'static str,
    category: &'static str,
    title: &'static str,
    subtitle: &'static str,
    icon: &'static str,
    badge: &'static str,
    accent: &'static str,
    action: ButtonAction,
) -> PresetItem {
    PresetItem { id, category, title, subtitle, icon, badge, accent, action }
}

fn url(u: &str) -> ButtonAction { ButtonAction::OpenUrl { url: u.into() } }
fn key(k: &str) -> ButtonAction { ButtonAction::Hotkey { keys: k.into() } }
fn cmd(c: &str) -> ButtonAction { ButtonAction::Command { command: c.into() } }
fn app(a: &str) -> ButtonAction { ButtonAction::LaunchApp { path: a.into(), args: vec![], focus_if_running: true } }
fn med(m: MediaCommand) -> ButtonAction { ButtonAction::Media { command: m } }
fn tog(on_l: &str, on_i: &str, on_c: &str, off_l: &str, off_i: &str, off_c: &str, keys: &str) -> ButtonAction {
    ButtonAction::Toggle(Box::new(ToggleConfig {
        on_label: on_l.into(), on_icon: on_i.into(), on_accent: on_c.into(),
        on_action: SimpleAction::Hotkey { keys: keys.into() },
        off_label: off_l.into(), off_icon: off_i.into(), off_accent: off_c.into(),
        off_action: SimpleAction::Hotkey { keys: keys.into() },
    }))
}

pub fn all_presets() -> Vec<PresetItem> {
    let ym = || AudioTarget::Process { name: "yamusic-rs".into() };
    vec![
        // Общение (8)
        p("pre_os_mic", "Общение", "Микрофон Windows", "Реальный системный Mute везде", "mic", "OS MIC", "#10B981", ButtonAction::SystemMicMute),
        p("pre_ds_mic", "Общение", "Discord / Gravecord Мик", "Переключатель ВКЛ/ВЫКЛ (Ctrl+Shift+M)", "mic", "TOGGLE", "#6366F1", tog("Чат: Выкл", "mic-off", "#EF4444", "Чат: Вкл", "mic", "#6366F1", "Ctrl+Shift+M")),
        p("pre_ds_deafen", "Общение", "Discord Наушники", "Переключатель Deafen (Ctrl+Shift+D)", "headphones", "TOGGLE", "#8B5CF6", tog("Звук: Выкл", "headphone-off", "#EF4444", "Звук: Вкл", "headphones", "#8B5CF6", "Ctrl+Shift+D")),
        p("pre_ds_app", "Общение", "Открыть Discord", "Запуск (автоподстановка Gravecord)", "message-circle", "APP", "#6366F1", app("discord")),
        p("pre_telegram_web", "Общение", "Telegram Web", "Открыть Telegram в браузере", "send", "WEB", "#0EA5E9", url("https://web.telegram.org")),
        p("pre_whatsapp", "Общение", "WhatsApp Web", "Открыть WhatsApp в браузере", "message-circle", "WEB", "#10B981", url("https://web.whatsapp.com")),
        p("pre_zoom_mic", "Общение", "Zoom Микрофон", "Переключатель в Zoom (Alt+A)", "mic", "TOGGLE", "#3B82F6", tog("Zoom: Выкл", "mic-off", "#EF4444", "Zoom: Вкл", "mic", "#3B82F6", "Alt+A")),
        p("pre_meet_mic", "Общение", "Google Meet Мик", "Переключатель в Meet (Ctrl+D)", "mic", "TOGGLE", "#10B981", tog("Meet: Выкл", "mic-off", "#EF4444", "Meet: Вкл", "mic", "#10B981", "Ctrl+D")),

        // Запись и Клипы (12)
        p("pre_v2_replay_save", "Запись", "Клип 5 мин (VeltDeck)", "Встроенный Instant Replay без NVIDIA", "clapperboard", "CLIP", "#10B981", ButtonAction::ReplaySave { duration_sec: None }),
        p("pre_v2_replay_30s", "Запись", "Клип 30 сек", "Мгновенно вырезать последние 30 сек", "scissors", "30S", "#0EA5E9", ButtonAction::ReplaySave { duration_sec: Some(30) }),
        p("pre_v2_replay_toggle", "Запись", "Буфер Replay ВКЛ/ВЫКЛ", "Фоновая запись клипов в RAM/Диск", "radio", "REPLAY", "#10B981", ButtonAction::ReplayToggle),
        p("pre_vd_rec", "Запись", "Запись экрана (MP4)", "Встроенная GPU-запись VeltDeck", "circle-dot", "MP4", "#EF4444", ButtonAction::ScreenRecord),
        p("pre_obs_rec", "Запись", "OBS Запись", "Старт/стоп записи OBS WebSocket", "video", "OBS", "#EF4444", ButtonAction::Obs { action: ObsAction::ToggleRecord }),
        p("pre_obs_replay", "Запись", "OBS Сохранить клип", "OBS Replay Buffer", "clapperboard", "OBS", "#10B981", ButtonAction::Obs { action: ObsAction::SaveReplay }),
        p("pre_obs_stream", "Запись", "OBS Стрим", "Начать/остановить стрим OBS", "radio", "LIVE", "#6366F1", ButtonAction::Obs { action: ObsAction::ToggleStream }),
        p("pre_obs_brb", "Запись", "OBS Сцена «Перерыв»", "Переключить на сцену BRB", "tv", "SCENE", "#F59E0B", ButtonAction::Obs { action: ObsAction::SwitchScene { scene: "BRB".into() } }),
        p("pre_nv_clip", "Запись", "NVIDIA Клип (Alt+F10)", "Классический хоткей ShadowPlay", "clapperboard", "ALT+F10", "#10B981", key("Alt+F10")),
        p("pre_nv_rec", "Запись", "NVIDIA Запись (Alt+F9)", "Старт/стоп ShadowPlay", "video", "ALT+F9", "#EF4444", key("Alt+F9")),
        p("pre_snip", "Запись", "Скриншот области", "Ножницы Windows (Win+Shift+S)", "camera", "SNIP", "#3B82F6", key("Win+Shift+S")),
        p("pre_open_videos", "Запись", "Папка клипов", "Открыть Videos\\VeltDeck", "folder", "DIR", "#F59E0B", cmd("explorer %USERPROFILE%\\Videos\\VeltDeck")),

        // Сайты (10)
        p("pre_youtube", "Сайты", "YouTube", "Открыть YouTube", "play", "WEB", "#EF4444", url("https://www.youtube.com")),
        p("pre_twitch", "Сайты", "Twitch", "Открыть Twitch", "tv", "WEB", "#8B5CF6", url("https://www.twitch.tv")),
        p("pre_chatgpt", "Сайты", "ChatGPT", "Открыть ChatGPT", "sparkles", "AI", "#10B981", url("https://chatgpt.com")),
        p("pre_gemini", "Сайты", "Google Gemini", "Открыть Gemini", "sparkles", "AI", "#3B82F6", url("https://gemini.google.com")),
        p("pre_github", "Сайты", "GitHub", "Репозитории GitHub", "code", "WEB", "#64748B", url("https://github.com")),
        p("pre_gmail", "Сайты", "Gmail", "Почта Gmail", "mail", "MAIL", "#EF4444", url("https://mail.google.com")),
        p("pre_translate", "Сайты", "Переводчик", "Google Translate", "languages", "WEB", "#3B82F6", url("https://translate.google.com")),
        p("pre_yandex_music", "Сайты", "Яндекс Музыка Web", "Веб-версия Яндекс Музыки", "music", "WEB", "#F59E0B", url("https://music.yandex.ru")),
        p("pre_spotify", "Сайты", "Spotify Web", "Открыть Spotify", "music", "WEB", "#10B981", url("https://open.spotify.com")),
        p("pre_google", "Сайты", "Google Поиск", "Быстрый поиск", "search", "WEB", "#3B82F6", url("https://www.google.com")),

        // Медиа и по-приложенческий звук (13)
        p("pre_play_pause", "Медиа", "Пауза / Плей", "Управление текущим плеером", "play", "PLAY", "#10B981", med(MediaCommand::PlayPause)),
        p("pre_next", "Медиа", "Следующий трек", "Переключить вперёд", "skip-forward", "NEXT", "#64748B", med(MediaCommand::NextTrack)),
        p("pre_prev", "Медиа", "Предыдущий трек", "Переключить назад", "skip-back", "PREV", "#64748B", med(MediaCommand::PrevTrack)),
        p("pre_v2_ym_up", "Медиа", "Яндекс Музыка +", "Громче только yamusic-rs.exe", "volume-2", "APP +", "#F59E0B", ButtonAction::AppVolume { target: ym(), op: VolumeOp::Delta { delta: 8 } }),
        p("pre_v2_ym_down", "Медиа", "Яндекс Музыка -", "Тише только yamusic-rs.exe", "volume-1", "APP -", "#F59E0B", ButtonAction::AppVolume { target: ym(), op: VolumeOp::Delta { delta: -8 } }),
        p("pre_v2_active_mute", "Медиа", "Мьют активной игры", "Заглушить только текущее окно", "volume-x", "WIN", "#EF4444", ButtonAction::AppVolume { target: AudioTarget::ActiveWindow, op: VolumeOp::ToggleMute }),
        p("pre_v2_popup_scenes", "Медиа", "Поп-ап Аудио-сцены", "Созвон / Игра / Музыка поверх сетки", "sliders-horizontal", "POPUP", "#8B5CF6", ButtonAction::Folder(Box::new(FolderConfig {
            style: FolderStyle::Popup, auto_close: true, columns: 3,
            buttons: vec![
                DeckButton::simple("p_sc_call", "Созвон", "headphones", "SCENE", "#6366F1", ButtonAction::AudioScene { scene_id: "scene_call".into() }),
                DeckButton::simple("p_sc_game", "Игра", "gamepad-2", "SCENE", "#10B981", ButtonAction::AudioScene { scene_id: "scene_game".into() }),
                DeckButton::simple("p_sc_music", "Музыка", "music", "SCENE", "#F59E0B", ButtonAction::AudioScene { scene_id: "scene_music".into() }),
            ],
        }))),
        p("pre_vol_up", "Медиа", "Звук ПК +", "Прибавить системную громкость", "volume-2", "VOL +", "#3B82F6", med(MediaCommand::VolumeUp)),
        p("pre_vol_down", "Медиа", "Звук ПК -", "Убавить системную громкость", "volume-1", "VOL -", "#3B82F6", med(MediaCommand::VolumeDown)),
        p("pre_os_mute", "Медиа", "Без звука (ПК)", "Реальный Windows Speaker Mute", "volume-x", "MUTE", "#EF4444", ButtonAction::SystemSpeakerMute),
        p("pre_sfx_tada", "Медиа", "Звук «Та-да»", "Фанфара (tada.wav)", "bell", "SFX", "#8B5CF6", ButtonAction::PlaySound { path: "C:\\Windows\\Media\\tada.wav".into() }),
        p("pre_sfx_chimes", "Медиа", "Звук «Колокольчик»", "Мягкий звон (chimes.wav)", "bell", "SFX", "#0EA5E9", ButtonAction::PlaySound { path: "C:\\Windows\\Media\\chimes.wav".into() }),
        p("pre_sfx_notify", "Медиа", "Звук «Уведомление»", "Системный пинг", "bell", "SFX", "#10B981", ButtonAction::PlaySound { path: "C:\\Windows\\Media\\Windows Notify System Generic.wav".into() }),

        // Система (13)
        p("pre_v2_switch_out", "Система", "Наушники ↔ Колонки", "Переключить вывод звука в 1 тап", "headphones", "OUT", "#0EA5E9", ButtonAction::SwitchAudioDevice { device_name: None }),
        p("pre_v2_touchpad", "Система", "Тачпад и Клавиатура", "Управление мышкой и вводом с телефона", "monitor", "PAD", "#6366F1", ButtonAction::OpenTouchpad),
        p("pre_v2_shutdown_30", "Система", "Выключить ПК (30м)", "Таймер выключения с отменой", "power", "30M", "#F43F5E", ButtonAction::ShutdownTimer { minutes: 30 }),
        p("pre_taskmgr", "Система", "Диспетчер задач", "Ctrl+Shift+Esc", "activity", "SYS", "#F59E0B", key("Ctrl+Shift+Esc")),
        p("pre_calc", "Система", "Калькулятор", "Запустить calc.exe", "calculator", "APP", "#64748B", app("calc.exe")),
        p("pre_notepad", "Система", "Блокнот", "Запустить notepad.exe", "file-text", "APP", "#64748B", app("notepad.exe")),
        p("pre_explorer", "Система", "Проводник", "Win+E", "folder", "WIN+E", "#F59E0B", key("Win+E")),
        p("pre_desktop", "Система", "Свернуть все окна", "Рабочий стол (Win+D)", "monitor", "WIN+D", "#3B82F6", key("Win+D")),
        p("pre_lock", "Система", "Заблокировать ПК", "Экран блокировки", "lock", "LOCK", "#EF4444", cmd("rundll32.exe user32.dll,LockWorkStation")),
        p("pre_clipboard", "Система", "История буфера", "Win+V", "clipboard", "WIN+V", "#6366F1", key("Win+V")),
        p("pre_settings", "Система", "Параметры Windows", "Win+I", "settings", "WIN+I", "#64748B", key("Win+I")),
        p("pre_close_app", "Система", "Закрыть окно", "Alt+F4", "x", "ALT+F4", "#EF4444", key("Alt+F4")),
        p("pre_alt_tab", "Система", "Переключить окно", "Alt+Tab", "layers", "TAB", "#64748B", key("Alt+Tab")),

        // Игры (7)
        p("pre_v2_game_mode", "Игры", "Игровой режим", "Музыка 20% + Replay ВКЛ + Макс. мощн.", "gamepad-2", "GAME", "#8B5CF6", ButtonAction::GameMode { music_process: "yamusic-rs".into(), music_level: 20, enable_replay: true, high_perf_power: true }),
        p("pre_steam", "Игры", "Открыть Steam", "Библиотека Steam", "gamepad-2", "STEAM", "#3B82F6", url("steam://open/games")),
        p("pre_gamebar", "Игры", "Xbox Game Bar", "Win+G", "gamepad-2", "WIN+G", "#10B981", key("Win+G")),
        p("pre_perf_overlay", "Игры", "Оверлей FPS (Alt+R)", "NVIDIA / AMD метрики", "activity", "ALT+R", "#10B981", key("Alt+R")),
        p("pre_gpu_reset", "Игры", "Сброс видеодрайвера", "Win+Ctrl+Shift+B", "monitor", "GPU", "#F59E0B", key("Win+Ctrl+Shift+B")),
        p("pre_sound_mixer", "Игры", "Микшер Windows", "Классический sndvol.exe", "sliders-horizontal", "MIX", "#6366F1", app("sndvol.exe")),
        p("pre_fullscreen", "Игры", "Полный экран (F11)", "F11", "monitor", "F11", "#64748B", key("F11")),

        // Работа и Dev (7)
        p("pre_terminal", "Работа", "Windows Terminal", "Запустить wt.exe", "terminal", "TERM", "#64748B", app("wt.exe")),
        p("pre_vscode", "Работа", "VS Code", "Открыть Visual Studio Code", "code", "IDE", "#3B82F6", cmd("code")),
        p("pre_copy", "Работа", "Копировать", "Ctrl+C", "copy", "CTRL+C", "#64748B", key("Ctrl+C")),
        p("pre_paste", "Работа", "Вставить", "Ctrl+V", "clipboard", "CTRL+V", "#64748B", key("Ctrl+V")),
        p("pre_save", "Работа", "Сохранить", "Ctrl+S", "save", "CTRL+S", "#10B981", key("Ctrl+S")),
        p("pre_undo", "Работа", "Отменить", "Ctrl+Z", "undo-2", "CTRL+Z", "#F59E0B", key("Ctrl+Z")),
        p("pre_new_tab", "Работа", "Новая вкладка", "Ctrl+T", "globe", "CTRL+T", "#3B82F6", key("Ctrl+T")),
    ]
}

pub fn page_templates() -> Vec<(&'static str, &'static str, Vec<&'static str>)> {
    vec![
        ("Стример", "radio", vec!["pre_obs_stream", "pre_obs_rec", "pre_v2_replay_save", "pre_obs_brb", "pre_os_mic", "pre_ds_mic", "pre_sfx_tada", "pre_vd_rec", "pre_open_videos"]),
        ("Геймер", "gamepad-2", vec!["pre_v2_game_mode", "pre_steam", "pre_ds_app", "pre_ds_mic", "pre_v2_replay_save", "pre_v2_replay_30s", "pre_v2_switch_out", "pre_v2_active_mute", "pre_play_pause"]),
        ("Работа и Dev", "code", vec!["pre_vscode", "pre_terminal", "pre_github", "pre_chatgpt", "pre_snip", "pre_clipboard", "pre_os_mic", "pre_meet_mic", "pre_lock"]),
        ("Мультимедиа", "music", vec!["pre_youtube", "pre_twitch", "pre_v2_popup_scenes", "pre_prev", "pre_play_pause", "pre_next", "pre_v2_ym_down", "pre_os_mute", "pre_v2_ym_up"]),
    ]
}

pub fn build_page_from_template(name: &str, icon: &str, ids: &[&str]) -> DeckPage {
    let presets = all_presets();
    let buttons = ids.iter().filter_map(|id| presets.iter().find(|p| p.id == *id).map(PresetItem::to_button)).collect();
    DeckPage {
        id: format!("tpl_{}", chrono::Local::now().timestamp_millis() % 100_000),
        name: name.into(),
        icon: icon.into(),
        columns: 3,
        buttons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icons;

    #[test]
    fn preset_library_has_65_plus_valid_presets() {
        let items = all_presets();
        assert!(items.len() >= 65, "expected 65+ presets, got {}", items.len());
        for item in &items {
            assert!(icons::load_svg_bytes(item.icon).is_some(), "unknown icon '{}' on {}", item.icon, item.id);
        }
    }
}
