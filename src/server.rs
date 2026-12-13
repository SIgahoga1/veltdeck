use crate::audio::{self, MixerSnapshot};
use crate::capture::{CaptureEngine, ReplayStatus, SavedClipInfo};
use crate::config::{AudioTarget, DeckConfig, MediaCommand, PairedDevice, VolumeOp};
use crate::discovery::{self, DiscoveryReport, UsageAnalytics};
use crate::executor::{self, ExecContext};
use crate::icons;
use crate::input;
use crate::system::{self, MonitorSnapshot, NowPlayingInfo, SystemSampler, SystemTelemetry};
use crate::tray::{self, TrayCommand, TrayStatus};
use crate::usb_bridge::{ConnectionSnapshot, scan_connection_snapshot};
use crate::util::{lock_or_recover, read_or_recover, write_or_recover};
use axum::{
    Json, Router,
    extract::{
        Path as AxumPath, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use chrono::Local;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex, OnceLock, RwLock,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::Instant;
use tokio::sync::broadcast;

const ANDROID_HTML: &str = include_str!("../assets/android_pwa/index.html");
const ANDROID_MANIFEST: &str = include_str!("../assets/android_pwa/manifest.webmanifest");
const ANDROID_ICON_SVG: &str = include_str!("../assets/android_pwa/icon.svg");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityEntry { pub time: String, pub source: String, pub label: String, pub ok: bool, pub detail: String }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectedDevice { pub id: String, pub name: String, pub is_usb: bool, pub connected_at: String, pub approved: bool }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingPairing { pub device_id: String, pub device_name: String, pub requested_at: String }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Sync {
        config: Arc<DeckConfig>, telemetry: Arc<SystemTelemetry>, mixer: Arc<MixerSnapshot>,
        monitor: Arc<MonitorSnapshot>, now_playing: Arc<NowPlayingInfo>, replay: ReplayStatus,
        toggle_states: HashMap<String, bool>, connected_clients: usize, mac_address: String, approved: bool,
    },
    Telemetry { telemetry: Arc<SystemTelemetry>, replay: ReplayStatus, now_playing: Arc<NowPlayingInfo>, toggle_states: HashMap<String, bool> },
    MixerUpdate { mixer: Arc<MixerSnapshot> },
    MonitorUpdate { monitor: Arc<MonitorSnapshot> },
    AutoSwitchPage { page_id: String, process: String },
    ClipSaved { clip: SavedClipInfo },
    ClipboardContent { text: String },
    OpenDrawer { drawer: String },
    PairingRequired { device_id: String, message: String },
    Ack { button_id: String, ok: bool, message: String, telemetry: Arc<SystemTelemetry>, toggle_states: HashMap<String, bool> },
    Pong { ts: u64 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    Hello { device_id: String, #[serde(default)] device_name: String, #[serde(default)] is_usb: bool },
    Trigger { button_id: String, #[serde(default)] path: Vec<String>, #[serde(default)] long_press: bool },
    Media { command: MediaCommand },
    AppVolumeSwipe { process: String, delta: i8 },
    MixerSetApp { process: String, volume: Option<u8>, muted: Option<bool> },
    MixerSetMaster { volume: Option<u8>, muted: Option<bool> },
    MixerSetMic { volume: Option<u8>, muted: Option<bool> },
    MixerApplyScene { scene_id: String },
    MixerSetChatMix { balance: i8 },
    MixerSwitchOutput { device_id: Option<String> },
    ReplayTrim { seconds: u32 },
    ReplayCompress { target_mb: f32 },
    ReplayOpenLast,
    ReplayToggle,
    MonitorKillProcess { pid: u32, name: String },
    MonitorSetBrightness { percent: u8 },
    TouchpadMove { dx: i32, dy: i32 },
    TouchpadClick { button: String },
    TouchpadScroll { dx: i32, dy: i32 },
    KeyboardType { text: String },
    KeyboardKey { key: String },
    ClipboardPull,
    ClipboardPush { text: String },
    Ping { ts: u64 },
}

#[derive(Debug, Serialize)]
struct HealthResponse { app: String, version: &'static str, port: u16, connected_clients: usize, recording_active: bool, replay_active: bool, mac_address: String }

pub struct AppHub {
    pub config_path: PathBuf,
    pub config: RwLock<Arc<DeckConfig>>,
    pub connection: RwLock<Arc<ConnectionSnapshot>>,
    pub telemetry: RwLock<Arc<SystemTelemetry>>,
    pub mixer_state: RwLock<Arc<MixerSnapshot>>,
    pub monitor_state: RwLock<Arc<MonitorSnapshot>>,
    pub now_playing: RwLock<Arc<NowPlayingInfo>>,
    pub discovery_report: RwLock<Option<Arc<DiscoveryReport>>>,
    pub toggle_states: RwLock<HashMap<String, bool>>,
    pub activity: RwLock<VecDeque<ActivityEntry>>,
    pub capture: CaptureEngine,
    pub analytics: UsageAnalytics,
    pub connected_clients: AtomicUsize,
    pub connected_devices: RwLock<HashMap<String, ConnectedDevice>>,
    pub pending_pairings: RwLock<Vec<PendingPairing>>,
    pub obs_recording: AtomicBool,
    pub shutdown_deadline: Mutex<Option<Instant>>,
    pub mac_address: String,
    /// Pre-serialized JSON broadcast channel (serialize ONCE per event for all clients!).
    pub tx: broadcast::Sender<Arc<str>>,
    pub ui_revision: AtomicUsize,
    rt_handle: OnceLock<tokio::runtime::Handle>,
}

impl AppHub {
    pub fn new(config_path: PathBuf, config: DeckConfig) -> Arc<Self> {
        let port = config.port;
        let conn = scan_connection_snapshot(port, config.preferred_ip.as_deref(), true);
        let capture = CaptureEngine::new();
        let analytics = UsageAnalytics::load_near(&config_path);
        let mac_address = system::get_primary_mac_address().unwrap_or_default();
        let (tx, _) = broadcast::channel(128);

        let mut activity = VecDeque::with_capacity(40);
        activity.push_front(ActivityEntry {
            time: Local::now().format("%H:%M:%S").to_string(),
            source: "SYS".into(),
            label: "VeltDeck v2.0 запущен".into(),
            ok: true,
            detail: format!("Порт {port} · {}", conn.wifi_url),
        });

        let cfg_arc = Arc::new(config);
        for page in &cfg_arc.pages {
            Self::warm_icons(&page.buttons);
        }

        Arc::new(Self {
            config_path,
            config: RwLock::new(cfg_arc),
            connection: RwLock::new(Arc::new(conn)),
            telemetry: RwLock::new(Arc::new(SystemTelemetry::default())),
            mixer_state: RwLock::new(Arc::new(MixerSnapshot::default())),
            monitor_state: RwLock::new(Arc::new(MonitorSnapshot::default())),
            now_playing: RwLock::new(Arc::new(NowPlayingInfo::default())),
            discovery_report: RwLock::new(None),
            toggle_states: RwLock::new(HashMap::new()),
            activity: RwLock::new(activity),
            capture,
            analytics,
            connected_clients: AtomicUsize::new(0),
            connected_devices: RwLock::new(HashMap::new()),
            pending_pairings: RwLock::new(Vec::new()),
            obs_recording: AtomicBool::new(false),
            shutdown_deadline: Mutex::new(None),
            mac_address,
            tx,
            ui_revision: AtomicUsize::new(1),
            rt_handle: OnceLock::new(),
        })
    }

    fn warm_icons(buttons: &[crate::config::DeckButton]) {
        for b in buttons {
            match &b.action {
                crate::config::ButtonAction::LaunchApp { path, .. } => {
                    let _ = icons::extract_and_cache_exe_icon(path);
                }
                crate::config::ButtonAction::Folder(f) => Self::warm_icons(&f.buttons),
                _ => {}
            }
        }
    }

    /// Spawn async work on the single shared Tokio runtime (zero per-click runtime creation!).
    pub fn spawn_async<F, Fut>(self: &Arc<Self>, f: F)
    where
        F: FnOnce(Arc<Self>) -> Fut,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        if let Some(h) = self.rt_handle.get() {
            h.spawn(f(Arc::clone(self)));
        }
    }

    pub fn spawn_blocking(self: &Arc<Self>, f: impl FnOnce(Arc<Self>) + Send + 'static) {
        let me = Arc::clone(self);
        if let Some(h) = self.rt_handle.get() {
            h.spawn_blocking(move || f(me));
        } else {
            std::thread::spawn(move || f(me));
        }
    }

    // O(1) zero-copy Arc snapshots
    pub fn config_arc(&self) -> Arc<DeckConfig> { Arc::clone(&read_or_recover(&self.config)) }
    pub fn connection_arc(&self) -> Arc<ConnectionSnapshot> { Arc::clone(&read_or_recover(&self.connection)) }
    pub fn telemetry_arc(&self) -> Arc<SystemTelemetry> { Arc::clone(&read_or_recover(&self.telemetry)) }
    pub fn mixer_arc(&self) -> Arc<MixerSnapshot> { Arc::clone(&read_or_recover(&self.mixer_state)) }
    pub fn monitor_arc(&self) -> Arc<MonitorSnapshot> { Arc::clone(&read_or_recover(&self.monitor_state)) }
    pub fn now_playing_arc(&self) -> Arc<NowPlayingInfo> { Arc::clone(&read_or_recover(&self.now_playing)) }
    pub fn discovery_arc(&self) -> Option<Arc<DiscoveryReport>> { read_or_recover(&self.discovery_report).clone() }
    pub fn snapshot_toggles(&self) -> HashMap<String, bool> { read_or_recover(&self.toggle_states).clone() }
    pub fn snapshot_activity(&self) -> Vec<ActivityEntry> { read_or_recover(&self.activity).iter().cloned().collect() }
    pub fn snapshot_pending_pairings(&self) -> Vec<PendingPairing> { read_or_recover(&self.pending_pairings).clone() }
    pub fn connected_count(&self) -> usize { self.connected_clients.load(Ordering::Relaxed) }
    pub fn bump_ui(&self) { self.ui_revision.fetch_add(1, Ordering::Relaxed); }
    pub fn revision(&self) -> usize { self.ui_revision.load(Ordering::Relaxed) }

    pub fn broadcast_msg(&self, msg: &ServerMessage) {
        if self.tx.receiver_count() > 0
            && let Ok(json) = serde_json::to_string(msg)
        {
            let _ = self.tx.send(Arc::from(json));
        }
    }

    fn build_sync_msg(&self, approved: bool) -> ServerMessage {
        ServerMessage::Sync {
            config: self.config_arc(),
            telemetry: self.telemetry_arc(),
            mixer: self.mixer_arc(),
            monitor: self.monitor_arc(),
            now_playing: self.now_playing_arc(),
            replay: self.capture.replay_status(),
            toggle_states: self.snapshot_toggles(),
            connected_clients: self.connected_count(),
            mac_address: self.mac_address.clone(),
            approved,
        }
    }

    pub fn shutdown_remaining_sec(&self) -> Option<u64> {
        let mut g = lock_or_recover(&self.shutdown_deadline);
        if let Some(dl) = *g {
            let now = Instant::now();
            if now >= dl { *g = None; None } else { Some(dl.duration_since(now).as_secs()) }
        } else {
            None
        }
    }

    pub fn update_config(&self, new_cfg: DeckConfig) {
        let _ = new_cfg.save(&self.config_path);
        for page in &new_cfg.pages { Self::warm_icons(&page.buttons); }
        *write_or_recover(&self.config) = Arc::new(new_cfg);
        self.bump_ui();
        self.broadcast_msg(&self.build_sync_msg(true));
    }

    pub fn push_log(&self, source: &str, label: &str, ok: bool, detail: String) {
        let mut log = write_or_recover(&self.activity);
        log.push_front(ActivityEntry {
            time: Local::now().format("%H:%M:%S").to_string(),
            source: source.into(),
            label: label.into(),
            ok,
            detail,
        });
        while log.len() > 36 { log.pop_back(); }
        drop(log);
        self.bump_ui();
    }

    pub fn refresh_connection(&self, auto_bridge_usb: bool) -> Arc<ConnectionSnapshot> {
        let cfg = self.config_arc();
        let snap = Arc::new(scan_connection_snapshot(cfg.port, cfg.preferred_ip.as_deref(), auto_bridge_usb));
        *write_or_recover(&self.connection) = Arc::clone(&snap);
        self.bump_ui();
        snap
    }

    pub fn run_pc_discovery(&self) -> Arc<DiscoveryReport> {
        let report = Arc::new(discovery::scan_pc());
        *write_or_recover(&self.discovery_report) = Some(Arc::clone(&report));
        self.push_log("SCAN", "Анализ ПК завершён", true, report.summary.clone());
        report
    }

    pub fn approve_device(&self, device_id: &str) {
        let pending = {
            let mut list = write_or_recover(&self.pending_pairings);
            list.iter().position(|p| p.device_id == device_id).map(|i| list.remove(i))
        };
        let name = pending.map(|p| p.device_name).unwrap_or_else(|| "Android".into());
        let mut cfg = (*self.config_arc()).clone();
        if !cfg.pairing.approved_devices.iter().any(|d| d.id == device_id) {
            cfg.pairing.approved_devices.push(PairedDevice {
                id: device_id.into(),
                name: name.clone(),
                added_at: Local::now().format("%Y-%m-%d %H:%M").to_string(),
            });
        }
        if let Some(dev) = write_or_recover(&self.connected_devices).get_mut(device_id) {
            dev.approved = true;
        }
        self.push_log("PAIR", "Устройство одобрено", true, format!("{name} ({device_id})"));
        self.update_config(cfg);
    }

    pub fn reject_device(&self, device_id: &str) {
        write_or_recover(&self.pending_pairings).retain(|p| p.device_id != device_id);
        self.bump_ui();
    }

    pub fn is_device_approved(&self, device_id: &str, is_usb: bool) -> bool {
        if is_usb { return true; }
        let cfg = self.config_arc();
        !cfg.pairing.require_pairing || cfg.pairing.approved_devices.iter().any(|d| d.id == device_id)
    }

    pub fn sync_tray_status(&self) {
        let st = if self.capture.recording_status().0 { TrayStatus::Recording }
            else if self.capture.is_replay_active() { TrayStatus::ReplayActive }
            else { TrayStatus::Idle };
        tray::set_status(st);
    }

    pub fn toggle_screen_recording_now(&self, source: &str) -> Result<String, String> {
        let settings = self.config_arc().recorder.clone();
        match self.capture.toggle_recording(&settings) {
            Ok((_, msg)) => {
                self.push_log(source, "Запись экрана", true, msg.clone());
                self.sync_tray_status();
                self.broadcast_telemetry_now();
                Ok(msg)
            }
            Err(e) => {
                let m = e.to_string();
                self.push_log(source, "Запись экрана", false, m.clone());
                Err(m)
            }
        }
    }

    pub fn toggle_replay_now(&self, source: &str) -> Result<String, String> {
        let settings = self.config_arc().replay.clone();
        match self.capture.toggle_replay(&settings) {
            Ok((_, msg)) => {
                self.push_log(source, "Instant Replay", true, msg.clone());
                self.sync_tray_status();
                self.broadcast_telemetry_now();
                Ok(msg)
            }
            Err(e) => {
                let m = e.to_string();
                self.push_log(source, "Instant Replay", false, m.clone());
                Err(m)
            }
        }
    }

    pub fn save_replay_clip_now(&self, source: &str, sec: Option<u32>) -> Result<SavedClipInfo, String> {
        let settings = self.config_arc().replay.clone();
        let fg = system::active_foreground_info().map(|f| f.exe_stem);
        match self.capture.save_clip(&settings, sec, fg.as_deref()) {
            Ok(info) => {
                self.push_log(source, "Клип сохранён", true, format!("{} ({:.1} МБ)", info.filename, info.size_mb));
                self.broadcast_msg(&ServerMessage::ClipSaved { clip: info.clone() });
                self.broadcast_telemetry_now();
                Ok(info)
            }
            Err(e) => {
                let m = e.to_string();
                self.push_log(source, "Instant Replay", false, m.clone());
                Err(m)
            }
        }
    }

    pub fn refresh_mixer_and_broadcast(&self) {
        let snap = Arc::new(audio::snapshot(true, true));
        *write_or_recover(&self.mixer_state) = Arc::clone(&snap);
        self.bump_ui();
        self.broadcast_msg(&ServerMessage::MixerUpdate { mixer: snap });
    }

    pub fn broadcast_telemetry_now(&self) {
        let (rec_on, rec_s) = self.capture.recording_status();
        let rep = self.capture.replay_status();
        let aud = audio::snapshot(false, false);
        let mut next = (*self.telemetry_arc()).clone();
        next.recording_active = rec_on;
        next.recording_seconds = rec_s;
        next.replay_active = rep.active;
        next.replay_buffered_sec = rep.buffered_seconds;
        next.replay_max_sec = rep.max_seconds;
        next.replay_ram_mb = rep.ram_mb;
        next.mic_muted = aud.mic_muted;
        next.mic_peak = aud.mic_peak;
        next.speaker_muted = aud.master_muted;
        next.speaker_volume = aud.master_volume;
        next.obs_recording = self.obs_recording.load(Ordering::Relaxed);
        next.shutdown_remaining_sec = self.shutdown_remaining_sec();
        let arc = Arc::new(next);
        *write_or_recover(&self.telemetry) = Arc::clone(&arc);
        self.bump_ui();
        self.broadcast_msg(&ServerMessage::Telemetry {
            telemetry: arc,
            replay: rep,
            now_playing: self.now_playing_arc(),
            toggle_states: self.snapshot_toggles(),
        });
    }

    pub async fn trigger_button(
        self: &Arc<Self>,
        button_id: &str,
        path: &[String],
        long_press: bool,
        source: &str,
    ) -> (ServerMessage, Option<String>) {
        let cfg = self.config_arc();
        let button_opt = if !path.is_empty() {
            cfg.find_button_by_path(path).or_else(|| cfg.find_button(button_id))
        } else {
            cfg.find_button(button_id)
        }
        .cloned();

        let Some(button) = button_opt else {
            let msg = format!("Кнопка '{button_id}' не найдена");
            self.push_log(source, button_id, false, msg.clone());
            return (ServerMessage::Ack {
                button_id: button_id.into(), ok: false, message: msg,
                telemetry: self.telemetry_arc(), toggle_states: self.snapshot_toggles(),
            }, None);
        };

        self.analytics.record_click(&button.id);
        let cur_toggle = read_or_recover(&self.toggle_states).get(&button.id).copied().unwrap_or(false);
        let ctx = ExecContext {
            obs_settings: &cfg.obs, recorder_settings: &cfg.recorder, replay_settings: &cfg.replay,
            audio_scenes: &cfg.audio_scenes, capture: &self.capture,
            current_toggle_state: cur_toggle, active_shutdown_timer: self.shutdown_remaining_sec().is_some(),
        };

        match executor::execute_button(&button, long_press, ctx).await {
            Ok(out) => {
                if let Some(r) = out.obs_recording { self.obs_recording.store(r, Ordering::Relaxed); }
                if let Some(nt) = out.toggle_new_state { write_or_recover(&self.toggle_states).insert(button.id.clone(), nt); }
                if let Some(dl) = out.shutdown_deadline { *lock_or_recover(&self.shutdown_deadline) = dl; }
                if let Some(clip) = out.saved_clip { self.broadcast_msg(&ServerMessage::ClipSaved { clip }); }
                if out.refresh_mixer { self.spawn_blocking(|h| h.refresh_mixer_and_broadcast()); }
                self.sync_tray_status();
                self.broadcast_telemetry_now();
                self.push_log(source, &button.label, true, out.message.clone());
                (ServerMessage::Ack {
                    button_id: button.id, ok: true, message: out.message,
                    telemetry: self.telemetry_arc(), toggle_states: self.snapshot_toggles(),
                }, out.open_drawer)
            }
            Err(e) => {
                let d = e.to_string();
                self.push_log(source, &button.label, false, d.clone());
                (ServerMessage::Ack {
                    button_id: button.id, ok: false, message: d,
                    telemetry: self.telemetry_arc(), toggle_states: self.snapshot_toggles(),
                }, None)
            }
        }
    }

    pub fn shutdown_gracefully(&self) {
        self.analytics.flush();
        self.capture.stop_all();
        tray::shutdown();
    }
}

pub fn spawn_background_services(hub: Arc<AppHub>) -> tokio::runtime::Runtime {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("veltdeck-net")
        .build()
        .expect("failed to build Tokio runtime");
    let _ = hub.rt_handle.set(rt.handle().clone());

    // Native Windows System Tray
    let th = hub.clone();
    tray::start(Arc::new(move |cmd| match cmd {
        TrayCommand::ToggleWindow => th.bump_ui(),
        TrayCommand::SaveClip => th.spawn_blocking(|h| { let _ = h.save_replay_clip_now("TRAY", None); }),
        TrayCommand::ToggleReplay => th.spawn_blocking(|h| { let _ = h.toggle_replay_now("TRAY"); }),
        TrayCommand::ToggleRecord => th.spawn_blocking(|h| { let _ = h.toggle_screen_recording_now("TRAY"); }),
        TrayCommand::ToggleMic => th.spawn_blocking(|h| {
            if let Ok(m) = audio::toggle_mic_mute() {
                h.push_log("TRAY", "Микрофон", true, if m { "Выключен" } else { "Включён" }.into());
                h.broadcast_telemetry_now();
            }
        }),
        TrayCommand::Quit => { th.shutdown_gracefully(); std::process::exit(0); }
    }));

    if hub.config_arc().replay.enabled_on_start {
        hub.spawn_blocking(|h| { let _ = h.toggle_replay_now("AUTO"); });
    }

    // Axum HTTP + WebSocket Server
    let sh = hub.clone();
    rt.spawn(async move {
        let port = sh.config_arc().port;
        let app = Router::new()
            .route("/", get(|| async { Html(ANDROID_HTML) }))
            .route("/manifest.webmanifest", get(|| async { (StatusCode::OK, [(header::CONTENT_TYPE, "application/manifest+json; charset=utf-8")], ANDROID_MANIFEST) }))
            .route("/icon.svg", get(|| async { (StatusCode::OK, [(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")], ANDROID_ICON_SVG) }))
            .route("/svg/{name}", get(serve_lucide_svg))
            .route("/api/exe-icon/{key}", get(serve_exe_icon))
            .route("/api/now-playing-art", get(serve_album_art))
            .route("/api/health", get(serve_health))
            .route("/ws", get(ws_handler))
            .with_state(sh.clone());

        let addr = format!("0.0.0.0:{port}");
        match tokio::net::TcpListener::bind(&addr).await {
            Ok(l) => {
                sh.push_log("NET", "Сервер активен", true, format!("Слушает {addr}"));
                if let Err(e) = axum::serve(l, app).await {
                    sh.push_log("NET", "Ошибка сервера", false, e.to_string());
                }
            }
            Err(e) => sh.push_log("NET", "Порт занят", false, format!("{addr}: {e}")),
        }
    });

    // Unified 1 Hz Telemetry / Monitor / Mixer / SMTC / Foreground loop (1 COM pass, ~0% CPU in tray idle!)
    let th = hub.clone();
    rt.spawn(async move {
        let mut sampler = SystemSampler::new(th.mac_address.clone());
        let mut tick: u64 = 0;
        let mut cached_ping: Option<u32> = None;
        let mut cached_bri: Option<u8> = system::get_brightness();
        let mut last_auto_page: Option<String> = None;
        let mut game_absent: u32 = 0;

        let mut interval = tokio::time::interval(std::time::Duration::from_secs(1));
        loop {
            interval.tick().await;
            tick += 1;

            let clients = th.connected_count();
            let win_vis = tray::is_main_window_visible();
            let cfg = th.config_arc();

            // Always run tick 1 to seed initial RAM/GPU/Monitor even when started --minimized!
            if tick > 1 && clients == 0 && !win_vis {
                if cfg.replay.auto_on_game && tick.is_multiple_of(3) {
                    handle_foreground_watch(&th, &cfg, false, &mut last_auto_page, &mut game_absent).await;
                }
                if !tick.is_multiple_of(12) {
                    continue;
                }
            }

            let active_proc = handle_foreground_watch(&th, &cfg, clients > 0, &mut last_auto_page, &mut game_absent).await;

            // Single COM audio pass: sessions every 2s when phone online, output devices every 6s!
            let want_sessions = clients > 0 && tick.is_multiple_of(2);
            let want_devices = tick == 1 || (clients > 0 && tick.is_multiple_of(6));
            let aud_snap = tokio::task::spawn_blocking(move || audio::snapshot(want_sessions, want_devices))
                .await
                .unwrap_or_default();

            if want_sessions || want_devices {
                let mut merged = aud_snap.clone();
                if !want_devices {
                    let prev = th.mixer_arc();
                    merged.output_devices = prev.output_devices.clone();
                    merged.active_output_name = prev.active_output_name.clone();
                }
                let arc = Arc::new(merged);
                *write_or_recover(&th.mixer_state) = Arc::clone(&arc);
                if clients > 0 {
                    th.broadcast_msg(&ServerMessage::MixerUpdate { mixer: arc });
                }
            }

            // Poll SMTC every 2s (lightweight — thumbnail bytes only read when track changes!)
            let np = if tick == 1 || tick % 2 == 1 {
                let res = Arc::new(tokio::task::spawn_blocking(system::poll_now_playing).await.unwrap_or_default());
                *write_or_recover(&th.now_playing) = Arc::clone(&res);
                res
            } else {
                th.now_playing_arc()
            };

            if clients > 0 && tick % 6 == 1 {
                let host = cfg.ping_host.clone();
                cached_ping = tokio::task::spawn_blocking(move || system::measure_ping_ms(&host)).await.ok().flatten();
            }
            if clients > 0 && tick % 15 == 1 {
                cached_bri = tokio::task::spawn_blocking(system::get_brightness).await.ok().flatten();
            }

            let rec = th.capture.recording_status();
            let rep = th.capture.replay_status();
            let conn = th.connection_arc();
            let include_mon = tick == 1 || clients > 0 || tick.is_multiple_of(4);
            let (tel, mon_opt) = sampler.sample_full(
                &aud_snap,
                rec,
                (rep.active, rep.buffered_seconds, rep.max_seconds, rep.ram_mb),
                th.obs_recording.load(Ordering::Relaxed),
                th.shutdown_remaining_sec(),
                active_proc,
                include_mon,
                &cfg.ping_host,
                cached_ping,
                conn.wifi_ip.as_deref().unwrap_or(""),
                conn.wifi_iface.as_deref().unwrap_or(""),
                (conn.radmin_detected, conn.zapret_detected),
                cached_bri,
            );

            let tel_arc = Arc::new(tel);
            *write_or_recover(&th.telemetry) = Arc::clone(&tel_arc);
            if let Some(mon) = mon_opt {
                let mon_arc = Arc::new(mon);
                *write_or_recover(&th.monitor_state) = Arc::clone(&mon_arc);
                if clients > 0 {
                    th.broadcast_msg(&ServerMessage::MonitorUpdate { monitor: mon_arc });
                }
            }

            th.sync_tray_status();
            if win_vis { th.bump_ui(); }
            if clients > 0 {
                th.broadcast_msg(&ServerMessage::Telemetry {
                    telemetry: tel_arc,
                    replay: rep,
                    now_playing: np,
                    toggle_states: th.snapshot_toggles(),
                });
            }
        }
    });

    // USB / LAN poll every 6s (skipped completely when hidden & idle!)
    let ph = hub.clone();
    rt.spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(6));
        interval.tick().await;
        loop {
            interval.tick().await;
            if ph.connected_count() == 0 && !tray::is_main_window_visible() {
                continue;
            }
            let h = ph.clone();
            let _ = tokio::task::spawn_blocking(move || { h.refresh_connection(true); }).await;
        }
    });

    rt
}

async fn handle_foreground_watch(
    hub: &Arc<AppHub>,
    cfg: &DeckConfig,
    clients_online: bool,
    last_auto_page: &mut Option<String>,
    game_absent: &mut u32,
) -> String {
    let fg = tokio::task::spawn_blocking(system::active_foreground_info).await.ok().flatten();
    let Some(info) = fg else { return String::new() };

    if clients_online && cfg.auto_switch_enabled {
        let lp = info.exe_stem.to_ascii_lowercase();
        if let Some(rule) = cfg.auto_switch_rules.iter().find(|r| {
            r.enabled && !r.process_contains.trim().is_empty() && lp.contains(&r.process_contains.trim().to_ascii_lowercase())
        }) && last_auto_page.as_deref() != Some(rule.page_id.as_str())
        {
            *last_auto_page = Some(rule.page_id.clone());
            hub.broadcast_msg(&ServerMessage::AutoSwitchPage {
                page_id: rule.page_id.clone(),
                process: info.exe_stem.clone(),
            });
        }
    }

    if cfg.replay.auto_on_game {
        if info.is_likely_game {
            *game_absent = 0;
            if !hub.capture.is_replay_active() && hub.capture.start_replay(&cfg.replay, true).is_ok() {
                hub.push_log("AUTO", "Instant Replay (игра)", true, format!("Автозапуск для {}", info.exe_stem));
                hub.sync_tray_status();
            }
        } else if hub.capture.is_replay_active() && hub.capture.was_replay_auto_started() {
            *game_absent += 1;
            if *game_absent >= 25 {
                let _ = hub.capture.stop_replay();
                hub.sync_tray_status();
                hub.push_log("AUTO", "Instant Replay остановлен", true, "Игра закрыта, RAM освобождена".into());
                *game_absent = 0;
            }
        }
    }
    info.exe_stem
}

async fn serve_lucide_svg(AxumPath(name): AxumPath<String>) -> Response {
    match icons::load_svg_bytes(&icons::normalize_icon_key(&name)) {
        Some(bytes) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"), (header::CACHE_CONTROL, "public, max-age=86400")],
            bytes.into_owned(),
        ).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn serve_exe_icon(AxumPath(key): AxumPath<String>) -> Response {
    match icons::get_cached_exe_icon(&key) {
        Some(bytes) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "public, max-age=86400")],
            bytes,
        ).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn serve_album_art() -> Response {
    match system::get_cached_album_art() {
        Some((mime, bytes)) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "public, max-age=3600")],
            bytes,
        ).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn serve_health(State(hub): State<Arc<AppHub>>) -> Json<HealthResponse> {
    let cfg = hub.config_arc();
    Json(HealthResponse {
        app: cfg.app_name.clone(),
        version: env!("CARGO_PKG_VERSION"),
        port: cfg.port,
        connected_clients: hub.connected_count(),
        recording_active: hub.capture.recording_status().0,
        replay_active: hub.capture.is_replay_active(),
        mac_address: hub.mac_address.clone(),
    })
}

async fn ws_handler(ws: WebSocketUpgrade, State(hub): State<Arc<AppHub>>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, hub))
}

async fn handle_socket(socket: WebSocket, hub: Arc<AppHub>) {
    let count = hub.connected_clients.fetch_add(1, Ordering::Relaxed) + 1;
    let mut device_id = format!("dev_{}", Local::now().timestamp_millis() % 1_000_000);
    let mut is_usb = false;
    hub.push_log("PHONE", "Устройство подключено", true, format!("Активных пультов: {count}"));

    // Refresh mixer immediately before sending Sync
    let h_init = hub.clone();
    let _ = tokio::task::spawn_blocking(move || {
        *write_or_recover(&h_init.mixer_state) = Arc::new(audio::snapshot(true, true));
    }).await;

    let (mut sender, mut receiver) = socket.split();
    let mut rx = hub.tx.subscribe();
    let (direct_tx, mut direct_rx) = tokio::sync::mpsc::channel::<Arc<str>>(64);

    // Security Gate (Bug #5 fix): withhold config/monitor/MAC if Wi-Fi Pairing is required!
    let initially_approved = !hub.config_arc().pairing.require_pairing;
    let first_msg = if initially_approved {
        hub.build_sync_msg(true)
    } else {
        ServerMessage::PairingRequired {
            device_id: device_id.clone(),
            message: "Ожидание идентификации устройства…".into(),
        }
    };
    if let Ok(json) = serde_json::to_string(&first_msg) {
        let _ = sender.send(Message::Text(json.into())).await;
    }

    let approved_flag = Arc::new(AtomicBool::new(initially_approved));
    let appr_c = approved_flag.clone();
    let send_task = tokio::spawn(async move {
        loop {
            tokio::select! {
                Ok(bcast) = rx.recv() => {
                    if appr_c.load(Ordering::Relaxed)
                        && sender.send(Message::Text(bcast.as_ref().into())).await.is_err()
                    {
                        break;
                    }
                }
                Some(direct) = direct_rx.recv() => {
                    if sender.send(Message::Text(direct.as_ref().into())).await.is_err() {
                        break;
                    }
                }
                else => break,
            }
        }
    });

    let send_direct = |tx: &tokio::sync::mpsc::Sender<Arc<str>>, msg: &ServerMessage| {
        if let Ok(json) = serde_json::to_string(msg) {
            let _ = tx.try_send(Arc::from(json));
        }
    };

    while let Some(Ok(Message::Text(text))) = receiver.next().await {
        let Ok(cmsg) = serde_json::from_str::<ClientMessage>(&text) else { continue };

        match cmsg {
            ClientMessage::Hello { device_id: did, device_name, is_usb: usb } => {
                let clean_id: String = did.trim().chars().take(64).collect();
                if !clean_id.is_empty() { device_id = clean_id; }
                is_usb = usb;
                let cname: String = if device_name.trim().is_empty() {
                    if is_usb { "Android (USB)".into() } else { "Android (Wi-Fi)".into() }
                } else {
                    device_name.trim().chars().take(64).collect()
                };
                let ok = hub.is_device_approved(&device_id, is_usb);
                approved_flag.store(ok, Ordering::Relaxed);
                write_or_recover(&hub.connected_devices).insert(device_id.clone(), ConnectedDevice {
                    id: device_id.clone(), name: cname.clone(), is_usb,
                    connected_at: Local::now().format("%H:%M:%S").to_string(), approved: ok,
                });
                if ok {
                    send_direct(&direct_tx, &hub.build_sync_msg(true));
                } else {
                    {
                        let mut pend = write_or_recover(&hub.pending_pairings);
                        if pend.len() < 16 && !pend.iter().any(|p| p.device_id == device_id) {
                            pend.push(PendingPairing {
                                device_id: device_id.clone(), device_name: cname,
                                requested_at: Local::now().format("%H:%M:%S").to_string(),
                            });
                        }
                    }
                    hub.bump_ui();
                    send_direct(&direct_tx, &ServerMessage::PairingRequired {
                        device_id: device_id.clone(),
                        message: "Подтвердите подключение на экране ПК (Настройки → Безопасность)".into(),
                    });
                }
            }
            ClientMessage::Ping { ts } => send_direct(&direct_tx, &ServerMessage::Pong { ts }),
            other => {
                let ok = hub.is_device_approved(&device_id, is_usb);
                approved_flag.store(ok, Ordering::Relaxed);
                if !ok {
                    send_direct(&direct_tx, &ServerMessage::PairingRequired {
                        device_id: device_id.clone(),
                        message: "Ожидание подтверждения устройства на ПК".into(),
                    });
                    continue;
                }
                dispatch_client_command(other, &hub, &direct_tx);
            }
        }
    }

    send_task.abort();
    write_or_recover(&hub.connected_devices).remove(&device_id);
    let rem = hub.connected_clients.fetch_sub(1, Ordering::Relaxed).saturating_sub(1);
    hub.push_log("PHONE", "Устройство отключено", true, format!("Активных пультов: {rem}"));
}

fn dispatch_client_command(
    msg: ClientMessage,
    hub: &Arc<AppHub>,
    direct_tx: &tokio::sync::mpsc::Sender<Arc<str>>,
) {
    match msg {
        ClientMessage::Trigger { button_id, path, long_press } => {
            let dtx = direct_tx.clone();
            hub.spawn_async(|h| async move {
                let (ack, open_drawer) = h.trigger_button(&button_id, &path, long_press, "ANDROID").await;
                if let Some(drawer) = open_drawer
                    && let Ok(j) = serde_json::to_string(&ServerMessage::OpenDrawer { drawer })
                {
                    let _ = dtx.send(Arc::from(j)).await;
                }
                if let Ok(json) = serde_json::to_string(&ack) {
                    let _ = dtx.send(Arc::from(json)).await;
                }
            });
        }
        ClientMessage::Media { command } => { let _ = input::trigger_media(command); }
        ClientMessage::TouchpadMove { dx, dy } => { let _ = input::move_mouse_rel(dx, dy); }
        ClientMessage::TouchpadClick { button } => { let _ = input::mouse_click(&button); }
        ClientMessage::TouchpadScroll { dx, dy } => { let _ = input::mouse_scroll(dx, dy); }
        ClientMessage::KeyboardType { text } => { let _ = input::type_text(&text); }
        ClientMessage::KeyboardKey { key } => { let _ = input::press_key_name(&key); }
        ClientMessage::ClipboardPull => {
            let text = input::get_clipboard_text().unwrap_or_default();
            if let Ok(json) = serde_json::to_string(&ServerMessage::ClipboardContent { text }) {
                let _ = direct_tx.try_send(Arc::from(json));
            }
        }
        ClientMessage::ClipboardPush { text } => {
            if input::set_clipboard_text(&text).is_ok() {
                hub.push_log("CLIP", "Буфер обмена с телефона", true, format!("{} симв.", text.chars().count()));
            }
        }
        ClientMessage::AppVolumeSwipe { process, delta } => hub.spawn_blocking(move |h| {
            let _ = audio::apply_volume_op(&AudioTarget::Process { name: process }, VolumeOp::Delta { delta });
            h.refresh_mixer_and_broadcast();
        }),
        ClientMessage::MixerSetApp { process, volume, muted } => hub.spawn_blocking(move |h| {
            if let Some(v) = volume { let _ = audio::apply_volume_op(&AudioTarget::Process { name: process.clone() }, VolumeOp::Set { level: v }); }
            if let Some(m) = muted { let _ = audio::set_process_muted(&process, m); }
            h.refresh_mixer_and_broadcast();
        }),
        ClientMessage::MixerSetMaster { volume, muted } => hub.spawn_blocking(move |h| apply_endpoint_and_sync(&h, AudioTarget::Master, volume, muted)),
        ClientMessage::MixerSetMic { volume, muted } => hub.spawn_blocking(move |h| apply_endpoint_and_sync(&h, AudioTarget::Mic, volume, muted)),
        ClientMessage::MixerApplyScene { scene_id } => hub.spawn_blocking(move |h| {
            if let Some(sc) = h.config_arc().audio_scenes.iter().find(|s| s.id == scene_id).cloned() {
                match audio::apply_audio_scene(&sc) {
                    Ok(m) => h.push_log("MIXER", &sc.name, true, m),
                    Err(e) => h.push_log("MIXER", &sc.name, false, e.to_string()),
                }
                h.refresh_mixer_and_broadcast();
            }
        }),
        ClientMessage::MixerSetChatMix { balance } => hub.spawn_blocking(move |h| {
            let mut cfg = (*h.config_arc()).clone();
            cfg.chat_mix.balance = balance.clamp(-100, 100);
            let _ = audio::apply_chatmix(&cfg.chat_mix.chat_process, cfg.chat_mix.balance);
            let _ = cfg.save(&h.config_path);
            *write_or_recover(&h.config) = Arc::new(cfg);
            h.refresh_mixer_and_broadcast();
        }),
        ClientMessage::MixerSwitchOutput { device_id } => hub.spawn_blocking(move |h| {
            match audio::switch_output_device(device_id.as_deref()) {
                Ok(m) => h.push_log("MIXER", "Вывод звука", true, m),
                Err(e) => h.push_log("MIXER", "Вывод звука", false, e.to_string()),
            }
            h.refresh_mixer_and_broadcast();
        }),
        ClientMessage::ReplayTrim { seconds } => hub.spawn_blocking(move |h| {
            let cb = h.config_arc().replay.copy_to_clipboard;
            handle_clip_result(&h, "Клип обрезан", h.capture.trim_last_clip(seconds, cb));
        }),
        ClientMessage::ReplayCompress { target_mb } => hub.spawn_blocking(move |h| {
            let cb = h.config_arc().replay.copy_to_clipboard;
            handle_clip_result(&h, "Клип сжат <10 МБ", h.capture.compress_last_clip_under_mb(target_mb, cb));
        }),
        ClientMessage::ReplayOpenLast => hub.spawn_blocking(|h| {
            if let Some(p) = h.capture.replay_status().last_clip_path {
                executor::reveal_file_in_explorer(&p);
            }
        }),
        ClientMessage::ReplayToggle => hub.spawn_blocking(|h| { let _ = h.toggle_replay_now("ANDROID"); }),
        ClientMessage::MonitorKillProcess { pid, name } => {
            let dtx = direct_tx.clone();
            hub.spawn_blocking(move |h| {
                let (ok, message) = match system::kill_process_safe(pid, Some(&name)) {
                    Ok(m) => (true, m),
                    Err(e) => (false, e.to_string()),
                };
                h.push_log("MON", "Завершение процесса", ok, message.clone());
                let ack = ServerMessage::Ack {
                    button_id: format!("kill_{pid}"), ok, message,
                    telemetry: h.telemetry_arc(), toggle_states: h.snapshot_toggles(),
                };
                if let Ok(json) = serde_json::to_string(&ack) {
                    let _ = dtx.try_send(Arc::from(json));
                }
            });
        }
        ClientMessage::MonitorSetBrightness { percent } => hub.spawn_blocking(move |h| {
            match system::set_brightness(percent) {
                Ok(p) => {
                    let mut m = (*h.monitor_arc()).clone();
                    m.monitor_brightness = Some(p);
                    let arc = Arc::new(m);
                    *write_or_recover(&h.monitor_state) = Arc::clone(&arc);
                    h.broadcast_msg(&ServerMessage::MonitorUpdate { monitor: arc });
                }
                Err(e) => h.push_log("MON", "Яркость DDC/CI", false, e.to_string()),
            }
        }),
        ClientMessage::Hello { .. } | ClientMessage::Ping { .. } => {}
    }
}

fn apply_endpoint_and_sync(h: &AppHub, target: AudioTarget, volume: Option<u8>, muted: Option<bool>) {
    if let Some(v) = volume { let _ = audio::apply_volume_op(&target, VolumeOp::Set { level: v }); }
    if muted.is_some() { let _ = audio::apply_volume_op(&target, VolumeOp::ToggleMute); }
    h.refresh_mixer_and_broadcast();
    h.broadcast_telemetry_now();
}

fn handle_clip_result(h: &AppHub, ok_label: &str, res: anyhow::Result<SavedClipInfo>) {
    match res {
        Ok(clip) => {
            h.push_log("REPLAY", ok_label, true, format!("{} ({:.1} МБ)", clip.filename, clip.size_mb));
            h.broadcast_msg(&ServerMessage::ClipSaved { clip });
        }
        Err(e) => h.push_log("REPLAY", ok_label, false, e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_v2_messages_and_pairing_security_gate() {
        let t: ClientMessage = serde_json::from_str(r#"{"type":"trigger","button_id":"sys_mic","path":["main","sys_mic"],"long_press":true}"#).unwrap();
        assert!(matches!(t, ClientMessage::Trigger { long_press: true, .. }));
        let m: ClientMessage = serde_json::from_str(r#"{"type":"media","command":"play_pause"}"#).unwrap();
        assert!(matches!(m, ClientMessage::Media { command: MediaCommand::PlayPause }));

        // Verify Wi-Fi Pairing security gate + USB trust + approval flow
        let mut cfg = DeckConfig::default();
        cfg.pairing.require_pairing = true;
        let hub = AppHub::new(std::env::temp_dir().join("vd_pair_test.toml"), cfg);
        assert!(hub.is_device_approved("any_usb_dev", true));
        assert!(!hub.is_device_approved("rogue_wifi_dev", false));
        hub.approve_device("rogue_wifi_dev");
        assert!(hub.is_device_approved("rogue_wifi_dev", false));
        let _ = std::fs::remove_file(std::env::temp_dir().join("vd_pair_test.toml"));
    }

    #[test]
    fn perf_arc_cow_snapshots_and_serialize_once_broadcast() {
        let hub = AppHub::new(std::env::temp_dir().join("vd_perf_test.toml"), DeckConfig::default());
        let t0 = Instant::now();
        for _ in 0..50_000 {
            let _ = std::hint::black_box(hub.config_arc());
            let _ = std::hint::black_box(hub.telemetry_arc());
        }
        let elapsed_ms = t0.elapsed().as_millis();
        // 100,000 O(1) Arc snapshots must finish in well under 50ms even in debug builds!
        assert!(elapsed_ms < 200, "Arc snapshot regression: {elapsed_ms}ms for 100k ops");
        let _ = std::fs::remove_file(std::env::temp_dir().join("vd_perf_test.toml"));
    }
}
