use crate::audio;
use crate::config::{
    ButtonAction, DeckButton, DeckConfig, DeckPage, DeckTheme, MediaCommand, ObsAction,
    RecorderQuality, SimpleAction,
};
use crate::icons::{self, ICON_CATALOG};
use crate::presets::{PRESET_CATEGORIES, PresetItem, all_presets, build_page_from_template, page_templates};
use crate::recorder::resolve_output_dir;
use crate::server::AppHub;
use crate::usb_bridge::{QrMatrix, open_deck_on_android_usb, setup_adb_reverse};
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Theme, ThemeMode, TitleBar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px, rgb, rgba,
    svg,
};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

const ACCENT_PALETTE: &[(&str, &str)] = &[
    ("#5E6AD2", "Индиго"),
    ("#10B981", "Зелёный"),
    ("#3B82F6", "Синий"),
    ("#EF4444", "Красный"),
    ("#F59E0B", "Янтарь"),
    ("#8B5CF6", "Фиолетовый"),
    ("#0EA5E9", "Голубой"),
    ("#64748B", "Графит"),
];

#[derive(Debug, Clone, Copy)]
struct CalmPalette {
    bg: u32,
    surface: u32,
    card: u32,
    card_hover: u32,
    card_selected: u32,
    border: u32,
    border_subtle: u32,
    text: u32,
    text_muted: u32,
    accent: u32,
    accent_text: u32,
    danger: u32,
    success: u32,
    is_dark: bool,
}

