use crate::config::{
    ActionStep, AudioTarget, AutoSwitchRule, ButtonAction, DeckButton, DeckConfig, DeckPage,
    FolderStyle, MediaCommand, SimpleAction, VolumeOp,
};
use crate::exe_icon;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiscoveredApp {
    pub family: String,
    pub display_name: String,
    pub exe_path: String,
    pub args: Vec<String>,
    pub process_stem: String,
    pub icon_lucide: String,
    pub exe_icon_key: Option<String>,
    pub accent: String,
    pub is_fork: bool,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiscoveredGame {
    pub app_id: String,
    pub name: String,
    pub launch_uri: String,
    pub install_dir: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DiscoveryReport {
    pub apps: Vec<DiscoveredApp>,
    pub steam_games: Vec<DiscoveredGame>,
    pub summary: String,
    pub detected_forks: Vec<String>,
}

struct FamilyRule {
    family: &'static str,
    match_tokens: &'static [&'static str],
    display_fallback: &'static str,
    lucide: &'static str,
    accent: &'static str,
    is_fork_tokens: &'static [&'static str],
}

const FAMILY_RULES: &[FamilyRule] = &[
    FamilyRule {
        family: "discord",
        match_tokens: &[
            "gravecord",
            "vesktop",
            "equibop",
            "vencord",
            "armcord",
            "legcord",
            "discordptb",
            "discordcanary",
            "discord",
        ],
        display_fallback: "Discord",
        lucide: "message-circle",
        accent: "#6366F1",
        is_fork_tokens: &["gravecord", "vesktop", "equibop", "vencord", "armcord", "legcord"],
    },
    FamilyRule {
        family: "telegram",
        match_tokens: &["ayugram", "64gram", "kotatogram", "unigram", "telegram"],
        display_fallback: "Telegram",
        lucide: "send",
        accent: "#0EA5E9",
        is_fork_tokens: &["ayugram", "64gram", "kotatogram", "unigram"],
    },
    FamilyRule {
        family: "music",
        match_tokens: &[
            "yamusic-rs",
            "yamusic",
            "yandexmusic",
            "yandex music",
            "яндекс музыка",
            "spotify",
            "aimp",
            "foobar2000",
        ],
        display_fallback: "Музыка",
        lucide: "music",
        accent: "#F59E0B",
        is_fork_tokens: &["yamusic-rs"],
    },
    FamilyRule {
        family: "obs",
        match_tokens: &["obs64", "obs32", "obs studio", "prism"],
        display_fallback: "OBS Studio",
        lucide: "video",
        accent: "#EF4444",
        is_fork_tokens: &[],
    },
    FamilyRule {
        family: "steam",
        match_tokens: &["steam"],
        display_fallback: "Steam",
        lucide: "gamepad-2",
        accent: "#3B82F6",
        is_fork_tokens: &[],
    },
    FamilyRule {
        family: "obsidian",
        match_tokens: &["obsidian"],
        display_fallback: "Obsidian",
        lucide: "file-text",
        accent: "#8B5CF6",
        is_fork_tokens: &[],
    },
    FamilyRule {
        family: "ide",
        match_tokens: &["antigravity", "cursor", "code", "vscode", "zed", "rider", "rustrover"],
        display_fallback: "IDE / Код",
        lucide: "code",
        accent: "#10B981",
        is_fork_tokens: &[],
    },
    FamilyRule {
        family: "terminal",
        match_tokens: &["wt", "windowsterminal", "wezterm", "alacritty"],
        display_fallback: "Терминал",
        lucide: "terminal",
        accent: "#64748B",
        is_fork_tokens: &[],
    },
    FamilyRule {
        family: "browser",
        match_tokens: &["zen", "firefox", "chrome", "brave", "opera", "vivaldi", "msedge", "yandex"],
        display_fallback: "Браузер",
        lucide: "globe",
        accent: "#3B82F6",
        is_fork_tokens: &[],
    },
];

