mod analyzer;
mod deck_view;
mod inspector;
mod palette;
mod presets_view;
mod settings_view;

use crate::config::{
    AudioTarget, ButtonAction, DeckButton, DeckConfig, DeckPage, DeckTheme, FolderStyle,
    MediaCommand, ObsAction, SimpleAction, VolumeOp,
};
use crate::discovery;
use crate::presets::{self, PresetItem};
use crate::server::AppHub;
use crate::tray;
use crate::usb_bridge;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{Theme, ThemeMode, TitleBar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, StatefulInteractiveElement as _, Styled as _, Window, div, px, rgb,
};
use palette::{CalmPalette, palette_for, svg_icon};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MainView {
    Deck,
    Analyzer,
    Presets,
    Settings,
}

#[derive(Clone)]
pub struct DragButtonPayload {
    pub from_idx: usize,
    pub label: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DraftActionKind {
    LaunchApp,
    OpenUrl,
    Hotkey,
    Media,
    Command,
    Obs,
    PlaySound,
    ScreenRecord,
    ReplaySave,
    ReplayToggle,
    SystemMicMute,
    SystemSpeakerMute,
    AppVolume,
    AudioScene,
    SwitchAudioDevice,
    Toggle,
    Folder,
    MultiAction,
    GameMode,
    ShutdownTimer,
    OpenTouchpad,
}

impl DraftActionKind {
    pub const ALL: &[Self] = &[
        Self::LaunchApp,
        Self::OpenUrl,
        Self::Hotkey,
        Self::Media,
        Self::Command,
        Self::AppVolume,
        Self::AudioScene,
        Self::SwitchAudioDevice,
        Self::ReplaySave,
        Self::ReplayToggle,
        Self::ScreenRecord,
        Self::SystemMicMute,
        Self::SystemSpeakerMute,
        Self::Toggle,
        Self::Folder,
        Self::MultiAction,
        Self::GameMode,
        Self::ShutdownTimer,
        Self::OpenTouchpad,
        Self::Obs,
        Self::PlaySound,
    ];

    pub fn from_action(action: &ButtonAction) -> Self {
        match action {
            ButtonAction::LaunchApp { .. } => Self::LaunchApp,
            ButtonAction::OpenUrl { .. } => Self::OpenUrl,
            ButtonAction::Hotkey { .. } => Self::Hotkey,
            ButtonAction::Media { .. } => Self::Media,
            ButtonAction::Command { .. } => Self::Command,
            ButtonAction::Obs { .. } => Self::Obs,
            ButtonAction::PlaySound { .. } => Self::PlaySound,
            ButtonAction::ScreenRecord => Self::ScreenRecord,
            ButtonAction::ReplaySave { .. } => Self::ReplaySave,
            ButtonAction::ReplayToggle => Self::ReplayToggle,
            ButtonAction::SystemMicMute => Self::SystemMicMute,
            ButtonAction::SystemSpeakerMute => Self::SystemSpeakerMute,
            ButtonAction::AppVolume { .. } => Self::AppVolume,
            ButtonAction::AudioScene { .. } => Self::AudioScene,
            ButtonAction::SwitchAudioDevice { .. } => Self::SwitchAudioDevice,
            ButtonAction::Toggle { .. } => Self::Toggle,
            ButtonAction::Folder { .. } => Self::Folder,
            ButtonAction::MultiAction { .. } => Self::MultiAction,
            ButtonAction::GameMode { .. } => Self::GameMode,
            ButtonAction::ShutdownTimer { .. } => Self::ShutdownTimer,
            ButtonAction::OpenTouchpad => Self::OpenTouchpad,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::LaunchApp => "APP",
            Self::OpenUrl => "WEB",
            Self::Hotkey => "KEY",
            Self::Media => "MEDIA",
            Self::Command => "CMD",
            Self::Obs => "OBS",
            Self::PlaySound => "SFX",
            Self::ScreenRecord => "REC",
            Self::ReplaySave => "CLIP",
            Self::ReplayToggle => "REPLAY",
            Self::SystemMicMute => "MIC",
            Self::SystemSpeakerMute => "VOL",
            Self::AppVolume => "APP VOL",
            Self::AudioScene => "SCENE",
            Self::SwitchAudioDevice => "OUT",
            Self::Toggle => "TOGGLE",
            Self::Folder => "FOLDER",
            Self::MultiAction => "PACK",
            Self::GameMode => "GAME",
            Self::ShutdownTimer => "TIMER",
            Self::OpenTouchpad => "PAD",
        }
    }

    pub fn needs_target_input(self) -> bool {
        !matches!(
            self,
            Self::ScreenRecord
                | Self::ReplayToggle
                | Self::SystemMicMute
                | Self::SystemSpeakerMute
                | Self::Toggle
                | Self::Folder
                | Self::OpenTouchpad
        )
    }