fn palette_for(theme: DeckTheme) -> CalmPalette {
    match theme {
        DeckTheme::Dark => CalmPalette {
            bg: 0x111215,
            surface: 0x15171C,
            card: 0x1C1E24,
            card_hover: 0x22252D,
            card_selected: 0x242834,
            border: 0xFFFFFF18,
            border_subtle: 0xFFFFFF0E,
            text: 0xF3F4F6,
            text_muted: 0x8A8F9E,
            accent: 0x5E6AD2,
            accent_text: 0xFFFFFF,
            danger: 0xEF4444,
            success: 0x10B981,
            is_dark: true,
        },
        DeckTheme::Light => CalmPalette {
            bg: 0xF4F5F7,
            surface: 0xFFFFFF,
            card: 0xFFFFFF,
            card_hover: 0xF1F3F6,
            card_selected: 0xEEF2FF,
            border: 0x0F172A1C,
            border_subtle: 0x0F172A0F,
            text: 0x111827,
            text_muted: 0x6B7280,
            accent: 0x4F46E5,
            accent_text: 0xFFFFFF,
            danger: 0xDC2626,
            success: 0x059669,
            is_dark: false,
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MainView {
    Deck,
    Presets,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DraftActionKind {
    App,
    Url,
    Hotkey,
    Media,
    Command,
    Obs,
    Sound,
    ScreenRecord,
    SystemMicMute,
    SystemSpeakerMute,
    Toggle,
}

impl DraftActionKind {
    fn from_action(action: &ButtonAction) -> Self {
        match action {
            ButtonAction::LaunchApp { .. } => Self::App,
            ButtonAction::OpenUrl { .. } => Self::Url,
            ButtonAction::Hotkey { .. } => Self::Hotkey,
            ButtonAction::Media { .. } => Self::Media,
            ButtonAction::Command { .. } => Self::Command,
            ButtonAction::Obs { .. } => Self::Obs,
            ButtonAction::PlaySound { .. } => Self::Sound,
            ButtonAction::ScreenRecord => Self::ScreenRecord,
            ButtonAction::SystemMicMute => Self::SystemMicMute,
            ButtonAction::SystemSpeakerMute => Self::SystemSpeakerMute,
            ButtonAction::Toggle { .. } => Self::Toggle,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::App => "Программа",
            Self::Url => "Сайт",
            Self::Hotkey => "Хоткей",
            Self::Media => "Медиа",
            Self::Command => "Команда",
            Self::Obs => "OBS",
            Self::Sound => "Звук",
            Self::ScreenRecord => "Запись экрана",
            Self::SystemMicMute => "Мик OS",
            Self::SystemSpeakerMute => "Звук OS",
            Self::Toggle => "Переключатель",
        }
    }

    fn target_hint(self) -> &'static str {
        match self {
            Self::App => "Путь к .exe или 'discord'",
            Self::Url => "https://www.youtube.com",
            Self::Hotkey => "Alt+F10, Ctrl+Shift+M, Win+Shift+S",
            Self::Media => "play_pause | next | prev | vol_up | vol_down | mute",
            Self::Command => "explorer %USERPROFILE%\\Videos",
            Self::Obs => "toggle_record | save_replay | toggle_stream | scene:Имя",
            Self::Sound => "C:\\Windows\\Media\\tada.wav",
            Self::ScreenRecord => "Встроенная запись экрана MP4 (настраивается во вкладке Настройки)",
            Self::SystemMicMute => "Реальный системный Mute микрофона Windows",
            Self::SystemSpeakerMute => "Реальный системный Mute звука Windows",
            Self::Toggle => "Настройте состояние ВКЛ и ВЫКЛ ниже",
        }
    }

    fn needs_target_input(self) -> bool {
        !matches!(
            self,
            Self::ScreenRecord | Self::SystemMicMute | Self::SystemSpeakerMute | Self::Toggle
        )
    }
}

pub struct VeltDeckStudio {
    hub: Arc<AppHub>,
    last_revision: usize,
    view: MainView,
    active_page_idx: usize,
    selected_button_id: Option<String>,
    autostart_enabled: bool,

    // Button Inspector state
    draft_kind: DraftActionKind,
    draft_accent: String,
    draft_icon: String,
    label_input: Entity<InputState>,
    badge_input: Entity<InputState>,
    target_input: Entity<InputState>,

    // Toggle Inspector state (ON & OFF)
    toggle_on_label: Entity<InputState>,
    toggle_on_keys: Entity<InputState>,
    toggle_on_icon: String,
    toggle_on_accent: String,
    toggle_off_label: Entity<InputState>,
    toggle_off_keys: Entity<InputState>,
    toggle_off_icon: String,
    toggle_off_accent: String,

    // Preset browser state
    preset_search: Entity<InputState>,
    preset_category: &'static str,

    // Settings inputs
    rec_dir_input: Entity<InputState>,
    obs_host_input: Entity<InputState>,
    obs_port_input: Entity<InputState>,
    obs_pass_input: Entity<InputState>,

    status_banner: Option<(bool, String)>,
}

impl VeltDeckStudio {
    pub fn new(hub: Arc<AppHub>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let label_input = cx.new(|cx| InputState::new(window, cx).placeholder("Название кнопки"));
        let badge_input = cx.new(|cx| InputState::new(window, cx).placeholder("Метка (опц.)"));
        let target_input = cx.new(|cx| InputState::new(window, cx).placeholder("Цель действия"));

        let toggle_on_label = cx.new(|cx| InputState::new(window, cx).placeholder("Текст при ВКЛ"));
        let toggle_on_keys = cx.new(|cx| InputState::new(window, cx).placeholder("Хоткей ВКЛ (Ctrl+Shift+M)"));
        let toggle_off_label = cx.new(|cx| InputState::new(window, cx).placeholder("Текст при ВЫКЛ"));
        let toggle_off_keys = cx.new(|cx| InputState::new(window, cx).placeholder("Хоткей ВЫКЛ (Ctrl+Shift+M)"));

        let preset_search = cx.new(|cx| InputState::new(window, cx).placeholder("Поиск среди 58 пресетов…"));

        let cfg = hub.snapshot_config();
        let rec_dir_val = cfg.recorder.output_dir.clone();
        let obs_host_val = cfg.obs.host.clone();
        let obs_port_val = cfg.obs.port.to_string();
        let obs_pass_val = cfg.obs.password.clone();

        let rec_dir_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("По умолчанию: Videos\\VeltDeck");
            if !rec_dir_val.is_empty() {
                s.set_value(rec_dir_val, window, cx);
            }
            s
        });
        let obs_host_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("127.0.0.1");
            s.set_value(obs_host_val, window, cx);
            s
        });
        let obs_port_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("4455");
            s.set_value(obs_port_val, window, cx);
            s
        });
        let obs_pass_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("Пароль OBS WebSocket");
            if !obs_pass_val.is_empty() {
                s.set_value(obs_pass_val, window, cx);
            }
            s
        });

        let first_btn = cfg.pages.first().and_then(|p| p.buttons.first()).cloned();
        let autostart_enabled = audio::is_autostart_enabled();

        let mut studio = Self {
            last_revision: hub.revision(),
            hub: hub.clone(),
            view: MainView::Deck,
            active_page_idx: 0,
            selected_button_id: first_btn.as_ref().map(|b| b.id.clone()),
            autostart_enabled,
            draft_kind: DraftActionKind::SystemMicMute,
            draft_accent: "#5E6AD2".into(),
            draft_icon: "mic".into(),
            label_input,
            badge_input,
            target_input,
            toggle_on_label,
            toggle_on_keys,
            toggle_on_icon: "mic-off".into(),
            toggle_on_accent: "#EF4444".into(),
            toggle_off_label,
            toggle_off_keys,
            toggle_off_icon: "mic".into(),
            toggle_off_accent: "#5E6AD2".into(),
            preset_search,
            preset_category: "Все",
            rec_dir_input,
            obs_host_input,
            obs_port_input,
            obs_pass_input,
            status_banner: None,
        };

        if let Some(btn) = first_btn {
            studio.load_button_into_editor(&btn, window, cx);
        }

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                let ok = this
                    .update(cx, |studio, cx| {
                        let rev = studio.hub.revision();
                        if rev != studio.last_revision {
                            studio.last_revision = rev;
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !ok {
                    break;
                }
            }
        })
        .detach();

        studio
    }

    fn load_button_into_editor(
        &mut self,
        btn: &DeckButton,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_button_id = Some(btn.id.clone());
        self.draft_kind = DraftActionKind::from_action(&btn.action);
        self.draft_accent = btn.accent.clone();
        self.draft_icon = icons::normalize_icon_key(&btn.icon);

        let target = action_to_target_string(&btn.action);
        let label = btn.label.clone();
        let badge = btn.badge.clone();

        self.label_input.update(cx, |s, cx| s.set_value(label, window, cx));
        self.badge_input.update(cx, |s, cx| s.set_value(badge, window, cx));
        self.target_input.update(cx, |s, cx| s.set_value(target, window, cx));

        if let ButtonAction::Toggle {
            on_label,
            on_icon,
            on_accent,
            on_action,
            off_label,
            off_icon,
            off_accent,
            off_action,
        } = &btn.action
        {
            self.toggle_on_icon = icons::normalize_icon_key(on_icon);
            self.toggle_on_accent = on_accent.clone();
            self.toggle_off_icon = icons::normalize_icon_key(off_icon);
            self.toggle_off_accent = off_accent.clone();
            let on_l = on_label.clone();
            let off_l = off_label.clone();
            let on_k = simple_action_to_str(on_action);
            let off_k = simple_action_to_str(off_action);
            self.toggle_on_label.update(cx, |s, cx| s.set_value(on_l, window, cx));
            self.toggle_off_label.update(cx, |s, cx| s.set_value(off_l, window, cx));
            self.toggle_on_keys.update(cx, |s, cx| s.set_value(on_k, window, cx));
            self.toggle_off_keys.update(cx, |s, cx| s.set_value(off_k, window, cx));
        } else {
            self.toggle_on_label
                .update(cx, |s, cx| s.set_value("Выключено".to_string(), window, cx));
            self.toggle_off_label
                .update(cx, |s, cx| s.set_value("Включено".to_string(), window, cx));
            self.toggle_on_keys
                .update(cx, |s, cx| s.set_value("Ctrl+Shift+M".to_string(), window, cx));
            self.toggle_off_keys
                .update(cx, |s, cx| s.set_value("Ctrl+Shift+M".to_string(), window, cx));
            self.toggle_on_icon = "mic-off".into();
            self.toggle_on_accent = "#EF4444".into();
            self.toggle_off_icon = "mic".into();
            self.toggle_off_accent = "#10B981".into();
        }
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut cfg = self.hub.snapshot_config();
        cfg.theme = match cfg.theme {
            DeckTheme::Dark => DeckTheme::Light,
            DeckTheme::Light => DeckTheme::Dark,
        };
        let mode = match cfg.theme {
            DeckTheme::Dark => ThemeMode::Dark,
            DeckTheme::Light => ThemeMode::Light,
        };
        Theme::change(mode, Some(window), cx);
        self.hub.update_config(cfg);
        cx.notify();
    }

    fn select_page(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let cfg = self.hub.snapshot_config();
        if idx >= cfg.pages.len() {
            return;
        }
        self.active_page_idx = idx;
        self.view = MainView::Deck;
        if let Some(first) = cfg.pages[idx].buttons.first() {
            self.load_button_into_editor(first, window, cx);
        } else {
            self.selected_button_id = None;
        }
        cx.notify();
    }

    fn save_selected_button(&mut self, cx: &mut Context<Self>) {
        let Some(selected_id) = self.selected_button_id.clone() else {
            return;
        };

        let label = self.label_input.read(cx).value().trim().to_string();
        let badge = self.badge_input.read(cx).value().trim().to_string();
        let target = self.target_input.read(cx).value().trim().to_string();

        if label.is_empty() {
            self.status_banner = Some((false, "Введите название кнопки".into()));
            cx.notify();
            return;
        }

        let action = if self.draft_kind == DraftActionKind::Toggle {
            let on_l = self.toggle_on_label.read(cx).value().trim().to_string();
            let off_l = self.toggle_off_label.read(cx).value().trim().to_string();
            let on_k = self.toggle_on_keys.read(cx).value().trim().to_string();
            let off_k = self.toggle_off_keys.read(cx).value().trim().to_string();
            ButtonAction::Toggle {
                on_label: if on_l.is_empty() { format!("{label}: ВКЛ") } else { on_l },
                on_icon: self.toggle_on_icon.clone(),
                on_accent: self.toggle_on_accent.clone(),
                on_action: parse_simple_action(&on_k),
                off_label: if off_l.is_empty() { format!("{label}: ВЫКЛ") } else { off_l },
                off_icon: self.toggle_off_icon.clone(),
                off_accent: self.toggle_off_accent.clone(),
                off_action: parse_simple_action(&off_k),
            }
        } else {
            target_string_to_action(self.draft_kind, &target)
        };

        let mut cfg = self.hub.snapshot_config();
        let mut updated = false;
        for page in &mut cfg.pages {
            for btn in &mut page.buttons {
                if btn.id == selected_id {
                    btn.label = label.clone();
                    btn.icon = self.draft_icon.clone();
                    btn.badge = if badge.is_empty() {
                        action.kind_label().into()
                    } else {
                        badge.clone()
                    };
                    btn.accent = self.draft_accent.clone();
                    btn.action = action.clone();
                    updated = true;
                }
            }
        }

        if updated {
            self.hub.update_config(cfg);
            self.status_banner = Some((true, format!("Сохранено: {label}")));
            cx.notify();
        }
    }

    fn add_preset_to_active_page(
        &mut self,
        preset: &PresetItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut cfg = self.hub.snapshot_config();
        if self.active_page_idx >= cfg.pages.len() {
            return;
        }
        let btn = preset.to_button();
        cfg.pages[self.active_page_idx].buttons.push(btn.clone());
        let page_name = cfg.pages[self.active_page_idx].name.clone();
        self.hub.update_config(cfg);
        self.load_button_into_editor(&btn, window, cx);
        self.status_banner = Some((
            true,
            format!("«{}» добавлено на страницу «{}»", preset.title, page_name),
        ));
        cx.notify();
    }

    fn add_template_page(
        &mut self,
        name: &str,
        icon: &str,
        ids: &[&str],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut cfg = self.hub.snapshot_config();
        let page = build_page_from_template(name, icon, ids);
        cfg.pages.push(page);
        let new_idx = cfg.pages.len() - 1;
        self.hub.update_config(cfg);
        self.select_page(new_idx, window, cx);
        self.status_banner = Some((true, format!("Добавлена готовая страница «{name}»")));
        cx.notify();
    }

    fn add_blank_button(&mut self, as_toggle: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut cfg = self.hub.snapshot_config();
        if self.active_page_idx >= cfg.pages.len() {
            return;
        }
        let suffix = chrono::Local::now().timestamp_millis() % 1_000_000;
        let btn = if as_toggle {
            DeckButton {
                id: format!("toggle_{suffix}"),
                label: "Переключатель".into(),
                icon: "mic".into(),
                badge: "TOGGLE".into(),
                accent: "#5E6AD2".into(),
                action: ButtonAction::Toggle {
                    on_label: "Выключено".into(),
                    on_icon: "mic-off".into(),
                    on_accent: "#EF4444".into(),
                    on_action: SimpleAction::Hotkey { keys: "Ctrl+Shift+M".into() },
                    off_label: "Включено".into(),
                    off_icon: "mic".into(),
                    off_accent: "#10B981".into(),
                    off_action: SimpleAction::Hotkey { keys: "Ctrl+Shift+M".into() },
                },
            }
        } else {
            DeckButton {
                id: format!("btn_{suffix}"),
                label: "Новая кнопка".into(),
                icon: "zap".into(),
                badge: "WEB".into(),
                accent: "#5E6AD2".into(),
                action: ButtonAction::OpenUrl {
                    url: "https://www.youtube.com".into(),
                },
            }
        };
        cfg.pages[self.active_page_idx].buttons.push(btn.clone());
        self.hub.update_config(cfg);
        self.load_button_into_editor(&btn, window, cx);
        cx.notify();
    }

    fn move_selected_button(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(selected_id) = self.selected_button_id.clone() else { return };
        let mut cfg = self.hub.snapshot_config();
        let Some(page) = cfg.pages.get_mut(self.active_page_idx) else { return };
        let Some(pos) = page.buttons.iter().position(|b| b.id == selected_id) else { return };
        let new_pos = pos as isize + delta;
        if new_pos < 0 || new_pos >= page.buttons.len() as isize {
            return;
        }
        page.buttons.swap(pos, new_pos as usize);
        self.hub.update_config(cfg);
        cx.notify();
    }

    fn delete_selected_button(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(selected_id) = self.selected_button_id.clone() else { return };
        let mut cfg = self.hub.snapshot_config();
        for page in &mut cfg.pages {
            page.buttons.retain(|b| b.id != selected_id);
        }
        self.hub.update_config(cfg.clone());
        let next = cfg
            .pages
            .get(self.active_page_idx)
            .and_then(|p| p.buttons.first())
            .cloned();
        if let Some(btn) = next {
            self.load_button_into_editor(&btn, window, cx);
        } else {
            self.selected_button_id = None;
        }
        self.status_banner = Some((true, "Кнопка удалена".into()));
        cx.notify();
    }

    fn add_new_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut cfg = self.hub.snapshot_config();
        let num = cfg.pages.len() + 1;
        cfg.pages.push(DeckPage {
            id: format!("page_{num}"),
            name: format!("Страница {num}"),
            icon: "layers".into(),
            columns: 3,
            buttons: vec![],
        });
        let new_idx = cfg.pages.len() - 1;
        self.hub.update_config(cfg);
        self.select_page(new_idx, window, cx);
    }

    fn set_page_columns(&mut self, cols: usize, cx: &mut Context<Self>) {
        let mut cfg = self.hub.snapshot_config();
        if let Some(page) = cfg.pages.get_mut(self.active_page_idx) {
            page.columns = cols;
            self.hub.update_config(cfg);
            cx.notify();
        }
    }

    fn set_preferred_ip(&mut self, ip: String, cx: &mut Context<Self>) {
        let mut cfg = self.hub.snapshot_config();
        cfg.preferred_ip = Some(ip.clone());
        self.hub.update_config(cfg);
        self.hub.refresh_connection(false);
        self.status_banner = Some((true, format!("Выбран адаптер: {ip}")));
        cx.notify();
    }

    fn save_app_settings(&mut self, cx: &mut Context<Self>) {
        let mut cfg = self.hub.snapshot_config();
        cfg.recorder.output_dir = self.rec_dir_input.read(cx).value().trim().to_string();
        let host = self.obs_host_input.read(cx).value().trim().to_string();
        if !host.is_empty() {
            cfg.obs.host = host;
        }
        if let Ok(port) = self.obs_port_input.read(cx).value().trim().parse::<u16>() {
            cfg.obs.port = port;
        }
        cfg.obs.password = self.obs_pass_input.read(cx).value().to_string();
        self.hub.update_config(cfg);
        self.status_banner = Some((true, "Настройки рекордера и OBS сохранены".into()));
        cx.notify();
    }

    fn test_trigger(&mut self, button_id: String, cx: &mut Context<Self>) {
        let hub = self.hub.clone();
        cx.background_executor()
            .spawn(async move {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                if let Ok(rt) = rt {
                    let _ = rt.block_on(hub.trigger_button(&button_id, "PC"));
                }
            })
            .detach();
        cx.notify();
    }

    fn trigger_usb_bridge(&mut self, open_on_phone: bool, cx: &mut Context<Self>) {
        let port = self.hub.snapshot_config().port;
        let res = if open_on_phone {
            open_deck_on_android_usb(port)
        } else {
            setup_adb_reverse(port)
        };
        match res {
            Ok(msg) => {
                self.hub.refresh_connection(true);
                self.hub.push_log("USB", "USB-мост", true, msg.clone());
                self.status_banner = Some((true, msg));
            }
            Err(err) => {
                self.hub.refresh_connection(false);
                let msg = err.to_string();
                self.hub.push_log("USB", "USB-мост", false, msg.clone());
                self.status_banner = Some((false, msg));
            }
        }
        cx.notify();
    }

    fn render_titlebar(
        &self,
        cfg: &DeckConfig,
        pal: CalmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let conn = self.hub.snapshot_connection();
        let tel = self.hub.snapshot_telemetry();
        let clients = self.hub.connected_clients.load(Ordering::Relaxed);
        let ip_label = conn.wifi_ip.clone().unwrap_or_else(|| "127.0.0.1".into());
        let rec_label = if tel.recording_active {
            format!("● Стоп {}", format_duration(tel.recording_seconds))
        } else {
            "Запись экрана".into()
        };

        TitleBar::new()
            .bg(rgb(pal.surface))
            .border_b_1()
            .border_color(rgba(pal.border_subtle))
            .child(
                div()
                    .flex_1()
                    .pr_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .size(px(22.0))
                                    .rounded(px(6.0))
                                    .bg(rgb(pal.accent))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(lucide_svg("layout-grid", 13.0, pal.accent_text)),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(rgb(pal.text))
                                    .child("VeltDeck"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.text_muted))
                                    .child("1.0"),
                            ),
                    )
                    .child(
                        // Calm live telemetry & network status strip
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.text_muted))
                                    .child(format!(
                                        "CPU {}% · RAM {}% ({:.1}/{:.0} ГБ)",
                                        tel.cpu_percent,
                                        tel.ram_percent,
                                        tel.ram_used_gb,
                                        tel.ram_total_gb
                                    )),
                            )
                            .child(status_dot_pill(
                                pal,
                                if clients > 0 { pal.success } else { pal.text_muted },
                                if clients > 0 {
                                    format!("Android ({clients})")
                                } else {
                                    format!("LAN {ip_label}")
                                },
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("tb-rec-toggle")
                                    .h(px(24.0))
                                    .px_2()
                                    .rounded(px(7.0))
                                    .cursor_pointer()
                                    .bg(if tel.recording_active {
                                        rgb(pal.danger)
                                    } else {
                                        rgb(pal.card)
                                    })
                                    .border_1()
                                    .border_color(if tel.recording_active {
                                        rgb(pal.danger)
                                    } else {
                                        rgba(pal.border)
                                    })
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(if tel.recording_active {
                                        rgb(0xFFFFFF)
                                    } else {
                                        rgb(pal.text)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        match this.hub.toggle_screen_recording_now("STUDIO") {
                                            Ok(m) => this.status_banner = Some((true, m)),
                                            Err(e) => this.status_banner = Some((false, e)),
                                        }
                                        cx.notify();
                                    }))
                                    .child(lucide_svg(
                                        "circle-dot",
                                        12.0,
                                        if tel.recording_active { 0xFFFFFF } else { pal.danger },
                                    ))
                                    .child(rec_label),
                            )
                            .child(
                                div()
                                    .id("tb-theme-toggle")
                                    .h(px(24.0))
                                    .px_2()
                                    .rounded(px(7.0))
                                    .cursor_pointer()
                                    .bg(rgb(pal.card))
                                    .border_1()
                                    .border_color(rgba(pal.border))
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .text_xs()
                                    .text_color(rgb(pal.text_muted))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_theme(window, cx);
                                    }))
                                    .child(lucide_svg(
                                        if cfg.theme == DeckTheme::Dark { "sun" } else { "moon" },
                                        12.0,
                                        pal.text_muted,
                                    ))
                                    .child(cfg.theme.label()),
                            ),
                    ),
            )
    }

    fn render_sidebar(
        &self,
        cfg: &DeckConfig,
        pal: CalmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tel = self.hub.snapshot_telemetry();

        div()
            .w(px(236.0))
            .h_full()
            .bg(rgb(pal.surface))
            .border_r_1()
            .border_color(rgba(pal.border_subtle))
            .p_3()
            .flex()
            .flex_col()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        // Primary Navigation (Linear style)
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(self.nav_item("nav-deck", "layout-grid", "Пульт", MainView::Deck, pal, cx))
                            .child(self.nav_item("nav-presets", "sparkles", "Пресеты (58)", MainView::Presets, pal, cx))
                            .child(self.nav_item("nav-settings", "settings", "Настройки и QR", MainView::Settings, pal, cx)),
                    )
                    .child(div().h(px(1.0)).bg(rgba(pal.border_subtle)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .px_2()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(section_label("СТРАНИЦЫ", pal))
                                    .child(
                                        div()
                                            .id("btn-add-page")
                                            .px_2()
                                            .py(px(2.0))
                                            .rounded(px(6.0))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(rgb(pal.card_hover)))
                                            .text_xs()
                                            .text_color(rgb(pal.text_muted))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.add_new_page(window, cx);
                                            }))
                                            .child("+"),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .children(cfg.pages.iter().enumerate().map(|(idx, page)| {
                                        let is_active = self.view == MainView::Deck && idx == self.active_page_idx;
                                        let count = page.buttons.len();
                                        let name = page.name.clone();
                                        let icon = page.icon.clone();
                                        div()
                                            .id(SharedString::from(format!("page-nav-{idx}")))
                                            .px_2()
                                            .py(px(7.0))
                                            .rounded(px(8.0))
                                            .cursor_pointer()
                                            .bg(if is_active {
                                                rgb(pal.card_selected)
                                            } else {
                                                rgba(0x00000000)
                                            })
                                            .hover(|s| s.bg(rgb(pal.card_hover)))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.select_page(idx, window, cx);
                                            }))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(lucide_svg(
                                                        &icon,
                                                        15.0,
                                                        if is_active { pal.accent } else { pal.text_muted },
                                                    ))
                                                    .child(
                                                        div()
                                                            .text_sm()
                                                            .font_medium()
                                                            .text_color(if is_active {
                                                                rgb(pal.text)
                                                            } else {
                                                                rgb(pal.text_muted)
                                                            })
                                                            .child(name),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(pal.text_muted))
                                                    .child(format!("{count}")),
                                            )
                                    })),
                            ),
                    ),
            )
            .child(
                // Clean Live Hardware Status Mini-Card
                div()
                    .p_3()
                    .rounded(px(12.0))
                    .bg(rgb(pal.card))
                    .border_1()
                    .border_color(rgba(pal.border_subtle))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(lucide_svg(
                                        if tel.mic_muted { "mic-off" } else { "mic" },
                                        14.0,
                                        if tel.mic_muted { pal.danger } else { pal.success },
                                    ))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(rgb(pal.text))
                                            .child(if tel.mic_muted { "Микрофон выкл" } else { "Микрофон вкл" }),
                                    ),
                            )
                            .child(
                                div()
                                    .id("sb-quick-mic")
                                    .px_2()
                                    .py(px(2.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .bg(rgb(pal.bg))
                                    .border_1()
                                    .border_color(rgba(pal.border))
                                    .text_xs()
                                    .text_color(rgb(pal.text_muted))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let _ = audio::toggle_mic_mute();
                                        this.hub.broadcast_telemetry_now();
                                        cx.notify();
                                    }))
                                    .child("Перекл."),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(lucide_svg(
                                        if tel.speaker_muted { "volume-x" } else { "volume-2" },
                                        14.0,
                                        if tel.speaker_muted { pal.danger } else { pal.text_muted },
                                    ))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.text_muted))
                                            .child(if tel.speaker_muted {
                                                "Звук выкл".into()
                                            } else {
                                                format!("Громкость {}%", tel.speaker_volume)
                                            }),
                                    ),
                            ),
                    ),
            )
    }

    fn nav_item(
        &self,
        id: &'static str,
        icon: &'static str,
        label: &'static str,
        target: MainView,
        pal: CalmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.view == target;
        div()
            .id(id)
            .px_2()
            .py(px(8.0))
            .rounded(px(8.0))
            .cursor_pointer()
            .bg(if active { rgb(pal.card_selected) } else { rgba(0x00000000) })
            .hover(|s| s.bg(rgb(pal.card_hover)))
            .flex()
            .items_center()
            .gap_2()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.view = target;
                cx.notify();
            }))
            .child(lucide_svg(icon, 16.0, if active { pal.accent } else { pal.text_muted }))
            .child(
                div()
                    .text_sm()
                    .font_medium()
                    .text_color(if active { rgb(pal.text) } else { rgb(pal.text_muted) })
                    .child(label),
            )
    }

    fn render_deck_view(
        &self,
        cfg: &DeckConfig,
        pal: CalmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let page = cfg.pages.get(self.active_page_idx);
        let cols = page.map(|p| p.columns.clamp(2, 4)).unwrap_or(3);
        let tel = self.hub.snapshot_telemetry();
        let toggles = self.hub.snapshot_toggles();
        let activity = self.hub.snapshot_activity();

        let rows: Vec<Vec<DeckButton>> = page
            .map(|p| p.buttons.chunks(cols).map(|c| c.to_vec()).collect())
            .unwrap_or_default();

        div()
            .flex_1()
            .h_full()
            .flex()
            .flex_row()
            .child(
                // Center Deck Stage
                div()
                    .flex_1()
                    .h_full()
                    .bg(rgb(pal.bg))
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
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
                                            .text_lg()
                                            .font_semibold()
                                            .text_color(rgb(pal.text))
                                            .child(
                                                page.map(|p| p.name.clone())
                                                    .unwrap_or_else(|| "Пульт".into()),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .p(px(2.0))
                                            .rounded(px(8.0))
                                            .bg(rgb(pal.surface))
                                            .border_1()
                                            .border_color(rgba(pal.border_subtle))
                                            .children([2usize, 3, 4].into_iter().map(|c| {
                                                let active = cols == c;
                                                div()
                                                    .id(SharedString::from(format!("cols-{c}")))
                                                    .px_2()
                                                    .py(px(3.0))
                                                    .rounded(px(6.0))
                                                    .cursor_pointer()
                                                    .bg(if active {
                                                        rgb(pal.card_selected)
                                                    } else {
                                                        rgba(0x00000000)
                                                    })
                                                    .text_xs()
                                                    .font_medium()
                                                    .text_color(if active {
                                                        rgb(pal.text)
                                                    } else {
                                                        rgb(pal.text_muted)
                                                    })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.set_page_columns(c, cx);
                                                    }))
                                                    .child(format!("{c} кол."))
                                            })),
                                    )
                                    .child(
                                        calm_btn("btn-new-btn", "+ Кнопка", pal).on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.add_blank_button(false, window, cx);
                                            }),
                                        ),
                                    )
                                    .child(
                                        calm_btn("btn-new-toggle", "+ Переключатель", pal)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.add_blank_button(true, window, cx);
                                            })),
                                    )
                                    .child(
                                        primary_btn("btn-open-presets", "Пресеты (58)", pal)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.view = MainView::Presets;
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .when_some(self.status_banner.clone(), |el, (ok, text)| {
                        el.child(status_banner_el(ok, text, pal))
                    })
                    .child(
                        // Calm Grid Surface
                        div()
                            .flex_1()
                            .p_4()
                            .rounded(px(18.0))
                            .bg(rgb(pal.surface))
                            .border_1()
                            .border_color(rgba(pal.border_subtle))
                            .flex()
                            .flex_col()
                            .gap_3()
                            .when(rows.is_empty(), |el| {
                                el.items_center().justify_center().child(
                                    div()
                                        .text_sm()
                                        .text_color(rgb(pal.text_muted))
                                        .child("На странице пока нет кнопок — добавьте из «Пресетов (58)»"),
                                )
                            })
                            .children(rows.into_iter().enumerate().map(|(row_idx, row)| {
                                div()
                                    .id(SharedString::from(format!("deck-row-{row_idx}")))
                                    .flex_1()
                                    .flex()
                                    .flex_row()
                                    .gap_3()
                                    .children(row.into_iter().map(|btn| {
                                        let is_selected = self
                                            .selected_button_id
                                            .as_deref()
                                            == Some(btn.id.as_str());

                                        // Compute live visual state (OS mic/speaker, ScreenRecord timer, or Toggle ON/OFF)
                                        let (disp_label, disp_icon, disp_accent_hex, disp_badge, is_alert) =
                                            resolve_button_live_view(&btn, &tel, &toggles);
                                        let accent_rgb = parse_hex_color(&disp_accent_hex)
                                            .unwrap_or(pal.accent);
                                        let btn_click = btn.clone();
                                        let btn_id_test = btn.id.clone();

                                        div()
                                            .id(SharedString::from(format!("key-{}", btn.id)))
                                            .flex_1()
                                            .min_h(px(108.0))
                                            .p_3()
                                            .rounded(px(14.0))
                                            .cursor_pointer()
                                            .bg(if is_selected {
                                                rgb(pal.card_selected)
                                            } else {
                                                rgb(pal.card)
                                            })
                                            .border_1()
                                            .border_color(if is_alert {
                                                rgb(pal.danger)
                                            } else if is_selected {
                                                rgb(pal.accent)
                                            } else {
                                                rgba(pal.border)
                                            })
                                            .hover(|s| s.bg(rgb(pal.card_hover)))
                                            .flex()
                                            .flex_col()
                                            .justify_between()
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.load_button_into_editor(&btn_click, window, cx);
                                                cx.notify();
                                            }))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "test-btn-{}",
                                                                btn.id
                                                            )))
                                                            .size(px(24.0))
                                                            .rounded(px(6.0))
                                                            .bg(rgb(pal.bg))
                                                            .border_1()
                                                            .border_color(rgba(pal.border_subtle))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    cx.stop_propagation();
                                                                    this.test_trigger(
                                                                        btn_id_test.clone(),
                                                                        cx,
                                                                    );
                                                                },
                                                            ))
                                                            .child(lucide_svg("play", 11.0, pal.text_muted)),
                                                    )
                                                    .child(
                                                        div()
                                                            .px_2()
                                                            .py(px(2.0))
                                                            .rounded(px(6.0))
                                                            .bg(if is_alert {
                                                                rgba(0xEF444424)
                                                            } else {
                                                                rgb(pal.bg)
                                                            })
                                                            .text_xs()
                                                            .text_color(if is_alert {
                                                                rgb(pal.danger)
                                                            } else {
                                                                rgb(pal.text_muted)
                                                            })
                                                            .child(disp_badge),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .size(px(40.0))
                                                            .rounded(px(11.0))
                                                            .bg(tint_rgba(accent_rgb, if pal.is_dark { 0x22 } else { 0x1A }))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .child(lucide_svg(&disp_icon, 20.0, accent_rgb)),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_sm()
                                                            .font_medium()
                                                            .text_color(rgb(pal.text))
                                                            .child(disp_label),
                                                    ),
                                            )
                                            .child(div().h(px(2.0)))
                                    }))
                            })),
                    )
                    .child(
                        // Minimal Activity Log
                        div()
                            .px_3()
                            .py_2()
                            .rounded(px(12.0))
                            .bg(rgb(pal.surface))
                            .border_1()
                            .border_color(rgba(pal.border_subtle))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(activity.into_iter().take(2).map(|entry| {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .text_xs()
                                    .child(div().text_color(rgb(pal.text_muted)).child(entry.time))
                                    .child(
                                        div()
                                            .font_medium()
                                            .text_color(if entry.ok {
                                                rgb(pal.text)
                                            } else {
                                                rgb(pal.danger)
                                            })
                                            .child(entry.label),
                                    )
                                    .child(div().text_color(rgb(pal.text_muted)).child(entry.detail))
                            })),
                    ),
            )
            .child(self.render_inspector_panel(pal, cx))
    }

    fn render_inspector_panel(
        &self,
        pal: CalmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(selected_id) = self.selected_button_id.clone() else {
            return div()
                .w(px(356.0))
                .h_full()
                .bg(rgb(pal.surface))
                .border_l_1()
                .border_color(rgba(pal.border_subtle))
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(rgb(pal.text_muted))
                .child("Выберите кнопку для редактирования");
        };

        let is_toggle = self.draft_kind == DraftActionKind::Toggle;
        let regular_kinds = [
            DraftActionKind::App,
            DraftActionKind::Url,
            DraftActionKind::Hotkey,
            DraftActionKind::ScreenRecord,
            DraftActionKind::SystemMicMute,
            DraftActionKind::SystemSpeakerMute,
            DraftActionKind::Media,
            DraftActionKind::Obs,
            DraftActionKind::Sound,
            DraftActionKind::Command,
        ];
        let accent_u32 = parse_hex_color(&self.draft_accent).unwrap_or(pal.accent);

        div()
            .w(px(356.0))
            .h_full()
            .bg(rgb(pal.surface))
            .border_l_1()
            .border_color(rgba(pal.border_subtle))
            .p_4()
            .flex()
            .flex_col()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        // Header: Mode Switcher (Regular vs Toggle Switch) + Reorder
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .p(px(2.0))
                                    .rounded(px(8.0))
                                    .bg(rgb(pal.bg))
                                    .border_1()
                                    .border_color(rgba(pal.border_subtle))
                                    .flex()
                                    .gap_1()
                                    .child(
                                        div()
                                            .id("mode-regular")
                                            .px_2()
                                            .py(px(4.0))
                                            .rounded(px(6.0))
                                            .cursor_pointer()
                                            .bg(if !is_toggle { rgb(pal.card_selected) } else { rgba(0x00000000) })
                                            .text_xs()
                                            .font_medium()
                                            .text_color(if !is_toggle { rgb(pal.text) } else { rgb(pal.text_muted) })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if this.draft_kind == DraftActionKind::Toggle {
                                                    this.draft_kind = DraftActionKind::Hotkey;
                                                }
                                                cx.notify();
                                            }))
                                            .child("Кнопка"),
                                    )
                                    .child(
                                        div()
                                            .id("mode-toggle")
                                            .px_2()
                                            .py(px(4.0))
                                            .rounded(px(6.0))
                                            .cursor_pointer()
                                            .bg(if is_toggle { rgb(pal.card_selected) } else { rgba(0x00000000) })
                                            .text_xs()
                                            .font_medium()
                                            .text_color(if is_toggle { rgb(pal.text) } else { rgb(pal.text_muted) })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.draft_kind = DraftActionKind::Toggle;
                                                cx.notify();
                                            }))
                                            .child("Переключатель"),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_1()
                                    .child(calm_btn("mv-l", "←", pal).on_click(cx.listener(|this, _, _, cx| {
                                        this.move_selected_button(-1, cx);
                                    })))
                                    .child(calm_btn("mv-r", "→", pal).on_click(cx.listener(|this, _, _, cx| {
                                        this.move_selected_button(1, cx);
                                    }))),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(div().flex_1().child(field_block("Название", Input::new(&self.label_input), pal)))
                            .child(div().w(px(100.0)).child(field_block("Метка", Input::new(&self.badge_input), pal))),
                    )
                    .when(!is_toggle, |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(section_label("ДЕЙСТВИЕ", pal))
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap_1()
                                        .children(regular_kinds.into_iter().map(|kind| {
                                            let active = self.draft_kind == kind;
                                            div()
                                                .id(SharedString::from(format!("kind-{}", kind.label())))
                                                .px_2()
                                                .py(px(4.0))
                                                .rounded(px(7.0))
                                                .cursor_pointer()
                                                .bg(if active { rgb(pal.card_selected) } else { rgb(pal.bg) })
                                                .border_1()
                                                .border_color(if active { rgb(pal.accent) } else { rgba(pal.border_subtle) })
                                                .text_xs()
                                                .text_color(if active { rgb(pal.text) } else { rgb(pal.text_muted) })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.draft_kind = kind;
                                                    cx.notify();
                                                }))
                                                .child(kind.label())
                                        })),
                                ),
                        )
                        .when(self.draft_kind.needs_target_input(), |inner| {
                            inner.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(field_block("Параметр", Input::new(&self.target_input), pal))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(pal.text_muted))
                                            .child(self.draft_kind.target_hint()),
                                    ),
                            )
                        })
                        .when(!self.draft_kind.needs_target_input(), |inner| {
                            inner.child(
                                div()
                                    .p_2()
                                    .rounded(px(8.0))
                                    .bg(rgb(pal.bg))
                                    .text_xs()
                                    .text_color(rgb(pal.text_muted))
                                    .child(self.draft_kind.target_hint()),
                            )
                        })
                    })
                    .when(is_toggle, |el| {
                        el.child(
                            div()
                                .p_3()
                                .rounded(px(12.0))
                                .bg(rgb(pal.bg))
                                .border_1()
                                .border_color(rgba(pal.border_subtle))
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(section_label("СОСТОЯНИЕ 1 (ВКЛ / АКТИВНО)", pal))
                                .child(Input::new(&self.toggle_on_label))
                                .child(Input::new(&self.toggle_on_keys))
                                .child(div().h(px(1.0)).my_1().bg(rgba(pal.border_subtle)))
                                .child(section_label("СОСТОЯНИЕ 2 (ВЫКЛ / ОБЫЧНО)", pal))
                                .child(Input::new(&self.toggle_off_label))
                                .child(Input::new(&self.toggle_off_keys))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(pal.text_muted))
                                        .child("Укажите хоткей (например Ctrl+Shift+M для Discord), URL (https://…) или команду"),
                                ),
                        )
                    })
                    .child(
                        // Compact Clean Vector Icon Picker
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(section_label("ИКОНКА", pal))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_1()
                                    .children(ICON_CATALOG.iter().take(24).map(|(key, _)| {
                                        let active = self.draft_icon == *key;
                                        let key_owned = (*key).to_string();
                                        div()
                                            .id(SharedString::from(format!("ic-{key}")))
                                            .size(px(30.0))
                                            .rounded(px(7.0))
                                            .cursor_pointer()
                                            .bg(if active { rgb(pal.card_selected) } else { rgb(pal.bg) })
                                            .border_1()
                                            .border_color(if active { rgb(accent_u32) } else { rgba(pal.border_subtle) })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.draft_icon = key_owned.clone();
                                                cx.notify();
                                            }))
                                            .child(lucide_svg(
                                                key,
                                                15.0,
                                                if active { accent_u32 } else { pal.text_muted },
                                            ))
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(section_label("АКЦЕНТ", pal))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .children(ACCENT_PALETTE.iter().map(|(hex, _)| {
                                        let c = parse_hex_color(hex).unwrap_or(pal.accent);
                                        let selected = self.draft_accent.eq_ignore_ascii_case(hex);
                                        let hex_owned = (*hex).to_string();
                                        div()
                                            .id(SharedString::from(format!("sw-{hex}")))
                                            .size(px(22.0))
                                            .rounded_full()
                                            .cursor_pointer()
                                            .bg(rgb(c))
                                            .border_2()
                                            .border_color(if selected { rgb(pal.text) } else { rgba(0x00000000) })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.draft_accent = hex_owned.clone();
                                                cx.notify();
                                            }))
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .pt_3()
                    .border_t_1()
                    .border_color(rgba(pal.border_subtle))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        primary_btn("btn-save-key", "Сохранить и синхронизировать", pal)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_selected_button(cx);
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div().flex_1().child(
                                    calm_btn("btn-test-key", "Выполнить тест", pal).on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            this.test_trigger(selected_id.clone(), cx);
                                        }),
                                    ),
                                ),
                            )
                            .child(
                                div()
                                    .id("btn-del-key")
                                    .h(px(30.0))
                                    .px_3()
                                    .rounded(px(8.0))
                                    .cursor_pointer()
                                    .bg(rgba(0xEF44441A))
                                    .border_1()
                                    .border_color(rgba(0xEF444444))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(rgb(pal.danger))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.delete_selected_button(window, cx);
                                    }))
                                    .child("Удалить"),
                            ),
                    ),
            )
    }

    fn render_presets_view(&self, pal: CalmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.preset_search.read(cx).value().trim().to_ascii_lowercase();
        let all = all_presets();
        let filtered: Vec<PresetItem> = all
            .into_iter()
            .filter(|p| {
                let cat_ok = self.preset_category == "Все" || p.category == self.preset_category;
                let q_ok = query.is_empty()
                    || p.title.to_ascii_lowercase().contains(&query)
                    || p.subtitle.to_ascii_lowercase().contains(&query)
                    || p.category.to_ascii_lowercase().contains(&query);
                cat_ok && q_ok
            })
            .collect();

        let rows: Vec<Vec<PresetItem>> = filtered.chunks(3).map(|c| c.to_vec()).collect();
        let templates = page_templates();

        div()
            .id("presets-scroll")
            .flex_1()
            .h_full()
            .overflow_y_scroll()
            .bg(rgb(pal.bg))
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_lg()
                                    .font_semibold()
                                    .text_color(rgb(pal.text))
                                    .child("Библиотека пресетов"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(pal.text_muted))
                                    .child("58 готовых кнопок и переключателей — добавляй на пульт в один клик"),
                            ),
                    )
                    .child(div().w(px(280.0)).child(Input::new(&self.preset_search))),
            )
            .when_some(self.status_banner.clone(), |el, (ok, text)| {
                el.child(status_banner_el(ok, text, pal))
            })
            .child(
                // Full Page Templates Bar
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(section_label("ГОТОВЫЕ СТРАНИЦЫ (ДОБАВИТЬ ЦЕЛИКОМ)", pal))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .children(templates.into_iter().map(|(name, icon, ids)| {
                                div()
                                    .id(SharedString::from(format!("tpl-{name}")))
                                    .px_3()
                                    .py_2()
                                    .rounded(px(10.0))
                                    .cursor_pointer()
                                    .bg(rgb(pal.card))
                                    .border_1()
                                    .border_color(rgba(pal.border))
                                    .hover(|s| s.bg(rgb(pal.card_hover)))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.add_template_page(name, icon, &ids, window, cx);
                                    }))
                                    .child(lucide_svg(icon, 15.0, pal.accent))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(rgb(pal.text))
                                            .child(format!("+ Страница «{name}»")),
                                    )
                            })),
                    ),
            )
            .child(
                // Category Filter Tabs
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(PRESET_CATEGORIES.iter().map(|&cat| {
                        let active = self.preset_category == cat;
                        div()
                            .id(SharedString::from(format!("cat-{cat}")))
                            .px_3()
                            .py(px(5.0))
                            .rounded(px(8.0))
                            .cursor_pointer()
                            .bg(if active { rgb(pal.accent) } else { rgb(pal.surface) })
                            .border_1()
                            .border_color(if active { rgb(pal.accent) } else { rgba(pal.border_subtle) })
                            .text_xs()
                            .font_medium()
                            .text_color(if active { rgb(pal.accent_text) } else { rgb(pal.text_muted) })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.preset_category = cat;
                                cx.notify();
                            }))
                            .child(cat)
                    })),
            )
            .child(
                // 3-Column Preset Cards
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(rows.into_iter().enumerate().map(|(r_idx, row)| {
                        div()
                            .id(SharedString::from(format!("prow-{r_idx}")))
                            .flex()
                            .flex_row()
                            .gap_2()
                            .children(row.into_iter().map(|preset| {
                                let acc = parse_hex_color(preset.accent).unwrap_or(pal.accent);
                                let preset_click = preset.clone();
                                div()
                                    .id(SharedString::from(preset.id))
                                    .flex_1()
                                    .p_3()
                                    .rounded(px(12.0))
                                    .bg(rgb(pal.card))
                                    .border_1()
                                    .border_color(rgba(pal.border_subtle))
                                    .hover(|s| s.bg(rgb(pal.card_hover)))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_3()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_3()
                                            .child(
                                                div()
                                                    .size(px(36.0))
                                                    .rounded(px(9.0))
                                                    .bg(tint_rgba(acc, if pal.is_dark { 0x22 } else { 0x18 }))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .child(lucide_svg(preset.icon, 18.0, acc)),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .child(
                                                        div()
                                                            .text_sm()
                                                            .font_medium()
                                                            .text_color(rgb(pal.text))
                                                            .child(preset.title),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(rgb(pal.text_muted))
                                                            .child(preset.subtitle),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("add-{}", preset.id)))
                                            .px_2()
                                            .py(px(5.0))
                                            .rounded(px(7.0))
                                            .cursor_pointer()
                                            .bg(rgb(pal.bg))
                                            .border_1()
                                            .border_color(rgba(pal.border))
                                            .hover(|s| s.border_color(rgb(pal.accent)))
                                            .text_xs()
                                            .font_medium()
                                            .text_color(rgb(pal.text))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.add_preset_to_active_page(&preset_click, window, cx);
                                            }))
                                            .child("+ Добавить"),
                                    )
                            }))
                    })),
            )
    }

    fn render_settings_view(
        &self,
        cfg: &DeckConfig,
        pal: CalmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let conn = self.hub.snapshot_connection();
        let qr = QrMatrix::generate(&conn.wifi_url).ok();
        let caps = self.hub.recorder.capabilities();
        let (rec_active, rec_secs) = self.hub.recorder.status();
        let rec_dir_resolved = resolve_output_dir(&cfg.recorder.output_dir);

        div()
            .id("settings-scroll")
            .flex_1()
            .h_full()
            .overflow_y_scroll()
            .bg(rgb(pal.bg))
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .text_lg()
                    .font_semibold()
                    .text_color(rgb(pal.text))
                    .child("Настройки и подключение"),
            )
            .when_some(self.status_banner.clone(), |el, (ok, text)| {
                el.child(status_banner_el(ok, text, pal))
            })
            .child(
                // Two-column clean Settings Grid
                div()
                    .flex()
                    .flex_row()
                    .gap_4()
                    .child(
                        // Left Column: Android Connection (QR + LAN Adapter + USB)
                        div()
                            .flex_1()
                            .p_4()
                            .rounded(px(14.0))
                            .bg(rgb(pal.surface))
                            .border_1()
                            .border_color(rgba(pal.border_subtle))
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(section_label("ПОДКЛЮЧЕНИЕ ANDROID (WI-FI / USB)", pal))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_4()
                                    .when_some(qr, |el, m| el.child(render_qr_code(&m)))
                                    .child(
                                        div()
                                            .flex_1()
                                            .flex()
                                            .flex_col()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_medium()
                                                    .text_color(rgb(pal.text))
                                                    .child("Wi-Fi / LAN адрес"),
                                            )
                                            .child(
                                                div()
                                                    .px_2()
                                                    .py_1()
                                                    .rounded(px(7.0))
                                                    .bg(rgb(pal.bg))
                                                    .text_xs()
                                                    .text_color(rgb(pal.accent))
                                                    .child(conn.wifi_url.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(pal.text_muted))
                                                    .child(conn.usb_status_note.clone()),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .gap_2()
                                                    .child(
                                                        calm_btn("st-usb-bridge", "USB-мост", pal)
                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                this.trigger_usb_bridge(false, cx);
                                                            })),
                                                    )
                                                    .child(
                                                        primary_btn("st-usb-open", "Открыть по USB", pal)
                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                this.trigger_usb_bridge(true, cx);
                                                            })),
                                                    ),
                                            ),
                                    ),
                            )
                            .when(!conn.lan_candidates.is_empty(), |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(section_label("СЕТЕВОЙ АДАПТЕР ПК", pal))
                                        .children(conn.lan_candidates.iter().take(4).map(|c| {
                                            let active = conn.wifi_ip.as_deref() == Some(c.ip.as_str());
                                            let ip_click = c.ip.clone();
                                            let label = if c.is_vpn_or_virtual {
                                                format!("{} · {} (VPN)", c.iface, c.ip)
                                            } else {
                                                format!("{} · {}", c.iface, c.ip)
                                            };
                                            div()
                                                .id(SharedString::from(format!("st-lan-{}", c.ip)))
                                                .px_3()
                                                .py(px(6.0))
                                                .rounded(px(8.0))
                                                .cursor_pointer()
                                                .bg(if active { rgb(pal.card_selected) } else { rgb(pal.bg) })
                                                .border_1()
                                                .border_color(if active { rgb(pal.accent) } else { rgba(pal.border_subtle) })
                                                .text_xs()
                                                .text_color(if active { rgb(pal.text) } else { rgb(pal.text_muted) })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.set_preferred_ip(ip_click.clone(), cx);
                                                }))
                                                .child(label)
                                        })),
                                )
                            })
                            .child(div().h(px(1.0)).bg(rgba(pal.border_subtle)))
                            .child(section_label("СИСТЕМА WINDOWS И ANDROID", pal))
                            .child(
                                Switch::new("st-autostart")
                                    .label("Автозапуск VeltDeck вместе с Windows")
                                    .checked(self.autostart_enabled)
                                    .on_change(cx.listener(|this, checked, _, cx| {
                                        match audio::set_autostart(*checked) {
                                            Ok(_) => {
                                                this.autostart_enabled = *checked;
                                                this.status_banner = Some((
                                                    true,
                                                    if *checked {
                                                        "Автозапуск с Windows включён".into()
                                                    } else {
                                                        "Автозапуск с Windows выключен".into()
                                                    },
                                                ));
                                            }
                                            Err(e) => this.status_banner = Some((false, e.to_string())),
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Switch::new("st-keep-screen")
                                    .label("Android: «Всегда экран» по умолчанию")
                                    .checked(cfg.default_keep_screen_on)
                                    .on_change(cx.listener(|this, checked, _, cx| {
                                        let mut c = this.hub.snapshot_config();
                                        c.default_keep_screen_on = *checked;
                                        this.hub.update_config(c);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Switch::new("st-haptics")
                                    .label("Android: тактильная вибрация")
                                    .checked(cfg.haptics_enabled)
                                    .on_change(cx.listener(|this, checked, _, cx| {
                                        let mut c = this.hub.snapshot_config();
                                        c.haptics_enabled = *checked;
                                        this.hub.update_config(c);
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        // Right Column: Built-in Desktop Screen Recorder + OBS
                        div()
                            .flex_1()
                            .p_4()
                            .rounded(px(14.0))
                            .bg(rgb(pal.surface))
                            .border_1()
                            .border_color(rgba(pal.border_subtle))
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(section_label("ВСТРОЕННАЯ ЗАПИСЬ РАБОЧЕГО СТОЛА (MP4)", pal))
                            .child(
                                div()
                                    .p_3()
                                    .rounded(px(10.0))
                                    .bg(rgb(pal.bg))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_medium()
                                                    .text_color(rgb(pal.text))
                                                    .child(if caps.ffmpeg_available {
                                                        format!("Движок готов · кодек {}", caps.encoder_name)
                                                    } else {
                                                        "ffmpeg не найден (winget install Gyan.FFmpeg)".into()
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(pal.text_muted))
                                                    .child(format!("Папка: {}", rec_dir_resolved.display())),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap_2()
                                            .child(
                                                primary_btn(
                                                    "st-rec-now",
                                                    if rec_active { "Остановить" } else { "Начать запись" },
                                                    pal,
                                                )
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    match this.hub.toggle_screen_recording_now("SETTINGS") {
                                                        Ok(m) => this.status_banner = Some((true, m)),
                                                        Err(e) => this.status_banner = Some((false, e)),
                                                    }
                                                    cx.notify();
                                                })),
                                            ),
                                    ),
                            )
                            .when(rec_active, |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(rgb(pal.danger))
                                        .child(format!("● Идёт запись экрана: {}", format_duration(rec_secs))),
                                )
                            })
                            .child(
                                div()
                                    .flex()
                                    .gap_3()
                                    .child(
                                        div()
                                            .flex_1()
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(section_label("КАДРЫ (FPS)", pal))
                                            .child(
                                                div()
                                                    .flex()
                                                    .gap_1()
                                                    .children([30u32, 60u32].into_iter().map(|fps| {
                                                        let active = cfg.recorder.fps == fps;
                                                        div()
                                                            .id(SharedString::from(format!("fps-{fps}")))
                                                            .flex_1()
                                                            .py(px(6.0))
                                                            .rounded(px(8.0))
                                                            .cursor_pointer()
                                                            .bg(if active { rgb(pal.card_selected) } else { rgb(pal.bg) })
                                                            .border_1()
                                                            .border_color(if active { rgb(pal.accent) } else { rgba(pal.border_subtle) })
                                                            .flex()
                                                            .justify_center()
                                                            .text_xs()
                                                            .text_color(if active { rgb(pal.text) } else { rgb(pal.text_muted) })
                                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                                let mut c = this.hub.snapshot_config();
                                                                c.recorder.fps = fps;
                                                                this.hub.update_config(c);
                                                                cx.notify();
                                                            }))
                                                            .child(format!("{fps} FPS"))
                                                    })),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(section_label("КАЧЕСТВО", pal))
                                            .child(
                                                div()
                                                    .flex()
                                                    .gap_1()
                                                    .children([
                                                        RecorderQuality::High,
                                                        RecorderQuality::Medium,
                                                        RecorderQuality::Compact,
                                                    ].into_iter().map(|q| {
                                                        let active = cfg.recorder.quality == q;
                                                        div()
                                                            .id(SharedString::from(format!("qual-{}", q.label())))
                                                            .flex_1()
                                                            .py(px(6.0))
                                                            .rounded(px(8.0))
                                                            .cursor_pointer()
                                                            .bg(if active { rgb(pal.card_selected) } else { rgb(pal.bg) })
                                                            .border_1()
                                                            .border_color(if active { rgb(pal.accent) } else { rgba(pal.border_subtle) })
                                                            .flex()
                                                            .justify_center()
                                                            .text_xs()
                                                            .text_color(if active { rgb(pal.text) } else { rgb(pal.text_muted) })
                                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                                let mut c = this.hub.snapshot_config();
                                                                c.recorder.quality = q;
                                                                this.hub.update_config(c);
                                                                cx.notify();
                                                            }))
                                                            .child(q.label())
                                                    })),
                                            ),
                                    ),
                            )
                            .child(
                                Switch::new("st-rec-mic")
                                    .label("Записывать звук с микрофона")
                                    .checked(cfg.recorder.record_mic)
                                    .on_change(cx.listener(|this, checked, _, cx| {
                                        let mut c = this.hub.snapshot_config();
                                        c.recorder.record_mic = *checked;
                                        this.hub.update_config(c);
                                        cx.notify();
                                    })),
                            )
                            .child(field_block("Папка сохранения видео", Input::new(&self.rec_dir_input), pal))
                            .child(div().h(px(1.0)).bg(rgba(pal.border_subtle)))
                            .child(section_label("OBS WEBSOCKET V5 (ОПЦИОНАЛЬНО)", pal))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(div().flex_1().child(field_block("Host", Input::new(&self.obs_host_input), pal)))
                                    .child(div().w(px(90.0)).child(field_block("Port", Input::new(&self.obs_port_input), pal))),
                            )
                            .child(field_block("Пароль OBS", Input::new(&self.obs_pass_input), pal))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(
                                        primary_btn("st-save-all", "Сохранить настройки", pal)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.save_app_settings(cx);
                                            })),
                                    )
                                    .child(
                                        calm_btn("st-open-rec-dir", "Открыть папку записей", pal)
                                            .on_click(move |_, _, _| {
                                                let _ = std::fs::create_dir_all(&rec_dir_resolved);
                                                let _ = open::that_detached(&rec_dir_resolved);
                                            }),
                                    ),
                            ),
                    ),
            )
    }
}

