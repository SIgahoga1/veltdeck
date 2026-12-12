use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum DeckTheme {
    #[default]
    Obsidian,
    CyberAmber,
    ArcticGlass,
}

impl DeckTheme {
    pub fn label(self) -> &'static str {
        match self {
            Self::Obsidian => "Obsidian",
            Self::CyberAmber => "Cyber Amber",
            Self::ArcticGlass => "Arctic Glass",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Obsidian => "obsidian",
            Self::CyberAmber => "cyber_amber",
            Self::ArcticGlass => "arctic_glass",
        }
    }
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
    #[serde(default = "default_keep_screen_on")]
    pub default_keep_screen_on: bool,
    #[serde(default = "default_haptics")]
    pub haptics_enabled: bool,
    #[serde(default)]
    pub obs: ObsSettings,
    pub pages: Vec<DeckPage>,
}

fn default_keep_screen_on() -> bool {
    true
}

fn default_haptics() -> bool {
    true
}

impl Default for DeckConfig {
    fn default() -> Self {
        Self {
            app_name: "VeltDeck".into(),
            port: 8787,
            theme: DeckTheme::Obsidian,
            preferred_ip: None,
            default_keep_screen_on: true,
            haptics_enabled: true,
            obs: ObsSettings::default(),
            pages: vec![
                DeckPage {
                    id: "main".into(),
                    name: "Главное".into(),
                    icon: "system".into(),
                    columns: 3,
                    buttons: vec![
                        DeckButton {
                            id: "discord".into(),
                            label: "Discord".into(),
                            icon: "discord".into(),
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
                            icon: "youtube".into(),
                            badge: "WEB".into(),
                            accent: "#FF2E4C".into(),
                            action: ButtonAction::OpenUrl {
                                url: "https://www.youtube.com".into(),
                            },
                        },
                        DeckButton {
                            id: "clip_instant".into(),
                            label: "Сделать клип".into(),
                            icon: "clip".into(),
                            badge: "ALT+F10".into(),
                            accent: "#10B981".into(),
                            action: ButtonAction::Hotkey {
                                keys: "Alt+F10".into(),
                            },
                        },
                        DeckButton {
                            id: "record_screen".into(),
                            label: "Запись экрана".into(),
                            icon: "record".into(),
                            badge: "ALT+F9".into(),
                            accent: "#EF4444".into(),
                            action: ButtonAction::Hotkey {
                                keys: "Alt+F9".into(),
                            },
                        },
                        DeckButton {
                            id: "discord_mute".into(),
                            label: "Микрофон".into(),
                            icon: "mic".into(),
                            badge: "MUTE".into(),
                            accent: "#A855F7".into(),
                            action: ButtonAction::Hotkey {
                                keys: "Ctrl+Shift+M".into(),
                            },
                        },
                        DeckButton {
                            id: "screenshot".into(),
                            label: "Скриншот".into(),
                            icon: "screenshot".into(),
                            badge: "WIN+SH+S".into(),
                            accent: "#38BDF8".into(),
                            action: ButtonAction::Hotkey {
                                keys: "Win+Shift+S".into(),
                            },
                        },
                        DeckButton {
                            id: "twitch".into(),
                            label: "Twitch".into(),
                            icon: "twitch".into(),
                            badge: "WEB".into(),
                            accent: "#9146FF".into(),
                            action: ButtonAction::OpenUrl {
                                url: "https://www.twitch.tv".into(),
                            },
                        },
                        DeckButton {
                            id: "telegram".into(),
                            label: "Telegram".into(),
                            icon: "telegram".into(),
                            badge: "WEB".into(),
                            accent: "#229ED9".into(),
                            action: ButtonAction::OpenUrl {
                                url: "https://web.telegram.org".into(),
                            },
                        },
                        DeckButton {
                            id: "taskmgr".into(),
                            label: "Диспетчер".into(),
                            icon: "system".into(),
                            badge: "SYS".into(),
                            accent: "#F59E0B".into(),
                            action: ButtonAction::Hotkey {
                                keys: "Ctrl+Shift+Esc".into(),
                            },
                        },
                    ],
                },
                DeckPage {
                    id: "capture".into(),
                    name: "Запись & OBS".into(),
                    icon: "record".into(),
                    columns: 3,
                    buttons: vec![
                        DeckButton {
                            id: "obs_rec".into(),
                            label: "OBS Запись".into(),
                            icon: "record".into(),
                            badge: "OBS REC".into(),
                            accent: "#EF4444".into(),
                            action: ButtonAction::Obs {
                                action: ObsAction::ToggleRecord,
                            },
                        },
                        DeckButton {
                            id: "obs_replay".into(),
                            label: "OBS Клип".into(),
                            icon: "clip".into(),
                            badge: "REPLAY".into(),
                            accent: "#10B981".into(),
                            action: ButtonAction::Obs {
                                action: ObsAction::SaveReplay,
                            },
                        },
                        DeckButton {
                            id: "obs_stream".into(),
                            label: "OBS Стрим".into(),
                            icon: "twitch".into(),
                            badge: "LIVE".into(),
                            accent: "#8B5CF6".into(),
                            action: ButtonAction::Obs {
                                action: ObsAction::ToggleStream,
                            },
                        },
                        DeckButton {
                            id: "nv_overlay".into(),
                            label: "NVIDIA Overlay".into(),
                            icon: "system".into(),
                            badge: "ALT+Z".into(),
                            accent: "#10B981".into(),
                            action: ButtonAction::Hotkey {
                                keys: "Alt+Z".into(),
                            },
                        },
                        DeckButton {
                            id: "xbox_clip".into(),
                            label: "Game Bar Клип".into(),
                            icon: "screenshot".into(),
                            badge: "WIN+ALT+G".into(),
                            accent: "#38BDF8".into(),
                            action: ButtonAction::Hotkey {
                                keys: "Win+Alt+G".into(),
                            },
                        },
                        DeckButton {
                            id: "open_videos".into(),
                            label: "Папка видео".into(),
                            icon: "folder".into(),
                            badge: "CMD".into(),
                            accent: "#F59E0B".into(),
                            action: ButtonAction::Command {
                                command: "explorer %USERPROFILE%\\Videos".into(),
                            },
                        },
                    ],
                },
                DeckPage {
                    id: "media".into(),
                    name: "Медиа".into(),
                    icon: "media".into(),
                    columns: 3,
                    buttons: vec![
                        DeckButton {
                            id: "media_prev".into(),
                            label: "Назад".into(),
                            icon: "media".into(),
                            badge: "PREV".into(),
                            accent: "#6366F1".into(),
                            action: ButtonAction::Media {
                                command: MediaCommand::PrevTrack,
                            },
                        },
                        DeckButton {
                            id: "media_play".into(),
                            label: "Пауза / Плей".into(),
                            icon: "youtube".into(),
                            badge: "PLAY".into(),
                            accent: "#10B981".into(),
                            action: ButtonAction::Media {
                                command: MediaCommand::PlayPause,
                            },
                        },
                        DeckButton {
                            id: "media_next".into(),
                            label: "Вперёд".into(),
                            icon: "media".into(),
                            badge: "NEXT".into(),
                            accent: "#6366F1".into(),
                            action: ButtonAction::Media {
                                command: MediaCommand::NextTrack,
                            },
                        },
                        DeckButton {
                            id: "vol_down".into(),
                            label: "Тише".into(),
                            icon: "sound".into(),
                            badge: "VOL -".into(),
                            accent: "#38BDF8".into(),
                            action: ButtonAction::Media {
                                command: MediaCommand::VolumeDown,
                            },
                        },
                        DeckButton {
                            id: "vol_mute".into(),
                            label: "Без звука".into(),
                            icon: "mic".into(),
                            badge: "MUTE".into(),
                            accent: "#EF4444".into(),
                            action: ButtonAction::Media {
                                command: MediaCommand::VolumeMute,
                            },
                        },
                        DeckButton {
                            id: "vol_up".into(),
                            label: "Громче".into(),
                            icon: "sound".into(),
                            badge: "VOL +".into(),
                            accent: "#38BDF8".into(),
                            action: ButtonAction::Media {
                                command: MediaCommand::VolumeUp,
                            },
                        },
                    ],
                },
                DeckPage {
                    id: "soundboard".into(),
                    name: "Саундборд".into(),
                    icon: "sound".into(),
                    columns: 3,
                    buttons: vec![
                        DeckButton {
                            id: "sfx_notify".into(),
                            label: "Звук Windows".into(),
                            icon: "sound".into(),
                            badge: "SFX".into(),
                            accent: "#F59E0B".into(),
                            action: ButtonAction::PlaySound {
                                path: "C:\\Windows\\Media\\Windows Notify System Generic.wav".into(),
                            },
                        },
                        DeckButton {
                            id: "sfx_tada".into(),
                            label: "Та-да!".into(),
                            icon: "clip".into(),
                            badge: "SFX".into(),
                            accent: "#EC4899".into(),
                            action: ButtonAction::PlaySound {
                                path: "C:\\Windows\\Media\\tada.wav".into(),
                            },
                        },
                        DeckButton {
                            id: "sfx_chime".into(),
                            label: "Дзынь".into(),
                            icon: "media".into(),
                            badge: "SFX".into(),
                            accent: "#38BDF8".into(),
                            action: ButtonAction::PlaySound {
                                path: "C:\\Windows\\Media\\chimes.wav".into(),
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
            if cfg.migrate_legacy_emoji_icons() {
                let _ = cfg.save(path);
            }
            Ok(cfg)
        } else {
            let cfg = Self::default();
            let _ = cfg.save(path);
            Ok(cfg)
        }
    }

    fn migrate_legacy_emoji_icons(&mut self) -> bool {
        let mut changed = false;
        let map_icon = |s: &str| -> Option<&'static str> {
            match s {
                "💬" => Some("discord"),
                "▶" | "⏯" => Some("youtube"),
                "🎬" | "⚡" | "🎉" => Some("clip"),
                "⏺" | "🔴" | "🎥" => Some("record"),
                "🎙" | "🔇" => Some("mic"),
                "📸" | "🎮" => Some("screenshot"),
                "📺" | "📡" => Some("twitch"),
                "✈" => Some("telegram"),
                "📊" | "🟢" => Some("system"),
                "🎵" | "⏮" | "⏭" | "✨" => Some("media"),
                "🔊" | "🔉" | "🔔" => Some("sound"),
                "📁" | "🎛" => Some("folder"),
                _ => None,
            }
        };
        for page in &mut self.pages {
            if let Some(new_ic) = map_icon(&page.icon) {
                page.icon = new_ic.to_string();
                changed = true;
            }
            for btn in &mut page.buttons {
                if let Some(new_ic) = map_icon(&btn.icon) {
                    btn.icon = new_ic.to_string();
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
        assert!(parsed.find_button("discord").is_some());
        assert!(parsed.find_button("sfx_tada").is_some());
        assert_eq!(parsed.theme, DeckTheme::Obsidian);
    }
}
