use crate::config::{
    ButtonAction, DeckButton, DeckConfig, DeckPage, DeckTheme, MediaCommand, ObsAction,
};
use crate::icons::{self, ICON_CATALOG};
use crate::server::AppHub;
use crate::usb_bridge::{QrMatrix, open_deck_on_android_usb, setup_adb_reverse};
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::TitleBar;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ObjectFit,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Window, div, img, linear_color_stop, linear_gradient, px, rgb, rgba,
};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

const ACCENT_PALETTE: &[(&str, &str)] = &[
    ("#6366F1", "Indigo"),
    ("#FF2E4C", "Crimson"),
    ("#10B981", "Emerald"),
    ("#EF4444", "Record"),
    ("#A855F7", "Violet"),
    ("#38BDF8", "Cyan"),
    ("#F59E0B", "Amber"),
    ("#EC4899", "Neon Pink"),
];

#[derive(Debug, Clone, Copy)]
struct StudioPalette {
    bg: u32,
    header: u32,
    sidebar: u32,
    panel: u32,
    pad: u32,
    key_top: u32,
    key_bot: u32,
    key_sel_top: u32,
    key_sel_bot: u32,
    accent: u32,
    accent_2: u32,
}

fn palette_for(theme: DeckTheme) -> StudioPalette {
    match theme {
        DeckTheme::Obsidian => StudioPalette {
            bg: 0x07080D,
            header: 0x0B0C14,
            sidebar: 0x090A10,
            panel: 0x0B0D14,
            pad: 0x040508,
            key_top: 0x161926,
            key_bot: 0x0E1019,
            key_sel_top: 0x1E2336,
            key_sel_bot: 0x131624,
            accent: 0x6366F1,
            accent_2: 0x7C3AED,
        },
        DeckTheme::CyberAmber => StudioPalette {
            bg: 0x080706,
            header: 0x100E0B,
            sidebar: 0x0C0A08,
            panel: 0x100E0B,
            pad: 0x050403,
            key_top: 0x1C1813,
            key_bot: 0x110E0B,
            key_sel_top: 0x292219,
            key_sel_bot: 0x18130E,
            accent: 0xF59E0B,
            accent_2: 0xD97706,
        },
        DeckTheme::ArcticGlass => StudioPalette {
            bg: 0x060A12,
            header: 0x0B1220,
            sidebar: 0x080E1A,
            panel: 0x0B1220,
            pad: 0x04070D,
            key_top: 0x142238,
            key_bot: 0x0B1424,
            key_sel_top: 0x1C2F4C,
            key_sel_bot: 0x101D33,
            accent: 0x38BDF8,
            accent_2: 0x0284C7,
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RightTab {
    Inspector,
    Connect,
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
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::App => "APP",
            Self::Url => "WEB",
            Self::Hotkey => "KEY",
            Self::Media => "MEDIA",
            Self::Command => "CMD",
            Self::Obs => "OBS",
            Self::Sound => "SFX",
        }
    }

    fn target_hint(self) -> &'static str {
        match self {
            Self::App => "Путь к .exe или 'discord'",
            Self::Url => "https://www.youtube.com",
            Self::Hotkey => "Alt+F10, Ctrl+Shift+M, Win+Alt+G",
            Self::Media => "play_pause | next | prev | vol_up | vol_down | mute",
            Self::Command => "explorer %USERPROFILE%\\Videos",
            Self::Obs => "toggle_record | save_replay | toggle_stream | scene:Имя",
            Self::Sound => "C:\\Windows\\Media\\tada.wav (.wav/.mp3/.ogg/.flac)",
        }
    }
}

pub struct VeltDeckStudio {
    hub: Arc<AppHub>,
    last_revision: usize,
    active_page_idx: usize,
    selected_button_id: Option<String>,
    right_tab: RightTab,

    draft_kind: DraftActionKind,
    draft_accent: String,
    draft_icon: String,
    label_input: Entity<InputState>,
    badge_input: Entity<InputState>,
    target_input: Entity<InputState>,

    status_banner: Option<(bool, String)>,
}