impl Render for VeltDeckStudio {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cfg = self.hub.snapshot_config();
        let pal = palette_for(cfg.theme);

        div()
            .size_full()
            .bg(rgb(pal.bg))
            .text_color(rgb(pal.text))
            .flex()
            .flex_col()
            .child(self.render_titlebar(&cfg, pal, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(self.render_sidebar(&cfg, pal, cx))
                    .child(match self.view {
                        MainView::Deck => self.render_deck_view(&cfg, pal, cx).into_any_element(),
                        MainView::Presets => self.render_presets_view(pal, cx).into_any_element(),
                        MainView::Settings => self.render_settings_view(&cfg, pal, cx).into_any_element(),
                    }),
            )
    }
}

fn resolve_button_live_view(
    btn: &DeckButton,
    tel: &crate::telemetry::SystemTelemetry,
    toggles: &std::collections::HashMap<String, bool>,
) -> (String, String, String, String, bool) {
    match &btn.action {
        ButtonAction::ScreenRecord => {
            if tel.recording_active {
                (
                    btn.label.clone(),
                    "circle-dot".into(),
                    "#EF4444".into(),
                    format!("● {}", format_duration(tel.recording_seconds)),
                    true,
                )
            } else {
                (btn.label.clone(), btn.icon.clone(), btn.accent.clone(), btn.badge.clone(), false)
            }
        }
        ButtonAction::SystemMicMute => {
            if tel.mic_muted {
                ("Мик выкл".into(), "mic-off".into(), "#EF4444".into(), "MUTED".into(), true)
            } else {
                ("Мик вкл".into(), "mic".into(), "#10B981".into(), "LIVE".into(), false)
            }
        }
        ButtonAction::SystemSpeakerMute => {
            if tel.speaker_muted {
                ("Звук выкл".into(), "volume-x".into(), "#EF4444".into(), "MUTED".into(), true)
            } else {
                (
                    format!("Звук {}%", tel.speaker_volume),
                    "volume-2".into(),
                    btn.accent.clone(),
                    "ON".into(),
                    false,
                )
            }
        }
        ButtonAction::Obs { action: ObsAction::ToggleRecord } if tel.obs_recording => {
            (btn.label.clone(), "video".into(), "#EF4444".into(), "● OBS REC".into(), true)
        }
        ButtonAction::Toggle {
            on_label,
            on_icon,
            on_accent,
            off_label,
            off_icon,
            off_accent,
            ..
        } => {
            let is_on = toggles.get(&btn.id).copied().unwrap_or(false);
            if is_on {
                (on_label.clone(), on_icon.clone(), on_accent.clone(), "ВКЛ".into(), false)
            } else {
                (off_label.clone(), off_icon.clone(), off_accent.clone(), "ВЫКЛ".into(), false)
            }
        }
        _ => (btn.label.clone(), btn.icon.clone(), btn.accent.clone(), btn.badge.clone(), false),
    }
}