pub fn scan_pc() -> DiscoveryReport {
    let mut raw_candidates: Vec<(String, PathBuf, Vec<String>, String)> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    // 1. Scan Desktop & Start Menu shortcuts (.lnk) and direct .exe files on Desktop
    let mut scan_roots: Vec<(PathBuf, &str, usize)> = Vec::new();
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let p = PathBuf::from(&profile);
        scan_roots.push((p.join("Desktop"), "Desktop", 2));
    }
    if let Ok(pub_dir) = std::env::var("PUBLIC") {
        scan_roots.push((PathBuf::from(pub_dir).join("Desktop"), "Public Desktop", 1));
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        scan_roots.push((
            PathBuf::from(&appdata).join("Microsoft\\Windows\\Start Menu\\Programs"),
            "Start Menu",
            3,
        ));
        scan_roots.push((PathBuf::from(&appdata).join("Telegram Desktop"), "AppData", 1));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        scan_roots.push((PathBuf::from(&local).join("Programs"), "LocalAppData", 2));
        scan_roots.push((PathBuf::from(&local).join("Discord"), "LocalAppData", 1));
    }
    if let Ok(prog_data) = std::env::var("PROGRAMDATA") {
        scan_roots.push((
            PathBuf::from(prog_data).join("Microsoft\\Windows\\Start Menu\\Programs"),
            "Start Menu",
            3,
        ));
    }
    for root in ["C:\\Program Files\\obs-studio\\bin\\64bit", "C:\\Program Files (x86)\\Steam"] {
        let p = PathBuf::from(root);
        if p.exists() {
            scan_roots.push((p, "ProgramFiles", 1));
        }
    }

    for (root, source, depth) in scan_roots {
        collect_files(&root, source, depth, &mut raw_candidates, &mut seen_paths);
    }

    // 2. Match candidates against our fork/family dictionary
    let mut by_family: HashMap<String, Vec<DiscoveredApp>> = HashMap::new();
    let mut seen_stems: HashSet<String> = HashSet::new();

    for (label_hint, exe_path, args, source) in raw_candidates {
        if !exe_path.exists() {
            continue;
        }
        let stem = exe_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if stem.is_empty() {
            continue;
        }
        let stem_lower = stem.to_ascii_lowercase();
        let hint_lower = label_hint.to_ascii_lowercase();
        let full_lower = exe_path.to_string_lossy().to_ascii_lowercase();

        // Skip installers/uninstallers/helpers
        if stem_lower.contains("unins")
            || stem_lower.contains("setup")
            || stem_lower.contains("crash")
            || stem_lower.contains("helper")
            || stem_lower.contains("elevat")
        {
            continue;
        }

        for rule in FAMILY_RULES {
            let matched = rule.match_tokens.iter().any(|tok| {
                stem_lower == *tok
                    || stem_lower.contains(tok)
                    || hint_lower.contains(tok)
                    || (rule.family == "discord" && full_lower.contains(tok))
            });
            if !matched {
                continue;
            }
            // Avoid duplicate "Update.exe" for Discord unless args has Discord.exe
            if stem_lower == "update"
                && !args.iter().any(|a| a.to_ascii_lowercase().contains("discord"))
                && !hint_lower.contains("discord")
            {
                continue;
            }

            let dedup_key = format!("{}:{}", rule.family, stem_lower);
            if !seen_stems.insert(dedup_key) {
                break;
            }

            let is_fork = rule
                .is_fork_tokens
                .iter()
                .any(|tok| stem_lower.contains(tok) || hint_lower.contains(tok));
            let display_name = pretty_discovered_name(&label_hint, &stem, rule.display_fallback);
            let exe_str = exe_path.to_string_lossy().to_string();
            let exe_icon_key = exe_icon::extract_and_cache_icon(&exe_str);

            by_family
                .entry(rule.family.to_string())
                .or_default()
                .push(DiscoveredApp {
                    family: rule.family.to_string(),
                    display_name,
                    exe_path: exe_str,
                    args: args.clone(),
                    process_stem: stem.clone(),
                    icon_lucide: rule.lucide.to_string(),
                    exe_icon_key,
                    accent: rule.accent.to_string(),
                    is_fork,
                    source: source.clone(),
                });
            break;
        }
    }

    // Prefer forks (Gravecord, AyuGram, yamusic-rs) first within each family!
    let mut apps: Vec<DiscoveredApp> = Vec::new();
    let mut detected_forks: Vec<String> = Vec::new();
    for rule in FAMILY_RULES {
        if let Some(mut list) = by_family.remove(rule.family) {
            list.sort_by(|a, b| {
                b.is_fork
                    .cmp(&a.is_fork)
                    .then_with(|| a.display_name.cmp(&b.display_name))
            });
            for app in &list {
                if app.is_fork {
                    detected_forks.push(format!("{} (вместо {})", app.display_name, rule.display_fallback));
                }
            }
            apps.extend(list);
        }
    }

    // 3. Discover installed Steam games
    let steam_games = discover_steam_games();

    let summary = if detected_forks.is_empty() {
        format!(
            "Найдено программ: {} · игр Steam: {}",
            apps.len(),
            steam_games.len()
        )
    } else {
        format!(
            "Найдено программ: {} (форки: {}) · игр Steam: {}",
            apps.len(),
            detected_forks.join(", "),
            steam_games.len()
        )
    };

    DiscoveryReport {
        apps,
        steam_games,
        summary,
        detected_forks,
    }
}