impl VeltDeckStudio {
    pub fn new(hub: Arc<AppHub>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let label_input = cx.new(|cx| InputState::new(window, cx).placeholder("Название кнопки"));
        let badge_input = cx.new(|cx| InputState::new(window, cx).placeholder("APP / ALT+F10"));
        let target_input = cx.new(|cx| InputState::new(window, cx).placeholder("Цель действия"));

        let cfg = hub.snapshot_config();
        let first_btn = cfg
            .pages
            .first()
            .and_then(|p| p.buttons.first())
            .cloned();

        let mut studio = Self {
            last_revision: hub.revision(),
            hub: hub.clone(),
            active_page_idx: 0,
            selected_button_id: first_btn.as_ref().map(|b| b.id.clone()),
            right_tab: RightTab::Inspector,
            draft_kind: DraftActionKind::App,
            draft_accent: "#6366F1".into(),
            draft_icon: "discord".into(),
            label_input,
            badge_input,
            target_input,
            status_banner: None,
        };

        if let Some(btn) = first_btn {
            studio.load_button_into_editor(&btn, window, cx);
        }

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let keep_going = this
                    .update(cx, |studio, cx| {
                        let rev = studio.hub.revision();
                        if rev != studio.last_revision {
                            studio.last_revision = rev;
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !keep_going {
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
        self.draft_icon = btn.icon.clone();

        let target = action_to_target_string(&btn.action);
        let label = btn.label.clone();
        let badge = btn.badge.clone();

        self.label_input
            .update(cx, |s, cx| s.set_value(label, window, cx));
        self.badge_input
            .update(cx, |s, cx| s.set_value(badge, window, cx));
        self.target_input
            .update(cx, |s, cx| s.set_value(target, window, cx));
    }

    fn select_page(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let cfg = self.hub.snapshot_config();
        if idx >= cfg.pages.len() {
            return;
        }
        self.active_page_idx = idx;
        if let Some(first) = cfg.pages[idx].buttons.first() {
            self.load_button_into_editor(first, window, cx);
        } else {
            self.selected_button_id = None;
        }
        cx.notify();
    }

    fn set_theme(&mut self, theme: DeckTheme, cx: &mut Context<Self>) {
        let mut cfg = self.hub.snapshot_config();
        cfg.theme = theme;
        self.hub.update_config(cfg);
        self.status_banner = Some((true, format!("Тема переключена: {}", theme.label())));
        cx.notify();
    }

    fn set_preferred_ip(&mut self, ip: String, cx: &mut Context<Self>) {
        let mut cfg = self.hub.snapshot_config();
        cfg.preferred_ip = Some(ip.clone());
        self.hub.update_config(cfg);
        self.hub.refresh_connection(false);
        self.status_banner = Some((true, format!("Выбран сетевой адаптер: {ip}")));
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

        let action = target_string_to_action(self.draft_kind, &target);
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
            self.hub.push_log(
                "STUDIO",
                &label,
                true,
                "Синхронизировано с Android".into(),
            );
            self.status_banner = Some((true, format!("Сохранено и обновлено: {label}")));
            cx.notify();
        }
    }

    fn add_preset_button(&mut self, preset: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut cfg = self.hub.snapshot_config();
        if self.active_page_idx >= cfg.pages.len() {
            return;
        }
        let id = format!(
            "btn_{}",
            chrono::Local::now().timestamp_millis() % 1_000_000
        );
        let new_btn = match preset {
            "hotkey" => DeckButton {
                id,
                label: "Быстрый клип".into(),
                icon: "clip".into(),
                badge: "ALT+F10".into(),
                accent: "#10B981".into(),
                action: ButtonAction::Hotkey {
                    keys: "Alt+F10".into(),
                },
            },
            "sound" => DeckButton {
                id,
                label: "Звук SFX".into(),
                icon: "sound".into(),
                badge: "SFX".into(),
                accent: "#EC4899".into(),
                action: ButtonAction::PlaySound {
                    path: "C:\\Windows\\Media\\tada.wav".into(),
                },
            },
            _ => DeckButton {
                id,
                label: "Новый сайт".into(),
                icon: "youtube".into(),
                badge: "WEB".into(),
                accent: "#38BDF8".into(),
                action: ButtonAction::OpenUrl {
                    url: "https://www.youtube.com".into(),
                },
            },
        };
        cfg.pages[self.active_page_idx].buttons.push(new_btn.clone());
        self.hub.update_config(cfg);
        self.right_tab = RightTab::Inspector;
        self.load_button_into_editor(&new_btn, window, cx);
        self.status_banner = Some((true, format!("Добавлено: {}", new_btn.label)));
        cx.notify();
    }

    fn move_selected_button(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(selected_id) = self.selected_button_id.clone() else {
            return;
        };
        let mut cfg = self.hub.snapshot_config();
        let Some(page) = cfg.pages.get_mut(self.active_page_idx) else {
            return;
        };
        let Some(pos) = page.buttons.iter().position(|b| b.id == selected_id) else {
            return;
        };
        let new_pos = pos as isize + delta;
        if new_pos < 0 || new_pos >= page.buttons.len() as isize {
            return;
        }
        page.buttons.swap(pos, new_pos as usize);
        self.hub.update_config(cfg);
        cx.notify();
    }

    fn delete_selected_button(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(selected_id) = self.selected_button_id.clone() else {
            return;
        };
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
            name: format!("Профиль {num}"),
            icon: "folder".into(),
            columns: 3,
            buttons: vec![DeckButton {
                id: format!("btn_p{num}_1"),
                label: "Быстрый старт".into(),
                icon: "clip".into(),
                badge: "WEB".into(),
                accent: "#10B981".into(),
                action: ButtonAction::OpenUrl {
                    url: "https://www.google.com".into(),
                },
            }],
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

    fn test_trigger(&mut self, button_id: String, cx: &mut Context<Self>) {
        let hub = self.hub.clone();
        cx.background_executor()
            .spawn(async move {
                let (btn_opt, obs_cfg) = {
                    let cfg = hub.snapshot_config();
                    (cfg.find_button(&button_id).cloned(), cfg.obs)
                };
                if let Some(btn) = btn_opt {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build();
                    if let Ok(rt) = rt {
                        match rt.block_on(crate::executor::execute_button(&btn, &obs_cfg)) {
                            Ok(outcome) => {
                                if let Some(rec) = outcome.obs_recording {
                                    hub.obs_recording.store(rec, Ordering::Relaxed);
                                }
                                hub.push_log("PC TEST", &btn.label, true, outcome.message);
                            }
                            Err(e) => {
                                hub.push_log("PC TEST", &btn.label, false, e.to_string());
                            }
                        }
                    }
                }
            })
            .detach();
        self.status_banner = Some((true, "Тестовый запуск выполнен".into()));
        cx.notify();
    }

    fn trigger_usb_bridge(&mut self, open_on_phone: bool, cx: &mut Context<Self>) {
        let hub = self.hub.clone();
        let port = hub.snapshot_config().port;
        let res = if open_on_phone {
            open_deck_on_android_usb(port)
        } else {
            setup_adb_reverse(port)
        };
        match res {
            Ok(msg) => {
                hub.refresh_connection(true);
                hub.push_log("USB", "USB-мост", true, msg.clone());
                self.status_banner = Some((true, msg));
            }
            Err(err) => {
                hub.refresh_connection(false);
                let msg = err.to_string();
                hub.push_log("USB", "USB-мост", false, msg.clone());
                self.status_banner = Some((false, msg));
            }
        }
        cx.notify();
    }

    fn render_titlebar(
        &self,
        cfg: &DeckConfig,
        pal: StudioPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let conn = self.hub.snapshot_connection();
        let clients = self.hub.connected_clients.load(Ordering::Relaxed);
        let obs_rec = self.hub.obs_recording.load(Ordering::Relaxed);
        let local_preview_url = format!("http://127.0.0.1:{}/?mode=usb", cfg.port);
        let ip_label = conn
            .wifi_ip
            .clone()
            .unwrap_or_else(|| "127.0.0.1".into());

        TitleBar::new()
            .bg(rgb(pal.header))
            .border_b_1()
            .border_color(rgba(0xFFFFFF12))
            .child(
                div()
                    .flex_1()
                    .pr_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        // Brand mark + title
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when_some(icons::gpui_image("logo"), |el, logo| {
                                el.child(
                                    img(logo)
                                        .size(px(22.0))
                                        .rounded(px(6.0))
                                        .object_fit(ObjectFit::Cover),
                                )
                            })
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .text_color(rgb(0xF8FAFC))
                                    .child("VeltDeck Studio"),
                            )
                            .child(
                                div()
                                    .px_2()
                                    .py(px(1.0))
                                    .rounded(px(6.0))
                                    .bg(rgba(0xFFFFFF0D))
                                    .border_1()
                                    .border_color(rgba(0xFFFFFF18))
                                    .text_xs()
                                    .text_color(rgb(0x94A3B8))
                                    .child("v0.3"),
                            ),
                    )
                    .child(
                        // Live center status pills
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(status_pill(
                                if clients > 0 { 0x10B981 } else { 0x64748B },
                                if clients > 0 {
                                    format!("Android ({clients})")
                                } else {
                                    "Ожидание Android".into()
                                },
                            ))
                            .child(status_pill(
                                if conn.usb_bridge_active {
                                    0x38BDF8
                                } else {
                                    0x10B981
                                },
                                if conn.usb_bridge_active {
                                    format!("USB :{}", conn.port)
                                } else {
                                    format!("LAN {ip_label}:{}", conn.port)
                                },
                            ))
                            .when(obs_rec, |el| el.child(status_pill(0xEF4444, "● OBS REC".into()))),
                    )
                    .child(
                        // Smoked-glass quick actions
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                smoked_button("tb-preview", "Превью", px(24.0))
                                    .on_click(move |_, _, _| {
                                        let _ = open::that_detached(&local_preview_url);
                                    }),
                            )
                            .child(
                                gradient_button(
                                    "tb-connect",
                                    if self.right_tab == RightTab::Connect {
                                        "Редактор"
                                    } else {
                                        "QR / USB"
                                    },
                                    pal.accent,
                                    pal.accent_2,
                                    px(24.0),
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.right_tab = match this.right_tab {
                                        RightTab::Inspector => RightTab::Connect,
                                        RightTab::Connect => RightTab::Inspector,
                                    };
                                    cx.notify();
                                })),
                            ),
                    ),
            )
    }

    fn render_sidebar(
        &self,
        cfg: &DeckConfig,
        pal: StudioPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let conn = self.hub.snapshot_connection();
        let keep_screen = cfg.default_keep_screen_on;
        let haptics = cfg.haptics_enabled;
        let themes = [
            DeckTheme::Obsidian,
            DeckTheme::CyberAmber,
            DeckTheme::ArcticGlass,
        ];

        div()
            .w(px(248.0))
            .h_full()
            .bg(rgb(pal.sidebar))
            .border_r_1()
            .border_color(rgba(0xFFFFFF10))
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
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(section_title("СТРАНИЦЫ ПУЛЬТА"))
                            .child(
                                smoked_button("btn-add-page", "+", px(24.0)).on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.add_new_page(window, cx);
                                    }),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(cfg.pages.iter().enumerate().map(|(idx, page)| {
                                let is_active = idx == self.active_page_idx;
                                let count = page.buttons.len();
                                let page_name = page.name.clone();
                                let page_icon = page.icon.clone();
                                div()
                                    .id(SharedString::from(format!("page-nav-{idx}")))
                                    .px_3()
                                    .py_2()
                                    .rounded(px(11.0))
                                    .cursor_pointer()
                                    .bg(if is_active {
                                        linear_gradient(
                                            90.,
                                            linear_color_stop(rgb(pal.key_sel_top), 0.),
                                            linear_color_stop(rgb(pal.key_bot), 1.),
                                        )
                                    } else {
                                        rgba(0x00000000).into()
                                    })
                                    .border_1()
                                    .border_color(if is_active {
                                        rgb(pal.accent)
                                    } else {
                                        rgba(0xFFFFFF00)
                                    })
                                    .hover(|s| s.bg(rgb(pal.key_bot)))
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
                                            .child(render_icon_element(&page_icon, 20.0))
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_medium()
                                                    .text_color(if is_active {
                                                        rgb(0xF8FAFC)
                                                    } else {
                                                        rgb(0x94A3B8)
                                                    })
                                                    .child(page_name),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .px_2()
                                            .py(px(1.0))
                                            .rounded(px(6.0))
                                            .bg(rgba(0xFFFFFF0C))
                                            .text_xs()
                                            .text_color(rgb(0x94A3B8))
                                            .child(format!("{count}")),
                                    )
                            })),
                    )
                    .child(div().h(px(1.0)).my_1().bg(rgba(0xFFFFFF0E)))
                    .child(section_title("ТЕМА СТУДИИ И ANDROID"))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(themes.into_iter().map(|theme| {
                                let active = cfg.theme == theme;
                                let dot_color = palette_for(theme).accent;
                                div()
                                    .id(SharedString::from(format!("theme-{}", theme.id())))
                                    .px_3()
                                    .py(px(7.0))
                                    .rounded(px(10.0))
                                    .cursor_pointer()
                                    .bg(if active {
                                        rgb(pal.key_sel_top)
                                    } else {
                                        rgb(pal.key_bot)
                                    })
                                    .border_1()
                                    .border_color(if active {
                                        rgb(dot_color)
                                    } else {
                                        rgba(0xFFFFFF10)
                                    })
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_theme(theme, cx);
                                    }))
                                    .child(div().size(px(8.0)).rounded_full().bg(rgb(dot_color)))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_medium()
                                            .text_color(if active {
                                                rgb(0xF8FAFC)
                                            } else {
                                                rgb(0x94A3B8)
                                            })
                                            .child(theme.label()),
                                    )
                            })),
                    )
                    .child(div().h(px(1.0)).my_1().bg(rgba(0xFFFFFF0E)))
                    .child(section_title("РЕЖИМЫ ANDROID"))
                    .child(
                        div()
                            .p_3()
                            .rounded(px(13.0))
                            .bg(rgb(pal.key_bot))
                            .border_1()
                            .border_color(rgba(0xFFFFFF10))
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                Switch::new("sw-keep-screen")
                                    .label("Всегда экран")
                                    .checked(keep_screen)
                                    .on_change(cx.listener(|this, checked, _, cx| {
                                        let mut cfg = this.hub.snapshot_config();
                                        cfg.default_keep_screen_on = *checked;
                                        this.hub.update_config(cfg);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Switch::new("sw-haptics")
                                    .label("Тактильная вибрация")
                                    .checked(haptics)
                                    .on_change(cx.listener(|this, checked, _, cx| {
                                        let mut cfg = this.hub.snapshot_config();
                                        cfg.haptics_enabled = *checked;
                                        this.hub.update_config(cfg);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .p_3()
                    .rounded(px(14.0))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(rgb(pal.key_top), 0.),
                        linear_color_stop(rgb(pal.key_bot), 1.),
                    ))
                    .border_1()
                    .border_color(rgba(0xFFFFFF14))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(section_title("БЫСТРЫЙ USB / LAN"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(0x93C5FD))
                            .child(conn.wifi_url.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(if conn.usb_bridge_active {
                                rgb(0x34D399)
                            } else {
                                rgb(0x7C8296)
                            })
                            .child(conn.usb_status_note.clone()),
                    )
                    .child(
                        gradient_button(
                            "btn-sidebar-usb-open",
                            "Открыть на Android (USB)",
                            0x059669,
                            0x10B981,
                            px(32.0),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.trigger_usb_bridge(true, cx);
                        })),
                    ),
            )
    }

    fn render_center_stage(
        &self,
        cfg: &DeckConfig,
        pal: StudioPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let page = cfg.pages.get(self.active_page_idx);
        let cols = page.map(|p| p.columns.clamp(2, 4)).unwrap_or(3);
        let obs_rec = self.hub.obs_recording.load(Ordering::Relaxed);
        let activity = self.hub.snapshot_activity();

        let rows: Vec<Vec<DeckButton>> = page
            .map(|p| p.buttons.chunks(cols).map(|c| c.to_vec()).collect())
            .unwrap_or_default();

        div()
            .flex_1()
            .h_full()
            .bg(rgb(pal.bg))
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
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
                            .when_some(page.map(|p| p.icon.clone()), |el, ic| {
                                el.child(render_icon_element(&ic, 24.0))
                            })
                            .child(
                                div()
                                    .text_lg()
                                    .font_semibold()
                                    .text_color(rgb(0xF8FAFC))
                                    .child(page.map(|p| p.name.clone()).unwrap_or_else(|| "Пульт".into())),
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
                                    .p(px(3.0))
                                    .rounded(px(10.0))
                                    .bg(rgb(pal.key_bot))
                                    .border_1()
                                    .border_color(rgba(0xFFFFFF12))
                                    .children([2usize, 3, 4].into_iter().map(|c| {
                                        let active = cols == c;
                                        div()
                                            .id(SharedString::from(format!("cols-{c}")))
                                            .px_2()
                                            .py(px(4.0))
                                            .rounded(px(7.0))
                                            .cursor_pointer()
                                            .bg(if active {
                                                rgb(pal.key_sel_top)
                                            } else {
                                                rgba(0x00000000)
                                            })
                                            .text_xs()
                                            .font_medium()
                                            .text_color(if active {
                                                rgb(0xF8FAFC)
                                            } else {
                                                rgb(0x7C8296)
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.set_page_columns(c, cx);
                                            }))
                                            .child(format!("{c}×"))
                                    })),
                            )
                            .child(
                                smoked_button("btn-add-web", "+ Сайт", px(28.0)).on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.add_preset_button("web", window, cx);
                                    }),
                                ),
                            )
                            .child(
                                smoked_button("btn-add-key", "+ Хоткей", px(28.0)).on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.add_preset_button("hotkey", window, cx);
                                    }),
                                ),
                            )
                            .child(
                                gradient_button(
                                    "btn-add-sfx",
                                    "+ Звук",
                                    pal.accent,
                                    pal.accent_2,
                                    px(28.0),
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.add_preset_button("sound", window, cx);
                                })),
                            ),
                    ),
            )
            .when_some(self.status_banner.clone(), |el, (ok, text)| {
                el.child(
                    div()
                        .px_3()
                        .py_2()
                        .rounded(px(10.0))
                        .bg(if ok {
                            rgba(0x10B9811A)
                        } else {
                            rgba(0xEF44441F)
                        })
                        .border_1()
                        .border_color(if ok {
                            rgba(0x10B98155)
                        } else {
                            rgba(0xEF444466)
                        })
                        .text_xs()
                        .text_color(if ok { rgb(0xA7F3D0) } else { rgb(0xFCA5A5) })
                        .child(text),
                )
            })
            .child(
                // Recessed Hardware Deck Chassis
                div()
                    .flex_1()
                    .p_5()
                    .rounded(px(26.0))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(rgb(pal.header), 0.),
                        linear_color_stop(rgb(pal.pad), 1.),
                    ))
                    .border_1()
                    .border_color(rgba(0xFFFFFF16))
                    .flex()
                    .flex_col()
                    .gap_4()
                    .children(rows.into_iter().enumerate().map(|(row_idx, row)| {
                        div()
                            .id(SharedString::from(format!("deck-row-{row_idx}")))
                            .flex_1()
                            .flex()
                            .flex_row()
                            .gap_4()
                            .children(row.into_iter().map(|btn| {
                                let is_selected = self
                                    .selected_button_id
                                    .as_deref()
                                    == Some(btn.id.as_str());
                                let accent_rgb = parse_hex_color(&btn.accent).unwrap_or(pal.accent);
                                let is_rec_live = obs_rec
                                    && matches!(
                                        btn.action,
                                        ButtonAction::Obs {
                                            action: ObsAction::ToggleRecord
                                        }
                                    );
                                let btn_for_click = btn.clone();
                                let btn_id_for_test = btn.id.clone();

                                // Beveled 3D Hardware Keycap
                                div()
                                    .id(SharedString::from(format!("key-{}", btn.id)))
                                    .flex_1()
                                    .min_h(px(126.0))
                                    .p_3()
                                    .rounded(px(20.0))
                                    .cursor_pointer()
                                    .bg(linear_gradient(
                                        180.,
                                        linear_color_stop(
                                            rgb(if is_selected {
                                                pal.key_sel_top
                                            } else {
                                                pal.key_top
                                            }),
                                            0.,
                                        ),
                                        linear_color_stop(
                                            rgb(if is_selected {
                                                pal.key_sel_bot
                                            } else {
                                                pal.key_bot
                                            }),
                                            1.,
                                        ),
                                    ))
                                    .border_1()
                                    .border_color(if is_rec_live {
                                        rgb(0xEF4444)
                                    } else if is_selected {
                                        rgb(accent_rgb)
                                    } else {
                                        rgba(0xFFFFFF1A)
                                    })
                                    .hover(|s| s.border_color(rgb(accent_rgb)))
                                    .flex()
                                    .flex_col()
                                    .justify_between()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.right_tab = RightTab::Inspector;
                                        this.load_button_into_editor(&btn_for_click, window, cx);
                                        cx.notify();
                                    }))
                                    .child(
                                        // Top micro-row: test button & badge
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
                                                    .px_2()
                                                    .py(px(2.0))
                                                    .rounded(px(7.0))
                                                    .bg(rgba(0xFFFFFF0A))
                                                    .border_1()
                                                    .border_color(rgba(0xFFFFFF12))
                                                    .hover(|s| s.bg(rgba(0xFFFFFF1E)))
                                                    .text_xs()
                                                    .text_color(rgb(0xCBD5E1))
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            cx.stop_propagation();
                                                            this.test_trigger(
                                                                btn_id_for_test.clone(),
                                                                cx,
                                                            );
                                                        },
                                                    ))
                                                    .child("▶"),
                                            )
                                            .child(
                                                div()
                                                    .px_2()
                                                    .py(px(2.0))
                                                    .rounded(px(7.0))
                                                    .bg(rgba(0x00000075))
                                                    .border_1()
                                                    .border_color(rgba(0xFFFFFF14))
                                                    .text_xs()
                                                    .text_color(if is_rec_live {
                                                        rgb(0xFCA5A5)
                                                    } else {
                                                        rgb(0x94A3B8)
                                                    })
                                                    .child(if is_rec_live {
                                                        "● REC".to_string()
                                                    } else {
                                                        btn.badge.clone()
                                                    }),
                                            ),
                                    )
                                    .child(
                                        // Center Nano Banana 3D Glass Icon + Crisp Label
                                        div()
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .p(px(2.0))
                                                    .rounded(px(16.0))
                                                    .border_1()
                                                    .border_color(rgba(0xFFFFFF16))
                                                    .bg(rgb(0x090B12))
                                                    .child(render_icon_element(&btn.icon, 54.0)),
                                            )
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_semibold()
                                                    .text_color(rgb(0xF1F5F9))
                                                    .child(btn.label.clone()),
                                            ),
                                    )
                                    .child(
                                        // Bottom Luminous LED Accent Bar
                                        div()
                                            .w_full()
                                            .flex()
                                            .justify_center()
                                            .child(
                                                div()
                                                    .w(px(54.0))
                                                    .h(px(3.5))
                                                    .rounded_full()
                                                    .bg(rgb(accent_rgb)),
                                            ),
                                    )
                            }))
                    })),
            )
            .child(
                // Compact Live Activity Strip
                div()
                    .px_4()
                    .py_2()
                    .rounded(px(14.0))
                    .bg(rgb(pal.panel))
                    .border_1()
                    .border_color(rgba(0xFFFFFF10))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(section_title("ЖИВОЙ ЖУРНАЛ"))
                    .children(activity.into_iter().take(3).map(|entry| {
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .child(div().text_color(rgb(0x64748B)).child(entry.time))
                            .child(
                                div()
                                    .px_1()
                                    .rounded(px(4.0))
                                    .bg(rgba(0xFFFFFF0D))
                                    .text_color(if entry.ok {
                                        rgb(0x34D399)
                                    } else {
                                        rgb(0xF87171)
                                    })
                                    .child(entry.source),
                            )
                            .child(
                                div()
                                    .font_medium()
                                    .text_color(rgb(0xE2E8F0))
                                    .child(entry.label),
                            )
                            .child(div().text_color(rgb(0x7C8296)).child(entry.detail))
                    })),
            )
    }

    fn render_right_panel(
        &self,
        cfg: &DeckConfig,
        pal: StudioPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .w(px(368.0))
            .h_full()
            .bg(rgb(pal.panel))
            .border_l_1()
            .border_color(rgba(0xFFFFFF10))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .p(px(4.0))
                    .rounded(px(12.0))
                    .bg(rgb(pal.bg))
                    .border_1()
                    .border_color(rgba(0xFFFFFF12))
                    .flex()
                    .gap_1()
                    .child(self.right_tab_btn("Редактор кнопки", RightTab::Inspector, pal, cx))
                    .child(self.right_tab_btn("QR / USB Android", RightTab::Connect, pal, cx)),
            )
            .child(match self.right_tab {
                RightTab::Inspector => self.render_inspector(pal, cx).into_any_element(),
                RightTab::Connect => self.render_connect_panel(cfg, pal, cx).into_any_element(),
            })
    }

    fn right_tab_btn(
        &self,
        title: &'static str,
        tab: RightTab,
        pal: StudioPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.right_tab == tab;
        div()
            .id(SharedString::from(format!("rtab-{title}")))
            .flex_1()
            .py_2()
            .rounded(px(9.0))
            .cursor_pointer()
            .bg(if active {
                rgb(pal.key_sel_top)
            } else {
                rgba(0x00000000)
            })
            .border_1()
            .border_color(if active {
                rgb(pal.accent)
            } else {
                rgba(0xFFFFFF00)
            })
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .font_semibold()
            .text_color(if active {
                rgb(0xF8FAFC)
            } else {
                rgb(0x7C8296)
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.right_tab = tab;
                cx.notify();
            }))
            .child(title)
    }

    fn render_inspector(&self, pal: StudioPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(selected_id) = self.selected_button_id.clone() else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(rgb(0x7C8296))
                .child("Выберите кнопку на сетке слева");
        };

        let all_kinds = [
            DraftActionKind::App,
            DraftActionKind::Url,
            DraftActionKind::Hotkey,
            DraftActionKind::Media,
            DraftActionKind::Command,
            DraftActionKind::Obs,
            DraftActionKind::Sound,
        ];
        let accent_u32 = parse_hex_color(&self.draft_accent).unwrap_or(pal.accent);
        let preview_title = self.label_input.read(cx).value().to_string();

        div()
            .flex_1()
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
                        // Selected Keycap Live Preview Header
                        div()
                            .p_3()
                            .rounded(px(14.0))
                            .bg(linear_gradient(
                                180.,
                                linear_color_stop(rgb(pal.key_top), 0.),
                                linear_color_stop(rgb(pal.key_bot), 1.),
                            ))
                            .border_1()
                            .border_color(rgb(accent_u32))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .child(render_icon_element(&self.draft_icon, 44.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_semibold()
                                                    .text_color(rgb(0xF8FAFC))
                                                    .child(if preview_title.is_empty() {
                                                        "Клавиша".into()
                                                    } else {
                                                        preview_title
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(0x94A3B8))
                                                    .child(format!("Тип: {}", self.draft_kind.label())),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_1()
                                    .child(
                                        smoked_button("btn-mv-l", "←", px(26.0)).on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.move_selected_button(-1, cx);
                                            }),
                                        ),
                                    )
                                    .child(
                                        smoked_button("btn-mv-r", "→", px(26.0)).on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.move_selected_button(1, cx);
                                            }),
                                        ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(div().flex_1().child(field_block("Название", Input::new(&self.label_input))))
                            .child(div().w(px(108.0)).child(field_block("Бейдж", Input::new(&self.badge_input)))),
                    )
                    .child(
                        // 12-Icon Nano Banana Visual Picker
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(section_title("3D ИКОНКА (NANO BANANA PACK)"))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_1()
                                    .children(ICON_CATALOG.iter().map(|(key, _label)| {
                                        let active = self.draft_icon.eq_ignore_ascii_case(key);
                                        let key_owned = (*key).to_string();
                                        div()
                                            .id(SharedString::from(format!("pick-icon-{key}")))
                                            .p(px(4.0))
                                            .rounded(px(10.0))
                                            .cursor_pointer()
                                            .bg(if active {
                                                rgb(pal.key_sel_top)
                                            } else {
                                                rgb(pal.key_bot)
                                            })
                                            .border_1()
                                            .border_color(if active {
                                                rgb(accent_u32)
                                            } else {
                                                rgba(0xFFFFFF12)
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.draft_icon = key_owned.clone();
                                                cx.notify();
                                            }))
                                            .child(render_icon_element(key, 36.0))
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(section_title("ТИП ДЕЙСТВИЯ"))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_1()
                                    .children(all_kinds.into_iter().map(|kind| {
                                        let active = self.draft_kind == kind;
                                        div()
                                            .id(SharedString::from(format!("kind-{}", kind.label())))
                                            .px_2()
                                            .py_1()
                                            .rounded(px(8.0))
                                            .cursor_pointer()
                                            .bg(if active {
                                                rgb(pal.key_sel_top)
                                            } else {
                                                rgb(pal.key_bot)
                                            })
                                            .border_1()
                                            .border_color(if active {
                                                rgb(pal.accent)
                                            } else {
                                                rgba(0xFFFFFF12)
                                            })
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(if active {
                                                rgb(0xF8FAFC)
                                            } else {
                                                rgb(0x94A3B8)
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.draft_kind = kind;
                                                cx.notify();
                                            }))
                                            .child(kind.label())
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(field_block("Параметр действия", Input::new(&self.target_input)))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0x64748B))
                                    .child(self.draft_kind.target_hint()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(section_title("ЦВЕТ LED-СВЕЧЕНИЯ"))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .children(ACCENT_PALETTE.iter().map(|(hex, _name)| {
                                        let color_u32 = parse_hex_color(hex).unwrap_or(pal.accent);
                                        let selected = self.draft_accent.eq_ignore_ascii_case(hex);
                                        let hex_owned = (*hex).to_string();
                                        div()
                                            .id(SharedString::from(format!("swatch-{hex}")))
                                            .size(px(26.0))
                                            .rounded_full()
                                            .cursor_pointer()
                                            .bg(rgb(color_u32))
                                            .border_2()
                                            .border_color(if selected {
                                                rgb(0xFFFFFF)
                                            } else {
                                                rgba(0x00000055)
                                            })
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
                    .border_color(rgba(0xFFFFFF10))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        gradient_button(
                            "btn-save-key",
                            "Сохранить и обновить Android",
                            pal.accent,
                            pal.accent_2,
                            px(36.0),
                        )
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
                                    gradient_button(
                                        "btn-test-selected",
                                        "▶ Тест на ПК",
                                        0x059669,
                                        0x10B981,
                                        px(32.0),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.test_trigger(selected_id.clone(), cx);
                                    })),
                                ),
                            )
                            .child(
                                danger_button("btn-delete-selected", "Удалить", px(32.0))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.delete_selected_button(window, cx);
                                    })),
                            ),
                    ),
            )
    }

    fn render_connect_panel(
        &self,
        cfg: &DeckConfig,
        pal: StudioPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let conn = self.hub.snapshot_connection();
        let qr = QrMatrix::generate(&conn.wifi_url).ok();

        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .p_3()
                    .rounded(px(14.0))
                    .bg(rgb(pal.key_bot))
                    .border_1()
                    .border_color(rgba(0xFFFFFF12))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(section_title("ПОДКЛЮЧЕНИЕ ПО WI-FI / LAN (QR)"))
                    .when_some(qr, |el, matrix| el.child(render_qr_code(&matrix)))
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .rounded(px(8.0))
                            .bg(rgb(pal.bg))
                            .border_1()
                            .border_color(rgba(0xFFFFFF12))
                            .text_xs()
                            .text_color(rgb(0x93C5FD))
                            .child(conn.wifi_url.clone()),
                    )
                    .when(!conn.lan_candidates.is_empty(), |el| {
                        el.child(
                            div()
                                .w_full()
                                .pt_1()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(section_title("СЕТЕВОЙ АДАПТЕР ПК"))
                                .children(conn.lan_candidates.iter().take(4).map(|cand| {
                                    let active = conn.wifi_ip.as_deref() == Some(cand.ip.as_str());
                                    let ip_click = cand.ip.clone();
                                    let tag = if cand.is_vpn_or_virtual {
                                        format!("{} · {} (VPN)", cand.iface, cand.ip)
                                    } else {
                                        format!("{} · {}", cand.iface, cand.ip)
                                    };
                                    div()
                                        .id(SharedString::from(format!("lan-{}", cand.ip)))
                                        .px_2()
                                        .py(px(4.0))
                                        .rounded(px(7.0))
                                        .cursor_pointer()
                                        .bg(if active {
                                            rgb(pal.key_sel_top)
                                        } else {
                                            rgb(pal.bg)
                                        })
                                        .border_1()
                                        .border_color(if active {
                                            rgb(0x10B981)
                                        } else {
                                            rgba(0xFFFFFF10)
                                        })
                                        .text_xs()
                                        .text_color(if active {
                                            rgb(0xA7F3D0)
                                        } else if cand.is_vpn_or_virtual {
                                            rgb(0x64748B)
                                        } else {
                                            rgb(0xCBD5E1)
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.set_preferred_ip(ip_click.clone(), cx);
                                        }))
                                        .child(tag)
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .p_3()
                    .rounded(px(14.0))
                    .bg(rgb(pal.key_bot))
                    .border_1()
                    .border_color(if conn.usb_bridge_active {
                        rgba(0x10B98166)
                    } else {
                        rgba(0xFFFFFF12)
                    })
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(section_title("ПОДКЛЮЧЕНИЕ ПО USB (<1 MS)"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(if conn.usb_bridge_active {
                                rgb(0x6EE7B7)
                            } else {
                                rgb(0x94A3B8)
                            })
                            .child(conn.usb_status_note.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div().flex_1().child(
                                    smoked_button("btn-usb-bridge", "Пробросить USB", px(32.0))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.trigger_usb_bridge(false, cx);
                                        })),
                                ),
                            )
                            .child(
                                div().flex_1().child(
                                    gradient_button(
                                        "btn-usb-launch",
                                        "Открыть на Android",
                                        0x059669,
                                        0x10B981,
                                        px(32.0),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.trigger_usb_bridge(true, cx);
                                    })),
                                ),
                            ),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(0x64748B))
                    .child(format!(
                        "Порт: {} · OBS: {}:{}",
                        cfg.port, cfg.obs.host, cfg.obs.port
                    )),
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
            .text_color(rgb(0xF4F5F8))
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
                    .child(self.render_center_stage(&cfg, pal, cx))
                    .child(self.render_right_panel(&cfg, pal, cx)),
            )
    }
}

