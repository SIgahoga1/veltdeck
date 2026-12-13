use crate::config::{
    ActionStep, AudioTarget, AutoSwitchRule, ButtonAction, DeckButton, DeckConfig, DeckPage,
    FolderConfig, FolderStyle, MediaCommand, SimpleAction, ToggleConfig, VolumeOp,
};
use crate::icons;
use crate::util::{self, lock_or_recover};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiscoveredApp {
    pub family: String, pub display_name: String, pub exe_path: String, pub args: Vec<String>,
    pub process_stem: String, pub icon_lucide: String, pub exe_icon_key: Option<String>,
    pub accent: String, pub is_fork: bool, pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiscoveredGame { pub app_id: String, pub name: String, pub launch_uri: String, pub install_dir: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DiscoveryReport { pub apps: Vec<DiscoveredApp>, pub steam_games: Vec<DiscoveredGame>, pub summary: String, pub detected_forks: Vec<String> }

struct FamilyRule { family: &'static str, tokens: &'static [&'static str], forks: &'static [&'static str], fallback: &'static str, lucide: &'static str, accent: &'static str }

const FAMILIES: &[FamilyRule] = &[
    FamilyRule {
        family: "discord",
        tokens: &["gravecord", "vesktop", "equibop", "vencord", "armcord", "legcord", "discordptb", "discordcanary", "discord"],
        forks: &["gravecord", "vesktop", "equibop", "vencord", "armcord", "legcord"],
        fallback: "Discord", lucide: "message-circle", accent: "#6366F1",
    },
    FamilyRule {
        family: "telegram",
        tokens: &["ayugram", "64gram", "kotatogram", "unigram", "telegram"],
        forks: &["ayugram", "64gram", "kotatogram", "unigram"],
        fallback: "Telegram", lucide: "send", accent: "#0EA5E9",
    },
    FamilyRule {
        family: "music",
        tokens: &["yamusic-rs", "yamusic", "yandexmusic", "yandex music", "яндекс музыка", "spotify", "aimp", "foobar2000"],
        forks: &["yamusic-rs"],
        fallback: "Музыка", lucide: "music", accent: "#F59E0B",
    },
    FamilyRule { family: "obs", tokens: &["obs64", "obs32", "obs studio", "prism"], forks: &[], fallback: "OBS Studio", lucide: "video", accent: "#EF4444" },
    FamilyRule { family: "steam", tokens: &["steam"], forks: &[], fallback: "Steam", lucide: "gamepad-2", accent: "#3B82F6" },
    FamilyRule { family: "obsidian", tokens: &["obsidian"], forks: &[], fallback: "Obsidian", lucide: "file-text", accent: "#8B5CF6" },
    FamilyRule { family: "ide", tokens: &["antigravity", "cursor", "code", "vscode", "zed", "rider", "rustrover"], forks: &[], fallback: "IDE", lucide: "code", accent: "#10B981" },
    FamilyRule { family: "terminal", tokens: &["wt", "windowsterminal", "wezterm", "alacritty"], forks: &[], fallback: "Терминал", lucide: "terminal", accent: "#64748B" },
    FamilyRule { family: "browser", tokens: &["zen", "firefox", "chrome", "brave", "opera", "vivaldi", "msedge", "yandex"], forks: &[], fallback: "Браузер", lucide: "globe", accent: "#3B82F6" },
];

pub fn scan_pc() -> DiscoveryReport {
    let mut raw = Vec::new();
    let mut seen_paths = HashSet::new();
    let mut roots: Vec<(PathBuf, &str, usize)> = Vec::new();

    if let Ok(p) = std::env::var("USERPROFILE") { roots.push((PathBuf::from(p).join("Desktop"), "Desktop", 2)); }
    if let Ok(p) = std::env::var("PUBLIC") { roots.push((PathBuf::from(p).join("Desktop"), "Public Desktop", 1)); }
    if let Ok(p) = std::env::var("APPDATA") {
        let b = PathBuf::from(p);
        roots.push((b.join("Microsoft\\Windows\\Start Menu\\Programs"), "Start Menu", 3));
        roots.push((b.join("Telegram Desktop"), "AppData", 1));
    }
    if let Ok(p) = std::env::var("LOCALAPPDATA") {
        let b = PathBuf::from(p);
        roots.push((b.join("Programs"), "LocalAppData", 2));
        roots.push((b.join("Discord"), "LocalAppData", 1));
    }
    if let Ok(p) = std::env::var("PROGRAMDATA") {
        roots.push((PathBuf::from(p).join("Microsoft\\Windows\\Start Menu\\Programs"), "Start Menu", 3));
    }
    for fixed in ["C:\\Program Files\\obs-studio\\bin\\64bit", "C:\\Program Files (x86)\\Steam"] {
        let p = PathBuf::from(fixed);
        if p.exists() { roots.push((p, "ProgramFiles", 1)); }
    }

    for (root, src, depth) in roots {
        collect_files(&root, src, depth, &mut raw, &mut seen_paths);
    }

    let mut by_fam: HashMap<&str, Vec<DiscoveredApp>> = HashMap::new();
    let mut seen_stems = HashSet::new();

    for (hint, exe_path, args, source) in raw {
        if !exe_path.exists() { continue; }
        let stem = util::clean_exe_stem(&exe_path.to_string_lossy()).to_string();
        if stem.is_empty() { continue; }
        let sl = stem.to_ascii_lowercase();
        let hl = hint.to_ascii_lowercase();
        let fl = exe_path.to_string_lossy().to_ascii_lowercase();
        if ["unins", "setup", "crash", "helper", "elevat"].iter().any(|k| sl.contains(k)) { continue; }

        for rule in FAMILIES {
            let hit = rule.tokens.iter().any(|t| sl == *t || sl.contains(t) || hl.contains(t) || (rule.family == "discord" && fl.contains(t)));
            if !hit { continue; }
            if sl == "update" && !hl.contains("discord") && !args.iter().any(|a| a.to_ascii_lowercase().contains("discord")) { continue; }
            if !seen_stems.insert(format!("{}:{sl}", rule.family)) { break; }

            let is_fork = rule.forks.iter().any(|t| sl.contains(t) || hl.contains(t));
            let exe_str = exe_path.to_string_lossy().to_string();
            let exe_icon_key = icons::extract_and_cache_exe_icon(&exe_str);
            by_fam.entry(rule.family).or_default().push(DiscoveredApp {
                family: rule.family.into(),
                display_name: pretty_name(&hint, &stem, rule.fallback),
                exe_path: exe_str,
                args: args.clone(),
                process_stem: stem,
                icon_lucide: rule.lucide.into(),
                exe_icon_key,
                accent: rule.accent.into(),
                is_fork,
                source: source.clone(),
            });
            break;
        }
    }

    let mut apps = Vec::new();
    let mut detected_forks = Vec::new();
    for rule in FAMILIES {
        if let Some(mut list) = by_fam.remove(rule.family) {
            list.sort_by(|a, b| b.is_fork.cmp(&a.is_fork).then_with(|| a.display_name.cmp(&b.display_name)));
            for a in &list {
                if a.is_fork {
                    detected_forks.push(format!("{} (вместо {})", a.display_name, rule.fallback));
                }
            }
            apps.extend(list);
        }
    }

    let steam_games = discover_steam_games();
    let summary = if detected_forks.is_empty() {
        format!("Найдено программ: {} · игр Steam: {}", apps.len(), steam_games.len())
    } else {
        format!("Найдено программ: {} (форки: {}) · игр Steam: {}", apps.len(), detected_forks.join(", "), steam_games.len())
    };
    DiscoveryReport { apps, steam_games, summary, detected_forks }
}

pub fn resolve_fork_for_preset<'a>(report: &'a DiscoveryReport, preset_path: &str) -> Option<&'a DiscoveredApp> {
    let l = preset_path.to_ascii_lowercase();
    let fam = if l.contains("discord") { "discord" }
        else if l.contains("telegram") { "telegram" }
        else if l.contains("music") || l.contains("spotify") { "music" }
        else if l.contains("obs") { "obs" }
        else if l.contains("steam") { "steam" }
        else { return None };
    report.apps.iter().find(|a| a.family == fam)
}

pub fn build_smart_config_from_report(
    base: &DeckConfig,
    report: &DiscoveryReport,
    selected: &HashSet<String>,
) -> DeckConfig {
    let mut cfg = base.clone();
    let find = |fam: &str| {
        if !selected.is_empty() && !selected.contains(fam) { return None; }
        report.apps.iter().find(|a| a.family == fam)
    };
    let (chat, music, tg, obs, steam, ide, obsidian) = (
        find("discord"), find("music"), find("telegram"), find("obs"), find("steam"), find("ide"), find("obsidian"),
    );
    if let Some(c) = chat { cfg.chat_mix.chat_process = c.process_stem.clone(); }

    let launch_btn = |id: &str, app: &DiscoveredApp| {
        let mut b = DeckButton::simple(id, &app.display_name, &app.icon_lucide, "APP", &app.accent, ButtonAction::LaunchApp {
            path: app.exe_path.clone(), args: app.args.clone(), focus_if_running: true,
        });
        b.exe_icon_key = app.exe_icon_key.clone();
        b
    };

    // Page 1: Главное
    let mut main_btns = vec![DeckButton::simple("sys_mic", "Микрофон", "mic", "OS MIC", "#10B981", ButtonAction::SystemMicMute)];
    let mut clip = DeckButton::simple("replay_clip", "Сделать клип", "clapperboard", "5 МИН", "#10B981", ButtonAction::ReplaySave { duration_sec: None });
    clip.span_cols = 2;
    clip.long_press = Some(SimpleAction::ReplayToggle);
    main_btns.push(clip);

    if let Some(c) = chat {
        let mut b = launch_btn("smart_chat_app", c);
        b.swipe_audio_process = Some(c.process_stem.clone());
        b.long_press = Some(SimpleAction::Hotkey { keys: "Ctrl+Shift+M".into() });
        main_btns.push(b);
        main_btns.push(DeckButton::simple("smart_chat_mic", format!("{} Мик", c.display_name), "mic", "TOGGLE", "#6366F1", ButtonAction::Toggle(Box::new(ToggleConfig {
            on_label: format!("{}: Выкл", c.display_name), on_icon: "mic-off".into(), on_accent: "#EF4444".into(),
            on_action: SimpleAction::Hotkey { keys: "Ctrl+Shift+M".into() },
            off_label: format!("{}: Вкл", c.display_name), off_icon: "mic".into(), off_accent: "#6366F1".into(),
            off_action: SimpleAction::Hotkey { keys: "Ctrl+Shift+M".into() },
        }))));
    }
    if let Some(t) = tg { main_btns.push(launch_btn("smart_tg", t)); }
    main_btns.push(DeckButton::simple("smart_audio_out", "Наушники / Кол.", "headphones", "OUT", "#0EA5E9", ButtonAction::SwitchAudioDevice { device_name: None }));
    main_btns.push(DeckButton::simple("screen_rec", "Запись экрана", "circle-dot", "MP4", "#EF4444", ButtonAction::ScreenRecord));
    main_btns.push(DeckButton::simple("screenshot", "Скриншот", "camera", "WIN+SH+S", "#3B82F6", ButtonAction::Hotkey { keys: "Win+Shift+S".into() }));
    main_btns.push(DeckButton::simple("smart_scenes_popup", "Аудио-сцены", "sliders-horizontal", "POPUP", "#8B5CF6", ButtonAction::Folder(Box::new(FolderConfig {
        style: FolderStyle::Popup, auto_close: true, columns: 3,
        buttons: vec![
            DeckButton::simple("pop_scene_call", "Созвон", "headphones", "SCENE", "#6366F1", ButtonAction::AudioScene { scene_id: "scene_call".into() }),
            DeckButton::simple("pop_scene_game", "Игра", "gamepad-2", "SCENE", "#10B981", ButtonAction::AudioScene { scene_id: "scene_game".into() }),
            DeckButton::simple("pop_scene_music", "Музыка", "music", "SCENE", "#F59E0B", ButtonAction::AudioScene { scene_id: "scene_music".into() }),
        ],
    }))));

    // Page 2: Музыка
    let mproc = music.map(|m| m.process_stem.clone()).unwrap_or_else(|| "yamusic-rs".into());
    let mtarget = || AudioTarget::Process { name: mproc.clone() };
    let mut music_btns = Vec::new();
    if let Some(m) = music {
        let mut b = launch_btn("ym_launch", m);
        b.swipe_audio_process = Some(mproc.clone());
        music_btns.push(b);
    }
    music_btns.extend([
        DeckButton::simple("ym_prev", "Предыдущий", "skip-back", "PREV", "#64748B", ButtonAction::Media { command: MediaCommand::PrevTrack }),
        DeckButton::simple("ym_play", "Плей / Пауза", "play", "PLAY", "#10B981", ButtonAction::Media { command: MediaCommand::PlayPause }),
        DeckButton::simple("ym_next", "Следующий", "skip-forward", "NEXT", "#64748B", ButtonAction::Media { command: MediaCommand::NextTrack }),
        DeckButton::simple("ym_app_down", "Музыка Тише", "volume-1", "APP -", "#F59E0B", ButtonAction::AppVolume { target: mtarget(), op: VolumeOp::Delta { delta: -8 } }),
        DeckButton::simple("ym_app_mute", "Мьют Музыки", "volume-x", "MUTE", "#EF4444", ButtonAction::AppVolume { target: mtarget(), op: VolumeOp::ToggleMute }),
        DeckButton::simple("ym_app_up", "Музыка Громче", "volume-2", "APP +", "#F59E0B", ButtonAction::AppVolume { target: mtarget(), op: VolumeOp::Delta { delta: 8 } }),
        DeckButton::simple("ym_bg_20", "Фоном 20%", "headphones", "20%", "#6366F1", ButtonAction::AppVolume { target: mtarget(), op: VolumeOp::Set { level: 20 } }),
        DeckButton::simple("ym_full_90", "На полную 90%", "speaker", "90%", "#10B981", ButtonAction::AppVolume { target: mtarget(), op: VolumeOp::Set { level: 90 } }),
    ]);

    // Page 3: Паки & Игры
    let step_app = |a: &DiscoveredApp| ActionStep {
        action: SimpleAction::LaunchApp { path: a.exe_path.clone(), args: a.args.clone(), focus_if_running: true },
        delay_ms: 200,
    };
    let mut pack_btns = Vec::new();
    let mut g_steps: Vec<ActionStep> = [chat, steam].into_iter().flatten().map(step_app).collect();
    g_steps.push(ActionStep { action: SimpleAction::AppVolume { target: mtarget(), op: VolumeOp::Set { level: 20 } }, delay_ms: 0 });
    pack_btns.push(DeckButton::simple("pack_gaming", "Игровой пак", "gamepad-2", "PACK", "#10B981", ButtonAction::MultiAction { steps: g_steps }));

    let w_steps: Vec<ActionStep> = [ide, obsidian, music].into_iter().flatten().map(step_app).collect();
    if !w_steps.is_empty() {
        pack_btns.push(DeckButton::simple("pack_work", "Рабочий пак", "code", "PACK", "#6366F1", ButtonAction::MultiAction { steps: w_steps }));
    }
    if let Some(o) = obs {
        let s_steps: Vec<ActionStep> = [Some(o), chat].into_iter().flatten().map(step_app).collect();
        pack_btns.push(DeckButton::simple("pack_stream", "Стрим пак", "radio", "PACK", "#EF4444", ButtonAction::MultiAction { steps: s_steps }));
    }
    pack_btns.push(DeckButton::simple("smart_game_mode", "Игровой режим", "zap", "BOOST", "#8B5CF6", ButtonAction::GameMode {
        music_process: mproc.clone(), music_level: 20, enable_replay: true, high_perf_power: true,
    }));
    if !report.steam_games.is_empty() {
        let sub: Vec<DeckButton> = report.steam_games.iter().take(9).map(|g| {
            DeckButton::simple(format!("steam_game_{}", g.app_id), &g.name, "gamepad-2", "STEAM", "#3B82F6", ButtonAction::OpenUrl { url: g.launch_uri.clone() })
        }).collect();
        pack_btns.push(DeckButton::simple("folder_steam_games", format!("Игры ({})", sub.len()), "folder", "FOLDER", "#3B82F6", ButtonAction::Folder(Box::new(FolderConfig {
            style: FolderStyle::Nested, auto_close: true, columns: 3, buttons: sub,
        }))));
    }
    pack_btns.push(DeckButton::simple("smart_shutdown_30", "Таймер 30 мин", "power", "TIMER", "#F43F5E", ButtonAction::ShutdownTimer { minutes: 30 }));

    cfg.pages = vec![
        DeckPage { id: "main".into(), name: "Главное".into(), icon: "layout-grid".into(), columns: 3, buttons: main_btns },
        DeckPage { id: "music".into(), name: music.map(|m| m.display_name.clone()).unwrap_or_else(|| "Яндекс Музыка".into()), icon: "music".into(), columns: 3, buttons: music_btns },
        DeckPage { id: "packs".into(), name: "Паки & Игры".into(), icon: "layers".into(), columns: 3, buttons: pack_btns },
    ];
    cfg.auto_switch_rules = vec![AutoSwitchRule { process_contains: mproc, page_id: "music".into(), enabled: true }];
    cfg
}

fn pretty_name(hint: &str, stem: &str, fallback: &str) -> String {
    let l = stem.to_ascii_lowercase();
    if l.contains("yamusic") { return "Яндекс Музыка".into(); }
    if l.contains("gravecord") { return "Gravecord".into(); }
    if l.contains("vesktop") { return "Vesktop".into(); }
    if l.contains("ayugram") { return "AyuGram".into(); }
    if l.contains("obs64") { return "OBS Studio".into(); }
    let t = hint.trim();
    if !t.is_empty() && t.len() <= 24 { t.into() } else if !stem.is_empty() { stem.into() } else { fallback.into() }
}

fn collect_files(
    dir: &Path,
    src: &str,
    depth: usize,
    out: &mut Vec<(String, PathBuf, Vec<String>, String)>,
    seen: &mut HashSet<String>,
) {
    if depth == 0 || !dir.exists() { return; }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth > 1 { collect_files(&p, src, depth - 1, out, seen); }
            continue;
        }
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
        let lbl = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
        if ext == "lnk" {
            if let Some((t, args)) = resolve_lnk(&p)
                && seen.insert(t.to_string_lossy().to_ascii_lowercase())
            {
                out.push((lbl, t, args, src.into()));
            }
        } else if ext == "exe" && seen.insert(p.to_string_lossy().to_ascii_lowercase()) {
            out.push((lbl, p, vec![], src.into()));
        }
    }
}