fn format_duration(secs: u64) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

fn lucide_svg(icon_key: &str, size_px: f32, color_rgb: u32) -> impl IntoElement {
    svg()
        .path(icons::svg_asset_path(icon_key))
        .size(px(size_px))
        .text_color(rgb(color_rgb))
        .flex_shrink_0()
}

fn tint_rgba(color_rgb: u32, alpha: u8) -> gpui_kit::Rgba {
    rgba((color_rgb << 8) | (alpha as u32))
}

fn calm_btn(id: &'static str, label: &'static str, pal: CalmPalette) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .h(px(30.0))
        .px_3()
        .rounded(px(8.0))
        .cursor_pointer()
        .bg(rgb(pal.card))
        .border_1()
        .border_color(rgba(pal.border))
        .hover(|s| s.bg(rgb(pal.card_hover)))
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .font_medium()
        .text_color(rgb(pal.text))
        .child(label)
}

fn primary_btn(id: &'static str, label: &'static str, pal: CalmPalette) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .h(px(30.0))
        .px_3()
        .rounded(px(8.0))
        .cursor_pointer()
        .bg(rgb(pal.accent))
        .hover(|s| s.opacity(0.92))
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .font_medium()
        .text_color(rgb(pal.accent_text))
        .child(label)
}

fn section_label(text: &'static str, pal: CalmPalette) -> impl IntoElement {
    div()
        .text_xs()
        .font_semibold()
        .text_color(rgb(pal.text_muted))
        .child(text)
}