    pub fn target_hint(self) -> &'static str {
        match self {
            Self::LaunchApp => "Путь к .exe (или discord / gravecord)",
            Self::OpenUrl => "URL сайта (https://...)",
            Self::Hotkey => "Комбинация клавиш (Ctrl+Shift+M)",
            Self::Media => "play | next | prev | vol_up | vol_down | mute",
            Self::Command => "Команда Windows cmd /C",
            Self::Obs => "record | replay | stream | scene:Имя",
            Self::PlaySound => "Путь к .wav / .mp3 файлу",
            Self::ReplaySave => "Секунды (пусто = весь буфер, напр. 30)",
            Self::AppVolume => "процесс:операция (yamusic-rs:+8 | -8 | mute | active:mute)",
            Self::AudioScene => "ID сцены (scene_call | scene_game | scene_music)",
            Self::SwitchAudioDevice => "Часть имени устройства (пусто = перекл. по кругу)",
            Self::MultiAction => "Команды/пути через ';' (по порядку)",
            Self::GameMode => "Процесс музыки для приглушения (yamusic-rs)",
            Self::ShutdownTimer => "Минут до выключения ПК (напр. 30)",
            _ => "Параметр",
        }
    }
}

pub struct VeltDeckStudio {
    pub hub: Arc<AppHub>,
    pub active_view: MainView,
    pub selected_page: usize,
    pub folder_stack: Vec<String>,
    pub selected_button_idx: Option<usize>,
    pub inspector_open: bool,

    // Draft button editor state
    pub draft_kind: DraftActionKind,
    pub draft_icon: String,
    pub draft_accent: String,
    pub draft_span_cols: u8,
    pub draft_span_rows: u8,
    pub draft_folder_style: FolderStyle,
    pub draft_folder_auto_close: bool,
    pub in_label: Entity<InputState>,
    pub in_badge: Entity<InputState>,
    pub in_target: Entity<InputState>,
    pub in_toggle_on_label: Entity<InputState>,
    pub in_toggle_on_keys: Entity<InputState>,
    pub in_toggle_off_label: Entity<InputState>,
    pub in_toggle_off_keys: Entity<InputState>,
    pub in_swipe_proc: Entity<InputState>,
    pub in_long_press: Entity<InputState>,

    // Presets & Analyzer
    pub preset_category: String,
    pub in_preset_search: Entity<InputState>,
    pub selected_discovery_families: HashSet<String>,

    // Settings inputs
    pub in_rec_dir: Entity<InputState>,
    pub in_ping_host: Entity<InputState>,
    pub in_obs_host: Entity<InputState>,
    pub in_obs_pass: Entity<InputState>,
    pub last_revision: usize,
}