fn render_icon_element(icon_key: &str, size_px: f32) -> impl IntoElement {
    if let Some(image) = icons::gpui_image(icon_key) {
        img(image)
            .size(px(size_px))
            .rounded(px((size_px * 0.22).max(4.0)))
            .object_fit(ObjectFit::Cover)
            .into_any_element()
    } else {
        div()
            .size(px(size_px))
            .flex()
            .items_center()
            .justify_center()
            .text_lg()
            .child(icon_key.to_string())
            .into_any_element()
    }
}

fn smoked_button(id: &'static str, label: &'static str, height: gpui_kit::Pixels) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .h(height)
        .px_3()
        .rounded(px(9.0))
        .cursor_pointer()
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgb(0x1C2030), 0.),
            linear_color_stop(rgb(0x131622), 1.),
        ))
        .border_1()
        .border_color(rgba(0xFFFFFF1A))
        .hover(|s| s.border_color(rgba(0xFFFFFF35)))
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .font_semibold()
        .text_color(rgb(0xE2E8F0))
        .child(label)
}

fn gradient_button(
    id: &'static str,
    label: &'static str,
    c1: u32,
    c2: u32,
    height: gpui_kit::Pixels,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .h(height)
        .px_3()
        .rounded(px(10.0))
        .cursor_pointer()
        .bg(linear_gradient(
            135.,
            linear_color_stop(rgb(c1), 0.),
            linear_color_stop(rgb(c2), 1.),
        ))
        .border_1()
        .border_color(rgba(0xFFFFFF30))
        .hover(|s| s.opacity(0.92))
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .font_semibold()
        .text_color(rgb(0xFFFFFF))
        .child(label)
}

