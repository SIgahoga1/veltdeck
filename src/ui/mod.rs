mod panels;
mod widgets;

use crate::config::{
    ActionStep, AudioTarget, ButtonAction, DeckButton, DeckConfig, DeckPage, DeckTheme,
    FolderConfig, FolderStyle, MediaCommand, ObsAction, SimpleAction, ToggleConfig, VolumeOp,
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
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;
use widgets::{CalmPalette, palette_for, svg_icon};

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
    LaunchApp, OpenUrl, Hotkey, Media, Command, Obs, PlaySound, ScreenRecord, ReplaySave,
    ReplayToggle, SystemMicMute, SystemSpeakerMute, AppVolume, AudioScene, SwitchAudioDevice,
    Toggle, Folder, MultiAction, GameMode, ShutdownTimer, OpenTouchpad,
}

impl DraftActionKind {
    pub const ALL: &[Self] = &[
        Self::LaunchApp, Self::OpenUrl, Self::Hotkey, Self::Media, Self::Command, Self::AppVolume,
        Self::AudioScene, Self::SwitchAudioDevice, Self::ReplaySave, Self::ReplayToggle,
        Self::ScreenRecord, Self::SystemMicMute, Self::SystemSpeakerMute, Self::Toggle,
        Self::Folder, Self::MultiAction, Self::GameMode, Self::ShutdownTimer, Self::OpenTouchpad,
        Self::Obs, Self::PlaySound,
    ];

    pub fn from_action(a: &ButtonAction) -> Self {
        match a {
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
            ButtonAction::Toggle(_) => Self::Toggle,
            ButtonAction::Folder(_) => Self::Folder,
            ButtonAction::MultiAction { .. } => Self::MultiAction,
            ButtonAction::GameMode { .. } => Self::GameMode,
            ButtonAction::ShutdownTimer { .. } => Self::ShutdownTimer,
            ButtonAction::OpenTouchpad => Self::OpenTouchpad,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::LaunchApp => "APP", Self::OpenUrl => "WEB", Self::Hotkey => "KEY",
            Self::Media => "MEDIA", Self::Command => "CMD", Self::Obs => "OBS",
            Self::PlaySound => "SFX", Self::ScreenRecord => "REC", Self::ReplaySave => "CLIP",
            Self::ReplayToggle => "REPLAY", Self::SystemMicMute => "MIC",
            Self::SystemSpeakerMute => "VOL", Self::AppVolume => "APP VOL",
            Self::AudioScene => "SCENE", Self::SwitchAudioDevice => "OUT",
            Self::Toggle => "TOGGLE", Self::Folder => "FOLDER", Self::MultiAction => "PACK",
            Self::GameMode => "GAME", Self::ShutdownTimer => "TIMER", Self::OpenTouchpad => "PAD",
        }
    }

    pub fn needs_target_input(self) -> bool {
        !matches!(self, Self::ScreenRecord | Self::ReplayToggle | Self::SystemMicMute | Self::SystemSpeakerMute | Self::Toggle | Self::Folder | Self::OpenTouchpad)
    }

    pub fn target_hint(self) -> &'static str {
        match self {
            Self::LaunchApp => "Путь к .exe (или discord / gravecord)",
            Self::OpenUrl => "URL сайта (https://...)",
            Self::Hotkey => "Хоткей (Ctrl+Shift+M)",
            Self::Media => "play | next | prev | vol_up | vol_down | mute",
            Self::Command => "Команда Windows cmd /C",
            Self::Obs => "record | replay | stream | scene:Имя",
            Self::PlaySound => "Путь к .wav / .mp3",
            Self::ReplaySave => "Секунды (пусто = весь буфер, напр. 30)",
            Self::AppVolume => "процесс:опция (yamusic-rs:+8 | -8 | mute | active:mute)",
            Self::AudioScene => "ID сцены (scene_call | scene_game | scene_music)",
            Self::SwitchAudioDevice => "Часть имени устройства (пусто = по кругу)",
            Self::MultiAction => "Пути / URL через ';'",
            Self::GameMode => "Процесс музыки (yamusic-rs)",
            Self::ShutdownTimer => "Минут до выключения ПК (30)",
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
    pub preset_category: String,
    pub in_preset_search: Entity<InputState>,
    pub selected_discovery_families: HashSet<String>,
    pub in_rec_dir: Entity<InputState>,
    pub in_ping_host: Entity<InputState>,
    pub in_obs_host: Entity<InputState>,
    pub in_obs_pass: Entity<InputState>,
    pub last_revision: usize,
}

impl VeltDeckStudio {
    pub fn new(hub: Arc<AppHub>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let cfg = hub.config_arc();
        let inp = |ph: &'static str, init: &str, w: &mut Window, cx: &mut Context<Self>| {
            let init_s = init.to_string();
            cx.new(|cx| {
                let mut st = InputState::new(w, cx).placeholder(ph);
                if !init_s.is_empty() { st.set_value(init_s, w, cx); }
                st
            })
        };