#[cfg(windows)]
fn resolve_lnk(lnk: &Path) -> Option<(PathBuf, Vec<String>)> {
    use crate::util::{ComGuard, wide_null};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ};
    use windows::Win32::UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink};
    use windows::core::{Interface, PCWSTR};

    let _com = ComGuard::init();
    let wide = wide_null(&lnk.to_string_lossy());
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;
        let mut tbuf = [0u16; 520];
        let mut fd = Default::default();
        link.GetPath(&mut tbuf, &mut fd, SLGP_RAWPATH.0 as u32).ok()?;
        let tlen = tbuf.iter().position(|&c| c == 0).unwrap_or(tbuf.len());
        let target = String::from_utf16_lossy(&tbuf[..tlen]);
        if target.trim().is_empty() { return None; }
        let mut abuf = [0u16; 520];
        let _ = link.GetArguments(&mut abuf);
        let alen = abuf.iter().position(|&c| c == 0).unwrap_or(abuf.len());
        let args = String::from_utf16_lossy(&abuf[..alen])
            .split_whitespace()
            .map(|s| s.trim_matches('"').to_string())
            .filter(|s| !s.is_empty())
            .collect();
        Some((PathBuf::from(target), args))
    }
}
#[cfg(not(windows))]
fn resolve_lnk(_lnk: &Path) -> Option<(PathBuf, Vec<String>)> { None }