impl VeltDeckStudio {
    pub fn new(hub: Arc<AppHub>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let cfg = hub.snapshot_config();
        let make_input = |placeholder: &'static str, initial: String, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut st = InputState::new(window, cx).placeholder(placeholder);
                if !initial.is_empty() {
                    st.set_value(initial, window, cx);
                }
                st
            })
        };

        let in_label = make_input("Название", String::new(), window, cx);
        let in_badge = make_input("Бейдж", String::new(), window, cx);
        let in_target = make_input("Параметр действия", String::new(), window, cx);
        let in_toggle_on_label = make_input("Текст ВКЛ", "Выкл".into(), window, cx);
        let in_toggle_on_keys = make_input("Хоткей ВКЛ", "Ctrl+Shift+M".into(), window, cx);
        let in_toggle_off_label = make_input("Текст ВЫКЛ", "Вкл".into(), window, cx);
        let in_toggle_off_keys = make_input("Хоткей ВЫКЛ", "Ctrl+Shift+M".into(), window, cx);
        let in_swipe_proc = make_input("yamusic-rs", String::new(), window, cx);
        let in_long_press = make_input("Ctrl+Shift+M или URL", String::new(), window, cx);
        let in_preset_search = make_input("Поиск пресетов...", String::new(), window, cx);

        let in_rec_dir = make_input("Папка видео (Videos\\VeltDeck)", cfg.recorder.output_dir.clone(), window, cx);
        let in_ping_host = make_input("Ping хост (1.1.1.1)", cfg.ping_host.clone(), window, cx);
        let in_obs_host = make_input("OBS хост (127.0.0.1)", cfg.obs.host.clone(), window, cx);
        let in_obs_pass = make_input("OBS пароль", cfg.obs.password.clone(), window, cx);

        let initial_rev = hub.revision();
        let hub_poll = hub.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(320))
                    .await;
                let rev = hub_poll.revision();
                let updated = this.update(cx, |studio, cx| {
                    if studio.last_revision != rev {
                        studio.last_revision = rev;
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();

        Self {
            hub,
            active_view: MainView::Deck,
            selected_page: 0,
            folder_stack: vec![],
            selected_button_idx: None,
            inspector_open: false,
            draft_kind: DraftActionKind::LaunchApp,
            draft_icon: "zap".into(),
            draft_accent: "#6366F1".into(),
            draft_span_cols: 1,
            draft_span_rows: 1,
            draft_folder_style: FolderStyle::Nested,
            draft_folder_auto_close: false,
            in_label,
            in_badge,
            in_target,
            in_toggle_on_label,
            in_toggle_on_keys,
            in_toggle_off_label,
            in_toggle_off_keys,
            in_swipe_proc,
            in_long_press,
            preset_category: "Все".into(),
            in_preset_search,
            selected_discovery_families: HashSet::new(),
            in_rec_dir,
            in_ping_host,
            in_obs_host,
            in_obs_pass,
            last_revision: initial_rev,
        }
    }

    fn mutate_active_buttons_mut<F>(&self, cfg: &mut DeckConfig, f: F)
    where
        F: FnOnce(&mut Vec<DeckButton>, &mut usize),
    {
        let Some(page) = cfg.pages.get_mut(self.selected_page) else {
            return;
        };
        if self.folder_stack.is_empty() {
            f(&mut page.buttons, &mut page.columns);
            return;
        }
        let mut cur_buttons = &mut page.buttons;
        let mut cur_cols = &mut page.columns;
        for fid in &self.folder_stack {
            let Some(pos) = cur_buttons.iter().position(|b| &b.id == fid) else {
                return;
            };
            if let ButtonAction::Folder {
                buttons, columns, ..
            } = &mut cur_buttons[pos].action
            {
                cur_buttons = buttons;
                cur_cols = columns;
            } else {
                return;
            }
        }
        f(cur_buttons, cur_cols);
    }

    pub fn select_button_for_edit(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let cfg = self.hub.snapshot_config();
        let (_, _, slice) = self.active_buttons_slice(&cfg);
        let Some(btn) = slice.get(idx).cloned() else {
            return;
        };
        self.selected_button_idx = Some(idx);
        self.inspector_open = true;
        self.draft_kind = DraftActionKind::from_action(&btn.action);
        self.draft_icon = btn.icon.clone();
        self.draft_accent = btn.accent.clone();
        self.draft_span_cols = btn.span_cols.clamp(1, 2);
        self.draft_span_rows = btn.span_rows.clamp(1, 2);

        self.in_label.update(cx, |s, cx| s.set_value(btn.label.clone(), window, cx));
        self.in_badge.update(cx, |s, cx| s.set_value(btn.badge.clone(), window, cx));
        self.in_swipe_proc.update(cx, |s, cx| {
            s.set_value(btn.swipe_audio_process.clone().unwrap_or_default(), window, cx)
        });

        let lp_str = match &btn.long_press {
            Some(SimpleAction::Hotkey { keys }) => keys.clone(),
            Some(SimpleAction::OpenUrl { url }) => url.clone(),
            Some(SimpleAction::LaunchApp { path, .. }) => path.clone(),
            Some(SimpleAction::ReplayToggle) => "replay_toggle".into(),
            _ => String::new(),
        };
        self.in_long_press.update(cx, |s, cx| s.set_value(lp_str, window, cx));

        let target_str = match &btn.action {
            ButtonAction::LaunchApp { path, .. } => path.clone(),
            ButtonAction::OpenUrl { url } => url.clone(),
            ButtonAction::Hotkey { keys } => keys.clone(),
            ButtonAction::Media { command } => match command {
                MediaCommand::PlayPause => "play",
                MediaCommand::NextTrack => "next",
                MediaCommand::PrevTrack => "prev",
                MediaCommand::VolumeUp => "vol_up",
                MediaCommand::VolumeDown => "vol_down",
                MediaCommand::VolumeMute => "mute",
            }
            .into(),
            ButtonAction::Command { command } => command.clone(),
            ButtonAction::Obs { action } => match action {
                ObsAction::ToggleRecord => "record".into(),
                ObsAction::SaveReplay => "replay".into(),
                ObsAction::ToggleStream => "stream".into(),
                ObsAction::SwitchScene { scene } => format!("scene:{scene}"),
            },
            ButtonAction::PlaySound { path } => path.clone(),
            ButtonAction::ReplaySave { duration_sec } => {
                duration_sec.map(|d| d.to_string()).unwrap_or_default()
            }
            ButtonAction::AppVolume { target, op } => {
                let t = match target {
                    AudioTarget::Process { name } => name.clone(),
                    AudioTarget::ActiveWindow => "active".into(),
                    AudioTarget::Master => "master".into(),
                    AudioTarget::Mic => "mic".into(),
                };
                let o = match op {
                    VolumeOp::Delta { delta } => format!("{delta:+}"),
                    VolumeOp::Set { level } => format!("={level}"),
                    VolumeOp::ToggleMute => "mute".into(),
                };
                format!("{t}:{o}")
            }
            ButtonAction::AudioScene { scene_id } => scene_id.clone(),
            ButtonAction::SwitchAudioDevice { device_name } => {
                device_name.clone().unwrap_or_default()
            }
            ButtonAction::MultiAction { steps } => steps
                .iter()
                .filter_map(|st| match &st.action {
                    SimpleAction::LaunchApp { path, .. } => Some(path.clone()),
                    SimpleAction::Command { command } => Some(command.clone()),
                    SimpleAction::OpenUrl { url } => Some(url.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("; "),
            ButtonAction::GameMode { music_process, .. } => music_process.clone(),
            ButtonAction::ShutdownTimer { minutes } => minutes.to_string(),
            ButtonAction::Folder {
                style, auto_close, ..
            } => {
                self.draft_folder_style = *style;
                self.draft_folder_auto_close = *auto_close;
                String::new()
            }
            ButtonAction::Toggle {
                on_label,
                on_action,
                off_label,
                off_action,
                ..
            } => {
                self.in_toggle_on_label.update(cx, |s, cx| s.set_value(on_label.clone(), window, cx));
                self.in_toggle_off_label.update(cx, |s, cx| s.set_value(off_label.clone(), window, cx));
                let on_k = match on_action {
                    SimpleAction::Hotkey { keys } => keys.clone(),
                    _ => "Ctrl+Shift+M".into(),
                };
                let off_k = match off_action {
                    SimpleAction::Hotkey { keys } => keys.clone(),
                    _ => "Ctrl+Shift+M".into(),
                };
                self.in_toggle_on_keys.update(cx, |s, cx| s.set_value(on_k, window, cx));
                self.in_toggle_off_keys.update(cx, |s, cx| s.set_value(off_k, window, cx));
                String::new()
            }
            _ => String::new(),
        };
        self.in_target.update(cx, |s, cx| s.set_value(target_str, window, cx));
        cx.notify();
    }

    pub fn save_selected_button(&mut self, cx: &mut Context<Self>) {
        let Some(idx) = self.selected_button_idx else {
            return;
        };
        let label = self.in_label.read(cx).value().trim().to_string();
        let badge = self.in_badge.read(cx).value().trim().to_string();
        let target = self.in_target.read(cx).value().trim().to_string();
        let swipe_proc = self.in_swipe_proc.read(cx).value().trim().to_string();
        let lp_raw = self.in_long_press.read(cx).value().trim().to_string();

        let on_lbl = self.in_toggle_on_label.read(cx).value().trim().to_string();
        let on_k = self.in_toggle_on_keys.read(cx).value().trim().to_string();
        let off_lbl = self.in_toggle_off_label.read(cx).value().trim().to_string();
        let off_k = self.in_toggle_off_keys.read(cx).value().trim().to_string();

        let mut cfg = self.hub.snapshot_config();
        let kind = self.draft_kind;
        let icon = self.draft_icon.clone();
        let accent = self.draft_accent.clone();
        let sc = self.draft_span_cols;
        let sr = self.draft_span_rows;
        let fstyle = self.draft_folder_style;
        let fauto = self.draft_folder_auto_close;

        self.mutate_active_buttons_mut(&mut cfg, |buttons, _| {
            let Some(btn) = buttons.get_mut(idx) else {
                return;
            };
            let existing_sub = if let ButtonAction::Folder { buttons: sub, .. } = &btn.action {
                sub.clone()
            } else {
                vec![]
            };

            btn.label = if label.is_empty() { "Кнопка".into() } else { label };
            btn.badge = if badge.is_empty() {
                kind.label().into()
            } else {
                badge
            };
            btn.icon = icon;
            btn.accent = accent;
            btn.span_cols = sc;
            btn.span_rows = sr;
            btn.swipe_audio_process = if swipe_proc.is_empty() {
                None
            } else {
                Some(swipe_proc)
            };
            btn.long_press = if lp_raw.is_empty() {
                None
            } else if lp_raw.eq_ignore_ascii_case("replay_toggle") {
                Some(SimpleAction::ReplayToggle)
            } else if lp_raw.starts_with("http://") || lp_raw.starts_with("https://") {
                Some(SimpleAction::OpenUrl { url: lp_raw })
            } else if lp_raw.contains('\\') || lp_raw.ends_with(".exe") {
                Some(SimpleAction::LaunchApp {
                    path: lp_raw,
                    args: vec![],
                    focus_if_running: true,
                })
            } else {
                Some(SimpleAction::Hotkey { keys: lp_raw })
            };

            btn.action = match kind {
                DraftActionKind::LaunchApp => ButtonAction::LaunchApp {
                    path: target,
                    args: vec![],
                    focus_if_running: true,
                },
                DraftActionKind::OpenUrl => ButtonAction::OpenUrl { url: target },
                DraftActionKind::Hotkey => ButtonAction::Hotkey { keys: target },
                DraftActionKind::Media => ButtonAction::Media {
                    command: match target.to_ascii_lowercase().as_str() {
                        "next" => MediaCommand::NextTrack,
                        "prev" => MediaCommand::PrevTrack,
                        "vol_up" | "+" => MediaCommand::VolumeUp,
                        "vol_down" | "-" => MediaCommand::VolumeDown,
                        "mute" => MediaCommand::VolumeMute,
                        _ => MediaCommand::PlayPause,
                    },
                },
                DraftActionKind::Command => ButtonAction::Command { command: target },
                DraftActionKind::Obs => ButtonAction::Obs {
                    action: if let Some(s) = target.strip_prefix("scene:") {
                        ObsAction::SwitchScene {
                            scene: s.trim().to_string(),
                        }
                    } else if target.eq_ignore_ascii_case("replay") {
                        ObsAction::SaveReplay
                    } else if target.eq_ignore_ascii_case("stream") {
                        ObsAction::ToggleStream
                    } else {
                        ObsAction::ToggleRecord
                    },
                },
                DraftActionKind::PlaySound => ButtonAction::PlaySound { path: target },
                DraftActionKind::ScreenRecord => ButtonAction::ScreenRecord,
                DraftActionKind::ReplaySave => ButtonAction::ReplaySave {
                    duration_sec: target.parse::<u32>().ok(),
                },
                DraftActionKind::ReplayToggle => ButtonAction::ReplayToggle,
                DraftActionKind::SystemMicMute => ButtonAction::SystemMicMute,
                DraftActionKind::SystemSpeakerMute => ButtonAction::SystemSpeakerMute,
                DraftActionKind::AppVolume => parse_app_volume_spec(&target),
                DraftActionKind::AudioScene => ButtonAction::AudioScene {
                    scene_id: if target.is_empty() {
                        "scene_call".into()
                    } else {
                        target
                    },
                },
                DraftActionKind::SwitchAudioDevice => ButtonAction::SwitchAudioDevice {
                    device_name: if target.is_empty() {
                        None
                    } else {
                        Some(target)
                    },
                },
                DraftActionKind::Toggle => ButtonAction::Toggle {
                    on_label: if on_lbl.is_empty() { "ВКЛ".into() } else { on_lbl },
                    on_icon: "mic-off".into(),
                    on_accent: "#EF4444".into(),
                    on_action: SimpleAction::Hotkey {
                        keys: if on_k.is_empty() { "Ctrl+Shift+M".into() } else { on_k },
                    },
                    off_label: if off_lbl.is_empty() { "ВЫКЛ".into() } else { off_lbl },
                    off_icon: "mic".into(),
                    off_accent: "#6366F1".into(),
                    off_action: SimpleAction::Hotkey {
                        keys: if off_k.is_empty() { "Ctrl+Shift+M".into() } else { off_k },
                    },
                },
                DraftActionKind::Folder => ButtonAction::Folder {
                    style: fstyle,
                    auto_close: fauto,
                    columns: 3,
                    buttons: existing_sub,
                },
                DraftActionKind::MultiAction => {
                    let steps = target
                        .split(';')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|part| crate::config::ActionStep {
                            action: if part.starts_with("http://") || part.starts_with("https://") {
                                SimpleAction::OpenUrl { url: part.into() }
                            } else {
                                SimpleAction::LaunchApp {
                                    path: part.into(),
                                    args: vec![],
                                    focus_if_running: true,
                                }
                            },
                            delay_ms: 200,
                        })
                        .collect();
                    ButtonAction::MultiAction { steps }
                }
                DraftActionKind::GameMode => ButtonAction::GameMode {
                    music_process: if target.is_empty() {
                        "yamusic-rs".into()
                    } else {
                        target
                    },
                    music_level: 20,
                    enable_replay: true,
                    high_perf_power: true,
                },
                DraftActionKind::ShutdownTimer => ButtonAction::ShutdownTimer {
                    minutes: target.parse::<u32>().unwrap_or(30).max(1),
                },
                DraftActionKind::OpenTouchpad => ButtonAction::OpenTouchpad,
            };
        });

        self.hub.update_config(cfg);
        self.hub
            .push_log("UI", "Кнопка сохранена", true, "Обновлено на ПК и Android".into());
        cx.notify();
    }

    pub fn reorder_button(&mut self, from_idx: usize, to_idx: usize, cx: &mut Context<Self>) {
        if from_idx == to_idx {
            return;
        }
        let mut cfg = self.hub.snapshot_config();
        self.mutate_active_buttons_mut(&mut cfg, |buttons, _| {
            if from_idx < buttons.len() && to_idx < buttons.len() {
                let item = buttons.remove(from_idx);
                buttons.insert(to_idx, item);
            }
        });
        if self.selected_button_idx == Some(from_idx) {
            self.selected_button_idx = Some(to_idx);
        }
        self.hub.update_config(cfg);
        cx.notify();
    }

    pub fn add_new_button(
        &mut self,
        action: ButtonAction,
        label: &str,
        icon: &str,
        badge: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = format!("btn_{}", chrono::Local::now().timestamp_millis() % 1_000_000);
        let btn = DeckButton::simple(id, label, icon, badge, "#6366F1", action);
        let mut cfg = self.hub.snapshot_config();
        let mut new_idx = 0;
        self.mutate_active_buttons_mut(&mut cfg, |buttons, _| {
            buttons.push(btn);
            new_idx = buttons.len().saturating_sub(1);
        });
        self.hub.update_config(cfg);
        self.select_button_for_edit(new_idx, window, cx);
    }

    pub fn add_blank_toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.add_new_button(
            ButtonAction::Toggle {
                on_label: "Выключено".into(),
                on_icon: "mic-off".into(),
                on_accent: "#EF4444".into(),
                on_action: SimpleAction::Hotkey {
                    keys: "Ctrl+Shift+M".into(),
                },
                off_label: "Включено".into(),
                off_icon: "mic".into(),
                off_accent: "#6366F1".into(),
                off_action: SimpleAction::Hotkey {
                    keys: "Ctrl+Shift+M".into(),
                },
            },
            "Переключатель",
            "mic",
            "TOGGLE",
            window,
            cx,
        );
    }

    pub fn delete_selected_button(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(idx) = self.selected_button_idx else {
            return;
        };
        let mut cfg = self.hub.snapshot_config();
        self.mutate_active_buttons_mut(&mut cfg, |buttons, _| {
            if idx < buttons.len() {
                buttons.remove(idx);
            }
        });
        self.selected_button_idx = None;
        self.inspector_open = false;
        self.hub.update_config(cfg);
        cx.notify();
    }

    pub fn add_preset_to_active_page(
        &mut self,
        item: &PresetItem,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut btn = item.to_button();
        // Auto-substitute discovered forks (e.g. Discord -> Gravecord)!
        if let Some(report) = self.hub.snapshot_discovery() {
            if let ButtonAction::LaunchApp { path, .. } = &btn.action {
                if let Some(fork) = discovery::resolve_fork_for_preset(&report, path) {
                    btn.label = fork.display_name.clone();
                    btn.exe_icon_key = fork.exe_icon_key.clone();
                    btn.action = ButtonAction::LaunchApp {
                        path: fork.exe_path.clone(),
                        args: fork.args.clone(),
                        focus_if_running: true,
                    };
                }
            }
        }
        let mut cfg = self.hub.snapshot_config();
        self.mutate_active_buttons_mut(&mut cfg, |buttons, _| {
            buttons.push(btn);
        });
        self.hub.update_config(cfg);
        self.hub
            .push_log("PRESET", item.title, true, "Добавлено на активную страницу".into());
        self.active_view = MainView::Deck;
        cx.notify();
    }

    pub fn add_template_page(
        &mut self,
        name: &str,
        icon: &str,
        ids: &[&str],
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = presets::build_page_from_template(name, icon, ids);
        let mut cfg = self.hub.snapshot_config();
        cfg.pages.push(page);
        self.selected_page = cfg.pages.len().saturating_sub(1);
        self.folder_stack.clear();
        self.inspector_open = false;
        self.hub.update_config(cfg);
        self.active_view = MainView::Deck;
        cx.notify();
    }

    pub fn add_new_page(&mut self, cx: &mut Context<Self>) {
        let mut cfg = self.hub.snapshot_config();
        let n = cfg.pages.len() + 1;
        cfg.pages.push(DeckPage {
            id: format!("page_{n}_{}", chrono::Local::now().timestamp_millis() % 10000),
            name: format!("Страница {n}"),
            icon: "layout-grid".into(),
            columns: 3,
            buttons: vec![],
        });
        self.selected_page = cfg.pages.len() - 1;
        self.folder_stack.clear();
        self.inspector_open = false;
        self.hub.update_config(cfg);
        cx.notify();
    }

    pub fn set_current_columns(&mut self, cols: usize, cx: &mut Context<Self>) {
        let mut cfg = self.hub.snapshot_config();
        self.mutate_active_buttons_mut(&mut cfg, |_, c| {
            *c = cols.clamp(2, 4);
        });
        self.hub.update_config(cfg);
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: DeckTheme, cx: &mut Context<Self>) {
        let mode = match theme {
            DeckTheme::Dark => ThemeMode::Dark,
            DeckTheme::Light => ThemeMode::Light,
        };
        Theme::change(mode, None, cx);
        let mut cfg = self.hub.snapshot_config();
        cfg.theme = theme;
        self.hub.update_config(cfg);
        cx.notify();
    }

    pub fn set_preferred_ip(&mut self, ip: String, cx: &mut Context<Self>) {
        let mut cfg = self.hub.snapshot_config();
        cfg.preferred_ip = Some(ip);
        self.hub.update_config(cfg);
        let hub = self.hub.clone();
        std::thread::spawn(move || {
            hub.refresh_connection(false);
        });
        cx.notify();
    }

    pub fn save_app_settings(&mut self, cx: &mut Context<Self>) {
        let mut cfg = self.hub.snapshot_config();
        cfg.recorder.output_dir = self.in_rec_dir.read(cx).value().trim().to_string();
        cfg.replay.output_dir = cfg.recorder.output_dir.clone();
        let ping = self.in_ping_host.read(cx).value().trim().to_string();
        if !ping.is_empty() {
            cfg.ping_host = ping;
        }
        let host = self.in_obs_host.read(cx).value().trim().to_string();
        if !host.is_empty() {
            cfg.obs.host = host;
        }
        cfg.obs.password = self.in_obs_pass.read(cx).value().trim().to_string();
        self.hub.update_config(cfg);
        self.hub
            .push_log("SYS", "Настройки сохранены", true, "Применено".into());
        cx.notify();
    }

    pub fn trigger_usb_bridge(&mut self, open_on_phone: bool, cx: &mut Context<Self>) {
        let hub = self.hub.clone();
        std::thread::spawn(move || {
            let port = hub.snapshot_config().port;
            if open_on_phone {
                match usb_bridge::open_deck_on_android_usb(port) {
                    Ok(m) => hub.push_log("USB", "Android по USB", true, m),
                    Err(e) => hub.push_log("USB", "USB-мост", false, e.to_string()),
                }
            }
            hub.refresh_connection(true);
        });
        cx.notify();
    }

    pub fn test_trigger(&mut self, button_id: String, _cx: &mut Context<Self>) {
        let hub = self.hub.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            if let Ok(rt) = rt {
                rt.block_on(async {
                    let _ = hub.trigger_button(&button_id, &[], false, "PC").await;
                });
            }
        });
    }

    pub fn run_smart_scan(&mut self, cx: &mut Context<Self>) {
        let hub = self.hub.clone();
        std::thread::spawn(move || {
            let _ = hub.run_pc_discovery();
        });
        cx.notify();
    }

    pub fn toggle_discovery_family(&mut self, family: &str, cx: &mut Context<Self>) {
        if self.selected_discovery_families.is_empty() {
            if let Some(report) = self.hub.snapshot_discovery() {
                for a in &report.apps {
                    self.selected_discovery_families.insert(a.family.clone());
                }
            }
        }
        if self.selected_discovery_families.contains(family) {
            self.selected_discovery_families.remove(family);
        } else {
            self.selected_discovery_families.insert(family.to_string());
        }
        cx.notify();
    }

    pub fn apply_smart_build(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(report) = self.hub.snapshot_discovery() else {
            return;
        };
        // Backup current deck.toml before applying smart layout
        let bak = self.hub.config_path.with_extension("toml.bak");
        let _ = std::fs::copy(&self.hub.config_path, bak);

        let cur = self.hub.snapshot_config();
        let next = discovery::build_smart_config_from_report(
            &cur,
            &report,
            &self.selected_discovery_families,
        );
        self.selected_page = 0;
        self.folder_stack.clear();
        self.inspector_open = false;
        self.hub.update_config(next);
        self.hub.push_log(
            "SCAN",
            "Умный пульт собран",
            true,
            "Старый конфиг сохранён в deck.toml.bak".into(),
        );
        self.active_view = MainView::Deck;
        cx.notify();
    }

    pub fn promote_button_to_main(&mut self, button_id: &str, cx: &mut Context<Self>) {
        let mut cfg = self.hub.snapshot_config();
        if cfg.pages.len() < 2 {
            return;
        }
        let mut extracted = None;
        for page in cfg.pages.iter_mut().skip(1) {
            if let Some(pos) = page.buttons.iter().position(|b| b.id == button_id) {
                extracted = Some(page.buttons.remove(pos));
                break;
            }
        }
        if let Some(btn) = extracted {
            let lbl = btn.label.clone();
            cfg.pages[0].buttons.insert(0, btn);
            self.hub.update_config(cfg);
            self.hub.push_log("OPT", &lbl, true, "Поднято на 1-й экран".into());
            cx.notify();
        }
    }

    fn render_titlebar(&self, cfg: &DeckConfig, pal: CalmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let clients = self
            .hub
            .connected_clients
            .load(std::sync::atomic::Ordering::Relaxed);
        let next_theme = match cfg.theme {
            DeckTheme::Dark => DeckTheme::Light,
            DeckTheme::Light => DeckTheme::Dark,
        };

        TitleBar::new().child(
            div()
                .flex_1()
                .h_full()
                .px_3()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .size(px(20.0))
                                .rounded(px(6.0))
                                .bg(rgb(pal.accent))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .font_bold()
                                .text_color(rgb(0xFFFFFF))
                                .child("V"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(rgb(pal.text_primary))
                                .child("VeltDeck v2.0"),
                        )
                        .child(
                            div()
                                .px_2()
                                .py(px(1.0))
                                .rounded(px(99.0))
                                .bg(rgb(pal.bg_surface))
                                .border_1()
                                .border_color(rgb(pal.border))
                                .text_xs()
                                .text_color(rgb(if clients > 0 {
                                    pal.success
                                } else {
                                    pal.text_muted
                                }))
                                .child(if clients > 0 {
                                    format!("● Подключено: {clients}")
                                } else {
                                    "○ Ожидание телефона".into()
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .id("tb-theme")
                                .cursor_pointer()
                                .px_2()
                                .py(px(3.0))
                                .rounded(px(6.0))
                                .bg(rgb(pal.bg_surface))
                                .hover(|s| s.bg(rgb(pal.bg_surface_hover)))
                                .flex()
                                .items_center()
                                .gap_1()
                                .text_xs()
                                .text_color(rgb(pal.text_secondary))
                                .child(svg_icon(
                                    if cfg.theme == DeckTheme::Dark { "sun" } else { "moon" },
                                    12.0,
                                    pal.text_secondary,
                                ))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_theme(next_theme, cx);
                                })),
                        )
                        .child(
                            div()
                                .id("tb-tray")
                                .cursor_pointer()
                                .px_2p5()
                                .py(px(3.0))
                                .rounded(px(6.0))
                                .bg(rgb(pal.bg_surface))
                                .hover(|s| s.bg(rgb(pal.bg_surface_hover)))
                                .text_xs()
                                .text_color(rgb(pal.text_secondary))
                                .child("В трей")
                                .on_click(|_, _, _| {
                                    tray::hide_main_window();
                                }),
                        ),
                ),
        )
    }

    fn render_sidebar(&self, cfg: &DeckConfig, pal: CalmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let pending_count = self.hub.snapshot_pending_pairings().len();

        div()
            .w(px(196.0))
            .h_full()
            .bg(rgb(pal.bg_sidebar))
            .border_r_1()
            .border_color(rgb(pal.border))
            .p_3()
            .flex()
            .flex_col()
            .gap_3()
            // Primary navigation
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(self.nav_pill("nav-deck", "Пульт", "layout-grid", MainView::Deck, None, pal, cx))
                    .child(self.nav_pill("nav-analyzer", "Мастер ПК", "sparkles", MainView::Analyzer, None, pal, cx))
                    .child(self.nav_pill("nav-presets", "Пресеты (69)", "zap", MainView::Presets, None, pal, cx))
                    .child(self.nav_pill(
                        "nav-settings",
                        "Настройки и QR",
                        "settings",
                        MainView::Settings,
                        if pending_count > 0 { Some(pending_count) } else { None },
                        pal,
                        cx,
                    )),
            )
            // Pages section
            .child(
                div()
                    .pt_2()
                    .border_t_1()
                    .border_color(rgb(pal.border_subtle))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(rgb(pal.text_muted))
                            .child("СТРАНИЦЫ"),
                    )
                    .child(
                        div()
                            .id("add-page-btn")
                            .cursor_pointer()
                            .size(px(22.0))
                            .rounded(px(6.0))
                            .bg(rgb(pal.bg_surface))
                            .hover(|s| s.bg(rgb(pal.bg_surface_hover)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(svg_icon("plus", 12.0, pal.text_primary))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.add_new_page(cx);
                            })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(cfg.pages.iter().enumerate().map(|(i, page)| {
                        let active = self.active_view == MainView::Deck && self.selected_page == i;
                        div()
                            .id(("pg", i))
                            .cursor_pointer()
                            .px_2p5()
                            .py_1p5()
                            .rounded(px(8.0))
                            .bg(rgb(if active { pal.accent_soft } else { pal.bg_sidebar }))
                            .hover(|s| s.bg(rgb(pal.bg_surface_hover)))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(svg_icon(
                                        &page.icon,
                                        14.0,
                                        if active { pal.accent } else { pal.text_secondary },
                                    ))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(rgb(if active {
                                                pal.text_primary
                                            } else {
                                                pal.text_secondary
                                            }))
                                            .child(page.name.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.text_muted))
                                    .child(page.buttons.len().to_string()),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.active_view = MainView::Deck;
                                this.selected_page = i;
                                this.folder_stack.clear();
                                this.inspector_open = false;
                                this.selected_button_idx = None;
                                cx.notify();
                            }))
                    })),
            )
    }

    fn nav_pill(
        &self,
        id: &'static str,
        label: &'static str,
        icon: &'static str,
        target: MainView,
        badge_num: Option<usize>,
        pal: CalmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.active_view == target;
        div()
            .id(id)
            .cursor_pointer()
            .px_2p5()
            .py_2()
            .rounded(px(9.0))
            .bg(rgb(if active { pal.accent_soft } else { pal.bg_sidebar }))
            .hover(|s| s.bg(rgb(pal.bg_surface_hover)))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(svg_icon(
                        icon,
                        15.0,
                        if active { pal.accent } else { pal.text_secondary },
                    ))
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(rgb(if active {
                                pal.text_primary
                            } else {
                                pal.text_secondary
                            }))
                            .child(label),
                    ),
            )
            .when_some(badge_num, |el, n| {
                el.child(
                    div()
                        .px_1p5()
                        .py(px(1.0))
                        .rounded(px(99.0))
                        .bg(rgb(pal.danger))
                        .text_xs()
                        .text_color(rgb(0xFFFFFF))
                        .child(n.to_string()),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.active_view = target;
                cx.notify();
            }))
    }
}