fn field_block(label: &'static str, input: impl IntoElement, pal: CalmPalette) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_xs().font_medium().text_color(rgb(pal.text_muted)).child(label))
        .child(input)
}

fn status_dot_pill(pal: CalmPalette, dot_rgb: u32, text: String) -> impl IntoElement {
    div()
        .px_2()
        .py(px(3.0))
        .rounded_full()
        .bg(rgb(pal.card))
        .border_1()
        .border_color(rgba(pal.border_subtle))
        .flex()
        .items_center()
        .gap_2()
        .child(div().size(px(7.0)).rounded_full().bg(rgb(dot_rgb)))
        .child(div().text_xs().text_color(rgb(pal.text)).child(text))
}

fn status_banner_el(ok: bool, text: String, pal: CalmPalette) -> impl IntoElement {
    div()
        .px_3()
        .py_2()
        .rounded(px(10.0))
        .bg(if ok { rgba(0x10B9811A) } else { rgba(0xEF44441A) })
        .border_1()
        .border_color(if ok { rgba(0x10B98144) } else { rgba(0xEF444455) })
        .text_xs()
        .text_color(if ok { rgb(pal.success) } else { rgb(pal.danger) })
        .child(text)
}

fn render_qr_code(matrix: &QrMatrix) -> impl IntoElement {
    let cell_px = (144.0 / matrix.size as f32).floor().max(3.5);
    div()
        .p(px(8.0))
        .rounded(px(12.0))
        .bg(rgb(0xFFFFFF))
        .border_1()
        .border_color(rgba(0x0F172A18))
        .flex()
        .flex_col()
        .children((0..matrix.size).map(|y| {
            div().flex().flex_row().children((0..matrix.size).map(|x| {
                let dark = matrix.is_dark(x, y);
                div()
                    .w(px(cell_px))
                    .h(px(cell_px))
                    .bg(if dark { rgb(0x111215) } else { rgb(0xFFFFFF) })
            }))
        }))
}

