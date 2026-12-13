use crate::analytics::UsageAnalytics;
use crate::config::{AudioTarget, DeckConfig, PairedDevice, VolumeOp};
use crate::ddc;
use crate::discovery::{self, DiscoveryReport};
use crate::exe_icon;
use crate::executor::{self, ExecContext};
use crate::icons;
use crate::mixer::{self, MixerSnapshot};
use crate::monitor::{self, MonitorSnapshot, SystemMonitor};
use crate::recorder::ScreenRecorder;
use crate::remote_input;
use crate::replay::{InstantReplayEngine, ReplayStatus, SavedClipInfo};
use crate::smtc::{self, NowPlayingInfo};
use crate::telemetry::{SystemTelemetry, TelemetrySampler};
use crate::tray::{self, TrayCommand, TrayStatus};
use crate::usb_bridge::{ConnectionSnapshot, scan_connection_snapshot};
use crate::window_watch;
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
    Arc, Mutex, RwLock,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::Instant;
use tokio::sync::broadcast;

const ANDROID_HTML: &str = include_str!("../assets/android_pwa/index.html");
const ANDROID_MANIFEST: &str = include_str!("../assets/android_pwa/manifest.webmanifest");
const ANDROID_ICON_SVG: &str = include_str!("../assets/android_pwa/icon.svg");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityEntry {
    pub time: String,
    pub source: String,
    pub label: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectedDevice {
    pub id: String,
    pub name: String,
    pub is_usb: bool,
    pub connected_at: String,
    pub approved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingPairing {
    pub device_id: String,
    pub device_name: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Sync {
        config: DeckConfig,
        telemetry: SystemTelemetry,
        mixer: MixerSnapshot,
        monitor: MonitorSnapshot,
        now_playing: NowPlayingInfo,
        replay: ReplayStatus,
        toggle_states: HashMap<String, bool>,
        connected_clients: usize,
        mac_address: String,
        approved: bool,
    },
    Telemetry {
        telemetry: SystemTelemetry,
        replay: ReplayStatus,
        now_playing: NowPlayingInfo,
        toggle_states: HashMap<String, bool>,
    },
    MixerUpdate {
        mixer: MixerSnapshot,
    },
    MonitorUpdate {
        monitor: MonitorSnapshot,
    },
    AutoSwitchPage {
        page_id: String,
        process: String,
    },
    ClipSaved {
        clip: SavedClipInfo,
    },
    ClipboardContent {
        text: String,
    },
    OpenDrawer {
        drawer: String,
    },
    PairingRequired {
        device_id: String,
        message: String,
    },
    Ack {
        button_id: String,
        ok: bool,
        message: String,
        telemetry: SystemTelemetry,
        toggle_states: HashMap<String, bool>,
    },
    Pong {
        ts: u64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    Hello {
        device_id: String,
        #[serde(default)]
        device_name: String,
        #[serde(default)]
        is_usb: bool,
    },
    Trigger {
        button_id: String,
        #[serde(default)]
        path: Vec<String>,
        #[serde(default)]
        long_press: bool,
    },
    AppVolumeSwipe {
        process: String,
        delta: i8,
    },
    MixerSetApp {
        process: String,
        volume: Option<u8>,
        muted: Option<bool>,
    },
    MixerSetMaster {
        volume: Option<u8>,
        muted: Option<bool>,
    },
    MixerSetMic {
        volume: Option<u8>,
        muted: Option<bool>,
    },
    MixerApplyScene {
        scene_id: String,
    },
    MixerSetChatMix {
        balance: i8,
    },
    MixerSwitchOutput {
        device_id: Option<String>,
    },
    ReplayTrim {
        seconds: u32,
    },
    ReplayCompress {
        target_mb: f32,
    },
    ReplayOpenLast,
    ReplayToggle,
    MonitorKillProcess {
        pid: u32,
        name: String,
    },
    MonitorSetBrightness {
        percent: u8,
    },
    TouchpadMove {
        dx: i32,
        dy: i32,
    },
    TouchpadClick {
        button: String,
    },
    TouchpadScroll {
        dx: i32,
        dy: i32,
    },
    KeyboardType {
        text: String,
    },
    KeyboardKey {
        key: String,
    },
    ClipboardPull,
    ClipboardPush {
        text: String,
    },
    Ping {
        ts: u64,
    },
}

#[derive(Debug, Serialize)]
struct HealthResponse {
    app: String,
    version: &'static str,
    port: u16,
    connected_clients: usize,
    recording_active: bool,
    replay_active: bool,
    mac_address: String,
}

pub struct AppHub {
    pub config_path: PathBuf,
    pub config: RwLock<DeckConfig>,
    pub connection: RwLock<ConnectionSnapshot>,
    pub telemetry: RwLock<SystemTelemetry>,
    pub mixer_state: RwLock<MixerSnapshot>,
    pub monitor_state: RwLock<MonitorSnapshot>,
    pub now_playing: RwLock<NowPlayingInfo>,
    pub discovery_report: RwLock<Option<DiscoveryReport>>,
    pub toggle_states: RwLock<HashMap<String, bool>>,
    pub activity: RwLock<VecDeque<ActivityEntry>>,
    pub recorder: ScreenRecorder,
    pub replay: InstantReplayEngine,
    pub analytics: UsageAnalytics,
    pub connected_clients: AtomicUsize,
    pub connected_devices: RwLock<HashMap<String, ConnectedDevice>>,
    pub pending_pairings: RwLock<Vec<PendingPairing>>,
    pub obs_recording: AtomicBool,
    pub shutdown_deadline: Mutex<Option<Instant>>,
    pub mac_address: String,
    pub tx: broadcast::Sender<ServerMessage>,
    pub ui_revision: AtomicUsize,
}

impl AppHub {
    pub fn new(config_path: PathBuf, config: DeckConfig) -> Arc<Self> {
        let port = config.port;
        let conn = scan_connection_snapshot(port, config.preferred_ip.as_deref(), true);
        let recorder = ScreenRecorder::new();
        let encoder = recorder.capabilities().encoder_name.clone();
        let replay = InstantReplayEngine::new(encoder);
        let analytics = UsageAnalytics::load_near(&config_path);
        let mac_address = monitor::get_primary_mac_address().unwrap_or_default();

        let (tx, _) = broadcast::channel(128);
        let mut activity = VecDeque::with_capacity(48);
        activity.push_front(ActivityEntry {
            time: Local::now().format("%H:%M:%S").to_string(),
            source: "SYS".into(),
            label: "VeltDeck v2.0 запущен".into(),
            ok: true,
            detail: format!("Порт {} · {}", port, conn.wifi_url),
        });

        let hub = Arc::new(Self {
            config_path,
            config: RwLock::new(config),
            connection: RwLock::new(conn),
            telemetry: RwLock::new(SystemTelemetry::default()),
            mixer_state: RwLock::new(MixerSnapshot::default()),
            monitor_state: RwLock::new(MonitorSnapshot::default()),
            now_playing: RwLock::new(NowPlayingInfo::default()),
            discovery_report: RwLock::new(None),
            toggle_states: RwLock::new(HashMap::new()),
            activity: RwLock::new(activity),
            recorder,
            replay,
            analytics,
            connected_clients: AtomicUsize::new(0),
            connected_devices: RwLock::new(HashMap::new()),
            pending_pairings: RwLock::new(Vec::new()),
            obs_recording: AtomicBool::new(false),
            shutdown_deadline: Mutex::new(None),
            mac_address,
            tx,
            ui_revision: AtomicUsize::new(1),
        });

        // Pre-warm native .exe icon cache for any existing buttons
        let cfg_snap = hub.snapshot_config();
        for page in &cfg_snap.pages {
            Self::warm_icons_in_slice(&page.buttons);
        }

        hub
    }

    fn warm_icons_in_slice(buttons: &[crate::config::DeckButton]) {
        for btn in buttons {
            if let crate::config::ButtonAction::LaunchApp { path, .. } = &btn.action {
                let _ = exe_icon::extract_and_cache_icon(path);
            } else if let crate::config::ButtonAction::Folder { buttons: sub, .. } = &btn.action {
                Self::warm_icons_in_slice(sub);
            }
        }
    }

    pub fn snapshot_config(&self) -> DeckConfig {
        self.config.read().unwrap().clone()
    }

    pub fn snapshot_connection(&self) -> ConnectionSnapshot {
        self.connection.read().unwrap().clone()
    }

    pub fn snapshot_telemetry(&self) -> SystemTelemetry {
        self.telemetry.read().unwrap().clone()
    }

    pub fn snapshot_mixer(&self) -> MixerSnapshot {
        self.mixer_state.read().unwrap().clone()
    }

    pub fn snapshot_monitor(&self) -> MonitorSnapshot {
        self.monitor_state.read().unwrap().clone()
    }

    pub fn snapshot_now_playing(&self) -> NowPlayingInfo {
        self.now_playing.read().unwrap().clone()
    }

    pub fn snapshot_toggles(&self) -> HashMap<String, bool> {
        self.toggle_states.read().unwrap().clone()
    }

    pub fn snapshot_activity(&self) -> Vec<ActivityEntry> {
        self.activity.read().unwrap().iter().cloned().collect()
    }

    pub fn snapshot_discovery(&self) -> Option<DiscoveryReport> {
        self.discovery_report.read().unwrap().clone()
    }

    pub fn snapshot_pending_pairings(&self) -> Vec<PendingPairing> {
        self.pending_pairings.read().unwrap().clone()
    }

    pub fn snapshot_connected_devices(&self) -> Vec<ConnectedDevice> {
        self.connected_devices
            .read()
            .unwrap()
            .values()
            .cloned()
            .collect()
    }

    pub fn shutdown_remaining_sec(&self) -> Option<u64> {
        let mut guard = self.shutdown_deadline.lock().unwrap();
        if let Some(dl) = *guard {
            let now = Instant::now();
            if now >= dl {
                *guard = None;
                None
            } else {
                Some(dl.duration_since(now).as_secs())
            }
        } else {
            None
        }
    }

    pub fn update_config(&self, new_cfg: DeckConfig) {
        let _ = new_cfg.save(&self.config_path);
        for page in &new_cfg.pages {
            Self::warm_icons_in_slice(&page.buttons);
        }
        *self.config.write().unwrap() = new_cfg.clone();
        self.bump_ui();
        let _ = self.tx.send(ServerMessage::Sync {
            config: new_cfg,
            telemetry: self.snapshot_telemetry(),
            mixer: self.snapshot_mixer(),
            monitor: self.snapshot_monitor(),
            now_playing: self.snapshot_now_playing(),
            replay: self.replay.status(),
            toggle_states: self.snapshot_toggles(),
            connected_clients: self.connected_clients.load(Ordering::Relaxed),
            mac_address: self.mac_address.clone(),
            approved: true,
        });
    }

    pub fn push_log(&self, source: &str, label: &str, ok: bool, detail: String) {
        let mut log = self.activity.write().unwrap();
        log.push_front(ActivityEntry {
            time: Local::now().format("%H:%M:%S").to_string(),
            source: source.into(),
            label: label.into(),
            ok,
            detail,
        });
        while log.len() > 36 {
            log.pop_back();
        }
        self.bump_ui();
    }

    pub fn refresh_connection(&self, auto_bridge_usb: bool) -> ConnectionSnapshot {
        let (port, preferred_ip) = {
            let cfg = self.config.read().unwrap();
            (cfg.port, cfg.preferred_ip.clone())
        };
        let snap = scan_connection_snapshot(port, preferred_ip.as_deref(), auto_bridge_usb);
        *self.connection.write().unwrap() = snap.clone();
        self.bump_ui();
        snap
    }

    pub fn run_pc_discovery(&self) -> DiscoveryReport {
        let report = discovery::scan_pc();
        *self.discovery_report.write().unwrap() = Some(report.clone());
        self.push_log("SCAN", "Анализ ПК завершён", true, report.summary.clone());
        report
    }

    pub fn approve_device(&self, device_id: &str) {
        let pending = {
            let mut list = self.pending_pairings.write().unwrap();
            let pos = list.iter().position(|p| p.device_id == device_id);
            pos.map(|i| list.remove(i))
        };
        let name = pending
            .as_ref()
            .map(|p| p.device_name.clone())
            .unwrap_or_else(|| "Android".into());

        let mut cfg = self.snapshot_config();
        if !cfg
            .pairing
            .approved_devices
            .iter()
            .any(|d| d.id == device_id)
        {
            cfg.pairing.approved_devices.push(PairedDevice {
                id: device_id.to_string(),
                name: name.clone(),
                added_at: Local::now().format("%Y-%m-%d %H:%M").to_string(),
            });
        }
        if let Some(dev) = self.connected_devices.write().unwrap().get_mut(device_id) {
            dev.approved = true;
        }
        self.push_log(
            "PAIR",
            "Устройство одобрено",
            true,
            format!("{name} ({device_id})"),
        );
        self.update_config(cfg);
    }

    pub fn reject_device(&self, device_id: &str) {
        self.pending_pairings
            .write()
            .unwrap()
            .retain(|p| p.device_id != device_id);
        self.bump_ui();
    }

    pub fn is_device_approved(&self, device_id: &str, is_usb: bool) -> bool {
        if is_usb {
            return true; // Direct USB cable is physically trusted
        }
        let cfg = self.config.read().unwrap();
        if !cfg.pairing.require_pairing {
            return true;
        }
        cfg.pairing
            .approved_devices
            .iter()
            .any(|d| d.id == device_id)
    }

    pub fn bump_ui(&self) {
        self.ui_revision.fetch_add(1, Ordering::Relaxed);
    }

    pub fn revision(&self) -> usize {
        self.ui_revision.load(Ordering::Relaxed)
    }

    pub fn toggle_screen_recording_now(&self, source: &str) -> Result<String, String> {
        let settings = self.snapshot_config().recorder;
        match self.recorder.toggle(&settings) {
            Ok((_active, msg)) => {
                self.push_log(source, "Запись экрана", true, msg.clone());
                self.sync_tray_status();
                self.broadcast_telemetry_now();
                Ok(msg)
            }
            Err(e) => {
                let msg = e.to_string();
                self.push_log(source, "Запись экрана", false, msg.clone());
                Err(msg)
            }
        }
    }

    pub fn toggle_replay_now(&self, source: &str) -> Result<String, String> {
        let settings = self.snapshot_config().replay;
        let caps = self.recorder.capabilities();
        match self.replay.toggle(&settings, &caps) {
            Ok((_active, msg)) => {
                self.push_log(source, "Instant Replay", true, msg.clone());
                self.sync_tray_status();
                self.broadcast_telemetry_now();
                Ok(msg)
            }
            Err(e) => {
                let msg = e.to_string();
                self.push_log(source, "Instant Replay", false, msg.clone());
                Err(msg)
            }
        }
    }

    pub fn save_replay_clip_now(&self, source: &str, seconds: Option<u32>) -> Result<SavedClipInfo, String> {
        let settings = self.snapshot_config().replay;
        let fg_game = window_watch::active_foreground_info().map(|f| f.exe_stem);
        match self.replay.save_clip(&settings, seconds, fg_game.as_deref()) {
            Ok(info) => {
                self.push_log(
                    source,
                    "Клип сохранён",
                    true,
                    format!("{} ({:.1} МБ)", info.filename, info.size_mb),
                );
                let _ = self.tx.send(ServerMessage::ClipSaved { clip: info.clone() });
                self.broadcast_telemetry_now();
                Ok(info)
            }
            Err(e) => {
                let msg = e.to_string();
                self.push_log(source, "Instant Replay", false, msg.clone());
                Err(msg)
            }
        }
    }

    pub fn sync_tray_status(&self) {
        let rec = self.recorder.status().0;
        let rep = self.replay.is_active();
        if rec {
            tray::set_status(TrayStatus::Recording);
        } else if rep {
            tray::set_status(TrayStatus::ReplayActive);
        } else {
            tray::set_status(TrayStatus::Idle);
        }
    }

    pub fn refresh_mixer_and_broadcast(&self) {
        let snap = mixer::snapshot_mixer();
        *self.mixer_state.write().unwrap() = snap.clone();
        self.bump_ui();
        let _ = self.tx.send(ServerMessage::MixerUpdate { mixer: snap });
    }

    pub fn broadcast_telemetry_now(&self) {
        let (rec_active, rec_secs) = self.recorder.status();
        let replay_st = self.replay.status();
        let audio = crate::audio::get_audio_state();
        let mic_peak = if audio.mic_muted {
            0
        } else {
            mixer::get_mic_peak()
        };
        let shutdown_rem = self.shutdown_remaining_sec();
        let mut tel = self.telemetry.write().unwrap();
        tel.recording_active = rec_active;
        tel.recording_seconds = rec_secs;
        tel.replay_active = replay_st.active;
        tel.replay_buffered_sec = replay_st.buffered_seconds;
        tel.replay_max_sec = replay_st.max_seconds;
        tel.replay_ram_mb = replay_st.ram_mb;
        tel.mic_muted = audio.mic_muted;
        tel.mic_peak = mic_peak;
        tel.speaker_muted = audio.speaker_muted;
        tel.speaker_volume = audio.speaker_volume;
        tel.obs_recording = self.obs_recording.load(Ordering::Relaxed);
        tel.shutdown_remaining_sec = shutdown_rem;
        let snap = tel.clone();
        drop(tel);
        self.bump_ui();
        let _ = self.tx.send(ServerMessage::Telemetry {
            telemetry: snap,
            replay: replay_st,
            now_playing: self.snapshot_now_playing(),
            toggle_states: self.snapshot_toggles(),
        });
    }

    pub async fn trigger_button(
        self: &Arc<Self>,
        button_id: &str,
        path: &[String],
        long_press: bool,
        source: &str,
    ) -> ServerMessage {
        let (button_opt, cfg_snap) = {
            let cfg = self.config.read().unwrap();
            let found = if !path.is_empty() {
                cfg.find_button_by_path(path)
                    .or_else(|| cfg.find_button(button_id))
                    .cloned()
            } else {
                cfg.find_button(button_id).cloned()
            };
            (found, cfg.clone())
        };

        let Some(button) = button_opt else {
            let msg = format!("Кнопка '{button_id}' не найдена");
            self.push_log(source, button_id, false, msg.clone());
            return ServerMessage::Ack {
                button_id: button_id.to_string(),
                ok: false,
                message: msg,
                telemetry: self.snapshot_telemetry(),
                toggle_states: self.snapshot_toggles(),
            };
        };

        self.analytics.record_click(&button.id);

        let cur_toggle = self
            .toggle_states
            .read()
            .unwrap()
            .get(&button.id)
            .copied()
            .unwrap_or(false);
        let active_shutdown = self.shutdown_remaining_sec().is_some();

        let ctx = ExecContext {
            obs_settings: &cfg_snap.obs,
            recorder_settings: &cfg_snap.recorder,
            replay_settings: &cfg_snap.replay,
            audio_scenes: &cfg_snap.audio_scenes,
            recorder: &self.recorder,
            replay: &self.replay,
            current_toggle_state: cur_toggle,
            active_shutdown_timer: active_shutdown,
        };

        match executor::execute_button(&button, long_press, ctx).await {
            Ok(outcome) => {
                if let Some(rec) = outcome.obs_recording {
                    self.obs_recording.store(rec, Ordering::Relaxed);
                }
                if let Some(new_toggle) = outcome.toggle_new_state {
                    self.toggle_states
                        .write()
                        .unwrap()
                        .insert(button.id.clone(), new_toggle);
                }
                if let Some(new_dl) = outcome.shutdown_deadline {
                    *self.shutdown_deadline.lock().unwrap() = new_dl;
                }
                if let Some(clip) = outcome.saved_clip {
                    let _ = self.tx.send(ServerMessage::ClipSaved { clip });
                }
                if let Some(drawer) = outcome.open_drawer {
                    let _ = self.tx.send(ServerMessage::OpenDrawer { drawer });
                }
                if outcome.refresh_mixer {
                    let hub_m = self.clone();
                    tokio::task::spawn_blocking(move || hub_m.refresh_mixer_and_broadcast());
                }
                self.sync_tray_status();
                self.broadcast_telemetry_now();
                self.push_log(source, &button.label, true, outcome.message.clone());
                let ack = ServerMessage::Ack {
                    button_id: button.id.clone(),
                    ok: true,
                    message: outcome.message,
                    telemetry: self.snapshot_telemetry(),
                    toggle_states: self.snapshot_toggles(),
                };
                let _ = self.tx.send(ack.clone());
                ack
            }
            Err(err) => {
                let detail = err.to_string();
                self.push_log(source, &button.label, false, detail.clone());
                let ack = ServerMessage::Ack {
                    button_id: button.id.clone(),
                    ok: false,
                    message: detail,
                    telemetry: self.snapshot_telemetry(),
                    toggle_states: self.snapshot_toggles(),
                };
                let _ = self.tx.send(ack.clone());
                ack
            }
        }
    }

    pub fn shutdown_gracefully(&self) {
        let _ = self.recorder.stop();
        let _ = self.replay.stop();
        tray::shutdown();
    }
}

pub fn spawn_background_services(hub: Arc<AppHub>) -> tokio::runtime::Runtime {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("veltdeck-net")
        .build()
        .expect("failed to build Tokio runtime");

    // Start native Windows System Tray
    let tray_hub = hub.clone();
    let rt_handle = rt.handle().clone();
    tray::start(Arc::new(move |cmd| match cmd {
        TrayCommand::ToggleWindow => {
            tray_hub.bump_ui();
        }
        TrayCommand::SaveClip => {
            let h = tray_hub.clone();
            rt_handle.spawn_blocking(move || {
                let _ = h.save_replay_clip_now("TRAY", None);
            });
        }
        TrayCommand::ToggleReplay => {
            let h = tray_hub.clone();
            rt_handle.spawn_blocking(move || {
                let _ = h.toggle_replay_now("TRAY");
            });
        }
        TrayCommand::ToggleRecord => {
            let h = tray_hub.clone();
            rt_handle.spawn_blocking(move || {
                let _ = h.toggle_screen_recording_now("TRAY");
            });
        }
        TrayCommand::ToggleMic => {
            let h = tray_hub.clone();
            rt_handle.spawn_blocking(move || {
                if let Ok(muted) = crate::audio::toggle_mic_mute() {
                    h.push_log(
                        "TRAY",
                        "Микрофон",
                        true,
                        if muted { "Выключен" } else { "Включён" }.into(),
                    );
                    h.broadcast_telemetry_now();
                }
            });
        }
        TrayCommand::Quit => {
            tray_hub.shutdown_gracefully();
            std::process::exit(0);
        }
    }));

    // Auto-start Replay buffer if configured
    {
        let cfg = hub.snapshot_config();
        if cfg.replay.enabled_on_start {
            let h = hub.clone();
            rt.spawn_blocking(move || {
                let _ = h.toggle_replay_now("AUTO");
            });
        }
    }

    // Axum HTTP + WebSocket server
    let server_hub = hub.clone();
    rt.spawn(async move {
        let port = server_hub.snapshot_config().port;
        let app = Router::new()
            .route("/", get(serve_index))
            .route("/manifest.webmanifest", get(serve_manifest))
            .route("/icon.svg", get(serve_icon))
            .route("/svg/{name}", get(serve_lucide_svg))
            .route("/api/exe-icon/{key}", get(serve_exe_icon))
            .route("/api/health", get(serve_health))
            .route("/ws", get(ws_handler))
            .with_state(server_hub.clone());

        let addr = format!("0.0.0.0:{port}");
        match tokio::net::TcpListener::bind(&addr).await {
            Ok(listener) => {
                server_hub.push_log("NET", "Сервер активен", true, format!("Слушает {addr}"));
                if let Err(e) = axum::serve(listener, app).await {
                    server_hub.push_log("NET", "Ошибка сервера", false, e.to_string());
                }
            }
            Err(e) => {
                server_hub.push_log(
                    "NET",
                    "Порт занят",
                    false,
                    format!("Не удалось открыть {addr}: {e}"),
                );
            }
        }
    });

    // Live Telemetry + Monitor + Mixer + SMTC loop with ~0% CPU Tray Idle mode (#90)
    let tel_hub = hub.clone();
    rt.spawn(async move {
        let mut sampler = TelemetrySampler::default();
        let mut sys_mon = SystemMonitor::new();
        let mut tick_count: u64 = 0;
        let mut cached_ping: Option<u32> = None;
        let mut cached_brightness: Option<u8> = ddc::get_brightness();
        let mut last_auto_page: Option<String> = None;
        let mut game_absent_ticks: u32 = 0;

        let mut interval = tokio::time::interval(std::time::Duration::from_millis(1000));
        loop {
            interval.tick().await;
            tick_count += 1;

            let clients = tel_hub.connected_clients.load(Ordering::Relaxed);
            let win_vis = tray::is_main_window_visible();
            let cfg = tel_hub.snapshot_config();

            // Foreground window check (lightweight: handles auto-switch pages & auto-start Replay in games)
            if tick_count % 2 == 0 && (clients > 0 || cfg.replay.auto_on_game) {
                let fg = tokio::task::spawn_blocking(window_watch::active_foreground_info)
                    .await
                    .ok()
                    .flatten();
                if let Some(info) = fg {
                    // Auto-switch page rule (#1)
                    if clients > 0 && cfg.auto_switch_enabled {
                        let lower_proc = info.exe_stem.to_ascii_lowercase();
                        if let Some(rule) = cfg.auto_switch_rules.iter().find(|r| {
                            r.enabled
                                && !r.process_contains.trim().is_empty()
                                && lower_proc.contains(&r.process_contains.trim().to_ascii_lowercase())
                        }) {
                            if last_auto_page.as_deref() != Some(rule.page_id.as_str()) {
                                last_auto_page = Some(rule.page_id.clone());
                                let _ = tel_hub.tx.send(ServerMessage::AutoSwitchPage {
                                    page_id: rule.page_id.clone(),
                                    process: info.exe_stem.clone(),
                                });
                            }
                        }
                    }

                    // Auto-start Instant Replay on game entry
                    if cfg.replay.auto_on_game {
                        if info.is_likely_game {
                            game_absent_ticks = 0;
                            if !tel_hub.replay.is_active() {
                                let caps = tel_hub.recorder.capabilities();
                                if tel_hub.replay.start(&cfg.replay, &caps, true).is_ok() {
                                    tel_hub.push_log(
                                        "AUTO",
                                        "Instant Replay (игра)",
                                        true,
                                        format!("Автозапуск для {}", info.exe_stem),
                                    );
                                    tel_hub.sync_tray_status();
                                }
                            }
                        } else if tel_hub.replay.is_active() && tel_hub.replay.was_auto_started() {
                            game_absent_ticks += 1;
                            if game_absent_ticks >= 15 {
                                // ~30 seconds after exiting game
                                let _ = tel_hub.replay.stop();
                                tel_hub.sync_tray_status();
                                tel_hub.push_log(
                                    "AUTO",
                                    "Instant Replay остановлен",
                                    true,
                                    "Игра закрыта, RAM освобождена".into(),
                                );
                                game_absent_ticks = 0;
                            }
                        }
                    }
                }
            }

            // Ultra-low CPU idle mode when window hidden in tray & 0 phones connected (#90)
            if clients == 0 && !win_vis {
                if tick_count % 10 != 0 {
                    continue;
                }
            }

            let (rec_active, rec_secs) = tel_hub.recorder.status();
            let replay_st = tel_hub.replay.status();
            let obs_rec = tel_hub.obs_recording.load(Ordering::Relaxed);
            let shutdown_rem = tel_hub.shutdown_remaining_sec();

            // Poll SMTC every 2s
            let np = if tick_count % 2 == 1 {
                let res = tokio::task::spawn_blocking(smtc::poll_now_playing)
                    .await
                    .unwrap_or_default();
                *tel_hub.now_playing.write().unwrap() = res.clone();
                res
            } else {
                tel_hub.snapshot_now_playing()
            };

            // Poll ping every 6s and brightness every 15s when phone is connected
            if clients > 0 && tick_count % 6 == 1 {
                let host = cfg.ping_host.clone();
                cached_ping = tokio::task::spawn_blocking(move || monitor::measure_ping_ms(&host))
                    .await
                    .ok()
                    .flatten();
            }
            if clients > 0 && tick_count % 15 == 1 {
                cached_brightness = tokio::task::spawn_blocking(ddc::get_brightness)
                    .await
                    .ok()
                    .flatten();
            }

            let mic_peak = if clients > 0 || win_vis {
                tokio::task::spawn_blocking(mixer::get_mic_peak)
                    .await
                    .unwrap_or(0)
            } else {
                0
            };

            let active_proc = window_watch::active_foreground_info()
                .map(|f| f.exe_stem)
                .unwrap_or_default();

            let prev_gpu = tel_hub.snapshot_monitor().gpu;
            let sample = sampler.sample(
                rec_active,
                rec_secs,
                obs_rec,
                replay_st.active,
                replay_st.buffered_seconds,
                replay_st.max_seconds,
                replay_st.ram_mb,
                mic_peak,
                prev_gpu.util_percent,
                prev_gpu.temp_c,
                shutdown_rem,
                active_proc,
            );
            *tel_hub.telemetry.write().unwrap() = sample.clone();

            // Update System Monitor snapshot (1 Hz when clients connected, every 3s when only desktop open)
            if clients > 0 || tick_count % 3 == 0 {
                let conn = tel_hub.snapshot_connection();
                let lan_ip = conn.wifi_ip.unwrap_or_default();
                let lan_iface = conn.wifi_iface.unwrap_or_default();
                let mon_snap = sys_mon.sample(
                    sample.cpu_percent,
                    sample.ram_percent,
                    sample.ram_used_gb,
                    sample.ram_total_gb,
                    &cfg.ping_host,
                    cached_ping,
                    &lan_ip,
                    &lan_iface,
                    cached_brightness,
                );
                *tel_hub.monitor_state.write().unwrap() = mon_snap.clone();
                if clients > 0 {
                    let _ = tel_hub
                        .tx
                        .send(ServerMessage::MonitorUpdate { monitor: mon_snap });
                }
            }

            // Refresh Per-App Audio Mixer every 2s when clients connected
            if clients > 0 && tick_count % 2 == 0 {
                let msnap = tokio::task::spawn_blocking(mixer::snapshot_mixer)
                    .await
                    .unwrap_or_default();
                *tel_hub.mixer_state.write().unwrap() = msnap.clone();
                let _ = tel_hub
                    .tx
                    .send(ServerMessage::MixerUpdate { mixer: msnap });
            }

            tel_hub.sync_tray_status();
            if win_vis {
                tel_hub.bump_ui();
            }
            if clients > 0 {
                let _ = tel_hub.tx.send(ServerMessage::Telemetry {
                    telemetry: sample,
                    replay: replay_st,
                    now_playing: np,
                    toggle_states: tel_hub.snapshot_toggles(),
                });
            }
        }
    });

    // USB / Wi-Fi monitor (every 5s, skipped if hidden & idle)
    let poll_hub = hub.clone();
    rt.spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(5));
        interval.tick().await;
        loop {
            interval.tick().await;
            let hub_clone = poll_hub.clone();
            let _ = tokio::task::spawn_blocking(move || {
                hub_clone.refresh_connection(true);
            })
            .await;
        }
    });

    rt
}