fn parse_app_volume_spec(spec: &str) -> ButtonAction {
    let mut parts = spec.splitn(2, ':');
    let raw_target = parts.next().unwrap_or("active").trim();
    let raw_op = parts.next().unwrap_or("+8").trim();

    let target = match raw_target.to_ascii_lowercase().as_str() {
        "" | "active" => AudioTarget::ActiveWindow,
        "master" => AudioTarget::Master,
        "mic" => AudioTarget::Mic,
        _ => AudioTarget::Process {
            name: raw_target.to_string(),
        },
    };
    let op = if raw_op.eq_ignore_ascii_case("mute") {
        VolumeOp::ToggleMute
    } else if let Some(rest) = raw_op.strip_prefix('=') {
        VolumeOp::Set {
            level: rest.trim().parse::<u8>().unwrap_or(50).min(100),
        }
    } else {
        VolumeOp::Delta {
            delta: raw_op.parse::<i8>().unwrap_or(8),
        }
    };
    ButtonAction::AppVolume { target, op }
}

impl Render for VeltDeckStudio {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cfg = self.hub.snapshot_config();
        let conn = self.hub.snapshot_connection();
        let tel = self.hub.snapshot_telemetry();
        let toggles = self.hub.snapshot_toggles();
        let np = self.hub.snapshot_now_playing();

        let dyn_hex = if cfg.dynamic_track_accent && np.active {
            np.accent_hex.as_deref()
        } else {
            None
        };
        let pal = palette_for(cfg.theme, cfg.accent_palette, dyn_hex);

        div()
            .size_full()
            .bg(rgb(pal.bg_app))
            .text_color(rgb(pal.text_primary))
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(self.render_titlebar(&cfg, pal, cx))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .overflow_hidden()
                    .child(self.render_sidebar(&cfg, pal, cx))
                    .child(match self.active_view {
                        MainView::Deck => div()
                            .flex_1()
                            .flex()
                            .overflow_hidden()
                            .child(self.render_deck_view(&cfg, &tel, &toggles, pal, cx))
                            .when(self.inspector_open, |el| {
                                el.child(self.render_inspector_drawer(pal, cx))
                            })
                            .into_any_element(),
                        MainView::Analyzer => {
                            self.render_analyzer_view(pal, cx).into_any_element()
                        }
                        MainView::Presets => {
                            self.render_presets_view(pal, cx).into_any_element()
                        }
                        MainView::Settings => self
                            .render_settings_view(&cfg, &conn, pal, cx)
                            .into_any_element(),
                    }),
            )
    }
}