fn parse_hex_color(hex: &str) -> Option<u32> {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6 {
        u32::from_str_radix(clean, 16).ok()
    } else {
        None
    }
}

fn simple_action_to_str(action: &SimpleAction) -> String {
    match action {
        SimpleAction::Hotkey { keys } => keys.clone(),
        SimpleAction::OpenUrl { url } => url.clone(),
        SimpleAction::LaunchApp { path, .. } => path.clone(),
        SimpleAction::Command { command } => command.clone(),
        SimpleAction::PlaySound { path } => path.clone(),
        SimpleAction::Media { command } => format!("{command:?}"),
        SimpleAction::None => String::new(),
    }
}

fn parse_simple_action(raw: &str) -> SimpleAction {
    let t = raw.trim();
    if t.is_empty() {
        SimpleAction::None
    } else if t.starts_with("http://") || t.starts_with("https://") {
        SimpleAction::OpenUrl { url: t.into() }
    } else if t.ends_with(".wav") || t.ends_with(".mp3") || t.ends_with(".ogg") {
        SimpleAction::PlaySound { path: t.into() }
    } else if t.contains(' ') && !t.contains('+') {
        SimpleAction::Command { command: t.into() }
    } else {
        SimpleAction::Hotkey { keys: t.into() }
    }
}