/// Resolve a generic preset target (like `"discord"` or `"telegram"`) to a discovered fork on this PC.
pub fn resolve_fork_for_preset<'a>(
    report: &'a DiscoveryReport,
    preset_path: &str,
) -> Option<&'a DiscoveredApp> {
    let lower = preset_path.to_ascii_lowercase();
    let family = if lower.contains("discord") {
        "discord"
    } else if lower.contains("telegram") {
        "telegram"
    } else if lower.contains("music") || lower.contains("spotify") {
        "music"
    } else if lower.contains("obs") {
        "obs"
    } else if lower.contains("steam") {
        "steam"
    } else {
        return None;
    };
    report.apps.iter().find(|a| a.family == family)
}

/// Build an optimized smart layout (pages + auto-switch rules) from a PC DiscoveryReport.
pub fn build_smart_config_from_report(
    base: &DeckConfig,
    report: &DiscoveryReport,
    selected_families: &HashSet<String>,
) -> DeckConfig {
    let mut cfg = base.clone();

    let find_fam = |fam: &str| -> Option<&DiscoveredApp> {
        if !selected_families.is_empty() && !selected_families.contains(fam) {
            return None;
        }
        report.apps.iter().find(|a| a.family == fam)
    };

    let chat_app = find_fam("discord");
    let music_app = find_fam("music");
    let tg_app = find_fam("telegram");
    let obs_app = find_fam("obs");
    let steam_app = find_fam("steam");
    let ide_app = find_fam("ide");
    let obsidian_app = find_fam("obsidian");

    // Update ChatMix default process to discovered chat fork (e.g., gravecord)
    if let Some(chat) = chat_app {
        cfg.chat_mix.chat_process = chat.process_stem.clone();
    }

    let mut pages: Vec<DeckPage> = Vec::new();
    let mut rules: Vec<AutoSwitchRule> = Vec::new();

    // --- Page 1: Главное (compact 3x4 fit, wide 2x1 clip tile, zero bloat) ---
    let mut main_btns = Vec::new();
    main_btns.push(DeckButton::simple(
        "sys_mic",
        "Микрофон",
        "mic",
        "OS MIC",
        "#10B981",
        ButtonAction::SystemMicMute,
    ));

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
    main_btns.push(clip_btn);

    if let Some(chat) = chat_app {
        let mut b = DeckButton::simple(
            "smart_chat_app",
            &chat.display_name,
            &chat.icon_lucide,
            "APP",
            &chat.accent,
            ButtonAction::LaunchApp {
                path: chat.exe_path.clone(),
                args: chat.args.clone(),
                focus_if_running: true,
            },
        );
        b.exe_icon_key = chat.exe_icon_key.clone();
        b.swipe_audio_process = Some(chat.process_stem.clone());
        b.long_press = Some(SimpleAction::Hotkey {
            keys: "Ctrl+Shift+M".into(),
        });
        main_btns.push(b);

        main_btns.push(DeckButton::simple(
            "smart_chat_mic",
            format!("{} Мик", chat.display_name),
            "mic",
            "TOGGLE",
            "#6366F1",
            ButtonAction::Toggle {
                on_label: format!("{}: Выкл", chat.display_name),
                on_icon: "mic-off".into(),
                on_accent: "#EF4444".into(),
                on_action: SimpleAction::Hotkey {
                    keys: "Ctrl+Shift+M".into(),
                },
                off_label: format!("{}: Вкл", chat.display_name),
                off_icon: "mic".into(),
                off_accent: "#6366F1".into(),
                off_action: SimpleAction::Hotkey {
                    keys: "Ctrl+Shift+M".into(),
                },
            },
        ));
    }

    if let Some(tg) = tg_app {
        let mut b = DeckButton::simple(
            "smart_tg",
            &tg.display_name,
            &tg.icon_lucide,
            "APP",
            &tg.accent,
            ButtonAction::LaunchApp {
                path: tg.exe_path.clone(),
                args: tg.args.clone(),
                focus_if_running: true,
            },
        );
        b.exe_icon_key = tg.exe_icon_key.clone();
        main_btns.push(b);
    }

    // Audio Output Switcher (Headphones <-> Speakers)
    main_btns.push(DeckButton::simple(
        "smart_audio_out",
        "Наушники / Кол.",
        "headphones",
        "OUT",
        "#0EA5E9",
        ButtonAction::SwitchAudioDevice { device_name: None },
    ));

    // Built-in screen recorder
    main_btns.push(DeckButton::simple(
        "screen_rec",
        "Запись экрана",
        "circle-dot",
        "MP4",
        "#EF4444",
        ButtonAction::ScreenRecord,
    ));

    // Screenshot
    main_btns.push(DeckButton::simple(
        "screenshot",
        "Скриншот",
        "camera",
        "WIN+SH+S",
        "#3B82F6",
        ButtonAction::Hotkey {
            keys: "Win+Shift+S".into(),
        },
    ));

    // Quick Popup folder for Audio Scenes
    main_btns.push(DeckButton::simple(
        "smart_scenes_popup",
        "Аудио-сцены",
        "sliders-horizontal",
        "POPUP",
        "#8B5CF6",
        ButtonAction::Folder {
            style: FolderStyle::Popup,
            auto_close: true,
            columns: 3,
            buttons: vec![
                DeckButton::simple(
                    "pop_scene_call",
                    "Созвон",
                    "headphones",
                    "SCENE",
                    "#6366F1",
                    ButtonAction::AudioScene {
                        scene_id: "scene_call".into(),
                    },
                ),
                DeckButton::simple(
                    "pop_scene_game",
                    "Игра",
                    "gamepad-2",
                    "SCENE",
                    "#10B981",
                    ButtonAction::AudioScene {
                        scene_id: "scene_game".into(),
                    },
                ),
                DeckButton::simple(
                    "pop_scene_music",
                    "Музыка",
                    "music",
                    "SCENE",
                    "#F59E0B",
                    ButtonAction::AudioScene {
                        scene_id: "scene_music".into(),
                    },
                ),
            ],
        },
    ));

    pages.push(DeckPage {
        id: "main".into(),
        name: "Главное".into(),
        icon: "layout-grid".into(),
        columns: 3,
        buttons: main_btns,
    });

    // --- Page 2: Яндекс Музыка / Музыка (per-app volume!) ---
    let music_proc = music_app
        .map(|m| m.process_stem.clone())
        .unwrap_or_else(|| "yamusic-rs".into());
    let music_title = music_app
        .map(|m| m.display_name.clone())
        .unwrap_or_else(|| "Яндекс Музыка".into());

    let mut music_btns = Vec::new();
    if let Some(m) = music_app {
        let mut launch_m = DeckButton::simple(
            "ym_launch",
            &m.display_name,
            "music",
            "APP",
            "#F59E0B",
            ButtonAction::LaunchApp {
                path: m.exe_path.clone(),
                args: m.args.clone(),
                focus_if_running: true,
            },
        );
        launch_m.exe_icon_key = m.exe_icon_key.clone();
        launch_m.swipe_audio_process = Some(music_proc.clone());
        music_btns.push(launch_m);
    }
    music_btns.push(DeckButton::simple(
        "ym_prev",
        "Предыдущий",
        "skip-back",
        "PREV",
        "#64748B",
        ButtonAction::Media {
            command: MediaCommand::PrevTrack,
        },
    ));
    music_btns.push(DeckButton::simple(
        "ym_play",
        "Плей / Пауза",
        "play",
        "PLAY",
        "#10B981",
        ButtonAction::Media {
            command: MediaCommand::PlayPause,
        },
    ));
    music_btns.push(DeckButton::simple(
        "ym_next",
        "Следующий",
        "skip-forward",
        "NEXT",
        "#64748B",
        ButtonAction::Media {
            command: MediaCommand::NextTrack,
        },
    ));
    music_btns.push(DeckButton::simple(
        "ym_app_down",
        "Музыка Тише",
        "volume-1",
        "APP -",
        "#F59E0B",
        ButtonAction::AppVolume {
            target: AudioTarget::Process {
                name: music_proc.clone(),
            },
            op: VolumeOp::Delta { delta: -8 },
        },
    ));
    music_btns.push(DeckButton::simple(
        "ym_app_mute",
        "Мьют Музыки",
        "volume-x",
        "MUTE",
        "#EF4444",
        ButtonAction::AppVolume {
            target: AudioTarget::Process {
                name: music_proc.clone(),
            },
            op: VolumeOp::ToggleMute,
        },
    ));
    music_btns.push(DeckButton::simple(
        "ym_app_up",
        "Музыка Громче",
        "volume-2",
        "APP +",
        "#F59E0B",
        ButtonAction::AppVolume {
            target: AudioTarget::Process {
                name: music_proc.clone(),
            },
            op: VolumeOp::Delta { delta: 8 },
        },
    ));
    music_btns.push(DeckButton::simple(
        "ym_bg_20",
        "Фоном 20%",
        "headphones",
        "20%",
        "#6366F1",
        ButtonAction::AppVolume {
            target: AudioTarget::Process {
                name: music_proc.clone(),
            },
            op: VolumeOp::Set { level: 20 },
        },
    ));
    music_btns.push(DeckButton::simple(
        "ym_full_90",
        "На полную 90%",
        "speaker",
        "90%",
        "#10B981",
        ButtonAction::AppVolume {
            target: AudioTarget::Process {
                name: music_proc.clone(),
            },
            op: VolumeOp::Set { level: 90 },
        },
    ));

    pages.push(DeckPage {
        id: "music".into(),
        name: music_title,
        icon: "music".into(),
        columns: 3,
        buttons: music_btns,
    });
    rules.push(AutoSwitchRule {
        process_contains: music_proc.clone(),
        page_id: "music".into(),
        enabled: true,
    });

    // --- Page 3: Паки & Игры (native MultiAction packs + Steam folder) ---
    let mut pack_btns = Vec::new();
    let mut game_pack_steps = Vec::new();
    if let Some(chat) = chat_app {
        game_pack_steps.push(ActionStep {
            action: SimpleAction::LaunchApp {
                path: chat.exe_path.clone(),
                args: chat.args.clone(),
                focus_if_running: true,
            },
            delay_ms: 200,
        });
    }
    if let Some(steam) = steam_app {
        game_pack_steps.push(ActionStep {
            action: SimpleAction::LaunchApp {
                path: steam.exe_path.clone(),
                args: steam.args.clone(),
                focus_if_running: true,
            },
            delay_ms: 200,
        });
    }
    game_pack_steps.push(ActionStep {
        action: SimpleAction::AppVolume {
            target: AudioTarget::Process {
                name: music_proc.clone(),
            },
            op: VolumeOp::Set { level: 20 },
        },
        delay_ms: 0,
    });
    pack_btns.push(DeckButton::simple(
        "pack_gaming",
        "Игровой пак",
        "gamepad-2",
        "PACK",
        "#10B981",
        ButtonAction::MultiAction {
            steps: game_pack_steps,
        },
    ));

    let mut work_steps = Vec::new();
    if let Some(ide) = ide_app {
        work_steps.push(ActionStep {
            action: SimpleAction::LaunchApp {
                path: ide.exe_path.clone(),
                args: ide.args.clone(),
                focus_if_running: true,
            },
            delay_ms: 200,
        });
    }
    if let Some(obsid) = obsidian_app {
        work_steps.push(ActionStep {
            action: SimpleAction::LaunchApp {
                path: obsid.exe_path.clone(),
                args: obsid.args.clone(),
                focus_if_running: true,
            },
            delay_ms: 200,
        });
    }
    if let Some(m) = music_app {
        work_steps.push(ActionStep {
            action: SimpleAction::LaunchApp {
                path: m.exe_path.clone(),
                args: m.args.clone(),
                focus_if_running: true,
            },
            delay_ms: 0,
        });
    }
    if !work_steps.is_empty() {
        pack_btns.push(DeckButton::simple(
            "pack_work",
            "Рабочий пак",
            "code",
            "PACK",
            "#6366F1",
            ButtonAction::MultiAction { steps: work_steps },
        ));
    }

    if let Some(obs) = obs_app {
        let mut stream_steps = vec![ActionStep {
            action: SimpleAction::LaunchApp {
                path: obs.exe_path.clone(),
                args: obs.args.clone(),
                focus_if_running: true,
            },
            delay_ms: 300,
        }];
        if let Some(chat) = chat_app {
            stream_steps.push(ActionStep {
                action: SimpleAction::LaunchApp {
                    path: chat.exe_path.clone(),
                    args: chat.args.clone(),
                    focus_if_running: true,
                },
                delay_ms: 0,
            });
        }
        pack_btns.push(DeckButton::simple(
            "pack_stream",
            "Стрим пак",
            "radio",
            "PACK",
            "#EF4444",
            ButtonAction::MultiAction {
                steps: stream_steps,
            },
        ));
    }

    pack_btns.push(DeckButton::simple(
        "smart_game_mode",
        "Игровой режим",
        "zap",
        "BOOST",
        "#8B5CF6",
        ButtonAction::GameMode {
            music_process: music_proc,
            music_level: 20,
            enable_replay: true,
            high_perf_power: true,
        },
    ));

    if !report.steam_games.is_empty() {
        let game_sub_btns: Vec<DeckButton> = report
            .steam_games
            .iter()
            .take(9)
            .map(|g| {
                DeckButton::simple(
                    format!("steam_game_{}", g.app_id),
                    &g.name,
                    "gamepad-2",
                    "STEAM",
                    "#3B82F6",
                    ButtonAction::OpenUrl {
                        url: g.launch_uri.clone(),
                    },
                )
            })
            .collect();
        pack_btns.push(DeckButton::simple(
            "folder_steam_games",
            format!("Игры ({})", game_sub_btns.len()),
            "folder",
            "FOLDER",
            "#3B82F6",
            ButtonAction::Folder {
                style: FolderStyle::Nested,
                auto_close: true,
                columns: 3,
                buttons: game_sub_btns,
            },
        ));
    }

    pack_btns.push(DeckButton::simple(
        "smart_shutdown_30",
        "Таймер 30 мин",
        "power",
        "TIMER",
        "#F43F5E",
        ButtonAction::ShutdownTimer { minutes: 30 },
    ));

    pages.push(DeckPage {
        id: "packs".into(),
        name: "Паки & Игры".into(),
        icon: "layers".into(),
        columns: 3,
        buttons: pack_btns,
    });

    cfg.pages = pages;
    cfg.auto_switch_rules = rules;
    cfg
}