fn danger_button(id: &'static str, label: &'static str, height: gpui_kit::Pixels) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .h(height)
        .px_3()
        .rounded(px(10.0))
        .cursor_pointer()
        .bg(rgba(0xEF444422))
        .border_1()
        .border_color(rgba(0xEF444466))
        .hover(|s| s.bg(rgba(0xEF444438)))
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .font_semibold()
        .text_color(rgb(0xFCA5A5))
        .child(label)
}

fn section_title(text: &'static str) -> impl IntoElement {
    div()
        .text_xs()
        .font_semibold()
        .text_color(rgb(0x64748B))
        .child(text)
}

fn field_block(label: &'static str, input: impl IntoElement) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_xs()
                .font_medium()
                .text_color(rgb(0x94A3B8))
                .child(label),
        )
        .child(input)
}

fn status_pill(dot_rgb: u32, text: String) -> impl IntoElement {
    div()
        .px_2()
        .py(px(3.0))
        .rounded_full()
        .bg(rgba(0xFFFFFF08))
        .border_1()
        .border_color(rgba(0xFFFFFF14))
        .flex()
        .items_center()
        .gap_2()
        .child(div().size(px(7.0)).rounded_full().bg(rgb(dot_rgb)))
        .child(div().text_xs().text_color(rgb(0xCBD5E1)).child(text))
}