        let initial_rev = hub.revision();
        let hp = hub.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(350)).await;
                let rev = hp.revision();
                if this.update(cx, |s, cx| { if s.last_revision != rev { s.last_revision = rev; cx.notify(); } }).is_err() {
                    break;
                }
            }
        }).detach();

        Self {
            hub, active_view: MainView::Deck, selected_page: 0, folder_stack: vec![],
            selected_button_idx: None, inspector_open: false,
            draft_kind: DraftActionKind::LaunchApp, draft_icon: "zap".into(),
            draft_accent: "#6366F1".into(), draft_span_cols: 1, draft_span_rows: 1,
            draft_folder_style: FolderStyle::Nested, draft_folder_auto_close: false,
            in_label: inp("Название", "", window, cx),
            in_badge: inp("Бейдж", "", window, cx),
            in_target: inp("Параметр", "", window, cx),
            in_toggle_on_label: inp("Текст ВКЛ", "Выкл", window, cx),
            in_toggle_on_keys: inp("Хоткей ВКЛ", "Ctrl+Shift+M", window, cx),
            in_toggle_off_label: inp("Текст ВЫКЛ", "Вкл", window, cx),
            in_toggle_off_keys: inp("Хоткей ВЫКЛ", "Ctrl+Shift+M", window, cx),
            in_swipe_proc: inp("yamusic-rs", "", window, cx),
            in_long_press: inp("Ctrl+Shift+M или URL", "", window, cx),
            preset_category: "Все".into(),
            in_preset_search: inp("Поиск пресетов...", "", window, cx),
            selected_discovery_families: HashSet::new(),
            in_rec_dir: inp("Папка видео (Videos\\VeltDeck)", &cfg.recorder.output_dir, window, cx),
            in_ping_host: inp("Ping хост (1.1.1.1)", &cfg.ping_host, window, cx),
            in_obs_host: inp("OBS хост (127.0.0.1)", &cfg.obs.host, window, cx),
            in_obs_pass: inp("OBS пароль", &cfg.obs.password, window, cx),
            last_revision: initial_rev,
        }
    }

    pub fn mutate_cfg(&self, cx: &mut Context<Self>, f: impl FnOnce(&mut DeckConfig)) {
        let mut cfg = (*self.hub.config_arc()).clone();
        f(&mut cfg);
        self.hub.update_config(cfg);
        cx.notify();
    }

    fn mutate_active_buttons(&self, cfg: &mut DeckConfig, f: impl FnOnce(&mut Vec<DeckButton>, &mut usize)) {
        let Some(page) = cfg.pages.get_mut(self.selected_page) else { return };
        let (mut btns, mut cols) = (&mut page.buttons, &mut page.columns);
        for fid in &self.folder_stack {
            let Some(pos) = btns.iter().position(|b| &b.id == fid) else { return };
            if let ButtonAction::Folder(fc) = &mut btns[pos].action {
                btns = &mut fc.buttons;
                cols = &mut fc.columns;
            } else {
                return;
            }
        }
        f(btns, cols);
    }

    pub fn select_button_for_edit(&mut self, idx: usize, w: &mut Window, cx: &mut Context<Self>) {
        let cfg = self.hub.config_arc();
        let Some(btn) = self.active_buttons_slice(&cfg).2.get(idx).cloned() else { return };
        self.selected_button_idx = Some(idx);
        self.inspector_open = true;
        self.draft_kind = DraftActionKind::from_action(&btn.action);
        self.draft_icon = btn.icon.clone();
        self.draft_accent = btn.accent.clone();
        self.draft_span_cols = btn.span_cols.clamp(1, 2);
        self.draft_span_rows = btn.span_rows.clamp(1, 2);

        self.in_label.update(cx, |s, cx| s.set_value(btn.label.clone(), w, cx));
        self.in_badge.update(cx, |s, cx| s.set_value(btn.badge.clone(), w, cx));
        self.in_swipe_proc.update(cx, |s, cx| s.set_value(btn.swipe_audio_process.clone().unwrap_or_default(), w, cx));
        let lp = match &btn.long_press {
            Some(SimpleAction::Hotkey { keys }) => keys.clone(),
            Some(SimpleAction::OpenUrl { url }) => url.clone(),
            Some(SimpleAction::LaunchApp { path, .. }) => path.clone(),
            Some(SimpleAction::ReplayToggle) => "replay_toggle".into(),
            _ => String::new(),
        };
        self.in_long_press.update(cx, |s, cx| s.set_value(lp, w, cx));

        let target = match &btn.action {
            ButtonAction::LaunchApp { path, .. } | ButtonAction::PlaySound { path } => path.clone(),
            ButtonAction::OpenUrl { url } => url.clone(),
            ButtonAction::Hotkey { keys } => keys.clone(),
            ButtonAction::Command { command } => command.clone(),
            ButtonAction::AudioScene { scene_id } => scene_id.clone(),
            ButtonAction::SwitchAudioDevice { device_name } => device_name.clone().unwrap_or_default(),
            ButtonAction::GameMode { music_process, .. } => music_process.clone(),
            ButtonAction::ShutdownTimer { minutes } => minutes.to_string(),
            ButtonAction::ReplaySave { duration_sec } => duration_sec.map(|d| d.to_string()).unwrap_or_default(),
            ButtonAction::Media { command } => match command {
                MediaCommand::PlayPause => "play", MediaCommand::NextTrack => "next",
                MediaCommand::PrevTrack => "prev", MediaCommand::VolumeUp => "vol_up",
                MediaCommand::VolumeDown => "vol_down", MediaCommand::VolumeMute => "mute",
            }.into(),
            ButtonAction::Obs { action } => match action {
                ObsAction::ToggleRecord => "record".into(), ObsAction::SaveReplay => "replay".into(),
                ObsAction::ToggleStream => "stream".into(), ObsAction::SwitchScene { scene } => format!("scene:{scene}"),
            },
            ButtonAction::AppVolume { target, op } => {
                let t = match target {
                    AudioTarget::Process { name } => name.as_str(), AudioTarget::ActiveWindow => "active",
                    AudioTarget::Master => "master", AudioTarget::Mic => "mic",
                };
                let o = match op {
                    VolumeOp::Delta { delta } => format!("{delta:+}"),
                    VolumeOp::Set { level } => format!("={level}"),
                    VolumeOp::ToggleMute => "mute".into(),
                };
                format!("{t}:{o}")
            }
            ButtonAction::MultiAction { steps } => steps.iter().filter_map(|s| match &s.action {
                SimpleAction::LaunchApp { path, .. } => Some(path.as_str()),
                SimpleAction::OpenUrl { url } => Some(url.as_str()),
                SimpleAction::Command { command } => Some(command.as_str()),
                _ => None,
            }).collect::<Vec<_>>().join("; "),
            ButtonAction::Folder(f) => {
                self.draft_folder_style = f.style;
                self.draft_folder_auto_close = f.auto_close;
                String::new()
            }
            ButtonAction::Toggle(t) => {
                self.in_toggle_on_label.update(cx, |s, cx| s.set_value(t.on_label.clone(), w, cx));
                self.in_toggle_off_label.update(cx, |s, cx| s.set_value(t.off_label.clone(), w, cx));
                let on_k = if let SimpleAction::Hotkey { keys } = &t.on_action { keys.clone() } else { "Ctrl+Shift+M".into() };
                let off_k = if let SimpleAction::Hotkey { keys } = &t.off_action { keys.clone() } else { "Ctrl+Shift+M".into() };
                self.in_toggle_on_keys.update(cx, |s, cx| s.set_value(on_k, w, cx));
                self.in_toggle_off_keys.update(cx, |s, cx| s.set_value(off_k, w, cx));
                String::new()
            }
            _ => String::new(),
        };
        self.in_target.update(cx, |s, cx| s.set_value(target, w, cx));
        cx.notify();
    }

    pub fn save_selected_button(&mut self, cx: &mut Context<Self>) {
        let Some(idx) = self.selected_button_idx else { return };
        let val = |e: &Entity<InputState>| e.read(cx).value().trim().to_string();
        let (label, badge, target, swipe, lp_raw) = (
            val(&self.in_label), val(&self.in_badge), val(&self.in_target), val(&self.in_swipe_proc), val(&self.in_long_press),
        );
        let (on_l, on_k, off_l, off_k) = (
            val(&self.in_toggle_on_label), val(&self.in_toggle_on_keys), val(&self.in_toggle_off_label), val(&self.in_toggle_off_keys),
        );
        let (kind, icon, accent, sc, sr, fstyle, fauto) = (
            self.draft_kind, self.draft_icon.clone(), self.draft_accent.clone(),
            self.draft_span_cols, self.draft_span_rows, self.draft_folder_style, self.draft_folder_auto_close,
        );

        let mut cfg = (*self.hub.config_arc()).clone();
        self.mutate_active_buttons(&mut cfg, |buttons, _| {
            let Some(btn) = buttons.get_mut(idx) else { return };
            let sub = if let ButtonAction::Folder(f) = &btn.action { f.buttons.clone() } else { vec![] };
            btn.label = if label.is_empty() { "Кнопка".into() } else { label };
            btn.badge = if badge.is_empty() { kind.label().into() } else { badge };
            btn.icon = icon;
            btn.accent = accent;
            btn.span_cols = sc;
            btn.span_rows = sr;
            btn.swipe_audio_process = (!swipe.is_empty()).then_some(swipe);
            btn.long_press = parse_simple_shortcut(&lp_raw);
            btn.action = build_action_from_draft(kind, target, on_l, on_k, off_l, off_k, fstyle, fauto, sub);
        });
        self.hub.update_config(cfg);
        self.hub.push_log("UI", "Кнопка сохранена", true, "Обновлено на ПК и Android".into());
        cx.notify();
    }

    pub fn reorder_button(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from == to { return; }
        let mut cfg = (*self.hub.config_arc()).clone();
        self.mutate_active_buttons(&mut cfg, |b, _| {
            if from < b.len() && to < b.len() {
                let it = b.remove(from);
                b.insert(to, it);
            }
        });
        if self.selected_button_idx == Some(from) { self.selected_button_idx = Some(to); }
        self.hub.update_config(cfg);
        cx.notify();
    }

    pub fn add_new_button(&mut self, action: ButtonAction, label: &str, icon: &str, badge: &str, w: &mut Window, cx: &mut Context<Self>) {
        let id = format!("btn_{}", chrono::Local::now().timestamp_millis() % 1_000_000);
        let mut cfg = (*self.hub.config_arc()).clone();
        let mut idx = 0;
        self.mutate_active_buttons(&mut cfg, |b, _| {
            b.push(DeckButton::simple(id, label, icon, badge, "#6366F1", action));
            idx = b.len().saturating_sub(1);
        });
        self.hub.update_config(cfg);
        self.select_button_for_edit(idx, w, cx);
    }

    pub fn add_blank_toggle(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.add_new_button(ButtonAction::Toggle(Box::new(ToggleConfig {
            on_label: "Выключено".into(), on_icon: "mic-off".into(), on_accent: "#EF4444".into(),
            on_action: SimpleAction::Hotkey { keys: "Ctrl+Shift+M".into() },
            off_label: "Включено".into(), off_icon: "mic".into(), off_accent: "#6366F1".into(),
            off_action: SimpleAction::Hotkey { keys: "Ctrl+Shift+M".into() },
        })), "Переключатель", "mic", "TOGGLE", w, cx);
    }

    pub fn delete_selected_button(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(idx) = self.selected_button_idx else { return };
        let mut cfg = (*self.hub.config_arc()).clone();
        self.mutate_active_buttons(&mut cfg, |b, _| { if idx < b.len() { b.remove(idx); } });
        self.selected_button_idx = None;
        self.inspector_open = false;
        self.hub.update_config(cfg);
        cx.notify();
    }

    pub fn add_preset_to_active_page(&mut self, item: &PresetItem, _: &mut Window, cx: &mut Context<Self>) {
        let mut btn = item.to_button();
        if let Some(rep) = self.hub.discovery_arc()
            && let ButtonAction::LaunchApp { path, .. } = &btn.action
            && let Some(fork) = discovery::resolve_fork_for_preset(&rep, path)
        {
            btn.label = fork.display_name.clone();
            btn.exe_icon_key = fork.exe_icon_key.clone();
            btn.action = ButtonAction::LaunchApp { path: fork.exe_path.clone(), args: fork.args.clone(), focus_if_running: true };
        }
        let mut cfg = (*self.hub.config_arc()).clone();
        self.mutate_active_buttons(&mut cfg, |b, _| b.push(btn));
        self.hub.update_config(cfg);
        self.active_view = MainView::Deck;
        cx.notify();
    }

    pub fn add_template_page(&mut self, name: &str, icon: &str, ids: &[&str], _: &mut Window, cx: &mut Context<Self>) {
        let page = presets::build_page_from_template(name, icon, ids);
        let mut cfg = (*self.hub.config_arc()).clone();
        cfg.pages.push(page);
        self.selected_page = cfg.pages.len().saturating_sub(1);
        self.folder_stack.clear();
        self.inspector_open = false;
        self.hub.update_config(cfg);
        self.active_view = MainView::Deck;
        cx.notify();
    }

    pub fn add_new_page(&mut self, cx: &mut Context<Self>) {
        let mut cfg = (*self.hub.config_arc()).clone();
        let n = cfg.pages.len() + 1;
        cfg.pages.push(DeckPage { id: format!("page_{n}_{}", chrono::Local::now().timestamp_millis() % 10000), name: format!("Страница {n}"), icon: "layout-grid".into(), columns: 3, buttons: vec![] });
        self.selected_page = cfg.pages.len() - 1;
        self.folder_stack.clear();
        self.inspector_open = false;
        self.hub.update_config(cfg);
        cx.notify();
    }

    pub fn set_current_columns(&mut self, cols: usize, cx: &mut Context<Self>) {
        let mut cfg = (*self.hub.config_arc()).clone();
        self.mutate_active_buttons(&mut cfg, |_, c| *c = cols.clamp(2, 4));
        self.hub.update_config(cfg);
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: DeckTheme, cx: &mut Context<Self>) {
        Theme::change(if theme == DeckTheme::Dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
        self.mutate_cfg(cx, |c| c.theme = theme);
    }

    pub fn set_preferred_ip(&mut self, ip: String, cx: &mut Context<Self>) {
        self.mutate_cfg(cx, |c| c.preferred_ip = Some(ip));
        self.hub.spawn_blocking(|h| { h.refresh_connection(false); });
    }

    pub fn save_app_settings(&mut self, cx: &mut Context<Self>) {
        let (dir, ping, host, pass) = (
            self.in_rec_dir.read(cx).value().trim().to_string(),
            self.in_ping_host.read(cx).value().trim().to_string(),
            self.in_obs_host.read(cx).value().trim().to_string(),
            self.in_obs_pass.read(cx).value().trim().to_string(),
        );
        self.mutate_cfg(cx, |c| {
            c.recorder.output_dir = dir.clone();
            c.replay.output_dir = dir;
            if !ping.is_empty() { c.ping_host = ping; }
            if !host.is_empty() { c.obs.host = host; }
            c.obs.password = pass;
        });
        self.hub.push_log("SYS", "Настройки сохранены", true, "Применено".into());
    }

    pub fn trigger_usb_bridge(&mut self, open_on_phone: bool, cx: &mut Context<Self>) {
        self.hub.spawn_blocking(move |h| {
            let port = h.config_arc().port;
            if open_on_phone {
                match usb_bridge::open_deck_on_android_usb(port) {
                    Ok(m) => h.push_log("USB", "Android по USB", true, m),
                    Err(e) => h.push_log("USB", "USB-мост", false, e.to_string()),
                }
            }
            h.refresh_connection(true);
        });
        cx.notify();
    }

    /// Runs directly on AppHub's shared Tokio runtime (zero per-click OS thread/runtime spawn!).
    pub fn test_trigger(&mut self, button_id: String, _: &mut Context<Self>) {
        self.hub.spawn_async(|h| async move {
            let _ = h.trigger_button(&button_id, &[], false, "PC").await;
        });
    }

    pub fn run_smart_scan(&mut self, cx: &mut Context<Self>) {
        self.hub.spawn_blocking(|h| { let _ = h.run_pc_discovery(); });
        cx.notify();
    }

    pub fn toggle_discovery_family(&mut self, family: &str, cx: &mut Context<Self>) {
        if self.selected_discovery_families.is_empty()
            && let Some(rep) = self.hub.discovery_arc()
        {
            for a in &rep.apps { self.selected_discovery_families.insert(a.family.clone()); }
        }
        if !self.selected_discovery_families.remove(family) {
            self.selected_discovery_families.insert(family.into());
        }
        cx.notify();
    }

    pub fn apply_smart_build(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(rep) = self.hub.discovery_arc() else { return };
        let _ = std::fs::copy(&self.hub.config_path, self.hub.config_path.with_extension("toml.bak"));
        let next = discovery::build_smart_config_from_report(&self.hub.config_arc(), &rep, &self.selected_discovery_families);
        self.selected_page = 0;
        self.folder_stack.clear();
        self.inspector_open = false;
        self.hub.update_config(next);
        self.hub.push_log("SCAN", "Умный пульт собран", true, "Бэкап: deck.toml.bak".into());
        self.active_view = MainView::Deck;
        cx.notify();
    }

    pub fn promote_button_to_main(&mut self, button_id: &str, cx: &mut Context<Self>) {
        let mut cfg = (*self.hub.config_arc()).clone();
        if cfg.pages.len() < 2 { return; }
        let mut found = None;
        for p in cfg.pages.iter_mut().skip(1) {
            if let Some(pos) = p.buttons.iter().position(|b| b.id == button_id) {
                found = Some(p.buttons.remove(pos));
                break;
            }
        }
        if let Some(btn) = found {
            let lbl = btn.label.clone();
            cfg.pages[0].buttons.insert(0, btn);
            self.hub.update_config(cfg);
            self.hub.push_log("OPT", &lbl, true, "Поднято на 1-й экран".into());
            cx.notify();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn nav_pill(&self, id: &'static str, label: &'static str, icon: &'static str, target: MainView, badge: Option<usize>, pal: CalmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.active_view == target;
        div().id(id).cursor_pointer().px_2p5().py_2().rounded(px(9.0))
            .bg(rgb(if active { pal.accent_soft } else { pal.bg_sidebar }))
            .hover(|s| s.bg(rgb(pal.bg_surface_hover)))
            .flex().items_center().justify_between()
            .child(div().flex().items_center().gap_2()
                .child(svg_icon(icon, 15.0, if active { pal.accent } else { pal.text_secondary }))
                .child(div().text_xs().font_semibold().text_color(rgb(if active { pal.text_primary } else { pal.text_secondary })).child(label)))
            .when_some(badge, |el, n| el.child(div().px_1p5().rounded(px(99.0)).bg(rgb(pal.danger)).text_xs().text_color(rgb(0xFFFFFF)).child(n.to_string())))
            .on_click(cx.listener(move |t, _, _, cx| { t.active_view = target; cx.notify(); }))
    }
}

fn parse_simple_shortcut(raw: &str) -> Option<SimpleAction> {
    if raw.is_empty() { None }
    else if raw.eq_ignore_ascii_case("replay_toggle") { Some(SimpleAction::ReplayToggle) }
    else if raw.starts_with("http://") || raw.starts_with("https://") { Some(SimpleAction::OpenUrl { url: raw.into() }) }
    else if raw.contains('\\') || raw.ends_with(".exe") { Some(SimpleAction::LaunchApp { path: raw.into(), args: vec![], focus_if_running: true }) }
    else { Some(SimpleAction::Hotkey { keys: raw.into() }) }
}

#[allow(clippy::too_many_arguments)]
fn build_action_from_draft(
    kind: DraftActionKind, target: String, on_l: String, on_k: String, off_l: String, off_k: String,
    fstyle: FolderStyle, fauto: bool, sub: Vec<DeckButton>,
) -> ButtonAction {
    match kind {
        DraftActionKind::LaunchApp => ButtonAction::LaunchApp { path: target, args: vec![], focus_if_running: true },
        DraftActionKind::OpenUrl => ButtonAction::OpenUrl { url: target },
        DraftActionKind::Hotkey => ButtonAction::Hotkey { keys: target },
        DraftActionKind::Command => ButtonAction::Command { command: target },
        DraftActionKind::PlaySound => ButtonAction::PlaySound { path: target },
        DraftActionKind::ScreenRecord => ButtonAction::ScreenRecord,
        DraftActionKind::ReplayToggle => ButtonAction::ReplayToggle,
        DraftActionKind::SystemMicMute => ButtonAction::SystemMicMute,
        DraftActionKind::SystemSpeakerMute => ButtonAction::SystemSpeakerMute,
        DraftActionKind::OpenTouchpad => ButtonAction::OpenTouchpad,
        DraftActionKind::ReplaySave => ButtonAction::ReplaySave { duration_sec: target.parse().ok() },
        DraftActionKind::AudioScene => ButtonAction::AudioScene { scene_id: if target.is_empty() { "scene_call".into() } else { target } },
        DraftActionKind::SwitchAudioDevice => ButtonAction::SwitchAudioDevice { device_name: (!target.is_empty()).then_some(target) },
        DraftActionKind::GameMode => ButtonAction::GameMode { music_process: if target.is_empty() { "yamusic-rs".into() } else { target }, music_level: 20, enable_replay: true, high_perf_power: true },
        DraftActionKind::ShutdownTimer => ButtonAction::ShutdownTimer { minutes: target.parse().unwrap_or(30).max(1) },
        DraftActionKind::Media => ButtonAction::Media {
            command: match target.to_ascii_lowercase().as_str() {
                "next" => MediaCommand::NextTrack, "prev" => MediaCommand::PrevTrack,
                "vol_up" | "+" => MediaCommand::VolumeUp, "vol_down" | "-" => MediaCommand::VolumeDown,
                "mute" => MediaCommand::VolumeMute, _ => MediaCommand::PlayPause,
            },
        },
        DraftActionKind::Obs => ButtonAction::Obs {
            action: if let Some(s) = target.strip_prefix("scene:") { ObsAction::SwitchScene { scene: s.trim().into() } }
                else if target.eq_ignore_ascii_case("replay") { ObsAction::SaveReplay }
                else if target.eq_ignore_ascii_case("stream") { ObsAction::ToggleStream }
                else { ObsAction::ToggleRecord },
        },
        DraftActionKind::AppVolume => {
            let (rt, ro) = target.split_once(':').unwrap_or((target.as_str(), "+8"));
            let t = match rt.trim().to_ascii_lowercase().as_str() {
                "" | "active" => AudioTarget::ActiveWindow, "master" => AudioTarget::Master,
                "mic" => AudioTarget::Mic, _ => AudioTarget::Process { name: rt.trim().into() },
            };
            let op = if ro.trim().eq_ignore_ascii_case("mute") { VolumeOp::ToggleMute }
                else if let Some(r) = ro.trim().strip_prefix('=') { VolumeOp::Set { level: r.trim().parse().unwrap_or(50).min(100) } }
                else { VolumeOp::Delta { delta: ro.trim().parse().unwrap_or(8) } };
            ButtonAction::AppVolume { target: t, op }
        }
        DraftActionKind::Toggle => ButtonAction::Toggle(Box::new(ToggleConfig {
            on_label: if on_l.is_empty() { "ВКЛ".into() } else { on_l }, on_icon: "mic-off".into(), on_accent: "#EF4444".into(),
            on_action: SimpleAction::Hotkey { keys: if on_k.is_empty() { "Ctrl+Shift+M".into() } else { on_k } },
            off_label: if off_l.is_empty() { "ВЫКЛ".into() } else { off_l }, off_icon: "mic".into(), off_accent: "#6366F1".into(),
            off_action: SimpleAction::Hotkey { keys: if off_k.is_empty() { "Ctrl+Shift+M".into() } else { off_k } },
        })),
        DraftActionKind::Folder => ButtonAction::Folder(Box::new(FolderConfig { style: fstyle, auto_close: fauto, columns: 3, buttons: sub })),
        DraftActionKind::MultiAction => ButtonAction::MultiAction {
            steps: target.split(';').map(str::trim).filter(|s| !s.is_empty()).map(|p| ActionStep {
                action: if p.starts_with("http://") || p.starts_with("https://") { SimpleAction::OpenUrl { url: p.into() } }
                    else { SimpleAction::LaunchApp { path: p.into(), args: vec![], focus_if_running: true } },
                delay_ms: 200,
            }).collect(),
        },
    }
}

impl Render for VeltDeckStudio {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cfg = self.hub.config_arc();
        let conn = self.hub.connection_arc();
        let tel = self.hub.telemetry_arc();
        let toggles = self.hub.snapshot_toggles();
        let np = self.hub.now_playing_arc();
        let pal = palette_for(cfg.theme, cfg.accent_palette, (cfg.dynamic_track_accent && np.active).then_some(np.accent_hex.as_deref()).flatten());
        let clients = self.hub.connected_count();
        let pending = self.hub.snapshot_pending_pairings().len();
        let next_th = if cfg.theme == DeckTheme::Dark { DeckTheme::Light } else { DeckTheme::Dark };

        div().size_full().bg(rgb(pal.bg_app)).text_color(rgb(pal.text_primary)).flex().flex_col().overflow_hidden()
            // TitleBar
            .child(
                TitleBar::new().child(
                    div().flex_1().h_full().px_3().flex().items_center().justify_between()
                        .child(div().flex().items_center().gap_2()
                            .child(div().size(px(20.0)).rounded(px(6.0)).bg(rgb(pal.accent)).flex().items_center().justify_center().text_xs().font_bold().text_color(rgb(0xFFFFFF)).child("V"))
                            .child(div().text_xs().font_semibold().child("VeltDeck v2.0"))
                            .child(div().px_2().py(px(1.0)).rounded(px(99.0)).bg(rgb(pal.bg_surface)).border_1().border_color(rgb(pal.border)).text_xs()
                                .text_color(rgb(if clients > 0 { pal.success } else { pal.text_muted }))
                                .child(if clients > 0 { format!("● Подключено: {clients}") } else { "○ Ожидание телефона".into() })))
                        .child(div().flex().items_center().gap_1p5()
                            .child(div().id("tb-th").cursor_pointer().px_2().py(px(3.0)).rounded(px(6.0)).bg(rgb(pal.bg_surface))
                                .child(svg_icon(if cfg.theme == DeckTheme::Dark { "sun" } else { "moon" }, 12.0, pal.text_secondary))
                                .on_click(cx.listener(move |t, _, _, cx| t.set_theme(next_th, cx))))
                            .child(div().id("tb-tr").cursor_pointer().px_2p5().py(px(3.0)).rounded(px(6.0)).bg(rgb(pal.bg_surface))
                                .text_xs().text_color(rgb(pal.text_secondary)).child("В трей")
                                .on_click(|_, _, _| { let _ = tray::hide_main_window(); }))),
                ),
            )
            // Body: Narrow Sidebar + Active View
            .child(
                div().flex_1().flex().overflow_hidden()
                    .child(
                        div().w(px(192.0)).h_full().bg(rgb(pal.bg_sidebar)).border_r_1().border_color(rgb(pal.border)).p_3().flex().flex_col().gap_3()
                            .child(div().flex().flex_col().gap_1()
                                .child(self.nav_pill("n-d", "Пульт", "layout-grid", MainView::Deck, None, pal, cx))
                                .child(self.nav_pill("n-a", "Мастер ПК", "sparkles", MainView::Analyzer, None, pal, cx))
                                .child(self.nav_pill("n-p", "Пресеты (70)", "zap", MainView::Presets, None, pal, cx))
                                .child(self.nav_pill("n-s", "Настройки и QR", "settings", MainView::Settings, (pending > 0).then_some(pending), pal, cx)))
                            .child(div().pt_2().border_t_1().border_color(rgb(pal.border_subtle)).flex().items_center().justify_between()
                                .child(div().text_xs().font_semibold().text_color(rgb(pal.text_muted)).child("СТРАНИЦЫ"))
                                .child(div().id("add-pg").cursor_pointer().size(px(22.0)).rounded(px(6.0)).bg(rgb(pal.bg_surface)).flex().items_center().justify_center()
                                    .child(svg_icon("plus", 12.0, pal.text_primary)).on_click(cx.listener(|t, _, _, cx| t.add_new_page(cx)))))
                            .child(div().flex_1().flex().flex_col().gap_1().children(cfg.pages.iter().enumerate().map(|(i, page)| {
                                let act = self.active_view == MainView::Deck && self.selected_page == i;
                                div().id(("pg", i)).cursor_pointer().px_2p5().py_1p5().rounded(px(8.0))
                                    .bg(rgb(if act { pal.accent_soft } else { pal.bg_sidebar })).hover(|s| s.bg(rgb(pal.bg_surface_hover)))
                                    .flex().items_center().justify_between()
                                    .child(div().flex().items_center().gap_2()
                                        .child(svg_icon(&page.icon, 14.0, if act { pal.accent } else { pal.text_secondary }))
                                        .child(div().text_xs().font_semibold().text_color(rgb(if act { pal.text_primary } else { pal.text_secondary })).child(page.name.clone())))
                                    .child(div().text_xs().text_color(rgb(pal.text_muted)).child(page.buttons.len().to_string()))
                                    .on_click(cx.listener(move |t, _, _, cx| {
                                        t.active_view = MainView::Deck; t.selected_page = i;
                                        t.folder_stack.clear(); t.inspector_open = false; t.selected_button_idx = None; cx.notify();
                                    }))
                            }))),
                    )
                    .child(match self.active_view {
                        MainView::Deck => div().flex_1().flex().overflow_hidden()
                            .child(self.render_deck_view(&cfg, &tel, &toggles, pal, cx))
                            .when(self.inspector_open, |el| el.child(self.render_inspector_drawer(pal, cx)))
                            .into_any_element(),
                        MainView::Analyzer => self.render_analyzer_view(pal, cx).into_any_element(),
                        MainView::Presets => self.render_presets_view(pal, cx).into_any_element(),
                        MainView::Settings => self.render_settings_view(&cfg, &conn, pal, cx).into_any_element(),
                    }),
            )
    }
}