fn pretty_discovered_name(label_hint: &str, stem: &str, fallback: &str) -> String {
    let lower = stem.to_ascii_lowercase();
    if lower.contains("yamusic") {
        return "Яндекс Музыка".into();
    }
    if lower.contains("gravecord") {
        return "Gravecord".into();
    }
    if lower.contains("vesktop") {
        return "Vesktop".into();
    }
    if lower.contains("ayugram") {
        return "AyuGram".into();
    }
    if lower.contains("obs64") {
        return "OBS Studio".into();
    }
    let trimmed = label_hint.trim();
    if !trimmed.is_empty() && trimmed.len() <= 24 {
        trimmed.to_string()
    } else if !stem.is_empty() {
        stem.to_string()
    } else {
        fallback.to_string()
    }
}

fn collect_files(
    dir: &Path,
    source: &str,
    depth: usize,
    out: &mut Vec<(String, PathBuf, Vec<String>, String)>,
    seen: &mut HashSet<String>,
) {
    if depth == 0 || !dir.exists() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 1 {
                collect_files(&path, source, depth - 1, out, seen);
            }
            continue;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let label = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();

        if ext == "lnk" {
            if let Some((target, args)) = resolve_lnk(&path) {
                let key = target.to_string_lossy().to_ascii_lowercase();
                if seen.insert(key) {
                    out.push((label, target, args, source.to_string()));
                }
            }
        } else if ext == "exe" {
            let key = path.to_string_lossy().to_ascii_lowercase();
            if seen.insert(key) {
                out.push((label, path, vec![], source.to_string()));
            }
        }
    }
}