async fn serve_index() -> Html<&'static str> {
    Html(ANDROID_HTML)
}

async fn serve_manifest() -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/manifest+json; charset=utf-8")],
        ANDROID_MANIFEST,
    )
        .into_response()
}

async fn serve_icon() -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")],
        ANDROID_ICON_SVG,
    )
        .into_response()
}

async fn serve_lucide_svg(AxumPath(name): AxumPath<String>) -> Response {
    let key = icons::normalize_icon_key(&name);
    match icons::load_svg_bytes(&key) {
        Some(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
                (header::CACHE_CONTROL, "public, max-age=86400"),
            ],
            bytes.into_owned(),
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn serve_exe_icon(AxumPath(key): AxumPath<String>) -> Response {
    match exe_icon::get_cached_icon(&key) {
        Some(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "image/png"),
                (header::CACHE_CONTROL, "public, max-age=86400"),
            ],
            bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn serve_health(State(hub): State<Arc<AppHub>>) -> Json<HealthResponse> {
    let cfg = hub.snapshot_config();
    Json(HealthResponse {
        app: cfg.app_name,
        version: env!("CARGO_PKG_VERSION"),
        port: cfg.port,
        connected_clients: hub.connected_clients.load(Ordering::Relaxed),
        recording_active: hub.recorder.status().0,
        replay_active: hub.replay.is_active(),
        mac_address: hub.mac_address.clone(),
    })
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(hub): State<Arc<AppHub>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, hub))
}

async fn handle_socket(socket: WebSocket, hub: Arc<AppHub>) {
    let count = hub.connected_clients.fetch_add(1, Ordering::Relaxed) + 1;
    let mut device_id = format!("dev_{}", Local::now().timestamp_millis() % 1_000_000);
    let mut is_usb = false;

    hub.push_log(
        "PHONE",
        "Устройство подключено",
        true,
        format!("Активных пультов: {count}"),
    );

    // Trigger immediate fresh mixer snapshot on connect
    let hub_init = hub.clone();
    let _ = tokio::task::spawn_blocking(move || {
        let m = mixer::snapshot_mixer();
        *hub_init.mixer_state.write().unwrap() = m;
    })
    .await;

    let (mut sender, mut receiver) = socket.split();
    let mut rx = hub.tx.subscribe();

    let initially_approved = hub.is_device_approved(&device_id, is_usb);
    let init_msg = ServerMessage::Sync {
        config: hub.snapshot_config(),
        telemetry: hub.snapshot_telemetry(),
        mixer: hub.snapshot_mixer(),
        monitor: hub.snapshot_monitor(),
        now_playing: hub.snapshot_now_playing(),
        replay: hub.replay.status(),
        toggle_states: hub.snapshot_toggles(),
        connected_clients: count,
        mac_address: hub.mac_address.clone(),
        approved: initially_approved,
    };
    if let Ok(json) = serde_json::to_string(&init_msg) {
        let _ = sender.send(Message::Text(json.into())).await;
    }

    let (direct_tx, mut direct_rx) = tokio::sync::mpsc::channel::<ServerMessage>(64);

    let send_task = tokio::spawn(async move {
        loop {
            tokio::select! {
                Ok(broadcast_msg) = rx.recv() => {
                    if let Ok(json) = serde_json::to_string(&broadcast_msg) {
                        if sender.send(Message::Text(json.into())).await.is_err() {
                            break;
                        }
                    }
                }
                Some(direct_msg) = direct_rx.recv() => {
                    if let Ok(json) = serde_json::to_string(&direct_msg) {
                        if sender.send(Message::Text(json.into())).await.is_err() {
                            break;
                        }
                    }
                }
                else => break,
            }
        }
    });

    while let Some(Ok(msg)) = receiver.next().await {
        let Message::Text(text) = msg else { continue };
        let Ok(client_msg) = serde_json::from_str::<ClientMessage>(&text) else {
            continue;
        };

        if let ClientMessage::Hello {
            device_id: did,
            device_name,
            is_usb: usb,
        } = client_msg
        {
            if !did.trim().is_empty() {
                device_id = did.trim().to_string();
            }
            is_usb = usb;
            let clean_name = if device_name.trim().is_empty() {
                if is_usb { "Android (USB)".into() } else { "Android (Wi-Fi)".into() }
            } else {
                device_name.trim().to_string()
            };
            let approved = hub.is_device_approved(&device_id, is_usb);
            hub.connected_devices.write().unwrap().insert(
                device_id.clone(),
                ConnectedDevice {
                    id: device_id.clone(),
                    name: clean_name.clone(),
                    is_usb,
                    connected_at: Local::now().format("%H:%M:%S").to_string(),
                    approved,
                },
            );
            if !approved {
                {
                    let mut pend = hub.pending_pairings.write().unwrap();
                    if !pend.iter().any(|p| p.device_id == device_id) {
                        pend.push(PendingPairing {
                            device_id: device_id.clone(),
                            device_name: clean_name.clone(),
                            requested_at: Local::now().format("%H:%M:%S").to_string(),
                        });
                    }
                }
                hub.bump_ui();
                let _ = direct_tx
                    .send(ServerMessage::PairingRequired {
                        device_id: device_id.clone(),
                        message: "Подтвердите подключение на экране ПК (Настройки → Безопасность)".into(),
                    })
                    .await;
            } else {
                let _ = direct_tx
                    .send(ServerMessage::Sync {
                        config: hub.snapshot_config(),
                        telemetry: hub.snapshot_telemetry(),
                        mixer: hub.snapshot_mixer(),
                        monitor: hub.snapshot_monitor(),
                        now_playing: hub.snapshot_now_playing(),
                        replay: hub.replay.status(),
                        toggle_states: hub.snapshot_toggles(),
                        connected_clients: hub.connected_clients.load(Ordering::Relaxed),
                        mac_address: hub.mac_address.clone(),
                        approved: true,
                    })
                    .await;
            }
            continue;
        }

        if let ClientMessage::Ping { ts } = client_msg {
            let _ = direct_tx.send(ServerMessage::Pong { ts }).await;
            continue;
        }

        // Enforce Wi-Fi Pairing approval for all control commands
        if !hub.is_device_approved(&device_id, is_usb) {
            let _ = direct_tx
                .send(ServerMessage::PairingRequired {
                    device_id: device_id.clone(),
                    message: "Ожидание подтверждения устройства на ПК".into(),
                })
                .await;
            continue;
        }

        match client_msg {
            ClientMessage::Trigger {
                button_id,
                path,
                long_press,
            } => {
                let hub_c = hub.clone();
                let dtx = direct_tx.clone();
                tokio::spawn(async move {
                    let ack = hub_c
                        .trigger_button(&button_id, &path, long_press, "ANDROID")
                        .await;
                    let _ = dtx.send(ack).await;
                });
            }
            ClientMessage::AppVolumeSwipe { process, delta } => {
                let hub_c = hub.clone();
                tokio::task::spawn_blocking(move || {
                    let _ = mixer::apply_volume_op(
                        &AudioTarget::Process { name: process },
                        VolumeOp::Delta { delta },
                    );
                    hub_c.refresh_mixer_and_broadcast();
                });
            }
            ClientMessage::MixerSetApp {
                process,
                volume,
                muted,
            } => {
                let hub_c = hub.clone();
                tokio::task::spawn_blocking(move || {
                    if let Some(v) = volume {
                        let _ = mixer::apply_volume_op(
                            &AudioTarget::Process {
                                name: process.clone(),
                            },
                            VolumeOp::Set { level: v },
                        );
                    }
                    if let Some(m) = muted {
                        let _ = mixer::set_process_muted(&process, m);
                    }
                    hub_c.refresh_mixer_and_broadcast();
                });
            }
            ClientMessage::MixerSetMaster { volume, muted } => {
                let hub_c = hub.clone();
                tokio::task::spawn_blocking(move || {
                    if let Some(v) = volume {
                        let _ =
                            mixer::apply_volume_op(&AudioTarget::Master, VolumeOp::Set { level: v });
                    }
                    if let Some(_) = muted {
                        let _ =
                            mixer::apply_volume_op(&AudioTarget::Master, VolumeOp::ToggleMute);
                    }
                    hub_c.refresh_mixer_and_broadcast();
                    hub_c.broadcast_telemetry_now();
                });
            }
            ClientMessage::MixerSetMic { volume, muted } => {
                let hub_c = hub.clone();
                tokio::task::spawn_blocking(move || {
                    if let Some(v) = volume {
                        let _ =
                            mixer::apply_volume_op(&AudioTarget::Mic, VolumeOp::Set { level: v });
                    }
                    if let Some(_) = muted {
                        let _ = mixer::apply_volume_op(&AudioTarget::Mic, VolumeOp::ToggleMute);
                    }
                    hub_c.refresh_mixer_and_broadcast();
                    hub_c.broadcast_telemetry_now();
                });
            }
            ClientMessage::MixerApplyScene { scene_id } => {
                let hub_c = hub.clone();
                tokio::task::spawn_blocking(move || {
                    let cfg = hub_c.snapshot_config();
                    if let Some(sc) = cfg.audio_scenes.iter().find(|s| s.id == scene_id) {
                        match mixer::apply_audio_scene(sc) {
                            Ok(msg) => hub_c.push_log("MIXER", &sc.name, true, msg),
                            Err(e) => hub_c.push_log("MIXER", &sc.name, false, e.to_string()),
                        }
                        hub_c.refresh_mixer_and_broadcast();
                    }
                });
            }
            ClientMessage::MixerSetChatMix { balance } => {
                let hub_c = hub.clone();
                tokio::task::spawn_blocking(move || {
                    let mut cfg = hub_c.snapshot_config();
                    cfg.chat_mix.balance = balance.clamp(-100, 100);
                    let chat_proc = cfg.chat_mix.chat_process.clone();
                    let _ = mixer::apply_chatmix(&chat_proc, cfg.chat_mix.balance);
                    *hub_c.config.write().unwrap() = cfg;
                    hub_c.refresh_mixer_and_broadcast();
                });
            }
            ClientMessage::MixerSwitchOutput { device_id: dev_q } => {
                let hub_c = hub.clone();
                tokio::task::spawn_blocking(move || {
                    match mixer::switch_output_device(dev_q.as_deref()) {
                        Ok(msg) => hub_c.push_log("MIXER", "Вывод звука", true, msg),
                        Err(e) => hub_c.push_log("MIXER", "Вывод звука", false, e.to_string()),
                    }
                    hub_c.refresh_mixer_and_broadcast();
                });
            }
            ClientMessage::ReplayTrim { seconds } => {
                let hub_c = hub.clone();
                tokio::task::spawn_blocking(move || {
                    let copy_cb = hub_c.snapshot_config().replay.copy_to_clipboard;
                    match hub_c.replay.trim_last_clip(seconds, copy_cb) {
                        Ok(clip) => {
                            hub_c.push_log(
                                "REPLAY",
                                "Клип обрезан",
                                true,
                                format!("{} ({:.1} МБ)", clip.filename, clip.size_mb),
                            );
                            let _ = hub_c.tx.send(ServerMessage::ClipSaved { clip });
                        }
                        Err(e) => hub_c.push_log("REPLAY", "Ошибка обрезки", false, e.to_string()),
                    }
                });
            }
            ClientMessage::ReplayCompress { target_mb } => {
                let hub_c = hub.clone();
                tokio::task::spawn_blocking(move || {
                    let copy_cb = hub_c.snapshot_config().replay.copy_to_clipboard;
                    match hub_c.replay.compress_last_clip_under_mb(target_mb, copy_cb) {
                        Ok(clip) => {
                            hub_c.push_log(
                                "REPLAY",
                                "Клип сжат <10 МБ",
                                true,
                                format!("{} ({:.1} МБ)", clip.filename, clip.size_mb),
                            );
                            let _ = hub_c.tx.send(ServerMessage::ClipSaved { clip });
                        }
                        Err(e) => hub_c.push_log("REPLAY", "Ошибка сжатия", false, e.to_string()),
                    }
                });
            }
            ClientMessage::ReplayOpenLast => {
                let hub_c = hub.clone();
                tokio::task::spawn_blocking(move || {
                    if let Some(p) = hub_c.replay.status().last_clip_path {
                        let _ = executor::run_shell_command(&format!("explorer /select,\"{p}\""));
                    }
                });
            }
            ClientMessage::ReplayToggle => {
                let hub_c = hub.clone();
                tokio::task::spawn_blocking(move || {
                    let _ = hub_c.toggle_replay_now("ANDROID");
                });
            }
            ClientMessage::MonitorKillProcess { pid, name } => {
                let hub_c = hub.clone();
                let dtx = direct_tx.clone();
                tokio::spawn(async move {
                    let res = tokio::task::spawn_blocking(move || {
                        monitor::kill_process_safe(pid, Some(&name))
                    })
                    .await;
                    let (ok, message) = match res {
                        Ok(Ok(m)) => (true, m),
                        Ok(Err(e)) => (false, e.to_string()),
                        Err(e) => (false, e.to_string()),
                    };
                    hub_c.push_log("MON", "Завершение процесса", ok, message.clone());
                    let _ = dtx
                        .send(ServerMessage::Ack {
                            button_id: format!("kill_{pid}"),
                            ok,
                            message,
                            telemetry: hub_c.snapshot_telemetry(),
                            toggle_states: hub_c.snapshot_toggles(),
                        })
                        .await;
                });
            }
            ClientMessage::MonitorSetBrightness { percent } => {
                let hub_c = hub.clone();
                tokio::task::spawn_blocking(move || {
                    match ddc::set_brightness(percent) {
                        Ok(p) => {
                            hub_c.monitor_state.write().unwrap().monitor_brightness = Some(p);
                            let mon = hub_c.snapshot_monitor();
                            let _ = hub_c
                                .tx
                                .send(ServerMessage::MonitorUpdate { monitor: mon });
                        }
                        Err(e) => hub_c.push_log("MON", "Яркость DDC/CI", false, e.to_string()),
                    }
                });
            }
            ClientMessage::TouchpadMove { dx, dy } => {
                tokio::task::spawn_blocking(move || {
                    let _ = remote_input::move_mouse_rel(dx, dy);
                });
            }
            ClientMessage::TouchpadClick { button } => {
                tokio::task::spawn_blocking(move || {
                    let _ = remote_input::mouse_click(&button);
                });
            }
            ClientMessage::TouchpadScroll { dx, dy } => {
                tokio::task::spawn_blocking(move || {
                    let _ = remote_input::mouse_scroll(dx, dy);
                });
            }
            ClientMessage::KeyboardType { text } => {
                tokio::task::spawn_blocking(move || {
                    let _ = remote_input::type_text(&text);
                });
            }
            ClientMessage::KeyboardKey { key } => {
                tokio::task::spawn_blocking(move || {
                    let _ = remote_input::press_key_name(&key);
                });
            }
            ClientMessage::ClipboardPull => {
                let dtx = direct_tx.clone();
                tokio::spawn(async move {
                    let text = tokio::task::spawn_blocking(remote_input::get_clipboard_text)
                        .await
                        .ok()
                        .flatten()
                        .unwrap_or_default();
                    let _ = dtx.send(ServerMessage::ClipboardContent { text }).await;
                });
            }
            ClientMessage::ClipboardPush { text } => {
                let hub_c = hub.clone();
                tokio::task::spawn_blocking(move || {
                    if remote_input::set_clipboard_text(&text).is_ok() {
                        hub_c.push_log(
                            "CLIP",
                            "Буфер обмена с телефона",
                            true,
                            format!("Скопировано {} симв.", text.chars().count()),
                        );
                    }
                });
            }
            ClientMessage::Hello { .. } | ClientMessage::Ping { .. } => {}
        }
    }

    send_task.abort();
    hub.connected_devices.write().unwrap().remove(&device_id);
    let remaining = hub
        .connected_clients
        .fetch_sub(1, Ordering::Relaxed)
        .saturating_sub(1);
    hub.push_log(
        "PHONE",
        "Устройство отключено",
        true,
        format!("Активных пультов: {remaining}"),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_messages_v2_roundtrip_json() {
        let client_trigger: ClientMessage = serde_json::from_str(
            r#"{"type":"trigger","button_id":"sys_mic","path":["main","sys_mic"],"long_press":true}"#,
        )
        .unwrap();
        assert!(matches!(
            client_trigger,
            ClientMessage::Trigger { button_id, long_press: true, .. } if button_id == "sys_mic"
        ));

        let swipe: ClientMessage =
            serde_json::from_str(r#"{"type":"app_volume_swipe","process":"yamusic-rs","delta":8}"#)
                .unwrap();
        assert!(matches!(
            swipe,
            ClientMessage::AppVolumeSwipe { process, delta: 8 } if process == "yamusic-rs"
        ));

        let sync = ServerMessage::Sync {
            config: DeckConfig::default(),
            telemetry: SystemTelemetry::default(),
            mixer: MixerSnapshot::default(),
            monitor: MonitorSnapshot::default(),
            now_playing: NowPlayingInfo::default(),
            replay: ReplayStatus::default(),
            toggle_states: HashMap::new(),
            connected_clients: 1,
            mac_address: "AA:BB:CC:DD:EE:FF".into(),
            approved: true,
        };
        let encoded = serde_json::to_string(&sync).unwrap();
        assert!(encoded.contains("\"type\":\"sync\""));
        assert!(encoded.contains("\"mac_address\""));
    }
}
