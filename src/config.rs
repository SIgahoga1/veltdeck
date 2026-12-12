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

/// Non-recursive action executed on ON or OFF transition of a custom Toggle button.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SimpleAction {
    LaunchApp {
        path: String,
        #[serde(default)]
        args: Vec<String>,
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
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ButtonAction {
    LaunchApp {
        path: String,
        #[serde(default)]
        args: Vec<String>,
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
    /// Custom 2-state ON/OFF switch (e.g. Discord Ctrl+Shift+M, modes, scripts)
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
    pub preferred_ip: Option<String>,
    #[serde(default = "default_true")]
    pub default_keep_screen_on: bool,
    #[serde(default = "default_true")]
    pub haptics_enabled: bool,
    #[serde(default)]
    pub recorder: RecorderSettings,
    #[serde(default)]
    pub obs: ObsSettings,
    pub pages: Vec<DeckPage>,
}

fn default_true() -> bool {
    true
}

impl Default for DeckConfig {
    fn default() -> Self {
        Self {
            app_name: "VeltDeck".into(),
            port: 8787,
            theme: DeckTheme::Dark,
            preferred_ip: None,
            default_keep_screen_on: true,
            haptics_enabled: true,
            recorder: RecorderSettings::default(),
            obs: ObsSettings::default(),
            pages: vec![
                DeckPage {
                    id: "main".into(),
                    name: "Главное".into(),
                    icon: "layout-grid".into(),
                    columns: 3,
                    buttons: vec![
                        DeckButton {
                            id: "sys_mic".into(),
                            label: "Микрофон".into(),
                            icon: "mic".into(),
                            badge: "OS MIC".into(),
                            accent: "#10B981".into(),
                            action: ButtonAction::SystemMicMute,
                        },
                        DeckButton {
                            id: "discord_mic_toggle".into(),
                            label: "Discord Мик".into(),
                            icon: "mic".into(),
                            badge: "TOGGLE".into(),
                            accent: "#6366F1".into(),
                            action: ButtonAction::Toggle {
                                on_label: "Discord: Выкл".into(),
                                on_icon: "mic-off".into(),
                                on_accent: "#EF4444".into(),
                                on_action: SimpleAction::Hotkey {
                                    keys: "Ctrl+Shift+M".into(),
                                },
                                off_label: "Discord: Вкл".into(),
                                off_icon: "mic".into(),
                                off_accent: "#6366F1".into(),
                                off_action: SimpleAction::Hotkey {
                                    keys: "Ctrl+Shift+M".into(),
                                },
                            },
                        },
                        DeckButton {
                            id: "screen_rec".into(),
                            label: "Запись экрана".into(),
                            icon: "circle-dot".into(),
                            badge: "MP4".into(),
                            accent: "#EF4444".into(),
                            action: ButtonAction::ScreenRecord,
                        },
                        DeckButton {
                            id: "discord_app".into(),
                            label: "Discord".into(),
                            icon: "message-circle".into(),
                            badge: "APP".into(),
                            accent: "#6366F1".into(),
                            action: ButtonAction::LaunchApp {
                                path: "discord".into(),
                                args: vec![],
                            },
                        },
                        DeckButton {
                            id: "youtube".into(),
                            label: "YouTube".into(),
                            icon: "play".into(),
                            badge: "WEB".into(),
                            accent: "#EF4444".into(),
                            action: ButtonAction::OpenUrl {
                                url: "https://www.youtube.com".into(),
                            },
                        },
                        DeckButton {
                            id: "clip_instant".into(),
                            label: "Сделать клип".into(),
                            icon: "clapperboard".into(),
                            badge: "ALT+F10".into(),
                            accent: "#10B981".into(),
                            action: ButtonAction::Hotkey {
                                keys: "Alt+F10".into(),
                            },
                        },
                        DeckButton {
                            id: "screenshot".into(),
                            label: "Скриншот".into(),
                            icon: "camera".into(),
                            badge: "WIN+SH+S".into(),
                            accent: "#3B82F6".into(),
                            action: ButtonAction::Hotkey {
                                keys: "Win+Shift+S".into(),
                            },
                        },
                        DeckButton {
                            id: "telegram".into(),
                            label: "Telegram".into(),
                            icon: "send".into(),
                            badge: "WEB".into(),
                            accent: "#0EA5E9".into(),
                            action: ButtonAction::OpenUrl {
                                url: "https://web.telegram.org".into(),
                            },
                        },
                        DeckButton {
                            id: "sys_speaker".into(),
                            label: "Звук ПК".into(),
                            icon: "volume-2".into(),
                            badge: "OS VOL".into(),
                            accent: "#64748B".into(),
                            action: ButtonAction::SystemSpeakerMute,
                        },
                    ],
                },
                DeckPage {
                    id: "media".into(),
                    name: "Медиа".into(),
                    icon: "music".into(),
                    columns: 3,
                    buttons: vec![
                        DeckButton {
                            id: "media_prev".into(),
                            label: "Назад".into(),
                            icon: "skip-back".into(),
                            badge: "PREV".into(),
                            accent: "#64748B".into(),
                            action: ButtonAction::Media {
                                command: MediaCommand::PrevTrack,
                            },
                        },
                        DeckButton {
                            id: "media_play".into(),
                            label: "Пауза / Плей".into(),
                            icon: "play".into(),
                            badge: "PLAY".into(),
                            accent: "#10B981".into(),
                            action: ButtonAction::Media {
                                command: MediaCommand::PlayPause,
                            },
                        },
                        DeckButton {
                            id: "media_next".into(),
                            label: "Вперёд".into(),
                            icon: "skip-forward".into(),
                            badge: "NEXT".into(),
                            accent: "#64748B".into(),
                            action: ButtonAction::Media {
                                command: MediaCommand::NextTrack,
                            },
                        },
                        DeckButton {
                            id: "vol_down".into(),
                            label: "Тише".into(),
                            icon: "volume-1".into(),
                            badge: "VOL -".into(),
                            accent: "#3B82F6".into(),
                            action: ButtonAction::Media {
                                command: MediaCommand::VolumeDown,
                            },
                        },
                        DeckButton {
                            id: "vol_mute".into(),
                            label: "Без звука".into(),
                            icon: "volume-x".into(),
                            badge: "MUTE".into(),
                            accent: "#EF4444".into(),
                            action: ButtonAction::SystemSpeakerMute,
                        },
                        DeckButton {
                            id: "vol_up".into(),
                            label: "Громче".into(),
                            icon: "volume-2".into(),
                            badge: "VOL +".into(),
                            accent: "#3B82F6".into(),
                            action: ButtonAction::Media {
                                command: MediaCommand::VolumeUp,
                            },
                        },
                    ],
                },
                DeckPage {
                    id: "capture".into(),
                    name: "Запись & OBS".into(),
                    icon: "video".into(),
                    columns: 3,
                    buttons: vec![
                        DeckButton {
                            id: "built_in_rec".into(),
                            label: "Запись VeltDeck".into(),
                            icon: "circle-dot".into(),
                            badge: "MP4".into(),
                            accent: "#EF4444".into(),
                            action: ButtonAction::ScreenRecord,
                        },
                        DeckButton {
                            id: "obs_rec".into(),
                            label: "OBS Запись".into(),
                            icon: "video".into(),
                            badge: "OBS".into(),
                            accent: "#EF4444".into(),
                            action: ButtonAction::Obs {
                                action: ObsAction::ToggleRecord,
                            },
                        },
                        DeckButton {
                            id: "obs_replay".into(),
                            label: "OBS Клип".into(),
                            icon: "clapperboard".into(),
                            badge: "REPLAY".into(),
                            accent: "#10B981".into(),
                            action: ButtonAction::Obs {
                                action: ObsAction::SaveReplay,
                            },
                        },
                        DeckButton {
                            id: "obs_stream".into(),
                            label: "OBS Стрим".into(),
                            icon: "radio".into(),
                            badge: "LIVE".into(),
                            accent: "#6366F1".into(),
                            action: ButtonAction::Obs {
                                action: ObsAction::ToggleStream,
                            },
                        },
                        DeckButton {
                            id: "open_rec_dir".into(),
                            label: "Папка записей".into(),
                            icon: "folder".into(),
                            badge: "DIR".into(),
                            accent: "#F59E0B".into(),
                            action: ButtonAction::Command {
                                command: "explorer %USERPROFILE%\\Videos\\VeltDeck".into(),
                            },
                        },
                        DeckButton {
                            id: "sfx_tada".into(),
                            label: "Звук Та-да".into(),
                            icon: "bell".into(),
                            badge: "SFX".into(),
                            accent: "#8B5CF6".into(),
                            action: ButtonAction::PlaySound {
                                path: "C:\\Windows\\Media\\tada.wav".into(),
                            },
                        },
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

    fn normalize_all_icons(&mut self) -> bool {
        let mut changed = false;
        for page in &mut self.pages {
            let norm = icons::normalize_icon_key(&page.icon);
            if norm != page.icon {
                page.icon = norm;
                changed = true;
            }
            for btn in &mut page.buttons {
                let norm = icons::normalize_icon_key(&btn.icon);
                if norm != btn.icon {
                    btn.icon = norm;
                    changed = true;
                }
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

    pub fn find_button(&self, id: &str) -> Option<&DeckButton> {
        self.pages
            .iter()
            .flat_map(|p| p.buttons.iter())
            .find(|b| b.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_roundtrips_toml() {
        let cfg = DeckConfig::default();
        let text = toml::to_string_pretty(&cfg).unwrap();
        let parsed: DeckConfig = toml::from_str(&text).unwrap();
        assert_eq!(cfg, parsed);
        assert!(parsed.find_button("sys_mic").is_some());
        assert!(parsed.find_button("discord_mic_toggle").is_some());
        assert!(parsed.find_button("screen_rec").is_some());
    }
}