fn discover_steam_games() -> Vec<DiscoveredGame> {
    let mut libs = Vec::new();
    for base in ["C:\\Program Files (x86)\\Steam", "C:\\Program Files\\Steam", "D:\\SteamLibrary", "D:\\Steam", "E:\\SteamLibrary"] {
        let p = PathBuf::from(base);
        if p.exists() {
            libs.push(p.clone());
            if let Ok(txt) = std::fs::read_to_string(p.join("steamapps\\libraryfolders.vdf")) {
                for line in txt.lines().filter(|l| l.trim().starts_with("\"path\"")) {
                    let parts: Vec<&str> = line.split('"').collect();
                    if parts.len() >= 4 {
                        let lib = PathBuf::from(parts[3].replace("\\\\", "\\"));
                        if lib.exists() && !libs.contains(&lib) { libs.push(lib); }
                    }
                }
            }
        }
    }
    let (mut games, mut seen) = (Vec::new(), HashSet::new());
    for lib in libs {
        let Ok(entries) = std::fs::read_dir(lib.join("steamapps")) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            let f = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !f.starts_with("appmanifest_") || !f.ends_with(".acf") { continue; }
            let Ok(txt) = std::fs::read_to_string(&p) else { continue };
            let app_id = vdf_field(&txt, "appid").unwrap_or_default();
            let name = vdf_field(&txt, "name").unwrap_or_default();
            if app_id.is_empty() || name.is_empty() || app_id == "228980" || !seen.insert(app_id.clone()) { continue; }
            games.push(DiscoveredGame {
                launch_uri: format!("steam://rungameid/{app_id}"),
                app_id,
                name,
                install_dir: vdf_field(&txt, "installdir").unwrap_or_default(),
            });
        }
    }
    games.sort_by_key(|g| g.name.to_ascii_lowercase());
    games
}

