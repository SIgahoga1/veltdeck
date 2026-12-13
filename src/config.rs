use crate::icons;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum DeckTheme {
    #[default]
    #[serde(alias = "obsidian", alias = "cyber_amber", alias = "arctic_glass")]
    Dark,
    Light,
}

impl DeckTheme {
    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Тёмная",
            Self::Light => "Светлая",
        }
    }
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
    pub const ALL: &[Self] = &[
        Self::Graphite,
        Self::Indigo,
        Self::Emerald,
        Self::Amber,
        Self::Coral,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Graphite => "Графит",
            Self::Indigo => "Индиго",
            Self::Emerald => "Изумруд",
            Self::Amber => "Янтарь",
            Self::Coral => "Коралл",
        }
    }

    pub fn primary_hex(self) -> &'static str {
        match self {
            Self::Graphite => "#64748B",
            Self::Indigo => "#6366F1",
            Self::Emerald => "#10B981",
            Self::Amber => "#F59E0B",
            Self::Coral => "#F43F5E",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum RecorderQuality {
    High,
    #[default]
    Medium,
    Compact,
}

impl RecorderQuality {
    pub fn label(self) -> &'static str {
        match self {
            Self::High => "Высокое",
            Self::Medium => "Среднее",
            Self::Compact => "Компактное",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RecorderSettings {
    #[serde(default)]
    pub output_dir: String,
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default)]
    pub quality: RecorderQuality,
    #[serde(default)]
    pub record_mic: bool,
    #[serde(default)]
    pub mic_device: String,
}

fn default_fps() -> u32 {
    60
}

impl Default for RecorderSettings {
    fn default() -> Self {
        Self {
            output_dir: String::new(),
            fps: 60,
            quality: RecorderQuality::Medium,
            record_mic: false,
            mic_device: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReplayBufferMode {
    #[default]
    Ram,
    Disk,
}

impl ReplayBufferMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ram => "RAM (0 износа SSD)",
            Self::Disk => "Диск (%TEMP%)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReplaySettings {
    #[serde(default)]
    pub enabled_on_start: bool,
    #[serde(default = "default_true")]
    pub auto_on_game: bool,
    #[serde(default = "default_replay_duration")]
    pub duration_sec: u32,
    #[serde(default)]
    pub buffer_mode: ReplayBufferMode,
    #[serde(default = "default_true")]
    pub record_system_audio: bool,
    #[serde(default = "default_true")]
    pub record_mic: bool,
    #[serde(default)]
    pub mic_device: String,
    #[serde(default = "default_true")]
    pub copy_to_clipboard: bool,
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default)]
    pub quality: RecorderQuality,
    #[serde(default)]
    pub output_dir: String,
}

fn default_replay_duration() -> u32 {
    300
}

impl Default for ReplaySettings {
    fn default() -> Self {
        Self {
            enabled_on_start: false,
            auto_on_game: true,
            duration_sec: 300,
            buffer_mode: ReplayBufferMode::Ram,
            record_system_audio: true,
            record_mic: true,
            mic_device: String::new(),
            copy_to_clipboard: true,
            fps: 60,
            quality: RecorderQuality::Medium,
            output_dir: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MediaCommand {
    PlayPause,
    NextTrack,
    PrevTrack,
    VolumeUp,
    VolumeDown,
    VolumeMute,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ObsAction {
    ToggleRecord,
    SaveReplay,
    ToggleStream,
    SwitchScene { scene: String },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum FolderStyle {
    #[default]
    Nested,
    Popup,
}

impl FolderStyle {
    pub fn label(self) -> &'static str {
        match self {
            Self::Nested => "Вложенная папка",
            Self::Popup => "Быстрый поп-ап",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "target_kind", rename_all = "snake_case")]
pub enum AudioTarget {
    Process { name: String },
    ActiveWindow,
    Master,
    Mic,
}

impl Default for AudioTarget {
    fn default() -> Self {
        Self::ActiveWindow
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum VolumeOp {
    Delta { delta: i8 },
    Set { level: u8 },
    ToggleMute,
}

impl Default for VolumeOp {
    fn default() -> Self {
        Self::Delta { delta: 8 }
    }
}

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
    #[serde(default = "default_scene_icon")]
    pub icon: String,
    pub levels: Vec<AppAudioLevel>,
}

fn default_scene_icon() -> String {
    "sliders-horizontal".into()
}

pub fn default_audio_scenes() -> Vec<AudioScene> {
    vec![
        AudioScene {
            id: "scene_call".into(),
            name: "Созвон".into(),
            icon: "headphones".into(),
            levels: vec![
                AppAudioLevel {
                    process: "yamusic-rs".into(),
                    level: 15,
                    muted: Some(false),
                },
                AppAudioLevel {
                    process: "gravecord".into(),
                    level: 100,
                    muted: Some(false),
                },
                AppAudioLevel {
                    process: "discord".into(),
                    level: 100,
                    muted: Some(false),
                },
            ],
        },
        AudioScene {
            id: "scene_game".into(),
            name: "Игра".into(),
            icon: "gamepad-2".into(),
            levels: vec![
                AppAudioLevel {
                    process: "yamusic-rs".into(),
                    level: 25,
                    muted: Some(false),
                },
                AppAudioLevel {
                    process: "gravecord".into(),
                    level: 85,
                    muted: Some(false),
                },
            ],
        },
        AudioScene {
            id: "scene_music".into(),
            name: "Музыка".into(),
            icon: "music".into(),
            levels: vec![AppAudioLevel {
                process: "yamusic-rs".into(),
                level: 90,
                muted: Some(false),
            }],
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatMixSettings {
    #[serde(default = "default_chat_process")]
    pub chat_process: String,
    /// -100 = only chat, 0 = balanced, +100 = only game/other apps
    #[serde(default)]
    pub balance: i8,
}

fn default_chat_process() -> String {
    "gravecord".into()
}

impl Default for ChatMixSettings {
    fn default() -> Self {
        Self {
            chat_process: default_chat_process(),
            balance: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AutoSwitchRule {
    pub process_contains: String,
    pub page_id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    pub added_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct PairingSettings {
    /// When enabled, new Wi-Fi devices must be approved on PC before sending commands.
    #[serde(default)]
    pub require_pairing: bool,
    #[serde(default)]
    pub approved_devices: Vec<PairedDevice>,
}

/// Non-recursive action executed on ON/OFF Toggle transitions, MultiAction steps, or Long-Press.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SimpleAction {
    LaunchApp {
        path: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        focus_if_running: bool,
    },
    OpenUrl {
        url: String,
    },
    Hotkey {
        keys: String,
    },
    Media {
        command: MediaCommand,
    },
    Command {
        command: String,
    },
    PlaySound {
        path: String,
    },
    AppVolume {
        target: AudioTarget,
        op: VolumeOp,
    },
    ReplaySave {
        #[serde(default)]
        duration_sec: Option<u32>,
    },
    ReplayToggle,
    SwitchAudioDevice {
        #[serde(default)]
        device_name: Option<String>,
    },
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ActionStep {
    pub action: SimpleAction,
    #[serde(default)]
    pub delay_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ButtonAction {
    LaunchApp {
        path: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        focus_if_running: bool,
    },
    OpenUrl {
        url: String,
    },
    Hotkey {
        keys: String,
    },
    Media {
        command: MediaCommand,
    },
    Command {
        command: String,
    },
    Obs {
        action: ObsAction,
    },
    PlaySound {
        path: String,
    },
    /// Built-in Windows desktop MP4 recorder (ffmpeg GPU accelerated)
    ScreenRecord,
    /// Real Windows Core Audio microphone mute toggle (synced live with OS)
    SystemMicMute,
    /// Real Windows Core Audio speaker mute toggle (synced live with OS)
    SystemSpeakerMute,
    /// Custom 2-state ON/OFF switch (e.g. Discord/Gravecord Ctrl+Shift+M, modes, scripts)
    Toggle {
        on_label: String,
        on_icon: String,
        on_accent: String,
        on_action: SimpleAction,
        off_label: String,
        off_icon: String,
        off_accent: String,
        off_action: SimpleAction,
    },
    /// Nested folder or compact popup overlay containing sub-buttons and toggles
    Folder {
        #[serde(default)]
        style: FolderStyle,
        #[serde(default)]
        auto_close: bool,
        #[serde(default = "default_folder_cols")]
        columns: usize,
        #[serde(default)]
        buttons: Vec<DeckButton>,
    },
    /// Native multi-step action pack (e.g., launch game + Gravecord + dim music)
    MultiAction {
        #[serde(default)]
        steps: Vec<ActionStep>,
    },
    /// Save Instant Replay clip from rolling RAM/Disk buffer
    ReplaySave {
        #[serde(default)]
        duration_sec: Option<u32>,
    },
    /// Start/Stop background Instant Replay rolling buffer
    ReplayToggle,
    /// Per-app or active-window volume control via Windows Core Audio
    AppVolume {
        #[serde(default)]
        target: AudioTarget,
        #[serde(default)]
        op: VolumeOp,
    },
    /// Apply a saved audio scene (e.g., "Созвон", "Игра", "Музыка")
    AudioScene {
        scene_id: String,
    },
    /// Switch Windows default audio output device (Headphones <-> Speakers)
    SwitchAudioDevice {
        #[serde(default)]
        device_name: Option<String>,
    },
    /// One-tap Game Mode (dim music, enable Replay, high-performance power plan)
    GameMode {
        #[serde(default = "default_music_proc")]
        music_process: String,
        #[serde(default = "default_game_music_level")]
        music_level: u8,
        #[serde(default = "default_true")]
        enable_replay: bool,
        #[serde(default = "default_true")]
        high_perf_power: bool,
    },
    /// Delayed PC shutdown timer with live countdown (tap again to cancel)
    ShutdownTimer {
        #[serde(default = "default_shutdown_min")]
        minutes: u32,
    },
    /// Opens Touchpad / Wireless Keyboard / Clipboard drawer on phone
    OpenTouchpad,
}

fn default_folder_cols() -> usize {
    3
}

fn default_music_proc() -> String {
    "yamusic-rs".into()
}

fn default_game_music_level() -> u8 {
    20
}

fn default_shutdown_min() -> u32 {
    30
}

impl ButtonAction {
    pub fn kind_label(&self) -> &'static str {
        match self {
            ButtonAction::LaunchApp { .. } => "APP",
            ButtonAction::OpenUrl { .. } => "WEB",
            ButtonAction::Hotkey { .. } => "KEY",
            ButtonAction::Media { .. } => "MEDIA",
            ButtonAction::Command { .. } => "CMD",
            ButtonAction::Obs { .. } => "OBS",
            ButtonAction::PlaySound { .. } => "SFX",
            ButtonAction::ScreenRecord => "REC",
            ButtonAction::SystemMicMute => "MIC",
            ButtonAction::SystemSpeakerMute => "VOL",
            ButtonAction::Toggle { .. } => "TOGGLE",
            ButtonAction::Folder {
                style: FolderStyle::Popup,
                ..
            } => "POPUP",
            ButtonAction::Folder { .. } => "FOLDER",
            ButtonAction::MultiAction { .. } => "PACK",
            ButtonAction::ReplaySave { .. } => "CLIP",
            ButtonAction::ReplayToggle => "REPLAY",
            ButtonAction::AppVolume { .. } => "APP VOL",
            ButtonAction::AudioScene { .. } => "SCENE",
            ButtonAction::SwitchAudioDevice { .. } => "OUT",
            ButtonAction::GameMode { .. } => "GAME",
            ButtonAction::ShutdownTimer { .. } => "TIMER",
            ButtonAction::OpenTouchpad => "PAD",
        }
    }
}

fn default_span() -> u8 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeckButton {
    pub id: String,
    pub label: String,
    pub icon: String,
    pub badge: String,
    pub accent: String,
    pub action: ButtonAction,
    #[serde(default = "default_span")]
    pub span_cols: u8,
    #[serde(default = "default_span")]
    pub span_rows: u8,
    #[serde(default)]
    pub long_press: Option<SimpleAction>,
    #[serde(default)]
    pub swipe_audio_process: Option<String>,
    #[serde(default)]
    pub exe_icon_key: Option<String>,
}

impl DeckButton {
    pub fn simple(
        id: impl Into<String>,
        label: impl Into<String>,
        icon: impl Into<String>,
        badge: impl Into<String>,
        accent: impl Into<String>,
        action: ButtonAction,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: icon.into(),
            badge: badge.into(),
            accent: accent.into(),
            action,
            span_cols: 1,
            span_rows: 1,
            long_press: None,
            swipe_audio_process: None,
            exe_icon_key: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeckPage {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub columns: usize,
    pub buttons: Vec<DeckButton>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ObsSettings {
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub password: String,
}

impl Default for ObsSettings {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 4455,
            password: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeckConfig {
    pub app_name: String,
    pub port: u16,
    #[serde(default)]
    pub theme: DeckTheme,
    #[serde(default)]
    pub accent_palette: AccentPalette,
    #[serde(default = "default_true")]
    pub dynamic_track_accent: bool,
    #[serde(default)]
    pub preferred_ip: Option<String>,
    #[serde(default = "default_true")]
    pub default_keep_screen_on: bool,
    #[serde(default = "default_true")]
    pub haptics_enabled: bool,
    #[serde(default = "default_true")]
    pub minimize_to_tray: bool,
    #[serde(default)]
    pub start_minimized: bool,
    #[serde(default)]
    pub recorder: RecorderSettings,
    #[serde(default)]
    pub replay: ReplaySettings,
    #[serde(default)]
    pub obs: ObsSettings,
    #[serde(default = "default_audio_scenes")]
    pub audio_scenes: Vec<AudioScene>,
    #[serde(default)]
    pub chat_mix: ChatMixSettings,
    #[serde(default = "default_true")]
    pub auto_switch_enabled: bool,
    #[serde(default)]
    pub auto_switch_rules: Vec<AutoSwitchRule>,
    #[serde(default = "default_ping_host")]
    pub ping_host: String,
    #[serde(default)]
    pub pairing: PairingSettings,
    pub pages: Vec<DeckPage>,
}

fn default_true() -> bool {
    true
}

fn default_ping_host() -> String {
    "1.1.1.1".into()
}

impl Default for DeckConfig {
    fn default() -> Self {
        let mut clip_btn = DeckButton::simple(
            "replay_clip",
            "Сделать клип",
            "clapperboard",
            "5 МИН",
            "#10B981",
            ButtonAction::ReplaySave { duration_sec: None },
        );
        clip_btn.span_cols = 2;
        clip_btn.long_press = Some(SimpleAction::ReplayToggle);

        let mut music_folder = DeckButton::simple(
            "folder_music_quick",
            "Музыка",
            "music",
            "POPUP",
            "#F59E0B",
            ButtonAction::Folder {
                style: FolderStyle::Popup,
                auto_close: false,
                columns: 3,
                buttons: vec![
                    DeckButton::simple(
                        "popup_prev",
                        "Назад",
                        "skip-back",
                        "PREV",
                        "#64748B",
                        ButtonAction::Media {
                            command: MediaCommand::PrevTrack,
                        },
                    ),
                    DeckButton::simple(
                        "popup_play",
                        "Плей / Пауза",
                        "play",
                        "PLAY",
                        "#10B981",
                        ButtonAction::Media {
                            command: MediaCommand::PlayPause,
                        },
                    ),
                    DeckButton::simple(
                        "popup_next",
                        "Вперёд",
                        "skip-forward",
                        "NEXT",
                        "#64748B",
                        ButtonAction::Media {
                            command: MediaCommand::NextTrack,
                        },
                    ),
                    DeckButton::simple(
                        "popup_ym_down",
                        "Музыка -",
                        "volume-1",
                        "APP -",
                        "#F59E0B",
                        ButtonAction::AppVolume {
                            target: AudioTarget::Process {
                                name: "yamusic-rs".into(),
                            },
                            op: VolumeOp::Delta { delta: -10 },
                        },
                    ),
                    DeckButton::simple(
                        "popup_ym_mute",
                        "Мьют Музыки",
                        "volume-x",
                        "MUTE",
                        "#EF4444",
                        ButtonAction::AppVolume {
                            target: AudioTarget::Process {
                                name: "yamusic-rs".into(),
                            },
                            op: VolumeOp::ToggleMute,
                        },
                    ),
                    DeckButton::simple(
                        "popup_ym_up",
                        "Музыка +",
                        "volume-2",
                        "APP +",
                        "#F59E0B",
                        ButtonAction::AppVolume {
                            target: AudioTarget::Process {
                                name: "yamusic-rs".into(),
                            },
                            op: VolumeOp::Delta { delta: 10 },
                        },
                    ),
                ],
            },
        );
        music_folder.swipe_audio_process = Some("yamusic-rs".into());

        Self {
            app_name: "VeltDeck".into(),
            port: 8787,
            theme: DeckTheme::Dark,
            accent_palette: AccentPalette::Indigo,
            dynamic_track_accent: true,
            preferred_ip: None,
            default_keep_screen_on: true,
            haptics_enabled: true,
            minimize_to_tray: true,
            start_minimized: false,
            recorder: RecorderSettings::default(),
            replay: ReplaySettings::default(),
            obs: ObsSettings::default(),
            audio_scenes: default_audio_scenes(),
            chat_mix: ChatMixSettings::default(),
            auto_switch_enabled: true,
            auto_switch_rules: vec![],
            ping_host: default_ping_host(),
            pairing: PairingSettings::default(),
            pages: vec![
                DeckPage {
                    id: "main".into(),
                    name: "Главное".into(),
                    icon: "layout-grid".into(),
                    columns: 3,
                    buttons: vec![
                        DeckButton::simple(
                            "sys_mic",
                            "Микрофон",
                            "mic",
                            "OS MIC",
                            "#10B981",
                            ButtonAction::SystemMicMute,
                        ),
                        clip_btn,
                        DeckButton::simple(
                            "discord_mic_toggle",
                            "Чат Мик",
                            "mic",
                            "TOGGLE",
                            "#6366F1",
                            ButtonAction::Toggle {
                                on_label: "Чат: Выкл".into(),
                                on_icon: "mic-off".into(),
                                on_accent: "#EF4444".into(),
                                on_action: SimpleAction::Hotkey {
                                    keys: "Ctrl+Shift+M".into(),
                                },
                                off_label: "Чат: Вкл".into(),
                                off_icon: "mic".into(),
                                off_accent: "#6366F1".into(),
                                off_action: SimpleAction::Hotkey {
                                    keys: "Ctrl+Shift+M".into(),
                                },
                            },
                        ),
                        DeckButton::simple(
                            "screen_rec",
                            "Запись экрана",
                            "circle-dot",
                            "MP4",
                            "#EF4444",
                            ButtonAction::ScreenRecord,
                        ),
                        music_folder,
                        DeckButton::simple(
                            "game_mode",
                            "Игровой режим",
                            "gamepad-2",
                            "GAME",
                            "#8B5CF6",
                            ButtonAction::GameMode {
                                music_process: "yamusic-rs".into(),
                                music_level: 20,
                                enable_replay: true,
                                high_perf_power: true,
                            },
                        ),
                        DeckButton::simple(
                            "switch_audio_out",
                            "Наушники / Кол.",
                            "headphones",
                            "OUT",
                            "#0EA5E9",
                            ButtonAction::SwitchAudioDevice { device_name: None },
                        ),
                        DeckButton::simple(
                            "screenshot",
                            "Скриншот",
                            "camera",
                            "WIN+SH+S",
                            "#3B82F6",
                            ButtonAction::Hotkey {
                                keys: "Win+Shift+S".into(),
                            },
                        ),
                    ],
                },
                DeckPage {
                    id: "media".into(),
                    name: "Яндекс Музыка".into(),
                    icon: "music".into(),
                    columns: 3,
                    buttons: vec![
                        DeckButton::simple(
                            "media_prev",
                            "Назад",
                            "skip-back",
                            "PREV",
                            "#64748B",
                            ButtonAction::Media {
                                command: MediaCommand::PrevTrack,
                            },
                        ),
                        DeckButton::simple(
                            "media_play",
                            "Пауза / Плей",
                            "play",
                            "PLAY",
                            "#10B981",
                            ButtonAction::Media {
                                command: MediaCommand::PlayPause,
                            },
                        ),
                        DeckButton::simple(
                            "media_next",
                            "Вперёд",
                            "skip-forward",
                            "NEXT",
                            "#64748B",
                            ButtonAction::Media {
                                command: MediaCommand::NextTrack,
                            },
                        ),
                        DeckButton::simple(
                            "ym_vol_down",
                            "Музыка Тише",
                            "volume-1",
                            "APP -",
                            "#F59E0B",
                            ButtonAction::AppVolume {
                                target: AudioTarget::Process {
                                    name: "yamusic-rs".into(),
                                },
                                op: VolumeOp::Delta { delta: -8 },
                            },
                        ),
                        DeckButton::simple(
                            "ym_vol_mute",
                            "Мьют Музыки",
                            "volume-x",
                            "MUTE",
                            "#EF4444",
                            ButtonAction::AppVolume {
                                target: AudioTarget::Process {
                                    name: "yamusic-rs".into(),
                                },
                                op: VolumeOp::ToggleMute,
                            },
                        ),
                        DeckButton::simple(
                            "ym_vol_up",
                            "Музыка Громче",
                            "volume-2",
                            "APP +",
                            "#F59E0B",
                            ButtonAction::AppVolume {
                                target: AudioTarget::Process {
                                    name: "yamusic-rs".into(),
                                },
                                op: VolumeOp::Delta { delta: 8 },
                            },
                        ),
                    ],
                },
                DeckPage {
                    id: "capture".into(),
                    name: "Клипы & Система".into(),
                    icon: "video".into(),
                    columns: 3,
                    buttons: vec![
                        DeckButton::simple(
                            "replay_toggle",
                            "Буфер Replay",
                            "radio",
                            "5 МИН",
                            "#10B981",
                            ButtonAction::ReplayToggle,
                        ),
                        DeckButton::simple(
                            "replay_save_30",
                            "Клип 30 сек",
                            "scissors",
                            "30S",
                            "#0EA5E9",
                            ButtonAction::ReplaySave {
                                duration_sec: Some(30),
                            },
                        ),
                        DeckButton::simple(
                            "built_in_rec",
                            "Запись VeltDeck",
                            "circle-dot",
                            "MP4",
                            "#EF4444",
                            ButtonAction::ScreenRecord,
                        ),
                        DeckButton::simple(
                            "open_rec_dir",
                            "Папка клипов",
                            "folder",
                            "DIR",
                            "#F59E0B",
                            ButtonAction::Command {
                                command: "explorer %USERPROFILE%\\Videos\\VeltDeck".into(),
                            },
                        ),
                        DeckButton::simple(
                            "shutdown_30m",
                            "Сон через 30м",
                            "power",
                            "30M",
                            "#F43F5E",
                            ButtonAction::ShutdownTimer { minutes: 30 },
                        ),
                        DeckButton::simple(
                            "open_touchpad",
                            "Тачпад ПК",
                            "monitor",
                            "PAD",
                            "#6366F1",
                            ButtonAction::OpenTouchpad,
                        ),
                    ],
                },
            ],
        }
    }
}

impl DeckConfig {
    pub fn default_path() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("deck.toml")))
            .unwrap_or_else(|| PathBuf::from("deck.toml"))
    }

    pub fn load_or_create(path: &Path) -> Result<Self> {
        if path.exists() {
            let raw = std::fs::read_to_string(path)
                .with_context(|| format!("failed to read {}", path.display()))?;
            let mut cfg: Self = toml::from_str(&raw)
                .with_context(|| format!("failed to parse {}", path.display()))?;
            if cfg.normalize_all_icons() {
                let _ = cfg.save(path);
            }
            Ok(cfg)
        } else {
            let cfg = Self::default();
            let _ = cfg.save(path);
            Ok(cfg)
        }
    }

    fn normalize_buttons(buttons: &mut [DeckButton]) -> bool {
        let mut changed = false;
        for btn in buttons {
            let norm = icons::normalize_icon_key(&btn.icon);
            if norm != btn.icon {
                btn.icon = norm;
                changed = true;
            }
            if btn.span_cols == 0 || btn.span_cols > 2 {
                btn.span_cols = btn.span_cols.clamp(1, 2);
                changed = true;
            }
            if btn.span_rows == 0 || btn.span_rows > 2 {
                btn.span_rows = btn.span_rows.clamp(1, 2);
                changed = true;
            }
            if let ButtonAction::Folder {
                buttons: sub_buttons,
                ..
            } = &mut btn.action
            {
                if Self::normalize_buttons(sub_buttons) {
                    changed = true;
                }
            }
        }
        changed
    }

    fn normalize_all_icons(&mut self) -> bool {
        let mut changed = false;
        for page in &mut self.pages {
            let norm = icons::normalize_icon_key(&page.icon);
            if norm != page.icon {
                page.icon = norm;
                changed = true;
            }
            if Self::normalize_buttons(&mut page.buttons) {
                changed = true;
            }
        }
        changed
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let serialized = toml::to_string_pretty(self).context("failed to serialize config")?;
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(path, serialized)
            .with_context(|| format!("failed to write {}", path.display()))?;
        Ok(())
    }

    fn find_in_slice<'a>(buttons: &'a [DeckButton], id: &str) -> Option<&'a DeckButton> {
        for btn in buttons {
            if btn.id == id {
                return Some(btn);
            }
            if let ButtonAction::Folder {
                buttons: sub_buttons,
                ..
            } = &btn.action
            {
                if let Some(found) = Self::find_in_slice(sub_buttons, id) {
                    return Some(found);
                }
            }
        }
        None
    }

    pub fn find_button(&self, id: &str) -> Option<&DeckButton> {
        for page in &self.pages {
            if let Some(found) = Self::find_in_slice(&page.buttons, id) {
                return Some(found);
            }
        }
        None
    }

    pub fn find_button_by_path(&self, path: &[String]) -> Option<&DeckButton> {
        if path.is_empty() {
            return None;
        }
        if path.len() == 1 {
            return self.find_button(&path[0]);
        }
        // First element can be a page id or folder id
        let mut current: Option<&[DeckButton]> = self
            .pages
            .iter()
            .find(|p| p.id == path[0])
            .map(|p| p.buttons.as_slice());

        let start_idx = if current.is_some() { 1 } else { 0 };
        if current.is_none() {
            let first = self.find_button(&path[0])?;
            if path.len() == 1 {
                return Some(first);
            }
            if let ButtonAction::Folder { buttons, .. } = &first.action {
                current = Some(buttons.as_slice());
            } else {
                return None;
            }
        }

        let slice = current?;
        let mut cur_slice = slice;
        for (i, segment) in path[start_idx..].iter().enumerate() {
            let is_last = i + start_idx + 1 == path.len();
            let found = cur_slice.iter().find(|b| &b.id == segment)?;
            if is_last {
                return Some(found);
            }
            if let ButtonAction::Folder { buttons, .. } = &found.action {
                cur_slice = buttons.as_slice();
            } else {
                return None;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_roundtrips_toml_with_folders_and_spans() {
        let cfg = DeckConfig::default();
        let text = toml::to_string_pretty(&cfg).unwrap();
        let parsed: DeckConfig = toml::from_str(&text).unwrap();
        assert_eq!(cfg, parsed);
        assert!(parsed.find_button("sys_mic").is_some());
        assert!(parsed.find_button("replay_clip").is_some());
        assert_eq!(parsed.find_button("replay_clip").unwrap().span_cols, 2);
        // Nested button inside Popup folder must be discoverable recursively
        assert!(parsed.find_button("popup_ym_up").is_some());
        assert!(
            parsed
                .find_button_by_path(&[
                    "main".into(),
                    "folder_music_quick".into(),
                    "popup_ym_up".into()
                ])
                .is_some()
        );
    }

    #[test]
    fn migrates_v1_deck_toml_cleanly() {
        let v1_toml = r##"
app_name = "VeltDeck"
port = 8787
theme = "dark"
preferred_ip = "192.168.0.155"

[[pages]]
id = "main"
name = "Главное"
icon = "layout-grid"
columns = 3

[[pages.buttons]]
id = "b1"
label = "Discord"
icon = "message-circle"
badge = "APP"
accent = "#6366F1"
[pages.buttons.action]
type = "launch_app"
path = "discord"
args = []
"##;
        let parsed: DeckConfig = toml::from_str(v1_toml).unwrap();
        assert_eq!(parsed.port, 8787);
        assert!(parsed.minimize_to_tray);
        assert_eq!(parsed.replay.duration_sec, 300);
        assert!(!parsed.audio_scenes.is_empty());
        let b1 = parsed.find_button("b1").unwrap();
        assert_eq!(b1.span_cols, 1);
        assert_eq!(b1.span_rows, 1);
    }
}