#[cfg(windows)]
fn resolve_lnk(lnk_path: &Path) -> Option<(PathBuf, Vec<String>)> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize, IPersistFile, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink};
    use windows::core::{Interface, PCWSTR};

    let wide: Vec<u16> = lnk_path
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let init_ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let result = (|| -> Option<(PathBuf, Vec<String>)> {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist: IPersistFile = link.cast().ok()?;
            persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;

            let mut target_buf = [0u16; 520];
            let mut find_data = Default::default();
            link.GetPath(&mut target_buf, &mut find_data, SLGP_RAWPATH.0 as u32)
                .ok()?;
            let target_len = target_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(target_buf.len());
            let target_str = String::from_utf16_lossy(&target_buf[..target_len]);
            if target_str.trim().is_empty() {
                return None;
            }

            let mut args_buf = [0u16; 520];
            let _ = link.GetArguments(&mut args_buf);
            let args_len = args_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(args_buf.len());
            let args_str = String::from_utf16_lossy(&args_buf[..args_len]);
            let args: Vec<String> = args_str
                .split_whitespace()
                .map(|s| s.trim_matches('"').to_string())
                .filter(|s| !s.is_empty())
                .collect();

            Some((PathBuf::from(target_str), args))
        })();
        if init_ok {
            CoUninitialize();
        }
        result
    }
}