fn vdf_field(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    text.lines()
        .map(str::trim)
        .find(|l| l.starts_with(&needle))
        .and_then(|l| l.split('"').nth(3))
        .map(str::to_string)
}

// === Debounced Atomic Local Usage Analytics (unified here, zero disk I/O per click!) ===

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ButtonStat { clicks: u64, last_used_unix: i64 }

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct UsageStats { buttons: HashMap<String, ButtonStat> }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageSuggestion { pub button_id: String, pub label: String, pub page_name: String, pub clicks: u64, pub reason: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OptimizationReport { pub total_clicks: u64, pub promote_to_main: Vec<UsageSuggestion>, pub archive_to_folder: Vec<UsageSuggestion> }

struct AnalyticsInner { stats: UsageStats, dirty: bool, last_flush: Instant }

pub struct UsageAnalytics {
    path: PathBuf,
    inner: Mutex<AnalyticsInner>,
}

impl UsageAnalytics {
    pub fn load_near(config_path: &Path) -> Self {
        let path = config_path.parent().unwrap_or_else(|| Path::new(".")).join("usage_stats.json");
        let stats = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            path,
            inner: Mutex::new(AnalyticsInner { stats, dirty: false, last_flush: Instant::now() }),
        }
    }

    /// O(1) in-memory click counter with debounced atomic flush (at most once per 15s).
    pub fn record_click(&self, button_id: &str) {
        let mut g = lock_or_recover(&self.inner);
        let e = g.stats.buttons.entry(button_id.to_string()).or_default();
        e.clicks += 1;
        e.last_used_unix = Utc::now().timestamp();
        g.dirty = true;
        if g.last_flush.elapsed() >= Duration::from_secs(15) {
            if let Ok(json) = serde_json::to_vec_pretty(&g.stats) {
                let _ = util::write_atomic(&self.path, &json);
            }
            g.dirty = false;
            g.last_flush = Instant::now();
        }
    }

    pub fn flush(&self) {
        let mut g = lock_or_recover(&self.inner);
        if g.dirty {
            if let Ok(json) = serde_json::to_vec_pretty(&g.stats) {
                let _ = util::write_atomic(&self.path, &json);
            }
            g.dirty = false;
            g.last_flush = Instant::now();
        }
    }

    pub fn analyze(&self, cfg: &DeckConfig) -> OptimizationReport {
        let stats = lock_or_recover(&self.inner).stats.clone();
        let total_clicks: u64 = stats.buttons.values().map(|s| s.clicks).sum();
        let now = Utc::now().timestamp();
        let mut promote_to_main = Vec::new();
        let mut archive_to_folder = Vec::new();

        for (pi, page) in cfg.pages.iter().enumerate() {
            for btn in &page.buttons {
                let (clicks, last) = stats.buttons.get(&btn.id).map(|s| (s.clicks, s.last_used_unix)).unwrap_or((0, 0));
                if pi > 0 && clicks >= 5 {
                    promote_to_main.push(UsageSuggestion {
                        button_id: btn.id.clone(), label: btn.label.clone(), page_name: page.name.clone(),
                        clicks, reason: format!("Нажато {clicks} раз — удобно поднять на 1-й экран"),
                    });
                } else if pi == 0 && total_clicks >= 12 && (clicks == 0 || (last > 0 && now - last > 14 * 86400)) {
                    archive_to_folder.push(UsageSuggestion {
                        button_id: btn.id.clone(), label: btn.label.clone(), page_name: page.name.clone(), clicks,
                        reason: if clicks == 0 { "Ни разу не нажималась — можно убрать в папку".into() }
                            else { "Не нажималась более 14 дней — можно убрать в папку".into() },
                    });
                }
            }
        }
        promote_to_main.sort_by_key(|s| std::cmp::Reverse(s.clicks));
        promote_to_main.truncate(4);
        archive_to_folder.truncate(5);
        OptimizationReport { total_clicks, promote_to_main, archive_to_folder }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vdf_and_smart_builder_handle_forks() {
        assert_eq!(vdf_field("\"appid\"\t\"730\"\n\"name\"\t\"CS2\"", "appid").as_deref(), Some("730"));
        let report = DiscoveryReport {
            apps: vec![
                DiscoveredApp { family: "discord".into(), display_name: "Gravecord".into(), exe_path: "C:\\Gravecord.exe".into(), args: vec![], process_stem: "Gravecord".into(), icon_lucide: "message-circle".into(), exe_icon_key: None, accent: "#6366F1".into(), is_fork: true, source: "Desktop".into() },
                DiscoveredApp { family: "music".into(), display_name: "Яндекс Музыка".into(), exe_path: "C:\\yamusic-rs.exe".into(), args: vec![], process_stem: "yamusic-rs".into(), icon_lucide: "music".into(), exe_icon_key: None, accent: "#F59E0B".into(), is_fork: true, source: "Desktop".into() },
            ],
            ..Default::default()
        };
        let cfg = build_smart_config_from_report(&DeckConfig::default(), &report, &HashSet::new());
        assert_eq!(cfg.chat_mix.chat_process, "Gravecord");
        assert!(cfg.find_button("smart_chat_app").is_some());
    }
}
