use crate::{icons, util};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

fn d_true() -> bool { true }
fn d_span() -> u8 { 1 }
fn d_music() -> String { "yamusic-rs".into() }
fn d_game_lvl() -> u8 { 20 }
fn d_shut_min() -> u32 { 30 }

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum DeckTheme {
    #[default]
    #[serde(alias = "obsidian", alias = "cyber_amber", alias = "arctic_glass")]
    Dark,
    Light,
}
impl DeckTheme {
    pub fn label(self) -> &'static str { if self == Self::Dark { "Тёмная" } else { "Светлая" } }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AccentPalette {
    Graphite,
    #[default]
    Indigo,
    Emerald,
    Amber,
    Coral,
}
impl AccentPalette {
    pub const ALL: &[Self] = &[Self::Graphite, Self::Indigo, Self::Emerald, Self::Amber, Self::Coral];
    pub fn label(self) -> &'static str {
        match self { Self::Graphite => "Графит", Self::Indigo => "Индиго", Self::Emerald => "Изумруд", Self::Amber => "Янтарь", Self::Coral => "Коралл" }
    }
    pub fn primary_hex(self) -> &'static str {
        match self { Self::Graphite => "#64748B", Self::Indigo => "#6366F1", Self::Emerald => "#10B981", Self::Amber => "#F59E0B", Self::Coral => "#F43F5E" }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum RecorderQuality { High, #[default] Medium, Compact }
impl RecorderQuality {
    pub fn label(self) -> &'static str {
        match self { Self::High => "Высокое", Self::Medium => "Среднее", Self::Compact => "Компактное" }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RecorderSettings {
    pub output_dir: String,
    pub fps: u32,
    pub quality: RecorderQuality,
    pub record_mic: bool,
    pub mic_device: String,
}
impl Default for RecorderSettings {
    fn default() -> Self { Self { output_dir: String::new(), fps: 60, quality: RecorderQuality::Medium, record_mic: false, mic_device: String::new() } }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReplayBufferMode { #[default] Ram, Disk }
impl ReplayBufferMode {
    pub fn label(self) -> &'static str { if self == Self::Ram { "RAM (0 износа SSD)" } else { "Диск (%TEMP%)" } }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ReplaySettings {
    pub enabled_on_start: bool,
    pub auto_on_game: bool,
    pub duration_sec: u32,
    pub buffer_mode: ReplayBufferMode,
    pub record_system_audio: bool,
    pub record_mic: bool,
    pub mic_device: String,
    pub copy_to_clipboard: bool,
    pub fps: u32,
    pub quality: RecorderQuality,
    pub output_dir: String,
}
impl Default for ReplaySettings {
    fn default() -> Self {
        Self {
            enabled_on_start: false, auto_on_game: true, duration_sec: 300,
            buffer_mode: ReplayBufferMode::Ram, record_system_audio: true, record_mic: true,
            mic_device: String::new(), copy_to_clipboard: true, fps: 60,
            quality: RecorderQuality::Medium, output_dir: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MediaCommand { PlayPause, NextTrack, PrevTrack, VolumeUp, VolumeDown, VolumeMute }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ObsAction { ToggleRecord, SaveReplay, ToggleStream, SwitchScene { scene: String } }

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum FolderStyle { #[default] Nested, Popup }
impl FolderStyle {
    pub fn label(self) -> &'static str { if self == Self::Nested { "Вложенная папка" } else { "Быстрый поп-ап" } }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(tag = "target_kind", rename_all = "snake_case")]
pub enum AudioTarget { Process { name: String }, #[default] ActiveWindow, Master, Mic }

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum VolumeOp { Delta { delta: i8 }, Set { level: u8 }, ToggleMute }
impl Default for VolumeOp { fn default() -> Self { Self::Delta { delta: 8 } } }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppAudioLevel {
    pub process: String,
    pub level: u8,
    #[serde(default)]
    pub muted: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AudioScene {
    pub id: String,
    pub name: String,
    #[serde(default = "d_scene_icon")]
    pub icon: String,
    pub levels: Vec<AppAudioLevel>,
}
fn d_scene_icon() -> String { "sliders-horizontal".into() }

pub fn default_audio_scenes() -> Vec<AudioScene> {
    let lvl = |p: &str, l: u8| AppAudioLevel { process: p.into(), level: l, muted: Some(false) };
    vec![
        AudioScene { id: "scene_call".into(), name: "Созвон".into(), icon: "headphones".into(), levels: vec![lvl("yamusic-rs", 15), lvl("gravecord", 100), lvl("discord", 100)] },
        AudioScene { id: "scene_game".into(), name: "Игра".into(), icon: "gamepad-2".into(), levels: vec![lvl("yamusic-rs", 25), lvl("gravecord", 85)] },
        AudioScene { id: "scene_music".into(), name: "Музыка".into(), icon: "music".into(), levels: vec![lvl("yamusic-rs", 90)] },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ChatMixSettings { pub chat_process: String, pub balance: i8 }
impl Default for ChatMixSettings { fn default() -> Self { Self { chat_process: "gravecord".into(), balance: 0 } } }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AutoSwitchRule {
    pub process_contains: String,
    pub page_id: String,
    #[serde(default = "d_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PairedDevice { pub id: String, pub name: String, pub added_at: String }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct PairingSettings { pub require_pairing: bool, pub approved_devices: Vec<PairedDevice> }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SimpleAction {
    LaunchApp { path: String, #[serde(default)] args: Vec<String>, #[serde(default)] focus_if_running: bool },
    OpenUrl { url: String },
    Hotkey { keys: String },
    Media { command: MediaCommand },
    Command { command: String },
    PlaySound { path: String },
    AppVolume { target: AudioTarget, op: VolumeOp },
    ReplaySave { #[serde(default)] duration_sec: Option<u32> },
    ReplayToggle,
    SwitchAudioDevice { #[serde(default)] device_name: Option<String> },
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ActionStep { pub action: SimpleAction, #[serde(default)] pub delay_ms: u64 }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToggleConfig {
    pub on_label: String, pub on_icon: String, pub on_accent: String, pub on_action: SimpleAction,
    pub off_label: String, pub off_icon: String, pub off_accent: String, pub off_action: SimpleAction,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FolderConfig { pub style: FolderStyle, pub auto_close: bool, pub columns: usize, pub buttons: Vec<DeckButton> }
impl Default for FolderConfig {
    fn default() -> Self { Self { style: FolderStyle::Nested, auto_close: false, columns: 3, buttons: vec![] } }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ButtonAction {
    LaunchApp { path: String, #[serde(default)] args: Vec<String>, #[serde(default)] focus_if_running: bool },
    OpenUrl { url: String },
    Hotkey { keys: String },
    Media { command: MediaCommand },
    Command { command: String },
    Obs { action: ObsAction },
    PlaySound { path: String },
    ScreenRecord,
    SystemMicMute,
    SystemSpeakerMute,
    Toggle(Box<ToggleConfig>),
    Folder(Box<FolderConfig>),
    MultiAction { #[serde(default)] steps: Vec<ActionStep> },
    ReplaySave { #[serde(default)] duration_sec: Option<u32> },
    ReplayToggle,
    AppVolume { #[serde(default)] target: AudioTarget, #[serde(default)] op: VolumeOp },
    AudioScene { scene_id: String },
    SwitchAudioDevice { #[serde(default)] device_name: Option<String> },
    GameMode {
        #[serde(default = "d_music")] music_process: String,
        #[serde(default = "d_game_lvl")] music_level: u8,
        #[serde(default = "d_true")] enable_replay: bool,
        #[serde(default = "d_true")] high_perf_power: bool,
    },
    ShutdownTimer { #[serde(default = "d_shut_min")] minutes: u32 },
    OpenTouchpad,
}

impl ButtonAction {
    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::LaunchApp { .. } => "APP", Self::OpenUrl { .. } => "WEB", Self::Hotkey { .. } => "KEY",
            Self::Media { .. } => "MEDIA", Self::Command { .. } => "CMD", Self::Obs { .. } => "OBS",
            Self::PlaySound { .. } => "SFX", Self::ScreenRecord => "REC", Self::SystemMicMute => "MIC",
            Self::SystemSpeakerMute => "VOL", Self::Toggle(_) => "TOGGLE",
            Self::Folder(f) if f.style == FolderStyle::Popup => "POPUP", Self::Folder(_) => "FOLDER",
            Self::MultiAction { .. } => "PACK", Self::ReplaySave { .. } => "CLIP", Self::ReplayToggle => "REPLAY",
            Self::AppVolume { .. } => "APP VOL", Self::AudioScene { .. } => "SCENE",
            Self::SwitchAudioDevice { .. } => "OUT", Self::GameMode { .. } => "GAME",
            Self::ShutdownTimer { .. } => "TIMER", Self::OpenTouchpad => "PAD",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeckButton {
    pub id: String,
    pub label: String,
    pub icon: String,
    pub badge: String,
    pub accent: String,
    pub action: ButtonAction,
    #[serde(default = "d_span")] pub span_cols: u8,
    #[serde(default = "d_span")] pub span_rows: u8,
    #[serde(default)] pub long_press: Option<SimpleAction>,
    #[serde(default)] pub swipe_audio_process: Option<String>,
    #[serde(default)] pub exe_icon_key: Option<String>,
}

impl DeckButton {
    pub fn simple(id: impl Into<String>, label: impl Into<String>, icon: impl Into<String>, badge: impl Into<String>, accent: impl Into<String>, action: ButtonAction) -> Self {
        Self { id: id.into(), label: label.into(), icon: icon.into(), badge: badge.into(), accent: accent.into(), action, span_cols: 1, span_rows: 1, long_press: None, swipe_audio_process: None, exe_icon_key: None }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeckPage { pub id: String, pub name: String, pub icon: String, pub columns: usize, pub buttons: Vec<DeckButton> }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ObsSettings { pub host: String, pub port: u16, pub password: String }
impl Default for ObsSettings { fn default() -> Self { Self { host: "127.0.0.1".into(), port: 4455, password: String::new() } } }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DeckConfig {
    pub app_name: String,
    pub port: u16,
    pub theme: DeckTheme,
    pub accent_palette: AccentPalette,
    pub dynamic_track_accent: bool,
    pub preferred_ip: Option<String>,
    pub default_keep_screen_on: bool,
    pub haptics_enabled: bool,
    pub minimize_to_tray: bool,
    pub start_minimized: bool,
    pub recorder: RecorderSettings,
    pub replay: ReplaySettings,
    pub obs: ObsSettings,
    pub audio_scenes: Vec<AudioScene>,
    pub chat_mix: ChatMixSettings,
    pub auto_switch_enabled: bool,
    pub auto_switch_rules: Vec<AutoSwitchRule>,
    pub ping_host: String,
    pub pairing: PairingSettings,
    pub pages: Vec<DeckPage>,
}

impl Default for DeckConfig {
    fn default() -> Self {
        let mut clip = DeckButton::simple("replay_clip", "Сделать клип", "clapperboard", "5 МИН", "#10B981", ButtonAction::ReplaySave { duration_sec: None });
        clip.span_cols = 2;
        clip.long_press = Some(SimpleAction::ReplayToggle);
        let ym = || AudioTarget::Process { name: "yamusic-rs".into() };
        let mut mpop = DeckButton::simple("folder_music_quick", "Музыка", "music", "POPUP", "#F59E0B", ButtonAction::Folder(Box::new(FolderConfig {
            style: FolderStyle::Popup, auto_close: false, columns: 3,
            buttons: vec![
                DeckButton::simple("popup_prev", "Назад", "skip-back", "PREV", "#64748B", ButtonAction::Media { command: MediaCommand::PrevTrack }),
                DeckButton::simple("popup_play", "Плей / Пауза", "play", "PLAY", "#10B981", ButtonAction::Media { command: MediaCommand::PlayPause }),
                DeckButton::simple("popup_next", "Вперёд", "skip-forward", "NEXT", "#64748B", ButtonAction::Media { command: MediaCommand::NextTrack }),
                DeckButton::simple("popup_ym_down", "Музыка -", "volume-1", "APP -", "#F59E0B", ButtonAction::AppVolume { target: ym(), op: VolumeOp::Delta { delta: -10 } }),
                DeckButton::simple("popup_ym_mute", "Мьют Музыки", "volume-x", "MUTE", "#EF4444", ButtonAction::AppVolume { target: ym(), op: VolumeOp::ToggleMute }),
                DeckButton::simple("popup_ym_up", "Музыка +", "volume-2", "APP +", "#F59E0B", ButtonAction::AppVolume { target: ym(), op: VolumeOp::Delta { delta: 10 } }),
            ],
        })));
        mpop.swipe_audio_process = Some("yamusic-rs".into());

        Self {
            app_name: "VeltDeck".into(), port: 8787, theme: DeckTheme::Dark, accent_palette: AccentPalette::Indigo,
            dynamic_track_accent: true, preferred_ip: None, default_keep_screen_on: true, haptics_enabled: true,
            minimize_to_tray: true, start_minimized: false, recorder: Default::default(), replay: Default::default(),
            obs: Default::default(), audio_scenes: default_audio_scenes(), chat_mix: Default::default(),
            auto_switch_enabled: true, auto_switch_rules: vec![], ping_host: "1.1.1.1".into(), pairing: Default::default(),
            pages: vec![
                DeckPage { id: "main".into(), name: "Главное".into(), icon: "layout-grid".into(), columns: 3, buttons: vec![
                    DeckButton::simple("sys_mic", "Микрофон", "mic", "OS MIC", "#10B981", ButtonAction::SystemMicMute),
                    clip,
                    DeckButton::simple("discord_mic_toggle", "Чат Мик", "mic", "TOGGLE", "#6366F1", ButtonAction::Toggle(Box::new(ToggleConfig {
                        on_label: "Чат: Выкл".into(), on_icon: "mic-off".into(), on_accent: "#EF4444".into(), on_action: SimpleAction::Hotkey { keys: "Ctrl+Shift+M".into() },
                        off_label: "Чат: Вкл".into(), off_icon: "mic".into(), off_accent: "#6366F1".into(), off_action: SimpleAction::Hotkey { keys: "Ctrl+Shift+M".into() },
                    }))),
                    DeckButton::simple("screen_rec", "Запись экрана", "circle-dot", "MP4", "#EF4444", ButtonAction::ScreenRecord),
                    mpop,
                    DeckButton::simple("game_mode", "Игровой режим", "gamepad-2", "GAME", "#8B5CF6", ButtonAction::GameMode { music_process: "yamusic-rs".into(), music_level: 20, enable_replay: true, high_perf_power: true }),
                    DeckButton::simple("switch_audio_out", "Наушники / Кол.", "headphones", "OUT", "#0EA5E9", ButtonAction::SwitchAudioDevice { device_name: None }),
                    DeckButton::simple("screenshot", "Скриншот", "camera", "WIN+SH+S", "#3B82F6", ButtonAction::Hotkey { keys: "Win+Shift+S".into() }),
                ]},
                DeckPage { id: "media".into(), name: "Яндекс Музыка".into(), icon: "music".into(), columns: 3, buttons: vec![
                    DeckButton::simple("media_prev", "Назад", "skip-back", "PREV", "#64748B", ButtonAction::Media { command: MediaCommand::PrevTrack }),
                    DeckButton::simple("media_play", "Пауза / Плей", "play", "PLAY", "#10B981", ButtonAction::Media { command: MediaCommand::PlayPause }),
                    DeckButton::simple("media_next", "Вперёд", "skip-forward", "NEXT", "#64748B", ButtonAction::Media { command: MediaCommand::NextTrack }),
                    DeckButton::simple("ym_vol_down", "Музыка Тише", "volume-1", "APP -", "#F59E0B", ButtonAction::AppVolume { target: ym(), op: VolumeOp::Delta { delta: -8 } }),
                    DeckButton::simple("ym_vol_mute", "Мьют Музыки", "volume-x", "MUTE", "#EF4444", ButtonAction::AppVolume { target: ym(), op: VolumeOp::ToggleMute }),
                    DeckButton::simple("ym_vol_up", "Музыка Громче", "volume-2", "APP +", "#F59E0B", ButtonAction::AppVolume { target: ym(), op: VolumeOp::Delta { delta: 8 } }),
                ]},
                DeckPage { id: "capture".into(), name: "Клипы & Система".into(), icon: "video".into(), columns: 3, buttons: vec![
                    DeckButton::simple("replay_toggle", "Буфер Replay", "radio", "5 МИН", "#10B981", ButtonAction::ReplayToggle),
                    DeckButton::simple("replay_save_30", "Клип 30 сек", "scissors", "30S", "#0EA5E9", ButtonAction::ReplaySave { duration_sec: Some(30) }),
                    DeckButton::simple("built_in_rec", "Запись VeltDeck", "circle-dot", "MP4", "#EF4444", ButtonAction::ScreenRecord),
                    DeckButton::simple("open_rec_dir", "Папка клипов", "folder", "DIR", "#F59E0B", ButtonAction::Command { command: "explorer %USERPROFILE%\\Videos\\VeltDeck".into() }),
                    DeckButton::simple("shutdown_30m", "Сон через 30м", "power", "30M", "#F43F5E", ButtonAction::ShutdownTimer { minutes: 30 }),
                    DeckButton::simple("open_touchpad", "Тачпад ПК", "monitor", "PAD", "#6366F1", ButtonAction::OpenTouchpad),
                ]},
            ],
        }
    }
}

impl DeckConfig {
    pub fn default_path() -> PathBuf {
        std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("deck.toml"))).unwrap_or_else(|| PathBuf::from("deck.toml"))
    }

    /// Loads config cleanly; if an existing file is syntactically corrupted, backs it up to `.corrupt` before falling back!
    pub fn load_or_create(path: &Path) -> Result<Self> {
        if path.exists() {
            let raw = std::fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))?;
            match toml::from_str::<Self>(&raw) {
                Ok(mut cfg) => {
                    if cfg.normalize_all_icons() { let _ = cfg.save(path); }
                    Ok(cfg)
                }
                Err(e) => {
                    let _ = std::fs::copy(path, path.with_extension("toml.corrupt"));
                    Err(e).with_context(|| format!("corrupted {} backed up to .toml.corrupt", path.display()))
                }
            }
        } else {
            let cfg = Self::default();
            let _ = cfg.save(path);
            Ok(cfg)
        }
    }

    fn normalize_buttons(buttons: &mut [DeckButton]) -> bool {
        let mut changed = false;
        for b in buttons {
            let norm = icons::normalize_icon_key(&b.icon);
            if norm != b.icon { b.icon = norm; changed = true; }
            let (sc, sr) = (b.span_cols.clamp(1, 2), b.span_rows.clamp(1, 2));
            if b.span_cols != sc || b.span_rows != sr { b.span_cols = sc; b.span_rows = sr; changed = true; }
            if let ButtonAction::Folder(f) = &mut b.action && Self::normalize_buttons(&mut f.buttons) { changed = true; }
        }
        changed
    }

    fn normalize_all_icons(&mut self) -> bool {
        let mut changed = false;
        for p in &mut self.pages {
            let norm = icons::normalize_icon_key(&p.icon);
            if norm != p.icon { p.icon = norm; changed = true; }
            if p.columns < 2 || p.columns > 4 { p.columns = p.columns.clamp(2, 4); changed = true; }
            if Self::normalize_buttons(&mut p.buttons) { changed = true; }
        }
        changed
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let s = toml::to_string_pretty(self).context("failed to serialize config")?;
        util::write_atomic(path, s.as_bytes())
    }

    fn find_in_slice<'a>(buttons: &'a [DeckButton], id: &str) -> Option<&'a DeckButton> {
        for b in buttons {
            if b.id == id { return Some(b); }
            if let ButtonAction::Folder(f) = &b.action && let Some(hit) = Self::find_in_slice(&f.buttons, id) { return Some(hit); }
        }
        None
    }

    pub fn find_button(&self, id: &str) -> Option<&DeckButton> {
        self.pages.iter().find_map(|p| Self::find_in_slice(&p.buttons, id))
    }

    pub fn find_button_by_path(&self, path: &[String]) -> Option<&DeckButton> {
        if path.is_empty() { return None; }
        if path.len() == 1 { return self.find_button(&path[0]); }
        let mut slice: &[DeckButton] = if let Some(pg) = self.pages.iter().find(|p| p.id == path[0]) {
            &pg.buttons
        } else if let Some(ButtonAction::Folder(f)) = self.find_button(&path[0]).map(|b| &b.action) {
            &f.buttons
        } else {
            return None;
        };
        for (i, seg) in path[1..].iter().enumerate() {
            let hit = slice.iter().find(|b| &b.id == seg)?;
            if i + 2 == path.len() { return Some(hit); }
            if let ButtonAction::Folder(f) = &hit.action { slice = &f.buttons; } else { return None; }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_roundtrips_compact_enum_and_paths() {
        let cfg = DeckConfig::default();
        assert!(std::mem::size_of::<ButtonAction>() <= 64);
        let parsed: DeckConfig = toml::from_str(&toml::to_string_pretty(&cfg).unwrap()).unwrap();
        assert_eq!(cfg, parsed);
        assert!(parsed.find_button_by_path(&[]).is_none());
        assert!(parsed.find_button_by_path(&["main".into(), "folder_music_quick".into(), "popup_ym_up".into()]).is_some());
        assert!(parsed.find_button_by_path(&["folder_music_quick".into(), "popup_ym_up".into()]).is_some());
    }

    #[test]
    fn corrupt_toml_is_backed_up_before_error() {
        let dir = std::env::temp_dir().join("veltdeck_corrupt_test");
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("deck.toml");
        std::fs::write(&p, "this is = [broken toml").unwrap();
        assert!(DeckConfig::load_or_create(&p).is_err());
        assert!(p.with_extension("toml.corrupt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_v1_toml_cleanly() {
        let v1 = r##"
app_name = "VeltDeck"
port = 8787
theme = "dark"
[[pages]]
id = "main"
name = "Главное"
icon = "layout-grid"
columns = 3
[[pages.buttons]]
id = "t1"
label = "Mic"
icon = "mic"
badge = "TOGGLE"
accent = "#6366F1"
[pages.buttons.action]
type = "toggle"
on_label = "Off"
on_icon = "mic-off"
on_accent = "#EF4444"
off_label = "On"
off_icon = "mic"
off_accent = "#6366F1"
[pages.buttons.action.on_action]
type = "hotkey"
keys = "Ctrl+Shift+M"
[pages.buttons.action.off_action]
type = "hotkey"
keys = "Ctrl+Shift+M"
"##;
        let parsed: DeckConfig = toml::from_str(v1).unwrap();
        assert!(matches!(parsed.find_button("t1").unwrap().action, ButtonAction::Toggle(_)));
        assert!(parsed.minimize_to_tray && parsed.replay.duration_sec == 300);
    }
}