#[cfg(not(windows))]
fn resolve_lnk(_lnk_path: &Path) -> Option<(PathBuf, Vec<String>)> {
    None
}

fn discover_steam_games() -> Vec<DiscoveredGame> {
    let mut libraries: Vec<PathBuf> = Vec::new();
    for base in [
        "C:\\Program Files (x86)\\Steam",
        "C:\\Program Files\\Steam",
        "D:\\SteamLibrary",
        "D:\\Steam",
        "E:\\SteamLibrary",
    ] {
        let p = PathBuf::from(base);
        if p.exists() {
            libraries.push(p.clone());
            let vdf = p.join("steamapps\\libraryfolders.vdf");
            if let Ok(text) = std::fs::read_to_string(&vdf) {
                for line in text.lines() {
                    let trimmed = line.trim();
                    if trimmed.starts_with("\"path\"") {
                        let parts: Vec<&str> = trimmed.split('"').collect();
                        if parts.len() >= 4 {
                            let lib = PathBuf::from(parts[3].replace("\\\\", "\\"));
                            if lib.exists() && !libraries.contains(&lib) {
                                libraries.push(lib);
                            }
                        }
                    }
                }
            }
        }
    }

    let mut games = Vec::new();
    let mut seen_ids = HashSet::new();
    for lib in libraries {
        let steamapps = lib.join("steamapps");
        let Ok(entries) = std::fs::read_dir(&steamapps) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !fname.starts_with("appmanifest_") || !fname.ends_with(".acf") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&p) else {
                continue;
            };
            let app_id = extract_vdf_field(&text, "appid").unwrap_or_default();
            let name = extract_vdf_field(&text, "name").unwrap_or_default();
            let install_dir = extract_vdf_field(&text, "installdir").unwrap_or_default();
            if app_id.is_empty() || name.is_empty() || app_id == "228980" {
                // Skip Steamworks Common Redistributables
                continue;
            }
            if seen_ids.insert(app_id.clone()) {
                games.push(DiscoveredGame {
                    launch_uri: format!("steam://rungameid/{app_id}"),
                    app_id,
                    name,
                    install_dir,
                });
            }
        }
    }
    games.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    games
}