fn action_to_target_string(action: &ButtonAction) -> String {
    match action {
        ButtonAction::LaunchApp { path, args } => {
            if args.is_empty() { path.clone() } else { format!("{path} {}", args.join(" ")) }
        }
        ButtonAction::OpenUrl { url } => url.clone(),
        ButtonAction::Hotkey { keys } => keys.clone(),
        ButtonAction::Media { command } => match command {
            MediaCommand::PlayPause => "play_pause".into(),
            MediaCommand::NextTrack => "next".into(),
            MediaCommand::PrevTrack => "prev".into(),
            MediaCommand::VolumeUp => "vol_up".into(),
            MediaCommand::VolumeDown => "vol_down".into(),
            MediaCommand::VolumeMute => "mute".into(),
        },
        ButtonAction::Command { command } => command.clone(),
        ButtonAction::Obs { action } => match action {
            ObsAction::ToggleRecord => "toggle_record".into(),
            ObsAction::SaveReplay => "save_replay".into(),
            ObsAction::ToggleStream => "toggle_stream".into(),
            ObsAction::SwitchScene { scene } => format!("scene:{scene}"),
        },
        ButtonAction::PlaySound { path } => path.clone(),
        ButtonAction::ScreenRecord
        | ButtonAction::SystemMicMute
        | ButtonAction::SystemSpeakerMute
        | ButtonAction::Toggle { .. } => String::new(),
    }
}