fn render_qr_code(matrix: &QrMatrix) -> impl IntoElement {
    let cell_px = (164.0 / matrix.size as f32).floor().max(4.0);
    div()
        .p(px(9.0))
        .rounded(px(14.0))
        .bg(rgb(0xFFFFFF))
        .flex()
        .flex_col()
        .children((0..matrix.size).map(|y| {
            div().flex().flex_row().children((0..matrix.size).map(|x| {
                let dark = matrix.is_dark(x, y);
                div()
                    .w(px(cell_px))
                    .h(px(cell_px))
                    .bg(if dark { rgb(0x090A0E) } else { rgb(0xFFFFFF) })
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

fn action_to_target_string(action: &ButtonAction) -> String {
    match action {
        ButtonAction::LaunchApp { path, args } => {
            if args.is_empty() {
                path.clone()
            } else {
                format!("{path} {}", args.join(" "))
            }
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
    }
}

fn target_string_to_action(kind: DraftActionKind, raw: &str) -> ButtonAction {
    let target = raw.trim();
    match kind {
        DraftActionKind::App => ButtonAction::LaunchApp {
            path: target.to_string(),
            args: vec![],
        },
        DraftActionKind::Url => ButtonAction::OpenUrl {
            url: target.to_string(),
        },
        DraftActionKind::Hotkey => ButtonAction::Hotkey {
            keys: target.to_string(),
        },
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
        DraftActionKind::Command => ButtonAction::Command {
            command: target.to_string(),
        },
        DraftActionKind::Obs => {
            let lower = target.to_ascii_lowercase();
            let action = if let Some(scene) = target.strip_prefix("scene:") {
                ObsAction::SwitchScene {
                    scene: scene.trim().to_string(),
                }
            } else if lower.contains("replay") || lower.contains("clip") {
                ObsAction::SaveReplay
            } else if lower.contains("stream") || lower.contains("live") {
                ObsAction::ToggleStream
            } else {
                ObsAction::ToggleRecord
            };
            ButtonAction::Obs { action }
        }
        DraftActionKind::Sound => ButtonAction::PlaySound {
            path: target.to_string(),
        },
    }
}