fn extract_vdf_field(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with(&needle) {
            let parts: Vec<&str> = trimmed.split('"').collect();
            if parts.len() >= 4 {
                return Some(parts[3].to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vdf_parser_extracts_game_fields() {
        let sample = r#"
"AppState"
{
    "appid"     "730"
    "name"      "Counter-Strike 2"
    "installdir" "Counter-Strike Global Offensive"
}
"#;
        assert_eq!(extract_vdf_field(sample, "appid").as_deref(), Some("730"));
        assert_eq!(
            extract_vdf_field(sample, "name").as_deref(),
            Some("Counter-Strike 2")
        );
    }

    #[test]
    fn smart_builder_uses_discovered_forks() {
        let report = DiscoveryReport {
            apps: vec![
                DiscoveredApp {
                    family: "discord".into(),
                    display_name: "Gravecord".into(),
                    exe_path: "C:\\Apps\\Gravecord.exe".into(),
                    args: vec![],
                    process_stem: "Gravecord".into(),
                    icon_lucide: "message-circle".into(),
                    exe_icon_key: None,
                    accent: "#6366F1".into(),
                    is_fork: true,
                    source: "Desktop".into(),
                },
                DiscoveredApp {
                    family: "music".into(),
                    display_name: "Яндекс Музыка".into(),
                    exe_path: "C:\\Users\\User\\Desktop\\yamusic-rs.exe".into(),
                    args: vec![],
                    process_stem: "yamusic-rs".into(),
                    icon_lucide: "music".into(),
                    exe_icon_key: None,
                    accent: "#F59E0B".into(),
                    is_fork: true,
                    source: "Desktop".into(),
                },
            ],
            steam_games: vec![],
            summary: String::new(),
            detected_forks: vec!["Gravecord".into()],
        };
        let cfg = build_smart_config_from_report(&DeckConfig::default(), &report, &HashSet::new());
        assert_eq!(cfg.chat_mix.chat_process, "Gravecord");
        assert!(cfg.find_button("smart_chat_app").is_some());
        assert!(cfg.find_button("ym_app_up").is_some());
    }
}