fn target_string_to_action(kind: DraftActionKind, raw: &str) -> ButtonAction {
    let target = raw.trim();
    match kind {
        DraftActionKind::App => ButtonAction::LaunchApp { path: target.to_string(), args: vec![] },
        DraftActionKind::Url => ButtonAction::OpenUrl { url: target.to_string() },
        DraftActionKind::Hotkey => ButtonAction::Hotkey { keys: target.to_string() },
        DraftActionKind::Media => {
            let cmd = match target.to_ascii_lowercase().as_str() {
                "next" | "next_track" => MediaCommand::NextTrack,
                "prev" | "prev_track" => MediaCommand::PrevTrack,
                "vol_up" | "up" | "+" => MediaCommand::VolumeUp,
                "vol_down" | "down" | "-" => MediaCommand::VolumeDown,
                "mute" | "volume_mute" => MediaCommand::VolumeMute,
                _ => MediaCommand::PlayPause,
            };
            ButtonAction::Media { command: cmd }
        }
        DraftActionKind::Command => ButtonAction::Command { command: target.to_string() },
        DraftActionKind::Obs => {
            let lower = target.to_ascii_lowercase();
            let action = if let Some(scene) = target.strip_prefix("scene:") {
                ObsAction::SwitchScene { scene: scene.trim().to_string() }
            } else if lower.contains("replay") || lower.contains("clip") {
                ObsAction::SaveReplay
            } else if lower.contains("stream") || lower.contains("live") {
                ObsAction::ToggleStream
            } else {
                ObsAction::ToggleRecord
            };
            ButtonAction::Obs { action }
        }
        DraftActionKind::Sound => ButtonAction::PlaySound { path: target.to_string() },
        DraftActionKind::ScreenRecord => ButtonAction::ScreenRecord,
        DraftActionKind::SystemMicMute => ButtonAction::SystemMicMute,
        DraftActionKind::SystemSpeakerMute => ButtonAction::SystemSpeakerMute,
        DraftActionKind::Toggle => ButtonAction::SystemMicMute,
    }
}
